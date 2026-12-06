//! Cutscenes (issue #29), played as lib-agent-2 read the engine's player (DAOLib dev/CUTSCENES.md
//! and its reading of 2026-10-18, "A cutscene as the engine plays it"; the .cut is paragon-formats' cutscene reader,
//! the .stg its stage reader).
//!
//! A script's cutscene (LoadCutscene, `ConversationState::cutscene_mode`) plays in cutscene mode (5); a conversation
//! line's cut plays in dialogue mode (4), for the line shown (dialogue.rs). Both are the same player:
//!
//! - The player is core's (`cutscene_player::CutscenePlayer`): made, started, updated by the frame clock's seconds (the
//!   mode's, `Time<crate::frame::Frame>`, which the game's pause and the world's hold do not stop: 0x00692C60), skipped, and at its end
//!   where each bound object is left. Its clock (0x007E3D30, core's `clock::Clock`) shows the nearest of the cut's frames
//!   from the third update on; at the last frame a script's cut is over, a line's holds and runs on past it.
//! - The actors are bound in the player's list order after the henchmen and the crust actors were moved to its end, and stepped
//!   in that list sorted by what each depends on (core's `cutscene::bind_order` and `step_order`).
//! - An action is live within 1e-4 s of its interval, its local time t - start. Every action's start
//!   and stop in [prev, t] is stepped through in turn (0x007DD4C0): so an action that has stopped
//!   was last updated at its stop, and an instant one (a camera cut, a line) holds from its start
//!   until the next of its kind. Each actor carries its state from step to step (`Playing::step_to`, `step_times`,
//!   core's `cutscene::step::advance`): at each of those times its live actions run by category, in file order within it
//!   (0x007DA1E0), so what a stopped action last set stays, and one that adds to the place (AutoAdjustHeight) adds at each update.
//! - A curve is sampled at the cut's own time (0x007D2440) by DAOLib's cutscene::ValueAt through the
//!   shim (`daolib_sys::curve_value_at`, DAOLib #184; `playing::value_at`): no vertices its base, clamped before the first and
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
//!   held from its own update (`Frozen`) while it acts. An actor with none (or a tag not found)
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
//!   marker (47) first and only then to its end (0x00691D60, core's `CutsceneMode::skip`). Its mode is then left in the
//!   controller's switch (core's `World::finish_cutscene`): inside the leave each creature goes back to where it was bound
//!   and is released (ReleaseObjectFromScene 0x007F2800), one after another, and its end script (CutsceneEndScript) runs on no
//!   object with the world still held and the mode still 5 (0x006925E9; `finish`).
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
//!   makes again once the mode is neither (`AgeEffect` 0x007A0B10, core's `shimmer::show_or_hide`).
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

use crate::conversation::cutscene::actor_drives::{drive_cloth_physics, drive_gore, drive_links, drive_weapons};
use crate::conversation::cutscene::frame_update::{settle, skip, update};
use crate::conversation::cutscene::line_following::{follow_dialogue, hold_replies};
use crate::conversation::cutscene::loading::{load, prepare};
use crate::conversation::cutscene::picture::{
    drive_camera, drive_frame_effects, drive_render_state, set_fog_override, setup_subtitle, show_subtitle,
    subtitle_text,
};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::animation::clip_set::Sampling;
use paragon_core::conversation::cutscene as rules;
use paragon_core::conversation::cutscene::actions::ActionKind;
use paragon_core::conversation::cutscene::cutscene_player::CutscenePlayer;
use paragon_core::conversation::cutscene::step;
use paragon_formats::cutscene::Cutscene;

mod actor_drives;
mod binding;
pub(crate) mod frame_update;
pub(crate) mod line_following;
pub(crate) mod loading;
mod picture;
mod playing;
mod sounds;
mod stage;
#[cfg(test)]
mod tests_support;

pub(crate) use playing::value_at;

/// The field of view of a camera with no CameraFOV, in degrees (a conversation's camera's, 0x0068D74E).
const DEFAULT_FOV: f32 = 40.0;
/// The action types played here.
const ANIMATION: u8 = ActionKind::PlayAnimation as u8;
#[cfg(test)]
const POSITION: u8 = ActionKind::MoveSpline as u8;
#[cfg(test)]
const ORIENTATION: u8 = ActionKind::Rotate as u8;
/// ActionAnimateFace (vtable 0xB232E0, constructor 0x007DD1B0, update 0x007CE9A0): the face animation of a line on the
/// actor, "<Text strref>_m" (0x007DD298-0x007DD2BE), begun once at its start and run to its own end: its stop is set to
/// 1e10 (0x007DD35F). Its head move (field 5564, CutsceneActionSpeakLineFaHeadMove) is the face player's level, 0 or 1
/// (0x007CEA24..0x007CEA38; DAOLib 69d990e): the face never loops and seeks with the cut.
const ANIMATE_FACE: u8 = ActionKind::AnimateFace as u8;
/// ActionSpeakLine (constructor 0x007DC0D0, update 0x007CF840, destructor 0x007D9760): a voiced line on the actor.
const SPEAK_LINE: u8 = ActionKind::SpeakLine as u8;
const JUMP_TO_PLACE: u8 = ActionKind::JumpToPlace as u8;
const SKIP_MARKER: u8 = ActionKind::SkipMarker as u8;
const PLAY_MOVIE: u8 = ActionKind::PlayMovie as u8;
/// The ducking event a cut's movie plays as it starts: the string built at 0x007CE7D0 for `ForScript_PlaySound` (CALL 0x007CE7F3).
const ON_MOVIE_DUCKING: &str = "audio_categories/ducking/OnMovie";
/// ActionSound (`ACSP`, vtable 0x00B231F0; ctor 0x007DA670, update 0x007D3100, dtor 0x007D91A0): an FMOD event by its path.
const SOUND: u8 = ActionKind::Sound as u8;
/// ActionHeadtracking (`ACHT`, ctor 0x007DA820, update 0x007D0D00): the actor's look-at turned toward another actor.
#[cfg(test)]
const HEADTRACKING: u8 = ActionKind::Headtracking as u8;
/// ActionAutoAdjustHeight (constructor 0x007DD0D0, update 0x007D1280): each update while live its actor's place goes up by
/// the party leader's height less 1.75, read once at the cut's start, from wherever it stands then. So over a track, which
/// sets the place afresh each step, it is that lift once; with no track under it, it climbs each update, as the engine's does.
#[cfg(test)]
const AUTO_ADJUST_HEIGHT: u8 = ActionKind::AutoAdjustHeight as u8;
/// ActionChangeVisibility (update 0x007D44C0, Reset 0x007D44D0): every live update `Actor::SetVisible(visible)` (0x007D4220),
/// field 5680 (core's `visible`); nothing restores it until the action is reset or the cut let go.
const CHANGE_VISIBILITY: u8 = ActionKind::ChangeVisibility as u8;
// Read by their kind, with no number named here: ActionDrawWeapon (update 0x007D1210, Reset 0x007D1260): slot 3 (the main
// hand) and slot 4 (the off hand) each attached to its drawn node (WearR/WearL when sheathed) by the base item's column
// (table 6), every live update; fields 5730 and 5731. ActionShake (`ASHK`, constructor 0x007DA990, update 0x007D0ED0),
// ActionSnapToWalkmesh (update 0x007CCD50) and ActionSetFog (update 0x007CE6F0). LinkToActor (27, 0x007D3CF0) is
// `drive_links`; TogglePhysics (36, 0x007CFC90) is `drive_cloth_physics`. ActionLinkToActor (`ALNK`, update 0x007D3CF0,
// Unlink 0x007D1150, Reset 0x007D35F0): the actor's model on another actor's node.
/// ActionSetGore (update 0x007CFCA0): `drive_gore`.
const SET_GORE: u8 = ActionKind::SetGore as u8;
/// ActionOrientationFollowsCurve (update 0x007CFD60): the actor turned to the heading of the velocity its position track
/// (MoveSpline, 0x007D32F0) last stored, FromYawPitchRoll(ToAngle(v), 0, 0) kept as its base orientation in the stage
/// (SetOrientationInStage, storeBase 1; DAOLib dev/CUTSCENES.md, "The curve's slope").
#[cfg(test)]
const ORIENTATION_FOLLOWS_CURVE: u8 = ActionKind::OrientationFollowsCurve as u8;
/// An animation action `ApplyFollowerAniHack` took off its actor's list (0x004A62E0 at 0x007E35E6), kept in its place
/// so the others' indices stand: of no type played here.
const STRIPPED: u8 = u8::MAX;

/// An action's type as the app and the step go by it: the file's (`Kind::number`), or [`STRIPPED`] for an animation the
/// follower pose rule (`UpdateFollowerAniHack` 0x007D6140) took off its actor's list ([`Acted::stripped`], none for an actor not yet prepared).
fn kind_number(x: &paragon_formats::cutscene::Action, acted: Option<&Acted>, n: usize) -> u8 {
    if acted.is_some_and(|a| a.stripped.get(n).copied().unwrap_or(false)) {
        STRIPPED
    } else {
        x.kind.number()
    }
}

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
                    // What a bind does to the bodies, in the frame the creature is bound (`BindLookAt` 0x007F2460).
                    crate::scripting::performer::combat_moves::bound_to_cut,
                    drive_render_state,
                    prepare,
                    skip,
                    update,
                    drive_links,
                    drive_weapons,
                    drive_gore,
                    drive_cloth_physics,
                    hold_replies,
                    subtitle_text.pipe(show_subtitle),
                    set_fog_override,
                )
                    .chain()
                    // The cutscene mode's update follows `World_Update` (`GameModeController::Update` 0x00641F90 runs the
                    // mode's update at 0x00641FEA, after the world's frame): the cut takes the world's random streams
                    // after the pass has drawn from them.
                    .after(crate::frame::WorldPassSet)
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
                    settle.after(crate::scripting::world_pass::world_frame).before(load),
                    settle.after(crate::conversation::dialogue::DialogueSystems),
                ),
            )
            .add_systems(
                crate::scripting::world_pass::FrameSwitched,
                settle.after(crate::conversation::dialogue::DialogueEntry),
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
    /// A script's cut at its end, held until the controller's next update leaves the cutscene mode, whose leave tears it
    /// down and runs its end script (`GameModeCutscene::Leave` 0x00692450: [`crate::conversation::mode_host::ModeHost`]).
    pub(crate) finished: Option<Playing>,
    pub skip: bool,
}

/// A spoken line whose first run the step reached (`ActionSpeakLine::Update` 0x007CF840): its text, for the cutscene
/// mode's subtitle, and, where it asks for a voice, its bank and its speaker.
pub(crate) struct LineStart {
    text: Option<u32>,
    voice: Option<(String, u32, Option<u32>)>,
    actor: usize,
}

/// A conversation's line a cut plays for: the conversation's file and the line's index.
type LineKey = (String, u32);

/// A cut as played: core's player, the file it plays, and what draws and sounds its actors.
pub struct Playing {
    pub name: String,
    /// The player: its state, clock, skip markers, stage and bind records (core's `CutscenePlayer`).
    pub player: CutscenePlayer,
    cut: Cutscene,
    /// The actors' indices in the order they are bound and the order they are stepped (core's `bind_order`, `step_order`).
    bind_order: Vec<usize>,
    step_order: Vec<usize>,
    /// The cut's stage file (CutsceneStageResRef's .stg): the places and cameras its JumpToPlace
    /// and JumpToCamera actions name.
    stage_file: Option<paragon_formats::stage::Stage>,
    /// The line it plays for; None for a script's cutscene.
    line: Option<LineKey>,
    /// A line cut's finish told to the conversation, once (`Dialogue::cut_finished`).
    continued: bool,
    actors: Vec<Acted>,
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
    frame_effects: Vec<paragon_core::rendering::frame_effects::cut_actions::CutEffect>,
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
    fog: Option<paragon_formats::cutscene::Fog>,
    /// The SetFog action (actor, action) whose fog that is, as the step keeps it.
    fog_action: Option<(usize, usize)>,
    /// The cut as the step reads it ([`plain_actors`]); none until the first step and after its actions are changed.
    plain: Option<Vec<step::Actor>>,
    /// The movies (APBM) and spoken lines (ASLN) started, by actor and action, and those started since the
    /// host took them: a movie's request, a line's voice bank and string reference.
    started: std::collections::HashSet<(usize, usize)>,
    movie_requests: Vec<crate::ui::video::Request>,
    /// What the movie actions' Stop (`ActionPlayMovie::Stop` 0x007CE880, [`paragon_core::conversation::cutscene::actions::action_play_movie_stop`]) asked of the
    /// sounds since the host looked, one for each Stop run: with any here the host stops its movie player and hands them on.
    movie_stops: Vec<paragon_core::gui::sound::SoundRequest>,
    /// The engine's own sound events the actions played since the host looked (the movie's OnMovie ducking, 0x007CE7F3).
    engine_sounds: Vec<&'static str>,
    /// The spoken lines started since the host took them.
    line_starts: Vec<LineStart>,
    /// A line cut of a line with no voice in game: its spoken lines are not heard (the line's NoVOIngame; each action's own, read in 0x007DC0D0 at 0x007DC2A7,
    /// is `Action::no_vo_in_game`, honoured when the voice is asked for).
    no_voice: bool,
    /// The line (a string reference) whose voice was found and started last, and that voice seen sounding (its `Speaking`
    /// entity, spawned the frame after the request): its end clears the line's subtitle.
    voiced: Option<u32>,
    voice_heard: bool,
    /// The sound actions (ACSP) started since the host took them: the event's path and its actor's index, whose sound
    /// emitter the instance is attached to.
    sound_requests: Vec<(String, usize)>,
    /// The face actions (actor, action) whose first run fell in this frame's runs and that have not yet begun
    /// (`ActionAnimateFace::Update` 0x007CE9A0's first-run window); the drive begins the latest of each actor.
    face_requests: Vec<(usize, usize)>,
    /// The party leader's height less 1.75 (slot 0x1B0 with 0, read at 0x007DD14B), for AutoAdjustHeight; 0 with no leader.
    auto_lift: Option<f32>,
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
    /// bind names them ([`paragon_core::conversation::cutscene::follower_ani_hack::PoseTimer`]) and the cut's tree has them.
    entering: Option<Clip>,
    transition: Option<Clip>,
    /// Its creature's participant record as its bind found it (`UpdatePoseTransition` 0x007CE490 reads it before it writes it),
    /// for a follower `ApplyFollowerAniHack` strips once its tree is known ([`prepare`]): the bind is made again from it.
    record_found: Option<paragon_core::conversation::cutscene::follower_ani_hack::PoseRecord>,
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
    /// The animation actions `ApplyFollowerAniHack` took off its list (0x004A62E0 at 0x007E35E6), by the action's place:
    /// kept in the cut so the others' places stand, of [`STRIPPED`]'s type to the step ([`kind_number`]).
    stripped: Vec<bool>,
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

/// A cut's head tracking live for an actor (ACHT; DAOLib dev/CUTSCENES.md, "ActionHeadtracking"): its start and the look-at
/// multiplier it sets on its first frame (5621). Its realign flags (5628, 5629) change only the look-at's offset (+0x110,
/// 0x007D0850), taken as no turn (lookat.rs).
#[derive(Clone, Copy, Debug)]
pub struct Headtrack {
    pub start: f32,
    pub speed: f32,
}

#[cfg(test)]
mod tests {
    use crate::conversation::cutscene::tests_support::{
        action_of, base, blank_action, blank_actor, blank_animation, blank_cut, blank_kind, curve, fog_cut,
        jump_to_camera, jump_to_place, look_at, orientation_keys, position_keys, snap_to_walkmesh, vertex,
        wielded_world,
    };
    use crate::vector::ToCore;
    use crate::vector::ToGlam;
    use paragon_formats::cutscene::{
        Action, Actor, Curve, Fog, Headtracking, Kind, LinkToActor, PlayAnimation, Shake, SpeakLine,
    };
    use paragon_formats::plot::LocalisedString;
    use paragon_formats::stage::{Camera, Place, Stage};

    use super::*;
    use paragon_core::math::Quat as CoreQuat;

    /// The ids of the systems of `Update` in the order the schedule runs them, the schedule built with no cycle.
    fn update_order(app: &mut App) -> Vec<std::any::TypeId> {
        app.world_mut().schedule_scope(Update, |world, schedule| {
            if let Err(error) = schedule.initialize(world) {
                panic!("the schedule must build with no cycle: {error}");
            }
            schedule
                .systems()
                .expect("initialized")
                .map(|(_, system)| system.system_type())
                .collect()
        })
    }

    fn id_of<M, F: IntoSystem<(), (), M>>(f: F) -> std::any::TypeId {
        use bevy::ecs::system::System as _;
        IntoSystem::into_system(f).system_type()
    }

    /// The cutscene mode's update follows `World_Update` (`GameModeController::Update` 0x00641F90 runs the mode's update at
    /// 0x00641FEA, after the world's frame): when a frame runs, the cut's enter (`load`), its line binds
    /// (`follow_dialogue`) and its update shall come after the world pass; and a creature a cut binds shall be stopped in
    /// the frame it is bound, before the cut's first update (`bound_to_cut`, as `BindLookAt` 0x007F2460 stops it inside
    /// the bind), its sounds stopped in that frame too (`StopAllSounds` 0x0069E590).
    #[test]
    fn a_cut_binds_its_actors_in_the_frame_it_starts_after_the_world_pass() {
        use crate::scripting::performer::combat_moves::bound_to_cut;
        let mut app = App::new();
        app.add_plugins((
            bevy::time::TimePlugin,
            crate::frame::FrameOrderPlugin,
            crate::audio::creature_sound::CreatureSoundPlugin,
            crate::conversation::dialogue::DialoguePlugin,
            CutscenePlugin,
        ))
        .add_systems(
            Update,
            crate::scripting::world_pass::world_frame.in_set(crate::frame::WorldPassSet),
        );
        let order = update_order(&mut app);
        let at = |id: std::any::TypeId| order.iter().position(|t| *t == id).expect("registered");
        let (frame, load, follow, bound, cut_update) = (
            at(id_of(crate::scripting::world_pass::world_frame)),
            at(id_of(loading::load)),
            at(id_of(follow_dialogue)),
            at(id_of(bound_to_cut)),
            at(id_of(frame_update::update)),
        );
        assert!(
            frame < load && load < follow,
            "the enter and the line binds after the world pass"
        );
        assert!(
            follow < bound && bound < cut_update,
            "the bound stopped in the frame, before the cut's update"
        );
        assert!(
            bound < at(id_of(crate::audio::creature_sound::stop_all_sounds)),
            "their sounds stopped in the frame"
        );
    }

    /// Fixture: a shake with every field 0 and clear.
    fn blank_shake() -> Shake {
        Shake {
            kind: 0,
            seed: 0,
            frequency: 0.0,
            noise: 0,
            correlated: false,
            roughness: 0.0,
            ramp_in: 0.0,
            ramp_out: 0.0,
        }
    }

    /// Fixture: a fog with every field 0 and clear.
    fn blank_fog() -> Fog {
        Fog {
            enabled: false,
            color: [0.0; 3],
            intensity: 0.0,
            cap: 0.0,
            zenith: 0.0,
        }
    }

    /// Fixture: a spoken line of no text, bank or face set, its face's level 0, its voice not turned off.
    fn blank_line() -> SpeakLine {
        SpeakLine {
            text: None,
            lipsync: String::new(),
            vo_bank: String::new(),
            face_level: 0,
            no_vo_in_game: false,
        }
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

    /// `step::jump_to_place_pose` over the shim's stage file and the app's vectors, for the tests of a jump with a file.
    fn jump_to_place_pose(
        file: Option<&Stage>,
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
        let place = |tag: &str, position: [f32; 3]| Place {
            tag: tag.into(),
            position,
            orientation: [0.0, 0.0, 0.0, 1.0],
            default_camera: String::new(),
        };
        let file = Stage {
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
    fn a_stage_camera_jump_that_has_stopped_leaves_the_camera_to_its_tracks() {
        // bhm400_irving line 191: a JumpToCamera for the first second, then the camera actor's own
        // tracks (here the base, the origin) for the rest of the line, as the game shows it.
        let camera = Camera {
            tag: "cam".into(),
            position: [5.0, 0.0, 0.0],
            orientation: [0.0, 0.0, 0.0, 1.0],
            fov: 45.0,
            looking_from: String::new(),
            looking_at_primary: String::new(),
            looking_at_secondary: String::new(),
            looking_at_type: 0,
        };
        let action = |kind: Kind, start: f32, stop: f32| Action {
            start,
            stop,
            ..blank_action(kind)
        };
        let actor = Actor {
            id: 1,
            actions: vec![
                action(blank_kind(POSITION), 0.0, 9999.0),
                action(jump_to_camera("cam"), 0.0, 1.0),
            ],
            ..blank_actor()
        };
        let cut = Cutscene {
            actors: vec![actor],
            ..blank_cut()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.stage_file = Some(Stage {
            places: vec![],
            cameras: vec![camera],
        });
        playing.run_to(0.5);
        assert_eq!(playing.actors[0].position.glam(), Some(Vec3::new(5.0, 0.0, 0.0)));
        playing.run_to(2.0);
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
        let actor = Actor {
            id: 1,
            actions: vec![Action {
                start: SOUND_START,
                stop: SOUND_STOP,
                ..blank_action(Kind::Sound {
                    event: "fx/door".into(),
                })
            }],
            ..blank_actor()
        };
        let cut = Cutscene {
            actors: vec![actor],
            ..blank_cut()
        };
        let mut playing = Playing::new("t".into(), cut.clone(), (Vec3::ZERO, Quat::IDENTITY), None);
        playing.start_actions(true, SOUND_START + LATE, SOUND_START + LATE);
        assert_eq!(playing.sound_requests, [("fx/door".to_string(), 0)]);
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.start_actions(true, SOUND_START, SOUND_START);
        assert_eq!(playing.sound_requests, [("fx/door".to_string(), 0)]);
    }

    /// `ActionSound::ActionSound` (0x007DA670): an action whose event path (field 5670) is empty builds no instance (the
    /// `JZ 0x007DA7D4` past `CMP [ESI+0x40], 0`), so its start sounds nothing.
    #[test]
    fn action_sound_0x007da670_with_an_empty_path_plays_nothing() {
        /// Fixture: the sound action's start and stop.
        const SOUND_START: f32 = 1.0;
        const SOUND_STOP: f32 = 10.0;
        let actor = Actor {
            id: 1,
            actions: vec![Action {
                start: SOUND_START,
                stop: SOUND_STOP,
                ..action_of(SOUND)
            }],
            ..blank_actor()
        };
        let cut = Cutscene {
            actors: vec![actor],
            ..blank_cut()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.start_actions(true, SOUND_START, SOUND_START);
        assert!(playing.sound_requests.is_empty());
    }

    /// `ActionSound::ActionSound` (0x007DA670): the instance is attached to its own actor's emitter (`AttachInstance` on the
    /// actor's +0x3F0 at 0x007DA7C1): a sound action of the second actor names that actor, not the first.
    #[test]
    fn action_sound_0x007da670_attaches_to_its_own_actors_emitter() {
        /// Fixture: the sound action's start and stop.
        const SOUND_START: f32 = 1.0;
        const SOUND_STOP: f32 = 10.0;
        let first = Actor { id: 1, ..blank_actor() };
        let second = Actor {
            id: 2,
            actions: vec![Action {
                start: SOUND_START,
                stop: SOUND_STOP,
                ..blank_action(Kind::Sound {
                    event: "fx/bell".into(),
                })
            }],
            ..blank_actor()
        };
        let cut = Cutscene {
            actors: vec![first, second],
            ..blank_cut()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.start_actions(true, SOUND_START, SOUND_START);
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
        let actor = Actor {
            id: 1,
            actions: vec![Action {
                start: MOVIE_START,
                stop: MOVIE_STOP,
                ..blank_action(Kind::PlayMovie {
                    movie: "cin_test".into(),
                })
            }],
            ..blank_actor()
        };
        let cut = Cutscene {
            actors: vec![actor],
            ..blank_cut()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.start_actions(true, BEFORE, MIDDLE);
        assert_eq!(playing.movie_requests.len(), 1);
        assert_eq!(playing.movie_requests[0].name, "cin_test.bik");
        assert_eq!(playing.engine_sounds, [ON_MOVIE_DUCKING]);
        assert!(playing.movie_stops.is_empty());
        playing.start_actions(true, MIDDLE, AFTER);
        assert_eq!(playing.movie_stops.len(), 1, "stopped at its length");
        assert_eq!(playing.movie_requests.len(), 1, "not started again");
    }

    #[test]
    fn a_stage_place_jump_that_has_stopped_leaves_the_actor_to_its_tracks() {
        // 122059's Irving: a JumpToPlace until 3.15 s, then his MoveSpline walks him (here the
        // track's base, the origin; the place the stage file's `irving1`, as `ActionJumpToPlace::Update` 0x007DC720 finds it).
        let action = |kind: Kind, start: f32, stop: f32| Action {
            start,
            stop,
            ..blank_action(kind)
        };
        let actor = Actor {
            id: 1,
            actions: vec![
                action(blank_kind(POSITION), 0.0, 9999.0),
                action(jump_to_place("irving1"), 0.0, 1.0),
            ],
            final_position: [5.0, 0.0, 0.0],
            ..blank_actor()
        };
        let cut = Cutscene {
            actors: vec![actor],
            ..blank_cut()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        /// Fixture: the stage place `irving1`'s position.
        const IRVING_PLACE: [f32; 3] = [5.0, 0.0, 0.0];
        playing.stage_file = Some(Stage {
            places: vec![Place {
                tag: "irving1".into(),
                position: IRVING_PLACE,
                orientation: [0.0, 0.0, 0.0, 1.0],
                default_camera: String::new(),
            }],
            cameras: vec![],
        });
        playing.run_to(0.5);
        assert_eq!(playing.actors[0].position.glam(), Some(Vec3::new(5.0, 0.0, 0.0)));
        playing.run_to(2.0);
        assert_eq!(playing.actors[0].position.glam(), Some(Vec3::ZERO));
    }

    /// `Curve::ValueAt` 0x007D2440 (0x007D2463..0x007D246F): a curve with no vertices is its base at every time.
    #[test]
    fn value_at_0x007d2440_a_curve_without_vertices_is_its_base() {
        let empty = curve(7.0, Vec::new());
        assert_eq!(value_at(&empty, -5.0), 7.0);
        assert_eq!(value_at(&empty, 0.0), 7.0);
        assert_eq!(value_at(&empty, 100.0), 7.0);
    }

    /// 0x007D2488..0x007D2497: at or before the first vertex's time, the first vertex's value (not the base).
    #[test]
    fn value_at_0x007d2440_at_or_before_the_first_vertex_is_its_value() {
        let c = curve(7.0, vec![vertex(1.0, 10.0, 1), vertex(3.0, 30.0, 1)]);
        assert_eq!(value_at(&c, 1.0), 10.0);
        assert_eq!(value_at(&c, 0.0), 10.0);
        assert_eq!(value_at(&c, -100.0), 10.0);
    }

    /// 0x007D24C4..0x007D24DE: at or after the last vertex's time, the last vertex's value.
    #[test]
    fn value_at_0x007d2440_at_or_after_the_last_vertex_is_its_value() {
        let c = curve(7.0, vec![vertex(1.0, 10.0, 1), vertex(3.0, 30.0, 1)]);
        assert_eq!(value_at(&c, 3.0), 30.0);
        assert_eq!(value_at(&c, 9.0), 30.0);
    }

    /// 0x007D2514..0x007D256F: strictly within 1e-4 of an inner vertex (the double at 0x00B10B98), that vertex's own value,
    /// on either side and whatever the transition into it; further off, the segment's transition.
    #[test]
    fn value_at_0x007d2440_within_a_ten_thousandth_of_a_vertex_is_its_value() {
        let linear = curve(
            0.0,
            vec![vertex(0.0, 0.0, 1), vertex(2.0, 100.0, 1), vertex(4.0, 0.0, 1)],
        );
        assert_eq!(value_at(&linear, 1.99995), 100.0);
        assert_eq!(value_at(&linear, 2.00005), 100.0);
        let off = value_at(&linear, 1.9998);
        assert_ne!(off, 100.0);
        assert!((off - 99.99).abs() < 1e-2);
        // A step into the vertex holds its start value up to the band, then the vertex's own.
        let step = curve(
            0.0,
            vec![vertex(0.0, 0.0, 2), vertex(2.0, 100.0, 1), vertex(4.0, 0.0, 1)],
        );
        assert_eq!(value_at(&step, 1.99995), 100.0);
        assert_eq!(value_at(&step, 1.9998), 0.0);
    }

    /// 0x007D2551..0x007D25BE: the segment runs from the vertex before the first one later than the time, and its
    /// transition is the one stored on that start vertex; the end vertex's own type does not enter.
    #[test]
    fn value_at_0x007d2440_the_segments_start_vertex_gives_its_transition() {
        let c = curve(
            0.0,
            vec![vertex(0.0, 0.0, 1), vertex(2.0, 10.0, 2), vertex(4.0, 50.0, 1)],
        );
        assert_eq!(value_at(&c, 1.0), 5.0);
        assert_eq!(value_at(&c, 3.0), 10.0);
        let stepped = curve(0.0, vec![vertex(0.0, 0.0, 2), vertex(2.0, 10.0, 1)]);
        assert_eq!(value_at(&stepped, 1.0), 0.0);
    }

    /// 0x007D25EE..0x007D2646: transition 1 is v0 + ((t - t0) / (t1 - t0)) (v1 - v0).
    #[test]
    fn value_at_0x007d2440_transition_1_is_linear() {
        let c = curve(7.0, vec![vertex(1.0, 10.0, 1), vertex(3.0, 30.0, 1)]);
        assert_eq!(value_at(&c, 2.0), 20.0);
        assert_eq!(value_at(&c, 1.5), 15.0);
        let down = curve(0.0, vec![vertex(0.0, 8.0, 1), vertex(4.0, 0.0, 1)]);
        assert_eq!(value_at(&down, 1.0), 6.0);
    }

    /// 0x007D25DD..0x007D25E0: transition 2 holds the segment's start value until the next vertex.
    #[test]
    fn value_at_0x007d2440_transition_2_is_a_step() {
        let c = curve(7.0, vec![vertex(1.0, 10.0, 2), vertex(3.0, 30.0, 1)]);
        assert_eq!(value_at(&c, 1.5), 10.0);
        assert_eq!(value_at(&c, 2.9), 10.0);
    }

    /// 0x007D2653..0x007D2745: transition 0 is `Bezier::ValueAt` (0x007CCEF0) through the start vertex, its two absolute
    /// controls and the end vertex; a Bezier whose controls lie on the straight line is the straight line.
    #[test]
    fn value_at_0x007d2440_transition_0_is_the_bezier_through_its_controls() {
        let mut start = vertex(0.0, 0.0, 0);
        start.control1 = [1.0, 10.0];
        start.control2 = [2.0, 20.0];
        let line = curve(0.0, vec![start, vertex(3.0, 30.0, 1)]);
        assert!((value_at(&line, 1.5) - 15.0).abs() < 1e-2);
        // On a later segment the controls are read from that segment's start vertex: even control times give s = 0.5 at
        // the segment's middle, values 0, 0, 0, 1 give s³.
        let mut second = vertex(1.0, 0.0, 0);
        second.control1 = [4.0 / 3.0, 0.0];
        second.control2 = [5.0 / 3.0, 0.0];
        let later = curve(0.0, vec![vertex(0.0, 0.0, 1), second, vertex(2.0, 1.0, 1)]);
        assert!((value_at(&later, 1.5) - 0.125).abs() < 1e-3);
    }

    /// 0x007D25D7: any other transition type falls to the base (0x007D246F); the clamps at the ends still give the vertices.
    #[test]
    fn value_at_0x007d2440_another_transition_is_the_base() {
        let odd = curve(-1.0, vec![vertex(0.0, 0.0, 9), vertex(1.0, 1.0, 1)]);
        assert_eq!(value_at(&odd, 0.5), -1.0);
        assert_eq!(value_at(&odd, 0.0), 0.0);
        assert_eq!(value_at(&odd, 1.0), 1.0);
    }

    /// A Bezier segment (transition 0) from `(t0, values[0])` to `(t3, values[3])` with absolute controls at the given
    /// times and the middle values.
    fn bezier_segment(times: [f32; 4], values: [f32; 4]) -> Curve {
        let mut start = vertex(times[0], values[0], 0);
        start.control1 = [times[1], values[1]];
        start.control2 = [times[2], values[2]];
        curve(0.0, vec![start, vertex(times[3], values[3], 1)])
    }

    /// Bezier::ValueAt (0x007CCEF0): s is what SolveParameter (0x007CCDF0) finds for the time, not the time itself.
    #[test]
    fn a_bezier_is_valued_at_the_parameter_its_time_curve_reaches() {
        // Time curve s³ (controls at 0, 0): the time 0.125 is reached at s = 0.5; values 0, 1/3, 2/3, 1 give s itself.
        let curve = bezier_segment([0.0, 0.0, 0.0, 1.0], [0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0]);
        assert!((value_at(&curve, 0.125) - 0.5).abs() < 1e-3);
        assert!((value_at(&curve, 0.125) - 0.125).abs() > 0.1);
    }

    /// Bezier::ValueAt (0x007CCEF0): u³V0 + 3u²sV1 + 3us²V2 + s³V3, the values taken in vertex, control 1, control 2, end order.
    #[test]
    fn a_bezier_value_is_the_bernstein_sum_of_its_four_values() {
        let even = [0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0];
        let curve = bezier_segment(even, [1.0, 2.0, 4.0, 8.0]);
        // s = 0.5: 0.125 + 0.375·2 + 0.375·4 + 0.125·8.
        assert!((value_at(&curve, 0.5) - 3.375).abs() < 1e-3);
        // s = 0.25: 0.421875 + 0.84375 + 0.5625 + 0.125.
        assert!((value_at(&curve, 0.25) - 1.953125).abs() < 1e-3);
        // Reversed values weigh the other way.
        let reversed = bezier_segment(even, [8.0, 4.0, 2.0, 1.0]);
        assert!((value_at(&reversed, 0.25) - 5.359375).abs() < 1e-3);
        // Controls are absolute: the same segment moved to [2, 3] gives the same values at the same local times.
        let moved = bezier_segment(even.map(|t| t + 2.0), [1.0, 2.0, 4.0, 8.0]);
        assert!((value_at(&moved, 2.25) - 1.953125).abs() < 1e-3);
    }

    /// Bezier::ValueAt (0x007CCEF0): s = 0 is the start vertex's value, s = 1 the end's.
    #[test]
    fn a_bezier_runs_from_its_start_value_to_its_end_value() {
        let curve = bezier_segment([0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0], [1.0, 2.0, 4.0, 8.0]);
        assert!((value_at(&curve, 0.0002) - 1.0).abs() < 1e-2);
        assert!((value_at(&curve, 0.9998) - 8.0).abs() < 1e-2);
    }

    /// Bezier::ValueAt (0x007CCEF0): only the values enter the sum; the control times move only s.
    #[test]
    fn a_bezier_control_time_moves_only_the_parameter() {
        // With the time curve s³ fixed, s = 0.5 at time 0.125 whatever the values: values 0, 0, 0, 1 give s³.
        let cubic = bezier_segment([0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0]);
        assert!((value_at(&cubic, 0.125) - 0.125).abs() < 1e-3);
        // The same values with even control times are valued at s = t: 0.5³.
        let even = bezier_segment([0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0], [0.0, 0.0, 0.0, 1.0]);
        assert!((value_at(&even, 0.5) - 0.125).abs() < 1e-3);
    }

    /// ChangeVisibility (0x007D44C0): the latest begun action's value stands, after its stop too.
    #[test]
    fn an_actor_is_as_visible_as_its_latest_change() {
        let change = |start: f32, stop: f32, visible: bool| Action {
            start,
            stop,
            ..blank_action(Kind::ChangeVisibility { visible })
        };
        let cut = Cutscene {
            run_time: 10.0,
            actors: vec![Actor {
                actions: vec![change(1.0, 2.0, false), change(5.0, 6.0, true)],
                ..blank_actor()
            }],
            ..blank_cut()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        for (t, hidden) in [(0.5, false), (1.5, true), (4.0, true), (5.5, false), (9.0, false)] {
            playing.run_to(t);
            assert_eq!(playing.actors[0].hidden, hidden, "at {t}");
        }
    }

    /// `CutscenePlayer::Update` (0x007E3D30, state 0 at 0x007E3DDF, `MoveCrustActorsToEnd` 0x007D80A0): an actor that is a
    /// crust of another (field 5640 read, not -1) is bound after the others, whatever its place in the file.
    #[test]
    fn a_crust_actor_is_bound_after_the_others() {
        let actor = |id: u32, crust_target: Option<u32>| Actor {
            id,
            crust_target,
            ..blank_actor()
        };
        let cut = Cutscene {
            run_time: 1.0,
            actors: vec![actor(1, None), actor(2, Some(3)), actor(3, None)],
            ..blank_cut()
        };
        let playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        assert_eq!(playing.bind_order, [0, 2, 1]);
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
        let actor = Actor {
            id: FIXTURE_ID,
            actions: vec![Action {
                start: FIXTURE_START,
                stop: FIXTURE_STOP,
                ..blank_action(Kind::Headtracking(Headtracking {
                    realign_start: true,
                    ..look_at(0)
                }))
            }],
            ..blank_actor()
        };
        let cut = Cutscene {
            run_time: FIXTURE_STOP,
            actors: vec![actor],
            ..blank_cut()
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
        let tracking = Action {
            start: 0.5,
            stop: 3.0,
            ..blank_action(Kind::Headtracking(Headtracking {
                speed: 2.0,
                ..look_at(target)
            }))
        };
        let cut = Cutscene {
            run_time: 3.0,
            fps: 4,
            actors: vec![
                Actor {
                    id: 7,
                    actions: vec![tracking],
                    ..blank_actor()
                },
                Actor { id: 8, ..blank_actor() },
            ],
            ..blank_cut()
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
        playing.stepped = 1.0;
        let tracks = playing.headtracks();
        assert_eq!(tracks.len(), 1);
        assert_eq!((tracks[0].0, tracks[0].2), (a, Some(b)));
        for none in [7, 99, -1] {
            let (mut playing, a, _) = head_tracking_cut(none);
            playing.stepped = 1.0;
            let tracks = playing.headtracks();
            assert_eq!((tracks[0].0, tracks[0].2), (a, None), "{none}");
        }
    }

    /// 0x007D0D48-0x007D0D56: the look-at's turn-speed multiplier is the action's speed (+0x2C), read from it.
    #[test]
    fn action_headtracking_0x007d0d00_sets_the_actions_speed() {
        let (mut playing, _, _) = head_tracking_cut(8);
        playing.stepped = 1.0;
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
        let track = Action {
            stop: 20.0,
            curves: vec![base(1.0), Curve::default(), Curve::default()],
            ..action_of(POSITION)
        };
        // Keys: (time, x, y, z). A turn of 90 degrees about z ends the first clip: (0, 0, sin 45, cos 45).
        let walk = |start: f32, stop: f32, extend: bool, ori: Vec<f32>| Action {
            start,
            stop,
            category: 20,
            ..blank_action(Kind::PlayAnimation(PlayAnimation {
                play_gad: true,
                extend_gad: extend,
                apply_future_gads: extend,
                gad_positions: position_keys(&[0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 4.0, 0.0]),
                gad_orientations: orientation_keys(&ori),
                ..blank_animation()
            }))
        };
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let turn = vec![0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 0.0, 0.0, s, s];
        let cut = Cutscene {
            run_time: 20.0,
            actors: vec![Actor {
                actions: vec![
                    track,
                    Action {
                        stop: 20.0,
                        ..action_of(ORIENTATION)
                    },
                    walk(1.0, 3.0, true, turn),
                    walk(5.0, 7.0, false, Vec::new()),
                ],
                origin_orientation: [0.0, 0.0, 0.0, 1.0],
                ..blank_actor()
            }],
            ..blank_cut()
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
        let clip = |start: f32, stop: f32, play_gad: bool| Action {
            start,
            stop,
            category: CLIP_CATEGORY,
            ..blank_action(Kind::PlayAnimation(PlayAnimation {
                play_gad,
                gad_positions: position_keys(&KEYS),
                ..blank_animation()
            }))
        };
        // A track that sets the place afresh at each step, before the clips.
        let track = Action {
            stop: RUN_TIME,
            curves: vec![base(TRACK_X), Curve::default(), Curve::default()],
            ..action_of(POSITION)
        };
        let place = |clips: Vec<Action>| {
            let mut actions = vec![track.clone()];
            actions.extend(clips);
            let cut = Cutscene {
                run_time: RUN_TIME,
                actors: vec![Actor {
                    actions,
                    origin_orientation: IDENTITY,
                    ..blank_actor()
                }],
                ..blank_cut()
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
        let track = Action {
            stop: 20.0,
            curves: vec![base(90.0), Curve::default(), Curve::default()],
            ..action_of(ORIENTATION)
        };
        let clip = |extend: bool, blend: bool, weight: f32| Action {
            start: 0.0,
            stop: 2.0,
            category: 20,
            curves: vec![base(weight)],
            ..blank_action(Kind::PlayAnimation(PlayAnimation {
                play_gad: true,
                extend_gad: extend,
                blend_gad: blend,
                gad_orientations: orientation_keys(&[0.0, s, 0.0, 0.0, s, 10.0, s, 0.0, 0.0, s]),
                ..blank_animation()
            }))
        };
        let facing = |action: Action, at: f32| {
            let cut = Cutscene {
                run_time: 20.0,
                actors: vec![Actor {
                    actions: vec![track.clone(), action],
                    origin_orientation: [0.0, 0.0, 0.0, 1.0],
                    ..blank_actor()
                }],
                ..blank_cut()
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
        let track = Action {
            stop: 20.0,
            ..action_of(POSITION)
        };
        let blend = |position: [f32; 3], weight: f32, extend: bool| Action {
            start: 0.0,
            stop: 2.0,
            category: 20,
            curves: vec![base(weight)],
            ..blank_action(Kind::PlayAnimation(PlayAnimation {
                play_gad: true,
                blend_gad: true,
                extend_gad: extend,
                gad_positions: position_keys(&[
                    0.0,
                    position[0],
                    position[1],
                    position[2],
                    10.0,
                    position[0],
                    position[1],
                    position[2],
                ]),
                ..blank_animation()
            }))
        };
        let place = |actions: Vec<Action>, at: f32| {
            let cut = Cutscene {
                run_time: 20.0,
                actors: vec![Actor {
                    actions: std::iter::once(track.clone()).chain(actions).collect(),
                    origin_orientation: [0.0, 0.0, 0.0, 1.0],
                    ..blank_actor()
                }],
                ..blank_cut()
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
        let clip = |start: f32, stop: f32, future: bool, positions: Vec<f32>, orientations: Vec<f32>| Action {
            start,
            stop,
            category: 20,
            ..blank_action(Kind::PlayAnimation(PlayAnimation {
                play_gad: true,
                extend_gad: true,
                apply_future_gads: future,
                gad_positions: position_keys(&positions),
                gad_orientations: orientation_keys(&orientations),
                ..blank_animation()
            }))
        };
        let place = |future: bool| {
            let cut = Cutscene {
                run_time: 30.0,
                actors: vec![Actor {
                    actions: vec![
                        Action {
                            stop: 100.0,
                            ..action_of(POSITION)
                        },
                        Action {
                            stop: 100.0,
                            ..action_of(ORIENTATION)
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
                    ..blank_actor()
                }],
                ..blank_cut()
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
        let track = Action {
            stop: 100.0,
            ..action_of(POSITION)
        };
        // The turn clip: no travel, a -90 degree turn at its end.
        let turn = Action {
            start: 1.0,
            stop: 3.0,
            category: 20,
            ..blank_action(Kind::PlayAnimation(PlayAnimation {
                play_gad: true,
                extend_gad: true,
                apply_future_gads: true,
                gad_orientations: orientation_keys(&[0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 0.0, 0.0, -s, s]),
                ..blank_animation()
            }))
        };
        // Keys (time, x, y, z): a walk to (5, 3, 0) at 2.25 s, then (78.7, -30, -2.2) from 2.28 s, sinking to -3 by 3.2 s.
        let keys = vec![
            0.0, 0.0, 0.0, 0.0, 2.25, 5.0, 3.0, 0.0, 2.28, 78.7, -30.0, -2.19, 3.2, 78.7, -30.0, -3.0, 6.0, 78.7,
            -30.0, -3.0,
        ];
        let blend = Action {
            start: 10.0,
            stop: 16.0,
            category: 20,
            curves: vec![base(100.0)],
            ..blank_action(Kind::PlayAnimation(PlayAnimation {
                play_gad: true,
                blend_gad: true,
                extend_gad: true,
                gad_positions: position_keys(&keys),
                ..blank_animation()
            }))
        };
        let cut = Cutscene {
            run_time: 30.0,
            actors: vec![Actor {
                actions: vec![track, turn, blend],
                origin_orientation: [0.0, 0.0, 0.0, 1.0],
                ..blank_actor()
            }],
            ..blank_cut()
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
        let shake = |category: u8| Action {
            stop: 10.0,
            category,
            curves: vec![base(1.0), base(1.0), base(1.0)],
            ..blank_action(Kind::Shake(Shake {
                kind: 1,
                seed: 1,
                frequency: 10.0,
                ..blank_shake()
            }))
        };
        let cut = |actions: Vec<Action>| Cutscene {
            run_time: 10.0,
            actors: vec![Actor {
                id: 5,
                actions: [
                    Action {
                        stop: 10.0,
                        ..blank_action(Kind::MakeActiveCamera { camera: Some(5) })
                    },
                    Action {
                        stop: 10.0,
                        ..action_of(ORIENTATION)
                    },
                ]
                .into_iter()
                .chain(actions)
                .collect(),
                origin_orientation: [0.0, 0.0, 0.0, 1.0],
                ..blank_actor()
            }],
            ..blank_cut()
        };
        let start = |actions: Vec<Action>| {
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
        let noise = |kind: u8| Shake {
            kind,
            seed: 7,
            frequency: 10.0,
            ..blank_shake()
        };
        let action = Action {
            start: 0.0,
            stop: 1.0,
            curves: vec![base(1.0), base(0.0), base(0.5)],
            ..blank_action(Kind::Shake(noise(2)))
        };
        let table =
            crate::conversation::shake::tables(&action, &mut paragon_core::random::Randoms::default()).swap_remove(0);
        let stage = (Vec3::ZERO, Quat::from_rotation_z(std::f32::consts::FRAC_PI_2));
        let track = |kind_type: u8, x: f32| Action {
            stop: 10.0,
            curves: vec![base(x), base(0.0), base(0.0)],
            ..action_of(kind_type)
        };
        let run = |shake: Action, at: f32| {
            let cut = Cutscene {
                run_time: 10.0,
                actors: vec![Actor {
                    actions: vec![track(POSITION, 10.0), track(ORIENTATION, 0.0), shake],
                    origin_orientation: [0.0, 0.0, 0.0, 1.0],
                    ..blank_actor()
                }],
                ..blank_cut()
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
        let turn = Action {
            kind: Kind::Shake(noise(1)),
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
        let fog = |enabled| Action {
            stop: 10.0,
            ..blank_action(Kind::SetFog(Fog {
                enabled,
                intensity: 0.5,
                ..blank_fog()
            }))
        };
        let cut = |action| Cutscene {
            run_time: 10.0,
            actors: vec![Actor {
                actions: vec![action],
                ..blank_actor()
            }],
            ..blank_cut()
        };
        let mut on = Playing::new("t".into(), cut(fog(true)), (Vec3::ZERO, Quat::IDENTITY), None);
        on.run_to(1.0);
        assert_eq!(on.fog.as_ref().map(|f| f.intensity), Some(0.5));
        let mut off = Playing::new("t".into(), cut(fog(false)), (Vec3::ZERO, Quat::IDENTITY), None);
        off.run_to(1.0);
        assert!(off.fog.is_none());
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
        assert!(playing.player.time() >= 5.0);
        assert_eq!(playing.fog.as_ref().map(|f| f.intensity), Some(0.5));
    }

    /// A cut of two movie actions (the first until 8 s, the second from 9 s) and a skip marker at 5 s.
    fn movie_cut() -> Cutscene {
        let movie = |start, stop| Action {
            start,
            stop,
            ..blank_action(Kind::PlayMovie {
                movie: "cin_test".into(),
            })
        };
        Cutscene {
            run_time: 10.0,
            actors: vec![Actor {
                actions: vec![
                    movie(1.0, 8.0),
                    Action {
                        start: 5.0,
                        ..action_of(SKIP_MARKER)
                    },
                    movie(9.0, 10.0),
                ],
                ..blank_actor()
            }],
            ..blank_cut()
        }
    }

    fn stop_on_movie() -> paragon_core::gui::sound::SoundRequest {
        paragon_core::gui::sound::SoundRequest::Stop {
            event: paragon_core::audio::ducking::ON_MOVIE.into(),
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
        let cut = |play_until_vo_completes| Cutscene {
            run_time: 5.0,
            play_until_vo_completes,
            ..blank_cut()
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
        for _ in 0..3 {
            waits.step(5.0);
            runs_on.step(5.0);
        }
        assert!(waits.finished(false));
        assert!(!waits.finished(true));
        assert!(runs_on.finished(true));
    }

    /// A cut of one actor with a spoken line for each start and text of `lines`, each a second long.
    fn cut_of_lines(lines: &[(f32, u32)]) -> Playing {
        let actions = lines
            .iter()
            .map(|&(start, text)| Action {
                start,
                stop: start + 1.0,
                ..blank_action(Kind::SpeakLine(SpeakLine {
                    text: Some(LocalisedString {
                        strref: text,
                        text: String::new(),
                    }),
                    ..blank_line()
                }))
            })
            .collect();
        let actor = Actor {
            id: 1,
            actions,
            ..blank_actor()
        };
        let cut = Cutscene {
            actors: vec![actor],
            ..blank_cut()
        };
        Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None)
    }

    /// `ActionSpeakLine::Update` (0x007CF840): a line's first run hands its text on as the step reaches it, and a line whose
    /// first run the steps passed over hands nothing; a line with no string reference hands the empty text.
    #[test]
    fn a_lines_first_run_hands_its_text_on() {
        let mut playing = cut_of_lines(&[(1.0, 7), (5.0, 8), (9.0, u32::MAX)]);
        let texts = |p: &mut Playing| p.line_starts.drain(..).map(|l| l.text).collect::<Vec<_>>();
        playing.start_actions(true, 0.9, 1.0);
        assert_eq!(texts(&mut playing), [Some(7)]);
        playing.start_actions(true, 5.4, 5.5);
        assert!(texts(&mut playing).is_empty(), "the second line's window is past");
        playing.start_actions(true, 8.9, 9.0);
        assert_eq!(texts(&mut playing), [None]);
    }

    /// ActionDrawWeapon (0x007D1210): each live update asks for the hands' weapons drawn or sheathed, and the last stands.
    #[test]
    fn a_draw_weapon_action_holds_its_hands_until_the_next() {
        let draw = |start: f32, stop: f32, main: bool, off: bool| Action {
            start,
            stop,
            ..blank_action(Kind::DrawWeapon { main, off })
        };
        let cut = Cutscene {
            run_time: 10.0,
            actors: vec![Actor {
                actions: vec![draw(1.0, 2.0, true, false), draw(5.0, 6.0, false, false)],
                ..blank_actor()
            }],
            ..blank_cut()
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
        let link = Action {
            start: 1.0,
            stop: 3.0,
            ..blank_action(Kind::LinkToActor(LinkToActor {
                target: 7,
                node: 4,
                target_is_crust: true,
                use_offset: false,
            }))
        };
        let cut = Cutscene {
            run_time: 10.0,
            actors: vec![Actor {
                actions: vec![link],
                origin_orientation: [0.0, 0.0, 0.0, 1.0],
                ..blank_actor()
            }],
            ..blank_cut()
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
        let action = |kind_type: u8, curves: Vec<Curve>| Action {
            stop: 100.0,
            curves,
            ..action_of(kind_type)
        };
        let cut = Cutscene {
            run_time: 100.0,
            actors: vec![
                Actor {
                    actions: vec![
                        action(POSITION, vec![base(0.0), base(0.0), base(2.0)]),
                        action(AUTO_ADJUST_HEIGHT, vec![]),
                    ],
                    origin_orientation: [0.0, 0.0, 0.0, 1.0],
                    ..blank_actor()
                },
                Actor {
                    actions: vec![action(AUTO_ADJUST_HEIGHT, vec![])],
                    ..blank_actor()
                },
            ],
            ..blank_cut()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.auto_lift = Some(-0.15);
        playing.actors[1].position = Some(Vec3::Z).core();
        for _ in 0..2 {
            playing.run_to(0.0);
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
        let action = || Action {
            stop: RUN,
            ..action_of(AUTO_ADJUST_HEIGHT)
        };
        let cut = Cutscene {
            run_time: RUN,
            actors: vec![
                Actor {
                    actions: vec![action()],
                    ..blank_actor()
                },
                Actor {
                    actions: vec![action()],
                    origin_position: ORIGIN,
                    origin_orientation: [0.0, 0.0, 0.0, 1.0],
                    ..blank_actor()
                },
            ],
            ..blank_cut()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.auto_lift = Some(LIFT);
        playing.actors[0].bound_at = Some(Transform::from_translation(BOUND));
        playing.run_to(0.0);
        assert_eq!(playing.actors[0].position.glam(), Some(BOUND + Vec3::Z * LIFT));
        assert_eq!(
            playing.actors[1].position.glam(),
            Some(Vec3::from_array(ORIGIN) + Vec3::Z * LIFT)
        );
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
            actors: vec![Actor {
                actions: vec![Action {
                    stop: RUN,
                    ..blank_action(Kind::AnimateFace(paragon_formats::cutscene::AnimateFace {
                        text: Some(LocalisedString {
                            strref: LINE,
                            text: String::new(),
                        }),
                        face_level: 0,
                    }))
                }],
                ..blank_actor()
            }],
            ..blank_cut()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.start_actions(true, 0.0, 0.0);
        assert_eq!(playing.face_requests, [(0, 0)]);
        assert!(!playing.started.contains(&(0, 0)), "not begun by the asking");
        playing.start_actions(true, 0.0, 0.0);
        assert_eq!(playing.face_requests, [(0, 0)], "asked again while the window holds");
        playing.start_actions(true, BEFORE_LATE, LATE);
        assert!(
            playing.face_requests.is_empty(),
            "a run outside the window asks for nothing"
        );
    }

    /// A script cut with no marker skipped early (Skip 0x007CD0F0 at 0x00691E3F, the time shown short of the run time) leaves
    /// its skipped byte (+0x119) clear, so the release's face stop stops a voice still playing (0x007D992A); the +0x1B4 the
    /// skip set still cancels the fade.
    #[test]
    fn a_script_cut_skipped_early_leaves_its_skipped_byte_clear() {
        let cut = Cutscene {
            run_time: 10.0,
            ..blank_cut()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        assert!(!playing.player.played_through(), "Start clears +0x119 (0x007CD0E1)");
        assert!(!playing.skip_cutscene());
        assert!(playing.player.is_over() && !playing.player.played_through());
        let stop = paragon_core::conversation::cutscene::actions::action_animate_face_destructor(
            playing.player.played_through(),
            playing.shows_continue(),
        );
        assert!(stop.stop_voice && stop.cancel_fade);
    }

    /// A script cut run to its end is skipped by its Update (+0x18 set, +0x110 clear: 0x007E441C), where the time shown is
    /// the last frame's: its skipped byte set where that time has reached the run time, so a face's voice plays on.
    #[test]
    fn a_script_cut_run_to_its_end_is_skipped_by_its_update() {
        let cut = Cutscene {
            run_time: 1.0,
            ..blank_cut()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        for _ in 0..10 {
            playing.step(0.5);
        }
        assert!(playing.player.is_over());
        assert!(
            playing.player.played_through(),
            "30 frames a second: the last frame is at the run time"
        );
        assert!(
            !paragon_core::conversation::cutscene::actions::action_animate_face_destructor(
                playing.player.played_through(),
                false
            )
            .stop_voice
        );
    }

    /// A line's cut is held at its end (+0x110): its Update never skips it (0x007E4418), so +0x119 stays as Start left it,
    /// clear, and the release's face stop stops a voice still playing.
    #[test]
    fn a_line_cut_run_to_its_end_leaves_its_skipped_byte_clear() {
        let cut = Cutscene {
            run_time: 1.0,
            ..blank_cut()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), Some(("c".into(), 1)));
        for _ in 0..10 {
            playing.step(0.5);
        }
        assert!(playing.player.clock().has_ended() && !playing.player.played_through());
    }
}
