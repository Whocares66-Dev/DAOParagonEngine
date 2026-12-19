use super::screen::PixelAspect;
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

/// Applies [`PixelAspect`] (`D3DGraphicsDriver::UpdateAspectCorrection` `0x0086A500`,
/// `Renderer::PerspectiveCamera::GetAspectCorrection` `0x00A25AA0`, `BuildProjection` `0x00A25AD0`) to the
/// area/scene camera (`PathCamera`) ONLY; portrait and paperdoll cameras keep `useDriverAspect == false`.
///
/// Runs inside `CameraUpdateSystems` immediately after Bevy's `camera_system` (which overwrites
/// `PerspectiveProjection::aspect_ratio` with `width / height` on resize or projection change) and before
/// `VisibilitySystems::UpdateFrusta` and render extraction. Writes `aspect_ratio` through `bypass_change_detection`
/// so `camera_system` does not see a spurious `Changed<Projection>` on the next frame (`update_pixel_aspect` already
/// marks `Projection` changed before `camera_system` whenever [`PixelAspect`] changes).
pub fn apply_pixel_aspect(
    pixel_aspect: Res<PixelAspect>,
    mut cameras: Query<(&mut Camera, &mut Projection), With<crate::render::render_path::PathCamera>>,
) {
    let factor = pixel_aspect.0;
    for (mut camera, mut projection) in &mut cameras {
        let Some(size) = camera.logical_viewport_size().filter(|s| s.x > 0.0 && s.y > 0.0) else {
            continue;
        };
        let want = (size.x / size.y) * factor;
        if let Projection::Perspective(p) = projection.as_ref()
            && p.aspect_ratio != want
        {
            if let Projection::Perspective(p) = projection.bypass_change_detection() {
                p.aspect_ratio = want;
            }
            camera.computed.clip_from_view = match &camera.sub_camera_view {
                Some(sub_view) => projection.get_clip_from_view_for_sub(sub_view),
                None => projection.get_clip_from_view(),
            };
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
    mode: Res<paragon_core::game_modes::game_mode_controller::GameModeController>,
    mut blend: ResMut<SplitBlend>,
) {
    let mode = mode.mode();
    let orbit_zoom = (game.is_on() && mode.is_explore_or_combat()).then(|| game.rig.zoom());
    if let Some(value) = paragon_core::rendering::scene_camera::frame_update_split_blend(mode, orbit_zoom)
        && blend.0 != value
    {
        blend.0 = value;
    }
}

#[cfg(test)]
mod aspect_projection_tests {
    use super::*;
    use crate::camera::projection::{AspectCorrectionOption, DesktopDisplaySize, cursor_segment, update_pixel_aspect};
    use bevy::camera::visibility::VisibilitySystems;
    use bevy::camera::{CameraUpdateSystems, RenderTarget, primitives::Frustum};
    use bevy::window::{
        Monitor, MonitorSelection, PrimaryMonitor, PrimaryWindow, VideoMode, VideoModeSelection, WindowCreated,
        WindowMode, WindowResized, WindowResolution, WindowScaleFactorChanged,
    };

    fn projection_app() -> (App, Entity, Entity, Entity) {
        let mut app = App::new();
        app.init_resource::<Assets<Image>>()
            .init_resource::<bevy::render::texture::ManualTextureViews>()
            .add_message::<AssetEvent<Image>>()
            .add_message::<WindowCreated>()
            .add_message::<WindowResized>()
            .add_message::<WindowScaleFactorChanged>()
            .init_resource::<DesktopDisplaySize>()
            .init_resource::<AspectCorrectionOption>()
            .init_resource::<PixelAspect>()
            .add_systems(
                PostUpdate,
                (
                    update_pixel_aspect.before(CameraUpdateSystems),
                    bevy::render::camera::camera_system
                        .in_set(CameraUpdateSystems)
                        .before(VisibilitySystems::UpdateFrusta),
                    apply_pixel_aspect
                        .in_set(CameraUpdateSystems)
                        .after(bevy::render::camera::camera_system)
                        .before(VisibilitySystems::UpdateFrusta),
                    bevy::camera::visibility::update_frusta.in_set(VisibilitySystems::UpdateFrusta),
                ),
            );

        let window = app
            .world_mut()
            .spawn((
                Window {
                    mode: WindowMode::Windowed,
                    resolution: WindowResolution::new(1024, 768),
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        app.world_mut().spawn((
            Monitor {
                name: Some("Primary".into()),
                physical_width: 1920,
                physical_height: 1080,
                physical_position: IVec2::ZERO,
                refresh_rate_millihertz: Some(60_000),
                scale_factor: 1.0,
                video_modes: Vec::new(),
            },
            PrimaryMonitor,
        ));
        let scene_cam = app
            .world_mut()
            .spawn((
                crate::render::render_path::PathCamera,
                Camera::default(),
                RenderTarget::default(),
                Projection::Perspective(PerspectiveProjection {
                    fov: 60.0f32.to_radians(),
                    near: AREA_NEAR,
                    far: AREA_FAR,
                    ..default()
                }),
                Transform::IDENTITY,
                GlobalTransform::IDENTITY,
                Frustum::default(),
            ))
            .id();
        // Portrait / paperdoll camera has no `PathCamera` marker (`useDriverAspect == false`).
        let portrait_cam = app
            .world_mut()
            .spawn((
                Camera::default(),
                RenderTarget::default(),
                Projection::Perspective(PerspectiveProjection {
                    fov: 45.0f32.to_radians(),
                    ..default()
                }),
                Transform::IDENTITY,
                GlobalTransform::IDENTITY,
                Frustum::default(),
            ))
            .id();
        (app, window, scene_cam, portrait_cam)
    }

    fn aspect_of(app: &App, entity: Entity) -> f32 {
        match app.world().get::<Projection>(entity) {
            Some(Projection::Perspective(p)) => p.aspect_ratio,
            _ => panic!("expected PerspectiveProjection"),
        }
    }

    /// `BuildProjection` (`0x00A25AD0`) + `GetAspectCorrection` (`0x00A25AA0`): multiplies the area camera's
    /// `aspect_ratio` by `PixelAspect` in exclusive fullscreen 1024x768 on 1920x1080 desktop (= 16/9), leaves
    /// non-area cameras untouched, survives subsequent frames without `camera_system` overwriting it, and keeps
    /// `cursor_segment` consistent with `camera.clip_from_view()`.
    #[test]
    fn exclusive_fullscreen_multiplies_scene_camera_aspect_only_and_stays_stable() {
        let (mut app, window, scene_cam, portrait_cam) = projection_app();

        // Windowed 1024x768: both cameras have plain 4/3 aspect.
        app.update();
        let plain = 1024.0_f32 / 768.0;
        assert_eq!(app.world().resource::<PixelAspect>().0, 1.0);
        assert!((aspect_of(&app, scene_cam) - plain).abs() < 1e-6);
        assert!((aspect_of(&app, portrait_cam) - plain).abs() < 1e-6);

        // Switch to exclusive fullscreen 1024x768 on 1920x1080 desktop -> PixelAspect = 4/3, scene aspect = 16/9.
        app.world_mut().get_mut::<Window>(window).unwrap().mode = WindowMode::Fullscreen(
            MonitorSelection::Primary,
            VideoModeSelection::Specific(VideoMode {
                physical_size: UVec2::new(1024, 768),
                bit_depth: 32,
                refresh_rate_millihertz: 60_000,
            }),
        );
        app.update();
        let factor = (1920.0_f32 / 1024.0) / (1080.0_f32 / 768.0);
        let wide = plain * factor;
        assert!((app.world().resource::<PixelAspect>().0 - factor).abs() < 1e-6);
        assert!((aspect_of(&app, scene_cam) - wide).abs() < 1e-5);
        assert!(
            (aspect_of(&app, portrait_cam) - plain).abs() < 1e-6,
            "portrait camera must not apply PixelAspect"
        );

        // Verify clip_from_view carries the corrected aspect and cursor_segment round-trips to the exact NDC pixel.
        let camera = app.world().get::<Camera>(scene_cam).unwrap();
        let eye = app.world().get::<GlobalTransform>(scene_cam).unwrap();
        let clip = camera.clip_from_view();
        assert!((clip.y_axis.y / clip.x_axis.x - wide).abs() < 1e-5);
        let pixel = Vec2::new(768.0, 192.0);
        let ndc = camera.viewport_to_ndc(pixel).unwrap();
        let seg = cursor_segment(camera, eye, pixel, factor, SceneClip::default()).unwrap();
        let projected = clip * seg.from.extend(1.0);
        assert!((projected.x / projected.w - ndc.x).abs() < 1e-4);
        assert!((projected.y / projected.w - ndc.y).abs() < 1e-4);

        // Second frame with no changes: Bevy's `camera_system` must not overwrite `aspect_ratio`.
        app.update();
        assert!((aspect_of(&app, scene_cam) - wide).abs() < 1e-5);
        assert!((app.world().get::<Camera>(scene_cam).unwrap().clip_from_view() - clip).abs_diff_eq(Mat4::ZERO, 1e-6));

        // Disabling aspect ratio correction restores 4/3 on the scene camera.
        app.world_mut().resource_mut::<AspectCorrectionOption>().disabled = true;
        app.update();
        assert_eq!(app.world().resource::<PixelAspect>().0, 1.0);
        assert!((aspect_of(&app, scene_cam) - plain).abs() < 1e-6);
        let restored = app.world().get::<Camera>(scene_cam).unwrap().clip_from_view();
        assert!((restored.y_axis.y / restored.x_axis.x - plain).abs() < 1e-5);
    }
}
