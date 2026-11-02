//! The orbit (issue #335): the mouse's drag and the turn keys through the engine's lag, and the cursor held while it lasts.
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

use super::{GameCamera, MANAGER_STEP, SUBSTEP};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};

pub(super) const PITCH_MIN: f32 = 30.0;
pub(super) const PITCH_MAX: f32 = 150.0;
/// The orbit's lag: v += (60 rate - 20 v) h; a mickey's rate is dx x sensitivity x 0.04 x 0.05 / dt, at most 20.
const ORBIT_GAIN: f32 = 60.0;
const ORBIT_DAMP: f32 = 20.0;
pub(super) const MICKEY: f32 = 0.04 * 0.05;
pub(super) const ORBIT_RATE_MAX: f32 = 20.0;
/// Home and End: the tilt's rate (0x00AE7128).
pub(super) const TILT_KEY_RATE: f32 = 0.4;

/// The orbit's lag over the frame (at most the manager's 0.15 s) in substeps of at most 15 ms: v += (60 rate - 20 v)
/// h, then the angle by v h; the angle's change back.
pub(super) fn lag(speed: &mut f32, rate: f32, dt: f32) -> f32 {
    let dt = dt.min(MANAGER_STEP);
    let steps = (dt / SUBSTEP).ceil().max(1.0);
    let h = dt / steps;
    let mut moved = 0.0;
    for _ in 0..steps as u32 {
        *speed += (ORBIT_GAIN * rate - ORBIT_DAMP * *speed) * h;
        moved += *speed * h;
    }
    moved
}

/// The window's cursor hidden and clipped where it is while the orbit lasts, and given back after (PlatformWin32 slots
/// 13 and 14, 0x00414630 and 0x00414700; winit's Locked is the same 1 x 1 clip at the cursor's place).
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The yaw a drag of `mickeys` turns, spread over `frames` frames of `dt`, then left to settle.
    fn turned(mickeys: f32, frames: u32, dt: f32) -> f32 {
        let mut speed = 0.0;
        let mut angle = 0.0;
        for k in 0..frames + 200 {
            let d = if k < frames { mickeys / frames as f32 } else { 0.0 };
            let rate = (d * MICKEY / dt).clamp(-ORBIT_RATE_MAX, ORBIT_RATE_MAX);
            angle += lag(&mut speed, rate, dt);
        }
        angle
    }

    #[test]
    fn a_mickey_turns_the_camera_0_006_radians_at_any_frame_rate() {
        for dt in [1.0 / 30.0, 1.0 / 60.0, 1.0 / 144.0] {
            for frames in [1, 7, 30] {
                let a = turned(60.0, frames, dt);
                assert!((a - 0.36).abs() < 1e-3, "{a} at dt {dt}, {frames} frames");
            }
        }
    }
}
