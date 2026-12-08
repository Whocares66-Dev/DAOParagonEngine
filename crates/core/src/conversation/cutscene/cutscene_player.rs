//! The cutscene player (`CutscenePlayer`, 0x250 bytes): one `.cut` played against the world, for a script's cutscene
//! (in game mode 5, [`super::cutscene_mode`]) or for a conversation line's staged cut (in the dialogue mode). The same
//! player plays both; what differs is its holder: a script's cut ends at its last frame, a line's holds there until the
//! conversation lets it go.
//!
//! What happens, in order:
//! 1. Made: the resource must be a GFF V4.0 file, and a cut that requires an area needs one current ([`loads`]); a
//!    cut that fails gives no player at all.
//! 2. Bound: the host binds each actor to what it drives and hands the player a [`BindRecord`] for each world object
//!    ([`CutscenePlayer::bind`]), with whether the end puts the object back ([`CutscenePlayer::puts_back`]).
//! 3. Started ([`CutscenePlayer::start`]); the first update then hands the cut's own movie over in its place, or plays.
//! 4. Each update moves the [`Clock`] by the frame's seconds and answers the step the actors go through
//!    ([`CutscenePlayer::update`]); at the last frame a script's cut is over in the same update.
//! 5. A skip jumps to the next skip marker, or, with none left, ends the cut
//!    ([`CutscenePlayer::seek_to_next_skip_marker`], [`CutscenePlayer::skip`]).
//! 6. Torn down: each bound object, in the order bound, is placed where its record says ([`CutscenePlayer::end_place`])
//!    and given back; a script's cut then has its end script run by its mode's leave ([`CutscenePlayer::end_script`]).
//!
//! The actors, their actions and their models are the host's beside this player (the app's `Playing`); the step through
//! them is [`super::step`]. Of the exe's states, 0 (loading the file's resources), 1 (binding and streaming around the
//! cut) and 5 (scrubbing to an absolute time) have no counterpart: the area is loaded whole and the file read at once,
//! and no caller of the two modes enters state 5 (its bit, +0x99 bit 2, has no setter).

use crate::conversation::cutscene::actor::set_stage_place;
use crate::conversation::cutscene::clock::Clock;
use crate::conversation::cutscene::clock::ClockStep;
use crate::conversation::cutscene::player::is_finished;
use crate::math::Quat;
use crate::math::Vec3;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;
use crate::world::state::object::place::Place;

/// The bytes a `.cut` resource must exceed to be read (`CutscenePlayer::CutscenePlayer` 0x007E26E0, `CMP EBP, 0x1C;
/// JBE` at 0x007E2A1C): the GFF4 header.
const CUT_HEADER_BYTES: usize = 0x1C;

/// Whether `GameModeCutsceneData::Create` (0x00692150) makes a player of a `.cut` resource: found (`Resources::Find`,
/// 0x007E29ED), longer than its header and headed `GFF V4.0` (0x007E2A1E, 0x007E2A26), and, where the file requires an
/// area (`CutsceneAreaRequired`, field 5019, 1 where unwritten), with an area current (`CutscenePlayer::Load`
/// 0x007E1910, 0x007E1A14). `area_required` is asked only of a file that passed the header. A cut that fails asks for
/// no mode and fires no event.
pub fn loads(resource: Option<&[u8]>, area_required: impl FnOnce() -> bool, area_current: bool) -> bool {
    let headed =
        resource.is_some_and(|data| data.len() > CUT_HEADER_BYTES && &data[0..4] == b"GFF " && &data[4..8] == b"V4.0");
    headed && (area_current || !area_required())
}

/// Who holds the player, which decides how it ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holder {
    /// A script's cutscene, held by game mode 5: over at its last frame (+0x110 clear), its objects put back, its end
    /// script run.
    Script,
    /// A conversation line's cut, held by the dialogue mode (`Conversation::MakeLineCutscene` 0x007F0960 sets +0x23C
    /// and +0x110): held at its last frame until the conversation goes on. `stage_at_speaker` is the line's
    /// `ConversationStageAtCurrentLocation` (+0x11D), under which the party leader is put back.
    Line { stage_at_speaker: bool },
}

/// The player's state (+0x94). The numbers the exe holds: 2 bound, 3 playing, 7 over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerState {
    /// Its actors bound, waiting for `Start` (state 2, the running bit +0x99 bit 1 clear).
    Bound,
    /// `Start` asked (state 2 with the running bit): the next update plays, or hands the cut's own movie over.
    Started,
    /// Playing (state 3).
    Playing,
    /// Over (state 7): every update answers false.
    Over,
}

/// What the file's header gives the player (`CutscenePlayer::Load` 0x007E1910).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CutHeader {
    /// `CutsceneFPS` (5016); 0 where the file has none, which plays at [`super::DEFAULT_FPS`].
    pub fps: u32,
    /// `CutsceneRunTime` (5000), seconds.
    pub run_time: f32,
    /// `CutsceneEndScript` (5001).
    pub end_script: String,
    /// `CutsceneAnimatic` (5008): a movie played in the cut's place; empty for none.
    pub animatic: String,
    /// `CutscenePlayUntilVoCompletes` (5018): a line's cut is finished only once no line still speaks.
    pub play_until_voice: bool,
}

/// What one update of the player answers (`CutscenePlayer::Update` 0x007E3D30).
#[derive(Clone, Debug, PartialEq)]
pub enum PlayerUpdate {
    /// Not started: nothing to do.
    Waiting,
    /// The cut's own movie was handed to the movie mode in its place (state 2 to 7, 0x007E4243); the update answers
    /// true and every later one answers [`PlayerUpdate::Over`].
    Movie,
    /// The clock moved: the actors go through `step`. `over` is the update's false answer: a script's cut reached its
    /// last frame and skipped itself (0x007E440B-0x007E441C).
    Step { step: ClockStep, over: bool },
    /// Over: the update answers false (0x007E458F).
    Over,
}

/// What the player keeps of a world object an actor drives (`CutscenePlayer::BindRecord`, 0x4C bytes, made by
/// `BindObjectToActor` 0x007E30B0), so the end can place it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BindRecord {
    /// The object's id (+0x0).
    pub object: u32,
    /// Its position (+0x4) and facing (+0x10, here its bearing in degrees) at binding.
    pub position: Vec3,
    pub facing: f32,
    /// The actor's `CutsceneActorFinalPos` (5221) and `CutsceneActorFinalOri` (5222), +0x1C and +0x28.
    pub final_position: Vec3,
    pub final_orientation: Quat,
    /// The end puts the object back where it was bound (+0x38, [`CutscenePlayer::puts_back`]).
    pub put_back: bool,
}

/// Where the end leaves a bound object (`CutscenePlayer::~CutscenePlayer` 0x007E10A0, 0x007E1381..0x007E1553).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EndPlace {
    /// Where it was bound (0x007E1513..0x007E154E): an object the record puts back, and a placeable whatever the record
    /// says.
    Bound,
    /// Where it stands now (`SetPosition` with its own place, 0x007E1503): a creature something moved during the cut (a
    /// script's jump), its place or facing no longer exactly the record's.
    Current,
    /// Its actor's final place on the stage, facing that place's turn flattened (0x007E1402..0x007E14CA): a creature
    /// still exactly where it was bound. Only here are its attached areas of effect carried along (`CCCreature::
    /// ReattachAreasOfEffect` 0x006B3070, CALL at 0x007E14FC).
    Stage { position: Vec3, facing: f32 },
}

impl EndPlace {
    /// The position to set at teardown and the facing to write, if the object should turn.
    pub fn destination(self, record: &BindRecord, current: &Place) -> (Vec3, Option<f32>) {
        match self {
            Self::Bound => (record.position, Some(record.facing)),
            Self::Current => (current.position, None),
            Self::Stage { position, facing } => (position, Some(facing)),
        }
    }
}

/// One cutscene being played.
#[derive(Clone, Debug)]
pub struct CutscenePlayer {
    name: String,
    holder: Holder,
    state: PlayerState,
    clock: Clock,
    run_time: f32,
    end_script: String,
    animatic: String,
    play_until_voice: bool,
    /// The skip markers' start times, ascending (+0x190).
    skip_markers: Vec<f32>,
    /// Skipped to its end by the player's skip (+0x1B4): as the cut is let go its sounds stop instead of playing out,
    /// and its faces' fades are cancelled.
    skipped_to_end: bool,
    /// Skipped at or past its run time (+0x119, set by `Skip`, cleared by `Start`): a face still playing keeps its
    /// voice as the cut is let go.
    played_through: bool,
    /// The stage every actor's place goes through: position and orientation (+0xA0, +0xB0); the identity for a script's
    /// cut.
    stage: (Vec3, Quat),
    /// The objects bound, in the order bound (+0xEC).
    binds: Vec<BindRecord>,
}

/// Whether a skip marker's constructor puts its start among the player's (`ActionSkipMarker::ActionSkipMarker`
/// 0x007DCC60): in a cut whose run time is 0 (`FLDZ; FCOMP [player+8]`, taken on equal alone, 0x007DCC9A..0x007DCCB8)
/// every marker is kept, and otherwise only one whose start is before the run time (`FLD` the run time, `FLD` the
/// start, `FCOMPP; TEST AH, 5; JP` at 0x007DCCBA..0x007DCCC7: kept on "below" alone, so a marker at the run time, past
/// it, or with either not a number is not). `Load` (0x007E1910) reads the run time (field 5000) before it makes the
/// actors, so the constructors see it.
pub fn keeps_skip_marker(run_time: f32, start: f32) -> bool {
    run_time == 0.0 || start < run_time
}

impl CutscenePlayer {
    /// A player of a loaded cut (`CutscenePlayer::CutscenePlayer` 0x007E26E0 then `Load` 0x007E1910), its actors not
    /// yet bound. `skip_markers` are its `SkipMarker` actions' starts, in any order: each is kept or not as its
    /// constructor decides ([`keeps_skip_marker`]).
    pub fn new(
        name: String,
        header: CutHeader,
        holder: Holder,
        stage: (Vec3, Quat),
        mut skip_markers: Vec<f32>,
    ) -> Self {
        let fps = if header.fps == 0 {
            super::DEFAULT_FPS
        } else {
            header.fps
        };
        skip_markers.retain(|&start| keeps_skip_marker(header.run_time, start));
        skip_markers.sort_by(f32::total_cmp);
        Self {
            name,
            holder,
            state: PlayerState::Bound,
            clock: Clock::new(fps as f32, header.run_time),
            run_time: header.run_time,
            end_script: header.end_script,
            animatic: header.animatic,
            play_until_voice: header.play_until_voice,
            skip_markers,
            skipped_to_end: false,
            played_through: false,
            stage,
            binds: Vec::new(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn holder(&self) -> Holder {
        self.holder
    }

    pub fn is_line_cut(&self) -> bool {
        matches!(self.holder, Holder::Line { .. })
    }

    pub fn state(&self) -> PlayerState {
        self.state
    }

    pub fn is_over(&self) -> bool {
        self.state == PlayerState::Over
    }

    pub fn clock(&self) -> &Clock {
        &self.clock
    }

    /// The time shown, seconds of the cut.
    pub fn time(&self) -> f32 {
        self.clock.time()
    }

    pub fn run_time(&self) -> f32 {
        self.run_time
    }

    pub fn stage(&self) -> (Vec3, Quat) {
        self.stage
    }

    pub fn skipped_to_end(&self) -> bool {
        self.skipped_to_end
    }

    pub fn played_through(&self) -> bool {
        self.played_through
    }

    /// The end script a script's cut runs as its mode is left (`GetEndScript` 0x00691CF0); none for a line's cut or a
    /// file with none.
    pub fn end_script(&self) -> Option<&str> {
        (self.holder == Holder::Script && !self.end_script.is_empty()).then_some(self.end_script.as_str())
    }

    /// `CutscenePlayer::Start` (0x007CD0D0): the running bit set and the played-through byte cleared.
    pub fn start(&mut self) {
        if self.state == PlayerState::Bound {
            self.state = PlayerState::Started;
        }
        self.played_through = false;
    }

    /// `CutscenePlayer::Update` (0x007E3D30) by `dt`, the frame clock's seconds. Started, a cut with a movie of its own
    /// hands it to the movie mode (`ForScript_PlayMovie` 0x006DC680, the name with ".bik", with no test for a '.') and
    /// is over (state 7); any other plays. Playing, the clock moves and the step answers; at the last frame a script's
    /// cut skips itself and answers false in the same update.
    pub fn update(&mut self, dt: f32, world: &mut World) -> PlayerUpdate {
        self.update_with_movie(dt, |movie| world.play_movie(movie))
    }

    /// Advance playback, passing the movie name to `play_movie` if an animatic starts.
    pub fn update_with_movie(&mut self, dt: f32, play_movie: impl FnOnce(&str)) -> PlayerUpdate {
        match self.state {
            PlayerState::Bound => PlayerUpdate::Waiting,
            PlayerState::Over => PlayerUpdate::Over,
            PlayerState::Started if !self.animatic.is_empty() => {
                self.state = PlayerState::Over;
                play_movie(&format!("{}{}", self.animatic, super::actions::MOVIE_EXTENSION));
                PlayerUpdate::Movie
            }
            PlayerState::Started | PlayerState::Playing => {
                self.state = PlayerState::Playing;
                let step = self.clock.update(dt);
                if self.clock.has_ended() && self.holder == Holder::Script {
                    self.skip();
                }
                PlayerUpdate::Step {
                    step,
                    over: self.is_over(),
                }
            }
        }
    }

    /// `CutscenePlayer::SeekToNextSkipMarker` (0x007CF2E0): the next update jumps to the first skip marker the seconds
    /// have not reached; false where none is left.
    pub fn seek_to_next_skip_marker(&mut self) -> bool {
        self.clock.seek_to_next_skip_marker(&self.skip_markers)
    }

    /// `CutscenePlayer::Skip` (0x007CD0F0): the running bit cleared and the cut over (state 7), its played-through byte
    /// set where the time shown has reached the run time (equal included). Nothing clears that byte but `Start`.
    pub fn skip(&mut self) {
        self.state = PlayerState::Over;
        if self.run_time <= self.clock.time() {
            self.played_through = true;
        }
    }

    /// The player's skip to its end (the byte +0x1B4 set, then `Skip`): what the cutscene mode's skip does with no
    /// marker left (0x00691E32, 0x00691E3F), and the dialogue's skip of a line's cut (0x0068DCCE).
    pub fn skip_to_end(&mut self) {
        self.skipped_to_end = true;
        self.skip();
    }

    /// The skipped-to-end byte (+0x1B4) alone, as the dialogue's skip sets it on a line's cut it passes (0x0068DCCE).
    pub fn mark_skipped_to_end(&mut self) {
        self.skipped_to_end = true;
    }

    /// `CutscenePlayer::IsFinished` (0x007CD290): its last frame reached, and for a cut that plays until its voice
    /// completes, no line still speaking.
    pub fn is_finished(&self, speaking: bool) -> bool {
        is_finished(self.clock.has_ended(), self.play_until_voice, speaking)
    }

    /// Whether the end puts `object` back where it was bound (`Actor::Bind` 0x007E36B0, 0x007E3815..0x007E3832): always
    /// in a script's cut; in a line's only the party leader, and only under stage-at-current-location.
    pub fn puts_back(&self, leader: u32, object: u32) -> bool {
        match self.holder {
            Holder::Script => true,
            Holder::Line { stage_at_speaker } => stage_at_speaker && leader == object,
        }
    }

    /// A world object bound to an actor (`BindObjectToActor` 0x007E30B0 appends the record to +0xEC).
    pub fn bind(&mut self, record: BindRecord) {
        self.binds.push(record);
    }

    /// The objects bound, in the order bound.
    pub fn binds(&self) -> &[BindRecord] {
        &self.binds
    }

    /// Where the end leaves a bound object, by its record (`CutscenePlayer::~CutscenePlayer` 0x007E10A0): none for an
    /// object that is gone or is neither a creature nor a placeable, which the end passes by (0x007E1359).
    pub fn end_place(&self, world: &World, record: &BindRecord) -> Option<EndPlace> {
        self.end_place_for(world.get(record.object)?.kind, world.place(record.object)?, record)
    }

    /// Resolve the teardown destination from the bound object's kind and current place.
    pub fn end_place_for(&self, kind: ObjectType, at: &Place, record: &BindRecord) -> Option<EndPlace> {
        match kind {
            ObjectType::Placeable => Some(EndPlace::Bound),
            ObjectType::Creature if record.put_back => Some(EndPlace::Bound),
            // `Vector3::Equals` (0x004D4EB0) of the place, then of the facing: exact.
            ObjectType::Creature if (at.position, at.facing()) != (record.position, record.facing) => {
                Some(EndPlace::Current)
            }
            ObjectType::Creature => {
                let (position, facing) = stage_end_place(self.stage, record.final_position, record.final_orientation);
                Some(EndPlace::Stage { position, facing })
            }
            _ => None,
        }
    }

    /// The bound object set at its end place ([`Self::end_place`]; `CutscenePlayer::~CutscenePlayer` 0x007E10A0,
    /// daodecomp CutscenePlayer.cpp:475-518): its place through `CCObject::SetPosition(p, true)` (0x00695540,
    /// [`crate::world::placement::set_position`]), then the facing the end gives it: the record's for an object put
    /// back, its stage end place's for a creature sent there, none for one left where it stands. So the only snap is
    /// SetPosition's own: a creature's `OnPositionChanged` (0x006B5EF0) snaps a place more than 0.05 squared from its
    /// controller, which the cut never moved (it moves the model's AnimBase: `Actor::GetPosition` and
    /// `SetOrientation`), so a creature sent to its stage end place is snapped and one put back or left where a script
    /// put it is not; a placeable's (`CCPlaceable::OnPositionChanged` 0x0074BB70) only updates its room, and it is put
    /// back exactly.
    pub fn place_at_end(&self, world: &mut World, tables: &dyn Data, record: &BindRecord) -> Option<EndPlace> {
        let at = world.place(record.object)?;
        let place = self.end_place_for(world.get(record.object)?.kind, at, record)?;
        let (position, facing) = place.destination(record, at);
        crate::world::placement::set_position(world, tables, record.object, position, true);
        if let Some(facing) = facing
            && let Some(o) = world.place_mut(record.object)
        {
            o.set_facing(facing);
        }
        Some(place)
    }
}

/// The world place and bearing of an actor's final place on the stage (0x007E1402..0x007E14CA): the stage's position
/// plus the final position turned by the stage's orientation; the forward axis (0, 1, 0) turned by stage x final
/// orientation, its z dropped, as a bearing (`Vector3::ToAngle` 0x004EE570).
fn stage_end_place(stage: (Vec3, Quat), final_position: Vec3, final_orientation: Quat) -> (Vec3, f32) {
    let (stage_position, stage_orientation) = stage;
    let forward = (stage_orientation * final_orientation).rotate(Vec3::Y);
    (
        set_stage_place(final_position, stage_position, stage_orientation),
        Vec3::new(forward.x, forward.y, 0.0).to_angle(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a cut resource of `len` bytes headed `head` (the rest zero).
    fn cut_bytes(head: &[u8], len: usize) -> Vec<u8> {
        let mut data = head.to_vec();
        data.resize(len, 0);
        data
    }

    /// Fixture: a header of `run_time` seconds at 10 frames a second, with an end script.
    fn header(run_time: f32) -> CutHeader {
        CutHeader {
            fps: 10,
            run_time,
            end_script: "end".into(),
            ..Default::default()
        }
    }

    /// Fixture: a player at the origin with no skip markers, not yet started.
    fn unstarted(name: &str, header: CutHeader, holder: Holder) -> CutscenePlayer {
        CutscenePlayer::new(name.into(), header, holder, (Vec3::ZERO, Quat::IDENTITY), Vec::new())
    }

    /// Fixture: a started script's cut of `run_time` seconds with these skip markers.
    fn script_cut(run_time: f32, markers: Vec<f32>) -> CutscenePlayer {
        let mut p = CutscenePlayer::new(
            "cut".into(),
            header(run_time),
            Holder::Script,
            (Vec3::ZERO, Quat::IDENTITY),
            markers,
        );
        p.start();
        p
    }

    /// 0x007E29ED, 0x007E2A1C, 0x007E2A1E, 0x007E2A26: no resource, one of 0x1C bytes or fewer, or one not headed `GFF
    /// V4.0` byte for byte makes no player; a cut that requires an area makes none with no area current (0x007E1A14),
    /// one that does not makes one.
    #[test]
    fn a_cut_loads_only_as_a_gff4_file_with_its_area() {
        let good = cut_bytes(b"GFF V4.0", 0x1D);
        assert!(!loads(None, || false, true), "not found");
        assert!(
            !loads(Some(cut_bytes(b"GFF V4.0", 0x1C).as_slice()), || false, true),
            "header only"
        );
        for head in [b"GFF V4.1", b"gff V4.0", b"GFF v4.0", b"ERF V4.0", b"GFFV4.0 "] {
            assert!(
                !loads(Some(cut_bytes(head, 0x40).as_slice()), || false, true),
                "{head:?}"
            );
        }
        assert!(loads(Some(good.as_slice()), || true, true));
        assert!(
            !loads(Some(good.as_slice()), || true, false),
            "requires an area, none current"
        );
        assert!(loads(Some(good.as_slice()), || false, false), "requires none");
    }

    /// `Skip` 0x007CD0F0: the played-through byte (+0x119) is set where the time shown has reached the run time, equal
    /// included, and not where it is short of it; nothing but `Start` clears it.
    #[test]
    fn a_skip_marks_played_through_only_at_or_past_the_run_time() {
        let mut world = World::default();
        let mut early = script_cut(10.0, Vec::new());
        early.update(0.0, &mut world);
        early.skip();
        assert!(early.is_over() && !early.played_through(), "skipped early");
        let mut ended = script_cut(0.5, Vec::new());
        for _ in 0..3 {
            ended.update(0.5, &mut world);
        }
        assert!(
            ended.is_over() && ended.played_through(),
            "skipped by its own end, at the run time"
        );
        ended.start();
        assert!(!ended.played_through(), "Start clears it");
    }

    /// `Update` 0x007E3D30: a script's cut is over in the update that reaches its last frame; a line's holds and plays
    /// on.
    #[test]
    fn a_scripts_cut_ends_at_its_last_frame_and_a_lines_holds() {
        let mut world = World::default();
        let mut script = script_cut(0.5, Vec::new());
        let mut line = unstarted(
            "line",
            header(0.5),
            Holder::Line {
                stage_at_speaker: false,
            },
        );
        line.start();
        for _ in 0..2 {
            script.update(0.5, &mut world);
            line.update(0.5, &mut world);
        }
        assert!(matches!(
            script.update(0.5, &mut world),
            PlayerUpdate::Step { over: true, .. }
        ));
        assert_eq!(script.update(0.5, &mut world), PlayerUpdate::Over);
        assert!(matches!(
            line.update(0.5, &mut world),
            PlayerUpdate::Step { over: false, .. }
        ));
        line.update(0.5, &mut world);
        assert!(line.time() > 0.5 && !line.is_over(), "held, running on");
    }

    /// `Update` 0x007E3D30, state 2 (0x007E421A-0x007E427E): a cut with a movie of its own hands it to the movie mode
    /// once, filed and not switched, with no step; every update after answers false. A cut not started waits.
    #[test]
    fn a_cut_with_its_own_movie_hands_it_over_once() {
        let mut world = World::default();
        let before = world.game_mode_controller().mode();
        let mut p = unstarted(
            "cut",
            CutHeader {
                animatic: "intro".into(),
                ..header(10.0)
            },
            Holder::Script,
        );
        assert_eq!(p.update(0.1, &mut world), PlayerUpdate::Waiting);
        p.start();
        assert_eq!(p.update(0.1, &mut world), PlayerUpdate::Movie);
        assert_eq!(world.interface().movies, vec!["intro.bik".to_owned()]);
        assert!(world.game_mode_controller().request_waiting());
        assert_eq!(world.game_mode_controller().mode(), before, "filed, not switched");
        assert_eq!(p.update(0.1, &mut world), PlayerUpdate::Over);
        assert_eq!(world.interface().movies.len(), 1, "asked for once");
        assert!(!p.clock().has_ended(), "the movie is not the clock's end");
    }

    /// `Actor::Bind` 0x007E36B0 (0x007E37EF..0x007E3837): every object of a script's cut is put back; in a line's cut
    /// only the party leader, under stage-at-current-location.
    #[test]
    fn a_scripts_cut_puts_every_object_back_and_a_line_only_its_staged_leader() {
        let at = |stage_at_speaker| unstarted("c", header(1.0), Holder::Line { stage_at_speaker });
        assert!(script_cut(1.0, Vec::new()).puts_back(1, 2));
        assert!(at(true).puts_back(2, 2));
        assert!(!at(true).puts_back(1, 2), "not the leader");
        assert!(!at(false).puts_back(2, 2), "the leader, not staged at the speaker");
    }

    /// A world with an area and one object of `kind` at `at` facing `facing`.
    fn one(kind: ObjectType, at: Vec3, facing: f32) -> (World, u32) {
        let mut w = World::default();
        let module = w.module();
        let area = w.add(ObjectType::Area, "area", "area", module, Vec3::ZERO);
        let o = w.add(kind, "o", "o", area, at);
        w.place_mut(o).unwrap().set_facing(facing);
        (w, o)
    }

    fn record(w: &World, o: u32, put_back: bool) -> BindRecord {
        let object = w.place(o).unwrap();
        BindRecord {
            object: o,
            position: object.position,
            facing: object.facing(),
            final_position: Vec3::new(10.0, 0.0, 0.0),
            final_orientation: Quat::IDENTITY,
            put_back,
        }
    }

    /// 0x007E1359: an object neither a creature nor a placeable, or gone, is passed by.
    #[test]
    fn the_end_passes_by_an_object_neither_creature_nor_placeable() {
        let p = script_cut(1.0, Vec::new());
        for kind in [ObjectType::Item, ObjectType::Waypoint, ObjectType::Trigger] {
            let (w, o) = one(kind, Vec3::ZERO, 0.0);
            assert_eq!(p.end_place(&w, &record(&w, o, true)), None, "{kind:?}");
        }
        let (w, o) = one(ObjectType::Creature, Vec3::ZERO, 0.0);
        let gone = BindRecord {
            object: o + 1000,
            ..record(&w, o, false)
        };
        assert_eq!(p.end_place(&w, &gone), None);
    }

    /// 0x007E138B, 0x007E1513: a placeable goes back whatever its record; a creature goes back where the record puts it
    /// back, moved or not; one not put back goes to its stage end place unmoved, and stays where it stands moved
    /// (0x007E13D5, 0x007E13FC: the place, then the facing, exactly).
    #[test]
    fn the_end_place_of_each_kind_of_bound_object() {
        let p = script_cut(1.0, Vec::new());
        let at = Vec3::new(1.0, 2.0, 3.0);
        let (mut w, placeable) = one(ObjectType::Placeable, at, 90.0);
        let kept = record(&w, placeable, false);
        w.place_mut(placeable).unwrap().position = Vec3::ZERO;
        assert_eq!(p.end_place(&w, &kept), Some(EndPlace::Bound));
        let (mut w, c) = one(ObjectType::Creature, at, 45.0);
        let put_back = record(&w, c, true);
        let kept = record(&w, c, false);
        assert_eq!(
            p.end_place(&w, &kept),
            Some(EndPlace::Stage {
                position: Vec3::new(10.0, 0.0, 0.0),
                facing: 0.0
            })
        );
        w.place_mut(c).unwrap().position = Vec3::new(1.0, 2.0, 4.0);
        assert_eq!(p.end_place(&w, &put_back), Some(EndPlace::Bound));
        assert_eq!(p.end_place(&w, &kept), Some(EndPlace::Current), "moved");
        w.place_mut(c).unwrap().position = at;
        w.place_mut(c).unwrap().set_facing(55.0);
        assert_eq!(p.end_place(&w, &kept), Some(EndPlace::Current), "turned");
    }

    /// `~CutscenePlayer` 0x007E10A0 (CutscenePlayer.cpp:475-518) sets each place through `SetPosition(p, true)`
    /// 0x00695540 alone: a creature sent to its stage end place, far from the controller the cut never moved, is
    /// snapped to the ground (`CCCreature::OnPositionChanged` 0x006B5EF0); a creature put back stands where it was
    /// bound, and a placeable (`CCPlaceable::OnPositionChanged` 0x0074BB70, its room only) goes back exactly, whatever
    /// the ground under it.
    #[test]
    fn place_at_end_0x007e10a0_snaps_only_a_creature_sent_to_its_stage_end_place() {
        const GROUND: crate::test_support::Collision = crate::ai::pathfinding::contract_support::flat_ground(2.0);
        let p = script_cut(1.0, Vec::new());
        let above = Vec3::new(1.0, 2.0, 5.0);
        let (mut w, c) = one(ObjectType::Creature, above, 45.0);
        w.activity_mut(c).unwrap().active = true;
        let sent = record(&w, c, false);
        assert!(matches!(
            p.place_at_end(&mut w, &GROUND, &sent),
            Some(EndPlace::Stage { .. })
        ));
        assert_eq!(
            w.place(c).unwrap().position,
            Vec3::new(10.0, 0.0, 2.0),
            "snapped at its stage end place"
        );
        assert!(w.place(c).unwrap().facing().abs() < 1e-4);

        let (mut w, c) = one(ObjectType::Creature, above, 45.0);
        w.activity_mut(c).unwrap().active = true;
        let put_back = record(&w, c, true);
        assert_eq!(p.place_at_end(&mut w, &GROUND, &put_back), Some(EndPlace::Bound));
        assert_eq!(
            w.place(c).unwrap().position,
            above,
            "put back where it was bound, unsnapped"
        );
        assert!((w.place(c).unwrap().facing() - put_back.facing).abs() < 1e-4);

        let (mut w, placeable) = one(ObjectType::Placeable, above, 90.0);
        let kept = record(&w, placeable, false);
        w.place_mut(placeable).unwrap().position = Vec3::ZERO;
        w.place_mut(placeable).unwrap().set_facing(0.0);
        assert_eq!(p.place_at_end(&mut w, &GROUND, &kept), Some(EndPlace::Bound));
        assert_eq!(w.place(placeable).unwrap().position, above, "a placeable back exactly");
        assert!((w.place(placeable).unwrap().facing() - kept.facing).abs() < 1e-4);
    }

    /// 0x007E142D..0x007E14A5: the stage end place is the stage's place plus the final place turned by the stage; the
    /// facing is the bearing of the forward axis turned by stage x final orientation with its z dropped, so a pitch
    /// adds nothing.
    #[test]
    fn the_stage_end_place_is_on_the_stage_and_its_facing_flat() {
        let quarter_z = Quat::from_xyzw(
            0.0,
            0.0,
            std::f32::consts::FRAC_1_SQRT_2,
            std::f32::consts::FRAC_1_SQRT_2,
        );
        let pitch = 30f32.to_radians() / 2.0;
        let pitched = Quat::from_xyzw(pitch.sin(), 0.0, 0.0, pitch.cos());
        let (at, facing) = stage_end_place(
            (Vec3::new(100.0, 0.0, 5.0), quarter_z),
            Vec3::new(10.0, 0.0, 2.0),
            pitched,
        );
        let want = Vec3::new(100.0, 10.0, 7.0);
        assert!((at.x - want.x).abs() < 1e-4 && (at.y - want.y).abs() < 1e-4 && (at.z - want.z).abs() < 1e-4);
        assert!((facing - 90.0).abs() < 1e-3, "{facing}");
        let (at, facing) = stage_end_place(
            (Vec3::new(1.0, 2.0, 3.0), Quat::IDENTITY),
            Vec3::new(10.0, 0.0, 0.0),
            quarter_z,
        );
        assert_eq!(at, Vec3::new(11.0, 2.0, 3.0));
        assert!((facing - 90.0).abs() < 1e-3, "{facing}");
    }

    /// `Update` 0x007E3D30 (`operator+` at 0x007E424D): the cut's own movie always takes ".bik", even where its name
    /// holds a '.', unlike a movie action's (`action_play_movie`).
    #[test]
    fn the_cuts_own_movie_always_takes_bik() {
        let mut world = World::default();
        let mut p = unstarted(
            "cut",
            CutHeader {
                animatic: "intro.bik".into(),
                ..header(10.0)
            },
            Holder::Script,
        );
        p.start();
        p.update(0.1, &mut world);
        assert_eq!(world.interface().movies, vec!["intro.bik.bik".to_owned()]);
        assert_eq!(
            crate::conversation::cutscene::actions::action_play_movie("intro.bik"),
            "intro.bik"
        );
    }
}
