//! Cutscenes (issue #29), played as lib-agent-2 read the engine's player (DAOLib dev/CUTSCENES.md
//! and its reading of 2026-10-18, "A cutscene as the engine plays it"; the .cut is core's
//! cutscene::CutsceneOf through the shim).
//!
//! A script's cutscene (LoadCutscene, `World.cutscene`) plays in cutscene mode (5); a conversation
//! line's cut plays in dialogue mode (4), for the line shown (dialogue.rs). Both are the same player:
//!
//! - The clock (0x007E3D30, core's `cutscene::Clock`): seconds accumulate from the third update on, and are shown as the
//!   nearest of the cut's frames, t = round(acc FPS) / FPS (CutsceneFPS, 30 where the file has none).
//!   At the last frame (FPS times the run time, truncated) the cut has ended; a line's cut, held at its end, runs on past it.
//! - The actors are bound in the player's list order after the henchmen and the crust actors were moved to its end, and stepped
//!   in that list sorted by what each depends on (core's `cutscene::bind_order` and `step_order`).
//! - An action is live within 1e-4 s of its interval, its local time t - start. Every action's start
//!   and stop in (prev, t] is stepped through in turn (0x007DD4C0): so an action that has stopped
//!   was last updated at its stop, and an instant one (a camera cut, a line) holds from its start
//!   until the next of its kind. Each actor carries its state from step to step (`Playing::run_to`, `step_times`,
//!   `advance_actor`): at each of those times its live actions run by category, in file order within it
//!   (0x007DA1E0), so what a stopped action last set stays, and one that adds to the place (AutoAdjustHeight) adds at each update.
//! - A curve is sampled at the cut's own time (0x007D2440) by core's cutscene::ValueAt through the
//!   shim (`CutsceneCurve::value_at`, DAOLib #184): no vertices its base, clamped before the first and
//!   after the last, a vertex's own value within 1e-4 of it; between, the transition's type 1 linear,
//!   2 step, 0 a 2-D cubic Bezier through absolute (time, value) controls (0x007CCDF0, 0x007CCEF0).
//!   Paragon's own sampler gave the same values over 2,605 curves of 40 cutscenes (323,733 samples,
//!   no difference) and was removed (#252).
//! - A position track (17) puts its actor at S.p + R(S.q)(O.p + R(O.q) c), an orientation track
//!   (18) turns it S.q O.q Rz(c0) Rx(c1) Ry(c2), in degrees; S the stage, O the actor's origin. A
//!   script's cutscene has no stage (identity: the world's frame); a line's is the area's StageList
//!   entry of the line's ConversationStageName nearest the hero (its yaw alone), where the cut names
//!   a stage, or with StageAtCurrentLocation the speaker's place, facing the hero.
//! - An actor with a mapping tag drives the area's creature of that tag (LoadCutscene's replacement
//!   first): at binding it is made active and shown, the module is sent
//!   EVENT_TYPE_CREATURE_ENTERS_DIALOGUE (86), and its commands are cleared (0x007F2460); it is
//!   held from its own update (World.frozen) while it acts. An actor with none (or a tag not found)
//!   is a figure of its own (level.rs's `draw_figures`): its CreatureResRef assembled, or its model;
//!   no object, no AI.
//! - An animation (4) is a node of the cut's own blend tree (CutsceneBlendtree, by the action's
//!   name), played at speed x (tLocal capped at its length less 1 ms) + offset, weighted by its
//!   curve 0 over 100; the actor's pose clip (pose_<CutsceneActorPose>, from the same tree) fills
//!   what the weights leave. There is no cross-fade of the engine's own.
//! - The camera is the actor the last MakeActiveCamera (11) named, a hard cut, looking along its
//!   +y with +z up, driven unsmoothed; re-aimed at its CutsceneCameraTarget where it has one (yaw
//!   and pitch, its roll kept). Its CameraFOV (13) over the screen's aspect is the vertical field
//!   (0x007CDC90).
//! - A movie (APBM, 42) goes to the video player at its start (video.rs, #94), the cut's clock going on under it; a
//!   script cutscene's spoken line (23) plays its voice (audio.rs's Cutscene slot, its face from creature/face.rs); its subtitle
//!   shows from its start until the next line or the end, for there is no duration without the
//!   voice. The clock never waits for a voice.
//! - A script's cutscene ends at its last frame, or skipped (Space or Escape) to its next skip
//!   marker (47) first and only then to its end (0x00691D60). Its creatures go back to where they
//!   were bound and are released (ReleaseLookAt 0x007F2800), its end script (CutsceneEndScript) runs on no object with the
//!   world still held and the mode still 5 (0x006925E9), and then the controller takes the next mode (`finish`).
//! - A line's cut holds its last frame until the conversation's next line; the replies wait for
//!   the line's timer (RunTime - 0.3 s; dialogue.rs's `RepliesHeld`), and Space seeks to its next
//!   skip marker, else offers them at once (0x0068DC10). Its end script never runs. As it is let
//!   go each creature a track moved is left at its FinalPos and FinalOri on the stage, flattened
//!   (the hero, with StageAtCurrentLocation, back where it was; 0x007E10A0).
//! - A stage place (JumpToPlace, 25) puts its actor at the .stg's place of its tag on the stage
//!   (0x007DC720), on the ground, facing the place's turn or its look-at place; a stage camera
//!   (JumpToCamera, 24, 0x007DF2F0) puts its camera actor at the .stg's camera of its tag, with that
//!   camera's turn and field of view. The .stg is core's stage::StageOf, read when a line's cut
//!   names one (CutsceneStageResRef); without it FinalPos and FinalOri stand for a place.
//!
//! - While it lasts the area is suspended (world/rooms.rs, render/vfx/emitter.rs: 0x0067C980), its LOD origin is the cut's own
//!   ([`Playing::lod_position`]), and a follower's animations are cut down by table 289 (0x007E33C0). Its mode's Enter also
//!   clears type-2 effects' visuals in the area (0x007F2FF0, core's `World::switch_mode`): type 2 is the engine's own
//!   interactive shimmer (`CCObject::AddInteractiveEffect` 0x0069B900 adds it, innate), which Paragon draws from a derived
//!   state (core `shows_creature_interactive_effect`), not as an effect.
//!
//! Not yet: a stage camera's LookingFrom and LookingAt targets; links to another actor (27),
//! cloth physics (36) (carried from core, with nothing to act on); a BlendGad clip's travel
//! (the blend list, 0x007D8240); effects'
//! models (fxm_, fxa_: #28); the clips' events.
//!
//! The screen over a script's cutscene is the Conversation scene (conversation.gfx: its two bars and its NPC line, which
//! observes `Cutscene.SubtitleText`), not the Cutscene scene (0x05, cutscene.gfx): GameModeCutscene's enter shows scene 4
//! (the GUI's slot 0x88, 0x00610860) and its leave hides it (slot 0x8C, 0x00610870); seen in play. gui.rs plays it in
//! modes 4 and 5; without that movie, bars and a text of Paragon's own stand in for it here.

use crate::conversation::participants::{
    Participants, Released as LetGo, admit, bind_effects, erase, let_go, release_effects,
};
use crate::creature::clipset::ClipSet;
use crate::scripting::{ScriptCache, ScriptObject, ScriptWorld};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use daolib_sys::{ConversationLine, Cutscene, CutsceneAction, CutsceneActor};

use paragon_core::animation::quat::Quat as CoreQuat;
use paragon_core::cutscene::{self as rules, ActionKind, DEFAULT_FPS, HENCHMAN_TARGET, NEAR};
/// The field of view of a camera with no CameraFOV, in degrees (a conversation's camera's, 0x0068D74E).
const DEFAULT_FOV: f32 = 40.0;
/// An actor's height with no appearance (0x00B0F44C), and what the lift counts from.
const DEFAULT_HEIGHT: f32 = 1.75;
/// The lift of a creature-driving actor's sound emitter when its creature has no appearance record (0x007CF53D loads 0.9 from 0x00AF91D0).
const EMITTER_LIFT_NO_RECORD: f32 = 0.9;
/// The share of its appearance record's height (record +0x64, `GetHeight` 0x007CE5E0) that lift is otherwise (the `* 0.5` at 0x007CF552, constant 0x00AE70F8).
const EMITTER_LIFT_OF_HEIGHT: f32 = 0.5;
/// The action types played here.
const ANIMATION: u8 = ActionKind::PlayAnimation as u8;
const ACTIVE_CAMERA: u8 = ActionKind::MakeActiveCamera as u8;
const CAMERA_FOV: u8 = ActionKind::CameraFov as u8;
const POSITION: u8 = ActionKind::MoveSpline as u8;
const ORIENTATION: u8 = ActionKind::Rotate as u8;
const SPEAK_LINE: u8 = ActionKind::SpeakLine as u8;
/// ActionAnimateFace (vtable 0xB232E0, constructor 0x007DD1B0, update 0x007CE9A0): the face animation of a line on the
/// actor, "<Text strref>_m" (0x007DD298-0x007DD2BE), begun once at its start and run to its own end: its stop is set to
/// 1e10 (0x007DD35F). Its head move (field 5564, CutsceneActionSpeakLineFaHeadMove) is the face player's level, 0 or 1
/// (0x007CEA24..0x007CEA38; DAOLib 69d990e): the face never loops and seeks with the cut.
const ANIMATE_FACE: u8 = ActionKind::AnimateFace as u8;
const JUMP_TO_PLACE: u8 = ActionKind::JumpToPlace as u8;
const JUMP_TO_CAMERA: u8 = ActionKind::JumpToCamera as u8;
const SKIP_MARKER: u8 = ActionKind::SkipMarker as u8;
const PLAY_MOVIE: u8 = ActionKind::PlayMovie as u8;
/// The ducking event a cut's movie plays as it starts: the string built at 0x007CE7D0 for `ForScript_PlaySound` (CALL 0x007CE7F3).
const ON_MOVIE_DUCKING: &str = "audio_categories/ducking/OnMovie";
/// ActionSound (`ACSP`, vtable 0x00B231F0; ctor 0x007DA670, update 0x007D3100, dtor 0x007D91A0): an FMOD event by its path.
const SOUND: u8 = ActionKind::Sound as u8;
const FRAME_BUFFER_EFFECT: u8 = ActionKind::FrameBufferEffect as u8;
/// ActionHeadtracking (`ACHT`, ctor 0x007DA820, update 0x007D0D00): the actor's look-at turned toward another actor.
const HEADTRACKING: u8 = ActionKind::Headtracking as u8;
/// ActionAutoAdjustHeight (constructor 0x007DD0D0, update 0x007D1280): each update while live its actor's place goes up by
/// the party leader's height less 1.75, read once at the cut's start, from wherever it stands then. So over a track, which
/// sets the place afresh each step, it is that lift once; with no track under it, it climbs each update, as the engine's does.
const AUTO_ADJUST_HEIGHT: u8 = ActionKind::AutoAdjustHeight as u8;
/// ActionChangeVisibility (update 0x007D44C0, Reset 0x007D44D0): every live update `Actor::SetVisible(visible)` (0x007D4220),
/// field 5680 (core's `visible`); nothing restores it until the action is reset or the cut let go.
const CHANGE_VISIBILITY: u8 = ActionKind::ChangeVisibility as u8;
/// ActionDrawWeapon (update 0x007D1210, Reset 0x007D1260): slot 3 (the main hand) and slot 4 (the off hand) each attached to its
/// drawn node (WearR/WearL when sheathed) by the base item's column (table 6), every live update; fields 5730 and 5731.
const DRAW_WEAPON: u8 = ActionKind::DrawWeapon as u8;
/// ActionShake (`ASHK`, constructor 0x007DA990, update 0x007D0ED0), ActionSnapToWalkmesh (update 0x007CCD50), ActionSetGore (update
/// 0x007CFCA0) and ActionSetFog (update 0x007CE6F0). LinkToActor (27, 0x007D3CF0) and TogglePhysics (36, 0x007CFC90) are carried by core and the shim but have nothing here to act
/// on (no cloth switch); LinkToActor is [`drive_links`].
/// ActionLinkToActor (`ALNK`, update 0x007D3CF0, Unlink 0x007D1150, Reset 0x007D35F0): the actor's model on another actor's node.
const LINK_TO_ACTOR: u8 = ActionKind::LinkToActor as u8;
const SHAKE: u8 = ActionKind::Shake as u8;
/// The light actions, each `Actor::SetLight*` on the point lights of the actor's model every live update (DAOLib
/// dev/CUTSCENES.md): radius (update 0x007D3520), intensity (0x007D3550), colour (0x007D3580).
const LIGHT_RADIUS: u8 = ActionKind::LightRadius as u8;
const LIGHT_INTENSITY: u8 = ActionKind::LightIntensity as u8;
const LIGHT_COLOUR: u8 = ActionKind::LightColor as u8;
const SNAP_TO_WALKMESH: u8 = ActionKind::SnapToWalkmesh as u8;
const SET_GORE: u8 = ActionKind::SetGore as u8;
const SET_FOG: u8 = ActionKind::SetFog as u8;
/// ActionOrientationFollowsCurve (update 0x007CFD60): the actor turned to the heading of the velocity its position track
/// (MoveSpline, 0x007D32F0) last stored, FromYawPitchRoll(ToAngle(v), 0, 0) kept as its base orientation in the stage
/// (SetOrientationInStage, storeBase 1; DAOLib dev/CUTSCENES.md, "The curve's slope").
const ORIENTATION_FOLLOWS_CURVE: u8 = ActionKind::OrientationFollowsCurve as u8;
/// An animation action the follower animation hack took off its actor's list (0x004A62E0 at 0x007E3592), kept in its place
/// so the others' indices stand: of no type played here.
const STRIPPED: u8 = u8::MAX;

pub struct CutscenePlugin;

impl Plugin for CutscenePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Cutscenes>()
            .add_message::<CutsceneSound>()
            .add_message::<crate::render::vfx::PlaceTeleport>()
            .add_systems(Startup, setup_subtitle)
            .add_systems(
                Update,
                (
                    load,
                    follow_dialogue,
                    drive_render_state,
                    prepare,
                    skip,
                    update,
                    drive_links,
                    drive_weapons,
                    drive_gore,
                    hold_replies,
                    show_subtitle,
                    set_fog_override,
                )
                    .chain()
                    .before(crate::conversation::dialogue::DialogueUpdate),
            )
            // A release plays its clip inside `ReleaseLookAt` (0x007F2800), in the call that makes it, and
            // `GameModeController::Update` (0x00641F90) makes them in three places: `SwitchMode` (the dialogue's `Leave` and
            // `Enter`, 0x006910D0, 0x0068FE40) first, `World_Update`'s commands (a script's participant removed), then the
            // mode's own update (`ShowLine`, an abort, the end: 0x0068DDD0). So the clips are played at the end of each of
            // the three places, the first before the client pass.
            .add_systems(
                Update,
                (
                    settle
                        .after(crate::conversation::dialogue::DialogueEntry)
                        .before(crate::creature::update_gate::UpdateGateSet),
                    settle
                        .after(crate::scripting::world_pass::update_creatures)
                        .before(load),
                    settle.after(crate::conversation::dialogue::DialogueSystems),
                ),
            )
            .add_systems(
                PostUpdate,
                (
                    drive_camera.in_set(crate::camera::CameraSystems::Write),
                    drive_frame_effects,
                ),
            );
    }
}

/// The fog the cut has on the atmosphere (the latest SetFog's, none once it is gone), given to the renderer as the call it
/// is in the exe: `ActionSetFog::Update` calls `Graphics::SetFogOverride` (0x005389B0) with its record and
/// `Reset` with none. The cut keeps the latest as its own state, so the call is made where that changes.
fn set_fog_override(
    cutscenes: Res<Cutscenes>,
    mut sent: Local<Option<crate::render::render_path::FogRecord>>,
    mut out: MessageWriter<crate::render::render_path::SetFogOverride>,
) {
    let now = cutscenes
        .playing
        .as_ref()
        .and_then(|p| p.fog)
        .map(|f| crate::render::render_path::FogRecord {
            colour: Vec3::from_array(f.color),
            intensity: f.intensity,
            cap: f.cap,
            zenith: f.zenith,
        });
    if now != *sent {
        *sent = now;
        out.write(crate::render::render_path::SetFogOverride(now));
    }
}

/// A cutscene's sound action (ACSP) started, the cut's sounds stopped by a seek's reset, or the cut let go (gamesound.rs plays
/// them).
#[derive(Message, Clone, Debug)]
pub enum CutsceneSound {
    /// The event's path and the index of its actor, whose emitter (`Playing::emitter_position`) the instance is attached to
    /// (`ActionSound::ActionSound` 0x007DA670 calls `AttachInstance` at 0x007DA7C1), and how far into the event it starts.
    Play {
        path: String,
        actor: usize,
        /// Seconds the cut is past the action's start when the sound starts: the event is set that far in
        /// (`SetPlaybackPositionMs((t - start) * 1000)`, 0x007D32A5).
        offset: f32,
    },
    /// A seek's `ResetActions` (each `ActionSound::Stop` 0x007CD2D0): every sound of the cut cut short.
    StopAll,
    /// The cut let go: each sound action's destructor (0x007D91A0) stops its instance where the player's +0x1B4 byte is set
    /// (0x007D9209 taken: `~SoundEventInstance` 0x005BA350), and otherwise pins its project so it plays out (0x005BAF30).
    Release { stop: bool },
    /// An engine event an action plays as a script's sound is played (`ForScript_PlaySound(path, 0, 0, 0)` 0x005BC7F0): no
    /// place, no owner, played to its end; its `#duck:` orders duck as it plays.
    Engine { path: &'static str },
}

/// The cutscene playing, if one is; and a skip asked for from outside (the remote control).
#[derive(Resource, Default)]
pub struct Cutscenes {
    pub playing: Option<Playing>,
    pub skip: bool,
}

impl Cutscenes {
    /// The string reference of the subtitle a script's cutscene shows now, with the subtitles option `level`
    /// (`ClientOptions.GameOptions.SubtitlesLevel`): a line whose voice plays shows no text below 1, as
    /// `ActionSpeakLine`'s update (0x007CFA94) asks the cutscene's GUI (0x00691FF0: with the voice playing, +0x49, and
    /// the option's attribute under 1, an empty text; else the line).
    /// Once its voice is over the line's text is cleared (0x006920B0, `Playing::subtitle_shown`).
    #[cfg(feature = "gui")]
    pub fn subtitle(&self, level: i32) -> Option<u32> {
        self.playing
            .as_ref()
            .filter(|p| p.line.is_none())
            .filter(|p| level >= 1 || p.voiced.is_none() || p.voiced != p.subtitle)
            .and_then(Playing::subtitle_shown)
    }
}

/// A conversation's line a cut plays for: the conversation's file and the line's index.
type LineKey = (String, u32);

pub struct Playing {
    pub name: String,
    cut: Cutscene,
    /// The player's clock: the time shown on the cut's frames, and whether it has reached its last.
    pub clock: paragon_core::cutscene::Clock,
    /// The actors' indices in the order they are bound and the order they are stepped (core's `bind_order`, `step_order`).
    bind_order: Vec<usize>,
    step_order: Vec<usize>,
    /// The stage: where the cut is set, and its heading.
    stage: (Vec3, Quat),
    /// The cut's stage file (CutsceneStageResRef's .stg): the places and cameras its JumpToPlace
    /// and JumpToCamera actions name.
    stage_file: Option<daolib_sys::Stage>,
    /// The line it plays for; None for a script's cutscene.
    line: Option<LineKey>,
    /// With StageAtCurrentLocation, the hero is put back as it is let go.
    at_speaker: bool,
    /// A line cut's finish told to the conversation, once (`Dialogue::cut_finished`).
    continued: bool,
    actors: Vec<Acted>,
    /// The skip markers' starts, in order.
    markers: Vec<f32>,
    /// The creatures it held from their update that were not held already.
    froze: Vec<u32>,
    /// The actor bound to the creature tagged the cut's CutsceneHenchmanTag, which a stage camera's
    /// henchman lookup follows (camera_tag).
    henchman: Option<usize>,
    /// The party's members its `HENCHMAN` actors took, and the objects its tags resolved to ([`bound_object`]).
    henchmen: Henchmen,
    /// The camera as of t: where, turned how (the game's frame), and its field of view in degrees
    /// as the cut gives it.
    pub(crate) camera: Option<(Vec3, Quat, f32)>,
    /// The cut's load has been given to the renderer's state (its shadow range and level frame effects; [`drive_render_state`]).
    render_loaded: bool,
    /// The AFBE actions live at t, their parameters sampled (0x007D4500): every one its own instance of its effect.
    frame_effects: Vec<crate::render::frame::CutEffect>,
    /// The line whose subtitle shows (a string reference).
    subtitle: Option<u32>,
    /// The conversation's offset (+0x80) the cut began with (the player's +0x180, which `MakeLineCutscene` copies from it,
    /// 0x007F0B19), and as it stands: handed back to the conversation when the cut is let go. Zero for a script's cut.
    incoming: Vec3,
    offset: Vec3,
    /// The time the actions were last stepped to; none before the first step.
    stepped: f32,
    /// The actor the last MakeActiveCamera named (the player's +0x1D8).
    camera_id: Option<u32>,
    /// The fog the latest SetFog (46) put on the atmosphere's global override (0x005389B0), none where its flag is clear or
    /// before one; gone with the cut (its Reset passes none, 0x007CD3F0). [`set_fog_override`] gives each change to the renderer.
    fog: Option<daolib_sys::CutFog>,
    /// The movies (APBM) and spoken lines (ASLN) started, by actor and action, and those started since the
    /// host took them: a movie's request, a line's voice bank and string reference.
    started: std::collections::HashSet<(usize, usize)>,
    movie_requests: Vec<crate::ui::video::Request>,
    /// A movie action reached its length since the host looked: its own Stop (`ActionPlayMovie::Update` 0x007CE740, slot 0xC
    /// at 0x007CE85E), the cut's movie stopped.
    movie_stopped: bool,
    /// The engine's own sound events the actions played since the host looked (the movie's OnMovie ducking, 0x007CE7F3).
    engine_sounds: Vec<&'static str>,
    /// Each line asked for: its bank, its text, its speaker and the actor that speaks it.
    voice_requests: Vec<(String, u32, Option<u32>, usize)>,
    /// A line cut of a line with no voice in game: its spoken lines are not heard (the line's NoVOIngame; each action's own, read in 0x007DC0D0 at 0x007DC2A7,
    /// is `Action::no_vo_in_game`, honoured when the voice is asked for).
    no_voice: bool,
    /// The line (a string reference) whose voice was found and started last.
    voiced: Option<u32>,
    /// That voice seen sounding (its `Speaking` entity, spawned the frame after the request), and the line whose voice
    /// has ended.
    voice_heard: bool,
    voice_ended: Option<u32>,
    /// The sound actions (ACSP) started since the host took them: the event's path and its actor's index, whose sound
    /// emitter the instance is attached to.
    sound_requests: Vec<(String, usize, f32)>,
    /// The face actions (actor, action) whose first run fell in this frame's runs and that have not yet begun
    /// (`ActionAnimateFace::Update` 0x007CE9A0's first-run window); the drive begins the latest of each actor.
    face_requests: Vec<(usize, usize)>,
    /// The party leader's height less 1.75 (slot 0x1B0 with 0, read at 0x007DD14B), for AutoAdjustHeight; 0 with no leader.
    auto_lift: Option<f32>,
}

/// The follower animation hack's entry for a tag (table 289 follower_ani_hack_tags, its AllowedList's table, filled once at
/// first use into the map 0x00C38E10: FindFollowerAniHackEntry 0x007E2210). Names ending in `*` are prefixes, the rest
/// get `.ani`; each lower-cased.
#[derive(Clone, Debug, Default)]
struct AniHack {
    allowed: Vec<String>,
    prefixes: Vec<String>,
    idle: String,
}

impl AniHack {
    /// Whether an animation action of this clip file stays (0x007E34B0-0x007E35A3): the exact name, as StringList::Contains
    /// compares, else a prefix in any case.
    fn keeps(&self, clip: &str) -> bool {
        self.allowed.iter().any(|a| a == clip)
            || self
                .prefixes
                .iter()
                .any(|p| clip.get(..p.len()).is_some_and(|c| c.eq_ignore_ascii_case(p)))
    }

    fn add(&mut self, animation: &str) {
        let lower = animation.to_ascii_lowercase();
        match lower.strip_suffix('*') {
            Some(prefix) => self.prefixes.push(prefix.to_owned()),
            None => self.allowed.push(lower + ".ani"),
        }
    }
}

/// The map 0x00C38E10, by the tag in lower case.
fn ani_hacks(install: &daolib_sys::Index) -> HashMap<String, AniHack> {
    const TABLE: i32 = 289;
    let cell = |row: i32, column: &str| {
        install
            .worksheet_cell(TABLE, row, column)
            .ok()
            .and_then(|c| c.text().map(str::to_owned))
    };
    let mut hacks: HashMap<String, AniHack> = HashMap::default();
    for row in install.worksheet_rows(TABLE).unwrap_or_default() {
        let (Some(tag), Some(list), Some(idle)) =
            (cell(row, "Tag"), cell(row, "AllowedList"), cell(row, "IdleAnimation"))
        else {
            continue;
        };
        let entry = hacks.entry(tag.to_ascii_lowercase()).or_default();
        entry.idle = idle;
        let file = format!("{list}.gda");
        for id in install.table_rows(&file).unwrap_or_default() {
            if let Some(animation) = install
                .table_cell(&file, id, "Animation")
                .ok()
                .and_then(|c| c.text().map(str::to_owned))
                .filter(|a| !a.is_empty())
            {
                entry.add(&animation);
            }
        }
    }
    hacks
}

use paragon_core::cutscene::strips_with_no_entry;

/// An animation's row by its AnimName, for the hack's idle: the clip of the creature's own trees (the actor's tree name
/// +0x45C is emptied, 0x007E3618; inferred that an empty one means those).
fn idle_clip(install: &daolib_sys::Index, tree: &crate::world::level::ClipTree, idle: &str) -> Option<String> {
    const ANIMATIONS: i32 = 0;
    let row = install.worksheet_rows(ANIMATIONS).ok()?.into_iter().find(|&row| {
        install
            .worksheet_cell(ANIMATIONS, row, "AnimName")
            .ok()
            .is_some_and(|c| c.text().is_some_and(|n| n.eq_ignore_ascii_case(idle)))
    })?;
    install.anim_clip(tree.appearance, tree.gender, row)
}

/// An actor as played: what draws it, and its place as of t.
#[derive(Default)]
struct Acted {
    entity: Option<Entity>,
    /// The area's creature it drives.
    object: Option<u32>,
    /// A figure of its own (level.rs's `draw_figures`), despawned at the end.
    figure: bool,
    /// Where its creature was when bound.
    bound_at: Option<Transform>,
    /// Its creature's own place and facing when bound, as the world held them (the bind record's +4 and +0x10,
    /// 0x007F2460): a line cut's release leaves a creature a script has moved since (0x007E10A0).
    bound_place: Option<([f32; 3], f32)>,
    position: Option<Vec3>,
    /// The light subset its model holds (`Actor::SetModelPlace` 0x007CF450).
    subset: paragon_core::light_group::CutActorSubset,
    orientation: Option<Quat>,
    /// Its field of view as a camera (degrees), from its CameraFOV.
    fov: Option<f32>,
    /// The velocity its position track last stored (actor +0x70), which OrientationFollowsCurve turns it by.
    velocity: Vec3,
    /// Hidden by its latest ChangeVisibility (32).
    hidden: bool,
    /// Its model taken out of the scene by `Actor::SetVisible` (0x007D4220), whose creature's effects were taken off with it
    /// ([`set_visible`]).
    out_of_scene: bool,
    /// What its light actions (33 to 35) last wrote, given to its entity (render/vfx/lights.rs).
    light: crate::render::vfx::lights::CutLight,
    /// The link its live LinkToActor (27) holds it in this step, if any ([`drive_links`]).
    link: Option<Link>,
    /// What its latest DrawWeapon (41) asks: the main hand's weapon drawn, the off hand's.
    weapons: Option<(bool, bool)>,
    /// Each stage jump's pose, found by its first update.
    jumps: HashMap<usize, JumpPose>,
    /// The clips that ended with ExtendGad, each leaving its last key (position, orientation) on the actor, in the order
    /// they ended, and which have (`+0x548`).
    extended: Vec<Extended>,
    extended_done: std::collections::HashSet<usize>,
    /// Its clip records (+0x528): the animation actions whose update added their clip, in the order they were added, each
    /// dropped once its window no longer covers the time (`RemoveAnimationsNotCovering` 0x007D6080).
    recorded: Vec<usize>,
    /// Each animation action's applied travel (the action's +0x90 the position, +0xA0 the orientation): reset at the start of each of its
    /// updates (`ResetAppliedGad` CALL 0x007DB437), set by a direct step (`ApplyGadStep` 0x007D92E0), here with the position
    /// turned by the stage as the actor's place is.
    applied: HashMap<usize, (Vec3, Quat)>,
    /// The blend list (+0x538): weight, delta and orientation of the clips with BlendGad, resolved after category 20.
    blend: Vec<(f32, Vec3, Quat)>,
    /// Each shake's noise tables (x, y, z), made by its first update.
    shakes: HashMap<usize, Vec<Vec<f32>>>,
    /// The gore level its latest SetGore (45) gave it (field 5750), None until the action has updated: `drive_gore` gives it to the
    /// creature.
    gore: Option<f32>,
    /// Its height (GetHeight 0x007CE5E0 of GetAppearanceRecord 0x007CE5A0): its creature's or its own figure's appearance's,
    /// once it is prepared; [`DEFAULT_HEIGHT`] with none.
    height: Option<f32>,
    /// Its animations' clips by action, and its pose clip, each with its length and whether it
    /// is an overlay (additive, or of an overlay tree: mh_o.eyelids), which the pose's share leaves
    /// out.
    clips: HashMap<usize, Clip>,
    pose: Option<Clip>,
    /// The pose clip's length as the actor holds it (+0x4D0): 0 until `UpdateFollowerAniHack` (0x007D6140) sets it from the clip,
    /// at the actor's first crossing of category 20 (`UpdateBetweenCategories` 0x007D8610, 0x007D863B).
    pose_length: f32,
    prepared: bool,
    /// Whether its clips were added to a graph (and the actor marked `CutPrepared`).
    on_graph: bool,
    /// Its creature's current animation row as the cut took it over: the AnimBase's current one, which a release applies again
    /// (`ReapplyCurrentAnimation` 0x00A5FDA0). The cut's own animation actions leave that row as it was: no function of the
    /// cutscene player calls `AnimBase::SetCurrentAnimation` (0x00A5FCC0, whose callers are 0x00695932, 0x00699045, AnimBase's
    /// own and the movement controller's).
    row_before: Option<i32>,
    /// The look-at flags `RealignOrientation` keeps for it (`Actor` +0x15E to +0x162).
    realign: rules::Realign,
    /// `RealignOrientation` (0x007D0850) ran at a step and its placement of the look-at is due: the look-at's own system makes it
    /// (`take_realign`), as the model's eye placement is its to read.
    realign_due: bool,
    /// The crossing reset its look-at to neutral (`ResetToNeutral` 0x006CAB90 and `ClearEyeOffsetRotation` 0x006CA130, called at
    /// 0x007D8692 and 0x007D86A0): the look-at's own system makes it (`take_reset_to_neutral`).
    reset_to_neutral_due: bool,
    /// The actions updated since the cut began (`Action` +0x14 cleared by `Advance`, 0x007DA4A5): a head tracking's first update is
    /// the first of these it is not in.
    updated: std::collections::HashSet<usize>,
    /// Each head tracking's applied time (`ActionHeadtracking` +0x1C, 0 from its constructor 0x007DA820): the look's own steps
    /// of one frame's length, taken while they fall short of the action's time (0x007D0DBB to 0x007D0E00).
    head_applied: HashMap<usize, f32>,
}

/// An ActionLinkToActor live before its end: the target actor's id, the node (a `weaponparts.gda` row, or a crust hook's id when
/// `crust`; -1 the target's default node), and the offset from the node when the action has UseOffset.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Link {
    target: i32,
    node: i32,
    crust: bool,
    offset: Option<(Vec3, Quat)>,
}

/// A clip on an actor's graph: its node, its length, and whether it is an overlay.
#[derive(Clone, Copy)]
struct Clip {
    node: AnimationNodeIndex,
    length: f32,
    overlay: bool,
}

/// A figure a cutscene wants drawn: an actor with no creature of the area's, drawn into this
/// entity by level.rs from its template (or its model), `drawn` once it is.
#[derive(Component, Clone)]
pub struct Figure {
    pub template: String,
    pub at: Vec3,
    pub turn: Quat,
    pub drawn: bool,
    /// Its actor's CutsceneActorInventory: what it keeps on of its template's items (`level::draw_figures`).
    pub inventory: u8,
}

/// An entity a cutscene drives: its transform and clips are the cut's while it plays (walk.rs leaves
/// it be).
#[derive(Component)]
pub struct Acting;

/// A creature a cut's ChangeVisibility (32) has hidden: `show_active` leaves it undrawn while this stays, and the cut's
/// release takes it off (`Action::Reset` 0x007D44D0 restores the actor's own visibility; the destructor 0x007DBAE0 calls it).
#[derive(Component)]
pub struct CutHidden;

/// A creature a cutscene let go, its pause and its walker's facing to be given back (`settle`).
#[derive(Component)]
pub(crate) struct Released;

/// The rows a release (`Conversation::ReleaseLookAt` 0x007F2800, core's `release_look_at`) has the creature play, in order:
/// its current row applied again at once (`ReapplyCurrentAnimation` 0x00A5FDA0: the pause where the release made it current,
/// else the row it had, `before` where known, else `now`, the row it plays now), then the row `ReplayEffectAnimation` asks.
fn release_rows(shown: paragon_core::conversation::ReleaseShown, before: Option<i32>, now: i32) -> Vec<i32> {
    let current = if shown.pause {
        paragon_core::performing::PAUSE_ROW
    } else {
        before.unwrap_or(now)
    };
    std::iter::once(current).chain(shown.replay).collect()
}

/// An action's curve at a time; 0 for a curve it lacks.
fn sample(action: &CutsceneAction, curve: usize, time: f32) -> f32 {
    action.curves.get(curve).map_or(0.0, |c| c.value_at(time))
}

fn quat(q: [f32; 4]) -> Quat {
    let q = Quat::from_array(q);
    if q.length_squared() > 1e-6 {
        q.normalize()
    } else {
        Quat::IDENTITY
    }
}

/// A shake's update (0x007D0ED0): only while tLocal <= stop - start, for a type 1 (a turn: the noise's three values as yaw, pitch
/// and roll in degrees, multiplied onto the actor's orientation) or a type 2 (a move: added to its place in the stage's frame),
/// with three tables, the one at `trunc(tLocal / 0.01)`. On top of what the tracks left, not touching a stored base pose, so a
/// type 1 over no track accumulates. The turn is applied as `old x q` and the move as `S.q x v` (inferred, #169: the reading says
/// "in the stage's frame"; `SetOrientationInStage` and `SetPositionInStage` were not re-read for the order).
fn shake(
    ctx: &Ctx,
    actor_at: usize,
    acted: &mut Acted,
    x: &CutsceneAction,
    n: usize,
    t: f32,
    player: &mut PlayerState,
) {
    let stage = ctx.stage;
    let tables = acted
        .shakes
        .entry(n)
        .or_insert_with(|| crate::conversation::shake::tables(x));
    let local = t - x.start;
    if local > x.stop - x.start {
        return;
    }
    let Some([a, b, c]) = crate::conversation::shake::sample(tables, local) else {
        return;
    };
    match x.shake_type {
        1 => {
            if let Some(o) = acted.orientation.as_mut() {
                *o *= euler(a, b, c);
            }
            // The active camera actor of a line's cut also adds the turn to the conversation's offset (0x007D1025..0x007D104F),
            // which the crossing of category 50 has just reset where the shake's category is below 50.
            if ctx.conversation && player.camera_id == Some(ctx.cut.actors[actor_at].id) {
                player.offset += Vec3::new(a, b, c);
            }
        }
        2 => {
            if let Some(p) = acted.position.as_mut() {
                *p += stage.1 * Vec3::new(a, b, c);
                set_model_place(ctx, acted); // SetStagePlace CALL 0x007D108A, then SetModelPlace
            }
        }
        _ => {}
    }
}

/// The range `SnapToWalkmesh` (0x007DA4F0) casts its ray down from first: 2.0 above the place (`PUSH 2.0`), then from
/// [`SNAP_FAR_RANGE`] if that met nothing.
const SNAP_NEAR_RANGE: f32 = 2.0;
/// The second range of `SnapToWalkmesh` (0x007DA4F0, 100000.0).
const SNAP_FAR_RANGE: f32 = 100_000.0;

/// `Actor::SnapToWalkmesh` (0x007DA4F0): the place with its z the highest accepted hit of the physics scene's ray down from 2.0
/// above it (the first `TraceGroundHeight` at 0x007DA503, the second from 100000.0 after it; `TraceGroundHeight` 0x007D8EB0, `trace` here), else from 100000.0 above; none where neither ray meets anything
/// accepted, and the place is then left as it is.
fn snap_to_walkmesh(place: Vec3, trace: impl Fn([f32; 3], f32) -> Option<f32>) -> Option<Vec3> {
    [SNAP_NEAR_RANGE, SNAP_FAR_RANGE]
        .into_iter()
        .find_map(|range| trace(place.to_array(), range))
        .map(|z| Vec3::new(place.x, place.y, z))
}

/// The times a step advances through (`CutscenePlayer::CollectStepTimes` 0x007DA0F0, `paragon_core::cutscene::step_times`):
/// every action's start and stop in (before, t], ascending, once each, and t where none is within 1e-4 below it. The cut's first
/// step has no time before it. Each follower pose's end is among them (`Actor::CollectStepTimes` 0x007D8B00 adds +0x4D8 + +0x4D0
/// at 0x007D8D0B, once per action the actor has, so only an actor with one): the actor's transition delay (the pose's start, read by the constructor 0x007DFC60) plus its pose clip's
/// length once the actor's update has set it (`Acted::pose_length`), `acted` being the actors as played, in the cut's order.
fn step_times(cut: &Cutscene, acted: &[Acted], seeking: bool, before: f32, t: f32) -> Vec<f32> {
    let intervals = cut.actors.iter().flat_map(|a| &a.actions).map(|x| (x.start, x.stop));
    // In the seek's state (5) each action that wants substeps adds the 1/30 s grid (0x007D8D8D); only a head tracking does
    // (`ActionHeadtracking::WantsSubsteps` 0x007CD310, the player's bytes +0x118 and +0x11E being its constructor's 0).
    let wants = seeking
        && rules::wants_substeps(false, false)
        && cut
            .actors
            .iter()
            .flat_map(|a| &a.actions)
            .any(|x| x.kind_type == HEADTRACKING);
    let substeps = if wants {
        rules::seek_substeps(before, t)
    } else {
        Vec::new()
    };
    let pose_ends = cut.actors.iter().zip(acted).filter_map(|(actor, acted)| {
        let length = acted.pose_length;
        let end = rules::follower_pose_end(actor.pose.is_some(), length, actor.transition_delay);
        end.filter(|_| !actor.actions.is_empty())
    });
    rules::step_times(intervals, pose_ends, &substeps, before, t)
}

/// The core's quaternion from Bevy's, and back (both x, y, z, w in the game's space).
fn to_core(q: Quat) -> CoreQuat {
    CoreQuat::from_xyzw(q.x, q.y, q.z, q.w)
}

fn core_quat(q: Quat) -> CoreQuat {
    CoreQuat::from_xyzw(q.x, q.y, q.z, q.w)
}

fn from_core(q: CoreQuat) -> Quat {
    Quat::from_xyzw(q.x, q.y, q.z, q.w)
}

fn core_extended(e: &Extended) -> rules::Extended {
    rules::Extended {
        position: e.position.to_array(),
        orientation: to_core(e.orientation),
        weight: e.weight,
        future: e.future,
    }
}

/// What a step reads of the cut, apart from the actors' own state.
struct Ctx<'a> {
    name: &'a str,
    cut: &'a Cutscene,
    stage: (Vec3, Quat),
    stage_file: Option<&'a daolib_sys::Stage>,
    henchman: Option<usize>,
    heights: &'a [f32],
    /// The actors in the player's list order ([`Playing::step_order`]).
    order: &'a [usize],
    auto_lift: f32,
    /// A line's cut: it has a conversation (+0x23C), and the offset it began with (+0x180).
    conversation: bool,
    incoming: Vec3,
    /// The player is seeking (state 5; the step's `playAll` clear), which `UpdateBetweenCategories` tests at 0x007D86EF.
    seeking: bool,
    /// The cut's frames a second (`CutscenePlayer` +4), whose reciprocal is the length of a head tracking's look steps (0x007D0DAA).
    fps: f32,
    /// The walk grid `GetCellData` (0x00A46870) reads, and the cut's light occlusion (the player's +0x28) `SetModelPlace` tests.
    grid: Option<std::sync::Arc<crate::movement::walkgrid::WalkGrid>>,
    light_occlusion: bool,
}

/// `Actor::SetModelPlace` (0x007CF450), its light subset: what the actions that call it do after they put the actor's place in `acted` (the
/// callers: `SetStagePlace` 0x007D0660 at 0x007D06A8, `ActionLinkToActor::Update` 0x007D3F7F, `ActionJumpToPlace::Update` 0x007DC863,
/// `ActionJumpToCamera::Update` 0x007DF46A). The cell is the walk grid's under the place (`GetCellData` 0x00A46870 finds one where the area has a
/// grid; a cell without a subset reads -1, `GetLightSubset` 0x00A49010).
fn set_model_place(ctx: &Ctx, acted: &mut Acted) {
    let Some(place) = acted.position else { return };
    let cell = ctx.grid.as_ref().map(|g| {
        g.light_subset(place.truncate())
            .and_then(|s| i32::try_from(s).ok())
            .unwrap_or(paragon_core::light_group::NO_CELL_SUBSET)
    });
    let mapped = acted.object.is_some() && !acted.figure;
    acted.subset.set_model_place(mapped, ctx.light_occlusion, cell);
}

/// The player's own state the actions set: the active camera (+0x1D8) and the line whose subtitle shows.
struct PlayerState {
    camera_id: Option<u32>,
    subtitle: Option<u32>,
    fog: Option<daolib_sys::CutFog>,
    /// The conversation's offset (+0x80) as the cut leaves it.
    offset: Vec3,
}

/// A clip's last keys left on its actor by ExtendGad (a record of 0x24 bytes at +0x548): the position (rotated when it was
/// stored), the orientation, for a clip with BlendGad the weight it had (a stored word of 0 or more), and the clip's
/// ApplyFutureGads byte (+0x20, `AddExtendedGadAtEnd` 0x007D9450): only an entry that sets it turns the clips after it.
#[derive(Clone, Copy)]
struct Extended {
    position: Vec3,
    orientation: Quat,
    weight: Option<f32>,
    future: bool,
}

/// Where `ActionJumpToPlace::Update` (0x007DC720) puts its actor, the stage at `s` turned by `q`. The constructor leaves the
/// place at the origin and the orientation the identity (0x007DC580). With the stage's file (its buffer checked at
/// 0x007DC74B..0x007DC76E): the `tag` place's pose where it's found (`GetPlacePose`), and where a `look_at` place is named and
/// found, the orientation is replaced by the yaw of the stage-local offset from the place to it (`SUBPS` at 0x007DC7E6,
/// `ToAngle`, `FromAxisAngle` about z), even for no offset; then, place found or not (the jump at 0x007DC78A), the place is
/// turned by the stage, moved to it and snapped (`RotateVector`, `SnapToWalkmesh`). Without the file the stored pose stands
/// untransformed. The orientation is stage-local either way, turned by the stage as it's set (`SetStageLocalOrientation`
/// 0x007CF6B0: `q * orientation`).
fn jump_to_place_pose(
    file: Option<&daolib_sys::Stage>,
    tag: &str,
    look_at: &str,
    s: Vec3,
    q: Quat,
    snap: impl Fn(Vec3) -> Vec3,
) -> (Vec3, Quat) {
    let Some(file) = file else {
        return (Vec3::ZERO, q);
    };
    let (place, mut turn) = file.place(tag).map_or((Vec3::ZERO, Quat::IDENTITY), |p| {
        (Vec3::from_array(p.position), quat(p.orientation))
    });
    if file.place(tag).is_some()
        && !look_at.is_empty()
        && let Some(look) = file.place(look_at)
    {
        let offset = Vec3::from_array(look.position) - place;
        let yaw = paragon_core::angle::degrees_to_radians(paragon_core::angle::to_angle(offset.to_array()));
        turn = Quat::from_rotation_z(yaw);
    }
    (snap(s + q * place), q * turn)
}

/// A stage jump's pose, found by its first update (`+0x46`, `+0x60`) and applied again by every one after.
#[derive(Clone, Copy)]
struct JumpPose {
    position: Vec3,
    orientation: Quat,
    fov: Option<f32>,
}

/// `Actor::Advance` (0x007DA1E0) at one time: every action in the actor's list in the file's order, each entered from the
/// category of the one before it (`UpdateBetweenCategories` 0x007D8610, called at 0x007DA354 before the liveness test, so a live action or not), the
/// live ones (start - 1e-4 <= t <= stop + 1e-4) updated with their local time (slot 1), and one last crossing to 0x7FFFFFFF after
/// the list (0x007DA314). `play_all` is the step's flag: clear (a seek), it leaves out the actions that answer true to slot 0x18
/// (the flag's nonzero test at 0x007DA3DF, the slot's call at 0x007DA40F, [`rules::skips_when_seeking`]). Only the actions that set an actor's place, turn, look, camera, subtitle,
/// visibility or weapons are updated here: sounds, voices, movies, faces and head tracking are begun by `start_actions`, and an
/// animation's clips are the host's (`weights`). `positions` are every actor's place as the step has it (for a camera target).
fn advance(
    ctx: &Ctx,
    a: usize,
    time: f32,
    play_all: bool,
    positions: &[Option<Vec3>],
    acted: &mut Acted,
    player: &mut PlayerState,
) {
    let actor = &ctx.cut.actors[a];
    // A link holds only for the step it is updated in (it detaches at its length, and Reset detaches it).
    acted.link = None;
    // `Advance` clears the offset, the skipped test and the realign flags first (0x007DA24E, 0x007DA255, 0x007DA25C).
    acted.realign.advance();
    let mut from = rules::BEFORE_FIRST;
    for (n, x) in actor.actions.iter().enumerate() {
        let to = i32::from(x.category);
        update_between_categories(ctx, a, (from, to), time, positions, acted, player);
        from = to;
        if live(x, time) && (play_all || !rules::skips_when_seeking(x.kind_type)) {
            update_action(ctx, a, n, time, acted, player);
            // The update done, the action is no longer on its first (`Advance` stores 0 at +0x14, 0x007DA4A5).
            acted.updated.insert(n);
        }
    }
    update_between_categories(ctx, a, (from, rules::AFTER_LAST), time, positions, acted, player);
}

/// `UpdateBetweenCategories` (0x007D8610) from one category to another: the crossing of 20 (the gads), then that of 50 (the camera
/// target's re-aim and the conversation's offset).
fn update_between_categories(
    ctx: &Ctx,
    a: usize,
    (from, to): (i32, i32),
    t: f32,
    positions: &[Option<Vec3>],
    acted: &mut Acted,
    player: &mut PlayerState,
) {
    let (gads, offset) = rules::crossings(from, to);
    if gads {
        // `UpdateFollowerAniHack` (0x007D6140, 0x007D8610 at 0x007D863B): with a pose clip and no length yet it takes the clip's.
        if acted.pose_length == 0.0
            && let Some(pose) = acted.pose
        {
            acted.pose_length = pose.length;
            // A clip still of no length empties the pose's name, so the idle takes over (0x007D624C).
            if pose.length == 0.0 {
                acted.pose = None;
            }
        }
        // `UpdateFollowerAniHack` (0x007D6140) for an actor with a pose (+0x450, as [`rules::follower_pose_end`] reads it)
        // drops the clips not covering the time (`RemoveAnimationsNotCovering` CALL 0x007D6279) before the gads are applied.
        if ctx.cut.actors[a].pose.is_some() {
            remove_animations_not_covering(ctx, a, acted, t);
        }
        cross_twenty(ctx, acted);
        // `ResetClipGads` (CALL 0x007D8650): every clip record's applied travel reset, so only an undo in the step that applied
        // it takes anything back.
        acted.applied.clear();
        // The look-at's part of the crossing (0x007D865E to 0x007D871F): for an actor with a look-at (a creature or a figure), the
        // neutral reset from a previous pose (0x007D866F to 0x007D86B7), then for a head tracking the flags at the cut's start and by `RealignCont`, then
        // `RealignOrientation`, whose placement is due.
        let actor = &ctx.cut.actors[a];
        let actions = &actor.actions;
        let kinds: Vec<u8> = actions.iter().map(|x| x.kind_type).collect();
        let tracks: Vec<(bool, f32, f32)> = actions
            .iter()
            .filter(|x| x.kind_type == HEADTRACKING)
            .map(|x| (x.realign_continue, x.start, x.stop))
            .collect();
        let crossed = acted.realign.crossing(
            t,
            ctx.seeking,
            rules::CrossingActor {
                has_look_at: acted.entity.is_some(),
                has_headtracking: rules::has_headtracking_action(&kinds),
                realign_cont_at: rules::has_realign_cont_at(&tracks, t),
                pose: actor.pose,
                previous_pose: actor.previous_pose,
            },
        );
        acted.reset_to_neutral_due |= crossed.reset_to_neutral;
        acted.realign_due |= crossed.realign;
    }
    if offset {
        cross_fifty(ctx, a, t, positions, acted, player);
    }
}

/// A clip's delta turned as the engine turns it before it is added or stored (`RotateGadDelta` 0x007D3C80): by the actor's own
/// orientation when it is the cut's henchman, then by the product of the extended GADs' orientations that were applied directly
/// (`GetExtendedGadOrientation` 0x007D3A90, read: an entry counts only if its ApplyFutureGads byte is set and its word is negative,
/// and each goes on the left of the product, `entry x product`). The henchman's own turn is `GetStageLocalOrientation` applied
/// to the vector first (0x007D3C80, read). Inferred, #169: only that the actor the player holds at +0x22C is the one the cut's
/// CutsceneHenchmanTag names.
fn rotate_gad_delta(ctx: &Ctx, a: usize, acted: &Acted, delta: Vec3) -> Vec3 {
    let mut delta = delta;
    if ctx.henchman == Some(a)
        && let Some(own) = acted.orientation
    {
        delta = (ctx.stage.1.inverse() * own) * delta;
    }
    get_extended_gad_orientation(&acted.extended) * delta
}

/// `GetExtendedGadOrientation` (0x007D3A90): the product of the extended entries that are direct (a negative word) and set
/// ApplyFutureGads (+0x20, 0x007D3B65), each new one on the left: `entry x product` (`Quaternion::Multiply(out, entry, product)`,
/// 0x007D3B80). An entry that does not set it still turns the actor itself (`ApplyExtendedGads`), but not the clips after it.
fn get_extended_gad_orientation(extended: &[Extended]) -> Quat {
    from_core(rules::get_extended_gad_orientation(
        &extended.iter().map(core_extended).collect::<Vec<_>>(),
    ))
}

/// An AANI with PlayGad (`AnimatedAction::Update` 0x007DB400, normally category 20): the clip's travel.
///
/// While it is live the keys are sampled at the time since its start and the delta rotated by [`rotate_gad_delta`]
/// (`ApplyGadStep` 0x007D92E0). Without BlendGad the position goes on the actor's stage-local place and the orientation is
/// `cur x gad` (0x007D93D1); with BlendGad it goes on the actor's blend list with the weight `clamp(curve 0 at the cut's time /
/// 100, 0, 1)` (0x007DB45A..0x007DB486, `AddBlendGad` 0x007D8180), resolved after category 20.
///
/// The step adds the sampled key whole to the actor's stage-local place (`GetStageLocalPosition` + key, `SetStagePlace`, 0x007D92E0, read): the
/// keys are the clip's travel from its start, read at the time since its start (no StartOffset, no speed), so over a track, which
/// sets the place afresh each step, the sum is the track plus the key; with no track under it the place climbs by the key at every
/// update, as in the engine.
///
/// A clip with ExtendGad that has reached its end (`tLocal > (stop - start) - 1e-5`, strict, 0x007DB77B) does not run its live step:
/// once (the flag at +0x84) its last keys are stored on the actor's extended list (`AddExtendedGadAtEnd` 0x007D9450), the position
/// rotated as above, with that weight if it has BlendGad and none (-1) if not. The engine's update runs only for `t <= stop + 1e-4`,
/// so the entry is made if a step lands in (stop - 1e-5, stop + 1e-4]: every action's stop is a step time (0x007DD4C0), so this
/// one does, exactly at the stop.
/// `ActionPlayAnimation::Update` (0x007DB400) as it bears on the actor's place: the action's applied travel reset (CALL
/// 0x007DB437); an action whose clip is no overlay (the action's +0x68 clear, 0x007DB488) drops the actor's clip records its window no
/// longer covers (`RemoveAnimationsNotCovering` CALL 0x007DB4A7), each taking back the travel its action last applied
/// directly (`UndoAppliedGad` 0x007D10B0, CALL 0x007D611E); its own clip recorded where it is not (`VectorIndexOf` CALL 0x007DB6E5, the push CALL 0x007DB6F2); then the travel step.
fn animation_update(ctx: &Ctx, a: usize, n: usize, x: &CutsceneAction, t: f32, acted: &mut Acted) {
    acted.applied.remove(&n);
    if !acted.clips.get(&n).is_some_and(|c| c.overlay) {
        remove_animations_not_covering(ctx, a, acted, t);
    }
    if !acted.recorded.contains(&n) {
        acted.recorded.push(n);
    }
    gad_update(ctx, a, n, x, t, acted);
}

/// `Actor::RemoveAnimationsNotCovering` (0x007D6080): each clip record whose action's window does not cover `t` (`t < start ||
/// stop <= t`) is dropped, in order, and its action's directly applied travel taken back (`UndoAppliedGad` 0x007D10B0: only
/// for a clip with PlayGad and neither BlendGad nor ExtendGad, 0x007D10C3..0x007D10D5; the place less the delta, the turn
/// times the conjugate, then `ResetAppliedGad` CALL 0x007D113E).
fn remove_animations_not_covering(ctx: &Ctx, a: usize, acted: &mut Acted, t: f32) {
    let actions = &ctx.cut.actors[a].actions;
    let mut kept = Vec::with_capacity(acted.recorded.len());
    for m in std::mem::take(&mut acted.recorded) {
        let Some(y) = actions.get(m) else { continue };
        if covers(y, t) {
            kept.push(m);
            continue;
        }
        let Some((delta, turn)) = acted.applied.remove(&m) else {
            continue;
        };
        let g = rules::AppliedGad {
            play_gad: y.play_gad,
            blend_gad: y.blend_gad,
            extend_gad: y.extend_gad,
            position: delta.to_array(),
            orientation: to_core(turn),
        };
        let place = acted.position.unwrap_or(Vec3::ZERO);
        let orientation = acted.orientation.unwrap_or(Quat::IDENTITY);
        if let Some((p, o)) = rules::undo_applied_gad(&g, place.to_array(), to_core(orientation)) {
            if let Some(at) = acted.position.as_mut() {
                *at = Vec3::from_array(p);
                set_model_place(ctx, acted); // UndoAppliedGad's SetStagePlace
            }
            if let Some(at) = acted.orientation.as_mut() {
                *at = from_core(o);
            }
        }
    }
    acted.recorded = kept;
}

fn gad_update(ctx: &Ctx, a: usize, n: usize, x: &CutsceneAction, t: f32, acted: &mut Acted) {
    if !x.play_gad {
        return;
    }
    let weight = (sample(x, 0, t) / 100.0).clamp(0.0, 1.0);
    if x.extend_gad && t - x.start > (x.stop - x.start) - 1e-5 {
        if acted.extended_done.insert(n) {
            // The last keys: past the last key a sample is the last (0x00A38DE0, 0x00A38D20).
            let (position, orientation) = x.travel_at(x.start + 1.0e6);
            let position = rotate_gad_delta(ctx, a, acted, position.map_or(Vec3::ZERO, Vec3::from_array));
            acted.extended.push(Extended {
                position,
                orientation: orientation.map_or(Quat::IDENTITY, self::quat),
                weight: x.blend_gad.then_some(weight),
                future: x.apply_future_gads,
            });
        }
        return;
    }
    let (position, orientation) = x.travel_at(t);
    let delta = rotate_gad_delta(ctx, a, acted, position.map_or(Vec3::ZERO, Vec3::from_array));
    let orientation = orientation.map_or(Quat::IDENTITY, self::quat);
    if x.blend_gad {
        acted.blend.push((weight, delta, orientation));
        return;
    }
    if let Some(p) = acted.position.as_mut() {
        *p += ctx.stage.1 * delta;
        set_model_place(ctx, acted); // ApplyGadStep's SetStagePlace CALL 0x007D93BD
    }
    if let Some(o) = acted.orientation.as_mut() {
        *o *= orientation;
    }
    // The step's travel kept as the action's applied record (+0x90, +0xA0), which an undo takes back.
    acted.applied.insert(n, (ctx.stage.1 * delta, orientation));
}

/// The crossing of category 20 (`UpdateBetweenCategories` 0x007D8610 -> `ApplyExtendedGads` 0x007D84A0 at 0x007D8642, then
/// `ApplyBlendGads` 0x007D8240 at 0x007D8649). Each extended entry in the order they were made: a stored weight of 0 or more
/// goes on the blend list (0x007D8557..0x007D85F4), a negative one is added directly, its position as stored and its orientation
/// `ext x cur` (0x007D85B9). Then the blend list: with the weights' sum W above 1e-6, each entry in order has `s = w / W`, the
/// place `+= pos x s` and the orientation `slerp(identity, quat, s) x cur` (0x007D8469); the list is cleared whether or not
/// (0x007D8481). Alone, a clip applies whole at any weight above 1e-6; one of weight 0 changes nothing. The extended entries
/// follow the live clips on the list, in the order they were made, which is by stop (inferred, #169: ties by action order).
/// The crossing itself is `paragon_core::cutscene::cross_twenty`. Paragon's actor keeps its place and its turn apart, each
/// none until an action sets it; the core's moves both, and only the part the actor has is taken back (the place and the
/// turn change independently there).
fn cross_twenty(ctx: &Ctx, acted: &mut Acted) {
    let extended: Vec<rules::Extended> = acted.extended.iter().map(core_extended).collect();
    let mut blend: Vec<(f32, [f32; 3], CoreQuat)> = std::mem::take(&mut acted.blend)
        .into_iter()
        .map(|(w, p, q)| (w, p.to_array(), to_core(q)))
        .collect();
    let mut placed = Some(rules::Placed {
        position: acted.position.unwrap_or(Vec3::ZERO).to_array(),
        orientation: to_core(acted.orientation.unwrap_or(Quat::IDENTITY)),
    });
    rules::cross_twenty(&mut placed, to_core(ctx.stage.1), &extended, &mut blend);
    if let Some(placed) = placed {
        if let Some(p) = acted.position.as_mut() {
            *p = Vec3::from_array(placed.position);
            set_model_place(ctx, acted); // ApplyExtendedGads' SetStagePlace CALL 0x007D859C, ApplyBlendGads' 0x007D8448
        }
        if let Some(o) = acted.orientation.as_mut() {
            *o = from_core(placed.orientation);
        }
    }
}

/// The crossing of category 50 (`UpdateBetweenCategories` 0x007D8610 from 0x007D8740, once per step per actor).
///
/// An actor with a camera target (+0x80) is turned toward it first (0x007D8740..0x007D87F0): the unit vector to the target's place
/// in the stage's frame gives its yaw and pitch, its roll kept from its own stage-local turn, and that is its turn (`SetStageLocalOrientation`,
/// [`rules::camera_target_turn`]), before the offset below turns it further (the offset's multiply is after the re-aim's store, 0x007D8811). An actor with no place yet (no action has put it
/// anywhere) is left as it is.
///
/// Then for the active camera actor of a line's cut (0x007D8816..0x007D8904): the conversation's offset (+0x80) becomes the
/// offset the cut began with (the player's +0x180, copied from the conversation by `MakeLineCutscene`, 0x007F0B19) faded by
/// `1 - t / 3` while `t <= 3` (the cut's time), and the actor is turned by it, `cur x FromYawPitchRoll(v)` (0x007D88BE); past 3 s
/// it is 0. A shake of kind 1 adds to it after this only where its category is 50 or more.
fn cross_fifty(ctx: &Ctx, a: usize, t: f32, positions: &[Option<Vec3>], acted: &mut Acted, player: &mut PlayerState) {
    let (stage_at, stage_turn) = ctx.stage;
    let target = ctx.cut.actors[a]
        .camera_target
        .and_then(|id| ctx.cut.actors.iter().position(|x| x.id == id))
        .and_then(|i| positions[i]);
    if let (Some(target), Some(own)) = (target, acted.position) {
        let local = |world: Vec3| {
            Vec3::from_array(rules::get_stage_local_position(
                world.to_array(),
                stage_at.to_array(),
                core_quat(stage_turn),
            ))
        };
        let current = acted.orientation.unwrap_or(stage_turn);
        let turn = rules::camera_target_turn(
            local(own).to_array(),
            local(target).to_array(),
            rules::get_stage_local_orientation(core_quat(current), core_quat(stage_turn)),
        );
        acted.orientation = Some(stage_turn * from_core(turn));
    }
    if !ctx.conversation || player.camera_id != Some(ctx.cut.actors[a].id) {
        return;
    }
    player.offset = Vec3::ZERO;
    if t <= rules::OFFSET_FADE {
        let v = Vec3::from_array(rules::faded_offset(ctx.incoming.to_array(), t));
        if let Some(o) = acted.orientation.as_mut() {
            *o *= euler(v.x, v.y, v.z);
        }
        player.offset += v;
    }
}

/// An action's Update at a time. A JumpToCamera's (`ActionJumpToCamera::Update` 0x007DF2F0) places the stage camera
/// through [`StageView::place_stage_camera`] (its CALL of `PlaceStageCamera` at 0x007DF458).
fn update_action(ctx: &Ctx, a: usize, n: usize, t: f32, acted: &mut Acted, player: &mut PlayerState) {
    let actor = &ctx.cut.actors[a];
    let x = &actor.actions[n];
    let (s, q) = ctx.stage;
    match x.kind_type {
        // MoveSpline (0x007D32F0): the place absolutely, and the curves' slopes stored as the actor's velocity.
        POSITION => {
            acted.position = Some(position_at(actor, x, t, ctx.stage));
            set_model_place(ctx, acted); // MoveSpline's SetStagePlace CALL 0x007D3388
            acted.velocity = track_velocity(x, t);
        }
        // ActionRotate::Update (0x007D3460): yaw, pitch and roll from curves 0 to 2, turned by the actor's base.
        ORIENTATION => {
            acted.orientation = Some(orientation_at(actor, x, t, ctx.stage));
        }
        // ActionCameraFOV::Update (0x007D3500): the camera's field of view is curve 0.
        CAMERA_FOV => acted.fov = Some(sample(x, 0, t)),
        // The heading of the velocity a track stored, kept as the actor's turn (storeBase 1; 0x007CFD60).
        ORIENTATION_FOLLOWS_CURVE => acted.orientation = Some(heading_turn(acted.velocity, ctx.stage)),
        // AutoAdjustHeight (0x007D1280): each live update the place goes up by the lift, from wherever the actor stands
        // (the place read by the CALL at 0x007D1294 and set back by the one at 0x007D12B2): one no track or place has set yet is lifted from its own place, a
        // bound creature's where it was bound, a figure's where its origin drew it.
        AUTO_ADJUST_HEIGHT => {
            let standing = acted
                .position
                .or_else(|| acted.bound_at.map(|b| b.translation))
                .unwrap_or(s + q * Vec3::from_array(actor.origin_position));
            acted.position = Some(standing + Vec3::Z * ctx.auto_lift);
            set_model_place(ctx, acted); // AutoAdjustHeight's SetStagePlace CALL 0x007D12B2
        }
        // `ActionJumpToPlace::Update` (0x007DC720), once (the done byte +0x48), every update putting the actor there again
        // (`SetModelPlace` and `SetStageLocalOrientation` at the end). [`jump_to_place_pose`] has the rule.
        JUMP_TO_PLACE => {
            let pose = *acted.jumps.entry(n).or_insert_with(|| {
                let (position, orientation) = jump_to_place_pose(ctx.stage_file, &x.tag, &x.look_at, s, q, |at| {
                    crate::movement::ground::current()
                        .and_then(|ground| snap_to_walkmesh(at, |p, range| ground.trace_ground_height(p, range)))
                        .unwrap_or(at)
                });
                JumpPose {
                    position,
                    orientation,
                    fov: None,
                }
            });
            acted.position = Some(pose.position);
            set_model_place(ctx, acted); // ActionJumpToPlace::Update CALL 0x007DC863
            acted.orientation = Some(pose.orientation);
        }
        // A stage camera (0x007DF2F0): the .stg's camera camera_tag names, placed by the
        // stage's transform, its field of view through the cut's divide by the aspect,
        // as a camera track's; never aimed at its LookingAt, only lifted or pitched by it
        // (`StageView::look_at`). Where none is found the engine's pose stays its constructor's:
        // the world's origin, unturned, a field of view of 60, outside the stage.
        // Found by the first update (+0x46), applied again by each.
        JUMP_TO_CAMERA => {
            let pose = *acted.jumps.entry(n).or_insert_with(|| {
                let tag = ctx.stage_file.map(|f| camera_tag(x, f, ctx.cut, ctx.henchman));
                let found = ctx.stage_file.zip(tag.as_deref()).and_then(|(f, t)| f.camera(t));
                if let Some(camera) = found {
                    let ground = crate::movement::ground::current();
                    let view = StageView {
                        stage: ctx.stage,
                        file: ctx.stage_file,
                        cut: ctx.cut,
                        order: ctx.order,
                        heights: ctx.heights,
                        ground: ground.as_ref(),
                    };
                    let (position, orientation) = view.place_stage_camera(
                        camera,
                        x.start,
                        s + q * Vec3::from_array(camera.position),
                        q * quat(camera.orientation),
                    );
                    debug!("cut {}: stage camera {} (placed at {position})", ctx.name, camera.tag);
                    JumpPose {
                        position,
                        orientation,
                        fov: Some(camera.fov),
                    }
                } else {
                    debug!("cut {}: no stage camera for {} ({:?})", ctx.name, x.tag, tag);
                    JumpPose {
                        position: Vec3::ZERO,
                        orientation: Quat::IDENTITY,
                        fov: Some(60.0),
                    }
                }
            });
            acted.position = Some(pose.position);
            set_model_place(ctx, acted); // ActionJumpToCamera::Update CALL 0x007DF46A
            acted.orientation = Some(pose.orientation);
            acted.fov = pose.fov;
        }
        ACTIVE_CAMERA => {
            // -1 keeps the active camera; another id takes that actor's, or none (0x007D11E8).
            let ids: Vec<i32> = ctx.cut.actors.iter().map(|a| a.id.cast_signed()).collect();
            let current = player
                .camera_id
                .and_then(|id| ctx.cut.actors.iter().position(|a| a.id == id));
            player.camera_id = rules::make_active_camera(current, &ids, x.actor).map(|i| ctx.cut.actors[i].id);
        }
        SPEAK_LINE => player.subtitle = (x.text != u32::MAX).then_some(x.text),
        // ActionChangeVisibility (0x007D44C0): every live update, nothing restoring it until the release.
        CHANGE_VISIBILITY => acted.hidden = !x.visible,
        ANIMATION => animation_update(ctx, a, n, x, t, acted),
        SHAKE => shake(ctx, a, acted, x, n, t, player),
        // ActionSnapToWalkmesh::Update (0x007DCD50): each live update, the place on the ground (the ground, where the area has one).
        // The trace's ranges 2.0 then 100000.0 and the place moved by the snapped delta, from the `JZ` at 0x007DCD78 on.
        // (An earlier citation here, 0x007CCD50, was a typo for this address.)
        SNAP_TO_WALKMESH => {
            if let (Some(p), Some(ground)) = (acted.position, crate::movement::ground::current())
                && let Some(snapped) = snap_to_walkmesh(p, |at, range| ground.trace_ground_height(at, range))
            {
                acted.position = Some(snapped);
                set_model_place(ctx, acted); // SnapToWalkmesh's SetStagePlace CALLs 0x007DCDDD and 0x007DCDFB
            }
        }
        SET_GORE => acted.gore = Some(x.gore),
        LIGHT_RADIUS => acted.light.radius = Some(sample(x, 0, t)),
        LIGHT_INTENSITY => acted.light.intensity = Some(sample(x, 0, t)),
        LIGHT_COLOUR => acted.light.colour = Some(Vec3::new(sample(x, 0, t), sample(x, 1, t), sample(x, 2, t))),
        SET_FOG => player.fog = x.fog.filter(|f| f.enabled),
        // ActionLinkToActor::Update (0x007D3CF0): the model on the target's node, every live update until its length.
        LINK_TO_ACTOR => {
            if rules::link_attached(x.start, x.stop, t - x.start) {
                let offset = x.link_use_offset.then(|| {
                    let world = acted.position.unwrap_or(Vec3::ZERO);
                    let local = rules::get_stage_local_position(world.to_array(), s.to_array(), core_quat(q));
                    let turn = rules::get_stage_local_orientation(
                        core_quat(acted.orientation.unwrap_or(Quat::IDENTITY)),
                        core_quat(q),
                    );
                    let (p, o) = rules::link_offset(
                        local,
                        turn,
                        actor.origin_position,
                        core_quat(quat(actor.origin_orientation)),
                    );
                    (Vec3::from_array(p), from_core(o))
                });
                acted.link = Some(Link {
                    target: x.actor,
                    node: x.node,
                    crust: x.link_is_target_crust,
                    offset,
                });
            }
        }
        // ActionDrawWeapon (0x007D1210): each hand's weapon on its drawn or sheathed node, every live update.
        DRAW_WEAPON => acted.weapons = Some((x.draw_main, x.draw_off)),
        // `ActionHeadtracking::Update` (0x007D0D00), for what the actor's look-at flags take of it: with a look-at, its first update with
        // RealignStart sets the flags and realigns at once (0x007D0D7B to 0x007D0DB4); the look then takes its own steps of a frame's
        // length up to the action's time, each setting the applied flag (the store at 0x007D0DF2). The turns themselves are the
        // look-at system's (lookat.rs).
        HEADTRACKING if acted.entity.is_some() => {
            if !acted.updated.contains(&n) && x.realign_start {
                acted.realign.update();
                acted.realign_due = true;
            }
            let step = 1.0 / ctx.fps;
            let applied = acted.head_applied.entry(n).or_insert(0.0);
            while *applied + step <= t - x.start {
                // Inclusive, as the substep test is (0x007D0EBF).
                *applied += step;
                acted.realign.applied = true;
            }
        }
        _ => {}
    }
}

/// A curve's slope at a time (`Curve::SlopeAt` 0x007D2760): 0 under two vertices; the time clamped to the curve's span; the
/// segment the first whose end is not before it; 0 where the segment is no longer than 1e-6 s or its transition is a step
/// (2) or unknown. Linear: the rise over the span. Bezier: dV/ds of the segment's value curve at the s where its time
/// curve reaches the time (0x007CCDF0), divided by the span, not by dT/ds (so true only for evenly spaced controls). It
/// belongs beside core's `ValueAt` (a core `SlopeAt` through the shim is asked for); until then it is here.
pub fn slope_at(curve: &daolib_sys::CutsceneCurve, time: f32) -> f32 {
    let vertices: Vec<rules::Vertex> = curve
        .vertices
        .iter()
        .map(|v| rules::Vertex {
            time: v.time,
            value: v.value,
            transition: v.transition,
            control1: v.control1,
            control2: v.control2,
        })
        .collect();
    rules::slope_at(&vertices, time)
}

/// The velocity a position track (MoveSpline) stores on its actor (0x007D32F0, actor +0x70): its three curves' slopes at
/// the cut's time.
fn track_velocity(track: &CutsceneAction, time: f32) -> Vec3 {
    let slope = |i: usize| track.curves.get(i).map_or(0.0, |c| slope_at(c, time));
    Vec3::new(slope(0), slope(1), slope(2))
}

/// The turn an orientation-follows-curve action gives: the engine's `Vector::ToAngle` (0x004EE570, degrees, 0 along +y,
/// counter-clockwise) of the velocity the actor's position track stored (zero before one has: yaw 0, inferred, #169), in the
/// stage's frame.
pub fn heading_turn(velocity: Vec3, stage: (Vec3, Quat)) -> Quat {
    stage.1 * euler(rules::heading_degrees([velocity.x, velocity.y]), 0.0, 0.0)
}

/// Where a position track puts its actor at a time (0x007D0660).
pub fn position_at(actor: &CutsceneActor, track: &CutsceneAction, time: f32, stage: (Vec3, Quat)) -> Vec3 {
    let c = Vec3::new(sample(track, 0, time), sample(track, 1, time), sample(track, 2, time));
    let local = Vec3::from_array(actor.origin_position) + quat(actor.origin_orientation) * c;
    stage.0 + stage.1 * local
}

/// A turn of a yaw about z, a pitch about x and a roll about y, in degrees, in that order
/// (0x004EE200).
fn euler(yaw: f32, pitch: f32, roll: f32) -> Quat {
    from_core(rules::euler(yaw, pitch, roll))
}

/// How an orientation track turns its actor at a time (0x007CF6B0).
pub fn orientation_at(actor: &CutsceneActor, track: &CutsceneAction, time: f32, stage: (Vec3, Quat)) -> Quat {
    let e = euler(sample(track, 0, time), sample(track, 1, time), sample(track, 2, time));
    stage.1 * quat(actor.origin_orientation) * e
}

/// A cut's head tracking live for an actor (ACHT; DAOLib dev/CUTSCENES.md, "ActionHeadtracking"): its start and the look-at
/// multiplier it sets on its first frame (5621). Its realign flags (5628, 5629) change only the look-at's offset (+0x110,
/// 0x007D0850), taken as no turn (lookat.rs).
#[derive(Clone, Copy, Debug)]
pub struct Headtrack {
    pub start: f32,
    pub speed: f32,
}

/// Whether an action is live at a time: within 1e-4 s of its interval.
fn live(action: &CutsceneAction, t: f32) -> bool {
    rules::live(action.start, action.stop, t)
}

/// Whether an actor's recorded clip is live at a time: from its start up to, not including, its end. The actor drops each
/// clip with `time < start || end <= time` (`RemoveAnimationsNotCovering`, 0x007D6080), so a seek into the middle of a
/// scene leaves no earlier clip's pose applied.
fn covers(action: &CutsceneAction, t: f32) -> bool {
    rules::covers(action.start, action.stop, t)
}

impl Playing {
    /// Where an actor's sound emitter is (the game's coordinates): `SoundEmitter::SoundEmitter` 0x005B8AA0 starts it at the
    /// origin, and `Actor::SetModelPlace` (0x007CF450, at 0x007CF5D0) moves it to the actor's place, lifted for an actor that
    /// drives a creature of the area by half the height of the creature's appearance record (0.9 where it has none). Every
    /// instance attached to the emitter (`AttachInstance` 0x005B9520, `FlushTransformToInstances` 0x005B7710) is put there.
    pub fn emitter_position(&self, actor: usize) -> Vec3 {
        let Some(acted) = self.actors.get(actor) else {
            return Vec3::ZERO;
        };
        let Some(place) = acted.position else {
            return Vec3::ZERO;
        };
        let lift = match (acted.object, acted.height) {
            (None, _) => 0.0,
            (Some(_), None) => EMITTER_LIFT_NO_RECORD,
            (Some(_), Some(height)) => height * EMITTER_LIFT_OF_HEIGHT,
        };
        place + Vec3::Z * lift
    }

    /// Whether a speak-line action of this cut has a voice to ask for.
    fn has_voice_action(&self) -> bool {
        !self.no_voice
            && self
                .cut
                .actors
                .iter()
                .flat_map(|a| &a.actions)
                .any(|x| x.kind_type == SPEAK_LINE && x.text != u32::MAX && !x.vo_bank.is_empty() && !x.no_vo_in_game)
    }

    /// The line whose subtitle shows: the one spoken last, unless its voice is over (0x006920B0 clears the text then).
    fn subtitle_shown(&self) -> Option<u32> {
        self.subtitle.filter(|s| self.voice_ended != Some(*s))
    }

    fn new(name: String, mut cut: Cutscene, stage: (Vec3, Quat), line: Option<LineKey>) -> Self {
        // `CutscenePlayer::AddActor` (0x007E0D20): an actor of id -1 is dropped at once.
        cut.actors.retain(|a| rules::actor_kept(a.id as i32));
        // The load takes 30 for an FPS the file does not write and keeps a written 0 (0x007E1AEB, 0x007E1B1E; core's reader), which
        // the clock takes as 30 (core's FrameTime). AreaRequired is 1 unwritten (0x007E19F6); ACHT's speed 1 (0x007DA85A).
        let fps = if cut.fps == 0 {
            DEFAULT_FPS as f32
        } else {
            cut.fps as f32
        };
        let mut markers: Vec<f32> = cut
            .actors
            .iter()
            .flat_map(|a| a.actions.iter())
            .filter(|x| x.kind_type == SKIP_MARKER)
            .map(|x| x.start)
            .collect();
        markers.sort_by(f32::total_cmp);
        let actors = cut.actors.iter().map(|_| Acted::default()).collect();
        // The player's list order (0x007E3DD8, 0x007E3F45): the henchmen, then the actors with a crust parent (field 5640,
        // read into +0x508 at 0x007E03C3; not -1), moved to its end.
        let tags: Vec<String> = cut.actors.iter().map(|a| a.mapping_tag.clone()).collect();
        let crusts: Vec<bool> = cut.actors.iter().map(|a| a.crust_parent.is_some()).collect();
        let bind_order = rules::bind_order(&tags, &crusts);
        let ids: Vec<i32> = cut.actors.iter().map(|a| a.id.cast_signed()).collect();
        let camera_targets: Vec<Option<i32>> = cut.actors.iter().map(|a| a.camera_target.map(|t| t as i32)).collect();
        let links: Vec<Vec<i32>> = cut
            .actors
            .iter()
            .map(|a| {
                a.actions
                    .iter()
                    .filter(|x| x.kind_type == LINK_TO_ACTOR)
                    .map(|x| x.actor)
                    .collect()
            })
            .collect();
        let deps = rules::actor_dependencies(&ids, &camera_targets, &links);
        let master: Vec<bool> = cut.actors.iter().map(|a| a.master).collect();
        let step_order = rules::step_order(&bind_order, &deps, &master);
        Self {
            name,
            clock: paragon_core::cutscene::Clock::new(fps, cut.run_time),
            cut,
            bind_order,
            step_order,
            stage,
            stage_file: None,
            line,
            at_speaker: false,
            continued: false,
            actors,
            markers,
            froze: Vec::new(),
            henchman: None,
            henchmen: Henchmen::default(),
            camera: None,
            render_loaded: false,
            frame_effects: Vec::new(),
            subtitle: None,
            incoming: Vec3::ZERO,
            offset: Vec3::ZERO,
            stepped: f32::NEG_INFINITY,
            camera_id: None,
            fog: None,
            started: Default::default(),
            movie_requests: Vec::new(),
            movie_stopped: false,
            engine_sounds: Vec::new(),
            voice_requests: Vec::new(),
            no_voice: false,
            voiced: None,
            voice_heard: false,
            voice_ended: None,
            sound_requests: Vec::new(),
            face_requests: Vec::new(),
            auto_lift: None,
        }
    }

    /// The objects it has bound (the player's records +0xF0).
    pub fn bound_objects(&self) -> Vec<u32> {
        self.actors.iter().filter_map(|a| a.object).collect()
    }

    /// The player's LOD position as of the time shown (SampleLodPosition 0x007D2CF0, written by 0x007D3A10 to the layout's
    /// origin, +0x550; +0x570 has it a second on, for the streaming Paragon doesn't do): its three curves turned by the
    /// origin's orientation, plus the origin, on the stage; the stage's place where it hasn't three.
    pub fn lod_position(&self) -> Vec3 {
        let (s, q) = self.stage;
        let [x, y, z] = &self.cut.lod_curves[..] else {
            return s;
        };
        let c = Vec3::new(
            x.value_at(self.clock.t),
            y.value_at(self.clock.t),
            z.value_at(self.clock.t),
        );
        let origin = Vec3::from_array(self.cut.lod_origin_position);
        // A file with no orientation reads as zeros: the identity.
        let turn = if self.cut.lod_origin_orientation == [0.0; 4] {
            Quat::IDENTITY
        } else {
            quat(self.cut.lod_origin_orientation)
        };
        s + q * (origin + turn * c)
    }

    /// The movies, spoken lines and sounds whose start the time shown has reached, once each. Movies and lines in a
    /// script's cutscene only: a line's cut has its voice from the conversation. What a skip passed over, to its stop,
    /// is not started.
    ///
    /// A sound (ACSP) is started by its action's update (0x007D3100) once while the action is live and not yet
    /// started, and again only when the cut's clock goes back to its start; it is not stopped at the action's stop but
    /// lives with the action, to the cut's end, where the destructor (0x007D91A0) lets it play out (0x005BAF30, the
    /// project pinned until it ends) unless the player's +0x1B4 byte is set (0x007D9209), the "(Continue.)" flag
    /// [`Playing::shows_continue`] reads, which stops it ([`CutsceneSound::Release`]). A skip to the end is no stop of its own:
    /// the cut ends and is let go so. Started past the action's start, it begins where the cut is (0x007D32A5). Its curves on
    /// the event's parameters ((value + 100) / 100, clamped to the range, 0x007D31E8) are not ported: the mixer sets an
    /// event's parameters only as it starts.
    ///
    /// A spoken line sounds only by `ActionSpeakLine::Update`'s gate ([`rules::speak_line_starts`]) at one of the step's times
    /// (`before`, t]: a line whose start the steps passed over, as a seek (`seek_marker`) does, never sounds.
    fn start_actions(&mut self, before: f32) {
        let t = self.clock.t;
        let times = step_times(&self.cut, &self.actors, false, before, t);
        let line = self.line.is_some();
        // Each run's `dt` is the time since the run before it (the first has none before it).
        let first_run = |x: &CutsceneAction, rule: fn(f32, f32, bool) -> bool| {
            let mut previous = before;
            times.iter().any(|&s| {
                let dt = s - std::mem::replace(&mut previous, s);
                rules::live(x.start, x.stop, s) && rule(s - x.start, dt, false)
            })
        };
        self.face_requests.clear();
        for (a, actor) in self.cut.actors.iter().enumerate() {
            for (n, x) in actor.actions.iter().enumerate() {
                // ActionAnimateFace::Update (0x007CE9A0): its face is asked for at a run in the first-run window; the drive marks
                // it begun (+0x60, 0x007CEA3E) only once the face plays, so one that cannot play is asked again while the window holds.
                if x.kind_type == ANIMATE_FACE
                    && x.text != u32::MAX
                    && !self.started.contains(&(a, n))
                    && first_run(x, rules::animate_face_starts)
                {
                    self.face_requests.push((a, n));
                    continue;
                }
                // `ActionPlayMovie::Update` (0x007CE740) at each of the step's runs while the action is live ([`rules::movie_step`]):
                // the first run in its window (`tLocal < 0.001` and `tLocal - dt <= 0`, 0x007CE795 and 0x007CE7AA) starts the movie
                // and plays the OnMovie ducking event; started, a run at or past its length stops it (its own Stop, slot 0xC at
                // 0x007CE85E), which clears the started flag. A movie whose window a seek passed over never starts.
                if x.kind_type == PLAY_MOVIE {
                    if line {
                        continue;
                    }
                    let mut previous = before;
                    for &s in &times {
                        let dt = s - std::mem::replace(&mut previous, s);
                        if !rules::live(x.start, x.stop, s) {
                            continue;
                        }
                        let started = self.started.contains(&(a, n));
                        match rules::movie_step(false, started, s - x.start, dt, x.stop - x.start) {
                            rules::MovieStep::Start | rules::MovieStep::StartAndAdvance => {
                                self.started.insert((a, n));
                                if !x.movie.is_empty() {
                                    // ".bik" appended to a name with no "." (0x007DCF20).
                                    let name = if x.movie.contains('.') {
                                        x.movie.clone()
                                    } else {
                                        format!("{}.bik", x.movie)
                                    };
                                    self.movie_requests.push(crate::ui::video::Request {
                                        name,
                                        origin: crate::ui::video::Origin::Cutscene,
                                    });
                                }
                                // `ForScript_PlaySound("audio_categories/ducking/OnMovie", 0, 0, 0)` (CALL 0x007CE7F3).
                                self.engine_sounds.push(ON_MOVIE_DUCKING);
                            }
                            rules::MovieStep::Stop => {
                                self.started.remove(&(a, n));
                                self.movie_stopped = true;
                            }
                            rules::MovieStep::Advance | rules::MovieStep::Nothing => {}
                        }
                    }
                    continue;
                }
                if ![SPEAK_LINE, SOUND].contains(&x.kind_type) || x.start - NEAR > t || x.stop < t - NEAR {
                    continue;
                }
                if x.kind_type == SPEAK_LINE && !first_run(x, rules::speak_line_starts) {
                    continue;
                }
                if !self.started.insert((a, n)) {
                    continue;
                }
                if x.kind_type == SOUND {
                    if !x.sound.is_empty() {
                        // Started past the action's start (a seek, a late start), the event is set to where the cut is
                        // (0x007D32A5: `SetPlaybackPositionMs((t - start) * 1000)` only where that is above 0).
                        self.sound_requests.push((x.sound.clone(), a, (t - x.start).max(0.0)));
                    }
                } else if x.text != u32::MAX && !x.vo_bank.is_empty() && !x.no_vo_in_game {
                    // An action with CutsceneActionSpeakLineNoVOIngame (5565, read into the action at 0x007DC2A7, its nonzero byte skipping the project load, the event and the face at 0x007DC2E3) plays no voice.
                    // Its speaker, whose face moves with the line (face.rs): the actor's bound creature.
                    self.voice_requests
                        .push((x.vo_bank.clone(), x.text, self.actors[a].object, a));
                }
            }
        }
    }

    // Read by the remote control alone (remote.rs).
    #[cfg_attr(not(feature = "remote"), allow(dead_code))]
    pub fn run_time(&self) -> f32 {
        self.cut.run_time
    }

    pub fn is_line_cut(&self) -> bool {
        self.line.is_some()
    }

    /// A line's cut that does not wait on its voice (CutscenePlayUntilVoCompletes 0, the player's +0x11C).
    pub fn runs_on_past_voice(&self) -> bool {
        self.is_line_cut() && !self.cut.play_until_vo
    }

    /// The head tracking live at t, by the entity that draws each actor that has one (the latest begun): the action
    /// ([`Headtrack`]: its start and speed, core's reading of 5621, DAOLib #245), and the
    /// entity of the actor it looks at (none for an id of none, of its own, or of an actor not drawn: neutral).
    pub fn headtracks(&self) -> Vec<(Entity, Headtrack, Option<Entity>)> {
        let t = self.clock.t;
        self.cut
            .actors
            .iter()
            .zip(&self.actors)
            .filter_map(|(actor, acted)| {
                let entity = acted.entity?;
                let x = actor
                    .actions
                    .iter()
                    .filter(|x| x.kind_type == HEADTRACKING && live(x, t))
                    .max_by(|a, b| a.start.total_cmp(&b.start))?;
                let target = u32::try_from(x.actor)
                    .ok()
                    .filter(|&id| id != actor.id)
                    .and_then(|id| self.cut.actors.iter().position(|a| a.id == id))
                    .and_then(|i| self.actors[i].entity);
                let track = Headtrack {
                    start: x.start,
                    speed: x.look_speed,
                };
                Some((entity, track, target))
            })
            .collect()
    }

    /// Whether the crossing reset the look-at of the entity an actor binds to neutral since it was last asked (0x007D8692, 0x007D86A0).
    pub fn take_reset_to_neutral(&mut self, entity: Entity) -> bool {
        self.actors
            .iter_mut()
            .find(|a| a.entity == Some(entity))
            .is_some_and(|a| std::mem::take(&mut a.reset_to_neutral_due))
    }

    /// What `RealignOrientation` (0x007D0850) asks of the look-at of the entity that is a head-tracking actor's (an actor with a
    /// head-tracking action, live or not: `HasHeadtrackingAction` 0x007D09C0): its flags, and whether the step made the call, which
    /// the look-at's system answers with the placement, taking the call as made. None for an entity that is no such actor.
    pub fn take_realign(&mut self, entity: Entity) -> Option<(&mut rules::Realign, bool)> {
        let at = self.actors.iter().position(|a| a.entity == Some(entity))?;
        let kinds: Vec<u8> = self.cut.actors[at].actions.iter().map(|x| x.kind_type).collect();
        if !rules::has_headtracking_action(&kinds) {
            return None;
        }
        let acted = &mut self.actors[at];
        let due = std::mem::take(&mut acted.realign_due);
        Some((&mut acted.realign, due))
    }

    /// Each actor as of t, for looking at (the remote control): its name, the object it drives,
    /// where it is in the game's frame, and its facing's yaw in degrees; and the camera's actor.
    #[cfg_attr(not(feature = "remote"), allow(dead_code))]
    pub fn actor_places(
        &self,
    ) -> (
        Vec<(String, Option<u32>, Option<[f32; 3]>, Option<f32>)>,
        Option<String>,
    ) {
        let places = self
            .cut
            .actors
            .iter()
            .zip(&self.actors)
            .map(|(actor, acted)| {
                let yaw = acted.orientation.map(|q| {
                    let f = q * Vec3::Y;
                    (-f.x).atan2(f.y).to_degrees()
                });
                (
                    actor.name.clone(),
                    acted.object,
                    acted.position.map(|p| p.to_array()),
                    yaw,
                )
            })
            .collect();
        let camera = self.camera.and_then(|(eye, ..)| {
            self.actors
                .iter()
                .position(|a| a.position == Some(eye))
                .map(|i| self.cut.actors[i].name.clone())
        });
        (places, camera)
    }

    /// A line cut's length for the line's timer (ShowLine 0x0068E250, 0x0068E5BE-0x0068E5FF): its run time, or 1.0 where it
    /// waits on its voice (PlayUntilVo) and the line is NoVOIngame (core's `staging::cut_line_length`).
    fn line_length(&self) -> f32 {
        paragon_core::staging::cut_line_length(self.cut.run_time, self.cut.play_until_vo, self.no_voice)
    }

    /// Whether the offer shows "(Continue.)" for an empty reply (+0x1B4, which OfferReplies sets to the line's NoVOIngame and
    /// ShowResponses clears for a cut that does not wait on its voice).
    fn shows_continue(&self) -> bool {
        self.no_voice && self.cut.play_until_vo
    }

    /// `CutscenePlayer::IsFinished` (0x007CD290): ended, and for a cut that plays until its voice completes (+0x11C), with no
    /// line still speaking (+0xE8).
    fn finished(&self, speaking: bool) -> bool {
        self.clock.ended && !(self.cut.play_until_vo && speaking)
    }

    /// The clock moved on by a frame's seconds (core's `Clock::update`: the first two updates by none; past the last frame
    /// only once ended, as a line's cut held at its end does), and the state as of the time shown found. A seek the clock
    /// ran (its target, [`Playing::seek_marker`]) answers true: every actor's `ResetActions` and the voice state (+0xE8) are
    /// the caller's to do, and the step went through with `playAll` false (0x007E43F8, [`rules::skips_when_seeking`]), the
    /// actions it passed over never starting ([`Playing::start_actions`] from the time shown).
    fn step(&mut self, dt: f32) -> bool {
        let before = self.stepped;
        let go = self.clock.update(dt);
        // State 3's call of Step, 0x007E4406; a seek's is the same call with `playAll` false (state 5's, 0x007E44C6, is the
        // scrub's: the player enters it only with the +0x99 bit 4 at 0x007E3D30, which none of its writers sets).
        self.step_to(self.clock.t, go.play_all);
        self.start_actions(if go.reset { self.clock.t } else { before });
        go.reset
    }

    /// `CutscenePlayer::SeekToNextSkipMarker` (0x007CF2E0): the clock's seek target becomes the next skip marker the seconds
    /// have not reached; the next update goes there (state 3, 0x007E4306); false where there is none.
    fn seek_marker(&mut self) -> bool {
        self.clock.seek_to_next_skip_marker(&self.markers)
    }

    /// The step (`0x007DD4C0`): every action's start and stop in (the time before, t] and t itself, each time in turn, each
    /// actor advanced through it (`Actor::Advance` 0x007DA1E0); then what the whole of it shows: the camera, and the frame
    /// effects live at t. An actor's state carries from one step to the next: its place and turn are what the actions last set.
    ///
    /// `play_all` is `Step`'s flag (0x007DD4C0's second argument, `playAll`): set for a frame's step, clear for a
    /// seek's (`seek_marker`), which leaves out the actions that skip when seeking ([`rules::skips_when_seeking`]).
    fn step_to(&mut self, t: f32, play_all: bool) {
        let before = std::mem::replace(&mut self.stepped, t);
        // The step's own time is among them (0x007DA0F0's final rule).
        let times = step_times(&self.cut, &self.actors, !play_all, before, t);
        let heights: Vec<f32> = self.actors.iter().map(|a| a.height.unwrap_or(DEFAULT_HEIGHT)).collect();
        let ctx = Ctx {
            name: &self.name,
            cut: &self.cut,
            stage: self.stage,
            stage_file: self.stage_file.as_ref(),
            henchman: self.henchman,
            heights: &heights,
            order: &self.step_order,
            auto_lift: self.auto_lift.unwrap_or(0.0),
            conversation: self.line.is_some(),
            incoming: self.incoming,
            seeking: !play_all,
            fps: self.clock.fps,
            grid: crate::movement::walk::current(),
            light_occlusion: self.cut.light_occlusion,
        };
        let mut player = PlayerState {
            camera_id: self.camera_id,
            subtitle: self.subtitle,
            fog: self.fog,
            offset: self.offset,
        };
        // `Step` clears each actor's applied-look flag before its times (0x007DD4C0, the store of +0x162 at the head of the function).
        for acted in &mut self.actors {
            acted.realign.step();
        }
        // Each time, the actors in the player's sorted list (`Step` 0x007DD4C0 over +0x1CC, sorted at 0x007E3F45): the later
        // one's camera, subtitle and fog stand.
        for time in times {
            for &a in &self.step_order {
                let positions: Vec<Option<Vec3>> = self.actors.iter().map(|x| x.position).collect();
                advance(&ctx, a, time, play_all, &positions, &mut self.actors[a], &mut player);
            }
        }
        self.camera_id = player.camera_id;
        self.subtitle = player.subtitle;
        self.fog = player.fog;
        self.offset = player.offset;
        self.derive(t);
    }

    /// What the actors' state shows at t: the frame effects live (each its own instance, 0x007D4500) and the camera.
    fn derive(&mut self, t: f32) {
        let camera_id = self.camera_id;
        let mut frame_effects: Vec<crate::render::frame::CutEffect> = Vec::new();
        for (actor_at, actor) in self.cut.actors.iter().enumerate() {
            for (action_at, x) in actor.actions.iter().enumerate() {
                // A frame buffer effect (AFBE) runs from its start to before its stop: the step updates each action
                // at its exact stop, where tLocal = stop - start removes it (0x007D47AF-0x007D47E0, 0x007D8B00).
                // Every live action has its own instance (0x007D4525): each parameter its curve at the cut's time
                // or its base, the one named Time the action's own time (SetFloat 0x0045ED90, unclamped; a vector's
                // element by the curve's number). Enabled while its actor is the cut's master or the active camera
                // (actor +0x24, player +0x1D8; 0x007D4536).
                // The effect is in force only while the action is live, so there is no registration to take back as
                // ActionFrameBufferEffect::Reset (0x007D4800) does from the exe's effect list.
                if x.kind_type != FRAME_BUFFER_EFFECT || x.start - NEAR > t || t >= x.stop {
                    continue;
                }
                let mut effect = crate::render::frame::CutEffect {
                    actor: actor_at,
                    action: action_at,
                    effect: x.effect.clone(),
                    enabled: actor.master || camera_id == Some(actor.id),
                    ..default()
                };
                for p in &x.parameters {
                    let v = if p.name == "Time" {
                        t - x.start
                    } else {
                        p.curve.map_or(p.value, |curve| sample(x, curve, t))
                    };
                    match p.vector {
                        Some(element) => effect.vectors.push((p.name.clone(), element, v)),
                        None => effect.floats.push((p.name.clone(), v)),
                    }
                }
                frame_effects.push(effect);
            }
        }
        self.frame_effects = frame_effects;
        self.camera = camera_id.and_then(|id| {
            let at = self.cut.actors.iter().position(|a| a.id == id)?;
            let acted = &self.actors[at];
            let eye = acted.position?;
            // Already turned toward its camera target by the crossing of category 50 ([`cross_fifty`]).
            let turn = acted.orientation.unwrap_or(self.stage.1);
            Some((eye, turn, acted.fov.unwrap_or(DEFAULT_FOV)))
        });
    }

    /// A step to `t` as a normal frame makes it (tests).
    #[cfg(test)]
    fn run_to(&mut self, t: f32) {
        self.step_to(t, true);
    }

    /// The state as of the time shown, stepped to it (tests).
    #[cfg(test)]
    fn pose_all(&mut self) {
        self.step_to(self.clock.t, true);
    }

    /// An actor's animations live at t, each its action, weight and clip time.
    fn weights(&self, actor: usize) -> Vec<(usize, f32, f32)> {
        let t = self.clock.t;
        let mut out = Vec::new();
        for (i, x) in self.cut.actors[actor].actions.iter().enumerate() {
            if x.kind_type != ANIMATION || !covers(x, t) {
                continue;
            }
            let local = (t - x.start).min(x.stop - x.start - 0.001).max(0.0);
            let clip_time = x.speed * local + x.start_offset;
            let weight = (sample(x, 0, t) / 100.0).clamp(0.0, 1.0);
            out.push((i, weight, clip_time));
        }
        out
    }
}

/// The subtitle of a script's cutscene, at the bottom of the screen.
#[derive(Component)]
struct Subtitle;

/// The bars over the top and bottom of the screen while a script's cutscene or a conversation
/// plays, over the HUD: cutscene.gfx's and conversation.gfx's two black bars, sized to crop the
/// picture to 16:9 (none at 16:9, 5% each at 16:10, 12.5% at 4:3: lib-agent-2, 2026-10-18).
#[derive(Component)]
struct Letterbox;

/// The share of the screen's height each bar takes, in percent, for a window's aspect.
fn letterbox(aspect: f32) -> f32 {
    ((1.0 - aspect / (16.0 / 9.0)) * 50.0).max(0.0)
}

fn setup_subtitle(mut commands: Commands) {
    for top in [true, false] {
        commands.spawn((
            Letterbox,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                top: if top { Val::Px(0.0) } else { Val::Auto },
                bottom: if top { Val::Auto } else { Val::Px(0.0) },
                height: Val::Percent(letterbox(16.0 / 10.0)),
                ..default()
            },
            BackgroundColor(Color::BLACK),
            GlobalZIndex(10),
            Visibility::Hidden,
        ));
    }
    commands.spawn((
        Subtitle,
        GlobalZIndex(11),
        Text::new(""),
        // The cutscene screen's subtitle: top centre, gold (#cfbe5f), its size 16 at the movie's
        // scale, taken here as 22 px.
        TextFont {
            font_size: bevy::text::FontSize::Px(22.0),
            ..default()
        },
        TextColor(Color::srgb_u8(0xcf, 0xbe, 0x5f)),
        TextShadow::default(),
        TextLayout::justify(Justify::Center),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(10.0),
            right: Val::Percent(10.0),
            top: Val::Percent(2.0),
            ..default()
        },
    ));
}

/// The tag of the stage camera a JumpToCamera goes to (its first run, 0x007DF35F to 0x007DF45D;
/// lib-agent-2, DAOLib dev/CUTSCENES.md, #203): with CutsceneActionStageCameraHenchman (5571, which
/// wins) the default camera (StagePlaceDefaultCamera) of the place the henchman's actor is first
/// sent to by a JumpToPlace, or the action's own tag where that actor has none, or "" where there
/// is no henchman's actor; with CutsceneActionStageCameraDefault (5570) the default camera of the
/// place the action's tag names (0x007D1E10, "" where no place has it); else the tag itself.
fn camera_tag(x: &CutsceneAction, file: &daolib_sys::Stage, cut: &Cutscene, henchman: Option<usize>) -> String {
    let default_of = |place: &str| file.place(place).map(|p| p.default_camera.clone()).unwrap_or_default();
    if x.stage_camera_henchman {
        let Some(actor) = henchman.and_then(|i| cut.actors.get(i)) else {
            return String::new();
        };
        return match actor.actions.iter().find(|a| a.kind_type == JUMP_TO_PLACE) {
            Some(first) => default_of(&first.tag),
            None => x.tag.clone(),
        };
    }
    if x.stage_camera_default {
        return default_of(&x.tag);
    }
    x.tag.clone()
}

/// What a stage camera's look-at reads of the cut (`ActionJumpToCamera::PlaceStageCamera` 0x007DEAF0): the stage, the cut's actors
/// in the player's list order (+0x1CC, [`Playing::step_order`]), their heights by actor, and the ground.
struct StageView<'a> {
    stage: (Vec3, Quat),
    file: Option<&'a daolib_sys::Stage>,
    cut: &'a Cutscene,
    order: &'a [usize],
    heights: &'a [f32],
    ground: Option<&'a crate::movement::ground::Ground>,
}

impl StageView<'_> {
    /// Over the actors in the player's list order, core's port of `CutscenePlayer::FindActorJumpedToPlaceAt` (0x007D0360,
    /// [`rules::find_actor_jumped_to_place_at`]): the actor with a JumpToPlace (25) action of this tag begun by `time` that
    /// stops the latest. This only gathers the stage's actors for it.
    fn jumped_to(&self, tag: &str, time: f32) -> Option<usize> {
        // `ApplyLookAtHeight` takes each place's actor so (the call at 0x007DE095).
        let jumps: Vec<Vec<(&str, f32, f32)>> = self
            .order
            .iter()
            .map(|&a| {
                self.cut.actors[a]
                    .actions
                    .iter()
                    .filter(|x| x.kind_type == JUMP_TO_PLACE)
                    .map(|x| (x.tag.as_str(), x.start, x.stop))
                    .collect()
            })
            .collect();
        rules::find_actor_jumped_to_place_at(&jumps, tag, time).map(|k| self.order[k])
    }

    /// `Actor::GetStagePlacePosition` (0x007D3600) of a tag in the world: the stage's place put by the stage's turn and place
    /// (`RotateVector` of the stage's orientation, plus its position: 0x007DC8B4..); a place the stage lacks is at its origin
    /// (the out vector is zeroed first).
    fn get_stage_place_position(&self, tag: &str) -> Vec3 {
        let local = self
            .file
            .and_then(|f| f.place(tag))
            .map_or(Vec3::ZERO, |p| Vec3::from_array(p.position));
        self.stage.0 + self.stage.1 * local
    }

    /// `Action::GetGroundDelta` (0x007DC890): how far `SnapToWalkmesh` moves the place's world position in z, 0 where it finds no
    /// ground.
    fn get_ground_delta(&self, tag: &str) -> f32 {
        let at = self.get_stage_place_position(tag);
        self.ground
            .and_then(|g| snap_to_walkmesh(at, |p, range| g.trace_ground_height(p, range)))
            .map_or(0.0, |snapped| snapped.z - at.z)
    }

    /// `PlaceStageCamera`'s follow-up for the camera's LookingAtType (0x007DEC12; `ApplyLookAtPitch`'s call at 0x007DEC25): type 2 pitches toward the place it looks at
    /// (`ApplyLookAtPitch` 0x007DE220, [`rules::apply_look_at_pitch`], with LookingFrom as A and LookingAt as B, 0x007DEAF0's two
    /// strings), type 1 and 3 lift its height (`ApplyLookAtHeight` 0x007DE060, [`rules::apply_look_at_height`], an actor's height less 1.75 at 0x007DE0BE: the primary place, then
    /// each secondary split at spaces, backslashes and colons (0x00AF0CA4's first characters, the rest unread)), anything
    /// else nothing. `time` is the action's start (+0x4), at which the actors are looked for. The pose is what the stage put:
    /// its position and orientation.
    fn place_stage_camera(
        &self,
        camera: &daolib_sys::StageCamera,
        time: f32,
        position: Vec3,
        orientation: Quat,
    ) -> (Vec3, Quat) {
        let height_of = |tag: &str| {
            self.jumped_to(tag, time)
                .map(|a| self.heights.get(a).copied().unwrap_or(DEFAULT_HEIGHT))
        };
        match camera.looking_at_type {
            2 => {
                let (a, b) = (camera.looking_from.as_str(), camera.looking_at.as_str());
                let (Some(height_b), Some(height_a)) = (height_of(b), height_of(a)) else {
                    return (position, orientation);
                };
                let (position, turn) = rules::apply_look_at_pitch(
                    position.to_array(),
                    core_quat(orientation),
                    &rules::PitchPlaces {
                        height_a,
                        ground_delta_a: self.get_ground_delta(a),
                        ground_delta_b: self.get_ground_delta(b),
                        height_b,
                        place_a: self.get_stage_place_position(a).to_array(),
                        place_b: self.get_stage_place_position(b).to_array(),
                    },
                );
                (Vec3::from_array(position), from_core(turn))
            }
            1 | 3 => {
                let places: Vec<rules::LookPlace> = std::iter::once(camera.looking_at.as_str())
                    .chain(
                        camera
                            .looking_at_second
                            .split([' ', '\\', ':'])
                            .filter(|t| !t.is_empty()),
                    )
                    .map(|tag| rules::LookPlace {
                        ground_delta: self.get_ground_delta(tag),
                        actor_height: height_of(tag),
                    })
                    .collect();
                (
                    position + Vec3::Z * rules::apply_look_at_height(camera.looking_at_type, &places),
                    orientation,
                )
            }
            _ => (position, orientation),
        }
    }
}

/// The stage of a line's cut: with StageAtCurrentLocation the speaker's place, heading from the
/// speaker to the hero (0x007CD030, 0x007CD040); else the area's StageList entry of the line's
/// ConversationStageName (exact name) nearest the hero, its heading's yaw alone (0x007D2AA0); else none.
/// An empty ConversationStageName is none either way.
///
/// A stage the area does not have is none as well, and `None` is the exe's false: 0x007D2AA0 (ID 20798) returns 0 before it sets the stage, which
/// keeps the player's constructor's identity (0x007E27A7), and its caller in ID 13898 (0x0068E584) does not test
/// the result and plays the cut all the same, so its actors and camera are put in the world's own frame (DAOLib
/// dev/CUTSCENES.md, "The stage"). The exterior's `pre210_flemeth` opened inside Flemeth's hut is such a cut: its
/// stage `pre210st_flemeth` is the exterior's, and the scene plays at the world's origin, some 58 m from the hut's
/// level, in the cleared black frame (#199). Checked in the running game (#292): Wynne's `1p_200_noparty_wynne` lines 259
/// to 265, forced in the Brecilian forest with the party-at-camp flag set, play in the black frame and end with the party
/// at the origin (room -3) there too; the stage is the party camp's (`cam100ar_camp_plains`' StageList), and the line is
/// reached only while the camp's flag is set, which the hero's leaving the camp clears (`paragon_core::controlled_exits_area`).
///
/// `CutscenePlayer::SetStageByTag` (0x007D2AA0): `None` is its false, after which the cut's stage resource (.stg) is not bound
/// (the find of the type 3 resource, 0x007D2C16, and the store to +0xC0 are on the success path alone, 0x007D2BBC) and the cut's places and
/// cameras have no file to resolve against.
fn set_stage_by_tag(
    line: &ConversationLine,
    area: Option<&crate::world::area::Area>,
    hero: Vec3,
    speaker: Option<Vec3>,
) -> Option<(Vec3, Quat)> {
    // The empty tag fails first, StageAtCurrentLocation or not (0x007D2AED), and a missing speaker fails that branch
    // without falling back to the tag (0x007D2B43).
    if line.stage.is_empty() {
        return None;
    }
    if line.stage_at_speaker {
        let speaker = speaker?;
        // The leader less the speaker, normalised in 3D, (1,0,0) below a squared length of 1e-6 (0x007D2B6E), then
        // ToAngle's atan2(-x, y) (0x007D2BD6).
        let way = hero - speaker;
        let way = if way.length_squared() < 1e-6 {
            Vec3::X
        } else {
            way.normalize()
        };
        return Some((speaker, Quat::from_rotation_z((-way.x).atan2(way.y))));
    }
    let nearest = area.and_then(|a| {
        let named: Vec<_> = a.stages.iter().filter(|s| s.tag == line.stage).collect();
        let at: Vec<[f32; 3]> = named.iter().map(|s| s.at.to_array()).collect();
        paragon_core::staging::nearest_entry_xy(&at, hero.to_array()).map(|i| named[i])
    });
    match nearest {
        Some(s) => {
            let f = s.turn * Vec3::Y;
            Some((s.at, Quat::from_rotation_z((-f.x).atan2(f.y))))
        }
        None => {
            warn!("line cut: no stage {} in the area", line.stage);
            None
        }
    }
}

/// The object an actor's mapping tag binds: LoadCutscene's replacement for the tag, else the
/// conversation's owner for OWNER and the party's leader for PLAYER (the resolver's party +0x1E8, #297), else the active object of that tag in
/// the hero's area nearest the hero (the conversation's resolver 0x007F2D80, 0x006973B0: lib-agent-2);
/// none, and the actor is a bare model of its own.
///
/// An actor named `HENCHMAN...` takes the next of the party's members, not the one its number says (`Actor::Bind`
/// 0x007E3751: the cut player's counter at +0x17C goes up first, and is the `index` `Conversation::ResolveObjectTag` takes
/// over the tag's digits; a member already bound by an actor of the cut is passed over, the next tried, until the list's end
/// answers none), and any other tag's object is bound once to a cut ([`Henchmen::bound`], the vector at +0xFC).
fn bound_object(
    world: &ScriptWorld,
    actor: &CutsceneActor,
    replacements: &[(String, u32)],
    taken: &mut Henchmen,
) -> Option<u32> {
    let tag = actor.mapping_tag.as_str();
    if tag.is_empty() {
        return None;
    }
    if let Some((t, o)) = replacements.iter().find(|(t, _)| t.eq_ignore_ascii_case(tag)) {
        // OWNER is the resolver's own (0x007F2D80), so a second actor of it is passed over as any tag's; a replacement
        // `LoadCutscene` was given binds the actor before the resolver is asked.
        return (t != "OWNER" || !taken.bound.contains(o)).then_some(*o);
    }
    let found = if tag.starts_with("HENCHMAN") {
        // The do-while of 0x007E37A2: the counter up, the tag resolved, round again for one already bound.
        loop {
            taken.counter += 1;
            match party_member_of(world, tag, replacements, taken.counter) {
                Some(Some(member)) if taken.bound.contains(&member) => {}
                Some(member) => break member,
                None => break nearest_by_tag(world, tag, replacements),
            }
        }
    } else if tag == paragon_core::conversation::PLAYER_TAG {
        // An exact compare (`operator==` against the string at 0xB24698, 0x007F2DDF): "Player" is an ordinary tag.
        Some(paragon_core::leader(&world.0))
    } else {
        match party_member_of(world, tag, replacements, 0) {
            Some(member) => member,
            None => nearest_by_tag(world, tag, replacements),
        }
    };
    // Bound where the object is (`GetObjectById` answers it) and was not bound before; the id is then kept (0x007E3831).
    let found = found.filter(|id| !taken.bound.contains(id) && world.0.get(*id).is_some());
    taken.bound.extend(found);
    found
}

/// What a cut remembers of the party's members it has put on its stage: the player's counter (+0x17C, 0 at the start) of the
/// `HENCHMAN` actors bound, and the ids of the objects bound by a resolved tag (the vector at +0xFC).
#[derive(Default)]
struct Henchmen {
    counter: usize,
    bound: Vec<u32>,
}

/// The active object of a tag nearest the conversation's owner (the cut's `OWNER` replacement), else the party's leader, in
/// the reference's area (`CCObject::FindNearestByTag` 0x006973B0, which the resolver 0x007F2D80's last branch calls: the
/// tag filtered by `FUN_004c3bc0`, the reference's own distance, a later tie replacing: 0x00697613).
fn nearest_by_tag(world: &ScriptWorld, tag: &str, replacements: &[(String, u32)]) -> Option<u32> {
    let owner = replacements
        .iter()
        .find(|(t, _)| t == "OWNER")
        .map_or(paragon_core::OBJECT_INVALID, |(_, o)| *o);
    paragon_core::conversation::nearest_by_tag_of_owner_or_leader(&world.0, tag, owner, false)
}

/// A party member named by a mapping tag (`Conversation::ResolveObjectTag` 0x007F2D80, tags of ten UTF-16 units or more
/// that begin `HENCH`, the comparisons exact in case: `std::wstring::compare` under `StartsWith` 0x004C2E50 and `operator==`
/// 0x004C0DE0): `HENCH:<tag>` the member of the party's list (+0x234) after its first whose tag (the string at the
/// object's +0xB8, the one its tag is kept in) is the rest (the loop starts at 1, the hero's place skipped), none where there
/// is no such member; any other `HENCH...` the member at `index` of that list, which is the digits from the tenth
/// character read by `wcstol` with base 0 (`ScriptBackend::ForScript_StringToInt` 0x004C0950: blanks, a sign, 0x for hex, a
/// leading 0 for octal, 0 for none) when no `index` is given (0), none where it is past the list's end (a negative one is
/// a huge unsigned one) or the member is the owner the resolver was given (0x007F2F66, which answers -1; the cut
/// player's +0x244, the `OWNER` replacement here). Answers `Some(None)` for a tag of this kind that names no one, `None`
/// for any other tag.
fn party_member_of(
    world: &ScriptWorld,
    tag: &str,
    replacements: &[(String, u32)],
    index: usize,
) -> Option<Option<u32>> {
    if tag.encode_utf16().count() < 10 || !tag.starts_with("HENCH") {
        return None;
    }
    let party = paragon_core::members_in_order(&world.0);
    let owner = replacements.iter().find(|(t, _)| t == "OWNER").map(|(_, o)| *o);
    rules::party_member_of(&party, |m| world.0.get(m).map(|o| o.tag.clone()), tag, owner, index)
}

/// `CutscenePlayer::ApplyHenchmanActions` (0x007DF120, called from `BindObjectToActor` at 0x007E31CF when the henchman's actor is first
/// bound), whole, as core's [`rules::apply_henchman_actions`]: the henchman actor's animation actions after the first removed, the
/// cut's own henchman list (CutsceneHenchmanActions, +0x230) added to it, and the head-tracking actions aimed at
/// [`HENCHMAN_TARGET`] (0x007DF2B1) removed from the henchman's list and aimed at its id (`Actor+0x1C`) on every other actor.
fn apply_henchman_actions(cut: &mut Cutscene, henchman: usize) {
    let id = i32::try_from(cut.actors[henchman].id).unwrap_or(-1);
    let mut lists: Vec<Vec<CutsceneAction>> = cut.actors.iter_mut().map(|a| std::mem::take(&mut a.actions)).collect();
    rules::apply_henchman_actions(
        &mut lists,
        henchman,
        id,
        &cut.henchman_actions,
        |x| x.kind_type,
        |x| &mut x.actor,
    );
    for (actor, list) in cut.actors.iter_mut().zip(lists) {
        actor.actions = list;
    }
}

/// Binds a cut's actors: a mapped one to the area's creature (made active and shown, the module
/// told, its commands cleared, held from its update), any other that moves or plays to a figure of
/// its own. Each mapped actor's bind is `CutscenePlayer::BindObject`'s (its call of `BindLookAt` at 0x007CF3B8).
#[allow(clippy::too_many_arguments)]
fn bind(
    commands: &mut Commands,
    playing: &mut Playing,
    world: &mut ScriptWorld,
    scripts: &mut dyn paragon_core::conversation::Scripts,
    replacements: &[(String, u32)],
    creatures: &Query<(Entity, &ScriptObject, &Transform)>,
    mut participants: Option<&mut Participants>,
) {
    // In the list's order as state 1 binds (0x007E3E20, after the moves at 0x007E3DD8): a `HENCHMAN` actor takes the party's
    // next member in that order.
    for &i in &playing.bind_order {
        let actor = &playing.cut.actors[i];
        let acted = &mut playing.actors[i];
        if let Some(object) = bound_object(world, actor, replacements, &mut playing.henchmen)
            && let Some((entity, _, at)) = creatures.iter().find(|(_, o, _)| o.0 == object)
        {
            let mut henchman_bound = false;
            acted.entity = Some(entity);
            acted.object = Some(object);
            acted.bound_at = Some(*at);
            // The bind record takes the object's facing as the creature update before it left it (BindObjectToActor 0x007E30B0,
            // +0x130): a turn the owner began at the conversation's entry is kept to the release.
            if let Some(o) = world.0.get_mut(object) {
                o.set_facing(at.rotation.to_euler(EulerRot::ZYX).0.to_degrees());
            }
            acted.bound_place = world.0.get(object).map(|o| (o.position, o.facing()));
            paragon_core::set_object_active(&mut world.0, object, true); // CCObject::SetActive 0x00698CD0
            // Whether its model is in the scene as bound: `Actor::SetVisible` tests the scene's list itself (its CALL at 0x007D4358,
            // 0x007D4363), so a creature still out of it is so here too.
            acted.out_of_scene = !world.0.get(object).is_some_and(|o| o.scene.listed());
            if let Some(o) = world.0.get_mut(object) {
                // What this actor keeps on of the look it was bound in (Actor::Bind, at 0x007E3C29; character::CUT_WORN).
                o.state
                    .insert(crate::creature::character::CUT_WORN, i32::from(actor.inventory));
                // BindObjectToActor (the caller of ApplyHenchmanActions): only while the player has no henchman actor
                // yet (+0x22C == 0), the cut having a henchman tag (+0x224), and the object's tag is it (the compare at +0x210).
                if playing.henchman.is_none()
                    && !playing.cut.henchman_tag.is_empty()
                    && o.tag.eq_ignore_ascii_case(&playing.cut.henchman_tag)
                {
                    playing.henchman = Some(i);
                    henchman_bound = true;
                }
            }
            // `ForceModelLevel` (CALL 0x007CD160 at 0x007E39C6) on the model `GetEntity` gives (0x007CF410: a mapped creature's),
            // before BindObject (at 0x007E3A00), whose `SaveLodState` therefore keeps the forced levels: the release puts them
            // back, so the creature keeps the cut's levels after it (#467).
            if let Some(o) = world.0.get_mut(object) {
                o.force_model_level(actor.lod);
            }
            // BindObject (0x007CF390): through the conversation's participants for a line's cut, which bind a creature the
            // first time only (BindParticipant 0x007F1E90); BindLookAt (0x007F2460) direct for a script's. A participant is
            // frozen while it is listed (participants.rs), so only a script's cut's actor is given its update back at its
            // release.
            let first = participants.as_deref_mut().is_none_or(|p| p.bind_participant(object));
            // A participant's first bind ends its barks before the bind (`Clear(id, 0, 0)` at 0x007F1EBA), the ambient
            // manager's (`World::bark_clears`, taken by dialogue.rs in the same frame).
            if first && participants.is_some() {
                world
                    .0
                    .bark_clears
                    .push(paragon_core::conversation::BarkClear::of(object, false));
            }
            if first && bind_effects(world, scripts, object) && participants.is_none() {
                playing.froze.push(object);
            }
            // The end of Actor::Bind (UpdatePoseTransition 0x007CE490, called at 0x007E3CF4, once per actor): the creature's
            // record takes the actor's ambient pattern for the release to restore (0x007F0790).
            if let Some(p) = participants.as_deref_mut() {
                p.set_ambient(object, actor.ambient_anim);
            }
            commands.entity(entity).try_insert(Acting);
            if henchman_bound {
                apply_henchman_actions(&mut playing.cut, i);
            }
            continue;
        }
        let acts = actor
            .actions
            .iter()
            .any(|x| matches!(x.kind_type, ANIMATION | POSITION | ORIENTATION));
        let null = actor.model.is_empty() || actor.model.eq_ignore_ascii_case("tools_null");
        // An effect's model (fxm_, fxa_: the mercury, a transition's glow) is the effects' to draw
        // (#28), not a figure's.
        let effect = actor.model.to_ascii_lowercase().starts_with("fx");
        if actor.master || !acts || effect || (null && actor.creature.is_empty()) {
            continue;
        }
        let template = if actor.creature.is_empty() {
            // A name works with or without its extension: as given, then with `.mmh` (Actor::Bind 0x007E38EF through
            // CreateModelNode 0x005275C0, `.mmh` at 0x00AF6C70); the figure's files are named by adding it.
            actor.model.trim_end_matches(".mmh").to_owned()
        } else {
            actor.creature.trim_end_matches(".utc").to_owned()
        };
        // Drawn where its origin puts it until its tracks say otherwise.
        let at = playing.stage.0 + playing.stage.1 * Vec3::from_array(actor.origin_position);
        let turn = playing.stage.1 * quat(actor.origin_orientation);
        let entity = commands
            .spawn((
                Name::new(format!("cutscene figure {}", actor.name)),
                Figure {
                    template,
                    at,
                    turn,
                    drawn: false,
                    inventory: actor.inventory,
                },
                Acting,
            ))
            .id();
        acted.entity = Some(entity);
        acted.figure = true;
    }
    suspend_area(world, playing);
    info!(
        "cutscene {}: {} actors bound to the area's creatures, {} figures",
        playing.name,
        playing.actors.iter().filter(|a| a.object.is_some()).count(),
        playing.actors.iter().filter(|a| a.figure).count()
    );
}

/// `EC::Cutscene::Actor::SetVisible` (0x007D4220) for what of it reaches the creature's effects: an actor whose model is a
/// crust parent (another actor's crust parent id, +0x508, is its id; the first branch, 0x007D4262 on) only has the model's own
/// show or hide flag changed (slot 0xA4 asked at 0x007D42DC, then 0x9C or 0xA0 and 0x130, and the call ends): no scene
/// membership, no effects. One with no model (holder slot 0x60 null) is only added to or taken from the scene's list
/// (`ISceneInstance::AddObject` 0x0053A260, which appends it to the scene's list, CALL at 0x007D43EF; `RemoveObject`, CALL at 0x007D4401) with no effects run (0x007D43A1): `acted.entity`, the model, is that test here. The flag is `CutHidden` and the figure's visibility (`update`), so here it does nothing. Any other, with its model put into the scene or taken out of it (the model's membership of the scene's list not as
/// asked, [`Acted::out_of_scene`]) and a creature mapped with a model in the area, has the creature's effects run (`visible`,
/// CALL at 0x007D43BA) or taken off (CALL at 0x007D43D6) through `CCCreature::SetEffectsActive` (0x006A0F10,
/// [`paragon_core::set_effects_active`]). The model's own show and hide is `CutHidden` and the figure's visibility
/// (`update`).
fn set_visible(world: &mut paragon_core::World, actors: &[CutsceneActor], i: usize, acted: &mut Acted, visible: bool) {
    let id = actors[i].id as i32;
    let is_crust_parent = actors.iter().any(|a| a.crust_parent == Some(id));
    let (Some(object), Some(_model)) = (acted.object, acted.entity) else {
        return;
    };
    if is_crust_parent || acted.out_of_scene == !visible {
        return;
    }
    acted.out_of_scene = !visible;
    paragon_core::set_effects_active(world, object, visible);
}

/// A cutscene let go: its figures gone, its creatures put back (a script's where they were bound; a
/// line's at their final places on the stage, flattened, where a track moved them, but one a script
/// moved since binding where the script put it) and given back their own update.
///
/// The teardown (0x007E10A0, at 0x007E1396-0x007E1511; DAOLib dev/CUTSCENES.md, 172313c): a line cut's
/// creature (put back 0) whose place and facing both equal the bind record's (0x004D4EB0, exact float
/// equality) goes to the stage's FinalPos; any other is set at its own place (SetPosition 0x00695540
/// with its current place), so it stays where a script put it: arl100pt_meet_at_mill's UT_LocalJump of
/// Teagan to the mill, in his conversation's last action, is kept (#218).
fn release(
    commands: &mut Commands,
    mut playing: Playing,
    world: &mut ScriptWorld,
    participants: Option<&mut Participants>,
) {
    let leader = paragon_core::leader(&world.0);
    // Each sound action's destructor (0x007D91A0): stopped where the player's +0x1B4 byte is set (0x007D9209), else
    // pinned to play out.
    let stop = playing.shows_continue();
    commands.queue(move |w: &mut World| {
        if let Some(mut sounds) = w.get_resource_mut::<bevy::ecs::message::Messages<CutsceneSound>>() {
            sounds.write(CutsceneSound::Release { stop });
        }
    });
    // Each ChangeVisibility action's destructor (0x007DBAE0) runs `Reset` (0x007D44D0): `Actor::SetVisible` with the mapped
    // creature's own active byte (`IsActive`, slot 0x6C of the holder at +0x70), true with no creature mapped.
    for i in 0..playing.actors.len() {
        if playing.cut.actors[i]
            .actions
            .iter()
            .any(|x| x.kind_type == CHANGE_VISIBILITY)
        {
            let active = playing.actors[i]
                .object
                .and_then(|object| world.0.get(object))
                .is_none_or(|o| o.active);
            set_visible(&mut world.0, &playing.cut.actors, i, &mut playing.actors[i], active);
        }
    }
    // `CutscenePlayer::Teardown` (0x007E10A0) calls `Actor::Reset` (0x007D8920) on every actor first; its look-at part is the look-at's own
    // system's (`ActorReset`), told whether the cut's conversation lists the actor (`FindConversationParticipant` 0x007CD250).
    for acted in &playing.actors {
        if let Some(entity) = acted.entity.filter(|_| !acted.figure) {
            let participant = acted
                .object
                .is_some_and(|o| participants.as_deref().is_some_and(|p| p.ids().contains(&o)));
            commands
                .entity(entity)
                .try_insert(crate::creature::lookat::ActorReset { participant });
        }
    }
    for (actor, acted) in playing.cut.actors.iter().zip(&playing.actors) {
        let Some(entity) = acted.entity else { continue };
        if acted.figure {
            commands.entity(entity).try_despawn();
            continue;
        }
        // Its face from the cut stopped (~ActionAnimateFace 0x007D98D0): `StopAnimation` (slot 0x1C), which eases its last
        // pose to rest, then `CancelFadeOut` (slot 0x20) where the player's +0x1B4 byte is set (0x007D9944), which leaves it at
        // rest at once. A voice's face plays on.
        let cancel_fade = playing.shows_continue();
        commands.entity(entity).queue_silenced(move |mut e: EntityWorldMut| {
            let Some(play) = e.get::<crate::creature::face::FacePlay>().filter(|f| f.is_cut()) else {
                return;
            };
            let fade = (!cancel_fade).then(|| play.stop_animation()).flatten(); // CALL EDX at 0x007D9932
            e.remove::<crate::creature::face::FacePlay>();
            if let Some(fade) = fade {
                e.insert(fade);
            }
        });
        // Where a script has put it since binding, if it has: places_to_world keeps an acting creature's own
        // place, so only a SetPosition during the cut breaks the match.
        let moved = acted.object.zip(acted.bound_place).and_then(|(object, was)| {
            let o = world.0.get(object)?;
            ((o.position, o.facing()) != was).then_some((o.position, o.facing()))
        });
        // Put back as bound (`Actor::Bind` 0x007E36B0's put-back flag, `paragon_core::cutscene::bind_put_back`): always for a
        // script's cut; in a line's only the party leader, and only with the cut's +0x11D (taken as StageAtCurrentLocation,
        // inferred, #169).
        let put_back = acted
            .object
            .is_some_and(|o| rules::bind_put_back(playing.line.is_some(), playing.at_speaker, leader, o));
        let back = if playing.line.is_none() || put_back {
            acted.bound_at
        } else if let Some((p, facing)) = moved {
            acted.bound_at.map(|b| {
                b.with_translation(Vec3::from_array(p))
                    .with_rotation(Quat::from_rotation_z(facing.to_radians()))
            })
        } else if acted.position.is_some() {
            let (s, q) = playing.stage;
            let at = s + q * Vec3::from_array(actor.final_position);
            let f = q * quat(actor.final_orientation) * Vec3::Y;
            let yaw = (-f.x).atan2(f.y);
            acted
                .bound_at
                .map(|b| b.with_translation(at).with_rotation(Quat::from_rotation_z(yaw)))
        } else {
            None
        };
        let mut e = commands.entity(entity);
        e.try_remove::<Acting>()
            .try_remove::<CutHidden>()
            .try_remove::<crate::render::figure_light::HeldSubset>()
            .try_insert(Released);
        if let Some(mut back) = back {
            // Put on the ground as a run-time SetPosition puts a creature (its snap 0x006B1790, for a
            // move over 0.05 m outside loading: GroundHeight with both rays; lib-agent-2, #72). That
            // the release goes through SetPosition is inferred. A cutscene's end place with a z under
            // the ground left the creature walking below the level for good.
            if let Some(ground) = crate::movement::ground::current() {
                back.translation.z = ground.height(back.translation.to_array());
            }
            e.try_insert(back);
            if let Some(object) = acted.object {
                // Kept by the world as a script's place is, so the drawn one follows.
                world.0.placed.push(object);
                if let Some(o) = world.0.get_mut(object) {
                    o.position = back.translation.to_array();
                    o.set_facing(back.rotation.to_euler(EulerRot::ZYX).0.to_degrees());
                }
            }
        }
    }
    // UnbindObject (0x007CF3D0): a line's cut only marks its creatures for removal from the conversation's participants,
    // which release them when a line with no cut comes, or the conversation ends (dialogue.rs `finish`); a script's cut
    // lets go (ReleaseLookAt 0x007F2800): its creatures' looks built again from what they have equipped
    // (RebuildAppearanceFromEquipment 0x006C1BF0, at 0x007F2881), and CREATURE_SPAWN_DEAD read again (0x007F2B12).
    if playing.line.is_some() {
        if let Some(participants) = participants {
            for object in playing.actors.iter().filter_map(|a| a.object) {
                participants.mark(object);
            }
        }
    } else {
        // Its ReleaseLookAt, CREATURE_SPAWN_DEAD with it, in `finish`.
        for id in playing.actors.iter().filter_map(|a| a.object) {
            let_go(
                &mut world.0,
                &LetGo {
                    id,
                    froze: playing.froze.contains(&id),
                    ambient: -1,
                },
            );
        }
    }
    resume_area(world, &playing);
    info!("cutscene {} let go at {:.2} s", playing.name, playing.clock.t);
}

/// `CutscenePlayer::Update` state 2 (0x007E3F4A-0x007E4017): with the flags byte +0x99's bit 1 set, as `Start` 0x007CD0D0 sets it,
/// the area suspended with `emit` 1 (0x007E3F76, `CCArea::SuspendForCutscene` 0x0067C980: [`paragon_core::suspend_for_cutscene`];
/// its rooms are world/rooms.rs'), then, with bit 2 clear, each object the player bound shown (slot 0x134 with 1,
/// 0x007E4089-0x007E409F). Bit 2 is zero from the constructor (`CutscenePlayer::CutscenePlayer` stores 0 at +0x99) and no method sets it (the setters read
/// are 0x007CD010 for bit 0 and `Start` for bit 1), so the branch is always this one. The area is the player's own (+0x0), which
/// `CutscenePlayer::Load` (0x007E1A00-0x007E1A5E) takes from `CCModule::CurrentArea` (0x005FE470, [`paragon_core::current_area`])
/// when the cut is made; the same area stands when it starts.
fn suspend_area(world: &mut ScriptWorld, playing: &Playing) {
    if let Some(area) = paragon_core::current_area(&world.0) {
        paragon_core::suspend_for_cutscene(&mut world.0, area, true);
    }
    for object in playing.bound_objects() {
        if paragon_core::set_shown_in_room(&mut world.0, object, true) {
            world.0.shown_on.push(object);
        }
    }
}

/// The teardown's end (`CutscenePlayer::Teardown` 0x007E10A0): each object it bound has its automatic showing back (+0x23D set,
/// 0x007E1336, before it is put back), and after them the area is resumed (0x007E1784, `CCArea::ResumeAfterCutscene`
/// 0x0067CAD0: [`paragon_core::resume_after_cutscene`]).
fn resume_area(world: &mut ScriptWorld, playing: &Playing) {
    for object in playing.bound_objects() {
        if let Some(o) = world.0.get_mut(object) {
            o.shown_automatic = true;
        }
    }
    if let Some(area) = paragon_core::current_area(&world.0) {
        paragon_core::resume_after_cutscene(&mut world.0, area);
    }
}

/// A script's LoadCutscene asks (World::ask_cutscene): the player is built before the mode is requested
/// (`GameModeCutsceneData::Create` 0x00692150), so a cut that fails to load, or needs an area when none is current, asks for
/// none and nothing happens (no event 60, #367 review 3.4); one that reads asks for mode 5 (`World::load_cutscene`), at once or
/// on the stack behind the mode playing.
fn take_asked(world: &mut ScriptWorld, install: &daolib_sys::Index, area_shown: bool) {
    for (name, replacements) in std::mem::take(&mut world.0.cutscenes_asked) {
        let stem = name.strip_suffix(".cut").unwrap_or(&name);
        match install.read(&format!("{stem}.cut")).and_then(|b| Cutscene::parse(&b)) {
            Ok(c) if c.area_required && !area_shown => warn!("cutscene {stem}: no area current"),
            Ok(_) => world.0.load_cutscene(name, replacements),
            Err(e) => warn!("cutscene {stem}: {e}"),
        }
    }
}

/// A script's cutscene loaded (LoadCutscene): read and bound, or, where it does not read, ended at
/// once as a skipped one is (its end script run). This is `GameModeCutsceneData::Create` (0x00692150): the player is built first
/// and a cut that fails to load (its state 6) is torn down and gives no data, so no mode is asked for
/// (`World::ask_cutscene`); `GameModeCutscene::AcceptData` (0x00691D20) takes the data's player as the mode's (+0x50) and refuses
/// data with none (`World::take_mode_request`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn load(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
    (mut cache, talks): (ResMut<ScriptCache>, Option<Res<crate::conversation::dialogue::Talks>>),
    mut world: ResMut<ScriptWorld>,
    mut cutscenes: ResMut<Cutscenes>,
    shown: Res<crate::world::level::AreaToShow>,
    creatures: Query<(Entity, &ScriptObject, &Transform)>,
    mut controlled: Query<(
        Entity,
        &ScriptObject,
        &mut crate::scripting::performer::Performer,
        &mut crate::world::level::Walker,
    )>,
) {
    take_asked(&mut world, &install.0, shown.0.is_some());
    let Some(name) = world.0.cutscene.take() else { return };
    let replacements = std::mem::take(&mut world.0.cutscene_replacements);
    let stem = name.strip_suffix(".cut").unwrap_or(&name).to_owned();
    // A line's cut still held by a conversation that has just ended is let go first. A script's cut is never playing here:
    // the take hands a cut over only once the one playing has finished (`World::mode_request_waits`).
    if let Some(old) = cutscenes.playing.take() {
        release(&mut commands, old, &mut world, None);
    }
    let cut = install.0.read(&format!("{stem}.cut")).and_then(|b| Cutscene::parse(&b));
    let cut = match cut {
        // Its area required and none current: the player fails to load and nothing happens.
        Ok(c) if c.area_required && shown.0.is_none() => {
            warn!("cutscene {stem}: no area current");
            world.0.leave_cutscene();
            return;
        }
        Ok(c) => c,
        Err(e) => {
            warn!("cutscene {stem}: {e}");
            world.0.leave_cutscene();
            return;
        }
    };
    info!(
        "cutscene {stem}: {:.1} s at {} fps, {} actors, tree {}, end script {}",
        cut.run_time,
        cut.fps,
        cut.actors.len(),
        cut.blend_tree,
        if cut.end_script.is_empty() {
            "(none)"
        } else {
            &cut.end_script
        }
    );
    // `GameModeCutscene::Enter` (0x00692980) stops the controlled creature's movement controller (`MovementController::HardStop`
    // 0x00A63AF0 on its +0xA30) before the player starts and binds its actors: a hero walking when the cut began stands
    // through it. HardStop stops the controller alone: its move command stays current (the world held through the cut,
    // its sub-action next runs at the creature's first update after it).
    let hero = paragon_core::controlled(&world.0);
    for (entity, object, mut performer, mut walker) in &mut controlled {
        if object.0 == hero {
            crate::scripting::performer::hard_stop(&mut commands, entity, &mut performer, &mut walker);
        }
    }
    let mut playing = Playing::new(stem.clone(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
    let mut scripts = crate::conversation::dialogue::Installed {
        install: &install.0,
        cache: &mut cache,
        talks: talks.as_deref(),
    };
    bind(
        &mut commands,
        &mut playing,
        &mut world,
        &mut scripts,
        &replacements,
        &creatures,
        None,
    );
    cutscenes.playing = Some(playing);
}

/// A cutscene's end, as `GameModeCutscene::Leave` (0x00692450) makes a script's: the player torn down (its creatures put
/// back and each released, `Conversation::ReleaseLookAt` 0x007F2800: core's `release_look_at`, its clip for `settle`), then
/// its end script run (`CVirtualMachine::RunScript(script, -1, 0, -1)` at 0x006925E9) on no object with the world still
/// held and the mode still 5, then the world let go and the controller's take (`World::leave_cutscene`). So the script sees
/// GetGameMode 5 and a standing clock, and a cut or a conversation it asks for is on the stack by the take and is taken
/// there, with no explore between (one event 60). A line's cut has no end script and is not released here (its
/// participants are, dialogue.rs).
fn finish(
    commands: &mut Commands,
    playing: Playing,
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    area_shown: bool,
) {
    let script = playing.line.is_none().then(|| playing.cut.end_script.clone());
    let bound: Vec<(u32, Option<i32>)> = playing
        .actors
        .iter()
        .filter(|_| playing.line.is_none())
        .filter_map(|a| Some((a.object?, a.row_before)))
        .collect();
    release(commands, playing, world, None);
    let Some(script) = script else { return };
    for (object, row_before) in bound {
        crate::scripting::with_functions(world, install, cache, talks, |f| f.release_look_at(object, row_before));
    }
    if !script.is_empty() {
        // A LoadCutscene the script makes is resolved now, its cut read, so its request is on the stack for the take.
        if let Err(e) = crate::scripting::run_now(world, install, cache, talks, &script, paragon_core::OBJECT_INVALID) {
            warn!("cutscene end script {script}: {e}");
        }
        take_asked(world, install, area_shown);
    }
    world.0.leave_cutscene();
}

/// A conversation line's cut let go at once, for an area transition (transition.rs): the conversation
/// stopped there would have it let go by `follow_dialogue` a frame later, after the party's arrival,
/// whose places its release would then undo (#63).
pub fn let_go_line(mut commands: Commands, mut cutscenes: ResMut<Cutscenes>, mut world: ResMut<ScriptWorld>) {
    if cutscenes.playing.as_ref().is_some_and(|p| p.line.is_some())
        && let Some(old) = cutscenes.playing.take()
    {
        release(&mut commands, old, &mut world, None);
    }
}

/// A conversation line's cut: started as its line is shown, let go as the conversation goes on to
/// another line or ends; the replies held until its timer (`GameModeDialog::Update` 0x0068DDD0 offers them once the cut is
/// finished).
#[allow(clippy::too_many_arguments)]
fn follow_dialogue(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
    mut cache: ResMut<ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
    time: Res<Time>,
    mut dialogue: ResMut<crate::conversation::dialogue::Dialogue>,
    mut world: ResMut<ScriptWorld>,
    mut cutscenes: ResMut<Cutscenes>,
    shown: Res<crate::world::level::AreaToShow>,
    creatures: Query<(Entity, &ScriptObject, &Transform)>,
    mut started: Local<Option<LineKey>>,
    mut shown_line: Local<Option<LineKey>>,
) {
    let current = dialogue.current_line();
    let key = current.as_ref().map(|(file, at, ..)| (file.clone(), *at));
    if cutscenes
        .playing
        .as_ref()
        .is_some_and(|p| p.line.is_some() && p.line != key)
        && let Some(old) = cutscenes.playing.take()
    {
        dialogue.set_camera_offset(old.offset);
        release(&mut commands, old, &mut world, dialogue.participants_mut());
    }
    if key.is_none() {
        *started = None;
        *shown_line = None;
    }
    let new_line = key.is_some() && *shown_line != key;
    *shown_line = key.clone();
    // A Skip line's cut never plays (PlayLine passes it over first, 0x007F20E5).
    if let Some((ref file, at, ref line, owner)) = current
        && line.cutscene
        && !line.skip
        && cutscenes.playing.is_none()
        && started.as_ref() != key.as_ref()
    {
        *started = key.clone();
        let cut = if line.cutscene_in_line {
            install
                .0
                .read(&format!("{file}.dlg"))
                .and_then(|b| Cutscene::of_line(&b, at))
        } else {
            let stem = line.cutscene_name.strip_suffix(".cut").unwrap_or(&line.cutscene_name);
            install.0.read(&format!("{stem}.cut")).and_then(|b| Cutscene::parse(&b))
        };
        match cut {
            Ok(cut) => {
                let place = |id: u32| world.0.get(id).map(|o| Vec3::from_array(o.position));
                // The party leader (+0x1E8): the stage's nearest entry is measured from it, and a stage at the speaker's place faces it
                // (SetStageByTag 0x007D2AA0).
                let hero = place(paragon_core::leader(&world.0)).unwrap_or(Vec3::ZERO);
                let speaker = place(crate::conversation::dialogue::speaker_of(&world, owner, line));
                // `GameModeDialog::ShowLine`'s CALL to `SetStageByTag` (0x0068E584).
                let set_stage = set_stage_by_tag(line, shown.0.as_ref(), hero, speaker);
                // The player's constructor leaves the identity where the stage was not set (0x007E27A7).
                let stage = set_stage.unwrap_or((Vec3::ZERO, Quat::IDENTITY));
                let name = if line.cutscene_name.is_empty() {
                    format!("{file} line {at}")
                } else {
                    line.cutscene_name.clone()
                };
                info!(
                    "line cut {name} for {file} line {at}: {:.1} s, {} actors, stage {:?}",
                    cut.run_time,
                    cut.actors.len(),
                    stage.0
                );
                let mut playing = Playing::new(name, cut, stage, key);
                playing.at_speaker = line.stage_at_speaker;
                playing.incoming = dialogue.camera_offset();
                playing.offset = playing.incoming;
                playing.no_voice = line.no_vo_in_game;
                dialogue.cut_line_shown(file, at, playing.line_length());
                if !playing.has_voice_action() {
                    dialogue.cut_is_silent(file, at, time.elapsed_secs());
                }
                // The cut's .stg is bound only where SetStageByTag succeeded (0x007D2BBC, the find and the store to +0xC0 after
                // the success path's SetStage); each of its false returns leaves +0xC0 null.
                if set_stage.is_some() && !playing.cut.stage.is_empty() {
                    let file = playing.cut.stage.to_ascii_lowercase();
                    let file = file.strip_suffix(".stg").unwrap_or(&file);
                    playing.stage_file = install
                        .0
                        .read(&format!("{file}.stg"))
                        .and_then(|b| daolib_sys::Stage::parse(&b))
                        .inspect_err(|e| warn!("line cut: stage {file}.stg: {e}"))
                        .ok();
                }
                // MakeLineCutscene (0x007F0960): only a cut that was built (the null test at 0x007F0AFE returns before it)
                // and is staged at the current location (0x007F0B5C) lets go of every participant but the line's speaker and
                // the conversation's player, before its own are bound; a cut that won't load releases no one.
                if line.stage_at_speaker
                    && let Some(participants) = dialogue.participants_mut()
                {
                    let speaker = crate::conversation::dialogue::speaker_of(&world, owner, line);
                    let released = participants.release_others(speaker, paragon_core::leader(&world.0)); // CALL 0x007F0C29
                    let mut scripts = crate::conversation::dialogue::Installed {
                        install: &install.0,
                        cache: &mut cache,
                        talks: talks.as_deref(),
                    };
                    release_effects(&mut world.0, &mut scripts, &released);
                }
                let owner_tag = [("OWNER".to_owned(), owner)];
                let mut scripts = crate::conversation::dialogue::Installed {
                    install: &install.0,
                    cache: &mut cache,
                    talks: talks.as_deref(),
                };
                bind(
                    &mut commands,
                    &mut playing,
                    &mut world,
                    &mut scripts,
                    &owner_tag,
                    &creatures,
                    dialogue.participants_mut(),
                );
                // `ShowLine` has the box walkers are kept out of set from the stage as the cut starts (`CutscenePlayer::GetStageBounds`
                // 0x007D2CA0 into +0x2D0/+0x2E0, 0x0068E4A5): its places' and cameras' points turned by the stage's heading and moved
                // to its place, widened by a metre. A stage with no file leaves the box as it was.
                if let Some(file) = &playing.stage_file {
                    let points: Vec<[f32; 3]> = file
                        .places
                        .iter()
                        .map(|p| p.position)
                        .chain(file.cameras.iter().map(|c| c.position))
                        .collect();
                    let (at, turn) = playing.stage;
                    let turn = paragon_core::animation::quat::Quat {
                        x: turn.x,
                        y: turn.y,
                        z: turn.z,
                        w: turn.w,
                    };
                    world
                        .0
                        .keep_out
                        .from_stage(paragon_core::cutscene::stage_bounds(&points, at.to_array(), turn));
                }
                cutscenes.playing = Some(playing);
            }
            Err(e) => warn!("line cut of {file} line {at}: {e}"),
        }
    }
    // A line with no cut (or one that would not load, which MakeLineCutscene answers as none): ShowLine's other branch
    // (0x0068E250) adds the line's speaker and the camera partner (GetCameraPartner 0x0068D270), then removes the marked
    // participants and releases all the rest (0x007F12E0, 0x007F0870). The ones it adds are frozen from then.
    if new_line
        && cutscenes.playing.is_none()
        && let Some((_, _, line, owner)) = &current
    {
        let speaker = crate::conversation::dialogue::speaker_of(&world, *owner, line);
        let partner = paragon_core::staging::partner_is(
            paragon_core::controlled(&world.0),
            *owner,
            world.0.hero(),
            paragon_core::OBJECT_INVALID,
        );
        // The box walkers are kept out of: the speaker's place and the camera partner's, widened by a metre (`ShowLine` 0x0068E250,
        // 0x0068E3A0-0x0068E43A: set where the speaker is there, and the partner).
        if let (Some(speaker), Some(partner)) = (world.0.get(speaker), world.0.get(partner)) {
            let (speaker, partner) = (speaker.position, partner.position);
            world.0.keep_out.around(speaker, partner);
        }
        if let Some(participants) = dialogue.participants_mut() {
            admit(&mut world.0, participants, speaker);
            admit(&mut world.0, participants, partner);
            let (mut released, erased) = participants.remove_marked();
            released.extend(participants.release_all(false));
            let mut scripts = crate::conversation::dialogue::Installed {
                install: &install.0,
                cache: &mut cache,
                talks: talks.as_deref(),
            };
            release_effects(&mut world.0, &mut scripts, &released);
            erase(&mut world.0, &erased);
        }
    }
}

/// SetGore (45; update 0x007CFCA0): the bound creature's gore level through the appearance's setter (`Object::set_gore`,
/// `CAppearance::SetGore` 0x00747C40, called at 0x007CFCC8: within 0 and 1) and `CCCreature::ApplyGoreLevel` (0x006B73C0) where
/// it has an appearance record (else `SetModelGoreThreshold` 0x006B1BC0 on its model, which no script-world creature lacks); the
/// creature's own level is what the model then draws (`creature/gore.rs`). Every live update, so here whenever the cut's value
/// reaches the actor. At the cut's end `Actor::Reset` (0x007D8920) calls every action's slot 2, updated or not: the SetGore
/// action's (0x007CFD00, at 0x007CFD10) sets 0.0 through the same setter, so every creature bound to an actor with a SetGore
/// action is clean after, whatever it had before the cut and whether or not its action ran (DAOLib dev/CUTSCENES.md). A
/// creature of the script world only (a figure the cut makes has no level).
fn drive_gore(
    cutscenes: Res<Cutscenes>,
    mut world: ResMut<ScriptWorld>,
    mut driven: Local<std::collections::HashSet<u32>>,
) {
    let mut asked: HashMap<u32, f32> = HashMap::new();
    let mut reset_due: std::collections::HashSet<u32> = std::collections::HashSet::new();
    if let Some(playing) = cutscenes.playing.as_ref() {
        for (acted, actor) in playing.actors.iter().zip(&playing.cut.actors) {
            let Some(object) = acted.object else { continue };
            if !actor.actions.iter().any(|x| x.kind_type == SET_GORE) {
                continue;
            }
            reset_due.insert(object);
            if let Some(gore) = acted.gore {
                asked.insert(object, gore);
            }
        }
    }
    for (&object, &gore) in &asked {
        if let Some(o) = world.0.get_mut(object) {
            o.set_gore(gore);
        }
    }
    // The cut ended (or the actor let its object go): each SetGore action's Reset (0x007CFD00).
    for &object in driven.difference(&reset_due) {
        if let Some(o) = world.0.get_mut(object) {
            o.set_gore(0.0);
        }
    }
    *driven = reset_due;
}

/// `weaponparts.gda` (table 91): its `AttachNode` column names the node of the target's skeleton an ActionLinkToActor row hangs on.
const WEAPON_PARTS: i32 = 91;

/// ActionLinkToActor (0x007D3CF0 Update, 0x007D1150 Unlink): the linked actor's model is attached to a node of the target actor's,
/// `Object::AttachToObjectNode` (0x0054D860, the model's virtual 0xF0) making an `ObjectAttachDependency` that, each frame,
/// puts the model at the node's place plus the node's turn of the offset translation, turned by the node's orientation times the
/// offset rotation (0x00568DB0): a Bevy child of the node's entity with the offset as its local transform. The node is the target's
/// default node (its own entity) when the name is empty (`NodeID` -1, or a table cell left empty), the first crust hook of the id
/// on the target's model when `IsTargetCrust` (`CrustHookMap::FindSlot`, the hook node's name), else the bone `weaponparts.gda`'s
/// `AttachNode` names for the row (0x007D3D2F: table 0x5B, column 0x90028895). A target without the node attaches nothing. Unlink
/// (also Reset and the end of the action) detaches it: the model goes back under the parent it had.
///
/// `AttachToObjectNode` keeps the model's dependency on the same node of the same target (0x0054D950) and only then leaves its
/// emitters be; a new attachment, or one moved to another node of the target (the old dependency detached and deleted,
/// 0x0054D928), has every emitter's motion frames reset once the model is in place (`UpdateMotionFrames(1)`, 0x0054DA2C), so
/// no particle is born along the jump to the node: a [`crate::render::vfx::PlaceTeleport`] of the model. The offset is written
/// only where the link gives one (0x0054D9D1, 0x0054D9F2; a link without UseOffset gives none): a kept dependency then keeps
/// the offset it had, and a new one has its constructor's (0x00542DD0: no translation, no turn), the model on its node.
///
/// The engine's state-5 branch, which writes the node's pose into the actor's own place and orientation (0x007D3EAA..0x007D3F90,
/// its test at 0x007D3EEF), never runs: the player enters state 5 only behind +0x99 bit 4 (0x007E3FA3), which none of its
/// writers sets.
#[allow(clippy::type_complexity)]
fn drive_links(
    cutscenes: Res<Cutscenes>,
    install: Res<crate::world::level::Install>,
    mut commands: Commands,
    children: Query<&Children>,
    names: Query<&Name>,
    hooks: Query<&crate::creature::model_parts::CrustHook>,
    parents: Query<&ChildOf>,
    mut transforms: Query<&mut Transform>,
    mut active: Local<HashMap<Entity, (Option<Entity>, Entity)>>,
    mut teleports: MessageWriter<crate::render::vfx::PlaceTeleport>,
) {
    let mut wanted: Vec<(Entity, Entity, Option<(Vec3, Quat)>)> = Vec::new();
    if let Some(playing) = cutscenes.playing.as_ref() {
        let ids: Vec<i32> = playing
            .cut
            .actors
            .iter()
            .map(|a| i32::try_from(a.id).unwrap_or(-1))
            .collect();
        for acted in &playing.actors {
            let (Some(entity), Some(link)) = (acted.entity, acted.link) else {
                continue;
            };
            let Some(target) = rules::find_actor_by_id(&ids, link.target)
                .and_then(|i| playing.actors.get(i))
                .and_then(|t| t.entity)
                .filter(|t| *t != entity)
            else {
                continue;
            };
            let node = link_node(
                &link,
                target,
                children.iter_descendants(target),
                |e| hooks.get(e).ok().map(|h| i32::from(h.0)),
                |e, name| names.get(e).is_ok_and(|n| n.as_str().eq_ignore_ascii_case(name)),
                |row| {
                    install
                        .0
                        .worksheet_cell(WEAPON_PARTS, row, "AttachNode")
                        .ok()
                        .and_then(|c| c.text().map(|t| t.trim().to_owned()))
                        .unwrap_or_default()
                },
            );
            if let Some(node) = node {
                wanted.push((entity, node, link.offset));
            }
        }
    }
    active.retain(|&entity, &mut (prev, _)| {
        if wanted.iter().any(|w| w.0 == entity) {
            return true;
        }
        match prev {
            Some(parent) => commands.entity(entity).try_insert(ChildOf(parent)),
            None => commands.entity(entity).try_remove::<ChildOf>(),
        };
        false
    });
    for (entity, node, offset) in wanted {
        let parent = parents.get(entity).ok().map(ChildOf::parent);
        let (attachment, place) = attach_to_object_node(&mut active, entity, node, parent, offset);
        if attachment != Attachment::Kept {
            commands.entity(entity).try_insert(ChildOf(node));
        }
        if attachment.resets_motion_frames() {
            teleports.write(crate::render::vfx::PlaceTeleport(entity));
        }
        if let Some((translation, rotation)) = place
            && let Ok(mut at) = transforms.get_mut(entity)
        {
            at.translation = translation;
            at.rotation = rotation;
        }
    }
}

/// The node of `target` (its `descendants`) a link hangs its model on (0x007D3CF0): the target itself for `NodeID` -1 or an
/// empty `AttachNode` (`attach_node` of the row), the first descendant whose crust hook is the id for a crust link, else the
/// first named as the row's `AttachNode` (`named`, in any case). None where the target has no such node: then
/// `Object::AttachToObjectNode` (0x0054D860) attaches nothing (its test of the node at 0x0054D898).
fn link_node(
    link: &Link,
    target: Entity,
    descendants: impl IntoIterator<Item = Entity>,
    hook: impl Fn(Entity) -> Option<i32>,
    named: impl Fn(Entity, &str) -> bool,
    attach_node: impl FnOnce(i32) -> String,
) -> Option<Entity> {
    if link.node == -1 {
        return Some(target);
    }
    let mut descendants = descendants.into_iter();
    if link.crust {
        return descendants.find(|e| hook(*e) == Some(link.node));
    }
    let name = attach_node(link.node);
    if name.is_empty() {
        return Some(target);
    }
    descendants.find(|e| named(*e, &name))
}

/// What `Object::AttachToObjectNode` (0x0054D860) does with a model's attach dependency on its target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Attachment {
    /// The dependency on the same node of the target is kept (0x0054D950).
    Kept,
    /// The dependency on another node of the target is detached and deleted (0x0054D928..0x0054D94C) and a new one made.
    Moved,
    /// A new dependency is made, there being none (0x0054D973..0x0054D9CB).
    Made,
}

impl Attachment {
    /// Whether the model's emitters have their motion frames reset (`UpdateMotionFrames(1)`, skipped when the dependency was
    /// kept: 0x0054DA2C).
    fn resets_motion_frames(self) -> bool {
        self != Self::Kept
    }
}

/// `Object::AttachToObjectNode` (0x0054D860) of the model `entity` on `node`: the links held (each model's parent before it
/// was linked, which Unlink puts back, and the node it hangs on) take the node, and the answer is what became of the model's
/// dependency and the local place to write for it on the node, if any. An offset given is written (`SetOffsetTranslation`
/// 0x00542EA0, `SetOffsetRotation` 0x00542ED0); with none given (0x0054D9D1 and 0x0054D9F2 skip the setters) a new dependency
/// has its constructor's offset (0x00542DD0: no translation, no turn, the model on its node) and a kept one keeps the offset
/// it had, so nothing is written. `parent` is the model's parent now, kept only for a new link.
///
/// Left to the engine's own bookkeeping, which Bevy's hierarchy has no need of: `CanAcquire` before each setter (0x0054D9DE,
/// 0x0054D9FF), the kept dependency's applied-this-frame flag (0x0054D954), the transforms' dirty marks (0x0054DA20), and the
/// target's note of the attached object (0x0054DA88). The search stops at the first dependency on the target (0x0054D8D7)
/// and leaves those on other targets, where a Bevy child has one parent and Unlink (0x007D1150) drops each link made. The new
/// dependency's slot +0x1C (0x0054D9CB) is `remote_materials` in render/vfx/remote.rs.
fn attach_to_object_node(
    active: &mut HashMap<Entity, (Option<Entity>, Entity)>,
    entity: Entity,
    node: Entity,
    parent: Option<Entity>,
    offset: Option<(Vec3, Quat)>,
) -> (Attachment, Option<(Vec3, Quat)>) {
    let attachment = match active.get_mut(&entity) {
        Some((_, at)) if *at == node => Attachment::Kept,
        Some((_, at)) => {
            *at = node;
            Attachment::Moved
        }
        None => {
            active.insert(entity, (parent, node));
            Attachment::Made
        }
    };
    let place = match attachment {
        Attachment::Kept => offset,
        Attachment::Moved | Attachment::Made => Some(offset.unwrap_or((Vec3::ZERO, Quat::IDENTITY))),
    };
    (attachment, place)
}

/// The weapons of the creatures a cut has bound, hung where the cut says. A bound creature's weapons go to their sheathed
/// nodes (BindLookAt's equip events 5 and 6, 0x007F2460); an ActionDrawWeapon (41, update 0x007D1210) then attaches each hand's
/// to its drawn node or back to its sheathed one, every live update, so here whenever the ask changes. The release does not
/// re-attach them (0x007F2800): the creature's own drawn state hangs them again once the cut lets go (inferred, #169: what
/// RebuildAppearanceFromEquipment, 0x006C1BF0, does to them was not read). `stance` leaves them be while a creature acts.
fn drive_weapons(
    cutscenes: Res<Cutscenes>,
    dialogue: Res<crate::conversation::dialogue::Dialogue>,
    world: Res<ScriptWorld>,
    mut commands: Commands,
    objects: Query<(Entity, &ScriptObject)>,
    weapons: crate::creature::figure::Figured<&crate::world::level::Weapons>,
    mut driven: Local<HashMap<u32, (Entity, (bool, bool))>>,
) {
    let mut asks: Vec<(u32, (bool, bool))> = Vec::new();
    let mut entities: HashMap<u32, Entity> = HashMap::new();
    if let Some(playing) = cutscenes.playing.as_ref() {
        for acted in &playing.actors {
            if let (Some(entity), Some(object)) = (acted.entity, acted.object) {
                asks.push((object, acted.weapons.unwrap_or((false, false))));
                entities.insert(object, entity);
            }
        }
    }
    let last: HashMap<u32, (bool, bool)> = driven.iter().map(|(&o, &(_, ask))| (o, ask)).collect();
    let wanted = wanted_weapons(&asks, &dialogue.bound_objects(), &last);
    // Let go: hung by the creature's own drawn state.
    driven.retain(|object, (entity, _)| {
        if wanted.iter().any(|(o, _)| o == object) {
            return true;
        }
        let hands = world.0.get(*object).map_or((false, false), |o| {
            (paragon_core::hand_drawn(o, true), paragon_core::hand_drawn(o, false))
        });
        for w in weapons.of(*entity).iter().flat_map(|w| &w.0) {
            hang(&mut commands, w, w.of_hands(hands));
        }
        false
    });
    for (object, ask) in wanted {
        let Some(entity) = entities
            .get(&object)
            .copied()
            .or_else(|| objects.iter().find(|(_, o)| o.0 == object).map(|(e, _)| e))
        else {
            continue;
        };
        if driven.get(&object).is_some_and(|(_, last)| *last == ask) {
            continue;
        }
        for w in weapons.of(entity).iter().flat_map(|w| &w.0) {
            // The hand is the appearance slot's: slot 3 takes the first ask (+0x28, PUSH 0x3 at 0x007D1225), slot 4 the
            // second (+0x29, PUSH 0x4 at 0x007D1239), whichever hand the drawn node is in (a bow in slot 3 is held left).
            attach_slot(&mut commands, w, w.of_hands(ask));
        }
        driven.insert(object, (entity, ask));
    }
}

/// The creatures whose weapons the cut holds, each with what it asks: those of the cut playing (their actions' ask, sheathed
/// before one), and those the conversation still has bound between two line cuts, which keep what they were last given (a
/// creature is let go when the conversation releases it, not when a cut is torn down: 0x007CF3D0 only marks it).
fn wanted_weapons(
    playing: &[(u32, (bool, bool))],
    bound: &[u32],
    last: &HashMap<u32, (bool, bool)>,
) -> Vec<(u32, (bool, bool))> {
    let mut out = playing.to_vec();
    for &object in bound {
        if !out.iter().any(|(o, _)| *o == object) {
            out.push((object, last.get(&object).copied().unwrap_or((false, false))));
        }
    }
    out
}

/// A weapon as `ActionDrawWeapon` attaches it (`AttachSlot` 0x007CFDB0, the node from table 6's column
/// `paragon_core::cutscene::weapon_node_column`): on its drawn node, or its sheathed one; a weapon whose base item has no drawn
/// node is left where it hangs.
fn attach_slot(commands: &mut Commands, w: &crate::world::level::Wielded, drawn: bool) {
    let node = if drawn { w.drawn } else { Some(w.sheathed) };
    if let Some((node, at)) = node {
        commands.entity(w.holder).insert((ChildOf(node), at));
    }
}

/// A weapon on its drawn node, or its sheathed one, as the creature's own drawn state hangs it once the cut lets go.
fn hang(commands: &mut Commands, w: &crate::world::level::Wielded, drawn: bool) {
    let (node, at) = if drawn {
        w.drawn.unwrap_or(w.sheathed)
    } else {
        w.sheathed
    };
    commands.entity(w.holder).insert((ChildOf(node), at));
}

/// A line's cut once it has finished (`CutscenePlayer::IsFinished` 0x007CD290: ended, and for a PlayUntilVo cut with no line
/// still speaking): `GameModeDialog::Update` (0x0068DDD0) offers the replies at once where the line's timer has not (0x0068DE8E)
/// and takes a lone empty continue by itself when no "(Continue.)" is shown (0x0068DED1) (`Dialogue::cut_finished`). Then the
/// conversation's replies are held while the line's cut has them not yet offered.
pub(crate) fn hold_replies(
    time: Res<Time>,
    mut cutscenes: ResMut<Cutscenes>,
    mut held: ResMut<crate::conversation::dialogue::RepliesHeld>,
    mut dialogue: ResMut<crate::conversation::dialogue::Dialogue>,
    talks: Res<crate::conversation::dialogue::Talks>,
) {
    let speaking = dialogue.voice_speaking(time.elapsed_secs());
    if let Some(playing) = cutscenes.playing.as_mut()
        && playing.line.is_some()
        && playing.finished(speaking)
        && !playing.continued
    {
        playing.continued = true;
        dialogue.cut_finished(&talks, playing.shows_continue());
    }
    let hold = dialogue.cut_holds_replies();
    if held.0 != hold {
        held.0 = hold;
    }
}

/// Each actor's clips made ready once it is drawn: its animations' clips from the cut's own blend
/// tree, and its pose's, added to its graph; what it was playing stopped, its walk stopped.
#[allow(clippy::type_complexity)]
fn prepare(
    install: Res<crate::world::level::Install>,
    mut cutscenes: ResMut<Cutscenes>,
    mut commands: Commands,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: crate::audio::creature_sound::NamedClips,
    world: Res<ScriptWorld>,
    mut hacks: Local<Option<HashMap<String, AniHack>>>,
    figures: Query<(&ScriptObject, &crate::world::level::ClipTree)>,
    mut actors: Query<(
        Option<&AnimationGraphHandle>,
        Option<&crate::world::level::ClipRest>,
        Option<&mut AnimationPlayer>,
        Option<&mut ClipSet>,
        Option<&mut crate::world::level::Walker>,
        Option<&Figure>,
        Has<Transform>,
        Has<crate::creature::figure::CutPrepared>,
        Option<&crate::world::level::ClipTree>,
    )>,
) {
    let Some(playing) = cutscenes.playing.as_mut() else {
        return;
    };
    let tree_name = playing.cut.blend_tree.clone();
    // AutoAdjustHeight's constructor reads the leader's height, once for the cut.
    if playing.auto_lift.is_none() {
        let leader = paragon_core::leader(&world.0);
        playing.auto_lift = Some(figures.iter().find(|(o, _)| o.0 == leader).map_or(0.0, |(_, t)| {
            crate::world::level::appearance_height(&install.0, t.appearance, t.gender) - DEFAULT_HEIGHT
        }));
    }
    for (i, acted) in playing.actors.iter_mut().enumerate() {
        if acted.prepared {
            // Its clips are nodes of the graph they were added to (`CutPrepared`, which goes with that graph when the figure is
            // drawn again): an actor that has lost the mark is prepared again, its old nodes naming other clips on a new graph
            // (a seek past their ends panicked bevy_animation's event step).
            let lost = acted.on_graph && acted.entity.and_then(|e| actors.get(e).ok()).is_some_and(|a| !a.7);
            if !lost {
                continue;
            }
            acted.prepared = false;
            acted.on_graph = false;
            acted.clips.clear();
            acted.pose = None;
        }
        let Some(entity) = acted.entity else {
            acted.prepared = true;
            continue;
        };
        let Ok((graph, rest, player, transitions, walker, figure, placed, _, tree)) = actors.get_mut(entity) else {
            continue;
        };
        // A figure is ready once level.rs has drawn it (its transform and clips put on together).
        if figure.is_some_and(|f| !f.drawn) || (figure.is_some() && !placed) {
            continue;
        }
        acted.prepared = true;
        // Its height, and the follower animation hack, at the end of its Bind (0x007E3CED).
        acted.height = tree.map(|t| crate::world::level::appearance_height(&install.0, t.appearance, t.gender));
        let hacks = hacks.get_or_insert_with(|| ani_hacks(&install.0));
        let entry = acted
            .object
            .and_then(|o| world.0.get(o))
            .and_then(|o| hacks.get(&o.tag.to_ascii_lowercase()));
        let plays_humanoid = tree.map(|t| {
            install
                .0
                .worksheet_cell(2, t.appearance, "PlayHumanoidAnimations")
                .ok()
                .and_then(|c| c.number())
                .is_some_and(|p| p != 0.0)
        });
        let stripping = entry.is_some()
            || strips_with_no_entry(
                playing.cut.actors[i].pose.is_some(),
                playing.cut.actors[i].pose_humanoid,
                plays_humanoid,
            );
        if stripping {
            for x in &mut playing.cut.actors[i].actions {
                if x.kind_type == ANIMATION {
                    let clip = install.0.tree_node_clip(&tree_name, &x.animation).unwrap_or_default();
                    if !entry.is_some_and(|e| e.keeps(&clip)) {
                        x.kind_type = STRIPPED;
                    }
                }
            }
        }
        if let Some(mut walker) = walker {
            walker.path.clear();
            walker.next = 0;
            walker.speed = 0.0;
        }
        let (Some(graph), Some(rest), Some(mut player)) = (graph, rest, player) else {
            continue;
        };
        commands.entity(entity).insert(crate::creature::figure::CutPrepared);
        acted.on_graph = true;
        let Some(mut graph) = graphs.get_mut(&graph.0) else {
            continue;
        };
        let mut made: HashMap<String, Option<Clip>> = HashMap::default();
        let mut layers: Option<(AnimationNodeIndex, AnimationNodeIndex)> = None;
        let mut node_of = |file: String, graph: &mut AnimationGraph| {
            *made.entry(file.clone()).or_insert_with(|| {
                let clip = crate::creature::anim::read_clip(&install.0, &file);
                match clip {
                    Ok(clip) => {
                        let handle = clip_assets.assets.add(crate::creature::anim::bevy_clip(&clip, &rest.0));
                        let overlay = clip.additive || file.to_ascii_lowercase().contains("_o.");
                        // An overlay's keys are deltas (an eye's jitter is a few degrees about the rest, its
                        // first key the identity): they go on an additive node over what the rest plays, not
                        // as the pose they would be read as (the eyes rolled white). The rest is blended
                        // under that node, as it was under the root.
                        let (add, base) = *layers.get_or_insert_with(|| {
                            let add = graph.add_additive_blend(1.0, graph.root);
                            (add, graph.add_blend(1.0, add))
                        });
                        let parent = if overlay { add } else { base };
                        Some(Clip {
                            node: graph.add_clip(handle, 1.0, parent),
                            length: clip.length,
                            overlay,
                        })
                    }
                    Err(e) => {
                        warn!("cutscene clip {file}: {e}");
                        None
                    }
                }
            })
        };
        let actor = &playing.cut.actors[i];
        for (n, x) in actor.actions.iter().enumerate() {
            if x.kind_type != ANIMATION {
                continue;
            }
            // An animation action naming none plays nothing (pre440cs_ogre's player_placeholder has
            // one, its start 1e10 and its speed NaN).
            if x.animation.is_empty() {
                debug!("cutscene {}: actor {i}'s action {n} names no animation", playing.name);
                continue;
            }
            match install.0.tree_node_clip(&tree_name, &x.animation) {
                Some(file) => {
                    if let Some(node) = node_of(file, &mut graph) {
                        acted.clips.insert(n, node);
                    }
                }
                None => warn!("cutscene {}: {tree_name} has no {}", playing.name, x.animation),
            }
        }
        if stripping {
            // Its pose gives way to the entry's IdleAnimation, `pause` with none (0x007E360C-0x007E3647).
            let idle = entry.map_or("pause", |e| e.idle.as_str());
            acted.pose = tree
                .and_then(|t| idle_clip(&install.0, t, idle))
                .and_then(|file| node_of(file, &mut graph));
        } else if let Some(pose) = actor.pose {
            match install.0.tree_node_clip(&tree_name, &format!("pose_{pose}")) {
                Some(file) => acted.pose = node_of(file, &mut graph),
                None => debug!("cutscene {}: {tree_name} has no pose_{pose}", playing.name),
            }
        }
        player.stop_all();
        if let Some(mut transitions) = transitions {
            acted.row_before = transitions.row();
            *transitions = transitions.cleared();
        }
        debug!(
            "cutscene {}: actor {} with {} clips",
            playing.name,
            actor.name,
            acted.clips.len()
        );
    }
}

/// The skip (or the remote control's): a script's cutscene to its next skip marker, else to its end, on
/// `SkipCutsceneMessage` (Escape, the cutscene mode's); a line's cut to its next skip marker, else its replies offered
/// at once, on `SkipDialogMessage` (Escape, the conversation mode's), while it holds them.
fn skip(
    mut keys: MessageReader<crate::input::KeyMessage>,
    mut input: ResMut<crate::conversation::dialogue::DialogueInput>,
    mut cutscenes: ResMut<Cutscenes>,
    mut music: MessageWriter<crate::audio::music::MusicCommand>,
    mut movies: ResMut<crate::ui::video::Movies>,
    mut hush: MessageWriter<crate::audio::Hush>,
    mut dialogue: Option<ResMut<crate::conversation::dialogue::Dialogue>>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
) {
    let asked = std::mem::take(&mut cutscenes.skip);
    let (cut, dialog) = keys.read().fold((false, false), |(c, d), m| match m {
        crate::input::KeyMessage::SkipCutscene => (true, d),
        crate::input::KeyMessage::SkipDialog => (c, true),
        _ => (c, d),
    });
    let Some(playing) = cutscenes.playing.as_mut() else {
        return;
    };
    let line = playing.line.is_some();
    if line && !dialogue.as_ref().is_some_and(|d| d.cut_holds_replies()) {
        return;
    }
    // A line's Skip is ignored for a second after the update took a lone continue (`HandleMessage_SkipDialogMessage` 0x0068DC3A).
    if line && dialogue.as_ref().is_some_and(|d| d.skip_locked()) {
        return;
    }
    let pressed = if line { dialog } else { cut };
    // While a line cut holds its replies a choice given from outside skips, as the key does.
    let given = line && input.0.take().is_some();
    if !(asked || pressed || given) {
        return;
    }
    let sought = playing.seek_marker();
    if line && let Some(dialogue) = dialogue.as_mut() {
        // The conversation's cancel-fade flag is the Skip's too (0x0068DC67; kept by a seek, 0x0068DDA3 clears it otherwise).
        dialogue.cut_skipped(talks.as_deref(), sought);
    }
    if sought {
        // The clock's next update goes to the marker and resets the actors (`update`).
        info!("cutscene {}: seeking to its next skip marker", playing.name);
        return;
    }
    // No marker left: the music hands back to `main` (SeekToNextSkipMarker 0x007CF2E0), from either skip (0x0068DCA8,
    // 0x00691E23).
    music.write(crate::audio::music::MusicCommand::ReturnToMain);
    // A line's Skip with no marker left offers the replies and takes a first empty one (`Dialogue::cut_skipped`, above).
    if !line {
        // A seek leaves a cut's movie playing: Stop and Reset do nothing in the seeking state (0x007CE8B6, 0x007CE930); only a
        // skip to the end, the cut let go at once, stops it.
        movies.skip_cut(); // SeekToNextSkipMarker with none left, CALL 0x00691E23
        // Ended, the cut is let go as at its last frame: its sounds stop or play out by the destructor's rule (`release`).
        playing.clock.ended = true;
        info!("cutscene {} skipped to its end", playing.name);
    }
}

/// The clock moved on, the actors placed and their clips weighted; a script's cutscene finished at
/// its end. This is `GameModeCutscene::Update` (0x00692C60): the player's update, and when it answers false `MarkFinished`
/// (0x00691F40); else the focus room of the camera rig's place for the scene (light.rs, the host's room tracking) and a tick of the
/// area's sound objects (`AIUpdate`, slot 0x160, over the area's vector at +0x408: audio/ambience.rs, which runs in every
/// mode but loading); the bound objects `GameModeCutscene::HasActor` (0x00691EE0) answers for are `World::scene_bound`.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update(
    mut commands: Commands,
    time: Res<Time>,
    install: Res<crate::world::level::Install>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    mut cutscenes: ResMut<Cutscenes>,
    mut actors: Query<(&mut Transform, Option<&mut AnimationPlayer>)>,
    mut movies: ResMut<crate::ui::video::Movies>,
    voices: Res<crate::audio::Voices>,
    mut speak: MessageWriter<crate::audio::Speak>,
    mut sounds: MessageWriter<CutsceneSound>,
    speaking: Query<&crate::audio::Speaking>,
    mut dialogue: ResMut<crate::conversation::dialogue::Dialogue>,
    shown: Res<crate::world::level::AreaToShow>,
    mut hush: MessageWriter<crate::audio::Hush>,
) {
    let Some(playing) = cutscenes.playing.as_mut() else {
        return;
    };
    let was_ended = playing.clock.ended;
    if playing.step(time.delta_secs()) {
        // The clock went forward to a skip marker: `ResetActions` runs on every actor and the voice state (+0xE8) is cleared
        // (0x007E4306 not taken, 0x007E4337, 0x007E4377), cutting short a voice (its face with it: ActionSpeakLine::Stop 0x007CE660), and a sound (ActionSound::Stop 0x007CD2D0); a movie plays on, its Stop and Reset doing nothing while seeking (0x007CE8B6, 0x007CE930).
        hush.write(crate::audio::Hush(if playing.line.is_some() {
            crate::audio::VoiceSlot::Conversation
        } else {
            crate::audio::VoiceSlot::Cutscene
        }));
        sounds.write(CutsceneSound::StopAll);
        info!("cutscene {} skipped to {:.2} s", playing.name, playing.clock.t);
    }
    // A movie that ran its length is stopped (ActionPlayMovie::Update 0x007CE85E).
    if std::mem::take(&mut playing.movie_stopped) {
        movies.skip_cut();
    }
    // Its movies (APBM) go to the player, its spoken lines (ASLN) to the voices.
    for request in playing.movie_requests.drain(..) {
        info!(
            "cutscene {}: movie {} at {:.2} s",
            playing.name, request.name, playing.clock.t
        );
        movies.push(request);
    }
    for path in playing.engine_sounds.drain(..) {
        sounds.write(CutsceneSound::Engine { path });
    }
    for (path, actor, offset) in playing.sound_requests.drain(..) {
        info!("cutscene {}: sound {path} at {:.2} s", playing.name, playing.clock.t);
        sounds.write(CutsceneSound::Play { path, actor, offset });
    }
    // ActionSpeakLine's CALL to BuildVoiceOverName, 0x007DC329.
    let female = crate::conversation::dialogue::voice_female(&world);
    let requests: Vec<_> = playing.voice_requests.drain(..).collect();
    for (bank, text, speaker, actor) in requests {
        // At the line's start, where the player has an area, the line's event takes the reverb preset of the actor's place
        // (`CCArea::GetReverbPresetAtPoint` CALL 0x007CF906, `SetReverbPresetName` CALL 0x007CF913).
        let at = playing.actors.get(actor).and_then(|a| a.position).unwrap_or(Vec3::ZERO);
        let reverb = shown.0.as_ref().map_or_else(String::new, |area| {
            crate::audio::ambience::reverb_preset_at(
                &area.reverb_preset,
                area.triggers
                    .iter()
                    .map(|t| (t.kind, t.outline.as_slice(), t.reverb.as_str())),
                Vec2::new(at.x, at.y),
            )
            .to_owned()
        });
        // A line cut's voice: in the conversation's slot, started in the call of its action's first run (0x007CF9E9, or by the speaker's face), and ending the line's
        // voice then (LineFinished once the voice has played out).
        if let Some(key) = playing.line.clone() {
            if playing.no_voice {
                continue;
            }
            let now = time.elapsed_secs();
            let Some(clip) = voices.voice(&bank, text, female) else {
                dialogue.cut_is_silent(&key.0, key.1, now);
                continue;
            };
            info!(
                "line cut {}: voice {} ({:.2} s) at {:.2} s",
                playing.name, clip.name, clip.seconds, playing.clock.t
            );
            // Pending until it sounds: the speaker's face starts it (creature/face.rs), a speaker with none at once.
            dialogue.cut_voice_until(&key.0, key.1, f32::INFINITY);
            speak.write(crate::audio::Speak {
                slot: crate::audio::VoiceSlot::Conversation,
                clip,
                speaker,
                reverb,
            });
            continue;
        }
        if let Some(clip) = voices.voice(&bank, text, female) {
            info!(
                "cutscene {}: voice {} at {:.2} s",
                playing.name, clip.name, playing.clock.t
            );
            playing.voiced = Some(text);
            playing.voice_heard = false;
            speak.write(crate::audio::Speak {
                slot: crate::audio::VoiceSlot::Cutscene,
                clip,
                speaker,
                reverb,
            });
        }
    }
    // `ActionSpeakLine`'s update (0x007CFA94): once the line's voice is over, the cutscene GUI's text is cleared where it
    // is still that line (0x006920B0).
    let sounding = speaking.iter().any(|s| s.0 == crate::audio::VoiceSlot::Cutscene);
    if sounding {
        playing.voice_heard = true;
    } else if playing.voice_heard {
        playing.voice_heard = false;
        playing.voice_ended = playing.voiced;
    }
    // The face actions whose first run fell in this frame's runs (`ActionAnimateFace::Update` 0x007CE9A0, asked for by
    // `start_actions`), by actor: the latest of each. Each is marked begun (+0x60, 0x007CEA3E) only once its face plays below:
    // one that cannot play (no player or no animation, 0x007CEA1E and 0x007CEA3C) is asked again while its window holds.
    let mut faces_begun: Vec<(usize, usize, u32, f32, bool)> = Vec::new();
    for &(i, n) in &playing.face_requests {
        let x = &playing.cut.actors[i].actions[n];
        faces_begun.retain(|b| b.0 != i || b.3 > x.start);
        if !faces_begun.iter().any(|b| b.0 == i) {
            faces_begun.push((i, n, x.text, x.start, x.fa_head_move));
        }
    }
    let mut faces_played: Vec<(usize, usize)> = Vec::new();
    // ActionChangeVisibility (0x007D44C0): `Actor::SetVisible` every live update, which runs or takes off the creature's effects
    // where its model changes sides of the scene.
    for i in 0..playing.actors.len() {
        if playing.actors[i].prepared
            && playing.cut.actors[i]
                .actions
                .iter()
                .any(|x| x.kind_type == CHANGE_VISIBILITY)
        {
            let visible = !playing.actors[i].hidden;
            set_visible(&mut world.0, &playing.cut.actors, i, &mut playing.actors[i], visible);
        }
    }
    // The light subset `SetModelPlace` (0x007CF450) set on the model, held by the figure until the cut lets it go.
    for acted in &playing.actors {
        if let (Some(entity), Some(held)) = (acted.entity, acted.subset.held) {
            commands
                .entity(entity)
                .try_insert(crate::render::figure_light::HeldSubset(held));
        }
    }
    for (i, acted) in playing.actors.iter().enumerate() {
        let Some(entity) = acted.entity.filter(|_| acted.prepared) else {
            continue;
        };
        let Ok((mut at, player)) = actors.get_mut(entity) else {
            continue;
        };
        if playing.cut.actors[i]
            .actions
            .iter()
            .any(|x| x.kind_type == CHANGE_VISIBILITY)
        {
            let hidden = acted.hidden;
            let mut e = commands.entity(entity);
            if hidden {
                e.try_insert(CutHidden);
            } else {
                e.try_remove::<CutHidden>();
            }
            // A figure has no script object for `show_active` to draw it by.
            if acted.figure {
                e.try_insert(if hidden {
                    Visibility::Hidden
                } else {
                    Visibility::Inherited
                });
            }
        }
        // The actor's model's lights are marked priority when the model is set, and take the light actions' writes.
        commands.entity(entity).try_insert(acted.light);
        // A linked model is placed by its node ([`drive_links`]).
        if acted.link.is_none() {
            if let Some(p) = acted.position {
                at.translation = p;
            }
            if let Some(q) = acted.orientation {
                at.rotation = q;
            }
        }
        // A line's face the cut begins (ActionAnimateFace), in place of whatever face it had.
        if let Some(&(_, n, text, _, head_move)) = faces_begun.iter().find(|b| b.0 == i)
            && let Some(face) = crate::creature::face::named(&install.0, &format!("{text}_m"), i32::from(head_move))
        {
            commands.entity(entity).try_insert(face);
            faces_played.push((i, n));
        }
        // A seek leaves the face where it is: the action's seek path (`SeekAnimation` 0x00850BB0, called at 0x007CEAA9) acts only
        // in the player's state 5 (0x007CEA56), which `CutscenePlayer::Update` (0x007E3D30) enters only with the +0x99 bit 4,
        // set by none of the player's writers (the constructor, `Start`, `Skip`, `SetBlockingLoad`).
        let Some(mut player) = player else { continue };
        if acted.clips.is_empty() && acted.pose.is_none() {
            continue;
        }
        // The pose takes what the weights leave, overlays not counted (0x007D62A3).
        let mut playing_now: Vec<(AnimationNodeIndex, f32, f32, f32)> = Vec::new();
        let mut total = 0.0;
        for (n, weight, clip_time) in playing.weights(i) {
            if let Some(clip) = acted.clips.get(&n) {
                if !clip.overlay {
                    total += weight;
                }
                playing_now.push((clip.node, weight, clip_time, clip.length));
            }
        }
        let rest = (1.0f32 - total).max(0.0);
        if let Some(pose) = acted.pose
            && rest > 0.0
        {
            playing_now.push((pose.node, rest, playing.clock.t, pose.length));
        }
        let wanted: Vec<AnimationNodeIndex> = playing_now.iter().map(|p| p.0).collect();
        let stale: Vec<AnimationNodeIndex> = player
            .playing_animations()
            .map(|(node, _)| *node)
            .filter(|node| !wanted.contains(node))
            .collect();
        for node in stale {
            player.stop(node);
        }
        for (node, weight, clip_time, length) in playing_now {
            // A clip past its length wraps (inferred in the reading).
            let seek = if length > 0.0 {
                clip_time.rem_euclid(length)
            } else {
                clip_time
            };
            if !player.is_playing_animation(node) {
                player.play(node);
            }
            if let Some(active) = player.animation_mut(node) {
                active.set_weight(weight).set_speed(0.0).set_seek_time(seek);
            }
        }
    }
    playing.started.extend(faces_played);
    if playing.clock.ended && !was_ended {
        info!("cutscene {} at its end ({:.2} s)", playing.name, playing.clock.t);
    }
    // A script's cutscene ends at its last frame; a line's holds it.
    if playing.clock.ended
        && playing.line.is_none()
        && let Some(done) = cutscenes.playing.take()
    {
        finish(
            &mut commands,
            done,
            &mut world,
            &install.0,
            &mut cache,
            talks.as_deref(),
            shown.0.is_some(),
        );
    }
}

/// A creature let go has its walker turned as it was left, and its animation back: a line cut's actor its pause; a creature
/// released (`World::release_shown`, each release made inside the call that let it go: a script cut's end, a conversation's
/// participants) what its release asked ([`release_rows`]): its current row applied again at once
/// (`AnimBase::ReapplyCurrentAnimation` 0x00A5FDA0: `SetCurrentAnimation(0, 1.0, 2.5, …)` then the row at -1.0, the weight set
/// at once; looping, its last argument 1), then the row `ReplayEffectAnimation` (0x006964D0) asks, at once (-1.0).
#[allow(clippy::type_complexity)]
pub(crate) fn settle(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: crate::audio::creature_sound::NamedClips,
    mut released: Query<(
        Entity,
        &Transform,
        Option<&mut AnimationPlayer>,
        Option<&mut ClipSet>,
        Option<&mut crate::scripting::performer::Performer>,
        Option<&mut crate::world::level::Walker>,
        Option<&ScriptObject>,
        Has<Released>,
        Option<(
            &AnimationGraphHandle,
            &crate::world::level::ClipRest,
            &crate::world::level::ClipTree,
        )>,
    )>,
) {
    let mut shown: HashMap<u32, (paragon_core::conversation::ReleaseShown, Option<i32>)> = HashMap::default();
    for (object, s, before) in std::mem::take(&mut world.0.release_shown) {
        shown.insert(object, (s, before));
    }
    for (entity, at, player, transitions, performer, walker, object, cut_let_go, figure) in &mut released {
        let release = object.and_then(|o| shown.get(&o.0)).copied();
        if !cut_let_go && release.is_none() {
            continue;
        }
        if let Some(mut walker) = walker {
            walker.facing = at.rotation.to_euler(EulerRot::ZYX).0;
            walker.path.clear();
            walker.next = 0;
            walker.speed = 0.0;
        }
        if let (Some(mut player), Some(mut transitions), Some(mut performer)) = (player, transitions, performer) {
            player.stop_all();
            let now = transitions.row().unwrap_or(paragon_core::performing::PAUSE_ROW);
            let rows = release.map_or(vec![paragon_core::performing::PAUSE_ROW], |(s, before)| {
                release_rows(s, before, now)
            });
            for row in rows {
                let node = match figure {
                    Some((graph, rest, tree)) => crate::scripting::performer::load_row(
                        &install.0,
                        &mut graphs,
                        &mut clip_assets,
                        graph,
                        rest,
                        tree,
                        &mut performer,
                        row,
                    )
                    .map(|c| c.0),
                    None => performer.clips.get(&row).map(|c| c.0),
                }
                .or((row == paragon_core::performing::PAUSE_ROW).then_some(performer.pause));
                if let Some(node) = node {
                    transitions
                        .play(&mut player, row, node, std::time::Duration::ZERO)
                        .repeat();
                }
            }
        }
        if cut_let_go {
            commands.entity(entity).try_remove::<Released>();
        }
    }
}

/// A script's cutscene's subtitle: the line spoken last, until the next or the end; its bars while
/// it plays.
fn show_subtitle(
    cutscenes: Res<Cutscenes>,
    dialogue: Res<crate::conversation::dialogue::Dialogue>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
    windows: Query<&Window>,
    mut text: Query<&mut Text, With<Subtitle>>,
    mut bars: Query<(&mut Visibility, &mut Node), With<Letterbox>>,
    mut shown: Local<Option<u32>>,
    real: Option<Res<crate::conversation::dialogue::RealConversation>>,
    install: Res<crate::world::level::Install>,
    world: Res<crate::scripting::ScriptWorld>,
    mut tags: Local<Vec<(String, String)>>,
) {
    let script = cutscenes.playing.as_ref().filter(|p| p.line.is_none());
    // The conversation movie draws the bars and the subtitle itself (it reads `Cutscene.SubtitleText`).
    let barred = if real.is_none() && (script.is_some() || dialogue.is_playing()) {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    let height = Val::Percent(letterbox(
        windows
            .iter()
            .next()
            .map_or(16.0 / 9.0, |w| w.width() / w.height().max(1.0)),
    ));
    for (mut bar, mut node) in &mut bars {
        if *bar != barred {
            *bar = barred;
        }
        if node.height != height {
            node.height = height;
        }
    }
    let wanted = script.and_then(Playing::subtitle_shown).filter(|_| real.is_none());
    if *shown == wanted {
        return;
    }
    *shown = wanted;
    let Ok(mut text) = text.single_mut() else { return };
    if tags.is_empty() {
        *tags = crate::conversation::dialogue::dialog_tags(&install.0);
    }
    // As the cutscene screen's text field shows it: the talk table's markup taken (dialogue.rs's plain_line).
    text.0 = wanted
        .and_then(|id| talks.as_ref().and_then(|t| t.string(id)))
        .map(|line| crate::conversation::dialogue::plain_line(&tags, &world, &line))
        .unwrap_or_default();
}

/// The cut's camera on the scene's: the game's frame turned to Bevy's (a camera looking along its
/// +y with +z up, Bevy's along -z with +y up), unsmoothed; its field of view the cut's over the
/// screen's aspect, as the vertical one. The camera and field of view it found are given back at
/// once after (0x00692450, DAOLib dev/CAMERA.md; the camera rig keeps what it found, camera/rig.rs). It writes the
/// camera's pose when the cut's rig holds the camera.
fn drive_camera(
    cutscenes: Res<Cutscenes>,
    windows: Query<&Window, With<PrimaryWindow>>,
    pillarbox: Res<crate::render::pillarbox::Pillarbox>,
    rig: Res<crate::camera::CameraRig>,
    mut pose: ResMut<crate::camera::CameraPose>,
) {
    let Some((eye, turn, fov)) = cutscenes.playing.as_ref().and_then(|p| p.camera) else {
        return;
    };
    if *rig != crate::camera::CameraRig::Cut {
        return;
    }
    let aspect = windows
        .single()
        .map(|w| w.width() / w.height().max(1.0))
        .unwrap_or(16.0 / 9.0);
    let forward = crate::coords::to_bevy(turn * Vec3::Y);
    let up = crate::coords::to_bevy(turn * Vec3::Z);
    pose.set(
        Transform::from_translation(crate::coords::to_bevy(eye)).looking_to(forward, up),
        (fov / pillarbox.aspect(aspect)).to_radians(),
    );
}

/// What a cut's load and teardown put in the renderer's globals. `CutscenePlayer::Load` (0x007E1910) keeps the shadow range override
/// (0x00BF2094) for the player and, from `CutsceneShadowRadius` (field 5020, 0x139C), squares a range above 0 into it (0x007E21A0), and
/// stores `CutsceneEnableLevelFBEs` (field 5013, 0x1395) in the area's frame effects' switch (0x007E214E); the cut player's teardown
/// (`CutscenePlayer::Teardown` 0x007E10A0) puts the override back (0x007E17D1) and the switch to 1 (0x007E17C4). A cut replaced is torn down before the next one's load.
/// `kept` holds the override the cut now loaded kept.
fn drive_render_state(
    mut cutscenes: ResMut<Cutscenes>,
    mut reach: ResMut<crate::render::shadow::Reach>,
    effects: Option<ResMut<crate::render::frame::FrameEffects>>,
    mut layout: ResMut<crate::render::figure_light::LightLayout>,
    mut kept: Local<Option<f32>>,
) {
    let mut effects = effects;
    let new = cutscenes.playing.as_ref().is_some_and(|p| !p.render_loaded);
    if (cutscenes.playing.is_none() || new)
        && let Some(old) = kept.take()
    {
        reach.0.end_cut(old);
        if let Some(effects) = effects.as_mut() {
            effects.set_area_enabled(true);
        }
        // The teardown sets the light-subset switch back on (0x007E1752) and changes the light layout (`CutscenePlayer::Teardown`,
        // CALL 0x00461F60 at 0x007E1759).
        layout.light_occlusion = true;
        layout.stamp.mark_layout_changed();
    }
    if let Some(playing) = cutscenes.playing.as_mut().filter(|p| !p.render_loaded) {
        playing.render_loaded = true;
        *kept = Some(reach.0.begin_cut(playing.cut.shadow_radius));
        if let Some(effects) = effects.as_mut() {
            effects.set_area_enabled(playing.cut.enable_level_fbes);
        }
        // The cut's start of play sets the light-subset switch to its CutsceneLightOcclusion (0x007E4294, the player's +0x28 from
        // field 5021, `CutscenePlayer::Load` 0x007E21DC) and changes the light layout (`CutscenePlayer::Update`, CALL 0x00461F60 at
        // 0x007E429C).
        layout.light_occlusion = playing.cut.light_occlusion;
        layout.stamp.mark_layout_changed();
    }
}

/// The frame effects a cut or a conversation runs: a cut's AFBE actions while it plays, a line cut included; the dialogue's
/// own da_dof on a conversation's line with no cut (put back in the effect manager only for such a line, 0x0068E6EB); none
/// otherwise. Each change is at once: nothing eases (lib-agent-2's reading).
fn drive_frame_effects(
    cutscenes: Res<Cutscenes>,
    dialogue: Res<crate::conversation::dialogue::Dialogue>,
    install: Res<crate::world::level::Install>,
    mut dialogue_dof: Local<Option<Option<Vec<(String, f32)>>>>,
    effects: Option<ResMut<crate::render::frame::FrameEffects>>,
) {
    let Some(mut effects) = effects else { return };
    let playing = cutscenes.playing.as_ref();
    effects.set_cut_effects(playing.map_or(&[], |p| p.frame_effects.as_slice()));
    let line = (playing.is_none() && dialogue.is_playing())
        .then(|| {
            dialogue_dof
                .get_or_insert_with(|| crate::render::dof::of_dialogue(&install.0))
                .as_deref()
        })
        .flatten();
    effects.set_dialogue(line);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ActionDrawWeapon::Update` (0x007D1210): the main-hand slot's weapon follows the first ask and the off hand's the second
    /// (PUSH 0x3 at 0x007D1225, PUSH 0x4 at 0x007D1239), whatever hand its drawn node is in: a bow in slot 3 hangs from the
    /// left hand's node and is drawn with the main hand.
    #[test]
    fn action_draw_weapon_update_0x007d1210_asks_by_appearance_slot() {
        use crate::world::level::{MAIN_HAND_SLOT, Wielded};
        /// Fixture: the off hand's appearance slot, the second AttachSlot's (PUSH 0x4).
        const OFF_HAND_SLOT: i32 = 4;
        /// Fixture: a cut that draws the main hand only.
        const MAIN_ONLY: (bool, bool) = (true, false);
        let mut world = World::new();
        let node = world.spawn_empty().id();
        let held = |slot| Wielded {
            holder: node,
            slot,
            sheathed: (node, Transform::IDENTITY),
            drawn: None,
        };
        assert!(held(MAIN_HAND_SLOT).of_hands(MAIN_ONLY));
        assert!(!held(OFF_HAND_SLOT).of_hands(MAIN_ONLY));
    }

    /// `ReapplyCurrentAnimation` (0x00A5FDA0) after the ambient choice (`test al, 1` at 0x007F298A): a release that made the
    /// pause current reapplies the pause; one that handed the creature to its ambient behaviour reapplies the row it had (the
    /// row it plays now where that is not known); `ReplayEffectAnimation`'s row follows either way.
    #[test]
    fn a_release_reapplies_the_pause_or_the_row_it_had() {
        use paragon_core::conversation::ReleaseShown;
        let pause_row = paragon_core::performing::PAUSE_ROW;
        let pause = ReleaseShown {
            pause: true,
            replay: Some(3),
        };
        let ambient = ReleaseShown {
            pause: false,
            replay: None,
        };
        assert_eq!(release_rows(pause, Some(640), 7), [pause_row, 3]);
        assert_eq!(release_rows(ambient, Some(640), 7), [640]);
        assert_eq!(release_rows(ambient, None, 7), [7]);
    }
    use daolib_sys::{CurveVertex, CutsceneCurve};

    /// `CutscenePlayer::Load` (0x007E219C: the range squared into the override; 0x007E2117: the level frame effects' byte stored) and
    /// the teardown (the override back, the byte a 1) as a cut starts and ends, each a light layout change (0x007E429C, 0x007E1759).
    #[test]
    fn a_cuts_load_and_teardown_set_the_shadow_range_and_the_level_effects() {
        /// Fixture: a cut's CutsceneShadowRadius.
        const RANGE: f32 = 12.0;
        let mut app = App::new();
        app.init_resource::<Cutscenes>()
            .init_resource::<crate::render::shadow::Reach>()
            .init_resource::<crate::render::frame::FrameEffects>()
            .init_resource::<crate::render::figure_light::LightLayout>()
            .add_systems(Update, drive_render_state);
        let layout = |app: &App| app.world().resource::<crate::render::figure_light::LightLayout>().stamp;
        let occlusion = |app: &App| {
            app.world()
                .resource::<crate::render::figure_light::LightLayout>()
                .light_occlusion
        };
        let mut stamp = paragon_core::light_group::LayoutStamp::default();
        let cut = Cutscene {
            shadow_radius: RANGE,
            enable_level_fbes: false,
            ..Default::default()
        };
        app.world_mut().resource_mut::<Cutscenes>().playing =
            Some(Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None));
        app.update();
        stamp.mark_layout_changed();
        assert_eq!(layout(&app), stamp, "the cut's start of play changes the light layout");
        assert!(
            !occlusion(&app),
            "the cut's CutsceneLightOcclusion, false here, turns the subset switch off (0x007E4294)"
        );
        let mut loaded = paragon_core::shadow_maps::ShadowReach::default();
        loaded.begin_cut(RANGE);
        assert_eq!(app.world().resource::<crate::render::shadow::Reach>().0, loaded);
        assert!(
            !app.world()
                .resource::<crate::render::frame::FrameEffects>()
                .area_enabled()
        );
        app.world_mut().resource_mut::<Cutscenes>().playing = None;
        app.update();
        stamp.mark_layout_changed();
        assert_eq!(layout(&app), stamp, "the teardown changes it again");
        assert!(occlusion(&app), "the teardown turns the switch back on (0x007E1752)");
        assert_eq!(
            app.world().resource::<crate::render::shadow::Reach>().0,
            paragon_core::shadow_maps::ShadowReach::default()
        );
        assert!(
            app.world()
                .resource::<crate::render::frame::FrameEffects>()
                .area_enabled()
        );
    }

    /// `CutscenePlayer::ApplyHenchmanActions` 0x007DF120 on a cut's actors: the henchman's later animations go (0x007DF193), the
    /// cut's own list is added (`Actor::AddAction`), and the head-tracking aimed at [`HENCHMAN_TARGET`] (0x007DF2B1) is dropped from
    /// the henchman's list and aimed at its id on the others (0x007DF2BB).
    #[test]
    fn apply_henchman_actions_changes_the_henchman_and_the_head_tracking() {
        /// Fixture: the henchman actor's id.
        const HENCHMAN_ID: u32 = 5;
        /// Fixture: another actor's id.
        const BYSTANDER_ID: u32 = 6;
        /// Fixture: a head-tracking target that is not the henchman target.
        const OTHER_TARGET: i32 = 9;
        /// Fixture: the start of the first animation.
        const FIRST: f32 = 1.0;
        /// Fixture: the start of the second animation.
        const SECOND: f32 = 2.0;
        /// Fixture: the start of the template's animation.
        const TEMPLATE: f32 = 3.0;
        let look = |target: i32| CutsceneAction {
            kind_type: HEADTRACKING,
            actor: target,
            ..Default::default()
        };
        let animation = |start: f32| CutsceneAction {
            kind_type: ANIMATION,
            start,
            ..Default::default()
        };
        let actor = |id: u32, actions: Vec<CutsceneAction>| CutsceneActor {
            id,
            actions,
            ..Default::default()
        };
        let mut cut = Cutscene {
            actors: vec![
                actor(
                    HENCHMAN_ID,
                    vec![
                        animation(FIRST),
                        animation(SECOND),
                        look(HENCHMAN_TARGET),
                        look(OTHER_TARGET),
                    ],
                ),
                actor(BYSTANDER_ID, vec![look(HENCHMAN_TARGET), look(OTHER_TARGET)]),
            ],
            henchman_actions: vec![animation(TEMPLATE), look(HENCHMAN_TARGET)],
            ..Default::default()
        };
        apply_henchman_actions(&mut cut, 0);
        let own = &cut.actors[0].actions;
        // The first animation stays, the second goes, the template's animation is added after them, and its head-tracking action aimed
        // at the henchman target is removed with the other (the walk follows the adding).
        assert_eq!(
            own.iter().map(|x| (x.kind_type, x.start)).collect::<Vec<_>>(),
            [(ANIMATION, FIRST), (HEADTRACKING, 0.0), (ANIMATION, TEMPLATE)]
        );
        assert_eq!(own[1].actor, OTHER_TARGET);
        assert_eq!(
            cut.actors[1].actions.iter().map(|x| x.actor).collect::<Vec<_>>(),
            [HENCHMAN_ID as i32, OTHER_TARGET]
        );
    }

    /// A conversation's cut puts the party's followers on its stage: the actors `HENCHMAN <n>` and `HENCH:<tag>` bind the
    /// party's members (`Conversation::ResolveObjectTag` 0x007F2D80), none of them the conversation's owner, so the party
    /// stands with the hero for the talk and not behind a door the hero was set past (#406).
    #[test]
    fn a_cut_binds_the_party_members_its_henchman_actors_name() {
        let mut world = ScriptWorld::default();
        let area = world.0.add(
            paragon_core::ObjectType::Area,
            "area",
            "area",
            world.0.module(),
            [0.0; 3],
        );
        let hero = world.0.hero();
        let mut follower = |tag: &str| {
            let o = world
                .0
                .add(paragon_core::ObjectType::Creature, tag, tag, area, [0.0; 3]);
            paragon_core::set_follower_state(&mut world.0, o, 1);
            o
        };
        let (first, second) = (follower("gen00fl_alistair"), follower("gen00fl_wynne"));
        let actor = |tag: &str| CutsceneActor {
            mapping_tag: tag.into(),
            ..default()
        };
        let owner = [("OWNER".to_owned(), 999)];
        // The cut's HENCHMAN actors take the party's members in turn, whatever their numbers say, and a tag that names one
        // is no second's (Actor::Bind 0x007E3751).
        let mut cut = Henchmen::default();
        assert_eq!(
            bound_object(&world, &actor("HENCHMAN 2"), &owner, &mut cut),
            Some(first)
        );
        assert_eq!(
            bound_object(&world, &actor("HENCHMAN 9"), &owner, &mut cut),
            Some(second)
        );
        assert_eq!(
            bound_object(&world, &actor("HENCHMAN 3"), &owner, &mut cut),
            None,
            "past the party's end"
        );
        let mut cut = Henchmen::default();
        assert_eq!(
            bound_object(&world, &actor("HENCH:gen00fl_wynne"), &owner, &mut cut),
            Some(second)
        );
        assert_eq!(
            bound_object(&world, &actor("HENCH:gen00fl_wynne"), &owner, &mut cut),
            None,
            "bound already"
        );
        assert_eq!(
            bound_object(&world, &actor("HENCHMAN 1"), &owner, &mut cut),
            Some(first),
            "the next of the party for the one the tag named"
        );
        // The hero's own place in the list is not a henchman's.
        let by_tag = bound_object(
            &world,
            &actor("HENCH:gen00fl_alistair"),
            &owner,
            &mut Henchmen::default(),
        );
        assert_ne!(by_tag, Some(hero));
        // A member who owns the conversation is not its own henchman.
        let owned = [("OWNER".to_owned(), first)];
        assert_eq!(
            bound_object(&world, &actor("HENCHMAN 1"), &owned, &mut Henchmen::default()),
            None
        );
        // PLAYER is the leader only in capitals (ResolveObjectTag's exact compare, 0x007F2DDF); "Player" is an ordinary tag,
        // and no object here has it.
        assert_eq!(
            bound_object(&world, &actor("PLAYER"), &owner, &mut Henchmen::default()),
            Some(paragon_core::leader(&world.0))
        );
        assert_eq!(
            bound_object(&world, &actor("Player"), &owner, &mut Henchmen::default()),
            None
        );
        // A tag of another case is no party tag.
        assert_eq!(
            party_member_of(&world, "henchman 1", &owner, 0),
            None,
            "the tests are exact (std::wstring::compare)"
        );
    }

    /// The digits of a `HENCHMAN` tag are read as the exe's `wcstol(s, 0, 0)` reads them (0x004C0950), which a script's
    /// author may have meant otherwise but the game takes so: a leading 0 is octal, 0x hex, and nothing readable is 0.
    #[test]
    fn a_henchman_tags_digits_are_read_as_wcstol_reads_them() {
        // (The parse itself is paragon-core's `wcstol`, tested there.)
        // No number is index 0, the hero's place, and a negative one is past the end.
        let world = ScriptWorld::default();
        assert_eq!(
            party_member_of(&world, "HENCHMAN abc", &[], 0),
            Some(Some(world.0.hero())),
            "the party's first is the hero"
        );
        assert_eq!(party_member_of(&world, "HENCHMAN -1", &[], 0), Some(None));
    }

    /// The teardown (0x007E10A0; DAOLib dev/CUTSCENES.md, 172313c): a line cut's creature whose own place and
    /// facing still equal those at binding goes to its FinalPos on the stage; one a script moved during the cut
    /// stays where the script put it (#218, Teagan's jump to the mill). A script cut's go back to their bind place
    /// either way (put back 1, 0x007E1381 to 0x007E1513).
    #[test]
    fn a_line_cut_leaves_a_creature_a_script_moved() {
        let release_with = |line: Option<LineKey>| {
            let mut ecs = World::new();
            let mut world = ScriptWorld::default();
            let area = world.0.add(
                paragon_core::ObjectType::Area,
                "area",
                "area",
                world.0.module(),
                [0.0; 3],
            );
            let bound = Transform::from_xyz(1.0, 2.0, 0.0);
            let actor = CutsceneActor {
                final_position: [10.0, 0.0, 0.0],
                final_orientation: [0.0, 0.0, 0.0, 1.0],
                ..default()
            };
            let cut = Cutscene {
                actors: vec![actor.clone(), actor],
                ..default()
            };
            let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), line);
            let mut entities = Vec::new();
            for (i, tag) in ["teagan", "perth"].into_iter().enumerate() {
                let object = world
                    .0
                    .add(paragon_core::ObjectType::Creature, tag, tag, area, [1.0, 2.0, 0.0]);
                let entity = ecs.spawn(bound).id();
                let acted = &mut playing.actors[i];
                acted.entity = Some(entity);
                acted.object = Some(object);
                acted.bound_at = Some(bound);
                acted.bound_place = world.0.get(object).map(|o| (o.position, o.facing()));
                // Its track moved its drawing.
                acted.position = Some(Vec3::new(4.0, 4.0, 0.0));
                entities.push((entity, object));
            }
            // A script's SetPosition on the first during the cut (UT_LocalJump).
            world.0.get_mut(entities[0].1).unwrap().position = [350.0, 332.0, 37.0];
            let mut queue = bevy::ecs::world::CommandQueue::default();
            let mut commands = Commands::new(&mut queue, &ecs);
            release(&mut commands, playing, &mut world, None);
            queue.apply(&mut ecs);
            entities
                .iter()
                .map(|(e, o)| {
                    (
                        ecs.get::<Transform>(*e).unwrap().translation,
                        world.0.get(*o).unwrap().position,
                    )
                })
                .collect::<Vec<_>>()
        };
        let line = release_with(Some(("arl110cr_teagan".into(), 173)));
        assert_eq!(line[0], (Vec3::new(350.0, 332.0, 37.0), [350.0, 332.0, 37.0]));
        assert_eq!(line[1], (Vec3::new(10.0, 0.0, 0.0), [10.0, 0.0, 0.0]));
        let script = release_with(None);
        assert_eq!(script[0].0, Vec3::new(1.0, 2.0, 0.0));
        assert_eq!(script[1].0, Vec3::new(1.0, 2.0, 0.0));
    }

    /// `Actor::Reset` (0x007D8920) at the teardown (0x007E10A0) on every actor, its look-at part told whether the cut's conversation lists the
    /// creature (`FindConversationParticipant` 0x007CD250); the model's held light subset (`SetModelPlace` 0x007CF450) goes with the cut.
    #[test]
    fn the_teardown_resets_each_actor_and_lets_its_light_subset_go() {
        /// Fixture: the subset a cut set.
        const HELD: i32 = 4;
        let mut ecs = World::new();
        let mut world = ScriptWorld::default();
        let area = world.0.add(
            paragon_core::ObjectType::Area,
            "area",
            "area",
            world.0.module(),
            [0.0; 3],
        );
        let cut = Cutscene {
            actors: vec![CutsceneActor::default(), CutsceneActor::default()],
            ..default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), Some(("c".into(), 1)));
        let mut participants = Participants::default();
        let mut entities = Vec::new();
        for (i, tag) in ["listed", "unlisted"].into_iter().enumerate() {
            let object = world
                .0
                .add(paragon_core::ObjectType::Creature, tag, tag, area, [0.0; 3]);
            let entity = ecs
                .spawn((
                    Transform::default(),
                    crate::render::figure_light::HeldSubset(HELD),
                    Acting,
                ))
                .id();
            playing.actors[i].entity = Some(entity);
            playing.actors[i].object = Some(object);
            if i == 0 {
                participants.add_participant(object);
            }
            entities.push(entity);
        }
        let mut queue = bevy::ecs::world::CommandQueue::default();
        let mut commands = Commands::new(&mut queue, &ecs);
        release(&mut commands, playing, &mut world, Some(&mut participants));
        queue.apply(&mut ecs);
        let listed = ecs.get::<crate::creature::lookat::ActorReset>(entities[0]).unwrap();
        let unlisted = ecs.get::<crate::creature::lookat::ActorReset>(entities[1]).unwrap();
        assert!(listed.participant && !unlisted.participant);
        for e in entities {
            assert!(ecs.get::<crate::render::figure_light::HeldSubset>(e).is_none());
        }
    }

    /// `ActionJumpToPlace::Update` (0x007DC720): a look-at place's yaw comes from the stage-local offset (0x007DC7E6) and is
    /// turned by the stage like the place's own orientation; a missing place stands at the stage's origin, snapped (the jump
    /// at 0x007DC78A); with no stage file the constructor's origin and identity stand, the orientation still turned.
    #[test]
    fn action_jump_to_place_0x007dc720_poses_from_the_stage() {
        /// Fixture: the place's stage-local position.
        const PLACE: [f32; 3] = [1.0, 0.0, 0.0];
        /// Fixture: the look-at place, straight ahead of the place along stage +y.
        const LOOK: [f32; 3] = [1.0, 2.0, 0.0];
        /// Fixture: the stage's position.
        const STAGE_AT: Vec3 = Vec3::new(10.0, 20.0, 0.0);
        /// Fixture: the stage's heading about z, in radians.
        const STAGE_YAW: f32 = 0.5;
        /// Fixture: the float error allowed in a comparison.
        const SLACK: f32 = 1e-5;
        let place = |tag: &str, position: [f32; 3]| daolib_sys::StagePlace {
            tag: tag.into(),
            position,
            orientation: [0.0, 0.0, 0.0, 1.0],
            default_camera: String::new(),
        };
        let file = daolib_sys::Stage {
            places: vec![place("spot", PLACE), place("look", LOOK)],
            cameras: vec![],
        };
        let q = Quat::from_rotation_z(STAGE_YAW);
        let no_snap = |p: Vec3| p;
        let (at, turn) = jump_to_place_pose(Some(&file), "spot", "look", STAGE_AT, q, no_snap);
        assert!(at.abs_diff_eq(STAGE_AT + q * Vec3::from_array(PLACE), SLACK));
        // Ahead along stage +y is a yaw of 0 (ToAngle's atan2(-x, y)), so the actor faces the stage's own heading.
        assert!(turn.abs_diff_eq(q, SLACK));
        let (missing, missing_turn) = jump_to_place_pose(Some(&file), "nowhere", "", STAGE_AT, q, no_snap);
        assert_eq!((missing, missing_turn), (STAGE_AT, q));
        assert_eq!(
            jump_to_place_pose(None, "spot", "look", STAGE_AT, q, no_snap),
            (Vec3::ZERO, q)
        );
    }

    #[test]
    fn a_jump_to_camera_finds_its_camera_by_the_henchmans_place_then_a_place_then_its_tag() {
        let place = |tag: &str, camera: &str| daolib_sys::StagePlace {
            tag: tag.into(),
            position: [0.0; 3],
            orientation: [0.0, 0.0, 0.0, 1.0],
            default_camera: camera.into(),
        };
        let file = daolib_sys::Stage {
            places: vec![place("node1", "cam2_1_2"), place("node2", "cam2_3_2")],
            cameras: vec![],
        };
        let jump = |kind: u8, tag: &str| CutsceneAction {
            kind_type: kind,
            tag: tag.into(),
            ..default()
        };
        // The henchman's actor is sent to node2 first, then node1.
        let henchman = CutsceneActor {
            name: "OWNER".into(),
            actions: vec![jump(JUMP_TO_PLACE, "node2"), jump(JUMP_TO_PLACE, "node1")],
            ..default()
        };
        let cut = Cutscene {
            actors: vec![CutsceneActor::default(), henchman],
            ..default()
        };
        let camera = |default, henchman_flag, tag: &str| CutsceneAction {
            stage_camera_default: default,
            stage_camera_henchman: henchman_flag,
            ..jump(JUMP_TO_CAMERA, tag)
        };
        // alistair_main line 1351: the henchman flag, its tag an actor's.
        assert_eq!(
            camera_tag(&camera(false, true, "gen00fl_alistair"), &file, &cut, Some(1)),
            "cam2_3_2"
        );
        // The henchman flag wins over the default one; no henchman's actor, no camera.
        assert_eq!(
            camera_tag(&camera(true, true, "node1"), &file, &cut, Some(1)),
            "cam2_3_2"
        );
        assert_eq!(camera_tag(&camera(false, true, "node1"), &file, &cut, None), "");
        // An actor with no JumpToPlace leaves the action's own tag.
        assert_eq!(camera_tag(&camera(false, true, "cam9"), &file, &cut, Some(0)), "cam9");
        // The default flag: the tag is a place's.
        assert_eq!(camera_tag(&camera(true, false, "node1"), &file, &cut, None), "cam2_1_2");
        assert_eq!(camera_tag(&camera(true, false, "nowhere"), &file, &cut, None), "");
        // Neither: the tag is the camera's.
        assert_eq!(
            camera_tag(&camera(false, false, "cam1_2_1"), &file, &cut, None),
            "cam1_2_1"
        );
    }

    /// `CutscenePlayer::SetStageByTag` (0x007D2AA0) answers false, and so binds no stage resource (0x007D2BBC), for an empty tag
    /// (0x007D2AED), a missing speaker with StageAtCurrentLocation (0x007D2B43) and an area with no entry of the name (0x007D2B90).
    #[test]
    fn set_stage_by_tag_fails_for_an_empty_tag_a_missing_speaker_and_an_unknown_stage() {
        let mut line = ConversationLine::default();
        assert!(set_stage_by_tag(&line, None, Vec3::ZERO, Some(Vec3::X)).is_none());
        line.stage = "st".into();
        assert!(
            set_stage_by_tag(&line, None, Vec3::ZERO, Some(Vec3::X)).is_none(),
            "no area"
        );
        line.stage_at_speaker = true;
        assert!(set_stage_by_tag(&line, None, Vec3::ZERO, None).is_none());
        let (at, _) =
            set_stage_by_tag(&line, None, Vec3::new(0.0, 5.0, 0.0), Some(Vec3::X)).expect("the speaker's place");
        assert_eq!(at, Vec3::X);
    }

    #[test]
    fn a_stage_camera_jump_that_has_stopped_leaves_the_camera_to_its_tracks() {
        // bhm400_irving line 191: a JumpToCamera for the first second, then the camera actor's own
        // tracks (here the base, the origin) for the rest of the line, as the game shows it.
        let camera = daolib_sys::StageCamera {
            tag: "cam".into(),
            position: [5.0, 0.0, 0.0],
            orientation: [0.0, 0.0, 0.0, 1.0],
            fov: 45.0,
            looking_from: String::new(),
            looking_at: String::new(),
            looking_at_second: String::new(),
            looking_at_type: 0,
        };
        let action = |kind: u8, start: f32, stop: f32, tag: &str| CutsceneAction {
            kind_type: kind,
            start,
            stop,
            tag: tag.into(),
            ..default()
        };
        let actor = CutsceneActor {
            id: 1,
            actions: vec![
                action(POSITION, 0.0, 9999.0, ""),
                action(JUMP_TO_CAMERA, 0.0, 1.0, "cam"),
            ],
            ..default()
        };
        let cut = Cutscene {
            actors: vec![actor],
            ..default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.stage_file = Some(daolib_sys::Stage {
            places: vec![],
            cameras: vec![camera],
        });
        playing.clock.t = 0.5;
        playing.pose_all();
        assert_eq!(playing.actors[0].position, Some(Vec3::new(5.0, 0.0, 0.0)));
        playing.clock.t = 2.0;
        playing.pose_all();
        assert_eq!(playing.actors[0].position, Some(Vec3::ZERO));
    }

    /// `ActionSound::Update` (0x007D3100): a sound started past its action's start is set where the cut is (0x007D32A5,
    /// `SetPlaybackPositionMs` at 0x007D32B7); one started at its start, from its beginning.
    #[test]
    fn action_sound_update_0x007d3100_starts_a_late_sound_where_the_cut_is() {
        /// Fixture: the sound action's start in the cut, in seconds.
        const SOUND_START: f32 = 1.0;
        /// Fixture: how far past it the cut is when the sound starts.
        const LATE: f32 = 0.75;
        /// Fixture: the action's stop, well after both starts.
        const SOUND_STOP: f32 = 10.0;
        let actor = CutsceneActor {
            id: 1,
            actions: vec![CutsceneAction {
                kind_type: SOUND,
                start: SOUND_START,
                stop: SOUND_STOP,
                sound: "fx/door".into(),
                ..default()
            }],
            ..default()
        };
        let cut = Cutscene {
            actors: vec![actor],
            ..default()
        };
        let mut playing = Playing::new("t".into(), cut.clone(), (Vec3::ZERO, Quat::IDENTITY), None);
        playing.clock.t = SOUND_START + LATE;
        playing.start_actions(SOUND_START + LATE);
        assert_eq!(playing.sound_requests, [("fx/door".to_string(), 0, LATE)]);
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.clock.t = SOUND_START;
        playing.start_actions(SOUND_START);
        assert_eq!(playing.sound_requests, [("fx/door".to_string(), 0, 0.0)]);
    }

    /// `ActionPlayMovie::Update` (0x007CE740): the step at the action's start starts the movie and plays the OnMovie ducking
    /// event (0x007CE7F3); a step at its length stops it (0x007CE85E).
    #[test]
    fn a_cut_movie_starts_with_its_ducking_and_stops_at_its_length() {
        /// Fixture: the movie action's start.
        const MOVIE_START: f32 = 1.0;
        /// Fixture: its stop.
        const MOVIE_STOP: f32 = 3.0;
        /// Fixture: a time before the start.
        const BEFORE: f32 = 0.5;
        /// Fixture: a time between start and stop.
        const MIDDLE: f32 = 2.0;
        /// Fixture: a time past the stop.
        const AFTER: f32 = 4.0;
        let actor = CutsceneActor {
            id: 1,
            actions: vec![CutsceneAction {
                kind_type: PLAY_MOVIE,
                start: MOVIE_START,
                stop: MOVIE_STOP,
                movie: "cin_test".into(),
                ..default()
            }],
            ..default()
        };
        let cut = Cutscene {
            actors: vec![actor],
            ..default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.clock.t = MIDDLE;
        playing.start_actions(BEFORE);
        assert_eq!(playing.movie_requests.len(), 1);
        assert_eq!(playing.movie_requests[0].name, "cin_test.bik");
        assert_eq!(playing.engine_sounds, [ON_MOVIE_DUCKING]);
        assert!(!playing.movie_stopped);
        playing.clock.t = AFTER;
        playing.start_actions(MIDDLE);
        assert!(playing.movie_stopped, "stopped at its length");
        assert_eq!(playing.movie_requests.len(), 1, "not started again");
    }

    #[test]
    fn a_stage_place_jump_that_has_stopped_leaves_the_actor_to_its_tracks() {
        // 122059's Irving: a JumpToPlace until 3.15 s, then his MoveSpline walks him (here the
        // track's base, the origin; the place the stage file's `irving1`, as `ActionJumpToPlace::Update` 0x007DC720 finds it).
        let action = |kind: u8, start: f32, stop: f32| CutsceneAction {
            kind_type: kind,
            start,
            stop,
            tag: "irving1".into(),
            ..default()
        };
        let actor = CutsceneActor {
            id: 1,
            actions: vec![action(POSITION, 0.0, 9999.0), action(JUMP_TO_PLACE, 0.0, 1.0)],
            final_position: [5.0, 0.0, 0.0],
            ..default()
        };
        let cut = Cutscene {
            actors: vec![actor],
            ..default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        /// Fixture: the stage place `irving1`'s position.
        const IRVING_PLACE: [f32; 3] = [5.0, 0.0, 0.0];
        playing.stage_file = Some(daolib_sys::Stage {
            places: vec![daolib_sys::StagePlace {
                tag: "irving1".into(),
                position: IRVING_PLACE,
                orientation: [0.0, 0.0, 0.0, 1.0],
                default_camera: String::new(),
            }],
            cameras: vec![],
        });
        playing.clock.t = 0.5;
        playing.pose_all();
        assert_eq!(playing.actors[0].position, Some(Vec3::new(5.0, 0.0, 0.0)));
        playing.clock.t = 2.0;
        playing.pose_all();
        assert_eq!(playing.actors[0].position, Some(Vec3::ZERO));
    }

    #[test]
    fn a_stage_camera_is_lifted_by_the_ground_under_its_looking_at_places_for_types_1_and_3_only() {
        let Some(ground) = crate::test_support::shared_ground("ost000a") else {
            return;
        };
        // Two places on Ostagar's ramp, at z 0 in a stage put at (648, 278): the ground isn't at 0.
        let place = |tag: &str, x: f32| daolib_sys::StagePlace {
            tag: tag.into(),
            position: [x, 0.0, 0.0],
            orientation: [0.0, 0.0, 0.0, 1.0],
            default_camera: String::new(),
        };
        let file = daolib_sys::Stage {
            places: vec![place("actor1", 0.0), place("actor2", 4.0)],
            cameras: vec![],
        };
        let stage = (Vec3::new(648.0, 278.0, 0.0), Quat::IDENTITY);
        // Each actor jumped to the place of its name from the start.
        let actor = |name: &str| CutsceneActor {
            name: name.into(),
            actions: vec![CutsceneAction {
                kind_type: JUMP_TO_PLACE,
                start: 0.0,
                stop: 1.0,
                tag: name.into(),
                ..default()
            }],
            ..default()
        };
        let cut = Cutscene {
            actors: vec![actor("actor1"), actor("actor2")],
            ..default()
        };
        let camera = |kind: u8, second: &str| daolib_sys::StageCamera {
            tag: "cam".into(),
            position: [0.0; 3],
            orientation: [0.0, 0.0, 0.0, 1.0],
            fov: 35.0,
            looking_from: String::new(),
            looking_at: "actor1".into(),
            looking_at_second: second.into(),
            looking_at_type: kind,
        };
        // SnapToWalkmesh's z (0x007DA4F0: TraceGroundHeight's highest accepted hit, 0x007D8EB0), 0 where it meets nothing: what
        // GetGroundDelta (0x007DC890) lifts by. The old oracle, GroundHeight (0x00685430), is another query.
        let under = |x: f32| {
            snap_to_walkmesh(Vec3::new(648.0 + x, 278.0, 0.0), |p, range| {
                ground.trace_ground_height(p, range)
            })
            .map_or(0.0, |s| s.z)
        };
        let view = StageView {
            stage,
            file: Some(&file),
            cut: &cut,
            order: &[0, 1],
            heights: &[],
            ground: Some(&ground),
        };
        let lift = |kind, second| {
            view.place_stage_camera(&camera(kind, second), 0.0, Vec3::ZERO, Quat::IDENTITY)
                .0
                .z
        };
        assert!(
            under(0.0).abs() > 0.1 && (under(4.0) - under(0.0)).abs() > 0.01,
            "uneven ground off the stage's z"
        );
        assert!((lift(3, "") - under(0.0)).abs() < 1e-4);
        // The secondaries are averaged with the primary; a tag no actor has is left out.
        let both = (under(0.0) + under(4.0)) / 2.0;
        assert!((lift(3, "actor2 nobody") - both).abs() < 1e-4);
        // Type 1 lifts as type 3 while every actor is the default 1.75 m.
        assert!((lift(1, "actor2") - both).abs() < 1e-4);
        assert_eq!(lift(0, "actor2"), 0.0);
        assert_eq!(lift(2, "actor2"), 0.0);
    }

    fn vertex(time: f32, value: f32, transition: u8) -> CurveVertex {
        CurveVertex {
            time,
            value,
            transition,
            ..Default::default()
        }
    }

    #[test]
    fn a_curve_is_its_base_clamped_linear_stepped_and_bezier() {
        let mut curve = CutsceneCurve {
            base: 7.0,
            vertices: Vec::new(),
        };
        assert_eq!(curve.value_at(3.0), 7.0);
        curve.vertices = vec![vertex(1.0, 10.0, 1), vertex(3.0, 30.0, 2), vertex(5.0, 50.0, 0)];
        assert_eq!(curve.value_at(0.0), 10.0);
        assert_eq!(curve.value_at(9.0), 50.0);
        assert!((curve.value_at(2.0) - 20.0).abs() < 1e-4);
        assert_eq!(curve.value_at(4.0), 30.0);
        // A vertex's own value within 1e-4 of it.
        assert_eq!(curve.value_at(3.00005), 30.0);
        // A Bezier whose controls lie on the straight line is the straight line.
        let mut bezier = vertex(0.0, 0.0, 0);
        bezier.control1 = [1.0, 10.0];
        bezier.control2 = [2.0, 20.0];
        let line = CutsceneCurve {
            base: 0.0,
            vertices: vec![bezier, vertex(3.0, 30.0, 1)],
        };
        assert!((line.value_at(1.5) - 15.0).abs() < 1e-2);
        // Another type reads as the base.
        let odd = CutsceneCurve {
            base: -1.0,
            vertices: vec![vertex(0.0, 0.0, 9), vertex(1.0, 1.0, 1)],
        };
        assert_eq!(odd.value_at(0.5), -1.0);
    }

    /// ChangeVisibility (0x007D44C0): the latest begun action's value stands, after its stop too.
    #[test]
    fn an_actor_is_as_visible_as_its_latest_change() {
        let change = |start: f32, stop: f32, visible: bool| CutsceneAction {
            kind_type: CHANGE_VISIBILITY,
            start,
            stop,
            visible,
            ..Default::default()
        };
        let cut = Cutscene {
            run_time: 10.0,
            actors: vec![CutsceneActor {
                actions: vec![change(1.0, 2.0, false), change(5.0, 6.0, true)],
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        for (t, hidden) in [(0.5, false), (1.5, true), (4.0, true), (5.5, false), (9.0, false)] {
            playing.run_to(t);
            assert_eq!(playing.actors[0].hidden, hidden, "at {t}");
        }
    }

    /// Fixture: a follower pose's start, the actor's transition delay.
    const POSE_START: f32 = 1.5;
    /// Fixture: the length of the actor's pose clip.
    const POSE_LENGTH: f32 = 2.0;
    /// Fixture: an actor with no transition delay written.
    const NO_DELAY: f32 = 0.0;
    /// Fixture: the pose test's action start.
    const ACTION_START: f32 = 0.0;
    /// Fixture: the pose test's action stop.
    const ACTION_STOP: f32 = 0.5;
    /// Fixture: the pose test's cut length.
    const CUT_RUN_TIME: f32 = 10.0;
    /// Fixture: the end of the pose test's step.
    const STEP_END: f32 = 4.0;

    /// `Actor::CollectStepTimes` (0x007D8B00, 0x007D8D0B): a follower pose's end, its start plus its length, is a step time; an
    /// actor whose delay is 0 gives its length alone.
    #[test]
    fn collect_step_times_0x007d8b00_adds_the_follower_pose_end() {
        let acted = [Acted {
            pose: Some(Clip {
                node: AnimationNodeIndex::default(),
                length: POSE_LENGTH,
                overlay: false,
            }),
            pose_length: POSE_LENGTH,
            ..Default::default()
        }];
        let actor = |transition_delay: f32| CutsceneActor {
            pose: Some(1),
            transition_delay,
            actions: vec![CutsceneAction {
                start: ACTION_START,
                stop: ACTION_STOP,
                ..Default::default()
            }],
            ..Default::default()
        };
        let cut = |delay: f32| Cutscene {
            run_time: CUT_RUN_TIME,
            actors: vec![actor(delay)],
            ..Default::default()
        };
        let end = POSE_START + POSE_LENGTH;
        assert_eq!(
            step_times(&cut(POSE_START), &acted, false, f32::NEG_INFINITY, STEP_END),
            [ACTION_START, ACTION_STOP, end, STEP_END]
        );
        assert_eq!(
            step_times(&cut(NO_DELAY), &acted, false, f32::NEG_INFINITY, STEP_END),
            [ACTION_START, ACTION_STOP, POSE_LENGTH, STEP_END]
        );
    }

    /// `Actor::UpdateFollowerAniHack` (0x007D6140, from `UpdateBetweenCategories` 0x007D8610 at 0x007D863B): the pose's length is 0
    /// until the actor's first update, so its end is no step time before it and start + length after.
    #[test]
    fn update_follower_ani_hack_0x007d6140_sets_the_pose_length_the_step_times_use() {
        let actor = CutsceneActor {
            pose: Some(1),
            transition_delay: POSE_START,
            actions: vec![CutsceneAction {
                start: ACTION_START,
                stop: ACTION_STOP,
                ..Default::default()
            }],
            ..Default::default()
        };
        let cut = Cutscene {
            run_time: CUT_RUN_TIME,
            actors: vec![actor],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.actors[0].pose = Some(Clip {
            node: AnimationNodeIndex::default(),
            length: POSE_LENGTH,
            overlay: false,
        });
        let before = step_times(&playing.cut, &playing.actors, false, f32::NEG_INFINITY, STEP_END);
        assert_eq!(before, [ACTION_START, ACTION_STOP, STEP_END]);
        playing.run_to(ACTION_STOP);
        let after = step_times(&playing.cut, &playing.actors, false, f32::NEG_INFINITY, STEP_END);
        assert_eq!(after, [ACTION_START, ACTION_STOP, POSE_START + POSE_LENGTH, STEP_END]);
    }

    /// `CutscenePlayer::Update` (0x007E3D30, state 0 at 0x007E3DDF, `MoveCrustActorsToEnd` 0x007D80A0): an actor that is a
    /// crust of another (field 5640 read, not -1) is bound after the others, whatever its place in the file.
    #[test]
    fn a_crust_actor_is_bound_after_the_others() {
        let actor = |id: u32, crust_parent: Option<i32>| CutsceneActor {
            id,
            crust_parent,
            ..Default::default()
        };
        let cut = Cutscene {
            run_time: 1.0,
            actors: vec![actor(1, None), actor(2, Some(3)), actor(3, None)],
            ..Default::default()
        };
        let playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        assert_eq!(playing.bind_order, [0, 2, 1]);
    }

    /// `Actor::SetVisible` (0x007D4220): an actor another has as its crust parent only has its model's flag changed (the branch at
    /// 0x007D42DC), so a hide leaves its creature's effects running; any other actor's hide takes them off (CALL at 0x007D43D6)
    /// and its show puts them back (0x007D43BA).
    #[test]
    fn set_visible_0x007d4220_a_crust_parent_keeps_its_effects() {
        /// Fixture: the ids of the two actors the test chooses.
        const PARENT: u32 = 1;
        /// Fixture: the actor that has `PARENT` as its crust parent.
        const CRUST: u32 = 2;
        use paragon_core::{HolderEffects, ObjectType};
        let actor = |id: u32, crust_parent: Option<i32>| CutsceneActor {
            id,
            crust_parent,
            ..Default::default()
        };
        let hide = |actors: &[CutsceneActor]| {
            let mut world = paragon_core::World::default();
            let creature = world.add(ObjectType::Creature, "c", "c", 0, [0.0; 3]);
            let mut acted = Acted {
                object: Some(creature),
                entity: Some(bevy::prelude::World::new().spawn_empty().id()),
                ..Default::default()
            };
            set_visible(&mut world, actors, 0, &mut acted, false);
            (world.effects_requests, creature, acted.out_of_scene)
        };
        let (requests, _, out) = hide(&[actor(PARENT, None), actor(CRUST, Some(PARENT as i32))]);
        assert!(
            requests.is_empty() && !out,
            "a crust parent's creature keeps its effects"
        );
        let (requests, creature, out) = hide(&[actor(PARENT, None), actor(CRUST, None)]);
        assert_eq!(requests, [(creature, HolderEffects::Remove)]);
        assert!(out);
    }

    /// `Actor::Advance` (0x007DA1E0), `UpdateBetweenCategories` (0x007D8610) and `ActionHeadtracking::Update` (0x007D0D00): an
    /// actor with a look-at and a head tracking realigns with the offset at the cut's start (0x007D86E3, 0x007D86E9) and, with the
    /// action's RealignStart, at its first update (0x007D0D84); at the steps after, `Advance` has cleared the flags (0x007DA24E), so
    /// the call to `RealignOrientation` is made (0x007D871F) with no offset asked for.
    #[test]
    fn head_tracking_realigns_at_the_start_and_then_asks_for_no_offset() {
        /// Fixture: a head tracking's start.
        const FIXTURE_START: f32 = 0.5;
        /// Fixture: the later step's time.
        const FIXTURE_LATER: f32 = 2.0;
        /// Fixture: the head tracking's stop.
        const FIXTURE_STOP: f32 = 3.0;
        /// Fixture: the actor's id.
        const FIXTURE_ID: u32 = 7;
        let actor = CutsceneActor {
            id: FIXTURE_ID,
            actions: vec![CutsceneAction {
                kind_type: HEADTRACKING,
                start: FIXTURE_START,
                stop: FIXTURE_STOP,
                realign_start: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        let cut = Cutscene {
            run_time: FIXTURE_STOP,
            actors: vec![actor],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        let entity = bevy::prelude::World::new().spawn_empty().id();
        playing.actors[0].entity = Some(entity);
        playing.run_to(0.0);
        let (realign, due) = playing.take_realign(entity).unwrap();
        assert!(due && realign.offset && realign.start, "the cut's start");
        playing.run_to(FIXTURE_START);
        let (realign, due) = playing.take_realign(entity).unwrap();
        assert!(
            due && realign.offset && realign.start && realign.skip_test,
            "the first update realigns"
        );
        playing.run_to(FIXTURE_LATER);
        let (realign, due) = playing.take_realign(entity).unwrap();
        assert!(due, "the call is made at each step");
        assert!(!realign.offset && !realign.start, "and asks for no offset");
        assert!(playing.take_realign(entity).is_some_and(|(_, due)| !due), "taken once");
    }

    /// A creature a conversation still has bound between two line cuts keeps the weapons the last cut gave it.
    #[test]
    fn a_creature_bound_between_two_cuts_keeps_its_weapons() {
        let last = HashMap::from([(7, (true, false))]);
        // Cut playing: its own asks; a bound creature not in it keeps its last; one never driven is sheathed.
        let playing = [(5, (false, true))];
        assert_eq!(
            wanted_weapons(&playing, &[5, 7, 9], &last),
            [(5, (false, true)), (7, (true, false)), (9, (false, false))]
        );
        // No cut playing: the bound alone.
        assert_eq!(wanted_weapons(&[], &[7], &last), [(7, (true, false))]);
        // Nothing bound, nothing playing: nothing held, so the creatures are let go.
        assert!(wanted_weapons(&[], &[], &last).is_empty());
    }

    /// A clip's travel (0x007D92E0): added on the track's place while it is live, its last key left by ExtendGad after it, the
    /// delta turned by the extended clips' orientations, over a track that sets the place absolutely at each step.
    #[test]
    fn a_clips_travel_is_added_to_the_tracks_place_and_its_last_key_stays() {
        let track = CutsceneAction {
            kind_type: POSITION,
            stop: 20.0,
            curves: vec![
                CutsceneCurve {
                    base: 1.0,
                    vertices: Vec::new(),
                },
                CutsceneCurve::default(),
                CutsceneCurve::default(),
            ],
            ..Default::default()
        };
        // Keys: (time, x, y, z). A turn of 90 degrees about z ends the first clip: (0, 0, sin 45, cos 45).
        let walk = |start: f32, stop: f32, extend: bool, ori: Vec<f32>| CutsceneAction {
            kind_type: ANIMATION,
            start,
            stop,
            category: 20,
            play_gad: true,
            extend_gad: extend,
            apply_future_gads: extend,
            gad_positions: vec![0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 4.0, 0.0],
            gad_orientations: ori,
            ..Default::default()
        };
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let turn = vec![0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 0.0, 0.0, s, s];
        let cut = Cutscene {
            run_time: 20.0,
            actors: vec![CutsceneActor {
                actions: vec![
                    track,
                    CutsceneAction {
                        kind_type: ORIENTATION,
                        stop: 20.0,
                        ..Default::default()
                    },
                    walk(1.0, 3.0, true, turn),
                    walk(5.0, 7.0, false, Vec::new()),
                ],
                origin_orientation: [0.0, 0.0, 0.0, 1.0],
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        // Before it: the track alone.
        playing.run_to(0.5);
        assert!((playing.actors[0].position.unwrap() - Vec3::new(1.0, 0.0, 0.0)).length() < 1e-5);
        // Halfway through the first clip (1 s of 2): half its travel, 2 m along +y.
        playing.run_to(2.0);
        assert!((playing.actors[0].position.unwrap() - Vec3::new(1.0, 2.0, 0.0)).length() < 1e-4);
        // After it: its last key stays, 4 m along +y, and its 90 degree turn.
        playing.run_to(4.0);
        assert!((playing.actors[0].position.unwrap() - Vec3::new(1.0, 4.0, 0.0)).length() < 1e-4);
        let facing = playing.actors[0].orientation.unwrap_or(Quat::IDENTITY) * Vec3::Y;
        assert!((facing - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-4, "{facing:?}");
        // The second clip's delta is turned by that extended turn: 1 s of its 2 s is 2 m along the turned +y (-x).
        playing.run_to(6.0);
        assert!((playing.actors[0].position.unwrap() - Vec3::new(1.0 - 2.0, 4.0, 0.0)).length() < 1e-4);
    }

    /// `RemoveAnimationsNotCovering` (0x007D6080) from a later clip's update (CALL 0x007DB4A7) takes back the last direct step of
    /// a clip whose window it no longer covers (`UndoAppliedGad` 0x007D10B0): at the first clip's stop, the second clip's update
    /// in the same step subtracts the travel the first just added.
    #[test]
    fn remove_animations_not_covering_0x007d6080_undoes_the_last_direct_step() {
        /// Fixture: the clips' category, the usual one of an animation (the crossing of 20 follows them).
        const CLIP_CATEGORY: u8 = 20;
        /// Fixture: the first clip's start.
        const START: f32 = 0.0;
        /// Fixture: the first clip's stop, the second's start.
        const STOP: f32 = 2.0;
        /// Fixture: the second clip's stop.
        const SECOND_STOP: f32 = 4.0;
        /// Fixture: the clip's travel keys (time, x, y, z): 4 m along +y at its stop.
        const KEYS: [f32; 8] = [0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 4.0, 0.0];
        /// Fixture: the travel at the first clip's last key.
        const LAST_KEY: Vec3 = Vec3::new(0.0, 4.0, 0.0);
        /// Fixture: the track's x.
        const TRACK_X: f32 = 1.0;
        /// Fixture: how long the track and the cut run.
        const RUN_TIME: f32 = 20.0;
        /// Fixture: the identity turn, (x, y, z, w).
        const IDENTITY: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
        /// Fixture: how near two places must be.
        const NEAR_PLACE: f32 = 1e-4;
        let clip = |start: f32, stop: f32, play_gad: bool| CutsceneAction {
            kind_type: ANIMATION,
            start,
            stop,
            category: CLIP_CATEGORY,
            play_gad,
            gad_positions: KEYS.to_vec(),
            ..Default::default()
        };
        // A track that sets the place afresh at each step, before the clips.
        let track = CutsceneAction {
            kind_type: POSITION,
            stop: RUN_TIME,
            curves: vec![
                CutsceneCurve {
                    base: TRACK_X,
                    vertices: Vec::new(),
                },
                CutsceneCurve::default(),
                CutsceneCurve::default(),
            ],
            ..Default::default()
        };
        let place = |clips: Vec<CutsceneAction>| {
            let mut actions = vec![track.clone()];
            actions.extend(clips);
            let cut = Cutscene {
                run_time: RUN_TIME,
                actors: vec![CutsceneActor {
                    actions,
                    origin_orientation: IDENTITY,
                    ..Default::default()
                }],
                ..Default::default()
            };
            let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
            playing.run_to(STOP);
            playing.actors[0].position.expect("placed")
        };
        let alone = place(vec![clip(START, STOP, true)]);
        let followed = place(vec![clip(START, STOP, true), clip(STOP, SECOND_STOP, false)]);
        // The first clip's last key taken back.
        assert!(
            (alone - followed - LAST_KEY).length() < NEAR_PLACE,
            "{alone:?} {followed:?}"
        );
    }

    /// The three multiplication orders (0x007D93D1, 0x007D85B9, 0x007D8469): a live clip is `cur x gad`, an ended direct clip
    /// `ext x cur`, a blend `slerp x cur`.
    #[test]
    fn a_clips_turn_multiplies_on_the_side_the_engine_does() {
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let yaw = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let roll = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let track = CutsceneAction {
            kind_type: ORIENTATION,
            stop: 20.0,
            curves: vec![
                CutsceneCurve {
                    base: 90.0,
                    vertices: Vec::new(),
                },
                CutsceneCurve::default(),
                CutsceneCurve::default(),
            ],
            ..Default::default()
        };
        let clip = |extend: bool, blend: bool, weight: f32| CutsceneAction {
            kind_type: ANIMATION,
            start: 0.0,
            stop: 2.0,
            category: 20,
            play_gad: true,
            extend_gad: extend,
            blend_gad: blend,
            gad_orientations: vec![0.0, s, 0.0, 0.0, s, 10.0, s, 0.0, 0.0, s],
            curves: vec![CutsceneCurve {
                base: weight,
                vertices: Vec::new(),
            }],
            ..Default::default()
        };
        let facing = |action: CutsceneAction, at: f32| {
            let cut = Cutscene {
                run_time: 20.0,
                actors: vec![CutsceneActor {
                    actions: vec![track.clone(), action],
                    origin_orientation: [0.0, 0.0, 0.0, 1.0],
                    ..Default::default()
                }],
                ..Default::default()
            };
            let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
            playing.run_to(at);
            playing.actors[0].orientation.expect("turned")
        };
        let same = |a: Quat, b: Quat| a.dot(b).abs() > 0.9999;
        // Live: the track's turn, then the clip's.
        assert!(same(facing(clip(false, false, 0.0), 1.0), yaw * roll));
        // Ended and left by ExtendGad: the clip's turn on the left.
        assert!(same(facing(clip(true, false, 0.0), 3.0), roll * yaw));
        // A lone blend clip applies whole at any weight above 1e-6, on the left: slerp(identity, q, 1) x cur.
        assert!(same(facing(clip(false, true, 0.1), 1.0), roll * yaw));
        // A weight of 0 changes nothing.
        assert!(same(facing(clip(false, true, 0.0), 1.0), yaw));
    }

    /// The blend list (0x007D8240): weights normalised by their sum, a lone clip whole, a clip of weight 0 nothing; a clip with
    /// ExtendGad and BlendGad left at its end keeps the weight it had at its stop.
    #[test]
    fn blend_clips_share_the_place_by_their_weights() {
        let track = CutsceneAction {
            kind_type: POSITION,
            stop: 20.0,
            ..Default::default()
        };
        let blend = |position: [f32; 3], weight: f32, extend: bool| CutsceneAction {
            kind_type: ANIMATION,
            start: 0.0,
            stop: 2.0,
            category: 20,
            play_gad: true,
            blend_gad: true,
            extend_gad: extend,
            gad_positions: vec![
                0.0,
                position[0],
                position[1],
                position[2],
                10.0,
                position[0],
                position[1],
                position[2],
            ],
            curves: vec![CutsceneCurve {
                base: weight,
                vertices: Vec::new(),
            }],
            ..Default::default()
        };
        let place = |actions: Vec<CutsceneAction>, at: f32| {
            let cut = Cutscene {
                run_time: 20.0,
                actors: vec![CutsceneActor {
                    actions: std::iter::once(track.clone()).chain(actions).collect(),
                    origin_orientation: [0.0, 0.0, 0.0, 1.0],
                    ..Default::default()
                }],
                ..Default::default()
            };
            let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
            playing.run_to(at);
            playing.actors[0].position.expect("placed")
        };
        let close = |a: Vec3, b: Vec3| (a - b).length() < 1e-4;
        let two = vec![
            blend([1.0, 0.0, 0.0], 30.0, false),
            blend([0.0, 10.0, 0.0], 70.0, false),
        ];
        assert!(close(place(two, 1.0), Vec3::new(0.3, 7.0, 0.0)));
        // A lone clip of a tiny weight (0.001 of 100) is applied whole; weight 0 is nothing.
        assert!(close(
            place(vec![blend([2.0, 0.0, 0.0], 0.1, false)], 1.0),
            Vec3::new(2.0, 0.0, 0.0)
        ));
        assert!(close(place(vec![blend([2.0, 0.0, 0.0], 0.0, false)], 1.0), Vec3::ZERO));
        // Left at its end, the clip stays with its weight (30 of 100 against nothing else: whole).
        assert!(close(
            place(vec![blend([2.0, 0.0, 0.0], 30.0, true)], 3.0),
            Vec3::new(2.0, 0.0, 0.0)
        ));
    }

    /// `GetExtendedGadOrientation` (0x007D3A90): an extended entry turns the clips after it only if it sets ApplyFutureGads, and the
    /// later entry goes on the left, `entry x product`; an entry that does not still turns the actor itself.
    #[test]
    fn an_extended_turn_turns_later_clips_only_with_apply_future_gads_and_later_on_the_left() {
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let entry = |turn: [f32; 3], future: bool| Extended {
            position: Vec3::ZERO,
            orientation: Quat::from_xyzw(turn[0] * s, turn[1] * s, turn[2] * s, s),
            weight: None,
            future,
        };
        let yaw = entry([0.0, 0.0, 1.0], true); // 90 degrees about z
        let roll = entry([1.0, 0.0, 0.0], true); // 90 degrees about x
        let v = Vec3::X;
        let close = |a: Vec3, b: Vec3| (a - b).length() < 1e-5;
        // Yaw then roll: roll x yaw, so yaw turns x to y, then roll turns y to z.
        assert!(close(get_extended_gad_orientation(&[yaw, roll]) * v, Vec3::Z));
        // Roll then yaw: yaw x roll: roll leaves x, then yaw turns it to y.
        assert!(close(get_extended_gad_orientation(&[roll, yaw]) * v, Vec3::Y));
        // An entry without ApplyFutureGads, or a blend one, is left out of the product.
        let yaw_without = Extended { future: false, ..yaw };
        assert!(close(get_extended_gad_orientation(&[yaw_without, roll]) * v, Vec3::X));
        let blended = Extended {
            weight: Some(0.5),
            ..yaw
        };
        assert!(close(get_extended_gad_orientation(&[blended]) * v, Vec3::X));
    }

    /// A turn clip that does not set ApplyFutureGads turns the actor but not the next clip's travel (OWNER's `mh.dg_tn_90_r`).
    #[test]
    fn a_turn_without_apply_future_gads_does_not_turn_the_next_clip() {
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let clip = |start: f32, stop: f32, future: bool, positions: Vec<f32>, orientations: Vec<f32>| CutsceneAction {
            kind_type: ANIMATION,
            start,
            stop,
            category: 20,
            play_gad: true,
            extend_gad: true,
            apply_future_gads: future,
            gad_positions: positions,
            gad_orientations: orientations,
            ..Default::default()
        };
        let place = |future: bool| {
            let cut = Cutscene {
                run_time: 30.0,
                actors: vec![CutsceneActor {
                    actions: vec![
                        CutsceneAction {
                            kind_type: POSITION,
                            stop: 100.0,
                            ..Default::default()
                        },
                        CutsceneAction {
                            kind_type: ORIENTATION,
                            stop: 100.0,
                            ..Default::default()
                        },
                        clip(
                            1.0,
                            3.0,
                            future,
                            Vec::new(),
                            vec![0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 0.0, 0.0, -s, s],
                        ),
                        clip(
                            10.0,
                            12.0,
                            false,
                            vec![0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 6.0, 0.0],
                            Vec::new(),
                        ),
                    ],
                    origin_orientation: [0.0, 0.0, 0.0, 1.0],
                    ..Default::default()
                }],
                ..Default::default()
            };
            let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
            playing.run_to(13.0);
            let a = &playing.actors[0];
            (a.position.unwrap(), a.orientation.unwrap() * Vec3::Y)
        };
        let close = |a: Vec3, b: Vec3| (a - b).length() < 1e-4;
        // With the flag the 6 m (+y) is turned -90 degrees to +x; without it the travel stays on +y.
        let (with, facing) = place(true);
        assert!(close(with, Vec3::new(6.0, 0.0, 0.0)));
        // Either way the actor itself is turned: +y to +x.
        assert!(close(facing, Vec3::X));
        let (without, facing) = place(false);
        assert!(close(without, Vec3::new(0.0, 6.0, 0.0)));
        assert!(close(facing, Vec3::X));
    }

    /// jowan_attacks' OWNER (the shapes of #367's check): a turn clip ended with ExtendGad (-90 degrees), then a lone blend clip
    /// whose keys walk and then jump far away and sink (the animation's own root motion, cs_duncan.hn_frwll01.gad, has the same
    /// jump at 27.52 s of it). The clip applies whole, its keys turned by the extended turn: the place is the track's plus the key
    /// rotated by -90 degrees (the turn clip sets ApplyFutureGads, 0x007D3B65: without it the blend clip is not turned).
    #[test]
    fn a_blend_clips_jump_is_the_clips_own_and_turned_by_the_extended_turn() {
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let track = CutsceneAction {
            kind_type: POSITION,
            stop: 100.0,
            ..Default::default()
        };
        // The turn clip: no travel, a -90 degree turn at its end.
        let turn = CutsceneAction {
            kind_type: ANIMATION,
            start: 1.0,
            stop: 3.0,
            category: 20,
            play_gad: true,
            extend_gad: true,
            apply_future_gads: true,
            gad_orientations: vec![0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 0.0, 0.0, -s, s],
            ..Default::default()
        };
        // Keys (time, x, y, z): a walk to (5, 3, 0) at 2.25 s, then (78.7, -30, -2.2) from 2.28 s, sinking to -3 by 3.2 s.
        let keys = vec![
            0.0, 0.0, 0.0, 0.0, 2.25, 5.0, 3.0, 0.0, 2.28, 78.7, -30.0, -2.19, 3.2, 78.7, -30.0, -3.0, 6.0, 78.7,
            -30.0, -3.0,
        ];
        let blend = CutsceneAction {
            kind_type: ANIMATION,
            start: 10.0,
            stop: 16.0,
            category: 20,
            play_gad: true,
            blend_gad: true,
            extend_gad: true,
            gad_positions: keys,
            curves: vec![CutsceneCurve {
                base: 100.0,
                vertices: Vec::new(),
            }],
            ..Default::default()
        };
        let cut = Cutscene {
            run_time: 30.0,
            actors: vec![CutsceneActor {
                actions: vec![track, turn, blend],
                origin_orientation: [0.0, 0.0, 0.0, 1.0],
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        let close = |a: Vec3, b: Vec3| (a - b).length() < 1e-2;
        // 1.5 s into the blend clip: the walk, turned -90 degrees: (x, y) -> (y, -x).
        playing.run_to(10.0 + 2.25);
        assert!(close(playing.actors[0].position.unwrap(), Vec3::new(3.0, -5.0, 0.0)));
        // 2.4 s in: far away and under the floor, whole, whatever the weight (a lone clip's is normalised to 1).
        playing.run_to(10.0 + 3.2);
        assert!(close(
            playing.actors[0].position.unwrap(),
            Vec3::new(-30.0, -78.7, -3.0)
        ));
        // Left at the end, its last key and weight stay.
        playing.run_to(20.0);
        assert!(close(
            playing.actors[0].position.unwrap(),
            Vec3::new(-30.0, -78.7, -3.0)
        ));
    }

    /// The conversation's camera offset (0x007D8816..0x007D8904): the active camera actor of a line's cut is turned by the
    /// offset the cut began with, fading over 3 s, and a shake of kind 1 adds to it only from category 50.
    #[test]
    fn a_line_cuts_camera_is_turned_by_the_offset_it_began_with() {
        let shake = |category: u8| CutsceneAction {
            kind_type: SHAKE,
            stop: 10.0,
            category,
            shake_type: 1,
            shake_seed: 1,
            shake_frequency: 10.0,
            curves: vec![
                CutsceneCurve {
                    base: 1.0,
                    vertices: Vec::new(),
                },
                CutsceneCurve {
                    base: 1.0,
                    vertices: Vec::new(),
                },
                CutsceneCurve {
                    base: 1.0,
                    vertices: Vec::new(),
                },
            ],
            ..Default::default()
        };
        let cut = |actions: Vec<CutsceneAction>| Cutscene {
            run_time: 10.0,
            actors: vec![CutsceneActor {
                id: 5,
                actions: [
                    CutsceneAction {
                        kind_type: ACTIVE_CAMERA,
                        stop: 10.0,
                        actor: 5,
                        ..Default::default()
                    },
                    CutsceneAction {
                        kind_type: ORIENTATION,
                        stop: 10.0,
                        ..Default::default()
                    },
                ]
                .into_iter()
                .chain(actions)
                .collect(),
                origin_orientation: [0.0, 0.0, 0.0, 1.0],
                ..Default::default()
            }],
            ..Default::default()
        };
        let start = |actions: Vec<CutsceneAction>| {
            let mut playing = Playing::new(
                "t".into(),
                cut(actions),
                (Vec3::ZERO, Quat::IDENTITY),
                Some(("c".to_owned(), 1)),
            );
            playing.incoming = Vec3::new(30.0, 0.0, 0.0);
            playing.offset = playing.incoming;
            playing
        };
        // 1.5 s in: half of it, a yaw of 15 degrees, and the conversation's offset is that.
        let mut playing = start(Vec::new());
        playing.run_to(1.5);
        assert!((playing.offset - Vec3::new(15.0, 0.0, 0.0)).length() < 1e-4);
        let turned = playing.actors[0].orientation.expect("turned");
        assert!(turned.dot(Quat::from_rotation_z(15.0f32.to_radians())).abs() > 0.9999);
        // Past 3 s: none.
        playing.run_to(4.0);
        assert_eq!(playing.offset, Vec3::ZERO);
        // A shake below category 50 is wiped by the crossing in its own step; from 50 it stays.
        let mut early = start(vec![shake(0)]);
        early.run_to(4.0);
        assert_eq!(early.offset, Vec3::ZERO);
        let mut late = start(vec![shake(60)]);
        late.run_to(4.0);
        assert_ne!(late.offset, Vec3::ZERO);
        // A script's cut has no conversation: nothing happens.
        let mut script = Playing::new("t".into(), cut(Vec::new()), (Vec3::ZERO, Quat::IDENTITY), None);
        script.incoming = Vec3::new(30.0, 0.0, 0.0);
        script.run_to(1.5);
        assert_eq!(script.offset, Vec3::ZERO);
    }

    /// A shake (0x007D0ED0) turns or moves the actor on top of the pose, only while live, never past its stop.
    #[test]
    fn a_shake_moves_an_actor_by_its_noise_while_it_lasts() {
        let curve = |base: f32| CutsceneCurve {
            base,
            vertices: Vec::new(),
        };
        let action = CutsceneAction {
            kind_type: SHAKE,
            start: 0.0,
            stop: 1.0,
            shake_type: 2,
            shake_seed: 7,
            shake_frequency: 10.0,
            curves: vec![curve(1.0), curve(0.0), curve(0.5)],
            ..Default::default()
        };
        let table = crate::conversation::shake::tables(&action).swap_remove(0);
        let stage = (Vec3::ZERO, Quat::from_rotation_z(std::f32::consts::FRAC_PI_2));
        let track = |kind_type: u8, x: f32| CutsceneAction {
            kind_type,
            stop: 10.0,
            curves: vec![curve(x), curve(0.0), curve(0.0)],
            ..Default::default()
        };
        let run = |shake: CutsceneAction, at: f32| {
            let cut = Cutscene {
                run_time: 10.0,
                actors: vec![CutsceneActor {
                    actions: vec![track(POSITION, 10.0), track(ORIENTATION, 0.0), shake],
                    origin_orientation: [0.0, 0.0, 0.0, 1.0],
                    ..Default::default()
                }],
                ..Default::default()
            };
            let mut playing = Playing::new("t".into(), cut, stage, None);
            playing.run_to(at);
            (
                playing.actors[0].position.unwrap(),
                playing.actors[0].orientation.unwrap(),
            )
        };
        // At 0.25 s: the sample 25, moved in the stage's frame (the track puts it at (0, 10, 0); x of the noise goes along +y).
        let (p, _) = run(action.clone(), 0.25);
        assert!(p.x.abs() < 1e-4 && (p.y - 10.0 - table[25]).abs() < 1e-4, "{p:?}");
        // Past its stop it does nothing but the track.
        let (p, _) = run(action.clone(), 1.5);
        assert!((p - Vec3::new(0.0, 10.0, 0.0)).length() < 1e-4);
        // A turn multiplies the orientation.
        let turn = CutsceneAction {
            shake_type: 1,
            ..action
        };
        let (_, o) = run(turn, 0.5);
        assert!(o.dot(stage.1).abs() < 0.99999, "{o:?}");
    }

    /// SnapToWalkmesh puts the actor on the ground; a fog is the player's while its flag is set.
    #[test]
    fn a_snap_takes_the_grounds_height_and_a_fog_follows_its_flag() {
        assert_eq!(
            snap_to_walkmesh(Vec3::new(1.0, 2.0, 9.0), |at, _| Some(at[0] + at[1])),
            Some(Vec3::new(1.0, 2.0, 3.0))
        );
        // The far ray is tried only where the near one met nothing, and no hit leaves the place.
        let far = |at: [f32; 3], range: f32| (range > 1000.0).then_some(at[2] - 100.0);
        assert_eq!(
            snap_to_walkmesh(Vec3::new(1.0, 2.0, 9.0), far),
            Some(Vec3::new(1.0, 2.0, -91.0))
        );
        assert_eq!(snap_to_walkmesh(Vec3::ZERO, |_, _| None), None);
        let fog = |enabled| CutsceneAction {
            kind_type: SET_FOG,
            stop: 10.0,
            fog: Some(daolib_sys::CutFog {
                enabled,
                intensity: 0.5,
                ..Default::default()
            }),
            ..Default::default()
        };
        let cut = |action| Cutscene {
            run_time: 10.0,
            actors: vec![CutsceneActor {
                actions: vec![action],
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut on = Playing::new("t".into(), cut(fog(true)), (Vec3::ZERO, Quat::IDENTITY), None);
        on.run_to(1.0);
        assert_eq!(on.fog.map(|f| f.intensity), Some(0.5));
        let mut off = Playing::new("t".into(), cut(fog(false)), (Vec3::ZERO, Quat::IDENTITY), None);
        off.run_to(1.0);
        assert!(off.fog.is_none());
    }

    /// ShowLine's length for the line's timer (0x0068E250) and IsFinished (0x007CD290) for a line's cut.
    #[test]
    fn a_line_cuts_timer_and_finish() {
        let cut = |play_until_vo| Cutscene {
            run_time: 5.0,
            play_until_vo,
            ..Default::default()
        };
        let line = || Some(("c".to_owned(), 1));
        let mut waits = Playing::new("t".into(), cut(true), (Vec3::ZERO, Quat::IDENTITY), line());
        assert!((waits.line_length() - 5.0).abs() < 1e-6);
        assert!(!waits.shows_continue());
        // PlayUntilVo with a NoVOIngame line: 1.0, and the "(Continue.)" shown.
        waits.no_voice = true;
        assert!((waits.line_length() - 1.0).abs() < 1e-6);
        assert!(waits.shows_continue());
        // Not waiting on its voice: the run time, whatever the line.
        let mut runs_on = Playing::new("t".into(), cut(false), (Vec3::ZERO, Quat::IDENTITY), line());
        runs_on.no_voice = true;
        assert!((runs_on.line_length() - 5.0).abs() < 1e-6);
        assert!(!runs_on.shows_continue());
        // Finished: ended, and a PlayUntilVo cut also with no line speaking.
        assert!(!waits.finished(false));
        waits.clock.ended = true;
        assert!(waits.finished(false));
        assert!(!waits.finished(true));
        runs_on.clock.ended = true;
        assert!(runs_on.finished(true));
    }

    /// `Curve::SlopeAt` (0x007D2760) and OrientationFollowsCurve (0x007CFD60): the heading of a track's velocity, kept
    /// after the action's stop.
    #[test]
    fn an_actor_follows_its_track_heading() {
        let mut bezier = vertex(0.0, 0.0, 0);
        bezier.control1 = [1.0, 10.0];
        bezier.control2 = [2.0, 20.0];
        let curve = |vertices: Vec<CurveVertex>| CutsceneCurve { base: 0.0, vertices };
        // Under two vertices: none. Linear: rise over span. Step and clamped ends: the first segment's, the last's.
        assert_eq!(slope_at(&curve(vec![vertex(0.0, 5.0, 1)]), 0.5), 0.0);
        let linear = curve(vec![vertex(0.0, 0.0, 1), vertex(2.0, 8.0, 2), vertex(4.0, 8.0, 1)]);
        assert!((slope_at(&linear, 1.0) - 4.0).abs() < 1e-5);
        assert_eq!(slope_at(&linear, 3.0), 0.0);
        assert!((slope_at(&linear, -5.0) - 4.0).abs() < 1e-5);
        // A Bezier on the straight line of slope 10 has it throughout.
        let line = curve(vec![bezier, vertex(3.0, 30.0, 1)]);
        assert!((slope_at(&line, 1.5) - 10.0).abs() < 1e-2);
        // A track going along +x turns its actor to -90 degrees (0 along +y, counter-clockwise), on the stage's frame.
        let stage = (Vec3::ZERO, Quat::from_rotation_z(0.5));
        let wanted = Quat::from_rotation_z(0.5 - std::f32::consts::FRAC_PI_2) * Vec3::Y;
        assert!((heading_turn(Vec3::new(1.0, 0.0, 0.0), stage) * Vec3::Y - wanted).length() < 1e-5);
        // As a step does it: the velocity the track stored at each update, the turn kept after both stop.
        let track = |stop: f32, category: u8| CutsceneAction {
            kind_type: POSITION,
            stop,
            category,
            curves: vec![
                curve(vec![vertex(0.0, 0.0, 1), vertex(10.0, 10.0, 1)]),
                curve(vec![]),
                curve(vec![]),
            ],
            ..Default::default()
        };
        let follows = |stop: f32, category: u8| CutsceneAction {
            kind_type: ORIENTATION_FOLLOWS_CURVE,
            stop,
            category,
            ..Default::default()
        };
        // The follower is listed first and has the higher category: it still runs after the track.
        let cut = Cutscene {
            run_time: 10.0,
            actors: vec![CutsceneActor {
                actions: vec![follows(4.0, 10), track(4.0, 0)],
                origin_orientation: [0.0, 0.0, 0.0, 1.0],
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, stage, None);
        for t in [2.0, 9.0] {
            playing.run_to(t);
            let turned = playing.actors[0].orientation.expect("turned") * Vec3::Y;
            assert!((turned - wanted).length() < 1e-5, "at {t}");
        }
    }

    /// The step's times (0x007DD4C0) and the order an actor's actions run in (0x007DA1E0): the action vector's own order, which
    /// the exe never sorts (the file lists them by category, so the track, category 0, precedes the jump, category 10), and a
    /// jump that stops after its track has stopped keeps its own pose, where a replay of every action would fall back to the
    /// track's.
    #[test]
    fn a_step_runs_the_live_actions_through_each_start_and_stop_by_category() {
        /// Fixture: the track's start.
        const TRACK_STARTS: f32 = 0.0;
        /// Fixture: the track's stop.
        const TRACK_STOPS: f32 = 2.0;
        /// Fixture: the jump's start, inside the track.
        const JUMP_STARTS: f32 = 1.0;
        /// Fixture: the jump's stop, after the track's.
        const JUMP_STOPS: f32 = 5.0;
        /// Fixture: a step's end after the track's stop and before the jump's.
        const TRACK_STOPS_AFTER: f32 = 3.0;
        let track = CutsceneAction {
            kind_type: POSITION,
            start: TRACK_STARTS,
            stop: TRACK_STOPS,
            curves: vec![
                CutsceneCurve {
                    base: 1.0,
                    vertices: Vec::new(),
                },
                CutsceneCurve::default(),
                CutsceneCurve::default(),
            ],
            ..Default::default()
        };
        let jump = CutsceneAction {
            kind_type: JUMP_TO_PLACE,
            start: JUMP_STARTS,
            stop: JUMP_STOPS,
            category: 10,
            tag: "spot".into(),
            ..Default::default()
        };
        let cut = Cutscene {
            run_time: 10.0,
            actors: vec![CutsceneActor {
                actions: vec![track, jump],
                origin_orientation: [0.0, 0.0, 0.0, 1.0],
                final_position: [7.0, 8.0, 9.0],
                final_orientation: [0.0, 0.0, 0.0, 1.0],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(
            step_times(&cut, &[], false, f32::NEG_INFINITY, TRACK_STOPS_AFTER),
            [TRACK_STARTS, JUMP_STARTS, TRACK_STOPS, TRACK_STOPS_AFTER]
        );
        assert_eq!(
            step_times(&cut, &[], false, JUMP_STARTS, JUMP_STOPS),
            [TRACK_STOPS, JUMP_STOPS]
        );
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        // The jump's place is the stage file's (`ActionJumpToPlace::Update` 0x007DC720: without a file the constructor's
        // origin stands, 0x007DC580).
        /// Fixture: the stage place `spot`'s position.
        const SPOT: [f32; 3] = [7.0, 8.0, 9.0];
        playing.stage_file = Some(daolib_sys::Stage {
            places: vec![daolib_sys::StagePlace {
                tag: "spot".into(),
                position: SPOT,
                orientation: [0.0, 0.0, 0.0, 1.0],
                default_camera: String::new(),
            }],
            cameras: vec![],
        });
        // At 0.5 only the track is live; at 1.5 both, the jump (category 10) last; at 3.0 the track has stopped.
        playing.run_to(0.5);
        assert_eq!(playing.actors[0].position, Some(Vec3::new(1.0, 0.0, 0.0)));
        playing.run_to(1.5);
        assert_eq!(playing.actors[0].position, Some(Vec3::new(7.0, 8.0, 9.0)));
        playing.run_to(3.0);
        assert_eq!(playing.actors[0].position, Some(Vec3::new(7.0, 8.0, 9.0)));
    }

    /// ActionDrawWeapon (0x007D1210): each live update asks for the hands' weapons drawn or sheathed, and the last stands.
    #[test]
    fn a_draw_weapon_action_holds_its_hands_until_the_next() {
        let draw = |start: f32, stop: f32, main: bool, off: bool| CutsceneAction {
            kind_type: DRAW_WEAPON,
            start,
            stop,
            draw_main: main,
            draw_off: off,
            ..Default::default()
        };
        let cut = Cutscene {
            run_time: 10.0,
            actors: vec![CutsceneActor {
                actions: vec![draw(1.0, 2.0, true, false), draw(5.0, 6.0, false, false)],
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        for (t, weapons) in [
            (0.5, None),
            (1.5, Some((true, false))),
            (4.0, Some((true, false))),
            (5.5, Some((false, false))),
        ] {
            playing.run_to(t);
            assert_eq!(playing.actors[0].weapons, weapons, "at {t}");
        }
    }

    /// ActionLinkToActor holds its link on the steps before its length and lets go at it (0x007D3CF0, detach 0x007D4015).
    #[test]
    fn a_link_holds_until_its_length() {
        let link = CutsceneAction {
            kind_type: LINK_TO_ACTOR,
            start: 1.0,
            stop: 3.0,
            actor: 7,
            node: 4,
            link_is_target_crust: true,
            ..Default::default()
        };
        let cut = Cutscene {
            run_time: 10.0,
            actors: vec![CutsceneActor {
                actions: vec![link],
                origin_orientation: [0.0, 0.0, 0.0, 1.0],
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        for (t, linked) in [(0.5, false), (1.5, true), (2.9, true), (3.5, false)] {
            playing.run_to(t);
            let link = playing.actors[0].link;
            assert_eq!(link.is_some(), linked, "at {t}");
            if let Some(l) = link {
                assert_eq!((l.target, l.node, l.crust, l.offset), (7, 4, true, None));
            }
        }
    }

    // SoundEmitter::SoundEmitter 0x005B8AA0 and Actor::SetModelPlace 0x007CF450: an actor's sound emitter is at the origin until
    // the actor is placed, then at its place, lifted by half its creature's height (0.9 with no record) when it drives one.
    #[test]
    fn an_actors_sound_emitter_is_at_the_origin_until_placed_then_at_its_place_lifted_for_a_creature() {
        let cut = Cutscene {
            actors: vec![Default::default(), Default::default(), Default::default()],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        assert_eq!(playing.emitter_position(0), Vec3::ZERO);
        playing.actors[0].position = Some(Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(playing.emitter_position(0), Vec3::new(1.0, 2.0, 3.0));
        playing.actors[1].position = Some(Vec3::new(1.0, 2.0, 3.0));
        playing.actors[1].object = Some(7);
        assert_eq!(playing.emitter_position(1), Vec3::new(1.0, 2.0, 3.9));
        playing.actors[2].position = Some(Vec3::new(1.0, 2.0, 3.0));
        playing.actors[2].object = Some(8);
        playing.actors[2].height = Some(2.0);
        assert_eq!(playing.emitter_position(2), Vec3::new(1.0, 2.0, 4.0));
        assert_eq!(playing.emitter_position(9), Vec3::ZERO);
    }

    #[test]
    fn auto_adjust_height_lifts_a_track_once_and_climbs_without_one() {
        let curve = |base: f32| daolib_sys::CutsceneCurve {
            base,
            vertices: Vec::new(),
        };
        let action = |kind_type: u8, curves: Vec<daolib_sys::CutsceneCurve>| CutsceneAction {
            kind_type,
            stop: 100.0,
            curves,
            ..Default::default()
        };
        let cut = Cutscene {
            run_time: 100.0,
            actors: vec![
                CutsceneActor {
                    actions: vec![
                        action(POSITION, vec![curve(0.0), curve(0.0), curve(2.0)]),
                        action(AUTO_ADJUST_HEIGHT, vec![]),
                    ],
                    origin_orientation: [0.0, 0.0, 0.0, 1.0],
                    ..Default::default()
                },
                CutsceneActor {
                    actions: vec![action(AUTO_ADJUST_HEIGHT, vec![])],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.auto_lift = Some(-0.15);
        playing.actors[1].position = Some(Vec3::Z);
        for _ in 0..2 {
            playing.pose_all();
        }
        assert!((playing.actors[0].position.unwrap().z - 1.85).abs() < 1e-5);
        assert!((playing.actors[1].position.unwrap().z - 0.7).abs() < 1e-5);
    }

    /// `ActionAutoAdjustHeight::Update` (0x007D1280): an actor no track or place has set yet is lifted from where it stands
    /// (`GetStageLocalPosition`, the CALL at 0x007D1294): a bound creature from where it was bound, one with nothing bound from
    /// its origin on the stage.
    #[test]
    fn action_auto_adjust_height_update_0x007d1280_lifts_an_unplaced_actor_from_where_it_stands() {
        /// Fixture: the lift (the leader's height less 1.75).
        const LIFT: f32 = 0.5;
        /// Fixture: where the creature stood when bound.
        const BOUND: Vec3 = Vec3::new(3.0, 4.0, 5.0);
        /// Fixture: the second actor's origin on the stage.
        const ORIGIN: [f32; 3] = [1.0, 2.0, 0.0];
        /// Fixture: the cut's run time, the actions' stop.
        const RUN: f32 = 100.0;
        let action = || CutsceneAction {
            kind_type: AUTO_ADJUST_HEIGHT,
            stop: RUN,
            ..Default::default()
        };
        let cut = Cutscene {
            run_time: RUN,
            actors: vec![
                CutsceneActor {
                    actions: vec![action()],
                    ..Default::default()
                },
                CutsceneActor {
                    actions: vec![action()],
                    origin_position: ORIGIN,
                    origin_orientation: [0.0, 0.0, 0.0, 1.0],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.auto_lift = Some(LIFT);
        playing.actors[0].bound_at = Some(Transform::from_translation(BOUND));
        playing.pose_all();
        assert_eq!(playing.actors[0].position, Some(BOUND + Vec3::Z * LIFT));
        assert_eq!(
            playing.actors[1].position,
            Some(Vec3::from_array(ORIGIN) + Vec3::Z * LIFT)
        );
    }

    /// `ActionSetGore::Update` (0x007CFCA0) gives the bound creature its gore through `CAppearance::SetGore` (the CALL at
    /// 0x007CFCC8, within 0 and 1), and at the cut's end every SetGore action's `Reset` (0x007CFD00, at 0x007CFD10) sets it to 0,
    /// the creature of an actor whose action never ran included.
    #[test]
    fn action_set_gore_0x007cfd00_resets_every_actor_with_the_action_at_the_cuts_end() {
        /// Fixture: a gore past the top, which the setter takes as 1.
        const PAST_THE_TOP: f32 = 2.0;
        /// Fixture: the gore the second creature had before the cut.
        const BEFORE: f32 = 0.4;
        /// Fixture: the cut's run time, the actions' stop.
        const RUN: f32 = 100.0;
        let mut world = paragon_core::World::default();
        let area = world.module();
        let ran = world.add(paragon_core::ObjectType::Creature, "a", "a", area, [0.0; 3]);
        let waiting = world.add(paragon_core::ObjectType::Creature, "b", "b", area, [0.0; 3]);
        world.get_mut(waiting).unwrap().gore = BEFORE;
        let mut app = App::new();
        app.insert_resource(crate::scripting::ScriptWorld(world))
            .init_resource::<Cutscenes>()
            .add_systems(Update, drive_gore);
        let gore = || CutsceneAction {
            kind_type: SET_GORE,
            stop: RUN,
            ..Default::default()
        };
        let cut = Cutscene {
            run_time: RUN,
            actors: vec![
                CutsceneActor {
                    actions: vec![gore()],
                    ..Default::default()
                },
                CutsceneActor {
                    actions: vec![gore()],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.actors[0].object = Some(ran);
        playing.actors[0].gore = Some(PAST_THE_TOP);
        playing.actors[1].object = Some(waiting);
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(playing);
        app.update();
        let gore_of = |app: &App, o: u32| {
            app.world()
                .resource::<crate::scripting::ScriptWorld>()
                .0
                .get(o)
                .unwrap()
                .gore
        };
        assert_eq!(gore_of(&app, ran), 1.0, "clamped by the setter");
        assert_eq!(
            gore_of(&app, waiting),
            BEFORE,
            "nothing until the action runs or the cut ends"
        );
        app.world_mut().resource_mut::<Cutscenes>().playing = None;
        app.update();
        assert_eq!(gore_of(&app, ran), 0.0);
        assert_eq!(gore_of(&app, waiting), 0.0, "reset though its action never ran");
    }

    /// `ActionAnimateFace::Update` (0x007CE9A0): the face is asked for only at a run in its first-run window (0x007CE9B3 to
    /// 0x007CE9DA) and is not marked begun (+0x60) by the asking: the drive marks it once the face plays (0x007CEA3E), so one
    /// that cannot play is asked again while the window holds, and a face first run late is never asked for.
    #[test]
    fn action_animate_face_update_0x007ce9a0_asks_for_the_face_in_its_first_run_window() {
        /// Fixture: the line the face is named for.
        const LINE: u32 = 5;
        /// Fixture: a time well past the action's start.
        const LATE: f32 = 0.5;
        /// Fixture: the time of the run before `LATE`.
        const BEFORE_LATE: f32 = 0.4;
        /// Fixture: the cut's run time, the action's stop.
        const RUN: f32 = 10.0;
        let cut = Cutscene {
            run_time: RUN,
            actors: vec![CutsceneActor {
                actions: vec![CutsceneAction {
                    kind_type: ANIMATE_FACE,
                    text: LINE,
                    stop: RUN,
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.start_actions(0.0);
        assert_eq!(playing.face_requests, [(0, 0)]);
        assert!(!playing.started.contains(&(0, 0)), "not begun by the asking");
        playing.start_actions(0.0);
        assert_eq!(playing.face_requests, [(0, 0)], "asked again while the window holds");
        playing.clock.t = LATE;
        playing.start_actions(BEFORE_LATE);
        assert!(
            playing.face_requests.is_empty(),
            "a run outside the window asks for nothing"
        );
    }

    #[test]
    fn the_lod_position_is_the_curves_through_the_origin_on_the_stage_or_the_stage_alone() {
        let cut = Cutscene {
            run_time: 10.0,
            ..Default::default()
        };
        let stage = (Vec3::new(10.0, 0.0, 0.0), Quat::from_rotation_z(90f32.to_radians()));
        let mut playing = Playing::new("t".into(), cut, stage, None);
        assert_eq!(playing.lod_position(), stage.0);
        let base = |base: f32| daolib_sys::CutsceneCurve {
            base,
            vertices: Vec::new(),
        };
        playing.cut.lod_curves = vec![base(1.0), base(0.0), base(0.0)];
        playing.cut.lod_origin_position = [0.0, 2.0, 0.0];
        playing.cut.lod_origin_orientation = Quat::from_rotation_z(90f32.to_radians()).to_array();
        // The curve's (1, 0, 0) turned to (0, 1, 0), plus the origin: (0, 3, 0), on the stage: (-3, 0, 0) from it.
        assert!((playing.lod_position() - Vec3::new(7.0, 0.0, 0.0)).length() < 1e-5);
    }

    #[test]
    fn the_hack_keeps_exact_clips_and_prefixes_and_strips_a_humanoid_pose_from_a_creature_that_plays_none() {
        let mut hack = AniHack::default();
        hack.add("cs*");
        hack.add("MH.dg_tk_up");
        assert!(hack.keeps("mh.dg_tk_up.ani"));
        // The exact list compares as it is, and a prefix in any case.
        assert!(!hack.keeps("MH.dg_tk_up.ani"));
        assert!(hack.keeps("CS_shale.awaken.ani"));
        assert!(!hack.keeps("mh.po_body_01.ani"));
        assert!(!hack.keeps("c"));
        assert!(strips_with_no_entry(true, true, Some(false)));
        assert!(!strips_with_no_entry(true, true, Some(true)));
        assert!(!strips_with_no_entry(true, true, None));
        assert!(!strips_with_no_entry(false, true, Some(false)));
        assert!(!strips_with_no_entry(true, false, Some(false)));
    }

    #[test]
    fn a_track_places_and_turns_through_its_origin_and_the_stage() {
        let curve = |v: f32| CutsceneCurve {
            base: v,
            vertices: Vec::new(),
        };
        let actor = CutsceneActor {
            origin_position: [1.0, 0.0, 0.0],
            origin_orientation: Quat::from_rotation_z(std::f32::consts::FRAC_PI_2).to_array(),
            ..Default::default()
        };
        let track = CutsceneAction {
            curves: vec![curve(0.0), curve(2.0), curve(0.0)],
            ..Default::default()
        };
        // The origin turned a quarter about z: its +y is the world's -x.
        let p = position_at(&actor, &track, 0.0, (Vec3::ZERO, Quat::IDENTITY));
        assert!((p - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-5);
        let stage = (Vec3::new(10.0, 0.0, 0.0), Quat::from_rotation_z(std::f32::consts::PI));
        let p = position_at(&actor, &track, 0.0, stage);
        assert!((p - Vec3::new(11.0, 0.0, 0.0)).length() < 1e-5);
        // Yaw 90 about z then nothing: +y looks along -x.
        let turn = CutsceneAction {
            curves: vec![curve(90.0), curve(0.0), curve(0.0)],
            ..Default::default()
        };
        let still = CutsceneActor::default();
        let q = orientation_at(&still, &turn, 0.0, (Vec3::ZERO, Quat::IDENTITY));
        assert!((q * Vec3::Y - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-5);
    }

    /// A skip to a marker cuts short what plays (StopActions over every actor, 0x007E3D30): the voice (its face with it) and
    /// the sounds, the clock jumped; past the last marker the cut ends instead.
    #[test]
    fn a_skip_to_a_marker_stops_the_voice_and_sounds() {
        /// Fixture: the skip marker's start.
        const SEEK_MARKER: f32 = 5.0;
        /// Fixture: the cut's run time.
        const SEEK_RUN_TIME: f32 = 10.0;
        /// Fixture: the seconds of one update.
        const SEEK_FRAME: f32 = 0.1;
        use crate::audio::{Hush, VoiceSlot};
        let mut app = App::new();
        app.add_message::<crate::input::KeyMessage>()
            .add_message::<CutsceneSound>()
            .add_message::<crate::audio::music::MusicCommand>()
            .add_message::<Hush>()
            .init_resource::<crate::conversation::dialogue::DialogueInput>()
            .init_resource::<crate::ui::video::Movies>()
            .init_resource::<Cutscenes>()
            .add_systems(Update, skip);
        let marker = CutsceneAction {
            kind_type: SKIP_MARKER,
            start: SEEK_MARKER,
            ..Default::default()
        };
        let cut = Cutscene {
            run_time: SEEK_RUN_TIME,
            actors: vec![CutsceneActor {
                actions: vec![marker],
                ..Default::default()
            }],
            ..Default::default()
        };
        app.world_mut().resource_mut::<Cutscenes>().playing =
            Some(Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None));
        let stops = |app: &mut App| {
            let hushed: Vec<VoiceSlot> = app
                .world_mut()
                .resource_mut::<Messages<Hush>>()
                .drain()
                .map(|Hush(s)| s)
                .collect();
            let sounds = app
                .world_mut()
                .resource_mut::<Messages<CutsceneSound>>()
                .drain()
                .count();
            (hushed, sounds)
        };
        app.world_mut().resource_mut::<Cutscenes>().skip = true;
        app.update();
        // The skip only sets the clock's target (SeekToNextSkipMarker 0x007CF2E0); the stops are the update that goes there
        // (0x007E4306): not the first, which steps by none (0x007E43CC).
        assert_eq!(stops(&mut app), (vec![], 0));
        let mut cuts = app.world_mut().resource_mut::<Cutscenes>();
        let playing = cuts.playing.as_mut().unwrap();
        assert!(!playing.step(SEEK_FRAME));
        assert!(
            playing.step(SEEK_FRAME),
            "the second update goes to the marker and resets"
        );
        assert!(playing.clock.t >= SEEK_MARKER && !playing.clock.ended);
        // No marker left: the cut ends, and no stop of its own: its sounds are stopped or left to play out as it is let go
        // (each ActionSound's destructor, 0x007D91A0, by the player's +0x1B4).
        app.world_mut().resource_mut::<Cutscenes>().skip = true;
        app.update();
        assert!(
            app.world()
                .resource::<Cutscenes>()
                .playing
                .as_ref()
                .is_some_and(|p| p.clock.ended)
        );
        assert_eq!(stops(&mut app).1, 0);
    }

    /// `Stub::ReturnFalse` (0x005C5E80), the base `WantsSubsteps` of every action but a head tracking: a seeking step over a
    /// cut with no head tracking adds no 1/30 s grid (0x007D8D8D), where one with a head tracking (0x007CD310) does.
    #[test]
    fn return_false_0x005c5e80_an_action_but_a_head_tracking_wants_no_substeps() {
        let cut = |kind_type| Cutscene {
            actors: vec![CutsceneActor {
                id: 1,
                actions: vec![CutsceneAction {
                    kind_type,
                    start: 0.0,
                    stop: 1.0,
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let acted = [Acted::default()];
        assert_eq!(step_times(&cut(ANIMATION), &acted, true, 0.1, 0.2), [0.2]);
        assert!(step_times(&cut(HEADTRACKING), &acted, true, 0.1, 0.2).len() > 1);
    }

    /// Fixture: a link's `NodeID` that names no node in particular, the target's default node.
    const DEFAULT_NODE: i32 = -1;
    /// Fixture: a crust hook id or a `weaponparts.gda` row.
    const NODE_ID: i32 = 3;

    fn link_of(node: i32, crust: bool) -> Link {
        Link {
            target: 1,
            node,
            crust,
            offset: None,
        }
    }

    /// `Object::AttachToObjectNode` (0x0054D860) attaches nothing to a target without the node (0x0054D898: a null node returns
    /// false): a crust link whose hook the target lacks, or a bone the row names that it lacks, finds no node.
    #[test]
    fn attach_to_object_node_0x0054d860_attaches_nothing_without_the_node() {
        let mut world = World::new();
        let target = world.spawn_empty().id();
        let bone = world.spawn_empty().id();
        let no_hook = |_| None;
        let no_name = |_, _: &str| false;
        assert_eq!(
            link_node(&link_of(NODE_ID, true), target, [bone], no_hook, no_name, |_| {
                String::new()
            }),
            None,
            "a crust link with no hook of its id attaches nothing"
        );
        assert_eq!(
            link_node(&link_of(NODE_ID, false), target, [bone], no_hook, no_name, |_| "Prop01"
                .into()),
            None,
            "a bone the target does not have attaches nothing"
        );
        assert_eq!(
            link_node(
                &link_of(NODE_ID, true),
                target,
                [bone],
                |e| (e == bone).then_some(NODE_ID),
                no_name,
                |_| String::new()
            ),
            Some(bone),
            "the crust hook of the id is the node"
        );
        assert_eq!(
            link_node(
                &link_of(NODE_ID, false),
                target,
                [bone],
                no_hook,
                |e, n| e == bone && n.eq_ignore_ascii_case("prop01"),
                |_| "Prop01".into()
            ),
            Some(bone),
            "the bone the row names is the node, in any case"
        );
        assert_eq!(
            link_node(&link_of(DEFAULT_NODE, false), target, [bone], no_hook, no_name, |_| {
                "Prop01".into()
            }),
            Some(target),
            "NodeID -1 is the target's default node"
        );
    }

    /// `Object::AttachToObjectNode` (0x0054D860): the dependency on the same node of the same target is kept (0x0054D950), and
    /// the model's emitters keep their motion frames (0x0054DA2C skips `UpdateMotionFrames`).
    #[test]
    fn attach_to_object_node_0x0054d860_keeps_the_dependency_on_the_same_node() {
        let mut world = World::new();
        let model = world.spawn_empty().id();
        let node = world.spawn_empty().id();
        let parent = world.spawn_empty().id();
        let mut active = HashMap::default();
        assert_eq!(
            attach_to_object_node(&mut active, model, node, Some(parent), None).0,
            Attachment::Made
        );
        let (kept, _) = attach_to_object_node(&mut active, model, node, Some(node), None);
        assert_eq!(kept, Attachment::Kept);
        assert!(!kept.resets_motion_frames());
        assert_eq!(
            active.get(&model),
            Some(&(Some(parent), node)),
            "the parent it had before the link stays the one Unlink puts back"
        );
    }

    /// `Object::AttachToObjectNode` (0x0054D860): a dependency on another node of the target is detached and deleted
    /// (0x0054D928..0x0054D94C) and a new one made on the node asked for, whose emitters' motion frames are reset (0x0054DA2C).
    #[test]
    fn attach_to_object_node_0x0054d860_moves_the_model_to_another_node() {
        let mut world = World::new();
        let model = world.spawn_empty().id();
        let first = world.spawn_empty().id();
        let second = world.spawn_empty().id();
        let parent = world.spawn_empty().id();
        let mut active = HashMap::default();
        attach_to_object_node(&mut active, model, first, Some(parent), None);
        let (moved, _) = attach_to_object_node(&mut active, model, second, Some(first), None);
        assert_eq!(moved, Attachment::Moved);
        assert!(moved.resets_motion_frames());
        assert_eq!(
            active.get(&model),
            Some(&(Some(parent), second)),
            "one dependency, on the new node; the old one is gone"
        );
        assert_eq!(active.len(), 1);
    }

    /// `Object::AttachToObjectNode` (0x0054D860) with no dependency: a new one is made (0x0054D973..0x0054D9CB) and the attach
    /// succeeds (0x0054DAA4: true), its emitters' motion frames reset (`UpdateMotionFrames(1)`, 0x0054DA2C).
    #[test]
    fn attach_to_object_node_0x0054d860_makes_a_dependency_where_there_is_none() {
        let mut world = World::new();
        let model = world.spawn_empty().id();
        let node = world.spawn_empty().id();
        let mut active = HashMap::default();
        let (made, _) = attach_to_object_node(&mut active, model, node, None, None);
        assert_eq!(made, Attachment::Made);
        assert!(made.resets_motion_frames());
        assert_eq!(active.get(&model), Some(&(None, node)));
    }

    /// `Object::AttachToObjectNode` (0x0054D860): the offset translation and rotation given (`SetOffsetTranslation` 0x00542EA0,
    /// `SetOffsetRotation` 0x00542ED0) are written to the dependency, new or kept (0x0054D9CD..0x0054DA18): the model's place on
    /// its node.
    #[test]
    fn attach_to_object_node_0x0054d860_places_the_model_by_its_offset() {
        let mut world = World::new();
        let model = world.spawn_empty().id();
        let node = world.spawn_empty().id();
        let offset = (Vec3::new(1.0, 2.0, 3.0), Quat::from_rotation_z(0.5));
        let other = (Vec3::new(-4.0, 0.5, 2.0), Quat::from_rotation_x(1.25));
        let mut active = HashMap::default();
        assert_eq!(
            attach_to_object_node(&mut active, model, node, None, Some(offset)),
            (Attachment::Made, Some(offset)),
            "a new dependency takes the offset given"
        );
        assert_eq!(
            attach_to_object_node(&mut active, model, node, None, Some(other)),
            (Attachment::Kept, Some(other)),
            "a kept dependency takes the offset given, in place of the one it had"
        );
    }

    /// `Object::AttachToObjectNode` (0x0054D860): given no offset (0x0054D9D3 and 0x0054D9F4 skip the setters), a new dependency
    /// has its constructor's (0x00542DD0: no translation, no turn), the model on its node, whether it is the first or one
    /// moved to another node of the target, and whatever offset the dropped one had.
    #[test]
    fn attach_to_object_node_0x0054d860_a_new_attachment_given_no_offset_sits_on_its_node() {
        let mut world = World::new();
        let model = world.spawn_empty().id();
        let first = world.spawn_empty().id();
        let second = world.spawn_empty().id();
        let on_the_node = Some((Vec3::ZERO, Quat::IDENTITY));
        let mut active = HashMap::default();
        assert_eq!(
            attach_to_object_node(&mut active, model, first, None, None),
            (Attachment::Made, on_the_node)
        );
        let offset = (Vec3::new(1.0, 2.0, 3.0), Quat::from_rotation_z(0.5));
        attach_to_object_node(&mut active, model, first, None, Some(offset));
        assert_eq!(
            attach_to_object_node(&mut active, model, second, Some(first), None),
            (Attachment::Moved, on_the_node),
            "the dependency moved to another node is new: the old one's offset went with it"
        );
    }

    /// `Object::AttachToObjectNode` (0x0054D860): a kept dependency (0x0054D950) given no offset keeps the one it had: the
    /// setters are skipped on null (0x0054D9D3, 0x0054D9F4), so nothing is written to the model's place on its node.
    #[test]
    fn attach_to_object_node_0x0054d860_a_kept_attachment_given_no_offset_keeps_its_offset() {
        let mut world = World::new();
        let model = world.spawn_empty().id();
        let node = world.spawn_empty().id();
        let offset = (Vec3::new(1.0, 2.0, 3.0), Quat::from_rotation_z(0.5));
        let mut active = HashMap::default();
        attach_to_object_node(&mut active, model, node, None, Some(offset));
        assert_eq!(
            attach_to_object_node(&mut active, model, node, Some(node), None),
            (Attachment::Kept, None),
            "no offset is written: the one it had stays"
        );
    }

    /// `Object::AttachToObjectNode` (0x0054D860): the emitters' motion frames are reset (`UpdateMotionFrames(1)`,
    /// 0x0054DA33..0x0054DA86) after a first attachment and after one moved to another node, and not after a kept one (the
    /// flag set at 0x0054D958, tested at 0x0054DA2C), with or without an offset.
    #[test]
    fn attach_to_object_node_0x0054d860_resets_motion_frames_only_for_a_new_attachment() {
        let mut world = World::new();
        let model = world.spawn_empty().id();
        let first = world.spawn_empty().id();
        let second = world.spawn_empty().id();
        let offset = (Vec3::new(1.0, 2.0, 3.0), Quat::from_rotation_z(0.5));
        let mut active = HashMap::default();
        let mut resets = |node, offset| {
            attach_to_object_node(&mut active, model, node, None, offset)
                .0
                .resets_motion_frames()
        };
        assert!(resets(first, None), "the first attachment");
        assert!(!resets(first, None), "the same node: kept");
        assert!(!resets(first, Some(offset)), "the same node with an offset: kept");
        assert!(resets(second, Some(offset)), "another node: new");
        assert!(!resets(second, None), "kept again");
    }
}
