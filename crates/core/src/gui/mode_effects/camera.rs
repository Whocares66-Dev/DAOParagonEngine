//! Camera settings applied on game-mode transitions.

use super::LoadKind;
use crate::gui::game_mode::GameMode;
use crate::math::Vec3;

/// The fly camera's near and far clip planes on entering (`GameModeFlyCam::Enter` 0x0076D4A0) and on leaving
/// (0x0076D560): the camera is set near 0.01 and far 4000, then near 0.25 and far 4000.
pub const fn fly_cam_clip(entering: bool) -> (f32, f32) {
    if entering { (0.01, 4000.0) } else { (0.25, 4000.0) }
}

/// The clip planes the scene camera is given by the switch from `previous` to `mode`: the fly camera's on entering it
/// (`GameModeFlyCam::Enter` 0x0076D4A0) and, on leaving it, 0.25 and 4000 (`GameModeFlyCam::Leave` 0x0076D560: the CALL
/// through the camera's vtable slot 0x18 at 0x0076D5F6), which is not the area camera's own near of 0.15; none for any
/// other switch.
pub fn fly_cam_clip_change(previous: Option<GameMode>, mode: GameMode) -> Option<(f32, f32)> {
    match (previous == Some(GameMode::FlyCam), mode == GameMode::FlyCam) {
        (false, true) => Some(fly_cam_clip(true)),
        (true, false) => Some(fly_cam_clip(false)),
        _ => None,
    }
}

/// The distance in the plane from a position to the camera rig's focus point (`GameModes::DistanceToFocus2D`
/// 0x007C4A10): 0 where there is no controller or rig. `focus` is the rig's focus (its vtable +0x30), none for no rig.
pub fn distance_to_focus_2d(position: Vec3, focus: Option<Vec3>) -> f32 {
    focus.map_or(0.0, |f| crate::game::combat::perception::distance_2d(position, f)) // CALL 0x0067A000 at 0x007C4A4C
}

/// Whether leaving the mode asks the explore camera to reset (`GameModeController::RequestCameraReset` 0x006949C0,
/// called by the movie mode's leave 0x006DBE20, the cutscene mode's leave and the area load's steps 0x006C8EF0). The
/// area load is no mode's leave: its reset is the loading mode's fade (`BeginFade` 0x006C60F0,
/// [`LoadKind::begins_fade`]), which [`crate::world::World::begin_area_load_steps`] answers for.
pub fn leave_resets_camera(mode: GameMode) -> bool {
    matches!(mode, GameMode::Movie | GameMode::Cutscene)
}

/// Whether entering the mode turns the camera's collision off with its clear flag (`CameraRig::SetCollisionMode(0,
/// true)` 0x006C2890, which clears the pull-in, `ClearPullIn` 0x006C2350): the loading mode's enter (0x006C5950, the
/// CALL at 0x006C596D), character creation's (0x00719540, at 0x00719675), the dialogue mode's (`GameModeDialog::Enter`
/// 0x0068FE40, at 0x0068FEDB, after the start line is played and whether or not it was), the cutscene mode's
/// (`GameModeCutscene::Enter` 0x00692980: through `CameraRig::SetCutscenePlayer` 0x006C4AF0 and again directly, in its
/// branch for a player, which every cut entered has: the take refuses a request whose data holds none, `AcceptData`
/// 0x00691D20), the death mode's (`GameModeDead::Enter` 0x0076E0F0) and the fly camera's (`GameModeFlyCam::Enter`
/// 0x0076D4A0). The party picker's is where its stage camera is set ([`crate::gui::panels::party::set_stage_camera`],
/// 0x007672C0), not its enter.
pub fn enter_clears_pull_in(mode: GameMode) -> bool {
    matches!(
        mode,
        GameMode::Loading
            | GameMode::CharGen
            | GameMode::Dialog
            | GameMode::Cutscene
            | GameMode::Dead
            | GameMode::FlyCam
    )
}

/// The load kind whose enter of the loading mode re-targets the camera (the mode's +0 compared with 3 at
/// `GameModeLoading::Enter` 0x006C5991).
const LOADING_KIND_RETARGETING: i32 = LoadKind::Save as i32;

/// Whether entering the loading mode re-targets the explore camera at the controlled creature (`SetTarget` 0x007EE840,
/// the reset flag +0x25, `CameraRig::Update` 0x006C4C60; `GameModeLoading::Enter` 0x006C5950, the `SetTarget` call
/// 0x006C59BB): the load kind is 3 and the mode left (`CClientExoApp`'s controller +0x88, 0x006C59A7 to 0x006C59B5) is
/// the dialogue (4) or the cutscene (5).
pub fn loading_enter_retargets_camera(left: GameMode, kind: i32) -> bool {
    kind == LOADING_KIND_RETARGETING && left.is_dialog_or_cutscene()
}
