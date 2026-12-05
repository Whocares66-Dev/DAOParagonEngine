//! The orbit (issue #335): the cursor held while the mouse's drag lasts. The drag and the turn keys through the engine's lag are
//! `paragon_core::camera`'s (`CameraController`'s `ReadInput`, `CameraRig`'s `UpdateOrbit`); the reading is kept here.
//!
//! The mouse's orbit (#335), as `CameraControllerBase::ReadInput` (0x007EDC60) reads it and the base update
//! (0x007EEB70) hands it on: once the right button's drag has latched (controls.rs), the frame's whole mickeys of x and
//! y (inputs 11 and 12) become rates, mickeys x MouseSensitivity x 0.04 (0x00B24560) x 0.05 (0x00AF70B0) / dt, each
//! clamped to 20 radians a second (0x007EE0D6-0x007EE1A9); InvertXAxis and InvertYAxis turn them over (0x007EE482,
//! 0x007EE4A4); Home adds 0.4 to the tilt's and End takes it away (0x007EE4C3, 0x00AE7128). The base update writes both
//! negated into the scene camera's +0x44 and +0x48 (the tilt's zeroed in the tactical view), and the orbit
//! (SceneCamera::Update 0x006C2C20) turns them through its lag into the yaw from +x toward +y and the angle from
//! straight above (its place by 0x004D4990: r (sin p cos y, sin p sin y, cos p)). So a mickey turns the camera by
//! 0.006 radians in all at any frame rate (the rate is the frame's mickeys over the frame's time, and the lag spends
//! it over that time and after): the mouse moved right turns the view right, moved down (DirectInput's +y, as raw
//! input's) lowers that angle, the camera rising over the pivot and looking down more. While the drag lasts the
//! window's cursor is hidden and clipped to the pixel it is on (Eclipse::PlatformWin32 slot 13, 0x00414630, called at
//! 0x007EDFFB: GetClipCursor, ClipCursor to a 1 x 1 rect, ShowCursor(FALSE)), and shown again where it was held on
//! the release (slot 14, 0x00414700, called at 0x007EE023: the clip given back, ShowCursor(TRUE)).
//! The camera runs on the frame's real time, the game's pause not stopping it: `CClientExoApp::FrameUpdate` (0x005D7560)
//! hands `GameModeController::Update` the frame clock's step (`EclipseGame` +0xB4, stepped from the real clock by
//! `FrameStep` 0x004025C0, neither paused nor scaled), which `GameMode::Update` (0x00694640) gives `UpdateCamera` and
//! `GameModeExplore::UpdateCamera` (0x0070B6C0) the rig's `Update`; vanilla orbits while paused (Eluvian, 2026-10-30).

use super::GameCamera;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};

/// `Eclipse::PlatformWin32::ReleaseCursor` (slot 14, 0x00414700): the hold let go, the cursor shown and given the clip
/// the platform's rule returns ([`paragon_core::app::platform::Platform::release_cursor`]: the window's client area while the
/// platform's own clip is set, else none); nothing when it is not held (+0x5E, 0x00414703).
pub(crate) fn release_cursor(
    game: &mut GameCamera,
    platform: &paragon_core::app::platform::Platform,
    cursor: &mut Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    let Some(clip) = platform.release_cursor(&mut game.cursor_held) else {
        return;
    };
    for mut options in cursor.iter_mut() {
        options.visible = true;
        options.grab_mode = crate::grab_mode(clip);
    }
}

/// The window's cursor hidden and clipped where it is while the orbit lasts (`hold`), and given back after: `HoldCursor`
/// (PlatformWin32 slot 13, 0x00414630; winit's Locked is the same 1 x 1 clip at the cursor's place), nothing when it is
/// already held (+0x5E, 0x00414636: [`paragon_core::app::platform::Platform::hold_cursor`]), and [`release_cursor`] (slot 14,
/// 0x00414700).
pub(super) fn hold_cursor(
    game: &mut GameCamera,
    hold: bool,
    platform: &paragon_core::app::platform::Platform,
    cursor: &mut Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    if !hold {
        release_cursor(game, platform, cursor);
        return;
    }
    if !platform.hold_cursor(&mut game.cursor_held) {
        return;
    }
    for mut options in cursor.iter_mut() {
        options.visible = false;
        options.grab_mode = CursorGrabMode::Locked;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::input::bindings::{NO_CURSOR_POINT, held_cursor_point};

    /// A world with the camera (`held` its +0x5E) and a primary window's cursor (no device: the window is a plain entity).
    fn world(held: bool, options: CursorOptions) -> (World, Entity) {
        let mut world = World::new();
        world.insert_resource(GameCamera {
            cursor_held: held,
            ..GameCamera::default()
        });
        let window = world.spawn((Window::default(), options, PrimaryWindow)).id();
        (world, window)
    }

    /// The platform's clip state: `clipped` its +0x5D.
    fn platform(clipped: bool) -> paragon_core::app::platform::Platform {
        paragon_core::app::platform::Platform {
            full_screen: clipped,
            clipped,
        }
    }

    fn hold_with(world: &mut World, hold: bool, platform: paragon_core::app::platform::Platform) {
        world
            .run_system_once(
                move |mut game: ResMut<GameCamera>, mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>| {
                    hold_cursor(&mut game, hold, &platform, &mut cursor);
                },
            )
            .unwrap();
    }

    fn hold(world: &mut World, hold: bool) {
        hold_with(world, hold, platform(false));
    }

    fn release(world: &mut World, platform: paragon_core::app::platform::Platform) {
        world
            .run_system_once(
                move |mut game: ResMut<GameCamera>, mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>| {
                    release_cursor(&mut game, &platform, &mut cursor);
                },
            )
            .unwrap();
    }

    fn free() -> CursorOptions {
        CursorOptions {
            visible: true,
            grab_mode: CursorGrabMode::None,
            ..default()
        }
    }

    /// `HoldCursor` 0x00414630 with +0x5E already set jumps to the end (0x00414636-0x0041463A): no clip, no
    /// ShowCursor, nothing written.
    #[test]
    fn holding_a_held_cursor_does_nothing() {
        let (mut world, window) = world(true, free());
        hold(&mut world, true);
        assert!(world.resource::<GameCamera>().cursor_held);
        let options = world.get::<CursorOptions>(window).unwrap();
        assert!(options.visible);
        assert_eq!(options.grab_mode, CursorGrabMode::None);
    }

    /// 0x004146F4: the hold marks the cursor held (+0x5E = 1).
    #[test]
    fn holding_marks_the_cursor_held() {
        let (mut world, _) = world(false, free());
        hold(&mut world, true);
        assert!(world.resource::<GameCamera>().cursor_held);
    }

    /// 0x004146A8-0x004146C3: `ClipCursor` to a 1 x 1 rect at the cursor's place, winit's Locked.
    #[test]
    fn the_held_cursor_is_clipped_to_its_pixel() {
        let (mut world, window) = world(false, free());
        hold(&mut world, true);
        assert_eq!(
            world.get::<CursorOptions>(window).unwrap().grab_mode,
            CursorGrabMode::Locked
        );
    }

    /// 0x004146EC-0x004146EE: `ShowCursor(FALSE)`.
    #[test]
    fn the_held_cursor_is_hidden() {
        let (mut world, window) = world(false, free());
        hold(&mut world, true);
        assert!(!world.get::<CursorOptions>(window).unwrap().visible);
    }

    /// 0x004146C9-0x004146E7: `SetHeldCursorPoint` (0x0087DF00) given (-1, -1); the device's point reads that for as
    /// long as the hold lasts, whatever the window's cursor (`OnWindowMessage`'s WM_MOUSEMOVE, `held_cursor_point`).
    #[test]
    fn the_held_cursors_point_reads_minus_one() {
        let (mut world, _) = world(false, free());
        assert_eq!(
            held_cursor_point(world.resource::<GameCamera>().cursor_held, Some((640, 360))),
            (640, 360)
        );
        hold(&mut world, true);
        let held = world.resource::<GameCamera>().cursor_held;
        assert_eq!(held_cursor_point(held, Some((640, 360))), NO_CURSOR_POINT);
        assert_eq!(NO_CURSOR_POINT, (-1, -1));
    }

    /// The hold and its release (`ReleaseCursor` 0x00414700) with no platform clip (+0x5D clear): `ClipCursor(NULL)`, the
    /// cursor shown, the hold gone, the point the client's again; a second hold after it holds again.
    #[test]
    fn a_released_hold_frees_the_cursor_and_can_be_held_again() {
        let (mut world, window) = world(false, free());
        hold(&mut world, true);
        release(&mut world, platform(false));
        assert!(!world.resource::<GameCamera>().cursor_held);
        let options = world.get::<CursorOptions>(window).unwrap();
        assert!(options.visible);
        assert_eq!(options.grab_mode, CursorGrabMode::None);
        assert_eq!(held_cursor_point(false, Some((640, 360))), (640, 360));
        hold(&mut world, true);
        let options = world.get::<CursorOptions>(window).unwrap();
        assert!(!options.visible);
        assert_eq!(options.grab_mode, CursorGrabMode::Locked);
    }

    /// `ReleaseCursor` 0x00414700 with the platform's clip set (+0x5D): `ClipCursor(+0x34)`, the window's client area,
    /// winit's Confined, and the cursor shown.
    #[test]
    fn a_release_with_the_platforms_clip_confines_the_shown_cursor() {
        let (mut world, window) = world(false, free());
        hold_with(&mut world, true, platform(true));
        release(&mut world, platform(true));
        assert!(!world.resource::<GameCamera>().cursor_held);
        let options = world.get::<CursorOptions>(window).unwrap();
        assert!(options.visible);
        assert_eq!(options.grab_mode, CursorGrabMode::Confined);
    }

    /// The orbit's end through the hold's own call (`hold` false) is the same release: the clip given back.
    #[test]
    fn letting_the_hold_go_is_the_release() {
        let (mut world, window) = world(false, free());
        hold_with(&mut world, true, platform(true));
        hold_with(&mut world, false, platform(true));
        let options = world.get::<CursorOptions>(window).unwrap();
        assert!(options.visible);
        assert_eq!(options.grab_mode, CursorGrabMode::Confined);
    }

    /// `ReleaseCursor` with +0x5E clear does nothing (0x00414703): a cursor the orbit never held keeps its grab and
    /// visibility.
    #[test]
    fn releasing_a_cursor_not_held_leaves_the_window_alone() {
        let hidden = CursorOptions {
            visible: false,
            grab_mode: CursorGrabMode::Locked,
            ..default()
        };
        let (mut world, window) = world(false, hidden);
        release(&mut world, platform(true));
        let options = world.get::<CursorOptions>(window).unwrap();
        assert!(!options.visible);
        assert_eq!(options.grab_mode, CursorGrabMode::Locked);
    }
}
