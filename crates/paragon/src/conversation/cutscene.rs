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
//!   and stop in [prev, t] is stepped through in turn (0x007DD4C0): so an action that has stopped
//!   was last updated at its stop, and an instant one (a camera cut, a line) holds from its start
//!   until the next of its kind. Each actor carries its state from step to step (`Playing::step_to`, `step_times`,
//!   core's `cutscene::step::advance`): at each of those times its live actions run by category, in file order within it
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
//!   go each creature is left at its FinalPos and FinalOri on the stage, flattened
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
//!   interactive shimmer (`CCObject::AddInteractiveEffect` 0x0069B900 adds it, innate), whose visual each age of its holder
//!   makes again once the mode is neither (`AgeEffect` 0x007A0B10, core's `age_type_2_visuals`).
//!
//! - A clip's events are its sounds alone, and only a mapped creature's: each update of a live animation action sets its
//!   clips' times, firing the events they passed, and dispatches the sounds among them to the creature (0x007DB400 into
//!   0x007CE560; [`hear_clips`]). A figure's, and every other kind of event, are dropped with the frame's list.
//!
//! Not yet: effects' models (fxm_, fxa_: #28).
//!
//! The screen over a script's cutscene is the Conversation scene (conversation.gfx: its two bars and its NPC line, which
//! observes `Cutscene.SubtitleText`), not the Cutscene scene (0x05, cutscene.gfx): GameModeCutscene's enter shows scene 4
//! (the GUI's slot 0x88, 0x00610860) and its leave closes it (slot 0x8C, 0x00610870, `CloseScene(4)`); seen in play. gui.rs plays it in
//! modes 4 and 5; without that movie, bars and a text of Paragon's own stand in for it here.

use crate::creature::anim::Layers;
use crate::creature::clipset::ClipSet;
use crate::scripting::{ScriptCache, ScriptObject, ScriptWorld};
use crate::vector::{ToCore, ToGlam};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use daolib_sys::{ConversationLine, Cutscene, CutsceneAction, CutsceneActor};
use paragon_core::animation::clip_set::Sampling;
use paragon_core::conversation::participants::{
    Participants, Released as LetGo, admit, bind_object, erase, let_go, release_effects,
};

use paragon_core::conversation::cutscene::player::{
    Attachment, Started, action_link_to_actor_unlink, attach_to_object_node, link_node,
};
use paragon_core::conversation::cutscene::{
    self as rules, ActionKind, DEFAULT_FPS, DEFAULT_HEIGHT, release_rows, step,
};
use paragon_core::math::Quat as CoreQuat;
/// The field of view of a camera with no CameraFOV, in degrees (a conversation's camera's, 0x0068D74E).
const DEFAULT_FOV: f32 = 40.0;
/// The action types played here.
const ANIMATION: u8 = ActionKind::PlayAnimation as u8;
#[cfg(test)]
const ACTIVE_CAMERA: u8 = ActionKind::MakeActiveCamera as u8;
const POSITION: u8 = ActionKind::MoveSpline as u8;
const ORIENTATION: u8 = ActionKind::Rotate as u8;
const SPEAK_LINE: u8 = ActionKind::SpeakLine as u8;
/// ActionAnimateFace (vtable 0xB232E0, constructor 0x007DD1B0, update 0x007CE9A0): the face animation of a line on the
/// actor, "<Text strref>_m" (0x007DD298-0x007DD2BE), begun once at its start and run to its own end: its stop is set to
/// 1e10 (0x007DD35F). Its head move (field 5564, CutsceneActionSpeakLineFaHeadMove) is the face player's level, 0 or 1
/// (0x007CEA24..0x007CEA38; DAOLib 69d990e): the face never loops and seeks with the cut.
const ANIMATE_FACE: u8 = ActionKind::AnimateFace as u8;
const JUMP_TO_PLACE: u8 = ActionKind::JumpToPlace as u8;
#[cfg(test)]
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
#[cfg(test)]
const AUTO_ADJUST_HEIGHT: u8 = ActionKind::AutoAdjustHeight as u8;
/// ActionChangeVisibility (update 0x007D44C0, Reset 0x007D44D0): every live update `Actor::SetVisible(visible)` (0x007D4220),
/// field 5680 (core's `visible`); nothing restores it until the action is reset or the cut let go.
const CHANGE_VISIBILITY: u8 = ActionKind::ChangeVisibility as u8;
/// ActionDrawWeapon (update 0x007D1210, Reset 0x007D1260): slot 3 (the main hand) and slot 4 (the off hand) each attached to its
/// drawn node (WearR/WearL when sheathed) by the base item's column (table 6), every live update; fields 5730 and 5731.
#[cfg(test)]
const DRAW_WEAPON: u8 = ActionKind::DrawWeapon as u8;
/// ActionShake (`ASHK`, constructor 0x007DA990, update 0x007D0ED0), ActionSnapToWalkmesh (update 0x007CCD50), ActionSetGore (update
/// 0x007CFCA0) and ActionSetFog (update 0x007CE6F0). LinkToActor (27, 0x007D3CF0) is [`drive_links`]; TogglePhysics (36,
/// 0x007CFC90) is [`drive_cloth_physics`].
/// ActionLinkToActor (`ALNK`, update 0x007D3CF0, Unlink 0x007D1150, Reset 0x007D35F0): the actor's model on another actor's node.
const LINK_TO_ACTOR: u8 = ActionKind::LinkToActor as u8;
#[cfg(test)]
const SHAKE: u8 = ActionKind::Shake as u8;
const SET_GORE: u8 = ActionKind::SetGore as u8;
#[cfg(test)]
const SET_FOG: u8 = ActionKind::SetFog as u8;
/// ActionOrientationFollowsCurve (update 0x007CFD60): the actor turned to the heading of the velocity its position track
/// (MoveSpline, 0x007D32F0) last stored, FromYawPitchRoll(ToAngle(v), 0, 0) kept as its base orientation in the stage
/// (SetOrientationInStage, storeBase 1; DAOLib dev/CUTSCENES.md, "The curve's slope").
#[cfg(test)]
const ORIENTATION_FOLLOWS_CURVE: u8 = ActionKind::OrientationFollowsCurve as u8;
/// An animation action `ApplyFollowerAniHack` took off its actor's list (0x004A62E0 at 0x007E35E6), kept in its place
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
                    drive_cloth_physics,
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
    /// (`ActionSound::ActionSound` 0x007DA670 calls `AttachInstance` at 0x007DA7C1); it starts at the event's beginning
    /// (`ActionSound::Update` 0x007D3100 sets a position only in the player's state 5, never entered).
    Play { path: String, actor: usize },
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
    pub clock: paragon_core::conversation::cutscene::Clock,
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
    henchmen: rules::player::Henchmen,
    /// What LoadCutscene's pairs left on each actor as the cut loaded ([`rules::player::bind_object_id_to_actor_by_tag`]),
    /// by the actor's place in the cut; empty for a line's cut, which has no pairs.
    paired: Vec<rules::player::Paired>,
    /// The camera as of t: where, turned how (the game's frame), and its field of view in degrees
    /// as the cut gives it.
    pub(crate) camera: Option<(Vec3, Quat, f32)>,
    /// The cut's load has been given to the renderer's state (its shadow range and level frame effects; [`drive_render_state`]).
    render_loaded: bool,
    /// The AFBE actions live at t, their parameters sampled (0x007D4500): every one its own instance of its effect.
    frame_effects: Vec<paragon_core::rendering::frame_effects::lists::CutEffect>,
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
    /// The SetFog action (actor, action) whose fog that is, as the step keeps it.
    fog_action: Option<(usize, usize)>,
    /// The cut as the step reads it ([`plain_actors`]); none until the first step and after its actions are changed.
    plain: Option<Vec<step::Actor>>,
    /// The movies (APBM) and spoken lines (ASLN) started, by actor and action, and those started since the
    /// host took them: a movie's request, a line's voice bank and string reference.
    started: std::collections::HashSet<(usize, usize)>,
    movie_requests: Vec<crate::ui::video::Request>,
    /// What the movie actions' Stop (`ActionPlayMovie::Stop` 0x007CE880, [`rules::action_play_movie_stop`]) asked of the
    /// sounds since the host looked, one for each Stop run: with any here the host stops its movie player and hands them on.
    movie_stops: Vec<paragon_core::gui::sound::SoundRequest>,
    /// The engine's own sound events the actions played since the host looked (the movie's OnMovie ducking, 0x007CE7F3).
    engine_sounds: Vec<&'static str>,
    /// Each line asked for: its bank, its text, its speaker and the actor that speaks it.
    voice_requests: Vec<(String, u32, Option<u32>, usize)>,
    /// A line cut of a line with no voice in game: its spoken lines are not heard (the line's NoVOIngame; each action's own, read in 0x007DC0D0 at 0x007DC2A7,
    /// is `Action::no_vo_in_game`, honoured when the voice is asked for).
    no_voice: bool,
    /// The player's +0x1B4 byte, as a script cutscene's skip with no marker left sets it (0x00691E32,
    /// [`rules::handle_message_skip_cutscene_message`]): as the cut is let go its sounds stop and its faces' fades are
    /// cancelled ([`Playing::shows_continue`]).
    stop_on_release: bool,
    /// The player's skipped byte (+0x119), clear at its start (`CutscenePlayer::Start` 0x007CD0D0) and set by its `Skip`
    /// where the time shown has reached the run time ([`rules::skip`]): as the cut is let go a face still playing keeps its
    /// voice where it is set (`~ActionAnimateFace` 0x007D98D0).
    skipped: bool,
    /// The player's state 7 (+0x94) as its own movie sets it (`CutscenePlayer::Update` 0x007E4243,
    /// [`rules::update_cut_movie`]): no update steps it again. The clock's end (+0x18) is not set by it.
    ending: bool,
    /// The line (a string reference) whose voice was found and started last.
    voiced: Option<u32>,
    /// That voice seen sounding (its `Speaking` entity, spawned the frame after the request), and the line whose voice
    /// has ended.
    voice_heard: bool,
    voice_ended: Option<u32>,
    /// The sound actions (ACSP) started since the host took them: the event's path and its actor's index, whose sound
    /// emitter the instance is attached to.
    sound_requests: Vec<(String, usize)>,
    /// The face actions (actor, action) whose first run fell in this frame's runs and that have not yet begun
    /// (`ActionAnimateFace::Update` 0x007CE9A0's first-run window); the drive begins the latest of each actor.
    face_requests: Vec<(usize, usize)>,
    /// The party leader's height less 1.75 (slot 0x1B0 with 0, read at 0x007DD14B), for AutoAdjustHeight; 0 with no leader.
    auto_lift: Option<f32>,
}

/// The map 0x00C38E10 (core's [`AniHacks::load`]) from the install's table 289 and the list tables its rows name.
fn ani_hacks(install: &daolib_sys::Index) -> AniHacks {
    const TABLE: i32 = paragon_core::conversation::cutscene::FOLLOWER_ANI_HACK_TABLE;
    let cell = |row: i32, column: &str| {
        install
            .worksheet_cell(TABLE, row, column)
            .ok()
            .and_then(|c| c.text().map(str::to_owned))
    };
    let rows = install
        .worksheet_rows(TABLE)
        .unwrap_or_default()
        .into_iter()
        .map(|row| paragon_core::conversation::cutscene::AniHackRow {
            tag: cell(row, "Tag"),
            allowed_list: cell(row, "AllowedList"),
            idle: cell(row, "IdleAnimation"),
        });
    AniHacks::load(rows, |list| {
        let file = format!("{list}.gda");
        install
            .table_rows(&file)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|id| {
                install
                    .table_cell(&file, id, "Animation")
                    .ok()
                    .and_then(|c| c.text().map(str::to_owned))
            })
            .collect()
    })
}

use paragon_core::conversation::cutscene::apply_follower_ani_hack;
use paragon_core::conversation::cutscene::{AniHacks, letterbox};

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
    bound_place: Option<(paragon_core::math::Vec3, f32)>,
    /// What the step keeps of it (core's `cutscene::step`): its place and turn, the marks its actions leave.
    state: step::ActorState,
    /// Its model taken out of the scene by `Actor::SetVisible` (0x007D4220), whose creature's effects were taken off with it
    /// ([`set_visible`]).
    out_of_scene: bool,
    /// Its height (GetHeight 0x007CE5E0 of GetAppearanceRecord 0x007CE5A0): its creature's or its own figure's appearance's,
    /// once it is prepared; [`DEFAULT_HEIGHT`] with none.
    height: Option<f32>,
    /// Its animations' clips by action, and its pose clip, each with its length and whether it
    /// is an overlay (additive, or of an overlay tree: mh_o.eyelids), which the pose's share leaves
    /// out.
    clips: HashMap<usize, Clip>,
    pose: Option<Clip>,
    /// The entering clip (`pose_<previous>`, +0x494) and the transition clip (`transition_<previous>_<pose>`, +0x4B0) where its
    /// bind names them ([`paragon_core::conversation::cutscene::PoseTimer`]) and the cut's tree has them.
    entering: Option<Clip>,
    transition: Option<Clip>,
    /// Its creature's participant record as its bind found it (`UpdatePoseTransition` 0x007CE490 reads it before it writes it),
    /// for a follower `ApplyFollowerAniHack` strips once its tree is known ([`prepare`]): the bind is made again from it.
    record_found: Option<paragon_core::conversation::cutscene::PoseRecord>,
    /// Its bind's pose transition made (`UpdatePoseTransition` runs once, at the end of `Actor::Bind`).
    pose_bound: bool,
    /// The sound events of its clips by node, read for an actor that drives an area's creature, whose clips' sounds the cut
    /// dispatches ([`hear_clips`]).
    sounds: HashMap<AnimationNodeIndex, crate::audio::creature_sound::ClipSounds>,
    /// Each clip's time as the last update set it, by node: where its next update's events are swept from. A clip not set
    /// last update has none, for a clip is added at its time with no events fired (`ActionPlayAnimation::Update` 0x007DB400
    /// calls `AddAnimation` 0x007CDF30, which seeks nothing; only a later update's `SetAnimationTime` 0x007CE1B0 fires them).
    heard: HashMap<AnimationNodeIndex, f32>,
    /// Each clip's name as the cut stops it, by node: the animation tree node its action names, or the pose's (the follower's
    /// idle that 0x007D6140 plays, or `pose_<n>`). `RemoveAnimation` (0x007CE290) hands that name to the creature's
    /// `AnimBase::StopAnimation`
    /// (0x00A606B0) when the cut drops the clip ([`stop_clip`]).
    stop_names: HashMap<AnimationNodeIndex, String>,
    prepared: bool,
    /// Whether its clips were added to a graph (and the actor marked `CutPrepared`).
    on_graph: bool,
    /// Its creature's current animation row as the cut took it over: the AnimBase's current one, which a release applies again
    /// (`ReapplyCurrentAnimation` 0x00A5FDA0). The cut's own animation actions leave that row as it was: no function of the
    /// cutscene player calls `AnimBase::SetCurrentAnimation` (0x00A5FCC0, whose callers are 0x00695932, 0x00699045, AnimBase's
    /// own and the movement controller's).
    row_before: Option<i32>,
}

impl std::ops::Deref for Acted {
    type Target = step::ActorState;
    fn deref(&self) -> &step::ActorState {
        &self.state
    }
}

impl std::ops::DerefMut for Acted {
    fn deref_mut(&mut self) -> &mut step::ActorState {
        &mut self.state
    }
}

/// A clip on an actor's graph: its node, its length, and the sampler's list its flags put it in.
#[derive(Clone, Copy)]
struct Clip {
    node: AnimationNodeIndex,
    length: f32,
    sampling: Sampling,
}

impl Clip {
    /// Whether it is an overlay, whose weight the pose's share leaves out: a clip flagged override or additive
    /// (`ActionPlayAnimation::ActionPlayAnimation` 0x007DAD20 asks `AnimationManager::IsOverride`, slot 19, then `IsAdditive`,
    /// slot 18, and keeps either as the action's +0x50; `ActionPlayAnimation::Update` 0x007DB400 adds the action's weight to
    /// the actor's sum, +0x4E4, only where +0x50 is clear).
    fn overlay(&self) -> bool {
        self.sampling != Sampling::Normal
    }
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
    /// The model level its actor's bind forced on it (core's `model_node::force_model_level`), which `model_lod::show_lod`
    /// draws; none for a bare model, which has no levels.
    pub level: Option<usize>,
    /// The scale its actor's bind gives its model (core's `cutscene::player::bind_model_scale`); none leaves it as drawn.
    pub scale: Option<f32>,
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

/// The times a step advances through (`CutscenePlayer::CollectStepTimes` 0x007DA0F0, `paragon_core::conversation::cutscene::step_times`):
/// every action's start and stop in [before, t], ascending, once each, and t where none is within 1e-4 below it. `before` is the
/// time less the step's seconds (`rules::step_window_start`): the cut's first step is by none, so its window is its time alone.
/// Each follower pose's end is among them (`Actor::CollectStepTimes` 0x007D8B00 adds +0x4D8 + +0x4D0 at 0x007D8D0B, once per
/// action the actor has, so only an actor with one): the transition's start as the bind left it plus the transition clip's
/// length once the actor's update has taken it ([`rules::PoseTimer`]), `acted` being the actors as played, in the cut's order.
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
        let end = rules::follower_pose_end(actor.pose.is_some(), acted.state.pose.length, acted.state.pose.start);
        end.filter(|_| !actor.actions.is_empty())
    });
    rules::step_times(intervals, pose_ends, &substeps, before, t)
}

/// The cut as the step reads it (core's `cutscene::step`): each actor's origin, pose and actions with the fields their
/// updates use, made from the file's where the cut is loaded and again where its actions are changed.
fn plain_actors(cut: &Cutscene) -> Vec<step::Actor> {
    let vertices = |curve: &daolib_sys::CutsceneCurve| {
        curve
            .vertices
            .iter()
            .map(|v| rules::Vertex {
                time: v.time,
                value: v.value,
                transition: v.transition,
                control1: v.control1,
                control2: v.control2,
            })
            .collect()
    };
    cut.actors
        .iter()
        .map(|actor| step::Actor {
            id: actor.id,
            origin_position: paragon_core::math::Vec3::from_array(actor.origin_position),
            origin_orientation: CoreQuat::from_array(actor.origin_orientation).normalize(),
            pose: actor.pose,
            previous_pose: actor.previous_pose,
            camera_target: actor.camera_target,
            actions: actor
                .actions
                .iter()
                .map(|x| step::Action {
                    kind_type: x.kind_type,
                    category: x.category,
                    start: x.start,
                    stop: x.stop,
                    curves: x.curves.iter().map(vertices).collect(),
                    tag: x.tag.clone(),
                    look_at: x.look_at.clone(),
                    text: x.text,
                    visible: x.visible,
                    draw_main: x.draw_main,
                    draw_off: x.draw_off,
                    actor: x.actor,
                    node: x.node,
                    realign_start: x.realign_start,
                    realign_continue: x.realign_continue,
                    shake_type: x.shake_type,
                    link_is_target_crust: x.link_is_target_crust,
                    link_use_offset: x.link_use_offset,
                    cloth_physics: x.cloth_physics,
                    gore: x.gore,
                    fog: x.fog.is_some_and(|f| f.enabled),
                    play_gad: x.play_gad,
                    blend_gad: x.blend_gad,
                    extend_gad: x.extend_gad,
                    apply_future_gads: x.apply_future_gads,
                })
                .collect(),
        })
        .collect()
}

/// The host's answers to the step (core's `cutscene::step::Host`): the file's own samplers through the shim, the stage
/// file and the physics ground.
struct StepHost<'a> {
    name: &'a str,
    cut: &'a Cutscene,
    stage: (Vec3, Quat),
    stage_file: Option<&'a daolib_sys::Stage>,
    henchman: Option<usize>,
    heights: &'a [f32],
    /// The actors in the player's list order ([`Playing::step_order`]).
    order: &'a [usize],
    ground: Option<crate::movement::ground::Ground>,
    /// Each actor's animation actions whose clip is an overlay.
    overlays: &'a [std::collections::HashSet<usize>],
}

impl step::Host for StepHost<'_> {
    fn value(&self, actor: usize, action: usize, curve: usize, time: f32) -> f32 {
        sample(&self.cut.actors[actor].actions[action], curve, time)
    }

    fn travel_at(
        &self,
        actor: usize,
        action: usize,
        time: f32,
    ) -> (Option<paragon_core::math::Vec3>, Option<CoreQuat>) {
        let (position, orientation) = self.cut.actors[actor].actions[action].travel_at(time);
        (
            position.map(paragon_core::math::Vec3::from_array),
            orientation.map(CoreQuat::from_array),
        )
    }

    fn travel_last_keys(&self, actor: usize, action: usize) -> (Option<paragon_core::math::Vec3>, Option<CoreQuat>) {
        // The lists are flat, (time, x, y, z) and (time, x, y, z, w) a key: the last key's floats after its time.
        let x = &self.cut.actors[actor].actions[action];
        let position = x.gad_positions.rchunks_exact(4).next();
        let orientation = x.gad_orientations.rchunks_exact(5).next();
        (
            position.map(|k| paragon_core::math::Vec3::new(k[1], k[2], k[3])),
            orientation.map(|k| CoreQuat::from_xyzw(k[1], k[2], k[3], k[4])),
        )
    }

    fn shake_tables(&self, actor: usize, action: usize) -> Vec<Vec<f32>> {
        crate::conversation::shake::tables(&self.cut.actors[actor].actions[action])
    }

    fn trace_ground_height(&self, place: paragon_core::math::Vec3, range: f32) -> Option<f32> {
        self.ground
            .as_ref()
            .and_then(|ground| ground.trace_ground_height(place.to_array(), range))
    }

    fn has_stage_file(&self) -> bool {
        self.stage_file.is_some()
    }

    fn stage_place(&self, tag: &str) -> Option<(paragon_core::math::Vec3, CoreQuat)> {
        let place = self.stage_file?.place(tag)?;
        Some((
            paragon_core::math::Vec3::from_array(place.position),
            CoreQuat::from_array(place.orientation),
        ))
    }

    /// A stage camera (0x007DF2F0): the .stg's camera `camera_tag` names, placed by the stage's transform, its field of
    /// view through the cut's divide by the aspect, as a camera track's; never aimed at its LookingAt, only lifted or
    /// pitched by it (`StageView::look_at`).
    fn stage_camera(&self, actor: usize, action: usize) -> Option<step::JumpPose> {
        let x = &self.cut.actors[actor].actions[action];
        let tag = self.stage_file.map(|f| camera_tag(x, f, self.cut, self.henchman));
        let found = self.stage_file.zip(tag.as_deref()).and_then(|(f, t)| f.camera(t));
        let Some(camera) = found else {
            debug!("cut {}: no stage camera for {} ({:?})", self.name, x.tag, tag);
            return None;
        };
        let (s, q) = self.stage;
        let view = StageView {
            stage: self.stage,
            file: self.stage_file,
            cut: self.cut,
            order: self.order,
            heights: self.heights,
            ground: self.ground.as_ref(),
        };
        let (position, orientation) = view.place_stage_camera(
            camera,
            x.start,
            s + q * Vec3::from_array(camera.position),
            q * quat(camera.orientation),
        );
        debug!("cut {}: stage camera {} (placed at {position})", self.name, camera.tag);
        Some(step::JumpPose {
            position: position.core(),
            orientation: orientation.core(),
            fov: Some(camera.fov),
        })
    }

    fn clip_is_overlay(&self, actor: usize, action: usize) -> bool {
        self.overlays[actor].contains(&action)
    }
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

impl Playing {
    /// Where an actor's sound emitter is (the game's coordinates; `Actor::SetModelPlace` 0x007CF450, core's
    /// `player::emitter_position`): the origin for no such actor.
    pub fn emitter_position(&self, actor: usize) -> Vec3 {
        let Some(acted) = self.actors.get(actor) else {
            return Vec3::ZERO;
        };
        rules::player::emitter_position(acted.position, acted.object.is_some(), acted.height).glam()
    }

    /// Whether a speak-line action of this cut has a voice to ask for.
    fn has_voice_action(&self) -> bool {
        !self.no_voice
            && self.cut.actors.iter().flat_map(|a| &a.actions).any(|x| {
                x.kind_type == SPEAK_LINE && rules::action_speak_line_voice(x.text, &x.vo_bank, x.no_vo_in_game)
            })
    }

    /// The line whose subtitle shows: the one spoken last, unless its voice is over (0x006920B0 clears the text then).
    fn subtitle_shown(&self) -> Option<u32> {
        self.subtitle.filter(|s| self.voice_ended != Some(*s))
    }

    fn new(name: String, mut cut: Cutscene, stage: (Vec3, Quat), line: Option<LineKey>) -> Self {
        // `CutscenePlayer::AddActor` (0x007E0D20): an actor of id -1 is dropped at once.
        cut.actors.retain(|a| rules::actor_kept(a.id as i32));
        // An actor's list holds only what `CreateAction` (0x007DDAA0) makes (core's `keep_created_actions`); the henchman list
        // is taken so as it is added (core's `apply_henchman_actions`).
        for actor in &mut cut.actors {
            rules::keep_created_actions(&mut actor.actions, |x| x.kind_type);
        }
        // Each action as `CreateAction` (0x007DDAA0) makes it: a spoken line's stop is its constructor's (0x007DC0D0).
        for x in cut
            .actors
            .iter_mut()
            .flat_map(|a| &mut a.actions)
            .chain(&mut cut.henchman_actions)
        {
            x.stop = rules::action_speak_line(x.kind_type, x.stop);
        }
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
        // The pose machinery as the constructor reads it (`EC::Cutscene::Actor::Actor` 0x007DFC60).
        let actors = cut
            .actors
            .iter()
            .map(|a| Acted {
                state: step::ActorState {
                    pose: rules::PoseTimer::constructed(a.pose, a.previous_pose, a.transition_delay, a.pose_speed),
                    ..Default::default()
                },
                ..Default::default()
            })
            .collect();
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
            fog_action: None,
            plain: None,
            name,
            clock: paragon_core::conversation::cutscene::Clock::new(fps, cut.run_time),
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
            henchmen: Default::default(),
            paired: Vec::new(),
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
            movie_stops: Vec::new(),
            engine_sounds: Vec::new(),
            voice_requests: Vec::new(),
            no_voice: false,
            stop_on_release: false,
            skipped: false,
            ending: false,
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

    /// The player's LOD position as of the time shown (SampleLodPosition 0x007D2CF0, core's `player::sample_lod_position`;
    /// +0x570 has it a second on, for the streaming Paragon doesn't do): the file's three curves and its origin, the stage's
    /// place where it hasn't three.
    pub fn lod_position(&self) -> Vec3 {
        let t = self.clock.t;
        let curves: Vec<f32> = self.cut.lod_curves.iter().map(|c| c.value_at(t)).collect();
        let origin = paragon_core::math::Vec3::from_array(self.cut.lod_origin_position);
        // A file with no orientation reads as zeros: the identity.
        let turn = if self.cut.lod_origin_orientation == [0.0; 4] {
            Quat::IDENTITY
        } else {
            quat(self.cut.lod_origin_orientation)
        };
        let stage = (self.stage.0.core(), self.stage.1.core());
        rules::player::sample_lod_position(stage, (origin, turn.core()), &curves).glam()
    }

    /// The movies, spoken lines, sounds and faces whose start the time shown has reached, once each (core's
    /// `player::starts`, which has the rules), asked of the host's players here: a movie by its name, ".bik" appended to one
    /// with no "." (0x007DCF20), with its ducking event; a sound by its event's path, from its beginning; a line's voice by its
    /// bank and string reference, for the actor's bound creature, whose face moves with the line (face.rs).
    ///
    /// A sound lives with its action, to the cut's end, where the destructor (0x007D91A0) lets it play out (0x005BAF30, the
    /// project pinned until it ends) unless the player's +0x1B4 byte is set (0x007D9209), the "(Continue.)" flag
    /// [`Playing::shows_continue`] reads, which stops it ([`CutsceneSound::Release`]). A script cutscene's skip to its end sets
    /// that byte (0x00691E32), so its sounds stop as it is let go. Its curves on the event's parameters ((value + 100) / 100, clamped to the range,
    /// 0x007D31E8) are not ported: the mixer sets an event's parameters only as it starts. `play_all` is the step's
    /// (`Step`'s `playAll`): clear, a seek's step or the cut's first, no sound starts (core's `player::starts`).
    fn start_actions(&mut self, play_all: bool, before: f32) {
        let t = self.clock.t;
        let times = step_times(&self.cut, &self.actors, false, before, t);
        if self.plain.is_none() {
            self.plain = Some(plain_actors(&self.cut));
        }
        let plain = self.plain.as_deref().unwrap_or_default();
        let line = self.line.is_some();
        self.face_requests.clear();
        for start in rules::player::starts(plain, &times, before, t, line, play_all, &mut self.started) {
            match start {
                Started::Face(a, n) => self.face_requests.push((a, n)),
                Started::Movie(a, n) => {
                    let x = &self.cut.actors[a].actions[n];
                    if !x.movie.is_empty() {
                        self.movie_requests.push(crate::ui::video::Request {
                            name: rules::action_play_movie(&x.movie),
                            origin: crate::ui::video::Origin::Cutscene,
                        });
                    }
                    // `ForScript_PlaySound("audio_categories/ducking/OnMovie", 0, 0, 0)` (CALL 0x007CE7F3).
                    self.engine_sounds.push(ON_MOVIE_DUCKING);
                }
                // Its own Stop at its length (slot +0xC, CALL at 0x007CE867).
                Started::MovieStopped(a, n) => {
                    rules::action_play_movie_stop(&mut self.movie_stops, &mut self.started, (a, n));
                }
                Started::Sound(a, n) => {
                    let x = &self.cut.actors[a].actions[n];
                    if !x.sound.is_empty() {
                        self.sound_requests.push((x.sound.clone(), a));
                    }
                }
                Started::Line(a, n) => {
                    let x = &self.cut.actors[a].actions[n];
                    // The line's first run hands its text to the cutscene's GUI (SetSubtitle, CALL 0x007CFA94).
                    self.subtitle = rules::action_speak_line_update(x.text);
                    // Set anew, the text stands whatever was cleared before it (0x006920B0 only empties the GUI's text).
                    self.voice_ended = None;
                    // An action with CutsceneActionSpeakLineNoVOIngame (5565, read into the action at 0x007DC2A7) skips the
                    // project load, the event and the face.
                    if rules::action_speak_line_voice(x.text, &x.vo_bank, x.no_vo_in_game) {
                        self.voice_requests
                            .push((x.vo_bank.clone(), x.text, self.actors[a].object, a));
                    }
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

    /// The look steps a head tracking of the actor the entity draws took since last asked (`LookAt::Apply` CALL 0x007D0E9A in
    /// `ActionHeadtracking::Update` 0x007D0D00, core's `ActorState::head_steps`), in order: the seconds each is applied for.
    pub fn take_head_steps(&mut self, entity: Entity) -> Vec<f32> {
        self.actors
            .iter_mut()
            .find(|a| a.entity == Some(entity))
            .map(|a| std::mem::take(&mut a.state.head_steps))
            .unwrap_or_default()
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
                // `Vector3::ToAngle` (0x004EE570) of the actor's forward, the game's degrees.
                let yaw = acted
                    .orientation
                    .map(|q| q.rotate(paragon_core::math::Vec3::Y).to_angle());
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
                .position(|a| a.position.glam() == Some(eye))
                .map(|i| self.cut.actors[i].name.clone())
        });
        (places, camera)
    }

    /// A line cut's length for the line's timer (ShowLine 0x0068E250, 0x0068E5BE-0x0068E5FF): its run time, or 1.0 where it
    /// waits on its voice (PlayUntilVo) and the line is NoVOIngame (core's `staging::cut_line_length`).
    fn line_length(&self) -> f32 {
        paragon_core::game_modes::staging::cut_line_length(self.cut.run_time, self.cut.play_until_vo, self.no_voice)
    }

    /// Whether the offer shows "(Continue.)" for an empty reply (+0x1B4, which OfferReplies sets to the line's NoVOIngame and
    /// ShowResponses clears for a cut that does not wait on its voice; a script cutscene's skip to its end sets it, 0x00691E32).
    fn shows_continue(&self) -> bool {
        self.stop_on_release || rules::player::shows_continue(self.no_voice, self.cut.play_until_vo)
    }

    /// `GameModeCutscene::HandleMessage_SkipCutsceneMessage` (0x00691D60) given to the cut's player (core's
    /// [`rules::handle_message_skip_cutscene_message`]): seek to the next skip marker, or with none left set +0x1B4 and end.
    fn skip_cutscene(&mut self) -> bool {
        let sought =
            rules::handle_message_skip_cutscene_message(&mut self.clock, &self.markers, &mut self.stop_on_release);
        if !sought {
            self.skip(); // CALL 0x007CD0F0 at 0x00691E3F
        }
        sought
    }

    /// `CutscenePlayer::Skip` (0x007CD0F0), its skipped byte ([`rules::skip`]): set where the time shown has reached the run
    /// time, never cleared.
    fn skip(&mut self) {
        self.skipped |= rules::skip(self.cut.run_time, self.clock.t).set_skipped;
    }

    /// `CutscenePlayer::IsFinished` (0x007CD290): ended, and for a cut that plays until its voice completes (+0x11C), with no
    /// line still speaking (+0xE8).
    fn finished(&self, speaking: bool) -> bool {
        rules::player::is_finished(self.clock.ended, self.cut.play_until_vo, speaking)
    }

    /// The clock moved on by a frame's seconds (core's `Clock::update`: the first two updates by none; past the last frame
    /// only once ended, as a line's cut held at its end does), and the state as of the time shown found. A seek the clock
    /// ran (its target, [`Playing::seek_marker`]) answers true: every actor's `ResetActions` and the voice state (+0xE8) are
    /// the caller's to do, and the step went through with `playAll` false (0x007E43F8, [`rules::skips_when_seeking`]), the
    /// actions it passed over never starting ([`Playing::start_actions`] from the time shown).
    fn step(&mut self, dt: f32) -> bool {
        let before = self.stepped;
        let was_ended = self.clock.ended;
        let go = self.clock.update(dt);
        if go.reset {
            // The seek's `ResetActions` (0x007D0B20, CALLs at 0x007E4354 and 0x007E4365) runs before its `Step`.
            self.stop_movies();
            self.stop_sounds();
        }
        // State 3's call of Step, 0x007E4406; a seek's is the same call with `playAll` false (state 5's, 0x007E44C6, is the
        // scrub's: the player enters it only with the +0x99 bit 4 at 0x007E3D30, which none of its writers sets).
        self.step_to(self.clock.t, go.dt, go.play_all);
        // Ended, a cut not held at its end (+0x110, a line's) is skipped (0x007E440B-0x007E441C), which ends its play.
        if self.clock.ended && !was_ended && self.line.is_none() {
            self.skip();
        }
        self.start_actions(go.play_all, if go.reset { self.clock.t } else { before });
        go.reset
    }

    /// `ActionPlayMovie::Stop` (0x007CE880) on every movie action of the cut, started or not, as a seek's `ResetActions`
    /// (0x007D0B20, slot +0xC) and the teardown's `Actor::Reset` (0x007D8920, slot +0x8: `ActionPlayMovie::Reset` 0x007CE920)
    /// run it: [`rules::action_play_movie_stop`] for each.
    fn stop_movies(&mut self) {
        for (a, actor) in self.cut.actors.iter().enumerate() {
            for (n, _) in actor
                .actions
                .iter()
                .enumerate()
                .filter(|(_, x)| x.kind_type == PLAY_MOVIE)
            {
                rules::action_play_movie_stop(&mut self.movie_stops, &mut self.started, (a, n));
            }
        }
    }

    /// `ActionSound::Stop` (0x007CD2D0) on every sound action of the cut, as a seek's `ResetActions` (0x007D0B20, slot +0xC)
    /// runs it: [`rules::action_sound_stop`] for each; the instances themselves are stopped by the caller's
    /// [`CutsceneSound::StopAll`].
    fn stop_sounds(&mut self) {
        for (a, actor) in self.cut.actors.iter().enumerate() {
            for (n, _) in actor.actions.iter().enumerate().filter(|(_, x)| x.kind_type == SOUND) {
                rules::action_sound_stop(&mut self.started, (a, n));
            }
        }
    }

    /// `CutscenePlayer::SeekToNextSkipMarker` (0x007CF2E0): the clock's seek target becomes the next skip marker the seconds
    /// have not reached; the next update goes there (state 3, 0x007E4306); false where there is none.
    fn seek_marker(&mut self) -> bool {
        self.clock.seek_to_next_skip_marker(&self.markers)
    }

    /// The step (`0x007DD4C0`): every action's start and stop in [the time before, t] and t itself, each time in turn, each
    /// actor advanced through it (`Actor::Advance` 0x007DA1E0); then what the whole of it shows: the camera, and the frame
    /// effects live at t. An actor's state carries from one step to the next: its place and turn are what the actions last set.
    /// At its end each actor's room is found again where it has none or the step moved it (0x007DD770, core's
    /// `step::step_update_room`); a figure of the cut's own is lit by that room (`figure_light::HeldRoom`, set in `update`).
    ///
    /// Left:
    /// - The time since the time before that `Step` hands `Advance` with each time (`*it - previous`, 0x007DD673, the
    ///   first previous being the clock's time less the step's own `dt`, 0x007DD5D2): core's `step::advance` takes none,
    ///   and what reads it is `Advance`'s (0x007DA481).
    /// - `SoundManager::FlushListenerPosition` (0x005B6440) and `SoundManager::Update(5, dt)` (0x005BD880) in cutscene mode
    ///   (0x007DD739): the host's mixer places its listener from the cut's camera and updates every frame
    ///   (audio/mixer.rs `place_listener`).
    /// - The room of an actor that drives an area's creature: its model's room is also its creature's own
    ///   (`CCObject::UpdateRoom` 0x00695D70), which the host works out from the creature's place (`Ground::room_of`); the
    ///   cut's is kept in the actor's state and not put over it.
    ///
    /// `play_all` is `Step`'s flag (0x007DD4C0's second argument, `playAll`): set for a frame's step, clear for a
    /// seek's (`seek_marker`), which leaves out the actions that skip when seeking ([`rules::skips_when_seeking`]).
    /// `dt` is `Step`'s seconds (the clock's step): the window starts at `t - dt` (0x007DA0F0, [`rules::step_window_start`]).
    fn step_to(&mut self, t: f32, dt: f32, play_all: bool) {
        self.stepped = t;
        let before = rules::step_window_start(t, dt);
        // The step's own time is among them (0x007DA0F0's final rule).
        let times = step_times(&self.cut, &self.actors, !play_all, before, t);
        let mut player = step::PlayerState {
            camera_id: self.camera_id,
            fog: self.fog_action,
            offset: self.offset.core(),
        };
        self.with_step_ctx(!play_all, |ctx, host, actors| {
            // `Step` keeps where each actor stands before its times (+0xD0, 0x007DD59D), for the room pass at its end.
            let before: Vec<paragon_core::math::Vec3> = (0..actors.len())
                .map(|a| step::get_position(ctx, a, &actors[a].state))
                .collect();
            // `Step` clears each actor's applied-look flag before its times (0x007DD4C0, the store of +0x162 at the head of the function).
            for acted in actors.iter_mut() {
                acted.realign.step();
            }
            // Each time, the actors in the player's sorted list (`Step` 0x007DD4C0 over +0x1CC, sorted at 0x007E3F45): the later
            // one's camera, subtitle and fog stand.
            for time in times {
                for &a in host.order {
                    let positions: Vec<Option<paragon_core::math::Vec3>> = actors.iter().map(|x| x.position).collect();
                    step::advance(ctx, a, time, play_all, &positions, &mut actors[a].state, &mut player);
                }
            }
            // The room pass (0x007DD770): each actor's room found again where it has none or the step moved it.
            for &a in host.order {
                let drawn = actors[a].entity.is_some();
                let room_at =
                    |at: paragon_core::math::Vec3| host.ground.as_ref().and_then(|g| g.room_at(at.to_array()));
                step::step_update_room(ctx, a, before[a], drawn, room_at, &mut actors[a].state);
            }
        });
        self.camera_id = player.camera_id;
        self.fog_action = player.fog;
        self.fog = player.fog.and_then(|(a, n)| self.cut.actors[a].actions[n].fog);
        self.offset = player.offset.glam();
        self.derive(t);
    }

    /// `f` over the cut as core's step reads it (`step::Ctx`, over the app's [`StepHost`]: the stage, its file, the ground,
    /// the actors' heights and clips) and the actors' state, which it may change: the step's (`seeking` is its `playAll`
    /// clear) and the bind's.
    fn with_step_ctx<R>(&mut self, seeking: bool, f: impl FnOnce(&step::Ctx, &StepHost, &mut [Acted]) -> R) -> R {
        let heights: Vec<f32> = self.actors.iter().map(|a| rules::get_height(a.height)).collect();
        if self.plain.is_none() {
            self.plain = Some(plain_actors(&self.cut));
        }
        let plain = self.plain.as_deref().unwrap_or_default();
        let overlays: Vec<std::collections::HashSet<usize>> = self
            .actors
            .iter()
            .map(|a| a.clips.iter().filter(|(_, c)| c.overlay()).map(|(n, _)| *n).collect())
            .collect();
        let has_look_at: Vec<bool> = self.actors.iter().map(|a| a.entity.is_some()).collect();
        let mapped: Vec<bool> = self.actors.iter().map(|a| a.object.is_some() && !a.figure).collect();
        // The transition clip's length where it is named and the actor's model has its graph (`UpdateFollowerAniHack`
        // 0x007D6140 asks the model's tree, +0x470): 0 where the cut's tree has no such clip.
        let transition_clip: Vec<Option<f32>> = self
            .actors
            .iter()
            .map(|a| (a.state.pose.transition && a.on_graph).then(|| a.transition.map_or(0.0, |c| c.length)))
            .collect();
        let bound_at: Vec<Option<(paragon_core::math::Vec3, CoreQuat)>> = self
            .actors
            .iter()
            .map(|a| a.bound_at.map(|b| (b.translation.core(), b.rotation.core())))
            .collect();
        let host = StepHost {
            name: &self.name,
            cut: &self.cut,
            stage: self.stage,
            stage_file: self.stage_file.as_ref(),
            henchman: self.henchman,
            heights: &heights,
            order: &self.step_order,
            ground: crate::movement::ground::current(),
            overlays: &overlays,
        };
        let grid = crate::movement::walk::current();
        let ctx = step::Ctx {
            actors: plain,
            stage: (self.stage.0.core(), self.stage.1.core()),
            henchman: self.henchman,
            auto_lift: self.auto_lift.unwrap_or(0.0),
            conversation: self.line.is_some(),
            incoming: self.incoming.core(),
            seeking,
            fps: self.clock.fps,
            grid: grid.as_deref(),
            light_occlusion: self.cut.light_occlusion,
            has_look_at: &has_look_at,
            mapped: &mapped,
            transition_clip: &transition_clip,
            bound_at: &bound_at,
            host: &host,
        };
        f(&ctx, &host, &mut self.actors)
    }

    /// What the actors' state shows at t: the frame effects live (each its own instance, 0x007D4500) and the camera.
    fn derive(&mut self, t: f32) {
        let camera_id = self.camera_id;
        let mut frame_effects: Vec<paragon_core::rendering::frame_effects::lists::CutEffect> = Vec::new();
        for (actor_at, actor) in self.cut.actors.iter().enumerate() {
            for (action_at, x) in actor.actions.iter().enumerate() {
                // A frame buffer effect (AFBE) runs from its start to before its stop: the step updates each action
                // at its exact stop, where tLocal = stop - start removes it (0x007D47AF-0x007D47E0, 0x007D8B00).
                // Every live action has its own instance (0x007D4525), its values set by core's `set_cut_effects`
                // from the parameters, the curves at the cut's time and the action's own time. Enabled while its actor
                // is the cut's master or the active camera (actor +0x24, player +0x1D8; 0x007D4536).
                // The effect is in force only while the action is live, so there is no registration to take back as
                // ActionFrameBufferEffect::Reset (0x007D4800) does from the exe's effect list.
                if x.kind_type != FRAME_BUFFER_EFFECT || !rules::player::frame_effect_live(x.start, x.stop, t) {
                    continue;
                }
                frame_effects.push(paragon_core::rendering::frame_effects::lists::CutEffect {
                    actor: actor_at,
                    action: action_at,
                    effect: x.effect.clone(),
                    enabled: actor.master || camera_id == Some(actor.id),
                    time: t - x.start,
                    parameters: x
                        .parameters
                        .iter()
                        .map(|p| paragon_core::rendering::frame_effects::lists::CutParameter {
                            name: p.name.clone(),
                            value: p.value,
                            curve: p.curve,
                            element: p.vector,
                        })
                        .collect(),
                    curves: (0..x.curves.len()).map(|c| sample(x, c, t)).collect(),
                });
            }
        }
        self.frame_effects = frame_effects;
        self.camera = camera_id.and_then(|id| {
            let at = self.cut.actors.iter().position(|a| a.id == id)?;
            let acted = &self.actors[at];
            let eye = acted.position.glam()?;
            // Already turned toward its camera target by the crossing of category 50 (core's `step::cross_fifty`).
            let turn = acted.orientation.glam().unwrap_or(self.stage.1);
            Some((eye, turn, acted.fov.unwrap_or(DEFAULT_FOV)))
        });
    }

    /// A step to `t` as a normal frame makes it (tests).
    #[cfg(test)]
    fn run_to(&mut self, t: f32) {
        self.step_to(t, t - self.stepped, true);
    }

    /// The state as of the time shown, stepped to it (tests).
    #[cfg(test)]
    fn pose_all(&mut self) {
        let t = self.clock.t;
        self.step_to(t, t - self.stepped, true);
    }

    /// An actor's animations live at t, each its action, weight and clip time.
    fn weights(&self, actor: usize) -> Vec<(usize, f32, f32)> {
        let t = self.clock.t;
        let mut out = Vec::new();
        for (i, x) in self.cut.actors[actor].actions.iter().enumerate() {
            if x.kind_type != ANIMATION {
                continue;
            }
            let link = (x.link_to_movement, x.link_distances.as_slice());
            let weighed =
                rules::player::animation_weight(x.start, x.stop, x.speed, x.start_offset, link, sample(x, 0, t), t);
            if let Some((weight, clip_time)) = weighed {
                out.push((i, weight, clip_time));
            }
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
    /// (the out vector is zeroed first). The sum is core's [`rules::set_stage_place`], as `ApplyLookAtPitch` makes it
    /// (0x007DE2E3..0x007DE329).
    fn get_stage_place_position(&self, tag: &str) -> paragon_core::math::Vec3 {
        rules::set_stage_place(
            self.stage_local_place(tag).core(),
            self.stage.0.core(),
            self.stage.1.core(),
        )
    }

    /// The stage file's place of a tag, in the stage's frame; the origin where the stage lacks it.
    fn stage_local_place(&self, tag: &str) -> Vec3 {
        self.file
            .and_then(|f| f.place(tag))
            .map_or(Vec3::ZERO, |p| Vec3::from_array(p.position))
    }

    /// `Action::GetGroundDelta` (0x007DC890), core's [`step::get_ground_delta`] over the area's ground (none meets nothing).
    fn get_ground_delta(&self, tag: &str) -> f32 {
        let stage = (self.stage.0.core(), self.stage.1.core());
        step::get_ground_delta(self.stage_local_place(tag).core(), stage, |p, range| {
            self.ground.and_then(|g| g.trace_ground_height(p.to_array(), range))
        })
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
                .map(|a| rules::get_height(self.heights.get(a).copied()))
        };
        match camera.looking_at_type {
            2 => {
                let (a, b) = (camera.looking_from.as_str(), camera.looking_at.as_str());
                let (Some(height_b), Some(height_a)) = (height_of(b), height_of(a)) else {
                    return (position, orientation);
                };
                let (position, turn) = rules::apply_look_at_pitch(
                    position.core(),
                    orientation.core(),
                    &rules::PitchPlaces {
                        height_a,
                        ground_delta_a: self.get_ground_delta(a),
                        ground_delta_b: self.get_ground_delta(b),
                        height_b,
                        place_a: self.get_stage_place_position(a),
                        place_b: self.get_stage_place_position(b),
                    },
                );
                (position.glam(), turn.glam())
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
/// reached only while the camp's flag is set, which the hero's leaving the camp clears (`paragon_core::scripting::events::controlled_exits_area`).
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
    // The area's StageList as `ReadAreaFields` keeps it: each entry's facing is its orientation's `GetYAxis` (0x00682A70).
    let entries: Vec<paragon_core::game_modes::staging::StageEntry> = area
        .map(|a| {
            a.stages
                .iter()
                .map(|s| paragon_core::game_modes::staging::StageEntry {
                    tag: &s.tag,
                    at: s.at.core(),
                    facing: paragon_core::math::Quat::from_xyzw(s.turn.x, s.turn.y, s.turn.z, s.turn.w).y_axis(),
                })
                .collect()
        })
        .unwrap_or_default();
    let stage = paragon_core::game_modes::staging::set_stage_by_tag(
        &line.stage,
        line.stage_at_speaker,
        &entries,
        hero.core(),
        speaker.map(|s| s.core()),
    );
    if stage.is_none() && !line.stage.is_empty() && !line.stage_at_speaker {
        warn!("line cut: no stage {} in the area", line.stage);
    }
    stage.map(|(at, turn)| (at.glam(), Quat::from_xyzw(turn.x, turn.y, turn.z, turn.w)))
}

/// `CutscenePlayer::ApplyHenchmanActions` (0x007DF120, called from `BindObjectToActor` at 0x007E31CF when the henchman's actor is first
/// bound), whole, as core's [`rules::apply_henchman_actions`]: the henchman actor's animation actions after the first removed, the
/// cut's own henchman list (CutsceneHenchmanActions, +0x230) added to it, and the head-tracking actions aimed at
/// [`rules::HENCHMAN_TARGET`] (0x007DF2B1) removed from the henchman's list and aimed at its id (`Actor+0x1C`) on every other actor.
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
/// An actor LoadCutscene's pairs gave an object (`Playing::paired`) is bound to it; `owner` is the cut's `OWNER` entry, a
/// line's cut's alone.
fn bind(
    commands: &mut Commands,
    playing: &mut Playing,
    world: &mut ScriptWorld,
    scripts: &mut dyn paragon_core::conversation::Scripts,
    owner: &[(String, u32)],
    creatures: &Query<(Entity, &ScriptObject, &Transform)>,
    mut participants: Option<&mut Participants>,
) {
    // In the list's order as state 1 binds (0x007E3E20, after the moves at 0x007E3DD8): a `HENCHMAN` actor takes the party's
    // next member in that order. An actor LoadCutscene mapped is not resolved (`Actor::Bind` 0x007E36B0 resolves only while
    // its +0x1C0 is -1).
    for &i in &playing.bind_order {
        let actor = &playing.cut.actors[i];
        let acted = &mut playing.actors[i];
        let mut pair = playing.paired.get(i).copied().unwrap_or_default();
        // An actor LoadCutscene mapped nothing resolves its mapping tag, and what it finds goes through `BindObjectToActor`
        // (CALL 0x007E3847): a creature or a placeable is bound, any other object leaves the null model.
        if pair.object().is_none()
            && let Some(found) = rules::player::bound_object(&world.0, &actor.mapping_tag, owner, &mut playing.henchmen)
        {
            rules::player::bind_object_to_actor(&world.0, found, &mut pair);
        }
        let object = pair.object();
        if let Some(object) = object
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
            // The mapped creature (+0x1C0), which alone has a model holder (`GetEntity` 0x007CF410) and a look: a placeable's
            // actor has its model only (+0x154).
            let mapped = pair.creature == Some(object);
            if let Some(o) = world.0.get_mut(object) {
                // What this actor keeps on of the look it was bound in (Actor::Bind, at 0x007E3C29, for a mapped creature:
                // 0x007E3BD4..0x007E3BF8; character::CUT_WORN).
                if mapped {
                    o.state
                        .insert(paragon_core::animation::character::CUT_WORN, i32::from(actor.inventory));
                }
                // BindObjectToActor (0x007E30B0, the caller of ApplyHenchmanActions): core's rule.
                if rules::player::bind_object_to_actor_takes_henchman(
                    playing.henchman,
                    &playing.cut.henchman_tag,
                    o.kind,
                    &o.tag,
                ) {
                    playing.henchman = Some(i);
                    henchman_bound = true;
                }
            }
            // `ForceModelLevel` (CALL 0x007CD160 at 0x007E39C6) on the model `GetEntity` gives (0x007CF410: a mapped creature's),
            // before BindObject (at 0x007E3A00), whose `SaveLodState` therefore keeps the forced levels: the release puts them
            // back, so the creature keeps the cut's levels after it (#467). `GetEntity` answers none for a placeable's actor
            // (the `JZ` at 0x007E39C1).
            if mapped && let Some(o) = world.0.get_mut(object) {
                o.force_model_level(actor.lod);
            }
            // BindObject (0x007CF390): through the conversation's participants for a line's cut, which bind a creature the
            // first time only (BindParticipant 0x007F1E90); BindLookAt (0x007F2460) direct for a script's. A participant is
            // frozen while it is listed (participants.rs), so only a script's cut's actor is given its update back at its
            // release.
            // A participant's barks it ends go to `World::bark_clears`, taken by dialogue.rs in the same frame.
            let script_cut = participants.is_none();
            if bind_object(&mut world.0, scripts, participants.as_deref_mut(), object) && script_cut {
                playing.froze.push(object);
            }
            // Whether its model is in the scene as bound: `Actor::SetVisible` tests the scene's list itself (its CALL at 0x007D4358,
            // 0x007D4363), so a creature still out of it is so here too. Read after the bind, whose `BindLookAt` shows it
            // (0x007F24C5); a participant bound again is not shown again.
            acted.out_of_scene = !world.0.get(object).is_some_and(|o| o.scene.listed());
            // The end of Actor::Bind (UpdatePoseTransition 0x007CE490, called at 0x007E3CF4, once per actor): the creature's
            // record takes the actor's ambient pattern for the release to restore (0x007F0790, the store at 0x007CE4DA), and the
            // pose before, the loop's offset and the transition come of its pose and loop time
            // ([`rules::PoseTimer::update_pose_transition`]). Whether `ApplyFollowerAniHack` strips the actor is known once its tree
            // is ([`prepare`]), which makes the transition again from the record as found here.
            if !acted.pose_bound {
                acted.pose_bound = true;
                let record = participants.as_deref_mut().and_then(|p| {
                    p.set_ambient(object, actor.ambient_anim);
                    p.pose_record(object)
                });
                acted.record_found = record.as_deref().copied();
                acted.state.pose.update_pose_transition(record);
            }
            commands.entity(entity).try_insert(Acting);
            // The model's scale (its slot 0xAC at 0x007E3B5F), where the actor's is not 1: core's rule.
            if let Some(scale) = rules::player::bind_model_scale(actor.scale) {
                commands.entity(entity).try_insert(at.with_scale(Vec3::splat(scale)));
            }
            if henchman_bound {
                apply_henchman_actions(&mut playing.cut, i);
                playing.plain = None;
            }
            continue;
        }
        // An actor with no creature of the area's ends its bind the same way, with no participant record.
        if !acted.pose_bound {
            acted.pose_bound = true;
            acted.state.pose.update_pose_transition(None);
        }
        let acts = actor
            .actions
            .iter()
            .any(|x| matches!(x.kind_type, ANIMATION | POSITION | ORIENTATION));
        // The null model draws nothing.
        let null = actor.model.eq_ignore_ascii_case("tools_null");
        // An effect's model (fxm_, fxa_: the mercury, a transition's glow) is the effects' to draw
        // (#28), not a figure's.
        let effect = actor.model.to_ascii_lowercase().starts_with("fx");
        // A pair that made the model the null one (`BindObjectToActor` 0x007E32F8) leaves nothing to draw: `Actor::Bind`
        // makes the model its name gives before it looks at the template (0x007E3862 on, core's rule).
        let Some(own) = rules::player::bind_own_model(&actor.model, &actor.creature) else {
            continue;
        };
        if actor.master || !acts || effect || pair.null_model || null {
            continue;
        }
        let template = match own {
            // A name works with or without its extension: as given, then with `.mmh` (Actor::Bind 0x007E38EF through
            // CreateModelNode 0x005275C0, `.mmh` at 0x00AF6C70); the figure's files are named by adding it.
            rules::player::OwnModel::Model => actor.model.trim_end_matches(".mmh").to_owned(),
            rules::player::OwnModel::Figure => actor.creature.trim_end_matches(".utc").to_owned(),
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
                    // `ForceModelLevel` (0x007CD160 at 0x007E39C6) on the model `GetEntity` gives: the template's figure,
                    // not a bare model.
                    level: (own == rules::player::OwnModel::Figure)
                        .then(|| paragon_core::rendering::model_node::force_model_level(actor.lod)),
                    scale: rules::player::bind_model_scale(actor.scale),
                },
                Acting,
            ))
            .id();
        acted.entity = Some(entity);
        acted.figure = true;
    }
    // Each actor's bind ends by telling each of its actions it is bound (`Actor::Bind`'s loop at 0x007E3A35, the action's
    // slot +0x20): a JumpToPlace that starts at or before 0 puts its actor at its place at once (core's
    // `step::action_jump_to_place_on_bind`, 0x007CD3C0). The place rests on the stage, its file and the ground alone, and
    // the henchman's actions are applied before its own actions are told, so all the actors are told after the pass.
    playing.with_step_ctx(false, |ctx, _, actors| {
        for (a, acted) in actors.iter_mut().enumerate() {
            for n in 0..ctx.actors[a].actions.len() {
                step::action_jump_to_place_on_bind(ctx, a, n, &mut acted.state);
            }
        }
    });
    // A line's cut, its actors bound, removes its conversation's marked participants (`CutscenePlayer::Update` state 1, CALL
    // `RemoveMarkedParticipants` 0x007F12E0 at 0x007E4196 where +0x23C is set): the previous cut's actors this one did not bind
    // again, and those `MakeLineCutscene` released, are let go and leave the list, so are no longer frozen.
    if let Some(participants) = participants {
        let (released, erased) = participants.remove_marked();
        release_effects(&mut world.0, scripts, &released);
        erase(&mut world.0, &erased);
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
/// [`paragon_core::game::effects::set_effects_active`]). The model's own show and hide is `CutHidden` and the figure's visibility
/// (`update`).
fn set_visible(
    world: &mut paragon_core::world::World,
    actors: &[CutsceneActor],
    i: usize,
    acted: &mut Acted,
    visible: bool,
) {
    let id = actors[i].id as i32;
    let is_crust_parent = actors.iter().any(|a| a.crust_parent == Some(id));
    let (Some(object), Some(_model)) = (acted.object, acted.entity) else {
        return;
    };
    if is_crust_parent || acted.out_of_scene == !visible {
        return;
    }
    acted.out_of_scene = !visible;
    paragon_core::game::effects::set_effects_active(world, object, visible);
}

/// A cutscene let go: its figures gone, its creatures put back (a script's where they were bound; a
/// line's at their final places on the stage, flattened, but one a script moved since binding where
/// the script put it) and given back their own update.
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
    let leader = paragon_core::game::party::membership::leader(&world.0);
    // Each sound action's destructor (0x007D91A0): stopped where the player's +0x1B4 byte is set (0x007D9209), else
    // pinned to play out.
    let stop = playing.shows_continue();
    commands.queue(move |w: &mut World| {
        if let Some(mut sounds) = w.get_resource_mut::<bevy::ecs::message::Messages<CutsceneSound>>() {
            sounds.write(CutsceneSound::Release { stop });
        }
    });
    // Each ChangeVisibility action's destructor (0x007DBAE0) runs `Reset` (0x007D44D0): `Actor::SetVisible` with what
    // `rules::action_change_visibility_reset` answers for the actor's object.
    for i in 0..playing.actors.len() {
        if playing.cut.actors[i]
            .actions
            .iter()
            .any(|x| x.kind_type == CHANGE_VISIBILITY)
        {
            let active = rules::action_change_visibility_reset(&world.0, playing.actors[i].object);
            set_visible(&mut world.0, &playing.cut.actors, i, &mut playing.actors[i], active);
        }
    }
    // `Actor::Reset` (0x007D8920) runs each action's Reset, a movie's (0x007CE920) its Stop (0x007CE880), started or not: the
    // OnMovie ducking stopped once for each movie action, with those of a Stop the host had not yet taken; the player is
    // closed with its cut (video.rs `play`).
    playing.stop_movies();
    world.0.interface.sounds.append(&mut playing.movie_stops);
    // `CutscenePlayer::Teardown` (0x007E10A0) calls `Actor::Reset` (0x007D8920) on every actor first; its look-at part is the look-at's own
    // system's (`ActorReset`), told whether the cut's conversation lists the actor (`FindConversationParticipant` 0x007CD250).
    for acted in &playing.actors {
        if let Some(entity) = acted.entity.filter(|_| !acted.figure) {
            // `Reset` removes each clip the actor put on the model (`RemoveAnimation` 0x007CE290 for each clip record, and for
            // the three pose clips while its +0x450 is set), as each animation action's destructor does (0x007D95C0): every clip
            // of the cut stopped
            // through the creature's animation set ([`stop_clip`]).
            for (&node, name) in &acted.stop_names {
                stop_clip(commands, entity, name, node);
            }
            let participant = acted
                .object
                .is_some_and(|o| participants.as_deref().is_some_and(|p| p.ids().contains(&o)));
            commands
                .entity(entity)
                .try_insert(crate::creature::lookat::ActorReset { participant });
            // `Reset`'s tail, `ResetModelAnimation` (0x007CE600): a mapped actor's creature's model (its animation set's,
            // `AnimBase::ForwardAnimatable9C` 0x00A5D2B0) has its `headBase` node and all under it put at rest (the object's
            // slot +0x9C, `Object::ResetHeadBaseNodeToRest` 0x00543410), before the actions' destructors stop its face
            // below. An unmapped actor's own model takes the same (0x007CE62C) and is destroyed with the actor: its
            // figure is despawned below.
            commands.entity(entity).queue_silenced(|mut e: EntityWorldMut| {
                crate::creature::face::reset_head_base_node_to_rest(&mut e);
            });
        }
    }
    for (actor, acted) in playing.cut.actors.iter().zip(&playing.actors) {
        let Some(entity) = acted.entity else { continue };
        if acted.figure {
            commands.entity(entity).try_despawn();
            continue;
        }
        // Each face action's destructor (~ActionAnimateFace 0x007D98D0, core's `action_animate_face_destructor`): the
        // actor's face player stopped, whatever face it plays, which eases its last pose out, a voice's face its voice
        // stopped unless the cut was skipped past its run time; its fade then ended where the player's +0x1B4 byte is set.
        //
        // The exe tears a line's cut down inside the next line's `ShowLine`, before that line's voice begins. Here a line's
        // cut is let go the frame after the conversation moved on (`follow_dialogue` runs before the dialogue's update), by
        // when the line change has stopped the old line's voice and its face (dialogue.rs `voice_line`: its Hush or Speak)
        // and a conversation's face on the creature is the next line's, which the destructor never met: it is left alone.
        if actor.actions.iter().any(|x| x.kind_type == ANIMATE_FACE) {
            let stop = rules::action_animate_face_destructor(playing.skipped, playing.shows_continue());
            let line = playing.line.is_some();
            commands.entity(entity).queue_silenced(move |mut e: EntityWorldMut| {
                let next_lines = line
                    && e.get::<crate::creature::face::FacePlay>()
                        .is_some_and(|f| f.is_conversation_voice());
                if !next_lines {
                    crate::creature::face::stop_animation(&mut e, stop.rest, stop.stop_voice, stop.cancel_fade);
                }
            });
        }
        // Put back as bound (`Actor::Bind` 0x007E36B0's put-back flag, `paragon_core::conversation::cutscene::bind_put_back`): always for a
        // script's cut; in a line's only the party leader, and only with the cut's +0x11D (taken as StageAtCurrentLocation,
        // inferred, #169). Else where a script has put it since binding, if it has (places_to_world keeps an acting
        // creature's own place, so only a SetPosition during the cut breaks the match), or its stage end place
        // (`rules::teardown_place`).
        let place = acted.object.and_then(|o| {
            let put_back = rules::bind_put_back(playing.line.is_some(), playing.at_speaker, leader, o);
            rules::teardown_place(&world.0, o, put_back, acted.bound_place)
        });
        let at = |(p, facing): (paragon_core::math::Vec3, f32)| {
            acted.bound_at.map(|b| {
                b.with_translation(p.glam())
                    .with_rotation(Quat::from_rotation_z(facing.to_radians()))
            })
        };
        let back = match place {
            Some(rules::TeardownPlace::Bound) => acted.bound_at,
            Some(rules::TeardownPlace::Current) => acted
                .object
                .and_then(|o| world.0.get(o))
                .map(|o| (o.position, o.facing()))
                .and_then(at),
            Some(rules::TeardownPlace::Stage) => at(rules::teardown_stage_place(
                (playing.stage.0.core(), playing.stage.1.core()),
                Vec3::from_array(actor.final_position).core(),
                quat(actor.final_orientation).core(),
            )),
            None => None,
        };
        let mut e = commands.entity(entity);
        e.try_remove::<Acting>()
            .try_remove::<CutHidden>()
            .try_remove::<crate::render::figure_light::HeldSubset>()
            .try_remove::<crate::render::figure_light::HeldRoom>()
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
                    o.position = back.translation.core();
                    o.set_facing(back.rotation.to_euler(EulerRot::ZYX).0.to_degrees());
                }
            }
        }
        // Set at its stage end place, a creature's areas of effect go with it (`CCCreature::ReattachAreasOfEffect`
        // 0x006B3070, CALL at 0x007E14FC).
        if place == Some(rules::TeardownPlace::Stage)
            && let Some(object) = acted.object
        {
            paragon_core::scripting::functions::Functions::new(&mut world.0).carry_attached(object);
        }
    }
    // UnbindObject (0x007CF3D0): a line's cut only marks its creatures for removal from the conversation's participants,
    // which release them when the next line's cut has bound its own (`bind`, 0x007E4196), a line with no cut comes, or the
    // conversation ends (dialogue.rs `finish`); a script's cut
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
/// the area suspended with `emit` 1 (0x007E3F76, `CCArea::SuspendForCutscene` 0x0067C980: [`paragon_core::world::creature::suspend_for_cutscene`];
/// its rooms are world/rooms.rs'), then, with bit 2 clear, each object the player bound shown (slot 0x134 with 1,
/// 0x007E4089-0x007E409F). Bit 2 is zero from the constructor (`CutscenePlayer::CutscenePlayer` stores 0 at +0x99) and no method sets it (the setters read
/// are 0x007CD010 for bit 0 and `Start` for bit 1), so the branch is always this one. The area is the player's own (+0x0), which
/// `CutscenePlayer::Load` (0x007E1A00-0x007E1A5E) takes from `CCModule::CurrentArea` (0x005FE470, [`paragon_core::game::party::selection::current_area`])
/// when the cut is made; the same area stands when it starts.
fn suspend_area(world: &mut ScriptWorld, playing: &Playing) {
    if let Some(area) = paragon_core::game::party::selection::current_area(&world.0) {
        paragon_core::world::creature::suspend_for_cutscene(&mut world.0, area, true);
    }
    for object in playing.bound_objects() {
        if paragon_core::world::creature::set_shown_in_room(&mut world.0, object, true) {
            world.0.shown_on.push(object);
        }
    }
}

/// The teardown's end (`CutscenePlayer::Teardown` 0x007E10A0): each object it bound has its automatic showing back (+0x23D set,
/// 0x007E1336, before it is put back), and after them the area is resumed (0x007E1784, `CCArea::ResumeAfterCutscene`
/// 0x0067CAD0: [`paragon_core::world::creature::resume_after_cutscene`]).
fn resume_area(world: &mut ScriptWorld, playing: &Playing) {
    for object in playing.bound_objects() {
        if let Some(o) = world.0.get_mut(object) {
            o.shown_automatic = true;
        }
    }
    if let Some(area) = paragon_core::game::party::selection::current_area(&world.0) {
        paragon_core::world::creature::resume_after_cutscene(&mut world.0, area);
    }
}

/// A cut resource read as `CutscenePlayer::CutscenePlayer` (0x007E26E0) reads it: `Resources::Find` of `<stem>.cut`
/// (0x007E29CA), and only data core's [`rules::cutscene_player`] does not fail is handed to the load; the rest is an error,
/// the player's state 6.
fn read_cut(install: &daolib_sys::Index, stem: &str) -> daolib_sys::Result<Cutscene> {
    let bytes = install.read(&format!("{stem}.cut"));
    if rules::cutscene_player(bytes.as_deref().ok()) == rules::STATE_FAILED {
        return Err(bytes
            .err()
            .unwrap_or_else(|| daolib_sys::Error("not a GFF V4.0 cut".into())));
    }
    Cutscene::parse(&bytes?)
}

/// A script's LoadCutscene asks (World::ask_cutscene): the player is built before the mode is requested
/// (`GameModeCutsceneData::Create` 0x00692150), so a cut that fails to load, or needs an area when none is current, asks for
/// none and nothing happens (no event 60, #367 review 3.4); one that reads asks for mode 5 (`World::load_cutscene`), at once or
/// on the stack behind the mode playing.
fn take_asked(world: &mut ScriptWorld, install: &daolib_sys::Index, area_shown: bool) {
    for (name, replacements) in std::mem::take(&mut world.0.cutscenes_asked) {
        let stem = name.strip_suffix(".cut").unwrap_or(&name);
        match read_cut(install, stem) {
            Ok(c) if rules::load_state(c.area_required, area_shown) == rules::STATE_FAILED => {
                warn!("cutscene {stem}: no area current")
            }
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
    let cut = read_cut(&install.0, &stem);
    let cut = match cut {
        // Its area required and none current: the player fails to load and nothing happens.
        Ok(c) if rules::load_state(c.area_required, shown.0.is_some()) == rules::STATE_FAILED => {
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
    let hero = paragon_core::game::party::selection::controlled(&world.0);
    for (entity, object, mut performer, mut walker) in &mut controlled {
        if object.0 == hero {
            crate::scripting::performer::hard_stop(&mut commands, entity, &mut performer, &mut walker);
        }
    }
    let mut playing = Playing::new(stem.clone(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
    // LoadCutscene's pairs, each bound to the actor named by its tag (`BindObjectIdToActorByTag` 0x007E3390, the CALL at
    // 0x0066D4CC) once the player is built; a script's cut has no owner (-1, the constructors 0x007E26E0 and 0x007E2A70).
    let names: Vec<&str> = playing.cut.actors.iter().map(|a| a.name.as_str()).collect();
    let mut paired = vec![rules::player::Paired::default(); names.len()];
    for (tag, object) in &replacements {
        rules::player::bind_object_id_to_actor_by_tag(&world.0, &names, tag, *object, &mut paired);
    }
    playing.paired = paired;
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
        &[],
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
        if let Err(e) = crate::scripting::run_now(
            world,
            install,
            cache,
            talks,
            &script,
            paragon_core::scripting::value::OBJECT_INVALID,
        ) {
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
    // A Skip line's cut never plays (PlayLine passes it over first, 0x007F20E5), nor does a slideshow's line stage anything, cut
    // or none (`ShowLine` 0x0068E476, core's `Playing::stages_line`).
    let staged = dialogue.stages_line();
    if let Some((ref file, at, ref line, owner)) = current
        && staged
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
            read_cut(&install.0, stem)
        };
        match cut {
            Ok(cut) => {
                let place = |id: u32| world.0.get(id).map(|o| o.position.glam());
                // The party leader (+0x1E8): the stage's nearest entry is measured from it, and a stage at the speaker's place faces it
                // (SetStageByTag 0x007D2AA0).
                let hero = place(paragon_core::game::party::membership::leader(&world.0)).unwrap_or(Vec3::ZERO);
                let speaker = place(paragon_core::conversation::speaker_of(&world.0, owner, &line.speaker));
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
                // the conversation's player (its +0x30, set by the start line, read at 0x007F0C15; not the leader of now), before
                // its own are bound; a cut that won't load releases no one.
                let speaker = paragon_core::conversation::speaker_of(&world.0, owner, &line.speaker);
                let released = dialogue.make_line_cutscene(line.stage_at_speaker, speaker); // CALL 0x007F0C29
                if !released.is_empty() {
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
                // 0x007D2CA0 into +0x2D0/+0x2E0, 0x0068E5B9): its places' and cameras' points turned by the stage's heading and moved
                // to its place, widened by a metre. A stage with no file leaves the box as it was.
                if let Some(file) = &playing.stage_file {
                    let points: Vec<paragon_core::math::Vec3> = file
                        .places
                        .iter()
                        .map(|p| p.position)
                        .chain(file.cameras.iter().map(|c| c.position))
                        .map(paragon_core::math::Vec3::from_array)
                        .collect();
                    let (at, turn) = playing.stage;
                    let turn = paragon_core::math::Quat {
                        x: turn.x,
                        y: turn.y,
                        z: turn.z,
                        w: turn.w,
                    };
                    world
                        .0
                        .keep_out
                        .from_stage(paragon_core::conversation::cutscene::stage_bounds(
                            &points,
                            at.core(),
                            turn,
                        ));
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
        && staged
        && cutscenes.playing.is_none()
        && let Some((_, _, line, owner)) = &current
    {
        let speaker = paragon_core::conversation::speaker_of(&world.0, *owner, &line.speaker);
        let partner = paragon_core::game_modes::staging::partner_is(
            paragon_core::game::party::selection::controlled(&world.0),
            *owner,
            world.0.hero(),
            paragon_core::scripting::value::OBJECT_INVALID,
        );
        // The box walkers are kept out of: the speaker's place and the camera partner's, widened by a metre (`ShowLine` 0x0068E250,
        // 0x0068E9C0-0x0068EA77: set where the speaker is there, and the partner).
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

/// SetGore (45; `ActionSetGore::Update` 0x007CFCA0, core's `action_set_gore_update`, which says what takes the level): a
/// mapped creature's appearance through its setter (`Object::set_gore`, `CAppearance::SetGore` 0x00747C40, called at
/// 0x007CFCC3: within 0 and 1), the creature's own level being what its model then draws (`CCCreature::ApplyGoreLevel`
/// 0x006B73C0, `creature/gore.rs`); or, for an actor with no creature, the figure assembled from its creature template
/// (the model `Actor::GetEntity` 0x007CF410 gives), its meshes straight (`SetModelGoreThreshold` 0x006B1BC0 at
/// 0x007CFCEF: unclamped, and with no `ShowGore` test). Every live update, so here whenever the cut's value reaches the
/// actor, and on a figure every update after, which also reaches a mesh it draws later.
///
/// At the cut's end `Actor::Reset` (0x007D8920) calls every action's slot 2, updated or not: the SetGore action's
/// (0x007CFD00, at 0x007CFD10) sets 0.0 through the same setter, so every creature bound to an actor with a SetGore
/// action is clean after, whatever it had before the cut and whether or not its action ran (DAOLib dev/CUTSCENES.md). Its
/// 0.0 on an unmapped actor's figure (0x007CFD4B) falls on a model the cut's end then despawns.
fn drive_gore(
    mut commands: Commands,
    cutscenes: Res<Cutscenes>,
    mut world: ResMut<ScriptWorld>,
    mut driven: Local<std::collections::HashSet<u32>>,
    children: Query<&Children>,
    paths: Query<&crate::render::render_path::PathMaterials>,
) {
    let mut asked: HashMap<u32, f32> = HashMap::new();
    let mut reset_due: std::collections::HashSet<u32> = std::collections::HashSet::new();
    if let Some(playing) = cutscenes.playing.as_ref() {
        for (acted, actor) in playing.actors.iter().zip(&playing.cut.actors) {
            if !actor.actions.iter().any(|x| x.kind_type == SET_GORE) {
                continue;
            }
            if let Some(object) = acted.object {
                reset_due.insert(object);
            }
            let Some(gore) = acted.gore else { continue };
            match rules::action_set_gore_update(&world.0, acted.object, &actor.model, &actor.creature) {
                Some(rules::GoreTaker::Appearance(object)) => {
                    asked.insert(object, gore);
                }
                Some(rules::GoreTaker::Model) => {
                    if let Some(model) = acted.entity {
                        crate::creature::gore::set_model_gore_threshold(&mut commands, model, gore, &children, &paths);
                    }
                }
                None => {}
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

/// TogglePhysics (36; `ActionTogglePhysics::Update` 0x007CFC90, core's `action_toggle_physics_update`): the switch the cut's
/// latest live update gave the actor put on its model's cloth, `Actor::SetClothPhysics` (0x007CF800): on the model
/// `Actor::GetEntity` (0x007CF410) gives (a mapped actor's bound creature's, or the figure of its creature template), else
/// on the plain model its model's name made (the actor's +0x154, at 0x007CF816). Both are what the actor draws here, its
/// creature or its figure ([`crate::render::cloth::set_cloth_simulation_in_tree`]); an actor that draws nothing has neither
/// in the exe (the JZ at 0x007CF81D). Nothing switches it back at the cut's end.
fn drive_cloth_physics(
    cutscenes: Res<Cutscenes>,
    children: Query<&Children>,
    mut cloths: Query<&mut crate::render::cloth::ClothNode>,
) {
    let Some(playing) = cutscenes.playing.as_ref() else {
        return;
    };
    for acted in &playing.actors {
        if let (Some(entity), Some(enable)) = (acted.entity, acted.cloth_physics) {
            crate::render::cloth::set_cloth_simulation_in_tree(entity, enable, &children, &mut cloths);
        }
    }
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
fn drive_links(
    cutscenes: Res<Cutscenes>,
    install: Res<crate::world::level::Install>,
    mut commands: Commands,
    children: Query<&Children>,
    names: Query<&Name>,
    hooks: Query<&crate::creature::model_parts::CrustHook>,
    parents: Query<&ChildOf>,
    mut transforms: Query<&mut Transform>,
    mut active: Local<std::collections::HashMap<Entity, (Option<Entity>, Entity)>>,
    mut teleports: MessageWriter<crate::render::vfx::PlaceTeleport>,
) {
    let mut wanted: Vec<(Entity, Entity, Option<(paragon_core::math::Vec3, CoreQuat)>)> = Vec::new();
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
    for (entity, prev) in action_link_to_actor_unlink(&mut active, |e| wanted.iter().any(|w| w.0 == e)) {
        match prev {
            Some(parent) => commands.entity(entity).try_insert(ChildOf(parent)),
            None => commands.entity(entity).try_remove::<ChildOf>(),
        };
    }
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
            at.translation = translation.glam();
            at.rotation = rotation.glam();
        }
    }
}

/// The weapons of the creatures a cut has bound, hung where the cut says. A bound creature's weapons go to their sheathed
/// nodes (BindLookAt's equip events 5 and 6, 0x007F2460); an ActionDrawWeapon (41, update 0x007D1210) then attaches each hand's
/// to its drawn node or back to its sheathed one, every live update, so here whenever the ask changes. The cut's teardown
/// sheathes them again (`ActionDrawWeapon::Reset` 0x007D1260, [`rules::player::action_draw_weapon_reset`]), so a creature the
/// conversation keeps bound between two line cuts holds them sheathed. The release does not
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
    let wanted = rules::player::wanted_weapons(&asks, &dialogue.bound_objects());
    // Let go: hung by the creature's own drawn state.
    driven.retain(|object, (entity, _)| {
        if wanted.iter().any(|(o, _)| o == object) {
            return true;
        }
        let hands = world.0.get(*object).map_or((false, false), |o| {
            (
                paragon_core::world::creature::hand_drawn(o, true),
                paragon_core::world::creature::hand_drawn(o, false),
            )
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

/// A weapon as `ActionDrawWeapon` attaches it (`AttachSlot` 0x007CFDB0, the node from table 6's column
/// `paragon_core::conversation::cutscene::weapon_node_column`): on its drawn node, or its sheathed one; a weapon whose base item has no drawn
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
    mut offer: crate::conversation::dialogue::ReplyWorld,
) {
    let speaking = dialogue.voice_speaking(time.elapsed_secs());
    if let Some(playing) = cutscenes.playing.as_mut()
        && playing.line.is_some()
        && playing.finished(speaking)
        && !playing.continued
    {
        playing.continued = true;
        dialogue.cut_finished(&mut offer, playing.shows_continue());
    }
    let hold = dialogue.cut_holds_replies();
    if held.0 != hold {
        held.0 = hold;
    }
}

/// `EC::Cutscene::Actor::RemoveAnimation` (0x007CE290) of a clip the cut put on an actor's model, `name` the clip's tree node:
/// stopped by the animation set, `AnimBase::StopAnimation` (0x00A606B0; the mapped creature's, through its holder's slot 0x60,
/// CALL at 0x007CE2CD; an actor's own set's, at 0x007CE31E): its root motion reset where it holds the clip, the clip stopped,
/// the sounds it kept let go ([`crate::creature::clipset::stop_animation`]). An actor with no creature has neither root motion
/// nor kept sounds (only a mapped creature's clip sounds are dispatched, [`hear_clips`]), so for it only the stop acts.
fn stop_clip(commands: &mut Commands, entity: Entity, name: &str, node: AnimationNodeIndex) {
    let name = name.to_owned();
    commands.entity(entity).queue_silenced(move |mut e: EntityWorldMut| {
        crate::creature::clipset::stop_animation(&mut e, &name, node);
    });
}

/// A clip made for `acted`, with the sound events of its `file` kept where the actor drives an area's creature: only a
/// mapped creature's are dispatched ([`hear_clips`]).
fn with_sounds(acted: &mut Acted, install: &daolib_sys::Index, clip: Option<Clip>, file: &str) -> Option<Clip> {
    if let Some(clip) = clip
        && acted.object.is_some()
    {
        acted
            .sounds
            .entry(clip.node)
            .or_insert_with(|| crate::audio::creature_sound::ClipSounds::read(install, file));
    }
    clip
}

/// The sound events an actor's clips passed in this update, as the cut's `ActionPlayAnimation::Update` (0x007DB400) has
/// them heard: each clip's time set (`SetAnimationTime` 0x007CE1B0) fires the events between its last time and its new one
/// into the animation manager's list, and the update then dispatches that list's sounds alone for a mapped creature
/// (`DispatchMappedCreatureAnimationSounds` 0x007CE560 into `CCObject::DispatchAnimationEvents(soundOnly)` 0x0069A600, whose
/// `CCCreature::OnAnimationEvent` 0x006C0BF0 plays `PlayAnimationEventSound` and returns: core's
/// `cutscene::dispatch_mapped_sounds`). An update with no animation action live dispatches nothing, and the frame's events
/// not taken are dropped (`ClientAIMaster::Update` 0x0064A2D0's `ClearEvents`). `mapped` is whether the actor drives an
/// area's creature, `fires` the player's +0x11B (`SetAnimationTime` 0x007CE1B0 passes it to the seek; the cut's file sets it,
/// core's `cutscene::load_fires_clip_events`), `sounds` its clips' sound events, `playing` each clip set now: its node, its
/// weight and its time within the clip; `heard` is updated to those times, a clip not set now dropped.
fn hear_clips(
    entity: Entity,
    mapped: bool,
    fires: bool,
    animating: bool,
    sounds: &HashMap<AnimationNodeIndex, crate::audio::creature_sound::ClipSounds>,
    playing: &[(AnimationNodeIndex, f32, f32)],
    heard: &mut HashMap<AnimationNodeIndex, f32>,
) -> Vec<crate::audio::creature_sound::ClipSound> {
    let dispatching = animating && paragon_core::conversation::cutscene::dispatch_mapped_sounds(mapped, fires);
    // A node set twice (two actions of one clip) is at the time and weight set last, as the player has it.
    let set: HashMap<AnimationNodeIndex, (f32, f32)> = playing
        .iter()
        .map(|&(node, weight, time)| (node, (weight, time)))
        .collect();
    let mut out = Vec::new();
    if dispatching {
        for (node, &(weight, time)) in &set {
            if let (Some(sounds), Some(&from)) = (sounds.get(node), heard.get(node)) {
                out.extend(sounds.crossed(from, time).map(|e| sounds.sound(entity, e, weight)));
            }
        }
    }
    *heard = set.into_iter().map(|(node, (_, time))| (node, time)).collect();
    out
}

/// Each actor's clips made ready once it is drawn: its animations' clips from the cut's own blend
/// tree, and its pose's, added to its graph; what it was playing stopped, its walk stopped.
fn prepare(
    install: Res<crate::world::level::Install>,
    mut cutscenes: ResMut<Cutscenes>,
    mut commands: Commands,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: crate::audio::creature_sound::NamedClips,
    world: Res<ScriptWorld>,
    mut dialogue: ResMut<crate::conversation::dialogue::Dialogue>,
    mut hacks: Local<Option<AniHacks>>,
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
        let leader = paragon_core::game::party::membership::leader(&world.0);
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
            acted.entering = None;
            acted.transition = None;
            acted.sounds.clear();
            acted.heard.clear();
            acted.stop_names.clear();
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
        let entry =
            hacks.find_follower_ani_hack_entry(acted.object.and_then(|o| world.0.get(o)).map(|o| o.tag.as_str()));
        let plays_humanoid = tree.map(|t| {
            install
                .0
                .worksheet_cell(2, t.appearance, "PlayHumanoidAnimations")
                .ok()
                .and_then(|c| c.number())
                .is_some_and(|p| p != 0.0)
        });
        let applied = apply_follower_ani_hack(
            entry,
            playing.cut.actors[i].pose.is_some(),
            playing.cut.actors[i].pose_humanoid,
            plays_humanoid,
            playing.cut.actors[i].actions.iter().map(|x| {
                (x.kind_type == ANIMATION)
                    .then(|| install.0.tree_node_clip(&tree_name, &x.animation).unwrap_or_default())
            }),
        );
        if applied.is_some() && !acted.state.pose.stripped {
            // `ApplyFollowerAniHack` (0x007E33C0, at 0x007E3CED) runs before the bind's `UpdatePoseTransition` (0x007E3CF4):
            // the transition is made again from the record as the bind found it, with +0x4DF set.
            let mut found = acted.record_found;
            acted.state.pose.strip();
            acted.state.pose.update_pose_transition(found.as_mut());
            if let (Some(found), Some(object)) = (found, acted.object)
                && let Some(record) = dialogue.participants_mut().and_then(|p| p.pose_record(object))
            {
                *record = found;
            }
        }
        if let Some(applied) = &applied {
            playing.plain = None;
            for (x, &removed) in playing.cut.actors[i].actions.iter_mut().zip(&applied.removed) {
                if removed {
                    x.kind_type = STRIPPED;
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
        let mut layers: Option<Layers> = None;
        let mut node_of = |file: String, graph: &mut AnimationGraph| {
            *made.entry(file.clone()).or_insert_with(|| {
                let clip = crate::creature::anim::read_clip(&install.0, &file);
                match clip {
                    Ok(clip) => {
                        // Named, so a stop lets go the sounds it kept by its name (`ReleaseClipAttachments` 0x00A603C0).
                        let handle =
                            clip_assets.add(crate::creature::anim::bevy_clip(&clip, &rest.0), &file, clip.length);
                        // Each clip on its flags' layer (creature::anim::Layers): an additive clip's keys are deltas (an
                        // eye's jitter is a few degrees about the rest, its first key the identity), put on over what the
                        // rest plays, not the pose they would be read as (the eyes rolled white); an override clip (a
                        // face's `cs_f.*`, `mh_o.rct_odmg_v1`) replaces the pose where it keys by its weight. The rest is
                        // blended in the normal layer, as it was under the root.
                        let sampling = Sampling::of(clip.additive, clip.is_override);
                        let parent = layers.get_or_insert_with(|| Layers::new(graph)).parent(sampling);
                        Some(Clip {
                            node: graph.add_clip(handle, 1.0, parent),
                            length: clip.length,
                            sampling,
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
                    let clip = node_of(file.clone(), &mut graph);
                    if let Some(node) = with_sounds(acted, &install.0, clip, &file) {
                        acted.clips.insert(n, node);
                        acted.stop_names.insert(node.node, x.animation.clone());
                    }
                }
                None => warn!("cutscene {}: {tree_name} has no {}", playing.name, x.animation),
            }
        }
        if let Some(applied) = &applied {
            // Its pose gives way to the entry's IdleAnimation, `pause` with none (0x007E360C-0x007E3647).
            let idle = applied.idle.as_str();
            if let Some(file) = tree.and_then(|t| idle_clip(&install.0, t, idle)) {
                let clip = node_of(file.clone(), &mut graph);
                acted.pose = with_sounds(acted, &install.0, clip, &file);
                if let Some(pose) = acted.pose {
                    acted.stop_names.insert(pose.node, idle.to_owned());
                }
            } else {
                acted.pose = None;
            }
        } else if let Some(pose) = actor.pose {
            let name = format!("pose_{pose}");
            match install.0.tree_node_clip(&tree_name, &name) {
                Some(file) => {
                    let clip = node_of(file.clone(), &mut graph);
                    acted.pose = with_sounds(acted, &install.0, clip, &file);
                    if let Some(pose) = acted.pose {
                        acted.stop_names.insert(pose.node, name);
                    }
                }
                None => debug!("cutscene {}: {tree_name} has no pose_{pose}", playing.name),
            }
        }
        // The entering and transition clips the bind named (`UpdatePoseTransition` 0x007CE490), from the cut's tree as the pose's.
        acted.entering = None;
        acted.transition = None;
        let named = [acted.state.pose.entering_clip(), acted.state.pose.transition_clip()];
        for (n, name) in named.into_iter().enumerate() {
            let Some(name) = name else { continue };
            let Some(file) = install.0.tree_node_clip(&tree_name, &name) else {
                debug!("cutscene {}: {tree_name} has no {name}", playing.name);
                continue;
            };
            let clip = node_of(file.clone(), &mut graph);
            let clip = with_sounds(acted, &install.0, clip, &file);
            if let Some(c) = clip {
                acted.stop_names.insert(c.node, name);
            }
            if n == 0 {
                acted.entering = clip;
            } else {
                acted.transition = clip;
            }
        }
        player.stop_all();
        if let Some(mut transitions) = transitions {
            acted.row_before = Some(transitions.row());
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
/// at once, on `SkipDialogMessage` (Escape, the conversation mode's), for as long as the line's cut plays.
fn skip(
    mut keys: MessageReader<crate::input::KeyMessage>,
    mut input: ResMut<crate::conversation::dialogue::DialogueInput>,
    mut cutscenes: ResMut<Cutscenes>,
    mut music: MessageWriter<crate::audio::music::MusicCommand>,
    mut movies: ResMut<crate::ui::video::Movies>,
    mut dialogue: Option<ResMut<crate::conversation::dialogue::Dialogue>>,
    mut offer: crate::conversation::dialogue::ReplyWorld,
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
    // A line's cut is played by the conversation, whose Skip it is: with none there is no Skip to take.
    if line && dialogue.is_none() {
        return;
    }
    let pressed = if line { dialog } else { cut };
    // A line's cut plays (state 3) from its start to the next line, holding its last frame: the conversation's Skip asks it
    // for its next marker all that while, after the replies are offered too (0x0068DC9F). The remote control's skip (a given
    // 0) is the key's; while the cut holds the replies any choice given skips, as there is none to choose.
    let given = line
        && match input.0 {
            Some(0) => true,
            Some(_) => dialogue.as_ref().is_some_and(|d| d.cut_holds_replies()),
            None => false,
        };
    if given {
        input.0 = None;
    }
    if !(asked || pressed || given) {
        return;
    }
    let sought = match dialogue.as_mut().filter(|_| line) {
        // `HandleMessage_SkipDialogMessage` 0x0068DC10 (core's `Playing::handle_message_skip_dialog_message`): ignored within
        // the lockout, the cut never asked; a cut with no marker left has its player's +0x1B4 set (0x0068DCCE), the byte a
        // script cutscene's skip to its end sets too.
        Some(dialogue) => {
            use paragon_core::conversation::playing::SkipDialog;
            let skip = dialogue.cut_skipped(&mut offer, &mut || playing.seek_marker());
            match skip {
                None | Some(SkipDialog::Ignored) => return,
                Some(SkipDialog::Sought) => true,
                Some(SkipDialog::Passed { cut_skipped, .. }) => {
                    playing.stop_on_release |= cut_skipped;
                    false
                }
            }
        }
        // A script cutscene's skip is `HandleMessage_SkipCutsceneMessage` (0x00691D60): with no marker left it also sets the
        // player's +0x1B4 and skips it to its end.
        None => playing.skip_cutscene(),
    };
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
        // A seek to a marker stops the cut's movie in its own step (`Playing::stop_movies`, ActionPlayMovie::Stop 0x007CE880);
        // a skip to the end, the cut let go at once, stops it here.
        movies.skip_cut(); // SeekToNextSkipMarker with none left, CALL 0x00691E23
        // Ended, the cut is let go as at its last frame, its sounds stopped by the +0x1B4 the skip set (`release`).
        info!("cutscene {} skipped to its end", playing.name);
    }
}

/// The clock moved on, the actors placed and their clips weighted; a script's cutscene finished at
/// its end. This is `GameModeCutscene::Update` (0x00692C60): the player's update, and when it answers false `MarkFinished`
/// (0x00691F40); else the focus room of the camera rig's place for the scene (light.rs, the host's room tracking) and a tick of the
/// area's sound objects (`AIUpdate`, slot 0x160, over the area's vector at +0x408: audio/ambience.rs, which runs in every
/// mode but loading); the bound objects `GameModeCutscene::HasActor` (0x00691EE0) answers for are `World::scene_bound`.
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
    (mut speak, mut clip_sounds): (
        MessageWriter<crate::audio::Speak>,
        MessageWriter<crate::audio::creature_sound::ClipSound>,
    ),
    mut sounds: MessageWriter<CutsceneSound>,
    speaking: Query<&crate::audio::Speaking>,
    mut dialogue: ResMut<crate::conversation::dialogue::Dialogue>,
    shown: Res<crate::world::level::AreaToShow>,
    mut hush: MessageWriter<crate::audio::Hush>,
) {
    let Some(playing) = cutscenes.playing.as_mut() else {
        return;
    };
    // A cut with a movie of its own plays the movie in its place with no step (state 2, 0x007E421A-0x007E427E); from its next
    // update on the player answers false (state 7, 0x007E458F), which finishes a script's cutscene (`MarkFinished` 0x00691F40)
    // and which the dialogue mode ignores (0x0068DF79).
    if let Some(plays) = rules::update_cut_movie(&playing.cut.movie, &mut playing.ending, &mut world.0.interface) {
        if plays {
            info!("cutscene {}: plays its movie {}", playing.name, playing.cut.movie);
        } else if playing.line.is_none()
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
        return;
    }
    let was_ended = playing.clock.ended;
    let sought = playing.step(time.delta_secs());
    if sought {
        // The clock went forward to a skip marker: `ResetActions` runs on every actor and the voice state (+0xE8) is cleared
        // (0x007E4306 not taken, 0x007E4337, 0x007E4377), cutting short a voice (its face with it: ActionSpeakLine::Stop 0x007CE660), a sound (ActionSound::Stop 0x007CD2D0) and a movie (ActionPlayMovie::Stop 0x007CE880, `Playing::stop_movies` in the step: the seek runs in state 3, not the state 5 its test at 0x007CE8B6 lets off).
        hush.write(crate::audio::Hush(if playing.line.is_some() {
            crate::audio::VoiceSlot::Conversation
        } else {
            crate::audio::VoiceSlot::Cutscene
        }));
        sounds.write(CutsceneSound::StopAll);
        info!("cutscene {} skipped to {:.2} s", playing.name, playing.clock.t);
    }
    // A movie action's Stop ran (0x007CE880: at its length, ActionPlayMovie::Update 0x007CE867, or by a seek's ResetActions):
    // the player is stopped (its slot +0x18, 0x007CE8CF) before what the step started after it is queued, and the OnMovie
    // ducking's stops go to the sounds.
    if !playing.movie_stops.is_empty() {
        movies.skip_cut();
        world.0.interface.sounds.append(&mut playing.movie_stops);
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
    for (path, actor) in playing.sound_requests.drain(..) {
        info!("cutscene {}: sound {path} at {:.2} s", playing.name, playing.clock.t);
        sounds.write(CutsceneSound::Play { path, actor });
    }
    // ActionSpeakLine's CALL to BuildVoiceOverName, 0x007DC329.
    let female = paragon_core::conversation::playing::voice_female(&world.0);
    let requests = std::mem::take(&mut playing.voice_requests);
    for (bank, text, speaker, actor) in requests {
        // At the line's start, where the player has an area, the line's event takes the reverb preset of the actor's place
        // (`CCArea::GetReverbPresetAtPoint` CALL 0x007CF906, `SetReverbPresetName` CALL 0x007CF913).
        let at = playing
            .actors
            .get(actor)
            .and_then(|a| a.position.glam())
            .unwrap_or(Vec3::ZERO);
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
                keep_previous: None,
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
                keep_previous: None,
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
    // ActionChangeVisibility (0x007D44C0): `Actor::SetVisible` once for each live update the step made (core's
    // `set_visible_calls`), which runs or takes off the creature's effects where its model changes sides of the scene.
    // The engine's actor has its model from its bind; one not prepared here yet keeps its calls for the frame it is.
    for i in 0..playing.actors.len() {
        if !playing.actors[i].prepared {
            continue;
        }
        for visible in std::mem::take(&mut playing.actors[i].set_visible_calls) {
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
        // The room `Actor::UpdateRoom` (0x007D06C0) gave the model of a figure of the cut's own, which nothing else gives one.
        let own = acted.figure || acted.object.is_none();
        if let (Some(entity), Some(room), true) = (acted.entity, acted.room, own) {
            commands
                .entity(entity)
                .try_insert(crate::render::figure_light::HeldRoom(room));
        }
    }
    let live: Vec<Vec<(usize, f32, f32)>> = (0..playing.actors.len()).map(|i| playing.weights(i)).collect();
    let fires = paragon_core::conversation::cutscene::load_fires_clip_events(playing.cut.clip_events);
    for (i, acted) in playing.actors.iter_mut().enumerate() {
        let Some(entity) = acted.entity.filter(|_| acted.prepared) else {
            continue;
        };
        if sought {
            // Inferred (#169): the seek's `ResetActions` (0x007D0B20) runs each action's slot 0xC, ActionPlayAnimation's
            // unread; taken as starting its clips again, so that the jump's span fires none of their events.
            acted.heard.clear();
        }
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
        commands
            .entity(entity)
            .try_insert(crate::render::vfx::lights::CutLight(acted.light));
        // A linked model is placed by its node ([`drive_links`]).
        if acted.link.is_none() {
            if let Some(p) = acted.position {
                at.translation = p.glam();
            }
            if let Some(q) = acted.orientation {
                at.rotation = q.glam();
            }
        }
        // A line's face the cut begins (ActionAnimateFace's first run, `Play(name, anim, 0, level, 0)` through the player's slot
        // 6): `PlayAnimation` stops whatever face it had first, whose pose eases out under the new one.
        if let Some(&(_, n, text, _, head_move)) = faces_begun.iter().find(|b| b.0 == i)
            && let Some(face) = crate::creature::face::named(&install.0, &format!("{text}_m"))
        {
            let level = i32::from(head_move);
            // A set without the animation still stops the face (PlayAnimation runs, its PlayAnim fails): not begun.
            let played = face.is_some();
            commands.entity(entity).queue_silenced(move |mut e: EntityWorldMut| {
                crate::creature::face::play_animation(&mut e, face, level)
            });
            if played {
                faces_played.push((i, n));
            }
        }
        // A seek leaves the face where it is: the action's seek path (`SeekAnimation` 0x00850BB0, called at 0x007CEAA9) acts only
        // in the player's state 5 (0x007CEA56), which `CutscenePlayer::Update` (0x007E3D30) enters only with the +0x99 bit 4,
        // set by none of the player's writers (the constructor, `Start`, `Skip`, `SetBlockingLoad`).
        let Some(mut player) = player else { continue };
        if acted.clips.is_empty() && acted.pose.is_none() && acted.entering.is_none() && acted.transition.is_none() {
            continue;
        }
        // The pose machinery takes what the weights leave, overlays not counted (+0x4E4, 0x007D62A3). Each clip is played at the
        // weight Bevy takes for its list's (an override clip's share of the pose: `Sampling::layer_weight`).
        let mut playing_now: Vec<(AnimationNodeIndex, f32, f32, f32)> = Vec::new();
        let mut total = 0.0;
        for &(n, weight, clip_time) in &live[i] {
            if let Some(clip) = acted.clips.get(&n) {
                if !clip.overlay() {
                    total += weight;
                }
                playing_now.push((clip.node, clip.sampling.layer_weight(weight), clip_time, clip.length));
            }
        }
        // `UpdateFollowerAniHack` (0x007D6140) for an actor with a pose (+0x450): the entering clip, the transition clip and
        // the loop as core's step says ([`rules::follower_pose_step`]); a clip of no weight is left unplayed. The loop's time
        // goes to the creature's participant record (+0xC, 0x007D6601), where the next line's actor takes it up.
        if playing.cut.actors[i].pose.is_some() {
            let step = rules::follower_pose_step(playing.clock.t, &acted.state.pose, total);
            let (enter, transition, idle) = match step {
                rules::PoseStep::Before { enter } => (Some(enter), None, None),
                rules::PoseStep::Crossfade { enter, transition } => (enter, Some(transition), None),
                rules::PoseStep::Idle { idle } => (None, None, Some(idle)),
            };
            for (clip, played) in [
                (acted.entering, enter),
                (acted.transition, transition),
                (acted.pose, idle),
            ] {
                if let (Some(clip), Some((weight, time))) = (clip, played)
                    && weight > 0.0
                {
                    playing_now.push((clip.node, weight, time, clip.length));
                }
            }
            if let (Some((_, time)), Some(object)) = (idle, acted.object)
                && let Some(record) = dialogue.participants_mut().and_then(|p| p.pose_record(object))
            {
                record.time = time;
            }
        }
        let wanted: Vec<AnimationNodeIndex> = playing_now.iter().map(|p| p.0).collect();
        let stale: Vec<AnimationNodeIndex> = player
            .playing_animations()
            .map(|(node, _)| *node)
            .filter(|node| !wanted.contains(node))
            .collect();
        for node in stale {
            // A clip of the cut's no longer covering the time is removed (`RemoveAnimationsNotCovering` 0x007D6080 ->
            // `RemoveAnimation` 0x007CE290): stopped through the creature's animation set ([`stop_clip`]); any other node
            // the player has is only stopped.
            match acted.stop_names.get(&node) {
                Some(name) => stop_clip(&mut commands, entity, name, node),
                None => {
                    player.stop(node);
                }
            }
        }
        let mut set: Vec<(AnimationNodeIndex, f32, f32)> = Vec::with_capacity(playing_now.len());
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
            set.push((node, weight, seek));
        }
        let animating = !live[i].is_empty();
        let mapped = acted.object.is_some();
        for sound in hear_clips(entity, mapped, fires, animating, &acted.sounds, &set, &mut acted.heard) {
            clip_sounds.write(sound);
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
            walker.orientation = crate::vector::orientation_of(at.rotation);
            walker.path.clear();
            walker.next = 0;
            walker.speed = 0.0;
        }
        if let (Some(mut player), Some(mut transitions), Some(mut performer)) = (player, transitions, performer) {
            player.stop_all();
            let now = transitions.row();
            let rows = release.map_or(vec![paragon_core::game::performing::PAUSE_ROW], |(s, before)| {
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
                .or((row == paragon_core::game::performing::PAUSE_ROW).then_some(performer.pause));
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
        .map(|line| paragon_core::conversation::text::plain_line(&tags, &world.0, &line))
        .unwrap_or_default();
}

/// The cut's camera on the scene's: the game's frame turned to Bevy's (a camera looking along its
/// +y with +z up, Bevy's along -z with +y up), unsmoothed; its field of view the cut's over the
/// camera's aspect (render/pillarbox.rs), as the vertical one. The camera and field of view it found are given back at
/// once after (0x00692450, DAOLib dev/CAMERA.md; the camera rig keeps what it found, camera/rig.rs). It writes the
/// camera's pose when the cut's rig holds the camera.
fn drive_camera(
    cutscenes: Res<Cutscenes>,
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
    // No window with a size yet: nothing is drawn, and the camera has no aspect to divide by.
    let Some(aspect) = pillarbox.aspect() else { return };
    let (eye, turn, fov) = rules::player::get_camera_view((eye.core(), turn.core(), fov), aspect);
    let (eye, turn) = (eye.glam(), turn.glam());
    let forward = crate::coords::to_bevy(turn * Vec3::Y);
    let up = crate::coords::to_bevy(turn * Vec3::Z);
    pose.set(
        Transform::from_translation(crate::coords::to_bevy(eye)).looking_to(forward, up),
        fov.to_radians(),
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
    mut dialogue_dof: Local<Option<Vec<(String, f32)>>>,
    effects: Option<ResMut<crate::render::frame::FrameEffects>>,
) {
    let Some(mut effects) = effects else { return };
    let playing = cutscenes.playing.as_ref();
    effects.set_cut_effects(playing.map_or(&[], |p| p.frame_effects.as_slice()));
    let line = (playing.is_none() && dialogue.is_playing()).then(|| {
        dialogue_dof
            .get_or_insert_with(|| crate::render::dof::of_dialogue(&install.0))
            .as_slice()
    });
    effects.set_dialogue(line);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A main-hand (slot 3) weapon with a sheathed node and, where `drawn_node`, a drawn one, in a world of its own.
    fn wielded_world(slot: i32, drawn_node: bool) -> (World, crate::world::level::Wielded) {
        let mut world = World::new();
        let holder = world.spawn_empty().id();
        let sheathed = world.spawn_empty().id();
        let drawn = drawn_node.then(|| (world.spawn_empty().id(), Transform::from_xyz(0.0, 1.0, 0.0)));
        let w = crate::world::level::Wielded {
            holder,
            slot,
            sheathed: (sheathed, Transform::from_xyz(0.0, 2.0, 0.0)),
            drawn,
        };
        (world, w)
    }

    fn parent_of(world: &World, entity: Entity) -> Option<Entity> {
        world.get::<ChildOf>(entity).map(ChildOf::parent)
    }

    /// `ActionDrawWeapon::AttachSlot` (0x007CFDB0): a base item whose row has no cell in the column (GetInt false, the JZ at
    /// 0x007CFE30) attaches nothing: a weapon with no drawn node, asked drawn, stays on the node it hangs from.
    #[test]
    fn action_draw_weapon_attach_slot_0x007cfdb0_leaves_a_weapon_with_no_cell_where_it_hangs() {
        let (mut world, w) = wielded_world(3, false);
        attach_slot(&mut world.commands(), &w, false);
        world.flush();
        assert_eq!(parent_of(&world, w.holder), Some(w.sheathed.0));
        attach_slot(&mut world.commands(), &w, true);
        world.flush();
        assert_eq!(
            parent_of(&world, w.holder),
            Some(w.sheathed.0),
            "no drawn cell: not moved"
        );
        let (mut world, w) = wielded_world(3, true);
        attach_slot(&mut world.commands(), &w, true);
        world.flush();
        assert_eq!(parent_of(&world, w.holder), w.drawn.map(|(n, _)| n));
        assert_eq!(world.get::<Transform>(w.holder), w.drawn.map(|(_, at)| at).as_ref());
    }

    /// `ActionDrawWeapon::AttachSlot` (0x007CFDB0) is handed the appearance slot (MOVZX EDX, BL at 0x007CFE56), not a hand:
    /// slot 3's weapon follows the main hand's ask and slot 4's the off hand's.
    #[test]
    fn action_draw_weapon_attach_slot_0x007cfdb0_takes_the_ask_of_the_weapons_slot() {
        let (_, main) = wielded_world(crate::world::level::MAIN_HAND_SLOT, true);
        let (_, off) = wielded_world(4, true);
        for ask in [(true, false), (false, true), (true, true), (false, false)] {
            assert_eq!(main.of_hands(ask), ask.0, "{ask:?}");
            assert_eq!(off.of_hands(ask), ask.1, "{ask:?}");
        }
    }

    /// A cut's clip sounds are heard as `ActionPlayAnimation::Update` (0x007DB400) has them: only for an actor that drives an
    /// area's creature (`DispatchMappedCreatureAnimationSounds` 0x007CE560), only from an update with an animation action live,
    /// never on a clip's first update (`AddAnimation` 0x007CDF30 fires none; the later `SetAnimationTime` 0x007CE1B0 does), and
    /// a clip not set in an update starts again.
    #[test]
    fn a_mapped_creatures_clips_sound_from_their_second_update_while_an_animation_plays() {
        use crate::audio::creature_sound::ClipSounds;
        let node = AnimationNodeIndex::new(1);
        let step = daolib_sys::ClipEvent {
            time: 0.5,
            id: 9,
            text: "step".into(),
            ..Default::default()
        };
        let mut sounds = HashMap::default();
        sounds.insert(node, ClipSounds::new("clip".into(), vec![step]));
        let entity = Entity::PLACEHOLDER;
        let set = |time: f32| [(node, 1.0f32, time)];
        let was = |time: f32| -> HashMap<AnimationNodeIndex, f32> { [(node, time)].into_iter().collect() };

        let mut heard = HashMap::default();
        assert!(
            hear_clips(entity, true, true, true, &sounds, &set(0.6), &mut heard).is_empty(),
            "added: none fired"
        );
        assert_eq!(heard, was(0.6));
        let mut heard = was(0.4);
        let raised = hear_clips(entity, true, true, true, &sounds, &set(0.6), &mut heard);
        assert_eq!(raised.len(), 1);
        assert_eq!(
            (raised[0].entity, raised[0].id, raised[0].text.as_str()),
            (entity, 9, "step")
        );

        let mut heard = was(0.4);
        assert!(
            hear_clips(entity, false, true, true, &sounds, &set(0.6), &mut heard).is_empty(),
            "a figure"
        );
        let mut heard = was(0.4);
        assert!(
            hear_clips(entity, true, true, false, &sounds, &set(0.6), &mut heard).is_empty(),
            "no animation live"
        );
        assert_eq!(heard, was(0.6), "its events are dropped, its time moved on");

        hear_clips(entity, true, true, true, &sounds, &[], &mut heard);
        assert!(heard.is_empty(), "a clip not set starts again");
    }

    /// `CutscenePlayer::Load` (0x007E1910) stores the cut's field 5012 in the player's +0x11B (0x007E20E1), which
    /// `SetAnimationTime` (0x007CE1B0) passes to the seek: a cut whose file writes 0 there has a mapped creature's clip pass
    /// its events unheard, its time still moved on; one without the field (a cut as `Default` makes it) hears them.
    #[test]
    fn load_0x007e1910_a_cut_whose_file_stops_clip_events_hears_none() {
        use crate::audio::creature_sound::ClipSounds;
        let node = AnimationNodeIndex::new(1);
        let step = daolib_sys::ClipEvent {
            time: 0.5,
            id: 9,
            text: "step".into(),
            ..Default::default()
        };
        let mut sounds = HashMap::default();
        sounds.insert(node, ClipSounds::new("clip".into(), vec![step]));
        let entity = Entity::PLACEHOLDER;
        let was = |time: f32| -> HashMap<AnimationNodeIndex, f32> { [(node, time)].into_iter().collect() };
        let hear = |cut: &Cutscene| {
            let fires = paragon_core::conversation::cutscene::load_fires_clip_events(cut.clip_events);
            let mut heard = was(0.4);
            let raised = hear_clips(entity, true, fires, true, &sounds, &[(node, 1.0, 0.6)], &mut heard);
            (raised.len(), heard)
        };

        let silent = Cutscene {
            clip_events: Some(0),
            ..Default::default()
        };
        assert_eq!(hear(&silent), (0, was(0.6)));
        assert_eq!(hear(&Cutscene::default()), (1, was(0.6)));
    }

    /// A curve's slope at a time: core's `slope_at` (`Curve::SlopeAt` 0x007D2760) over the file's vertices.
    fn slope_at(curve: &daolib_sys::CutsceneCurve, time: f32) -> f32 {
        let cut = Cutscene {
            actors: vec![CutsceneActor {
                actions: vec![CutsceneAction {
                    curves: vec![curve.clone()],
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        rules::slope_at(&plain_actors(&cut)[0].actions[0].curves[0], time)
    }

    /// An actor as the step reads it.
    fn plain(actor: &CutsceneActor) -> step::Actor {
        let cut = Cutscene {
            actors: vec![actor.clone()],
            ..Default::default()
        };
        plain_actors(&cut).remove(0)
    }

    fn core_stage(stage: (Vec3, Quat)) -> (paragon_core::math::Vec3, CoreQuat) {
        (stage.0.core(), stage.1.core())
    }

    /// Where a position track puts its actor at a time (core's `step::track_position`, 0x007D0660).
    fn position_at(actor: &CutsceneActor, track: &CutsceneAction, time: f32, stage: (Vec3, Quat)) -> Vec3 {
        let c = Vec3::new(sample(track, 0, time), sample(track, 1, time), sample(track, 2, time));
        step::track_position(&plain(actor), c.core(), core_stage(stage)).glam()
    }

    /// How an orientation track turns its actor at a time (core's `step::track_orientation`, 0x007CF6B0).
    fn orientation_at(actor: &CutsceneActor, track: &CutsceneAction, time: f32, stage: (Vec3, Quat)) -> Quat {
        let angles = Vec3::new(sample(track, 0, time), sample(track, 1, time), sample(track, 2, time));
        step::track_orientation(&plain(actor), angles.core(), core_stage(stage)).glam()
    }

    /// The turn an orientation-follows-curve action gives (core's `step::heading_turn`).
    fn heading_turn(velocity: Vec3, stage: (Vec3, Quat)) -> Quat {
        step::heading_turn(velocity.core(), core_stage(stage)).glam()
    }

    /// `step::jump_to_place_pose` over the shim's stage file and the app's vectors, for the tests of a jump with a file.
    fn jump_to_place_pose(
        file: Option<&daolib_sys::Stage>,
        tag: &str,
        look_at: &str,
        s: Vec3,
        q: Quat,
        snap: impl Fn(Vec3) -> Vec3,
    ) -> (Vec3, Quat) {
        let place = |tag: &str| {
            let p = file?.place(tag)?;
            Some((
                paragon_core::math::Vec3::from_array(p.position),
                CoreQuat::from_array(p.orientation),
            ))
        };
        let (at, turn) = step::jump_to_place_pose(file.is_some(), place, tag, look_at, s.core(), q.core(), |p| {
            snap(p.glam()).core()
        });
        (at.glam(), turn.glam())
    }

    /// `step::snap_to_walkmesh` over the app's vectors and the ground's own trace (a place as three floats).
    fn snap_to_walkmesh(place: Vec3, trace: impl Fn([f32; 3], f32) -> Option<f32>) -> Option<Vec3> {
        step::snap_to_walkmesh(place.core(), |p, range| trace(p.to_array(), range)).glam()
    }
    use paragon_core::conversation::cutscene::HENCHMAN_TARGET;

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
        let mut stamp = paragon_core::rendering::light_group::LayoutStamp::default();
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
        let mut loaded = paragon_core::rendering::shadow_maps::ShadowReach::default();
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
            paragon_core::rendering::shadow_maps::ShadowReach::default()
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
                paragon_core::world::state::object::ObjectType::Area,
                "area",
                "area",
                world.0.module(),
                Vec3::ZERO.core(),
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
                let object = world.0.add(
                    paragon_core::world::state::object::ObjectType::Creature,
                    tag,
                    tag,
                    area,
                    Vec3::new(1.0, 2.0, 0.0).core(),
                );
                let entity = ecs.spawn(bound).id();
                let acted = &mut playing.actors[i];
                acted.entity = Some(entity);
                acted.object = Some(object);
                acted.bound_at = Some(bound);
                acted.bound_place = world.0.get(object).map(|o| (o.position, o.facing()));
                // Its track moved its drawing.
                acted.position = Some(Vec3::new(4.0, 4.0, 0.0)).core();
                entities.push((entity, object));
            }
            // A script's SetPosition on the first during the cut (UT_LocalJump).
            world.0.get_mut(entities[0].1).unwrap().position = Vec3::new(350.0, 332.0, 37.0).core();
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
        assert_eq!(
            line[0],
            (Vec3::new(350.0, 332.0, 37.0), Vec3::new(350.0, 332.0, 37.0).core())
        );
        assert_eq!(line[1], (Vec3::new(10.0, 0.0, 0.0), Vec3::new(10.0, 0.0, 0.0).core()));
        let script = release_with(None);
        assert_eq!(script[0].0, Vec3::new(1.0, 2.0, 0.0));
        assert_eq!(script[1].0, Vec3::new(1.0, 2.0, 0.0));
    }

    /// Fixture: where each object of [`bound_cut`] stood when bound.
    const BOUND_AT: Vec3 = Vec3::new(1.0, 2.0, 0.0);
    /// Fixture: each actor's FinalPos in [`bound_cut`], on an identity stage.
    const FINAL_AT: Vec3 = Vec3::new(10.0, 0.0, 0.0);

    /// A cut whose actors are each bound to a new object of `kinds` in `area`, standing at [`BOUND_AT`] as bound, drawn
    /// there, its track having moved it, its FinalPos [`FINAL_AT`] on an identity stage.
    fn bound_cut(
        ecs: &mut World,
        world: &mut ScriptWorld,
        area: u32,
        kinds: &[paragon_core::world::state::object::ObjectType],
        line: Option<LineKey>,
    ) -> (Playing, Vec<(Entity, u32)>) {
        let actor = CutsceneActor {
            final_position: FINAL_AT.to_array(),
            final_orientation: [0.0, 0.0, 0.0, 1.0],
            ..default()
        };
        let cut = Cutscene {
            actors: vec![actor; kinds.len()],
            ..default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), line);
        let mut bound = Vec::new();
        for (i, &kind) in kinds.iter().enumerate() {
            let tag = format!("o{i}");
            let object = world.0.add(kind, &tag, &tag, area, BOUND_AT.core());
            let entity = ecs.spawn(Transform::from_translation(BOUND_AT)).id();
            let acted = &mut playing.actors[i];
            acted.entity = Some(entity);
            acted.object = Some(object);
            acted.bound_at = Some(Transform::from_translation(BOUND_AT));
            acted.bound_place = world.0.get(object).map(|o| (o.position, o.facing()));
            acted.position = Some(Vec3::new(4.0, 4.0, 0.0)).core();
            bound.push((entity, object));
        }
        (playing, bound)
    }

    fn area_of(world: &mut ScriptWorld, tag: &str) -> u32 {
        let module = world.0.module();
        world.0.add(
            paragon_core::world::state::object::ObjectType::Area,
            tag,
            tag,
            module,
            Vec3::ZERO.core(),
        )
    }

    fn release_now(
        ecs: &mut World,
        playing: Playing,
        world: &mut ScriptWorld,
        participants: Option<&mut Participants>,
    ) {
        let mut queue = bevy::ecs::world::CommandQueue::default();
        let mut commands = Commands::new(&mut queue, ecs);
        release(&mut commands, playing, world, participants);
        queue.apply(ecs);
    }

    /// `CutscenePlayer::Teardown` (0x007E10A0): only a creature set at its stage end place has its attached areas of effect
    /// carried to it (`CCCreature::ReattachAreasOfEffect` 0x006B3070, CALL at 0x007E14FC, in the branch from 0x007E1402); one
    /// a script moved during the cut (0x007E1503) and one put back as bound (0x007E1513) leave theirs where they were.
    #[test]
    fn teardown_0x007e10a0_carries_areas_of_effect_only_to_a_stage_place() {
        /// Fixture: a living creature's health.
        const HEALTH: f32 = 10.0;
        /// The property kind of a current value (core's `world::properties::CURRENT`, not exported).
        const CURRENT: i32 = 3;
        let run = |line: Option<LineKey>, moved: bool| {
            let mut ecs = World::new();
            let mut world = ScriptWorld::default();
            let area = area_of(&mut world, "area");
            let (playing, bound) = bound_cut(
                &mut ecs,
                &mut world,
                area,
                &[paragon_core::world::state::object::ObjectType::Creature],
                line,
            );
            let creature = bound[0].1;
            world
                .0
                .get_mut(creature)
                .unwrap()
                .properties
                .insert((paragon_core::game::combat::HEALTH, CURRENT), HEALTH);
            let aoe = world.0.add(
                paragon_core::world::state::object::ObjectType::AreaOfEffect,
                "",
                "",
                area,
                Vec3::ZERO.core(),
            );
            world.0.get_mut(aoe).unwrap().aoe = Some(paragon_core::game::combat::aoe::AoeData {
                shape: b'S',
                radius: 3.0,
                owner: creature,
                ..Default::default()
            });
            if moved {
                world.0.get_mut(creature).unwrap().position = Vec3::new(30.0, 0.0, 0.0).core();
            }
            release_now(&mut ecs, playing, &mut world, None);
            (
                world.0.get(creature).unwrap().position,
                world.0.get(aoe).unwrap().position,
            )
        };
        let line = || -> Option<LineKey> { Some(("c".into(), 1)) };
        assert_eq!(run(line(), false), (FINAL_AT.core(), FINAL_AT.core()), "stage place");
        assert_eq!(
            run(line(), true),
            (Vec3::new(30.0, 0.0, 0.0).core(), Vec3::ZERO.core()),
            "moved by a script"
        );
        assert_eq!(run(None, false), (BOUND_AT.core(), Vec3::ZERO.core()), "put back");
    }

    /// 0x007E1381/0x007E138B: a placeable in a line's cut goes back to where it was bound (0x007E1513), not to its FinalPos as an
    /// unmoved creature does; an object neither creature nor placeable is passed by (0x007E1359), left where it is drawn.
    #[test]
    fn teardown_0x007e10a0_puts_a_placeable_back_and_passes_other_objects_by() {
        let mut ecs = World::new();
        let mut world = ScriptWorld::default();
        let area = area_of(&mut world, "area");
        let kinds = [
            paragon_core::world::state::object::ObjectType::Placeable,
            paragon_core::world::state::object::ObjectType::Creature,
            paragon_core::world::state::object::ObjectType::Waypoint,
        ];
        let (playing, bound) = bound_cut(&mut ecs, &mut world, area, &kinds, Some(("c".into(), 1)));
        let drawn = Vec3::new(5.0, 5.0, 0.0);
        ecs.entity_mut(bound[2].0).insert(Transform::from_translation(drawn));
        release_now(&mut ecs, playing, &mut world, None);
        let at = |i: usize| ecs.get::<Transform>(bound[i].0).unwrap().translation;
        assert_eq!(at(0), BOUND_AT, "placeable");
        assert_eq!(at(1), FINAL_AT, "creature");
        assert_eq!(at(2), drawn, "waypoint");
    }

    /// 0x007E1336: each bound object takes its automatic showing back (+0x23D = 1), wherever it stands, not only those of the
    /// area the teardown resumes.
    #[test]
    fn teardown_0x007e10a0_gives_each_bound_object_its_automatic_showing_back() {
        let mut ecs = World::new();
        let mut world = ScriptWorld::default();
        let area = area_of(&mut world, "area");
        let elsewhere = area_of(&mut world, "other");
        world.0.stage_area = Some(area);
        let (playing, bound) = bound_cut(
            &mut ecs,
            &mut world,
            elsewhere,
            &[paragon_core::world::state::object::ObjectType::Creature],
            None,
        );
        world.0.get_mut(bound[0].1).unwrap().shown_automatic = false;
        release_now(&mut ecs, playing, &mut world, None);
        assert!(world.0.get(bound[0].1).unwrap().shown_automatic);
    }

    /// 0x007E1784: after the bound objects the player's area is resumed (`CCArea::ResumeAfterCutscene` 0x0067CAD0): an object
    /// of it that the cut never bound is shown and takes its automatic showing back; another area's is not touched.
    #[test]
    fn teardown_0x007e10a0_resumes_the_current_area() {
        let mut ecs = World::new();
        let mut world = ScriptWorld::default();
        let area = area_of(&mut world, "area");
        let elsewhere = area_of(&mut world, "other");
        world.0.stage_area = Some(area);
        let here = world.0.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "here",
            "here",
            area,
            Vec3::ZERO.core(),
        );
        let away = world.0.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "away",
            "away",
            elsewhere,
            Vec3::ZERO.core(),
        );
        for o in [here, away] {
            let x = world.0.get_mut(o).unwrap();
            x.shown_in_room = false;
            x.shown_automatic = false;
        }
        world.0.shown_on.clear();
        let playing = Playing::new("t".into(), Cutscene::default(), (Vec3::ZERO, Quat::IDENTITY), None);
        release_now(&mut ecs, playing, &mut world, None);
        let x = world.0.get(here).unwrap();
        assert!(x.shown_in_room && x.shown_automatic);
        assert!(world.0.shown_on.contains(&here));
        let y = world.0.get(away).unwrap();
        assert!(!y.shown_in_room && !y.shown_automatic);
    }

    /// 0x007E170B: each placed object is unbound (`UnbindObject` 0x007CF3D0); in a line's cut that marks its creature for
    /// removal from the conversation's participants, and leaves one the cut did not bind unmarked.
    #[test]
    fn teardown_0x007e10a0_unbinds_a_line_cuts_creatures() {
        let mut ecs = World::new();
        let mut world = ScriptWorld::default();
        let area = area_of(&mut world, "area");
        let (playing, bound) = bound_cut(
            &mut ecs,
            &mut world,
            area,
            &[
                paragon_core::world::state::object::ObjectType::Creature,
                paragon_core::world::state::object::ObjectType::Creature,
            ],
            Some(("c".into(), 1)),
        );
        let other = world.0.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "other",
            "other",
            area,
            Vec3::ZERO.core(),
        );
        let mut participants = Participants::default();
        for o in [bound[0].1, bound[1].1, other] {
            participants.add_participant(o);
        }
        release_now(&mut ecs, playing, &mut world, Some(&mut participants));
        assert_eq!(participants.remove_marked().1, vec![bound[0].1, bound[1].1]);
    }

    /// 0x007E1402: a creature not put back that still stands as bound goes to its stage end place whether or not a track of the
    /// cut ever placed its actor: the record's FinalPos (+0x1C) is read with no such test.
    #[test]
    fn teardown_0x007e10a0_sends_an_unmoved_creature_no_track_placed_to_its_stage_end_place() {
        let mut ecs = World::new();
        let mut world = ScriptWorld::default();
        let area = area_of(&mut world, "area");
        let (mut playing, bound) = bound_cut(
            &mut ecs,
            &mut world,
            area,
            &[paragon_core::world::state::object::ObjectType::Creature],
            Some(("c".into(), 1)),
        );
        playing.actors[0].position = None;
        release_now(&mut ecs, playing, &mut world, None);
        assert_eq!(ecs.get::<Transform>(bound[0].0).unwrap().translation, FINAL_AT);
        assert_eq!(world.0.get(bound[0].1).unwrap().position, FINAL_AT.core());
    }

    /// 0x007E142D..0x007E14CA: the stage end place is the stage's place plus FinalPos turned by the stage's orientation, and the
    /// creature faces the way the stage turns FinalOri's forward axis: on a stage a quarter turn about z, FinalPos (10, 0, 0)
    /// lies along the world's y and the facing is the quarter turn.
    #[test]
    fn teardown_0x007e10a0_places_a_creature_on_a_turned_stage() {
        let mut ecs = World::new();
        let mut world = ScriptWorld::default();
        let area = area_of(&mut world, "area");
        let (mut playing, bound) = bound_cut(
            &mut ecs,
            &mut world,
            area,
            &[paragon_core::world::state::object::ObjectType::Creature],
            Some(("c".into(), 1)),
        );
        let stage_at = Vec3::new(100.0, 0.0, 0.0);
        playing.stage = (stage_at, Quat::from_rotation_z(90f32.to_radians()));
        release_now(&mut ecs, playing, &mut world, None);
        let drawn = ecs.get::<Transform>(bound[0].0).unwrap();
        assert!(drawn.translation.distance(stage_at + Vec3::Y * FINAL_AT.x) < 1e-4);
        assert!((drawn.rotation * Vec3::Y).distance(Vec3::NEG_X) < 1e-4);
        assert!((world.0.get(bound[0].1).unwrap().facing() - 90.0).abs() < 1e-3);
    }

    /// 0x007E1124 and 0x007E11B1: every actor is reset (`Actor::Reset` 0x007D8920: a bound creature's look-at told, one that is
    /// no participant of a conversation here) and destroyed (`~Actor` 0x007E04E0: a figure of the cut's own is gone); the
    /// creature is no longer the cut's (the player's state 7, 0x007E10E3: `release` takes the cut whole).
    #[test]
    fn teardown_0x007e10a0_resets_each_actor_and_removes_the_cuts_own_figures() {
        let mut ecs = World::new();
        let mut world = ScriptWorld::default();
        let area = area_of(&mut world, "area");
        let (mut playing, bound) = bound_cut(
            &mut ecs,
            &mut world,
            area,
            &[
                paragon_core::world::state::object::ObjectType::Creature,
                paragon_core::world::state::object::ObjectType::Creature,
            ],
            None,
        );
        playing.actors[1].object = None;
        playing.actors[1].figure = true;
        ecs.entity_mut(bound[0].0).insert(Acting);
        release_now(&mut ecs, playing, &mut world, None);
        assert!(ecs.get_entity(bound[1].0).is_err(), "the figure");
        let creature = ecs.entity(bound[0].0);
        assert!(
            creature
                .get::<crate::creature::lookat::ActorReset>()
                .is_some_and(|r| !r.participant)
        );
        assert!(!creature.contains::<Acting>());
        assert!(creature.contains::<Released>());
    }

    /// `CutscenePlayer::Start` (0x007CD0D0) sets +0x99 bit 1, with which Update's state 2 suspends the current area
    /// (`CCArea::SuspendForCutscene` 0x0067C980 with emit 1, 0x007E3F76): an object of that area outside the party is shown,
    /// and filed for its throttle's wake; one of another area is not touched.
    #[test]
    fn start_suspends_the_current_area_showing_its_objects() {
        let mut world = ScriptWorld::default();
        let module = world.0.module();
        let area = world.0.add(
            paragon_core::world::state::object::ObjectType::Area,
            "area",
            "area",
            module,
            Vec3::ZERO.core(),
        );
        let elsewhere = world.0.add(
            paragon_core::world::state::object::ObjectType::Area,
            "other",
            "other",
            module,
            Vec3::ZERO.core(),
        );
        world.0.stage_area = Some(area);
        let here = world.0.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "here",
            "here",
            area,
            Vec3::ZERO.core(),
        );
        let away = world.0.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "away",
            "away",
            elsewhere,
            Vec3::ZERO.core(),
        );
        for o in [here, away] {
            world.0.get_mut(o).unwrap().shown_in_room = false;
        }
        world.0.shown_on.clear();
        let playing = Playing::new("t".into(), Cutscene::default(), (Vec3::ZERO, Quat::IDENTITY), None);
        suspend_area(&mut world, &playing);
        assert!(world.0.get(here).unwrap().shown_in_room);
        assert!(world.0.shown_on.contains(&here));
        assert!(
            !world.0.get(away).unwrap().shown_in_room,
            "another area's object is not the suspend's"
        );
    }

    /// Once started, with +0x99 bit 2 clear, each object the player bound is shown in its room (slot 0x134 with 1,
    /// 0x007E4089-0x007E409F), wherever it stands, and filed for its throttle's wake; one already shown is not filed again.
    #[test]
    fn start_shows_each_object_the_player_bound() {
        let mut world = ScriptWorld::default();
        let module = world.0.module();
        let area = world.0.add(
            paragon_core::world::state::object::ObjectType::Area,
            "area",
            "area",
            module,
            Vec3::ZERO.core(),
        );
        let elsewhere = world.0.add(
            paragon_core::world::state::object::ObjectType::Area,
            "other",
            "other",
            module,
            Vec3::ZERO.core(),
        );
        world.0.stage_area = Some(area);
        let hidden = world.0.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "hidden",
            "hidden",
            elsewhere,
            Vec3::ZERO.core(),
        );
        let shown = world.0.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "shown",
            "shown",
            elsewhere,
            Vec3::ZERO.core(),
        );
        world.0.get_mut(hidden).unwrap().shown_in_room = false;
        world.0.get_mut(shown).unwrap().shown_in_room = true;
        world.0.shown_on.clear();
        let cut = Cutscene {
            actors: vec![CutsceneActor::default(), CutsceneActor::default()],
            ..default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.actors[0].object = Some(hidden);
        playing.actors[1].object = Some(shown);
        suspend_area(&mut world, &playing);
        assert!(world.0.get(hidden).unwrap().shown_in_room);
        assert!(world.0.get(shown).unwrap().shown_in_room);
        assert_eq!(world.0.shown_on, vec![hidden]);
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
            paragon_core::world::state::object::ObjectType::Area,
            "area",
            "area",
            world.0.module(),
            Vec3::ZERO.core(),
        );
        let cut = Cutscene {
            actors: vec![CutsceneActor::default(), CutsceneActor::default()],
            ..default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), Some(("c".into(), 1)));
        let mut participants = Participants::default();
        let mut entities = Vec::new();
        for (i, tag) in ["listed", "unlisted"].into_iter().enumerate() {
            let object = world.0.add(
                paragon_core::world::state::object::ObjectType::Creature,
                tag,
                tag,
                area,
                Vec3::ZERO.core(),
            );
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

    /// `Actor::Reset` (0x007D8920) removes each clip the actor put on its model (`RemoveAnimation` 0x007CE290 for every clip
    /// record, the loop at 0x007D8940, and for the pose clips at 0x007D89FE on): at the teardown the cut's clips are
    /// stopped on a mapped creature, and a clip the cut did not put on plays on.
    #[test]
    fn actor_reset_0x007d8920_stops_each_clip_the_cut_put_on_the_model() {
        let (cuts, own) = (AnimationNodeIndex::new(1), AnimationNodeIndex::new(2));
        let mut ecs = World::new();
        let mut world = ScriptWorld::default();
        let cut = Cutscene {
            actors: vec![CutsceneActor::default()],
            ..default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        let mut player = AnimationPlayer::default();
        player.start(cuts);
        player.start(own);
        let entity = ecs.spawn((Transform::default(), player, Acting)).id();
        playing.actors[0].entity = Some(entity);
        playing.actors[0].stop_names.insert(cuts, "clip".into());
        let mut queue = bevy::ecs::world::CommandQueue::default();
        let mut commands = Commands::new(&mut queue, &ecs);
        release(&mut commands, playing, &mut world, None);
        queue.apply(&mut ecs);
        let player = ecs.get::<AnimationPlayer>(entity).unwrap();
        assert!(!player.is_playing_animation(cuts));
        assert!(player.is_playing_animation(own));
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

    /// The default camera of the place a StageCameraDefault JumpToCamera's tag names, as
    /// `Stage::GetPlaceDefaultCamera` (0x007D1E10) gives it through `Stage::FindPlaceByTag` (0x007D19A0).
    fn place_default_camera(places: Vec<daolib_sys::StagePlace>, tag: &str) -> String {
        let file = daolib_sys::Stage {
            places,
            cameras: vec![],
        };
        let action = CutsceneAction {
            kind_type: JUMP_TO_CAMERA,
            tag: tag.into(),
            stage_camera_default: true,
            ..default()
        };
        camera_tag(&action, &file, &Cutscene::default(), None)
    }

    fn stage_place(tag: &str, camera: &str) -> daolib_sys::StagePlace {
        daolib_sys::StagePlace {
            tag: tag.into(),
            position: [0.0; 3],
            orientation: [0.0, 0.0, 0.0, 1.0],
            default_camera: camera.into(),
        }
    }

    #[test]
    fn get_place_default_camera_gives_the_matching_places_default_camera() {
        let places = vec![stage_place("a", "cam_a"), stage_place("b", "cam_b")];
        assert_eq!(place_default_camera(places.clone(), "b"), "cam_b");
        assert_eq!(place_default_camera(places, "a"), "cam_a");
    }

    #[test]
    fn get_place_default_camera_is_empty_where_no_place_has_the_tag() {
        assert_eq!(place_default_camera(vec![stage_place("a", "cam_a")], "c"), "");
        assert_eq!(place_default_camera(vec![], "a"), "");
    }

    #[test]
    fn get_place_default_camera_compares_tags_exactly_case_counting() {
        let places = vec![stage_place("Node", "cam_a")];
        assert_eq!(place_default_camera(places.clone(), "node"), "");
        assert_eq!(place_default_camera(places.clone(), "Nod"), "");
        assert_eq!(place_default_camera(places, "Node"), "cam_a");
    }

    #[test]
    fn get_place_default_camera_takes_the_first_place_with_the_tag() {
        let places = vec![stage_place("a", "first"), stage_place("a", "second")];
        assert_eq!(place_default_camera(places, "a"), "first");
    }

    #[test]
    fn get_place_default_camera_is_empty_for_a_place_without_one_and_stops_there() {
        // The first match ends the search even where its camera is empty: the later place's is not taken.
        let places = vec![stage_place("a", ""), stage_place("a", "second")];
        assert_eq!(place_default_camera(places, "a"), "");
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

    /// `CutscenePlayer::SetStageSpeaker` (0x007CD040) keeps the speaker it is given as is (+0x120), and `SetStageByTag`
    /// reads it back (0x007D2B2F): a StageAtCurrentLocation stage stands at that speaker and faces from it to the hero.
    #[test]
    fn set_stage_speaker_places_the_stage_at_the_speaker_facing_the_hero() {
        let line = ConversationLine {
            stage: "st".into(),
            stage_at_speaker: true,
            ..default()
        };
        let speaker = Vec3::new(1.0, 0.0, 0.0);
        let (at, turn) = set_stage_by_tag(&line, None, Vec3::ZERO, Some(speaker)).expect("the speaker's stage");
        assert_eq!(at, speaker);
        // The stage's forward (+Y) points from the speaker to the hero, here along -X.
        let forward = turn * Vec3::Y;
        assert!((forward - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-5, "{forward:?}");
    }

    /// `CutscenePlayer::SetStageSpeaker` (0x007CD040) overwrites +0x120 on every call: the stage follows the last
    /// speaker set, and nothing of an earlier one is kept.
    #[test]
    fn set_stage_speaker_uses_the_last_speaker_set() {
        let line = ConversationLine {
            stage: "st".into(),
            stage_at_speaker: true,
            ..default()
        };
        let hero = Vec3::new(0.0, 10.0, 0.0);
        let first = set_stage_by_tag(&line, None, hero, Some(Vec3::new(3.0, 0.0, 0.0))).expect("the first speaker");
        assert_eq!(first.0, Vec3::new(3.0, 0.0, 0.0));
        let (at, turn) = set_stage_by_tag(&line, None, hero, Some(Vec3::ZERO)).expect("the second speaker");
        assert_eq!(at, Vec3::ZERO);
        // Facing straight from the second speaker to the hero (+Y): the identity, nothing of the first speaker's heading.
        // By component, not `angle_between`, whose arccosine near a dot of 1 is coarser than this bound.
        assert!(
            turn.abs_diff_eq(Quat::IDENTITY, 1e-5) || turn.abs_diff_eq(-Quat::IDENTITY, 1e-5),
            "{turn:?}"
        );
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
        assert_eq!(playing.actors[0].position.glam(), Some(Vec3::new(5.0, 0.0, 0.0)));
        playing.clock.t = 2.0;
        playing.pose_all();
        assert_eq!(playing.actors[0].position.glam(), Some(Vec3::ZERO));
    }

    /// `ActionSound::Update` (0x007D3100): a sound started past its action's start begins at its event's beginning, as one
    /// started at its start does (`SetPlaybackPositionMs` at 0x007D32B7 is only on the path of the player's state 5,
    /// `CMP [ECX + 0x94], 5` at 0x007D325C, never entered).
    #[test]
    fn action_sound_update_0x007d3100_starts_a_late_sound_at_its_beginning() {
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
        playing.start_actions(true, SOUND_START + LATE);
        assert_eq!(playing.sound_requests, [("fx/door".to_string(), 0)]);
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.clock.t = SOUND_START;
        playing.start_actions(true, SOUND_START);
        assert_eq!(playing.sound_requests, [("fx/door".to_string(), 0)]);
    }

    /// `ActionSound::ActionSound` (0x007DA670): an action whose event path (field 5670) is empty builds no instance (the
    /// `JZ 0x007DA7D4` past `CMP [ESI+0x40], 0`), so its start sounds nothing.
    #[test]
    fn action_sound_0x007da670_with_an_empty_path_plays_nothing() {
        /// Fixture: the sound action's start and stop.
        const SOUND_START: f32 = 1.0;
        const SOUND_STOP: f32 = 10.0;
        let actor = CutsceneActor {
            id: 1,
            actions: vec![CutsceneAction {
                kind_type: SOUND,
                start: SOUND_START,
                stop: SOUND_STOP,
                ..default()
            }],
            ..default()
        };
        let cut = Cutscene {
            actors: vec![actor],
            ..default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.clock.t = SOUND_START;
        playing.start_actions(true, SOUND_START);
        assert!(playing.sound_requests.is_empty());
    }

    /// `ActionSound::ActionSound` (0x007DA670): the instance is attached to its own actor's emitter (`AttachInstance` on the
    /// actor's +0x3F0 at 0x007DA7C1): a sound action of the second actor names that actor, not the first.
    #[test]
    fn action_sound_0x007da670_attaches_to_its_own_actors_emitter() {
        /// Fixture: the sound action's start and stop.
        const SOUND_START: f32 = 1.0;
        const SOUND_STOP: f32 = 10.0;
        let first = CutsceneActor { id: 1, ..default() };
        let second = CutsceneActor {
            id: 2,
            actions: vec![CutsceneAction {
                kind_type: SOUND,
                start: SOUND_START,
                stop: SOUND_STOP,
                sound: "fx/bell".into(),
                ..default()
            }],
            ..default()
        };
        let cut = Cutscene {
            actors: vec![first, second],
            ..default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.clock.t = SOUND_START;
        playing.start_actions(true, SOUND_START);
        assert_eq!(playing.sound_requests, [("fx/bell".to_string(), 1)]);
        // Until the actor is placed its emitter is at the origin (`SoundEmitter::SoundEmitter` 0x005B8AA0).
        assert_eq!(playing.emitter_position(1), Vec3::ZERO);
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
        playing.start_actions(true, BEFORE);
        assert_eq!(playing.movie_requests.len(), 1);
        assert_eq!(playing.movie_requests[0].name, "cin_test.bik");
        assert_eq!(playing.engine_sounds, [ON_MOVIE_DUCKING]);
        assert!(playing.movie_stops.is_empty());
        playing.clock.t = AFTER;
        playing.start_actions(true, MIDDLE);
        assert_eq!(playing.movie_stops.len(), 1, "stopped at its length");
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
        assert_eq!(playing.actors[0].position.glam(), Some(Vec3::new(5.0, 0.0, 0.0)));
        playing.clock.t = 2.0;
        playing.pose_all();
        assert_eq!(playing.actors[0].position.glam(), Some(Vec3::ZERO));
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

    /// Fixture: a stage camera tagged "cam" at `position` turned `orientation`, its field of view 35, looking at nothing.
    fn stage_cam(position: [f32; 3], orientation: Quat) -> daolib_sys::StageCamera {
        daolib_sys::StageCamera {
            tag: "cam".into(),
            position,
            orientation: orientation.to_array(),
            fov: 35.0,
            looking_from: String::new(),
            looking_at: String::new(),
            looking_at_second: String::new(),
            looking_at_type: 0,
        }
    }

    /// Fixture: the stage's local places "a" and "b".
    const PLACE_A: [f32; 3] = [0.0, 4.0, 0.0];
    const PLACE_B: [f32; 3] = [2.0, 4.0, 0.0];

    /// The pose `ActionJumpToCamera::PlaceStageCamera` (0x007DEAF0) gives actor 0's JumpToCamera action (tag "cam", from 0 s),
    /// through the host's public `stage_camera`. `jumps` are the other actors' JumpToPlace (tag, start); `heights` by actor.
    fn place_stage_camera_pose(
        stage: (Vec3, Quat),
        camera: daolib_sys::StageCamera,
        jumps: &[(&str, f32)],
        heights: &[f32],
    ) -> Option<step::JumpPose> {
        let action = |kind: u8, start: f32, tag: &str| CutsceneAction {
            kind_type: kind,
            start,
            stop: start + 1.0,
            tag: tag.into(),
            ..default()
        };
        let mut actors = vec![CutsceneActor {
            id: 1,
            actions: vec![action(JUMP_TO_CAMERA, 0.0, "cam")],
            ..default()
        }];
        for (n, &(tag, start)) in jumps.iter().enumerate() {
            actors.push(CutsceneActor {
                id: n as u32 + 2,
                actions: vec![action(JUMP_TO_PLACE, start, tag)],
                ..default()
            });
        }
        let cut = Cutscene { actors, ..default() };
        let place = |tag: &str, position: [f32; 3]| daolib_sys::StagePlace {
            tag: tag.into(),
            position,
            orientation: [0.0, 0.0, 0.0, 1.0],
            default_camera: String::new(),
        };
        let file = daolib_sys::Stage {
            places: vec![place("a", PLACE_A), place("b", PLACE_B)],
            cameras: vec![camera],
        };
        let order: Vec<usize> = (0..cut.actors.len()).collect();
        let host = StepHost {
            name: "t",
            cut: &cut,
            stage,
            stage_file: Some(&file),
            henchman: None,
            heights,
            order: &order,
            ground: None,
            overlays: &[],
        };
        step::Host::stage_camera(&host, 0, 0)
    }

    /// Fixture: a stage away from the origin, turned a quarter about z.
    fn turned_stage() -> (Vec3, Quat) {
        (
            Vec3::new(10.0, 2.0, 3.0),
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
        )
    }

    /// The camera's pose as the stage puts it, before any look-at: S.p + R(S.q) c.p, S.q c.q.
    fn stage_placed(stage: (Vec3, Quat), position: [f32; 3], orientation: Quat) -> (Vec3, Quat) {
        (stage.0 + stage.1 * Vec3::from_array(position), stage.1 * orientation)
    }

    /// 0x007DEB9F: a stage with no camera of the action's tag (`GetCameraPose` false) puts no pose.
    #[test]
    fn place_stage_camera_0x007deaf0_puts_no_pose_where_the_stage_lacks_the_camera() {
        let mut camera = stage_cam([1.0, 0.0, 0.0], Quat::IDENTITY);
        camera.tag = "other".into();
        assert!(place_stage_camera_pose(turned_stage(), camera, &[], &[]).is_none());
    }

    /// 0x007DEBBE..0x007DEBD4: the position is the stage's plus the camera's turned by the stage's orientation.
    #[test]
    fn place_stage_camera_0x007deaf0_puts_the_camera_at_the_stage_place_plus_its_turned_position() {
        let pose = place_stage_camera_pose(turned_stage(), stage_cam([1.0, 0.0, 0.0], Quat::IDENTITY), &[], &[])
            .expect("the stage's camera");
        // A quarter about z takes +x to +y.
        assert!(
            pose.position.glam().abs_diff_eq(Vec3::new(10.0, 3.0, 3.0), 1e-5),
            "{:?}",
            pose.position
        );
    }

    /// 0x007DEBED: the orientation is the stage's times the camera's, the stage's on the left.
    #[test]
    fn place_stage_camera_0x007deaf0_turns_the_camera_by_the_stage_on_the_left() {
        let own = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let stage = turned_stage();
        let pose = place_stage_camera_pose(stage, stage_cam([0.0; 3], own), &[], &[]).expect("the stage's camera");
        let turn = pose.orientation.glam();
        let expected = stage.1 * own;
        assert!(
            turn.abs_diff_eq(expected, 1e-5) || turn.abs_diff_eq(-expected, 1e-5),
            "{turn:?}"
        );
        let other = own * stage.1;
        assert!(
            !turn.abs_diff_eq(other, 1e-3) && !turn.abs_diff_eq(-other, 1e-3),
            "the order matters here"
        );
    }

    /// `GetCameraPose`'s fov out (+0x58): the camera's own field of view, untouched by the stage.
    #[test]
    fn place_stage_camera_0x007deaf0_keeps_the_cameras_own_field_of_view() {
        let pose = place_stage_camera_pose(turned_stage(), stage_cam([1.0, 0.0, 0.0], Quat::IDENTITY), &[], &[])
            .expect("the stage's camera");
        assert_eq!(pose.fov, Some(35.0));
    }

    /// 0x007DEC0C..0x007DEC25: LookingAtType 2 pitches the stage-placed pose (`ApplyLookAtPitch` 0x007DE220), LookingFrom
    /// the place A, LookingAt the place B.
    #[test]
    fn place_stage_camera_0x007deaf0_pitches_the_stage_placed_pose_from_looking_from_to_looking_at() {
        let stage = turned_stage();
        let mut camera = stage_cam([0.0, -4.0, 1.5], Quat::IDENTITY);
        camera.looking_at_type = 2;
        camera.looking_from = "a".into();
        camera.looking_at = "b".into();
        // Actor 1 jumped to A (3.5 m tall), actor 2 to B (the default 1.75).
        let heights = [DEFAULT_HEIGHT, 3.5, DEFAULT_HEIGHT];
        let pose =
            place_stage_camera_pose(stage, camera, &[("a", 0.0), ("b", 0.0)], &heights).expect("the stage's camera");
        let (placed, turn) = stage_placed(stage, [0.0, -4.0, 1.5], Quat::IDENTITY);
        let world = |p: [f32; 3]| (stage.0 + stage.1 * Vec3::from_array(p)).core();
        let (position, orientation) = rules::apply_look_at_pitch(
            placed.core(),
            turn.core(),
            &rules::PitchPlaces {
                height_a: 3.5,
                ground_delta_a: 0.0,
                ground_delta_b: 0.0,
                height_b: DEFAULT_HEIGHT,
                place_a: world(PLACE_A),
                place_b: world(PLACE_B),
            },
        );
        assert!(
            pose.position.glam().abs_diff_eq(position.glam(), 1e-4),
            "{:?}",
            pose.position
        );
        let got = pose.orientation.glam();
        assert!(got.abs_diff_eq(orientation.glam(), 1e-4) || got.abs_diff_eq(-orientation.glam(), 1e-4));
        // The pitch did move it: A's height lifts the camera off the stage's pose.
        assert!((pose.position.glam().z - placed.z).abs() > 0.1, "{:?}", pose.position);
        assert!(!got.abs_diff_eq(turn, 1e-3) && !got.abs_diff_eq(-turn, 1e-3), "pitched");
    }

    /// `ApplyLookAtPitch` 0x007DE220 (0x007DE26C, 0x007DE274): with no actor jumped to either place, A or B, it does nothing and the
    /// pose stays the stage-placed one.
    #[test]
    fn apply_look_at_pitch_0x007de220_without_an_actor_at_either_place_leaves_the_pose() {
        let stage = turned_stage();
        let mut camera = stage_cam([0.0, -4.0, 1.5], Quat::IDENTITY);
        camera.looking_at_type = 2;
        camera.looking_from = "a".into();
        camera.looking_at = "b".into();
        let (placed, turn) = stage_placed(stage, [0.0, -4.0, 1.5], Quat::IDENTITY);
        for jumps in [&[("a", 0.0)][..], &[("b", 0.0)][..]] {
            let heights = [DEFAULT_HEIGHT, 3.5];
            let pose = place_stage_camera_pose(stage, camera.clone(), jumps, &heights).expect("the stage's camera");
            assert!(
                pose.position.glam().abs_diff_eq(placed, 1e-4),
                "{jumps:?}: {:?}",
                pose.position
            );
            let got = pose.orientation.glam();
            assert!(
                got.abs_diff_eq(turn, 1e-4) || got.abs_diff_eq(-turn, 1e-4),
                "{jumps:?}: {got:?}"
            );
        }
    }

    /// `ApplyLookAtPitch` 0x007DE220 (0x007DE2E3..0x007DE329): each place is taken in the world, the stage's position plus
    /// the stage-local place turned by the stage's orientation. Place A (0, 4, 0) of a stage at z 3 is at z 3, so a camera
    /// at z 4.5 is 1.5 over it, and an actor of twice 1.75 lifts it by 1.5 to 6; over the local z of 0 it would come to 9.
    /// The pose is the one core's rule gives for the two places put by `set_stage_place`.
    #[test]
    fn apply_look_at_pitch_0x007de220_takes_each_place_in_the_world_by_the_stages_pose() {
        let stage = turned_stage();
        let mut camera = stage_cam([0.0, -4.0, 1.5], Quat::IDENTITY);
        camera.looking_at_type = 2;
        camera.looking_from = "a".into();
        camera.looking_at = "b".into();
        let heights = [DEFAULT_HEIGHT, 3.5, DEFAULT_HEIGHT];
        let pose =
            place_stage_camera_pose(stage, camera, &[("a", 0.0), ("b", 0.0)], &heights).expect("the stage's camera");
        assert!((pose.position.z - 6.0).abs() < 1e-4, "{:?}", pose.position);
        let (placed, turn) = stage_placed(stage, [0.0, -4.0, 1.5], Quat::IDENTITY);
        let world = |p: [f32; 3]| rules::set_stage_place(Vec3::from_array(p).core(), stage.0.core(), stage.1.core());
        let places = rules::PitchPlaces {
            height_a: 3.5,
            ground_delta_a: 0.0,
            ground_delta_b: 0.0,
            height_b: DEFAULT_HEIGHT,
            place_a: world(PLACE_A),
            place_b: world(PLACE_B),
        };
        let (_, in_world) = rules::apply_look_at_pitch(placed.core(), turn.core(), &places);
        let got = pose.orientation.glam();
        assert!(
            got.abs_diff_eq(in_world.glam(), 1e-4) || got.abs_diff_eq(-in_world.glam(), 1e-4),
            "{got:?}"
        );
        // With the places left in the stage's frame the turn is another.
        let local = rules::PitchPlaces {
            place_a: Vec3::from_array(PLACE_A).core(),
            place_b: Vec3::from_array(PLACE_B).core(),
            ..places
        };
        let (_, in_stage) = rules::apply_look_at_pitch(placed.core(), turn.core(), &local);
        assert!(
            !got.abs_diff_eq(in_stage.glam(), 1e-3) && !got.abs_diff_eq(-in_stage.glam(), 1e-3),
            "{got:?}"
        );
    }

    /// 0x007DEC2C..0x007DEC47: LookingAtType 1 and 3 lift the stage-placed pose by `ApplyLookAtHeight` (0x007DE060), the
    /// primary LookingAt then the secondaries; the orientation stays the stage's.
    #[test]
    fn place_stage_camera_0x007deaf0_lifts_types_1_and_3_from_the_stage_placed_pose() {
        let stage = turned_stage();
        let (placed, turn) = stage_placed(stage, [1.0, 0.0, 0.0], Quat::IDENTITY);
        // Actor 1 at A is 1 m over the 1.75 the look-at counts from, actor 2 at B 2 m over.
        let heights = [DEFAULT_HEIGHT, rules::LOOK_AT_HEIGHT + 1.0, rules::LOOK_AT_HEIGHT + 2.0];
        let pose_of = |kind: u8, second: &str| {
            let mut camera = stage_cam([1.0, 0.0, 0.0], Quat::IDENTITY);
            camera.looking_at_type = kind;
            camera.looking_at = "a".into();
            camera.looking_at_second = second.into();
            place_stage_camera_pose(stage, camera, &[("a", 0.0), ("b", 0.0)], &heights).expect("the stage's camera")
        };
        let lifted = |kind: u8, second: &str, by: f32| {
            let pose = pose_of(kind, second);
            assert!(
                pose.position.glam().abs_diff_eq(placed + Vec3::Z * by, 1e-5),
                "type {kind} {second:?}: {:?}",
                pose.position
            );
            let got = pose.orientation.glam();
            assert!(
                got.abs_diff_eq(turn, 1e-5) || got.abs_diff_eq(-turn, 1e-5),
                "type {kind}: {got:?}"
            );
        };
        // Type 1 counts the actor's height over 1.75; averaged with the secondary's.
        lifted(1, "", 1.0);
        lifted(1, "b", 1.5);
        // Type 3 counts the ground alone, none here.
        lifted(3, "b", 0.0);
    }

    /// 0x007DEC34: any other LookingAtType leaves the stage-placed pose as it is.
    #[test]
    fn place_stage_camera_0x007deaf0_leaves_other_looking_at_types_at_the_stage_placed_pose() {
        let stage = turned_stage();
        let (placed, turn) = stage_placed(stage, [1.0, 0.0, 0.0], Quat::IDENTITY);
        let heights = [DEFAULT_HEIGHT, rules::LOOK_AT_HEIGHT + 1.0, rules::LOOK_AT_HEIGHT + 2.0];
        for kind in [0u8, 4] {
            let mut camera = stage_cam([1.0, 0.0, 0.0], Quat::IDENTITY);
            camera.looking_at_type = kind;
            camera.looking_from = "a".into();
            camera.looking_at = "b".into();
            let pose = place_stage_camera_pose(stage, camera, &[("a", 0.0), ("b", 0.0)], &heights)
                .expect("the stage's camera");
            assert!(
                pose.position.glam().abs_diff_eq(placed, 1e-5),
                "type {kind}: {:?}",
                pose.position
            );
            let got = pose.orientation.glam();
            assert!(
                got.abs_diff_eq(turn, 1e-5) || got.abs_diff_eq(-turn, 1e-5),
                "type {kind}: {got:?}"
            );
        }
    }

    /// The look-at's actors are found at the camera action's start (`ApplyLookAtHeight`'s `FindActorJumpedToPlaceAt` with
    /// the action's +0x4): an actor whose jump begins later counts for nothing.
    #[test]
    fn place_stage_camera_0x007deaf0_looks_for_the_actors_at_the_camera_actions_start() {
        let stage = turned_stage();
        let (placed, _) = stage_placed(stage, [1.0, 0.0, 0.0], Quat::IDENTITY);
        let mut camera = stage_cam([1.0, 0.0, 0.0], Quat::IDENTITY);
        camera.looking_at_type = 1;
        camera.looking_at = "a".into();
        let heights = [DEFAULT_HEIGHT, rules::LOOK_AT_HEIGHT + 1.0];
        let pose = place_stage_camera_pose(stage, camera, &[("a", 2.0)], &heights).expect("the stage's camera");
        assert!(pose.position.glam().abs_diff_eq(placed, 1e-5), "{:?}", pose.position);
    }

    /// The field of view of the stage camera `ActionJumpToCamera::Update` (0x007DF2F0) finds for actor 0's JumpToCamera
    /// `action`, through the host's public `stage_camera`; none where none is found. The stage's cameras are "own" (fov 10),
    /// "cam_a" (20) and "cam_b" (30); its place "a" defaults to cam_a, "b" to cam_b, "bare" to none. `henchman` is actor 1's
    /// actions, the cut's henchman actor, where given; `file` false gives the cut no stage file.
    fn jump_to_camera_fov(action: CutsceneAction, henchman: Option<Vec<CutsceneAction>>, file: bool) -> Option<f32> {
        let mut actors = vec![CutsceneActor {
            id: 1,
            actions: vec![action],
            ..default()
        }];
        let henchman_at = henchman.map(|actions| {
            actors.push(CutsceneActor {
                id: 2,
                actions,
                ..default()
            });
            1
        });
        let cut = Cutscene { actors, ..default() };
        let camera = |tag: &str, fov: f32| daolib_sys::StageCamera {
            tag: tag.into(),
            fov,
            ..stage_cam([0.0; 3], Quat::IDENTITY)
        };
        let place = |tag: &str, default_camera: &str| daolib_sys::StagePlace {
            tag: tag.into(),
            position: [0.0; 3],
            orientation: [0.0, 0.0, 0.0, 1.0],
            default_camera: default_camera.into(),
        };
        let stage = daolib_sys::Stage {
            places: vec![place("a", "cam_a"), place("b", "cam_b"), place("bare", "")],
            cameras: vec![camera("own", 10.0), camera("cam_a", 20.0), camera("cam_b", 30.0)],
        };
        let order: Vec<usize> = (0..cut.actors.len()).collect();
        let host = StepHost {
            name: "t",
            cut: &cut,
            stage: (Vec3::ZERO, Quat::IDENTITY),
            stage_file: file.then_some(&stage),
            henchman: henchman_at,
            heights: &[],
            order: &order,
            ground: None,
            overlays: &[],
        };
        step::Host::stage_camera(&host, 0, 0).and_then(|pose| pose.fov)
    }

    /// A JumpToCamera tagged `tag`, with StageCameraDefault (+0x44) and the henchman flag (+0x45) as given.
    fn jump_to_camera(tag: &str, default_flag: bool, henchman_flag: bool) -> CutsceneAction {
        CutsceneAction {
            kind_type: JUMP_TO_CAMERA,
            start: 0.0,
            stop: 1.0,
            tag: tag.into(),
            stage_camera_default: default_flag,
            stage_camera_henchman: henchman_flag,
            ..default()
        }
    }

    /// A JumpToPlace to `tag`.
    fn jump_to(tag: &str) -> CutsceneAction {
        CutsceneAction {
            kind_type: JUMP_TO_PLACE,
            start: 0.0,
            stop: 1.0,
            tag: tag.into(),
            ..default()
        }
    }

    /// 0x007DF331..0x007DF359: without a stage file nothing is looked for, even a tag the stage would have.
    #[test]
    fn action_jump_to_camera_update_0x007df2f0_finds_no_camera_without_a_stage_file() {
        assert_eq!(
            jump_to_camera_fov(jump_to_camera("own", false, false), None, true),
            Some(10.0)
        );
        assert_eq!(
            jump_to_camera_fov(jump_to_camera("own", false, false), None, false),
            None
        );
    }

    /// `PlaceStageCamera` (0x007DEAF0) places nothing where the stage has no camera of the tag.
    #[test]
    fn action_jump_to_camera_update_0x007df2f0_finds_no_camera_the_stage_lacks() {
        assert_eq!(
            jump_to_camera_fov(jump_to_camera("nowhere", false, false), None, true),
            None
        );
    }

    /// 0x007DF415..0x007DF419: with neither flag the camera is the action's own tag, even one that names a place.
    #[test]
    fn action_jump_to_camera_update_0x007df2f0_takes_its_own_tag_with_neither_flag() {
        assert_eq!(
            jump_to_camera_fov(jump_to_camera("own", false, false), None, true),
            Some(10.0)
        );
        assert_eq!(jump_to_camera_fov(jump_to_camera("a", false, false), None, true), None);
    }

    /// 0x007DF430: StageCameraDefault takes the default camera of the place its tag names (`GetPlaceDefaultCamera`
    /// 0x007D1E10), "" where no place has the tag or the place names none.
    #[test]
    fn action_jump_to_camera_update_0x007df2f0_takes_the_places_default_camera_with_the_default_flag() {
        assert_eq!(
            jump_to_camera_fov(jump_to_camera("a", true, false), None, true),
            Some(20.0)
        );
        assert_eq!(
            jump_to_camera_fov(jump_to_camera("b", true, false), None, true),
            Some(30.0)
        );
        assert_eq!(jump_to_camera_fov(jump_to_camera("own", true, false), None, true), None);
        assert_eq!(
            jump_to_camera_fov(jump_to_camera("bare", true, false), None, true),
            None
        );
    }

    /// 0x007DF3B1, 0x007DF3EA: the henchman flag takes the default camera of the place the henchman actor's first
    /// JumpToPlace names, not a later one's, and not the action's own tag.
    #[test]
    fn action_jump_to_camera_update_0x007df2f0_takes_the_henchmans_first_places_camera() {
        let henchman = vec![jump_to("b"), jump_to("a")];
        assert_eq!(
            jump_to_camera_fov(jump_to_camera("own", false, true), Some(henchman), true),
            Some(30.0)
        );
    }

    /// 0x007DF3C5: a henchman actor with no JumpToPlace leaves the action's own tag.
    #[test]
    fn action_jump_to_camera_update_0x007df2f0_keeps_its_tag_when_the_henchman_has_no_place() {
        assert_eq!(
            jump_to_camera_fov(jump_to_camera("own", false, true), Some(vec![]), true),
            Some(10.0)
        );
    }

    /// 0x007DF406: the henchman flag with no henchman actor (+0x22C null) is the empty tag, no camera; the henchman flag is
    /// read before the default flag, so it wins where both are set.
    #[test]
    fn action_jump_to_camera_update_0x007df2f0_henchman_flag_without_a_henchman_finds_nothing_and_wins_over_default() {
        assert_eq!(jump_to_camera_fov(jump_to_camera("own", false, true), None, true), None);
        assert_eq!(jump_to_camera_fov(jump_to_camera("a", true, true), None, true), None);
        assert_eq!(
            jump_to_camera_fov(jump_to_camera("a", true, true), Some(vec![jump_to("b")]), true),
            Some(30.0)
        );
    }

    fn vertex(time: f32, value: f32, transition: u8) -> CurveVertex {
        CurveVertex {
            time,
            value,
            transition,
            ..Default::default()
        }
    }

    fn curve(base: f32, vertices: Vec<CurveVertex>) -> CutsceneCurve {
        CutsceneCurve { base, vertices }
    }

    /// `Curve::ValueAt` 0x007D2440 (0x007D2463..0x007D246F): a curve with no vertices is its base at every time.
    #[test]
    fn value_at_0x007d2440_a_curve_without_vertices_is_its_base() {
        let empty = curve(7.0, Vec::new());
        assert_eq!(empty.value_at(-5.0), 7.0);
        assert_eq!(empty.value_at(0.0), 7.0);
        assert_eq!(empty.value_at(100.0), 7.0);
    }

    /// 0x007D2488..0x007D2497: at or before the first vertex's time, the first vertex's value (not the base).
    #[test]
    fn value_at_0x007d2440_at_or_before_the_first_vertex_is_its_value() {
        let c = curve(7.0, vec![vertex(1.0, 10.0, 1), vertex(3.0, 30.0, 1)]);
        assert_eq!(c.value_at(1.0), 10.0);
        assert_eq!(c.value_at(0.0), 10.0);
        assert_eq!(c.value_at(-100.0), 10.0);
    }

    /// 0x007D24C4..0x007D24DE: at or after the last vertex's time, the last vertex's value.
    #[test]
    fn value_at_0x007d2440_at_or_after_the_last_vertex_is_its_value() {
        let c = curve(7.0, vec![vertex(1.0, 10.0, 1), vertex(3.0, 30.0, 1)]);
        assert_eq!(c.value_at(3.0), 30.0);
        assert_eq!(c.value_at(9.0), 30.0);
    }

    /// 0x007D2514..0x007D256F: strictly within 1e-4 of an inner vertex (the double at 0x00B10B98), that vertex's own value,
    /// on either side and whatever the transition into it; further off, the segment's transition.
    #[test]
    fn value_at_0x007d2440_within_a_ten_thousandth_of_a_vertex_is_its_value() {
        let linear = curve(
            0.0,
            vec![vertex(0.0, 0.0, 1), vertex(2.0, 100.0, 1), vertex(4.0, 0.0, 1)],
        );
        assert_eq!(linear.value_at(1.99995), 100.0);
        assert_eq!(linear.value_at(2.00005), 100.0);
        let off = linear.value_at(1.9998);
        assert_ne!(off, 100.0);
        assert!((off - 99.99).abs() < 1e-2);
        // A step into the vertex holds its start value up to the band, then the vertex's own.
        let step = curve(
            0.0,
            vec![vertex(0.0, 0.0, 2), vertex(2.0, 100.0, 1), vertex(4.0, 0.0, 1)],
        );
        assert_eq!(step.value_at(1.99995), 100.0);
        assert_eq!(step.value_at(1.9998), 0.0);
    }

    /// 0x007D2551..0x007D25BE: the segment runs from the vertex before the first one later than the time, and its
    /// transition is the one stored on that start vertex; the end vertex's own type does not enter.
    #[test]
    fn value_at_0x007d2440_the_segments_start_vertex_gives_its_transition() {
        let c = curve(
            0.0,
            vec![vertex(0.0, 0.0, 1), vertex(2.0, 10.0, 2), vertex(4.0, 50.0, 1)],
        );
        assert_eq!(c.value_at(1.0), 5.0);
        assert_eq!(c.value_at(3.0), 10.0);
        let stepped = curve(0.0, vec![vertex(0.0, 0.0, 2), vertex(2.0, 10.0, 1)]);
        assert_eq!(stepped.value_at(1.0), 0.0);
    }

    /// 0x007D25EE..0x007D2646: transition 1 is v0 + ((t - t0) / (t1 - t0)) (v1 - v0).
    #[test]
    fn value_at_0x007d2440_transition_1_is_linear() {
        let c = curve(7.0, vec![vertex(1.0, 10.0, 1), vertex(3.0, 30.0, 1)]);
        assert_eq!(c.value_at(2.0), 20.0);
        assert_eq!(c.value_at(1.5), 15.0);
        let down = curve(0.0, vec![vertex(0.0, 8.0, 1), vertex(4.0, 0.0, 1)]);
        assert_eq!(down.value_at(1.0), 6.0);
    }

    /// 0x007D25DD..0x007D25E0: transition 2 holds the segment's start value until the next vertex.
    #[test]
    fn value_at_0x007d2440_transition_2_is_a_step() {
        let c = curve(7.0, vec![vertex(1.0, 10.0, 2), vertex(3.0, 30.0, 1)]);
        assert_eq!(c.value_at(1.5), 10.0);
        assert_eq!(c.value_at(2.9), 10.0);
    }

    /// 0x007D2653..0x007D2745: transition 0 is `Bezier::ValueAt` (0x007CCEF0) through the start vertex, its two absolute
    /// controls and the end vertex; a Bezier whose controls lie on the straight line is the straight line.
    #[test]
    fn value_at_0x007d2440_transition_0_is_the_bezier_through_its_controls() {
        let mut start = vertex(0.0, 0.0, 0);
        start.control1 = [1.0, 10.0];
        start.control2 = [2.0, 20.0];
        let line = curve(0.0, vec![start, vertex(3.0, 30.0, 1)]);
        assert!((line.value_at(1.5) - 15.0).abs() < 1e-2);
        // On a later segment the controls are read from that segment's start vertex: even control times give s = 0.5 at
        // the segment's middle, values 0, 0, 0, 1 give s³.
        let mut second = vertex(1.0, 0.0, 0);
        second.control1 = [4.0 / 3.0, 0.0];
        second.control2 = [5.0 / 3.0, 0.0];
        let later = curve(0.0, vec![vertex(0.0, 0.0, 1), second, vertex(2.0, 1.0, 1)]);
        assert!((later.value_at(1.5) - 0.125).abs() < 1e-3);
    }

    /// 0x007D25D7: any other transition type falls to the base (0x007D246F); the clamps at the ends still give the vertices.
    #[test]
    fn value_at_0x007d2440_another_transition_is_the_base() {
        let odd = curve(-1.0, vec![vertex(0.0, 0.0, 9), vertex(1.0, 1.0, 1)]);
        assert_eq!(odd.value_at(0.5), -1.0);
        assert_eq!(odd.value_at(0.0), 0.0);
        assert_eq!(odd.value_at(1.0), 1.0);
    }

    /// A Bezier segment (transition 0) from `(t0, values[0])` to `(t3, values[3])` with absolute controls at the given
    /// times and the middle values.
    fn bezier_segment(times: [f32; 4], values: [f32; 4]) -> CutsceneCurve {
        let mut start = vertex(times[0], values[0], 0);
        start.control1 = [times[1], values[1]];
        start.control2 = [times[2], values[2]];
        CutsceneCurve {
            base: 0.0,
            vertices: vec![start, vertex(times[3], values[3], 1)],
        }
    }

    /// Bezier::ValueAt (0x007CCEF0): s is what SolveParameter (0x007CCDF0) finds for the time, not the time itself.
    #[test]
    fn a_bezier_is_valued_at_the_parameter_its_time_curve_reaches() {
        // Time curve s³ (controls at 0, 0): the time 0.125 is reached at s = 0.5; values 0, 1/3, 2/3, 1 give s itself.
        let curve = bezier_segment([0.0, 0.0, 0.0, 1.0], [0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0]);
        assert!((curve.value_at(0.125) - 0.5).abs() < 1e-3);
        assert!((curve.value_at(0.125) - 0.125).abs() > 0.1);
    }

    /// Bezier::ValueAt (0x007CCEF0): u³V0 + 3u²sV1 + 3us²V2 + s³V3, the values taken in vertex, control 1, control 2, end order.
    #[test]
    fn a_bezier_value_is_the_bernstein_sum_of_its_four_values() {
        let even = [0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0];
        let curve = bezier_segment(even, [1.0, 2.0, 4.0, 8.0]);
        // s = 0.5: 0.125 + 0.375·2 + 0.375·4 + 0.125·8.
        assert!((curve.value_at(0.5) - 3.375).abs() < 1e-3);
        // s = 0.25: 0.421875 + 0.84375 + 0.5625 + 0.125.
        assert!((curve.value_at(0.25) - 1.953125).abs() < 1e-3);
        // Reversed values weigh the other way.
        let reversed = bezier_segment(even, [8.0, 4.0, 2.0, 1.0]);
        assert!((reversed.value_at(0.25) - 5.359375).abs() < 1e-3);
        // Controls are absolute: the same segment moved to [2, 3] gives the same values at the same local times.
        let moved = bezier_segment(even.map(|t| t + 2.0), [1.0, 2.0, 4.0, 8.0]);
        assert!((moved.value_at(2.25) - 1.953125).abs() < 1e-3);
    }

    /// Bezier::ValueAt (0x007CCEF0): s = 0 is the start vertex's value, s = 1 the end's.
    #[test]
    fn a_bezier_runs_from_its_start_value_to_its_end_value() {
        let curve = bezier_segment([0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0], [1.0, 2.0, 4.0, 8.0]);
        assert!((curve.value_at(0.0002) - 1.0).abs() < 1e-2);
        assert!((curve.value_at(0.9998) - 8.0).abs() < 1e-2);
    }

    /// Bezier::ValueAt (0x007CCEF0): only the values enter the sum; the control times move only s.
    #[test]
    fn a_bezier_control_time_moves_only_the_parameter() {
        // With the time curve s³ fixed, s = 0.5 at time 0.125 whatever the values: values 0, 0, 0, 1 give s³.
        let cubic = bezier_segment([0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0]);
        assert!((cubic.value_at(0.125) - 0.125).abs() < 1e-3);
        // The same values with even control times are valued at s = t: 0.5³.
        let even = bezier_segment([0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0], [0.0, 0.0, 0.0, 1.0]);
        assert!((even.value_at(0.5) - 0.125).abs() < 1e-3);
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

    /// `Actor::CollectStepTimes` (0x007D8B00, 0x007D8D0B): a follower pose's end, the transition's start plus its length, is a
    /// step time; an actor whose start is 0 gives its length alone.
    #[test]
    fn collect_step_times_0x007d8b00_adds_the_follower_pose_end() {
        let acted = |start: f32| {
            [Acted {
                state: step::ActorState {
                    pose: rules::PoseTimer {
                        start,
                        length: POSE_LENGTH,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                ..Default::default()
            }]
        };
        let cut = Cutscene {
            run_time: CUT_RUN_TIME,
            actors: vec![CutsceneActor {
                pose: Some(1),
                actions: vec![CutsceneAction {
                    start: ACTION_START,
                    stop: ACTION_STOP,
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let end = POSE_START + POSE_LENGTH;
        assert_eq!(
            step_times(&cut, &acted(POSE_START), false, f32::NEG_INFINITY, STEP_END),
            [ACTION_START, ACTION_STOP, end, STEP_END]
        );
        assert_eq!(
            step_times(&cut, &acted(NO_DELAY), false, f32::NEG_INFINITY, STEP_END),
            [ACTION_START, ACTION_STOP, POSE_LENGTH, STEP_END]
        );
    }

    /// `Actor::CollectStepTimes` (0x007D8B00): the pose end's test sits inside the loop over the actor's actions
    /// (0x007D8CED, reached once per action), so an actor with a pose and no action adds no pose end.
    #[test]
    fn collect_step_times_0x007d8b00_an_actor_with_no_action_adds_no_pose_end() {
        let acted = [Acted {
            state: step::ActorState {
                pose: rules::PoseTimer {
                    start: POSE_START,
                    length: POSE_LENGTH,
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        }];
        let cut = Cutscene {
            run_time: CUT_RUN_TIME,
            actors: vec![CutsceneActor {
                pose: Some(1),
                transition_delay: POSE_START,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(step_times(&cut, &acted, false, f32::NEG_INFINITY, STEP_END), [STEP_END]);
    }

    /// `Actor::UpdateFollowerAniHack` (0x007D6140, from `UpdateBetweenCategories` 0x007D8610 at 0x007D863B): the transition clip's
    /// length is 0 until the actor's first update, so its end is no step time before it and start + length after. The
    /// transition is the bind's (`UpdatePoseTransition` 0x007CE490): another pose before names it.
    #[test]
    fn update_follower_ani_hack_0x007d6140_sets_the_pose_length_the_step_times_use() {
        let actor = CutsceneActor {
            pose: Some(1),
            previous_pose: Some(2),
            transition_delay: POSE_START,
            pose_speed: 1.0,
            // A kind `CreateAction` (0x007DDAA0) makes, so the list keeps it.
            actions: vec![CutsceneAction {
                kind_type: ActionKind::CameraFov as u8,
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
        playing.actors[0].state.pose.update_pose_transition(None);
        playing.actors[0].on_graph = true;
        playing.actors[0].transition = Some(Clip {
            node: AnimationNodeIndex::default(),
            length: POSE_LENGTH,
            sampling: Sampling::Normal,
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
        use paragon_core::world::state::effects_holder::HolderEffects;
        use paragon_core::world::state::object::ObjectType;
        let actor = |id: u32, crust_parent: Option<i32>| CutsceneActor {
            id,
            crust_parent,
            ..Default::default()
        };
        let hide = |actors: &[CutsceneActor]| {
            let mut world = paragon_core::world::World::default();
            let creature = world.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO.core());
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

    /// Fixture for `Actor::SetVisible` (0x007D4220): a world with one creature, and an actor's record mapped to it (when
    /// `mapped`) with a model (when `model`), out of the scene as `out`.
    fn visible_fixture(mapped: bool, model: bool, out: bool) -> (paragon_core::world::World, u32, Acted) {
        let mut world = paragon_core::world::World::default();
        let creature = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "c",
            "c",
            0,
            Vec3::ZERO.core(),
        );
        let acted = Acted {
            object: mapped.then_some(creature),
            entity: model.then(|| bevy::prelude::World::new().spawn_empty().id()),
            out_of_scene: out,
            ..Default::default()
        };
        (world, creature, acted)
    }

    /// Fixture: a cut's actors, the first with id 1, the second with id 2 and `crust_parent`.
    fn visible_actors(crust_parent: Option<i32>) -> Vec<CutsceneActor> {
        vec![
            CutsceneActor {
                id: 1,
                ..Default::default()
            },
            CutsceneActor {
                id: 2,
                crust_parent,
                ..Default::default()
            },
        ]
    }

    /// `Actor::SetVisible` (0x007D4220): a crust parent's show takes the first branch too (0x007D42D1 to 0x007D4322): only
    /// its model's flag, so a creature out of the scene stays out and its effects are not run.
    #[test]
    fn set_visible_0x007d4220_a_crust_parents_show_runs_no_effects() {
        let (mut world, _, mut acted) = visible_fixture(true, true, true);
        set_visible(&mut world, &visible_actors(Some(1)), 0, &mut acted, true);
        assert!(world.effects_requests.is_empty());
        assert!(acted.out_of_scene, "the scene's list is not touched");
    }

    /// `Actor::SetVisible` (0x007D4220): a model already in the scene's list asked to show, or already out of it asked to
    /// hide, is left alone (the Contains test at 0x007D4358, the returns at 0x007D4368 and 0x007D4374).
    #[test]
    fn set_visible_0x007d4220_membership_as_asked_changes_nothing() {
        for (out, visible) in [(false, true), (true, false)] {
            let (mut world, _, mut acted) = visible_fixture(true, true, out);
            set_visible(&mut world, &visible_actors(None), 0, &mut acted, visible);
            assert!(world.effects_requests.is_empty(), "out {out}, visible {visible}");
            assert_eq!(acted.out_of_scene, out);
        }
    }

    /// `Actor::SetVisible` (0x007D4220): a mapped creature's model in the scene, hidden, is taken out (slot 8 at 0x007D43CC)
    /// and the creature's effects are taken off (`SetEffectsActive(false)`, CALL at 0x007D43D6).
    #[test]
    fn set_visible_0x007d4220_a_hide_takes_the_creatures_effects_off() {
        let (mut world, creature, mut acted) = visible_fixture(true, true, false);
        set_visible(&mut world, &visible_actors(None), 0, &mut acted, false);
        assert_eq!(
            world.effects_requests,
            [(
                creature,
                paragon_core::world::state::effects_holder::HolderEffects::Remove
            )]
        );
        assert!(acted.out_of_scene);
    }

    /// `Actor::SetVisible` (0x007D4220): a mapped creature's model out of the scene, shown, is put back (slot 4 at 0x007D43B0)
    /// and the creature's effects are run (`SetEffectsActive(true)`, CALL at 0x007D43BA).
    #[test]
    fn set_visible_0x007d4220_a_show_runs_the_creatures_effects() {
        let (mut world, creature, mut acted) = visible_fixture(true, true, true);
        set_visible(&mut world, &visible_actors(None), 0, &mut acted, true);
        assert_eq!(
            world.effects_requests,
            [(
                creature,
                paragon_core::world::state::effects_holder::HolderEffects::Apply
            )]
        );
        assert!(!acted.out_of_scene);
    }

    /// `Actor::SetVisible` (0x007D4220): once hidden the model is out of the scene's list, so ChangeVisibility's next updates
    /// asking the same (0x007D44C0, every live update) take the effects off only once; a show then runs them once.
    #[test]
    fn set_visible_0x007d4220_a_repeated_ask_is_a_no_op() {
        let (mut world, creature, mut acted) = visible_fixture(true, true, false);
        let actors = visible_actors(None);
        for _ in 0..3 {
            set_visible(&mut world, &actors, 0, &mut acted, false);
        }
        for _ in 0..3 {
            set_visible(&mut world, &actors, 0, &mut acted, true);
        }
        use paragon_core::world::state::effects_holder::HolderEffects::Apply;
        use paragon_core::world::state::effects_holder::HolderEffects::Remove;
        assert_eq!(world.effects_requests, [(creature, Remove), (creature, Apply)]);
    }

    /// `Actor::SetVisible` (0x007D4220) through `CCCreature::SetEffectsActive` (0x006A0F10): the hide takes off the effects
    /// of the creature's equipped items too, after the creature's own.
    #[test]
    fn set_visible_0x007d4220_a_hide_reaches_the_equipped_items() {
        let (mut world, creature, mut acted) = visible_fixture(true, true, false);
        let item = world.add(
            paragon_core::world::state::object::ObjectType::Item,
            "i",
            "i",
            0,
            Vec3::ZERO.core(),
        );
        world.get_mut(creature).unwrap().equipped.insert(3, item);
        set_visible(&mut world, &visible_actors(None), 0, &mut acted, false);
        use paragon_core::world::state::effects_holder::HolderEffects::Remove;
        assert_eq!(world.effects_requests, [(creature, Remove), (item, Remove)]);
    }

    /// `Actor::SetVisible` (0x007D4220): an actor with no creature mapped (`GetMappedCreature` null, 0x007D4385) only has its
    /// model added to or taken from the scene (0x007D43EF, 0x007D4401): no effects either way.
    #[test]
    fn set_visible_0x007d4220_no_creature_runs_no_effects() {
        for visible in [false, true] {
            let (mut world, _, mut acted) = visible_fixture(false, true, visible);
            set_visible(&mut world, &visible_actors(None), 0, &mut acted, visible);
            assert!(world.effects_requests.is_empty(), "visible {visible}");
        }
    }

    /// `Actor::SetVisible` (0x007D4220): an actor with no model (`GetModelHandle` null, the leave at 0x007D4234) does nothing.
    #[test]
    fn set_visible_0x007d4220_no_model_does_nothing() {
        for visible in [false, true] {
            let (mut world, _, mut acted) = visible_fixture(true, false, visible);
            set_visible(&mut world, &visible_actors(None), 0, &mut acted, visible);
            assert!(world.effects_requests.is_empty(), "visible {visible}");
            assert_eq!(acted.out_of_scene, visible);
        }
    }

    /// Fixture for `ActionChangeVisibility::Reset` (0x007D44D0), run by each ChangeVisibility action's destructor (0x007DBAE0)
    /// as the cut is let go: one actor with `changes` ChangeVisibility actions, mapped to an object of `kind` that `set` shapes,
    /// its model in the scene or out of it as `out`. Answers the effects asked of that object at the release.
    fn reset_visibility(
        kind: paragon_core::world::state::object::ObjectType,
        set: impl FnOnce(&mut paragon_core::world::state::object::Object),
        out: bool,
        changes: usize,
    ) -> Vec<paragon_core::world::state::effects_holder::HolderEffects> {
        let mut ecs = World::new();
        let mut world = ScriptWorld::default();
        let area = world.0.add(
            paragon_core::world::state::object::ObjectType::Area,
            "area",
            "area",
            world.0.module(),
            Vec3::ZERO.core(),
        );
        let object = world.0.add(kind, "c", "c", area, Vec3::ZERO.core());
        set(world.0.get_mut(object).unwrap());
        let change = CutsceneAction {
            kind_type: CHANGE_VISIBILITY,
            ..Default::default()
        };
        let cut = Cutscene {
            actors: vec![CutsceneActor {
                id: 1,
                actions: vec![change; changes],
                ..Default::default()
            }],
            ..default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), Some(("c".into(), 1)));
        playing.actors[0].entity = Some(ecs.spawn(Transform::default()).id());
        playing.actors[0].object = Some(object);
        playing.actors[0].out_of_scene = out;
        world.0.effects_requests.clear();
        let mut queue = bevy::ecs::world::CommandQueue::default();
        let mut commands = Commands::new(&mut queue, &ecs);
        release(&mut commands, playing, &mut world, None);
        queue.apply(&mut ecs);
        world
            .0
            .effects_requests
            .iter()
            .filter(|(o, _)| *o == object)
            .map(|(_, what)| *what)
            .collect()
    }

    /// `ActionChangeVisibility::Reset` (0x007D44D0): a mapped creature that is active (`IsActive`, CALL at 0x007D44E7) is set
    /// visible (pushed to `SetVisible` 0x007D4220 at 0x007D44EC): one a ChangeVisibility hid is put back in the scene and its
    /// effects run again.
    #[test]
    fn reset_0x007d44d0_an_active_creature_is_shown_again() {
        let effects = reset_visibility(
            paragon_core::world::state::object::ObjectType::Creature,
            |o| o.active = true,
            true,
            1,
        );
        assert_eq!(
            effects,
            [paragon_core::world::state::effects_holder::HolderEffects::Apply]
        );
    }

    /// `ActionChangeVisibility::Reset` (0x007D44D0): a mapped creature that is not active is set not visible, so its model in
    /// the scene is taken out and the creature's effects are taken off.
    #[test]
    fn reset_0x007d44d0_an_inactive_creature_is_hidden() {
        let effects = reset_visibility(
            paragon_core::world::state::object::ObjectType::Creature,
            |o| o.active = false,
            false,
            1,
        );
        assert_eq!(
            effects,
            [paragon_core::world::state::effects_holder::HolderEffects::Remove]
        );
    }

    /// `ActionChangeVisibility::Reset` (0x007D44D0): the value is `IsActive` (0x00699FA0, +0x2C5 set and +0x421 clear), not the
    /// active byte alone, so an active creature with a deactivation pending is hidden.
    #[test]
    fn reset_0x007d44d0_a_deactivation_pending_counts_as_inactive() {
        let effects = reset_visibility(
            paragon_core::world::state::object::ObjectType::Creature,
            |o| {
                o.active = true;
                o.deactivating = true;
            },
            false,
            1,
        );
        assert_eq!(
            effects,
            [paragon_core::world::state::effects_holder::HolderEffects::Remove]
        );
    }

    /// `ActionChangeVisibility::Reset` (0x007D44D0): with no creature mapped (`GetMappedCreature` 0x007CDD10 through
    /// `GetCreatureById` 0x005D58C0, which answers none for an object that is no creature) the actor is set visible (`PUSH 0x1`
    /// at 0x007D44F7), whatever the object's own activity: an inactive placeable in the scene is not hidden.
    #[test]
    fn reset_0x007d44d0_no_mapped_creature_is_shown() {
        let effects = reset_visibility(
            paragon_core::world::state::object::ObjectType::Placeable,
            |o| o.active = false,
            false,
            1,
        );
        assert!(effects.is_empty(), "shown, as it already was: {effects:?}");
    }

    /// `ActionChangeVisibility::Reset` (0x007D44D0) runs once for each ChangeVisibility action (each one's destructor,
    /// 0x007DBAE0), but `SetVisible` (0x007D4220) leaves a model already as asked alone: two actions take the effects off once.
    /// An actor with no ChangeVisibility action has no Reset of it.
    #[test]
    fn reset_0x007d44d0_once_for_each_action_changes_what_one_does() {
        let inactive = |o: &mut paragon_core::world::state::object::Object| o.active = false;
        let two = reset_visibility(
            paragon_core::world::state::object::ObjectType::Creature,
            inactive,
            false,
            2,
        );
        assert_eq!(two, [paragon_core::world::state::effects_holder::HolderEffects::Remove]);
        let none = reset_visibility(
            paragon_core::world::state::object::ObjectType::Creature,
            inactive,
            false,
            0,
        );
        assert!(none.is_empty());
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

    /// A cut of two actors, ids 7 and 8, the first with a head tracking from 0.5 to 3 looking at `target` at speed 2, at 4
    /// frames a second, each actor drawn by its own entity.
    fn head_tracking_cut(target: i32) -> (Playing, Entity, Entity) {
        let tracking = CutsceneAction {
            kind_type: HEADTRACKING,
            start: 0.5,
            stop: 3.0,
            actor: target,
            look_speed: 2.0,
            ..Default::default()
        };
        let cut = Cutscene {
            run_time: 3.0,
            fps: 4,
            actors: vec![
                CutsceneActor {
                    id: 7,
                    actions: vec![tracking],
                    ..Default::default()
                },
                CutsceneActor {
                    id: 8,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        let mut world = bevy::prelude::World::new();
        let (a, b) = (world.spawn_empty().id(), world.spawn_empty().id());
        playing.actors[0].entity = Some(a);
        playing.actors[1].entity = Some(b);
        (playing, a, b)
    }

    /// `ActionHeadtracking::Update` (0x007D0D00): the target is the actor the action names (`FindActorById` 0x007D0470, CALL at
    /// 0x007D0D2D); naming the actor itself or no actor of the cut is no target (0x007D0D34-0x007D0D39), toward neutral.
    #[test]
    fn action_headtracking_0x007d0d00_target_is_the_named_other_actor() {
        let (mut playing, a, b) = head_tracking_cut(8);
        playing.clock.t = 1.0;
        let tracks = playing.headtracks();
        assert_eq!(tracks.len(), 1);
        assert_eq!((tracks[0].0, tracks[0].2), (a, Some(b)));
        for none in [7, 99, -1] {
            let (mut playing, a, _) = head_tracking_cut(none);
            playing.clock.t = 1.0;
            let tracks = playing.headtracks();
            assert_eq!((tracks[0].0, tracks[0].2), (a, None), "{none}");
        }
    }

    /// 0x007D0D48-0x007D0D56: the look-at's turn-speed multiplier is the action's speed (+0x2C), read from it.
    #[test]
    fn action_headtracking_0x007d0d00_sets_the_actions_speed() {
        let (mut playing, _, _) = head_tracking_cut(8);
        playing.clock.t = 1.0;
        let tracks = playing.headtracks();
        assert_eq!(tracks[0].1.speed, 2.0);
        assert_eq!(tracks[0].1.start, 0.5);
    }

    /// `LookAt::Apply` (CALL 0x007D0E9A) is handed the cut's frames: the steps the step took reach the look-at once each, in
    /// order, and a step with no new frame due hands it none, so the head does not turn.
    #[test]
    fn action_headtracking_0x007d0d00_steps_reach_the_look_at_once() {
        let (mut playing, a, b) = head_tracking_cut(8);
        playing.run_to(0.0);
        playing.run_to(1.0);
        assert_eq!(playing.take_head_steps(a), vec![0.25, 0.25]);
        assert!(playing.take_head_steps(a).is_empty(), "taken once");
        playing.run_to(1.1);
        assert!(playing.take_head_steps(a).is_empty(), "no frame due");
        playing.run_to(1.5);
        assert_eq!(playing.take_head_steps(a), vec![0.25, 0.25]);
        assert!(playing.take_head_steps(b).is_empty(), "the other actor tracks nothing");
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
        assert!((playing.actors[0].position.glam().unwrap() - Vec3::new(1.0, 0.0, 0.0)).length() < 1e-5);
        // Halfway through the first clip (1 s of 2): half its travel, 2 m along +y.
        playing.run_to(2.0);
        assert!((playing.actors[0].position.glam().unwrap() - Vec3::new(1.0, 2.0, 0.0)).length() < 1e-4);
        // After it: its last key stays, 4 m along +y, and its 90 degree turn.
        playing.run_to(4.0);
        assert!((playing.actors[0].position.glam().unwrap() - Vec3::new(1.0, 4.0, 0.0)).length() < 1e-4);
        let facing = playing.actors[0].orientation.glam().unwrap_or(Quat::IDENTITY) * Vec3::Y;
        assert!((facing - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-4, "{facing:?}");
        // The second clip's delta is turned by that extended turn: 1 s of its 2 s is 2 m along the turned +y (-x).
        playing.run_to(6.0);
        assert!((playing.actors[0].position.glam().unwrap() - Vec3::new(1.0 - 2.0, 4.0, 0.0)).length() < 1e-4);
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
            playing.actors[0].position.glam().expect("placed")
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
            playing.actors[0].orientation.glam().expect("turned")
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
            playing.actors[0].position.glam().expect("placed")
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
            (a.position.glam().unwrap(), a.orientation.glam().unwrap() * Vec3::Y)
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
        assert!(close(
            playing.actors[0].position.glam().unwrap(),
            Vec3::new(3.0, -5.0, 0.0)
        ));
        // 2.4 s in: far away and under the floor, whole, whatever the weight (a lone clip's is normalised to 1).
        playing.run_to(10.0 + 3.2);
        assert!(close(
            playing.actors[0].position.glam().unwrap(),
            Vec3::new(-30.0, -78.7, -3.0)
        ));
        // Left at the end, its last key and weight stay.
        playing.run_to(20.0);
        assert!(close(
            playing.actors[0].position.glam().unwrap(),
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
        let turned = playing.actors[0].orientation.glam().expect("turned");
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
                playing.actors[0].position.glam().unwrap(),
                playing.actors[0].orientation.glam().unwrap(),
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

    /// A cut of one SetFog action (46) live from 0 to 10 s, its fog on, and a skip marker at 5 s.
    fn fog_cut() -> Cutscene {
        Cutscene {
            run_time: 10.0,
            actors: vec![CutsceneActor {
                actions: vec![
                    CutsceneAction {
                        kind_type: SET_FOG,
                        stop: 10.0,
                        fog: Some(daolib_sys::CutFog {
                            enabled: true,
                            intensity: 0.5,
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                    CutsceneAction {
                        kind_type: SKIP_MARKER,
                        start: 5.0,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    /// `ActionSetFog::Reset` (0x007CD3F0), run at the teardown by `Actor::Reset` (slot +0x8, 0x007D8A91): the fog override a
    /// SetFog put on the atmosphere is cleared (`SetFogOverride` with null, 0x005389B0), so the area's own fog shows again.
    #[test]
    fn set_fog_reset_clears_the_override_as_the_cut_is_let_go() {
        use crate::render::render_path::SetFogOverride;
        let mut app = App::new();
        app.add_message::<SetFogOverride>()
            .init_resource::<Cutscenes>()
            .add_systems(Update, set_fog_override);
        let mut playing = Playing::new("t".into(), fog_cut(), (Vec3::ZERO, Quat::IDENTITY), None);
        playing.run_to(1.0);
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(playing);
        let sent = |app: &mut App| -> Vec<Option<f32>> {
            app.world_mut()
                .resource_mut::<Messages<SetFogOverride>>()
                .drain()
                .map(|SetFogOverride(f)| f.map(|f| f.intensity))
                .collect()
        };
        app.update();
        assert_eq!(sent(&mut app), vec![Some(0.5)], "the SetFog's Update puts its fog on");
        app.world_mut().resource_mut::<Cutscenes>().playing = None;
        app.update();
        assert_eq!(sent(&mut app), vec![None], "the teardown's Reset clears it");
        app.update();
        assert_eq!(
            sent(&mut app),
            Vec::<Option<f32>>::new(),
            "cleared once, nothing more to clear"
        );
    }

    /// A seek's `ResetActions` (0x007D0B20) calls each action's slot +0xC, not `ActionSetFog::Reset` (slot +0x8, 0x007CD3F0):
    /// a skip to a marker leaves the SetFog's fog on the override.
    #[test]
    fn a_seek_does_not_clear_the_set_fog() {
        let mut playing = Playing::new("t".into(), fog_cut(), (Vec3::ZERO, Quat::IDENTITY), None);
        playing.run_to(1.0);
        assert!(playing.fog.is_some());
        assert!(playing.seek_marker(), "the marker at 5 s is ahead");
        let sought = (0..3).any(|_| playing.step(0.1));
        assert!(sought, "an update goes to the marker");
        assert!(playing.clock.t >= 5.0);
        assert_eq!(playing.fog.map(|f| f.intensity), Some(0.5));
    }

    /// A cut of two movie actions (the first until 8 s, the second from 9 s) and a skip marker at 5 s.
    fn movie_cut() -> Cutscene {
        let movie = |start, stop| CutsceneAction {
            kind_type: PLAY_MOVIE,
            start,
            stop,
            movie: "cin_test".into(),
            ..Default::default()
        };
        Cutscene {
            run_time: 10.0,
            actors: vec![CutsceneActor {
                actions: vec![
                    movie(1.0, 8.0),
                    CutsceneAction {
                        kind_type: SKIP_MARKER,
                        start: 5.0,
                        ..Default::default()
                    },
                    movie(9.0, 10.0),
                ],
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn stop_on_movie() -> paragon_core::gui::sound::SoundRequest {
        paragon_core::gui::sound::SoundRequest::Stop {
            event: paragon_core::audio::ON_MOVIE.into(),
        }
    }

    /// A seek's `ResetActions` (0x007D0B20, CALLs at 0x007E4354 and 0x007E4365 in the player's state 3) calls each action's
    /// slot +0xC, a movie's `ActionPlayMovie::Stop` (0x007CE880): the movie player and the OnMovie ducking are stopped once
    /// for each movie action, started or not, and the started byte cleared; the movie the seek landed inside is not begun
    /// again (its start window is passed).
    #[test]
    fn a_seek_to_a_marker_stops_the_cuts_movies() {
        let mut playing = Playing::new("t".into(), movie_cut(), (Vec3::ZERO, Quat::IDENTITY), None);
        playing.started.insert((0, 0));
        assert!(playing.seek_marker(), "the marker at 5 s is ahead");
        let sought = (0..3).any(|_| playing.step(0.1));
        assert!(sought, "an update goes to the marker");
        assert_eq!(playing.movie_stops, [stop_on_movie(), stop_on_movie()]);
        assert!(!playing.started.contains(&(0, 0)));
        assert!(playing.movie_requests.is_empty(), "not started again at the marker");
    }

    /// The teardown's `Actor::Reset` (0x007D8920) runs `ActionPlayMovie::Reset` (0x007CE920) and so its Stop (0x007CE880)
    /// on every movie action, whether its movie started or not: one ducking stop for each, their started bytes cleared.
    #[test]
    fn every_movie_action_is_stopped_started_or_not() {
        let mut playing = Playing::new("t".into(), movie_cut(), (Vec3::ZERO, Quat::IDENTITY), None);
        playing.started.insert((0, 0));
        playing.stop_movies();
        assert_eq!(playing.movie_stops, [stop_on_movie(), stop_on_movie()]);
        assert!(playing.started.is_empty());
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

    /// A script cutscene showing line 7, its voice playing (`hasVO`, the speak-line action's +0x49) or not, as
    /// `ActionSpeakLine::Update` (0x007CF840) hands it to `GameModeCutscene::SetSubtitle` (0x00691FF0).
    #[cfg(feature = "gui")]
    fn showing_line(voiced: bool) -> Cutscenes {
        let mut playing = Playing::new("t".into(), Cutscene::default(), (Vec3::ZERO, Quat::IDENTITY), None);
        playing.subtitle = Some(7);
        playing.voiced = voiced.then_some(7);
        Cutscenes {
            playing: Some(playing),
            skip: false,
        }
    }

    /// 0x0069202D not taken: a voiced line with the subtitles option below 1 gives the GUI the empty text (0xADEF14).
    #[cfg(feature = "gui")]
    #[test]
    fn set_subtitle_hides_a_voiced_line_below_level_one() {
        assert_eq!(showing_line(true).subtitle(0), None);
    }

    /// The JG at 0x0069202D: a voiced line with the option at 1 or above shows its text.
    #[cfg(feature = "gui")]
    #[test]
    fn set_subtitle_shows_a_voiced_line_at_level_one_or_more() {
        assert_eq!(showing_line(true).subtitle(1), Some(7));
        assert_eq!(showing_line(true).subtitle(2), Some(7));
    }

    /// The JZ at 0x0069201B: a line with no voice shows its text whatever the option.
    #[cfg(feature = "gui")]
    #[test]
    fn set_subtitle_shows_a_line_with_no_voice_at_any_level() {
        for level in [-1, 0, 1, 2] {
            assert_eq!(showing_line(false).subtitle(level), Some(7));
        }
    }

    /// TEST EAX,EAX / JG at 0x0069202B: the option shows a voiced line only above 0; 0 and a negative value hide it.
    #[cfg(feature = "gui")]
    #[test]
    fn set_subtitle_shows_a_voiced_line_only_above_zero() {
        assert_eq!(showing_line(true).subtitle(-1), None);
        assert_eq!(showing_line(true).subtitle(0), None);
        assert_eq!(showing_line(true).subtitle(1), Some(7));
    }

    /// hasVO is the voice of the line shown: a voice started for an earlier line does not hide a later, unvoiced one.
    #[cfg(feature = "gui")]
    #[test]
    fn set_subtitle_reads_the_voice_of_the_line_it_is_given() {
        let mut cuts = showing_line(true);
        cuts.playing.as_mut().unwrap().subtitle = Some(8);
        assert_eq!(cuts.subtitle(0), Some(8));
    }

    /// `GameModeCutscene::Leave` (0x00692450) clears with the empty text, which clears whatever shows (the JZ at
    /// 0x006920DF): with the mode left there is no cut, and no subtitle at any level.
    #[cfg(feature = "gui")]
    #[test]
    fn clear_subtitle_with_no_text_leaves_nothing_shown() {
        let none = Cutscenes::default();
        for level in [0, 1, 2] {
            assert_eq!(none.subtitle(level), None);
        }
    }

    /// 0x006920EF: once the line's voice is over (`ActionSpeakLine::Update` 0x007CF840), its text clears what still shows it.
    #[cfg(feature = "gui")]
    #[test]
    fn clear_subtitle_clears_the_line_still_shown_once_its_voice_ends() {
        let mut cuts = showing_line(false);
        assert_eq!(cuts.subtitle(1), Some(7), "shown while its voice plays");
        cuts.playing.as_mut().unwrap().voice_ended = Some(7);
        assert_eq!(cuts.subtitle(1), None);
        assert_eq!(cuts.subtitle(0), None);
    }

    /// The JZ at 0x006920F6: an earlier line's voice ending leaves the later line shown.
    #[cfg(feature = "gui")]
    #[test]
    fn clear_subtitle_leaves_a_later_line_shown() {
        let mut cuts = showing_line(false);
        let playing = cuts.playing.as_mut().unwrap();
        playing.subtitle = Some(8);
        playing.voice_ended = Some(7);
        assert_eq!(cuts.subtitle(1), Some(8));
    }

    /// `~ActionSpeakLine` (0x007D9760) clears its line's text as the cut is let go: once the cut is gone, nothing shows.
    #[cfg(feature = "gui")]
    #[test]
    fn clear_subtitle_as_the_cut_is_let_go() {
        let mut cuts = showing_line(false);
        assert_eq!(cuts.subtitle(1), Some(7));
        cuts.playing.take();
        assert_eq!(cuts.subtitle(1), None);
    }

    /// A cut of one actor with a spoken line for each start and text of `lines`, each a second long.
    fn cut_of_lines(lines: &[(f32, u32)]) -> Playing {
        let actions = lines
            .iter()
            .map(|&(start, text)| CutsceneAction {
                kind_type: SPEAK_LINE,
                start,
                stop: start + 1.0,
                text,
                ..default()
            })
            .collect();
        let actor = CutsceneActor {
            id: 1,
            actions,
            ..default()
        };
        let cut = Cutscene {
            actors: vec![actor],
            ..default()
        };
        Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None)
    }

    /// `ActionSpeakLine::Update` (0x007CF840): `SetSubtitle` (CALL 0x007CFA94) writes the GUI's text at a line's first run,
    /// so the same text cleared when an earlier line's voice ended (`ClearSubtitle`, CALL 0x007CFC50) shows again.
    #[test]
    fn action_speak_line_update_0x007cf840_a_line_set_anew_shows_after_the_same_text_was_cleared() {
        let mut playing = cut_of_lines(&[(1.0, 7), (5.0, 7)]);
        playing.clock.t = 1.0;
        playing.start_actions(true, 0.9);
        assert_eq!(playing.subtitle_shown(), Some(7));
        // The first line's voice is over: its text is cleared.
        playing.voice_ended = Some(7);
        assert_eq!(playing.subtitle_shown(), None);
        playing.clock.t = 5.0;
        playing.start_actions(true, 4.9);
        assert_eq!(
            playing.subtitle_shown(),
            Some(7),
            "the second line's first run sets it again"
        );
    }

    /// `ActionSpeakLine::Update` (0x007CF840): only the first run sets the subtitle (0x007CF8B7 past the window's tests); a
    /// line whose start the steps passed over takes 0x007CFB50 and leaves the line before it shown, and a line with no
    /// string reference hands the empty text.
    #[test]
    fn action_speak_line_update_0x007cf840_only_a_first_run_changes_the_subtitle() {
        let mut playing = cut_of_lines(&[(1.0, 7), (5.0, 8), (9.0, u32::MAX)]);
        playing.clock.t = 1.0;
        playing.start_actions(true, 0.9);
        assert_eq!(playing.subtitle_shown(), Some(7));
        // The second line is first met half a second in: its window is past.
        playing.clock.t = 5.5;
        playing.start_actions(true, 5.4);
        assert_eq!(playing.subtitle_shown(), Some(7));
        playing.clock.t = 9.0;
        playing.start_actions(true, 8.9);
        assert_eq!(playing.subtitle_shown(), None);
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
            let turned = playing.actors[0].orientation.glam().expect("turned") * Vec3::Y;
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
        // A start on the step before is taken again (`prev <= start`, 0x007D8B5C).
        assert_eq!(
            step_times(&cut, &[], false, JUMP_STARTS, JUMP_STOPS),
            [JUMP_STARTS, TRACK_STOPS, JUMP_STOPS]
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
        assert_eq!(playing.actors[0].position.glam(), Some(Vec3::new(1.0, 0.0, 0.0)));
        playing.run_to(1.5);
        assert_eq!(playing.actors[0].position.glam(), Some(Vec3::new(7.0, 8.0, 9.0)));
        playing.run_to(3.0);
        assert_eq!(playing.actors[0].position.glam(), Some(Vec3::new(7.0, 8.0, 9.0)));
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
        playing.actors[1].position = Some(Vec3::Z).core();
        for _ in 0..2 {
            playing.pose_all();
        }
        assert!((playing.actors[0].position.glam().unwrap().z - 1.85).abs() < 1e-5);
        assert!((playing.actors[1].position.glam().unwrap().z - 0.7).abs() < 1e-5);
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
        assert_eq!(playing.actors[0].position.glam(), Some(BOUND + Vec3::Z * LIFT));
        assert_eq!(
            playing.actors[1].position.glam(),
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
        let mut world = paragon_core::world::World::default();
        let area = world.module();
        let ran = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "a",
            "a",
            area,
            Vec3::ZERO.core(),
        );
        let waiting = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "b",
            "b",
            area,
            Vec3::ZERO.core(),
        );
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

    /// `ActionSetGore::Reset` (0x007CFD00) is a SetGore action's own: at the cut's end the creature of an actor with no
    /// SetGore action keeps its gore, while the one beside it with the action is cleared.
    #[test]
    fn action_set_gore_reset_0x007cfd00_leaves_an_actor_without_the_action_be() {
        let mut world = paragon_core::world::World::default();
        let area = world.module();
        let with = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "a",
            "a",
            area,
            Vec3::ZERO.core(),
        );
        let without = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "b",
            "b",
            area,
            Vec3::ZERO.core(),
        );
        world.get_mut(with).unwrap().gore = 0.4;
        world.get_mut(without).unwrap().gore = 0.6;
        let mut app = App::new();
        app.insert_resource(crate::scripting::ScriptWorld(world))
            .init_resource::<Cutscenes>()
            .add_systems(Update, drive_gore);
        let cut = Cutscene {
            run_time: 100.0,
            actors: vec![
                CutsceneActor {
                    actions: vec![CutsceneAction {
                        kind_type: SET_GORE,
                        stop: 100.0,
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                CutsceneActor::default(),
            ],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.actors[0].object = Some(with);
        playing.actors[1].object = Some(without);
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(playing);
        app.update();
        app.world_mut().resource_mut::<Cutscenes>().playing = None;
        app.update();
        assert_eq!(gore_of_object(&app, with), 0.0, "reset by its action");
        assert_eq!(gore_of_object(&app, without), 0.6, "no SetGore action, no reset");
    }

    /// An app running [`drive_gore`] over a cut of one actor with a SetGore action, playing, with `world` as the script world.
    /// The actor names a creature template and no model, as one `Actor::Bind` (0x007E36B0) assembles a figure for.
    fn gore_app(world: paragon_core::world::World) -> App {
        let mut app = App::new();
        app.insert_resource(crate::scripting::ScriptWorld(world))
            .init_resource::<Cutscenes>()
            .add_systems(Update, drive_gore);
        let cut = Cutscene {
            run_time: 100.0,
            actors: vec![CutsceneActor {
                creature: "template".into(),
                actions: vec![CutsceneAction {
                    kind_type: SET_GORE,
                    stop: 100.0,
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(playing);
        app
    }

    /// The actor's state in the playing cut of [`gore_app`].
    fn gore_actor(app: &mut App) -> Mut<'_, Acted> {
        app.world_mut()
            .resource_mut::<Cutscenes>()
            .map_unchanged(|c| &mut c.playing.as_mut().unwrap().actors[0])
    }

    fn gore_of_object(app: &App, o: u32) -> f32 {
        app.world()
            .resource::<crate::scripting::ScriptWorld>()
            .0
            .get(o)
            .unwrap()
            .gore
    }

    /// 0x007CFCA0 hands the action's level to `CAppearance::SetGore` (0x00747C40): one within 0 and 1 is stored as given,
    /// one below 0 as 0.
    #[test]
    fn action_set_gore_update_0x007cfca0_stores_a_level_within_the_range_as_given_and_one_below_as_zero() {
        let mut world = paragon_core::world::World::default();
        let area = world.module();
        let c = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "a",
            "a",
            area,
            Vec3::ZERO.core(),
        );
        let mut app = gore_app(world);
        gore_actor(&mut app).object = Some(c);
        gore_actor(&mut app).gore = Some(0.25);
        app.update();
        assert_eq!(gore_of_object(&app, c), 0.25);
        gore_actor(&mut app).gore = Some(-0.5);
        app.update();
        assert_eq!(gore_of_object(&app, c), 0.0, "clamped at 0 by the setter");
    }

    /// 0x007CFCA0 runs every live update: a later level replaces the one before, lower or higher.
    #[test]
    fn action_set_gore_update_0x007cfca0_each_update_replaces_the_level() {
        let mut world = paragon_core::world::World::default();
        let area = world.module();
        let c = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "a",
            "a",
            area,
            Vec3::ZERO.core(),
        );
        let mut app = gore_app(world);
        gore_actor(&mut app).object = Some(c);
        gore_actor(&mut app).gore = Some(0.75);
        app.update();
        assert_eq!(gore_of_object(&app, c), 0.75);
        gore_actor(&mut app).gore = Some(0.1);
        app.update();
        assert_eq!(gore_of_object(&app, c), 0.1);
        gore_actor(&mut app).gore = Some(0.5);
        app.update();
        assert_eq!(gore_of_object(&app, c), 0.5);
    }

    /// An unmapped actor that names a model has the bare model at +0x154 (`Actor::Bind` 0x007E38B5), which `GetEntity`
    /// (0x007CF410) does not answer (the JZ at 0x007CFCE5): what it draws takes no gore, template or not.
    #[test]
    fn action_set_gore_update_0x007cfca0_an_unmapped_actor_drawn_from_a_model_name_takes_no_gore() {
        use crate::render::render_path::{PathMaterials, Vanilla};
        let mut app = gore_app(paragon_core::world::World::default());
        app.world_mut()
            .resource_mut::<Cutscenes>()
            .playing
            .as_mut()
            .unwrap()
            .cut
            .actors[0]
            .model = "model".into();
        let mesh = app
            .world_mut()
            .spawn(PathMaterials {
                vanilla: Vanilla::Character(Handle::default()),
                instance: None,
            })
            .id();
        let figure = app.world_mut().spawn_empty().add_child(mesh).id();
        gore_actor(&mut app).figure = true;
        gore_actor(&mut app).entity = Some(figure);
        gore_actor(&mut app).gore = Some(0.5);
        app.update();
        assert!(app.world().get::<bevy::mesh::MeshTag>(mesh).is_none());
    }

    /// An actor with no mapped creature has its own model (`GetEntity` 0x007CF410: the figure of its creature template) take
    /// the level through `SetModelGoreThreshold` (0x006B1BC0, at 0x007CFCEF): no appearance's getter is asked, so the
    /// `ShowGore` option off does not hide it, and only the character meshes of its tree carry it.
    #[test]
    fn action_set_gore_update_0x007cfca0_an_unmapped_actors_model_takes_the_level_straight() {
        use crate::render::render_path::{PathMaterials, Vanilla};
        let mut world = paragon_core::world::World::default();
        world.interface.show_gore = false;
        let mut app = gore_app(world);
        let mesh = app
            .world_mut()
            .spawn(PathMaterials {
                vanilla: Vanilla::Character(Handle::default()),
                instance: None,
            })
            .id();
        let other = app
            .world_mut()
            .spawn(PathMaterials {
                vanilla: Vanilla::Standard(Handle::default()),
                instance: None,
            })
            .id();
        let figure = app.world_mut().spawn_empty().add_children(&[mesh, other]).id();
        gore_actor(&mut app).figure = true;
        gore_actor(&mut app).entity = Some(figure);
        gore_actor(&mut app).gore = Some(0.25);
        app.update();
        let tag = app.world().get::<bevy::mesh::MeshTag>(mesh).map(|t| t.value);
        assert_eq!(
            tag,
            Some(paragon_core::rendering::gore::tag(0.25)),
            "the level as given, ShowGore off"
        );
        assert_ne!(tag, Some(paragon_core::rendering::gore::tag(0.0)));
        assert!(
            app.world().get::<bevy::mesh::MeshTag>(other).is_none(),
            "not a character mesh"
        );
        gore_actor(&mut app).gore = Some(0.1);
        app.update();
        let tag = app.world().get::<bevy::mesh::MeshTag>(mesh).map(|t| t.value);
        assert_eq!(tag, Some(paragon_core::rendering::gore::tag(0.1)), "every live update");
    }

    /// An unmapped actor with no model (`GetEntity` null, the JZ at 0x007CFCE5) changes nothing; nor does one whose action
    /// has not updated.
    #[test]
    fn action_set_gore_update_0x007cfca0_an_unmapped_actor_without_a_model_or_a_level_changes_nothing() {
        use crate::render::render_path::{PathMaterials, Vanilla};
        let mut app = gore_app(paragon_core::world::World::default());
        let mesh = app
            .world_mut()
            .spawn(PathMaterials {
                vanilla: Vanilla::Character(Handle::default()),
                instance: None,
            })
            .id();
        let figure = app.world_mut().spawn_empty().add_child(mesh).id();
        gore_actor(&mut app).figure = true;
        gore_actor(&mut app).gore = Some(0.5);
        app.update();
        assert!(app.world().get::<bevy::mesh::MeshTag>(mesh).is_none(), "no model");
        gore_actor(&mut app).entity = Some(figure);
        gore_actor(&mut app).gore = None;
        app.update();
        assert!(app.world().get::<bevy::mesh::MeshTag>(mesh).is_none(), "no level yet");
    }

    /// `ActionTogglePhysics::Update` (0x007CFC90) switches the cloth of its own actor's model alone (the one
    /// `Actor::GetEntity` 0x007CF410 gives, else the actor's +0x154), through `SetClothPhysics` (0x007CF800); nothing
    /// switches it back when the cut is let go.
    #[test]
    fn action_toggle_physics_update_0x007cfc90_switches_its_own_actors_model_and_keeps_after_the_cut() {
        let cloth = || daolib_sys::Cloth {
            material: String::new(),
            stretching_stiffness: 1.0,
            bending_stiffness: 0.1,
            damping: 0.0,
            density: 1.0,
            solver_iterations: 5,
            external_acceleration: [0.0; 3],
            flags: daolib_sys::Cloth::GRAVITY,
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
            uvs: vec![[0.0, 0.0]; 3],
            indices: vec![0, 1, 2],
            attachments: Vec::new(),
        };
        let mut app = App::new();
        app.init_resource::<Cutscenes>()
            .add_systems(Update, drive_cloth_physics);
        let switched = app.world_mut().spawn_empty().id();
        let cape = app
            .world_mut()
            .spawn((
                crate::render::cloth::ClothNode::new(&cloth(), Handle::default()),
                ChildOf(switched),
            ))
            .id();
        let other = app.world_mut().spawn_empty().id();
        let banner = app
            .world_mut()
            .spawn((
                crate::render::cloth::ClothNode::new(&cloth(), Handle::default()),
                ChildOf(other),
            ))
            .id();
        let toggle = || CutsceneAction {
            kind_type: ActionKind::TogglePhysics as u8,
            stop: 10.0,
            ..Default::default()
        };
        let cut = Cutscene {
            run_time: 10.0,
            actors: vec![
                CutsceneActor {
                    actions: vec![toggle()],
                    ..Default::default()
                },
                CutsceneActor {
                    actions: vec![toggle()],
                    ..Default::default()
                },
                CutsceneActor {
                    actions: vec![toggle()],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.actors[0].entity = Some(switched);
        playing.actors[0].cloth_physics = Some(false);
        playing.actors[1].entity = Some(other);
        // An actor with no model (neither arm of `SetClothPhysics`, the JZ at 0x007CF81D): its switch falls on nothing.
        playing.actors[2].cloth_physics = Some(false);
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(playing);
        app.update();
        let simulating = |app: &App, e: Entity| {
            app.world()
                .get::<crate::render::cloth::ClothNode>(e)
                .expect("cloth")
                .simulating()
        };
        assert!(!simulating(&app, cape));
        assert!(
            simulating(&app, banner),
            "an actor whose action has not updated keeps its cloth's own"
        );
        app.world_mut().resource_mut::<Cutscenes>().playing = None;
        app.update();
        assert!(!simulating(&app, cape), "no reset at the cut's end");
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
        playing.start_actions(true, 0.0);
        assert_eq!(playing.face_requests, [(0, 0)]);
        assert!(!playing.started.contains(&(0, 0)), "not begun by the asking");
        playing.start_actions(true, 0.0);
        assert_eq!(playing.face_requests, [(0, 0)], "asked again while the window holds");
        playing.clock.t = LATE;
        playing.start_actions(true, BEFORE_LATE);
        assert!(
            playing.face_requests.is_empty(),
            "a run outside the window asks for nothing"
        );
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
        assert!(!playing.shows_continue(), "a seek leaves +0x1B4 clear");
        // No marker left: the cut ends, and no stop of its own: its sounds are stopped as it is let go (each ActionSound's
        // destructor, 0x007D91A0, by the player's +0x1B4, which the skip set at 0x00691E32).
        app.world_mut().resource_mut::<Cutscenes>().skip = true;
        app.update();
        let cuts = app.world().resource::<Cutscenes>();
        let playing = cuts.playing.as_ref().unwrap();
        assert!(playing.clock.ended);
        assert!(playing.shows_continue(), "+0x1B4 set: the release stops the sounds");
        assert_eq!(stops(&mut app).1, 0);
    }

    /// A script cut with no marker skipped early (Skip 0x007CD0F0 at 0x00691E3F, the time shown short of the run time) leaves
    /// its skipped byte (+0x119) clear, so the release's face stop stops a voice still playing (0x007D992A); the +0x1B4 the
    /// skip set still cancels the fade.
    #[test]
    fn a_script_cut_skipped_early_leaves_its_skipped_byte_clear() {
        let cut = Cutscene {
            run_time: 10.0,
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        assert!(!playing.skipped, "Start clears +0x119 (0x007CD0E1)");
        assert!(!playing.skip_cutscene());
        assert!(playing.clock.ended && !playing.skipped);
        let stop = rules::action_animate_face_destructor(playing.skipped, playing.shows_continue());
        assert!(stop.stop_voice && stop.cancel_fade);
    }

    /// A script cut run to its end is skipped by its Update (+0x18 set, +0x110 clear: 0x007E441C), where the time shown is
    /// the last frame's: its skipped byte set where that time has reached the run time, so a face's voice plays on.
    #[test]
    fn a_script_cut_run_to_its_end_is_skipped_by_its_update() {
        let cut = Cutscene {
            run_time: 1.0,
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        for _ in 0..10 {
            playing.step(0.5);
        }
        assert!(playing.clock.ended);
        assert_eq!(playing.skipped, rules::skip(1.0, playing.clock.t).set_skipped);
        assert!(playing.skipped, "30 frames a second: the last frame is at the run time");
        assert!(!rules::action_animate_face_destructor(playing.skipped, false).stop_voice);
    }

    /// A line's cut is held at its end (+0x110): its Update never skips it (0x007E4418), so +0x119 stays as Start left it,
    /// clear, and the release's face stop stops a voice still playing.
    #[test]
    fn a_line_cut_run_to_its_end_leaves_its_skipped_byte_clear() {
        let cut = Cutscene {
            run_time: 1.0,
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), Some(("c".into(), 1)));
        for _ in 0..10 {
            playing.step(0.5);
        }
        assert!(playing.clock.ended && !playing.skipped);
    }

    /// The skip system with a script cut's player, as the cutscene mode gives `SkipCutsceneMessage` to it.
    fn skipping(cut: Option<Cutscene>) -> App {
        let mut app = App::new();
        app.add_message::<crate::input::KeyMessage>()
            .add_message::<crate::audio::music::MusicCommand>()
            .init_resource::<crate::conversation::dialogue::DialogueInput>()
            .init_resource::<crate::ui::video::Movies>()
            .init_resource::<Cutscenes>()
            .add_systems(Update, skip);
        app.world_mut().resource_mut::<Cutscenes>().playing =
            cut.map(|c| Playing::new("t".into(), c, (Vec3::ZERO, Quat::IDENTITY), None));
        app
    }

    /// 0x00691E32 then `CutscenePlayer::Skip` (0x00691E3F): a script cut with no marker skipped ends, and its +0x1B4 is set,
    /// so the release stops its sounds and cancels its faces' fades (0x007D9209, 0x007D9944), where a script cut's byte is
    /// otherwise clear; and the music hands back to `main`.
    #[test]
    fn a_script_cut_skipped_to_its_end_stops_its_sounds_as_it_is_let_go() {
        let mut app = skipping(Some(Cutscene {
            run_time: 10.0,
            ..Default::default()
        }));
        assert!(
            !app.world()
                .resource::<Cutscenes>()
                .playing
                .as_ref()
                .unwrap()
                .shows_continue(),
            "clear before the skip"
        );
        app.world_mut().write_message(crate::input::KeyMessage::SkipCutscene);
        app.update();
        let playing = app.world().resource::<Cutscenes>().playing.as_ref().unwrap();
        assert!(playing.clock.ended);
        assert!(playing.shows_continue());
        let music: Vec<_> = app
            .world_mut()
            .resource_mut::<Messages<crate::audio::music::MusicCommand>>()
            .drain()
            .collect();
        assert!(matches!(
            music.as_slice(),
            [crate::audio::music::MusicCommand::ReturnToMain]
        ));
    }

    /// 0x00691D98: with no cut's player the skip does nothing.
    #[test]
    fn a_skip_with_no_cutscene_does_nothing() {
        let mut app = skipping(None);
        app.world_mut().write_message(crate::input::KeyMessage::SkipCutscene);
        app.update();
        assert!(app.world().resource::<Cutscenes>().playing.is_none());
        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<crate::audio::music::MusicCommand>>()
                .drain()
                .count(),
            0
        );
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

    /// `Actor::CollectStepTimes` (0x007D8B00, `CMP [EAX + 0x94], 0x5` / `JNZ` at 0x007D8D57): the 1/30 s grid is added only
    /// while the player is seeking; a frame's step over a head tracking adds none.
    #[test]
    fn collect_step_times_0x007d8b00_adds_substeps_only_while_seeking() {
        let cut = Cutscene {
            actors: vec![CutsceneActor {
                id: 1,
                actions: vec![CutsceneAction {
                    kind_type: HEADTRACKING,
                    start: 0.0,
                    stop: 1.0,
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let acted = [Acted::default()];
        assert_eq!(step_times(&cut, &acted, false, 0.1, 0.2), [0.2]);
        assert!(step_times(&cut, &acted, true, 0.1, 0.2).len() > 1);
    }

    /// A scripts double that runs nothing: a bind delivers EVENT_TYPE_CREATURE_ENTERS_DIALOGUE to the module at once
    /// (`BindLookAt` 0x007F2460 at 0x007F25A7), whose handler is no part of `GetAppearanceRecord` (0x007CE5A0).
    struct NoScripts;

    impl paragon_core::conversation::Scripts for NoScripts {
        fn run(&mut self, _: &mut paragon_core::world::World, _: &str, _: u32) -> Result<Option<i32>, String> {
            Ok(None)
        }

        fn plot_flag(&mut self, _: &mut paragon_core::world::World, _: &str, _: i32, _: u32) -> bool {
            false
        }

        fn set_plot_flag(&mut self, _: &mut paragon_core::world::World, _: &str, _: i32, _: bool, _: u32) {}

        fn release_look_at(
            &mut self,
            _: &mut paragon_core::world::World,
            _: u32,
        ) -> Option<paragon_core::conversation::ReleaseShown> {
            None
        }

        fn deliver_now(
            &mut self,
            _: &mut paragon_core::world::World,
            _: u32,
            _: paragon_core::scripting::events::EventData,
        ) {
        }
    }

    /// Fixture: the mapped creature's appearance row, which only its own entity carries.
    const FIXTURE_CREATURE_APPEARANCE: i32 = 41;
    /// Fixture: the mapped creature's gender.
    const FIXTURE_CREATURE_GENDER: i32 = 2;
    /// Fixture: the model an actor's own figure is drawn from.
    const FIXTURE_OWN_MODEL: &str = "own_model";

    /// What a bound cut's actors' appearances are read from, as `EC::Cutscene::Actor::GetAppearanceRecord` (0x007CE5A0) picks
    /// them. The cut has three actors: one mapped to the area's creature (and naming a model of its own besides), one unmapped
    /// with a model that plays, one unmapped with nothing to draw. Each actor answers the appearance its entity carries
    /// ([`crate::world::level::ClipTree`], which `prepare` reads its height from), the template its own figure is drawn from, and
    /// whether it has an entity at all; the last value is the creature's entity.
    fn bound_appearances() -> (Vec<(Option<(i32, i32)>, Option<String>, Option<Entity>)>, Entity) {
        use bevy::ecs::system::RunSystemOnce;
        let mut ecs = World::new();
        let mut world = ScriptWorld::default();
        let area = world.0.add(
            paragon_core::world::state::object::ObjectType::Area,
            "area",
            "area",
            world.0.module(),
            Vec3::ZERO.core(),
        );
        let object = world.0.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "guard",
            "guard",
            area,
            Vec3::ZERO.core(),
        );
        let creature = ecs
            .spawn((
                ScriptObject(object),
                Transform::default(),
                crate::world::level::ClipTree {
                    appearance: FIXTURE_CREATURE_APPEARANCE,
                    gender: FIXTURE_CREATURE_GENDER,
                },
            ))
            .id();
        let plays = || {
            vec![CutsceneAction {
                kind_type: ANIMATION,
                start: 0.0,
                stop: 1.0,
                ..Default::default()
            }]
        };
        let cut = Cutscene {
            actors: vec![
                CutsceneActor {
                    id: 1,
                    name: "guard".into(),
                    mapping_tag: "guard".into(),
                    model: FIXTURE_OWN_MODEL.into(),
                    actions: plays(),
                    ..Default::default()
                },
                CutsceneActor {
                    id: 2,
                    model: FIXTURE_OWN_MODEL.into(),
                    actions: plays(),
                    ..Default::default()
                },
                CutsceneActor {
                    id: 3,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        // LoadCutscene's pair for the actor named "guard".
        let mut paired = vec![rules::player::Paired::default(); playing.cut.actors.len()];
        let names: Vec<&str> = playing.cut.actors.iter().map(|a| a.name.as_str()).collect();
        rules::player::bind_object_id_to_actor_by_tag(&world.0, &names, "guard", object, &mut paired);
        playing.paired = paired;
        let entities: Vec<Option<Entity>> = ecs
            .run_system_once(
                move |mut commands: Commands, creatures: Query<(Entity, &ScriptObject, &Transform)>| {
                    bind(
                        &mut commands,
                        &mut playing,
                        &mut world,
                        &mut NoScripts,
                        &[],
                        &creatures,
                        None,
                    );
                    playing.actors.iter().map(|a| a.entity).collect::<Vec<_>>()
                },
            )
            .unwrap();
        let answers = entities
            .into_iter()
            .map(|entity| {
                let tree = entity
                    .and_then(|e| ecs.get::<crate::world::level::ClipTree>(e))
                    .map(|t| (t.appearance, t.gender));
                let own = entity.and_then(|e| ecs.get::<Figure>(e)).map(|f| f.template.clone());
                (tree, own, entity)
            })
            .collect();
        (answers, creature)
    }

    /// A one-actor cut whose actor's mapping tag is `tag`, at model level `lod`, bound over a world holding one object of
    /// `kind` with that tag, drawn by an entity of its own; `paired` has LoadCutscene's pair give the actor that object
    /// before the bind. Answers the cut as played, the world and the object.
    fn bind_tagged(
        kind: paragon_core::world::state::object::ObjectType,
        tag: &str,
        lod: i32,
        paired: bool,
    ) -> (Playing, ScriptWorld, u32) {
        use bevy::ecs::system::RunSystemOnce;
        let mut ecs = World::new();
        let mut world = ScriptWorld::default();
        let area = world.0.add(
            paragon_core::world::state::object::ObjectType::Area,
            "area",
            "area",
            world.0.module(),
            Vec3::ZERO.core(),
        );
        // The tag is resolved nearest the hero, in the hero's area.
        let hero = world.0.hero();
        if let Some(h) = world.0.get_mut(hero) {
            h.area = area;
        }
        let object = world.0.add(kind, tag, tag, area, Vec3::X.core());
        ecs.spawn((ScriptObject(object), Transform::default()));
        let cut = Cutscene {
            actors: vec![CutsceneActor {
                id: 1,
                mapping_tag: tag.into(),
                lod,
                scale: 1.0,
                // The cut keeps every slot but the head's on.
                inventory: 0x37,
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        if paired {
            let mut pair = rules::player::Paired::default();
            rules::player::bind_object_to_actor(&world.0, object, &mut pair);
            playing.paired = vec![pair];
        }
        let (playing, world) = ecs
            .run_system_once(
                move |mut commands: Commands, creatures: Query<(Entity, &ScriptObject, &Transform)>| {
                    bind(
                        &mut commands,
                        &mut playing,
                        &mut world,
                        &mut NoScripts,
                        &[],
                        &creatures,
                        None,
                    );
                    let empty = Playing::new(String::new(), Cutscene::default(), (Vec3::ZERO, Quat::IDENTITY), None);
                    (std::mem::replace(&mut playing, empty), std::mem::take(&mut world))
                },
            )
            .unwrap();
        (playing, world, object)
    }

    /// `EC::Cutscene::Actor::Bind` (0x007E36B0): an actor LoadCutscene's pair mapped a creature (+0x1C0 not -1, the JNZ at
    /// 0x007E3716) does not resolve its mapping tag: its creature is bound, and nothing goes into the bound list (which
    /// only the resolution fills, 0x007E385D).
    #[test]
    fn actor_bind_0x007e36b0_a_paired_actor_does_not_resolve_its_tag() {
        let (playing, _, guard) = bind_tagged(
            paragon_core::world::state::object::ObjectType::Creature,
            "guard",
            0,
            true,
        );
        assert_eq!(playing.actors[0].object, Some(guard));
        assert!(playing.henchmen.bound.is_empty());
        let (playing, _, guard) = bind_tagged(
            paragon_core::world::state::object::ObjectType::Creature,
            "guard",
            0,
            false,
        );
        assert_eq!(playing.actors[0].object, Some(guard));
        assert_eq!(playing.henchmen.bound, [guard]);
    }

    /// `EC::Cutscene::Actor::Bind` (0x007E36B0): the bound creature's model is forced to the actor's level (`ForceModelLevel`
    /// 0x007CD160 at 0x007E39C6) before `BindObject` (0x007E3A00), whose `SaveLodState` therefore keeps the forced levels.
    #[test]
    fn actor_bind_0x007e36b0_forces_the_level_before_the_bind_saves_it() {
        /// Fixture: the actor's model level (CutsceneActorLod).
        const LOD: i32 = 2;
        let (_, world, guard) = bind_tagged(
            paragon_core::world::state::object::ObjectType::Creature,
            "guard",
            LOD,
            false,
        );
        let o = world.0.get(guard).unwrap();
        assert_eq!(
            o.unavailable_levels,
            paragon_core::rendering::model_lod_level::forced_unavailable_levels(LOD)
        );
        assert_eq!(
            o.saved_unavailable_levels,
            paragon_core::rendering::model_lod_level::forced_unavailable_levels(LOD)
        );
    }

    /// `EC::Cutscene::Actor::Bind` (0x007E36B0): an actor bound a placeable has no model holder (`GetEntity` 0x007CF410 null,
    /// the JZ at 0x007E39C1) and no mapped creature (+0x1C0 is -1, the JZ at 0x007E3BDA): the placeable is the actor's
    /// (`BindObject` for the record's object, 0x007E39ED), but its levels are not forced and no look is set on it.
    #[test]
    fn actor_bind_0x007e36b0_a_placeable_is_bound_with_no_level_forced_and_no_look_set() {
        /// Fixture: the actor's model level (CutsceneActorLod).
        const LOD: i32 = 2;
        let (playing, world, chest) = bind_tagged(
            paragon_core::world::state::object::ObjectType::Placeable,
            "chest",
            LOD,
            false,
        );
        assert_eq!(playing.actors[0].object, Some(chest));
        let o = world.0.get(chest).unwrap();
        assert_eq!(o.unavailable_levels, 0);
        assert!(!o.state.contains_key(paragon_core::animation::character::CUT_WORN));
    }

    /// `EC::Cutscene::Actor::Bind` (0x007E36B0, 0x007E3BD4..0x007E3C29): a mapped creature's look is cleared of the slots the
    /// actor's inventory byte does not keep: the creature holds that byte for its look while the cut has it.
    #[test]
    fn actor_bind_0x007e36b0_a_mapped_creature_keeps_on_what_the_actors_inventory_byte_keeps() {
        let (_, world, guard) = bind_tagged(
            paragon_core::world::state::object::ObjectType::Creature,
            "guard",
            0,
            false,
        );
        let o = world.0.get(guard).unwrap();
        assert_eq!(o.state.get(paragon_core::animation::character::CUT_WORN), Some(&0x37));
    }

    /// `EC::Cutscene::Actor::Bind` (0x007E36B0): a mapping tag that resolves to an object neither creature nor placeable leaves
    /// the actor the null model (`BindObjectToActor` 0x007E30B0, 0x007E32F8) with no bind record, so `BindObject` is not
    /// called (0x007E39DD): the object is not the actor's, not frozen, and nothing is drawn; it is still taken (0x007E385D).
    #[test]
    fn actor_bind_0x007e36b0_a_resolved_waypoint_is_neither_drawn_nor_bound() {
        let (playing, _, mark) = bind_tagged(
            paragon_core::world::state::object::ObjectType::Waypoint,
            "mark",
            0,
            false,
        );
        assert_eq!(playing.actors[0].object, None);
        assert_eq!(playing.actors[0].entity, None);
        assert!(playing.froze.is_empty());
        assert_eq!(playing.henchmen.bound, [mark]);
    }

    /// `EC::Cutscene::Actor::GetAppearanceRecord` (0x007CE5A0): an actor mapped to an area's creature (+0x1C0 not -1) answers
    /// that creature's appearance record (the creature's +0x7B0, 0x007CE5BB), never one of a figure of its own, though its
    /// file names a model.
    #[test]
    fn get_appearance_record_0x007ce5a0_a_mapped_actor_answers_its_creatures_appearance() {
        let (answers, creature) = bound_appearances();
        let (tree, own, entity) = &answers[0];
        assert_eq!(*entity, Some(creature));
        assert_eq!(*tree, Some((FIXTURE_CREATURE_APPEARANCE, FIXTURE_CREATURE_GENDER)));
        assert_eq!(*own, None, "no figure of its own is made");
    }

    /// `EC::Cutscene::Actor::GetAppearanceRecord` (0x007CE5A0): an actor with no mapped creature (+0x1C0 is -1) that has a
    /// figure of its own (+0x1E0 set) answers its own record (the actor's +0x1F0, 0x007CE5CB): the figure drawn from its own
    /// model, not the area's creature.
    #[test]
    fn get_appearance_record_0x007ce5a0_an_unmapped_actor_answers_its_own_figures_appearance() {
        let (answers, creature) = bound_appearances();
        let (tree, own, entity) = &answers[1];
        assert!(entity.is_some_and(|e| e != creature));
        assert_eq!(own.as_deref(), Some(FIXTURE_OWN_MODEL));
        assert_ne!(*tree, Some((FIXTURE_CREATURE_APPEARANCE, FIXTURE_CREATURE_GENDER)));
    }

    /// `EC::Cutscene::Actor::GetAppearanceRecord` (0x007CE5A0): an actor with neither a mapped creature nor a figure of its
    /// own answers no record (0x007CE5D2), and `GetHeight` (0x007CE5E0) then gives [`DEFAULT_HEIGHT`].
    #[test]
    fn get_appearance_record_0x007ce5a0_an_actor_with_neither_answers_no_record() {
        let (answers, _) = bound_appearances();
        assert_eq!(answers[2], (None, None, None));
        assert_eq!(rules::get_height(Acted::default().height), DEFAULT_HEIGHT);
    }
}
