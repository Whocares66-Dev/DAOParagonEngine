//! Cutscenes (issue #29), played as lib-agent-2 read the engine's player (DAOLib dev/CUTSCENES.md
//! and its reading of 2026-10-18, "A cutscene as the engine plays it"; the .cut is paragon-formats' cutscene reader,
//! the .stg its stage reader).
//!
//! A script's cutscene (LoadCutscene, `ConversationState::cutscene_mode`) plays in cutscene mode (5); a conversation
//! line's cut plays in dialogue mode (4), for the line shown (dialogue.rs). Both are the same player:
//!
//! - The player is core's (`cutscene_player::CutscenePlayer`): made, started, updated by the frame clock's seconds (the
//!   mode's, `Time<crate::frame::Frame>`, which the game's pause and the world's hold do not stop: 0x00692C60),
//!   skipped, and at its end where each bound object is left. Its clock (0x007E3D30, core's `clock::Clock`) shows the
//!   nearest of the cut's frames from the third update on; at the last frame a script's cut is over, a line's holds and
//!   runs on past it.
//! - The actors are bound in the player's list order after the henchmen and the crust actors were moved to its end, and
//!   stepped in that list sorted by what each depends on (core's `cutscene::bind_order` and `step_order`).
//! - An action is live within 1e-4 s of its interval, its local time t - start. Every action's start and stop in [prev,
//!   t] is stepped through in turn (0x007DD4C0): so an action that has stopped was last updated at its stop, and an
//!   instant one (a camera cut, a line) holds from its start until the next of its kind. Each actor carries its state
//!   from step to step (`Playing::step_to`, `step_times`, core's `cutscene::step::advance`): at each of those times its
//!   live actions run by category, in file order within it (0x007DA1E0), so what a stopped action last set stays, and
//!   one that adds to the place (AutoAdjustHeight) adds at each update.
//! - A curve is sampled at the cut's own time (0x007D2440) by DAOLib's cutscene::ValueAt through the shim
//!   (`paragon_assets::curve_value_at`, DAOLib #184; `playing::value_at`): no vertices its base, clamped before the first
//!   and after the last, a vertex's own value within 1e-4 of it; between, the transition's type 1 linear, 2 step, 0 a
//!   2-D cubic Bezier through absolute (time, value) controls (0x007CCDF0, 0x007CCEF0). Paragon's own sampler gave the
//!   same values over 2,605 curves of 40 cutscenes (323,733 samples, no difference) and was removed (#252).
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
//!   script cutscene's spoken line (23) plays its voice (audio.rs's Cutscene slot, its face from creature/face.rs); its
//!   subtitle shows from its start until the next line or the end, for there is no duration without the voice. The
//!   clock never waits for a voice.
//! - A script's cutscene ends at its last frame, or skipped (Space or Escape) to its next skip marker (47) first and
//!   only then to its end (0x00691D60, core's `CutsceneMode::skip`). Its mode is then left in the controller's switch
//!   (core's `World::finish_cutscene`): inside the leave each creature goes back to where it was bound and is released
//!   (ReleaseObjectFromScene 0x007F2800), one after another, and its end script (CutsceneEndScript) runs on no object
//!   with the world still held and the mode still 5 (0x006925E9; `finish`).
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
//! - While it lasts the area is suspended (world/rooms.rs, render/vfx/emitter.rs: 0x0067C980), its LOD origin is the
//!   cut's own ([`Playing::lod_position`]), and a follower's animations are cut down by table 289 (0x007E33C0). Its
//!   mode's Enter also clears type-2 effects' visuals in the area (0x007F2FF0, core's `World::switch_mode`): type 2 is
//!   the engine's own interactive shimmer (`CCObject::AddInteractiveEffect` 0x0069B900 adds it, innate), whose visual
//!   each age of its holder makes again once the mode is neither (`AgeEffect` 0x007A0B10, core's
//!   `shimmer::show_or_hide`).
//!
//! - A clip's events are its sounds alone, and only a mapped creature's: each update of a live animation action sets
//!   its clips' times, firing the events they passed, and dispatches the sounds among them to the creature (0x007DB400
//!   into 0x007CE560; [`hear_clips`]). A figure's, and every other kind of event, are dropped with the frame's list.
//!
//! - Cutscene bare models with VFX/light nodes (`fx*`, `vfx_height_fog_p`, `base_light`, and crust actors with
//!   `crust_target`) spawn [`crate::render::vfx::CutsceneEffect`]s whose VFX channels are driven by the actor's
//!   `PlayAnimation` tracks, `ChangeVisibility`, `LinkToActor`, and `CutLight` actions.
//!
//! The screen over a script's cutscene is the Conversation scene (conversation.gfx: its two bars and its NPC line,
//! which observes `Cutscene.SubtitleText`), not the Cutscene scene (0x05, cutscene.gfx): GameModeCutscene's enter shows
//! scene 4 (the GUI's slot 0x88, 0x00610860) and its leave closes it (slot 0x8C, 0x00610870, `CloseScene(4)`); seen in
//! play. gui.rs plays it in modes 4 and 5; without that movie, bars and a text of Paragon's own stand in for it here.

use paragon_core::conversation::cutscene::actions::ActionKind;

mod actor;
mod actor_drives;
mod binding;
pub(crate) mod frame_update;
pub(crate) mod line_following;
pub(crate) mod loading;
mod picture;
mod playing;
mod plugin;
mod sounds;
mod stage;
mod state;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_support;

pub(crate) use actor::Released;
use actor::{Acted, Clip};
pub use actor::{Acting, CutHidden, Figure, Headtrack};
pub(crate) use playing::value_at;
pub use plugin::{CutsceneBindSet, CutsceneDressSet, CutscenePlugin, CutsceneStepSet};
use state::LineKey;
pub(crate) use state::{CutsceneDrives, FollowedLine, LineStart, end_session};
pub use state::{CutsceneSound, Cutscenes, Playing};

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
/// The ducking event a cut's movie plays as it starts: the string built at 0x007CE7D0 for `ForScript_PlaySound` (CALL
/// 0x007CE7F3).
const ON_MOVIE_DUCKING: &str = "audio_categories/ducking/OnMovie";
/// ActionSound (`ACSP`, vtable 0x00B231F0; ctor 0x007DA670, update 0x007D3100, dtor 0x007D91A0): an FMOD event by its
/// path.
const SOUND: u8 = ActionKind::Sound as u8;
/// ActionHeadtracking (`ACHT`, ctor 0x007DA820, update 0x007D0D00): the actor's look-at turned toward another actor.
const HEADTRACKING: u8 = ActionKind::Headtracking as u8;
/// ActionAutoAdjustHeight (constructor 0x007DD0D0, update 0x007D1280): each update while live its actor's place goes up
/// by the party leader's height less 1.75, read once at the cut's start, from wherever it stands then. So over a track,
/// which sets the place afresh each step, it is that lift once; with no track under it, it climbs each update, as the
/// engine's does.
#[cfg(test)]
const AUTO_ADJUST_HEIGHT: u8 = ActionKind::AutoAdjustHeight as u8;
/// ActionChangeVisibility (update 0x007D44C0, Reset 0x007D44D0): every live update `Actor::SetVisible(visible)`
/// (0x007D4220), field 5680 (core's `visible`); nothing restores it until the action is reset or the cut let go.
const CHANGE_VISIBILITY: u8 = ActionKind::ChangeVisibility as u8;
// Read by their kind, with no number named here: ActionDrawWeapon (update 0x007D1210, Reset 0x007D1260): slot 3 (the
// main hand) and slot 4 (the off hand) each attached to its drawn node (WearR/WearL when sheathed) by the base item's
// column (table 6), every live update; fields 5730 and 5731. ActionShake (`ASHK`, constructor 0x007DA990, update
// 0x007D0ED0), ActionSnapToWalkmesh (update 0x007CCD50) and ActionSetFog (update 0x007CE6F0). LinkToActor (27,
// 0x007D3CF0) is `drive_links`; TogglePhysics (36, 0x007CFC90) is `drive_cloth_physics`. ActionLinkToActor (`ALNK`,
// update 0x007D3CF0, Unlink 0x007D1150, Reset 0x007D35F0): the actor's model on another actor's node.
/// ActionSetGore (update 0x007CFCA0): `drive_gore`.
const SET_GORE: u8 = ActionKind::SetGore as u8;
/// ActionOrientationFollowsCurve (update 0x007CFD60): the actor turned to the heading of the velocity its position
/// track (MoveSpline, 0x007D32F0) last stored, FromYawPitchRoll(ToAngle(v), 0, 0) kept as its base orientation in the
/// stage (SetOrientationInStage, storeBase 1; DAOLib dev/CUTSCENES.md, "The curve's slope").
#[cfg(test)]
const ORIENTATION_FOLLOWS_CURVE: u8 = ActionKind::OrientationFollowsCurve as u8;
/// An animation action `ApplyFollowerAniHack` took off its actor's list (0x004A62E0 at 0x007E35E6), kept in its place
/// so the others' indices stand: of no type played here.
const STRIPPED: u8 = u8::MAX;

/// An action's type as the app and the step go by it: the file's (`Kind::number`), or [`STRIPPED`] for an animation the
/// follower pose rule (`UpdateFollowerAniHack` 0x007D6140) took off its actor's list ([`Acted::stripped`], none for an
/// actor not yet prepared).
fn kind_number(x: &paragon_formats::cutscene::Action, acted: Option<&Acted>, n: usize) -> u8 {
    if acted.is_some_and(|a| a.stripped.get(n).copied().unwrap_or(false)) {
        STRIPPED
    } else {
        x.kind.number()
    }
}

/// Whether the file actor has an action of this kind, regardless of its current playback window.
fn has_action(actor: &paragon_formats::cutscene::Actor, kind: u8) -> bool {
    actor.actions.iter().any(|x| x.kind.number() == kind)
}
