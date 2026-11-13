//! The orbit (issue #335): the cursor held while the mouse's drag lasts. The drag and the turn keys through the engine's lag are
//! `paragon_core::camera`'s ([`lag`](paragon_core::camera::lag), `Camera::orbit_frame`); the reading is kept here.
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
//! The camera runs on the frame's real time, the game's pause not stopping it: vanilla orbits while paused (Eluvian,
//! 2026-10-30; inferred that the manager's clock is the frame's, not read).

use super::GameCamera;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};

/// The window's cursor hidden and clipped where it is while the orbit lasts, and given back after (PlatformWin32 slots
/// 13 and 14, 0x00414630 and 0x00414700; winit's Locked is the same 1 x 1 clip at the cursor's place).
/// `Eclipse::PlatformWin32::ReleaseCursor` (slot 14, 0x00414700): the hold let go, the cursor shown and free again; nothing
/// when it is not held (+0x5E, 0x00414703).
pub(crate) fn release_cursor(game: &mut GameCamera, cursor: &mut Query<&mut CursorOptions, With<PrimaryWindow>>) {
    hold_cursor(game, false, cursor);
}

pub(super) fn hold_cursor(
    game: &mut GameCamera,
    hold: bool,
    cursor: &mut Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    if game.cursor_held == hold {
        return;
    }
    game.cursor_held = hold;
    for mut options in cursor.iter_mut() {
        options.visible = !hold;
        options.grab_mode = if hold {
            CursorGrabMode::Locked
        } else {
            CursorGrabMode::None
        };
    }
}
