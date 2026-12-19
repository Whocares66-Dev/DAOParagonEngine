use super::clip::SceneClip;
use bevy::prelude::*;
use bevy::window::{Monitor, PrimaryMonitor, PrimaryWindow, WindowMode};
use paragon_core::camera::viewport_pixel;
use paragon_core::rendering::scene_camera::{pixel_aspect, plane};

/// Primary monitor desktop mode size in physical pixels captured while not in exclusive full screen, matching
/// `EnumDisplaySettingsW(NULL, ENUM_REGISTRY_SETTINGS, ..)` in `D3DGraphicsDriver::UpdateAspectCorrection`
/// (`0x0086A500`).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DesktopDisplaySize(pub UVec2);

/// Startup value of `VideoOptions.DisableAspectRatioCorrection` (`CClientOptions` `disableAspectRatioCorrection`,
/// read by `D3DGraphicsDriver::UpdateAspectCorrection` `0x0086A500`). Live updates from the Options screen override
/// this when `SharedTree` is present and loaded.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AspectCorrectionOption {
    pub disabled: bool,
}

/// The pixel-aspect factor of the area's camera (`D3DGraphicsDriver` +0x7368): 1.0 unless a stretched exclusive
/// fullscreen mode sets it (`pixel_aspect`).
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct PixelAspect(pub f32);

impl Default for PixelAspect {
    fn default() -> Self {
        Self(1.0)
    }
}

/// Records `monitor`'s physical desktop mode into `desktop` when both dimensions are positive.
pub(crate) fn record_desktop_size(desktop: &mut DesktopDisplaySize, monitor: &Monitor) {
    if monitor.physical_width > 0 && monitor.physical_height > 0 {
        let size = UVec2::new(monitor.physical_width, monitor.physical_height);
        if desktop.0 != size {
            desktop.0 = size;
        }
    }
}

/// Captures the primary monitor's desktop mode size while the primary window is not in exclusive full screen,
/// running before `start_device_window` switches into exclusive full screen (`D3DGraphicsDriver::UpdateAspectCorrection`
/// `0x0086A500`).
pub(crate) fn capture_desktop_display_size(
    primary: Query<&Window, With<PrimaryWindow>>,
    monitor: Query<&Monitor, With<PrimaryMonitor>>,
    mut desktop: ResMut<DesktopDisplaySize>,
) {
    let (Ok(window), Ok(monitor)) = (primary.single(), monitor.single()) else {
        return;
    };
    if !matches!(window.mode, WindowMode::Fullscreen(..)) {
        record_desktop_size(&mut desktop, monitor);
    }
}

/// Maintains [`PixelAspect`] (`D3DGraphicsDriver::UpdateAspectCorrection` `0x0086A500`) from the primary display's
/// desktop mode ([`DesktopDisplaySize`]), the primary window's mode and physical size, and
/// `VideoOptions.DisableAspectRatioCorrection`. Marks `PathCamera`'s `Projection` changed whenever [`PixelAspect`]
/// changes so Bevy's `camera_system`, [`super::clip::apply_pixel_aspect`], and `update_frusta` run in step.
pub(crate) fn update_pixel_aspect(
    mut desktop: ResMut<DesktopDisplaySize>,
    option: Option<Res<AspectCorrectionOption>>,
    tree: Option<Res<paragon_plugin::gui::SharedTree>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    monitor: Query<&Monitor, With<PrimaryMonitor>>,
    mut factor: ResMut<PixelAspect>,
    mut cameras: Query<&mut Projection, With<crate::render::render_path::PathCamera>>,
) {
    if let Ok(window) = windows.single() {
        let is_exclusive_fullscreen = matches!(window.mode, WindowMode::Fullscreen(..));
        if !is_exclusive_fullscreen && let Ok(monitor) = monitor.single() {
            record_desktop_size(&mut desktop, monitor);
        }
        let disabled = tree
            .as_ref()
            .and_then(|tree| {
                let t = tree.lock();
                (t.options.loaded()
                    || t.options
                        .get(&["VideoOptions", "DisableAspectRatioCorrection"])
                        .is_some())
                .then(|| t.options.number("VideoOptions.DisableAspectRatioCorrection") != 0.0)
            })
            .unwrap_or_else(|| option.as_ref().is_some_and(|o| o.disabled));
        let want = pixel_aspect(
            (desktop.0.x, desktop.0.y),
            (window.physical_width(), window.physical_height()),
            is_exclusive_fullscreen,
            disabled,
        );
        if factor.0 != want {
            factor.0 = want;
        }
    }
    if factor.is_changed() {
        for mut projection in &mut cameras {
            projection.set_changed();
        }
    }
}

/// A segment of the world: where a pick's cast starts and ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub from: Vec3,
    pub to: Vec3,
}

impl Segment {
    /// The ray along it, none where it has no length.
    pub fn ray(&self) -> Option<Ray3d> {
        Dir3::new(self.to - self.from)
            .ok()
            .map(|direction| Ray3d::new(self.from, direction))
    }
}

/// The near and far points, in the camera's own space (looking down -Z), of the pixel at normalised `(nx, ny)` (y up).
fn camera_space(half_tan: f32, aspect: f32, factor: f32, near: f32, far: f32, ndc: Vec2) -> (Vec3, Vec3) {
    let point = |d: f32| {
        let h = d * half_tan;
        Vec3::new(ndc.x * h * aspect * factor, ndc.y * h, -d)
    };
    (point(plane(near)), point(plane(far)))
}

/// The segment the game casts for the cursor at `at` (the window's logical pixels): `UnprojectScreenPoint` (0x00A262D0)
/// on the camera as it stands, from its near plane to its far one ([`SceneClip`]). The angle is read from the
/// projection matrix (`m11 = cot(fov / 2)`), and the plain viewport aspect (`width / height`, matching
/// `PerspectiveCamera::SetViewport` 0x00A25A10) is multiplied once by `factor` (`GetAspectCorrection` 0x00A25AA0),
/// matching `BuildProjection` (0x00A25AD0) without applying [`PixelAspect`] twice.
pub fn cursor_segment(
    camera: &Camera,
    eye: &GlobalTransform,
    at: Vec2,
    factor: f32,
    planes: SceneClip,
) -> Option<Segment> {
    let ndc = camera.viewport_to_ndc(at).ok()?;
    let viewport = camera.logical_viewport_size()?;
    let clip = camera.clip_from_view();
    // m11 = cot(fov / 2), m00 = cot / (aspect * pixel_aspect).
    let (cot, wide) = (clip.y_axis.y, clip.x_axis.x);
    if cot <= 0.0 || wide <= 0.0 || viewport.x <= 0.0 || viewport.y <= 0.0 {
        return None;
    }
    let (near, far) = camera_space(1.0 / cot, viewport.x / viewport.y, factor, planes.near, planes.far, ndc);
    let world = eye.affine();
    Some(Segment {
        from: world.transform_point3(near),
        to: world.transform_point3(far),
    })
}

/// The camera's projection (`ICameraInternal::ProjectToScreen` 0x00465BB0): the picture's pixel of a point in Bevy's
/// space, y down, the viewport's offset not added, and whether it is in front (clip z at or past the near plane, never
/// behind the camera; Bevy's reversed depth puts that at 0 < z <= 1). It does not say whether the pixel is inside the
/// picture. `size` is the picture's size in pixels. None only where the point has no projection at all (Bevy's NaN),
/// not for a point behind the camera, whose pixel is still given.
pub(crate) fn project_to_screen(camera: &Camera, eye: &GlobalTransform, size: Vec2, at: Vec3) -> Option<(Vec2, bool)> {
    let ndc = camera.world_to_ndc(eye, at)?;
    let px = Vec2::from_array(viewport_pixel([ndc.x, ndc.y], size.to_array()));
    // 0x0063C0A0: onScreen is z >= 0 in the game's depth (0 at the near plane, no upper bound: a point past the far
    // plane counts), tested on the clip z before the divide by w (FLDZ / FCOMP at 0x00465C5A, the divide at
    // 0x00465C79), so a point behind the camera is never in front. Bevy's depth is reversed and infinite, near /
    // distance: 1 at the near plane, toward 0 far off and negative behind, so that is 0 < z <= 1.
    Some((px, ndc.z > 0.0 && ndc.z <= 1.0))
}

/// [`paragon_core::camera::is_object_on_screen`] by the host's own drawn camera ([`project_to_screen`]): the point `at`
/// in Bevy's space (the object's place +0x120, with the caller's offset added where it gives one, 0x007C4D61), the
/// client `size`, `margin` pixels in from each side.
pub(crate) fn is_object_on_screen(
    camera: &Camera,
    eye: &GlobalTransform,
    size: Vec2,
    at: Vec3,
    margin: [f32; 2],
) -> bool {
    let projected = project_to_screen(camera, eye, size, at).map(|(pixel, front)| (pixel.to_array(), front));
    paragon_core::camera::is_object_on_screen(projected, size.trunc().into(), margin)
}

#[cfg(test)]
mod pixel_aspect_tests {
    use super::*;
    use bevy::window::{MonitorSelection, VideoMode, VideoModeSelection, WindowResolution};

    fn fullscreen_mode(width: u32, height: u32) -> WindowMode {
        WindowMode::Fullscreen(
            MonitorSelection::Primary,
            VideoModeSelection::Specific(VideoMode {
                physical_size: UVec2::new(width, height),
                bit_depth: 32,
                refresh_rate_millihertz: 60_000,
            }),
        )
    }

    fn monitor(width: u32, height: u32) -> Monitor {
        Monitor {
            name: Some("Primary".into()),
            physical_width: width,
            physical_height: height,
            physical_position: IVec2::ZERO,
            refresh_rate_millihertz: Some(60_000),
            scale_factor: 1.0,
            video_modes: Vec::new(),
        }
    }

    /// `D3DGraphicsDriver::UpdateAspectCorrection` (`0x0086A500`): computes `(1920/1024)/(1080/768) = 4/3` in
    /// exclusive fullscreen 1024x768 on a 1920x1080 desktop, stays 1.0 when windowed or borderless fullscreen, and
    /// stays 1.0 when `VideoOptions.DisableAspectRatioCorrection` is set (either at startup or live in `SharedTree`).
    #[test]
    fn update_pixel_aspect_follows_exclusive_fullscreen_and_disable_option() {
        let mut app = App::new();
        app.init_resource::<DesktopDisplaySize>()
            .init_resource::<AspectCorrectionOption>()
            .init_resource::<PixelAspect>()
            .add_systems(Update, update_pixel_aspect);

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
        let mon = app.world_mut().spawn((monitor(1920, 1080), PrimaryMonitor)).id();

        // Windowed: captures 1920x1080 desktop and keeps PixelAspect at 1.0.
        app.update();
        assert_eq!(app.world().resource::<DesktopDisplaySize>().0, UVec2::new(1920, 1080));
        assert_eq!(app.world().resource::<PixelAspect>().0, 1.0);

        // Exclusive fullscreen 1024x768 (even after OS reports monitor mode as 1024x768): keeps desktop 1920x1080.
        app.world_mut().get_mut::<Window>(window).unwrap().mode = fullscreen_mode(1024, 768);
        {
            let mut m = app.world_mut().get_mut::<Monitor>(mon).unwrap();
            m.physical_width = 1024;
            m.physical_height = 768;
        }
        app.update();
        let expected = (1920.0_f32 / 1024.0) / (1080.0_f32 / 768.0);
        assert_eq!(app.world().resource::<DesktopDisplaySize>().0, UVec2::new(1920, 1080));
        assert!((app.world().resource::<PixelAspect>().0 - expected).abs() < 1e-6);

        // DisableAspectRatioCorrection via startup option forces 1.0.
        app.world_mut().resource_mut::<AspectCorrectionOption>().disabled = true;
        app.update();
        assert_eq!(app.world().resource::<PixelAspect>().0, 1.0);

        // Live SharedTree options override startup option: 0 restores 4/3, 1 forces 1.0.
        let tree = paragon_plugin::gui::SharedTree::default();
        tree.lock().options = paragon_core::gui::panels::options::Options::from_texts(
            Some("[VideoOptions]\nDisableAspectRatioCorrection=0\n"),
            None,
        );
        app.insert_resource(tree.clone());
        app.update();
        assert!((app.world().resource::<PixelAspect>().0 - expected).abs() < 1e-6);

        tree.lock()
            .options
            .set("VideoOptions.DisableAspectRatioCorrection", "1");
        app.update();
        assert_eq!(app.world().resource::<PixelAspect>().0, 1.0);

        // Borderless fullscreen is not exclusive fullscreen: stays 1.0 even when re-enabled.
        tree.lock()
            .options
            .set("VideoOptions.DisableAspectRatioCorrection", "0");
        app.world_mut().get_mut::<Window>(window).unwrap().mode =
            WindowMode::BorderlessFullscreen(MonitorSelection::Primary);
        app.update();
        assert_eq!(app.world().resource::<PixelAspect>().0, 1.0);
    }
}
