use bevy::prelude::*;
use paragon_core::camera::AREA_NEAR;

/// The area camera's far plane (`SceneCamera` creation, 0x0040AE60: the float at 0x00ADEEAC through
/// `SceneCamera::SetNearFar` 0x00537780 and `ICameraInternal::SetNearFar` 0x00465670, read back by `GetNear`
/// 0x00465750, `GetFar` 0x00465760 and `SceneCamera::GetFar` 0x005377C0). The near plane is core's, which the explore
/// camera's on-screen test reads too.
pub const AREA_FAR: f32 = 4000.0;

/// The scene camera's near and far planes now: the area's ([`AREA_NEAR`], [`AREA_FAR`]) until the fly camera mode is
/// entered, its own while it lasts, and 0.25 and 4000 after it (`GameModeFlyCam::Enter` 0x0076D4A0, `Leave`
/// 0x0076D560). The camera's projection and the cursor's pick both read it ([`apply_clip`], `cursor_segment`).
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct SceneClip {
    pub near: f32,
    pub far: f32,
}

impl Default for SceneClip {
    fn default() -> Self {
        Self {
            near: AREA_NEAR,
            far: AREA_FAR,
        }
    }
}

/// The scene camera's projection takes the clip planes the mode switches set (0x0076D560's call through the camera's
/// slot 0x18).
pub fn apply_clip(
    clip: Res<SceneClip>,
    mut cameras: Query<&mut Projection, With<crate::render::render_path::PathCamera>>,
) {
    if !clip.is_changed() {
        return;
    }
    for mut projection in &mut cameras {
        if let Projection::Perspective(p) = projection.as_mut() {
            p.near = clip.near;
            p.far = clip.far;
        }
    }
}

/// The scene camera's float +0x138 (`ICameraInternal::SetFloat138` 0x00465690, read back by `GetFloat138` 0x004656A0):
/// 0 from the camera's constructor (0x00465E71), then what `CClientExoApp::FrameUpdate` (0x005D7560) gives it each
/// frame ([`frame_update_split_blend`]). The sun's shadow maps read it (`ShadowMaps::UpdateSplits` 0x00453740,
/// render/shadow.rs).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct SplitBlend(pub f32);

/// The part of `CClientExoApp::FrameUpdate` (0x005D7560) at 0x005D7729 to 0x005D776A, after the camera has its pose:
/// the scene camera's float is 0 in a cutscene or a conversation, 1 less the rig's eased zoom while the rig holds an
/// orbit, and left as it is otherwise (`paragon_core::rendering::scene_camera::frame_update_split_blend`). The rig
/// holds an orbit while the explore controller runs: `ApplyOrbit` (0x0076EFA0) starts it in the controller's update,
/// which only explore and combat call (`GameModeExplore::UpdateCamera` 0x0070B6C0), and every switch of mode clears the
/// rig's behaviours (`GameModeController::SwitchMode` 0x00641D30, its call of `ClearBehaviours` at 0x00641E7E).
pub fn frame_update_split_blend(
    game: Res<crate::camera::GameCamera>,
    mode: Res<State<paragon_core::gui::GameMode>>,
    mut blend: ResMut<SplitBlend>,
) {
    let mode = *mode.get();
    let orbit_zoom = (game.is_on() && mode.is_explore_or_combat()).then(|| game.rig.zoom());
    if let Some(value) = paragon_core::rendering::scene_camera::frame_update_split_blend(mode, orbit_zoom)
        && blend.0 != value
    {
        blend.0 = value;
    }
}
