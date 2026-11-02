//! The player's steering as the exe computes it (`PlayerSteering`, #337): the pure parts of `drive_leader` (camera.rs).
//!
//! Read in DAOrigins.exe (GOG), with the address library's names:
//! - `PlayerSteering::ReadInput` 0x00763A00: each pressed way (W, S, E or D with the act button, Q or A with it) counts 1.0
//!   when the party runs (party +0x4A8), else the walk constant 0.5 (0x00AE7104); the result is (right - left, forward - back).
//! - 0x00763CD0 normalizes it (keeping the length, +0x20), eases it (0x00763850) and keeps it (+0x10) for the next frame; the
//!   length above 0.95 is the move's run flag (0x007636A0: `length > 0.95 && !backward`; the backward flag +0x24 is only ever
//!   cleared).
//! - 0x00763850 turns the direction toward the new one by at most 360 degrees a second (0x00C0D5B0), unless the two are 100
//!   degrees or more apart (0x00C0D5B4), or either is zero, or they are the same: then the new one at once.
//! - 0x007636A0 turns the direction into a heading by the camera's yaw (0x006C21C0); S is a direction 180 degrees from the
//!   camera's way, so the creature runs toward the camera and never backward.
//! - 0x00763CD0 also latches the player's camera turning (the act button with the mouse moving, or A or D); when it ends and the
//!   creature stands, with no command and no move (the mover's state +0xB20 is 0, `GetCurrentCommandType` 0x0073C600 is 0), and
//!   faces more than 90 degrees (0x00B00618) from the camera's way, it is turned to that way by command 0x29 (0x006ADE40 →
//!   0x006A22D0).

use bevy::math::Vec2;

/// The walk's scale of a pressed way (0x00AE7104); a run's is 1.0.
pub const WALK_SCALE: f32 = 0.5;
/// How fast the direction turns toward the new one, degrees a second (0x00C0D5B0).
pub const TURN_RATE: f32 = 360.0;
/// From this angle between the old direction and the new one the new one is taken at once, degrees (0x00C0D5B4).
pub const SNAP_ANGLE: f32 = 100.0;
/// The creature standing turns to the camera's way when it faces farther than this from it, degrees (0x00B00618).
pub const IDLE_TURN: f32 = 90.0;
/// A length above this runs (0x007636A0's test of +0x20).
pub const RUN_LENGTH: f32 = 0.95;

/// An angle wrapped into -180 to 180 degrees (`Angle::Wrap`).
pub fn wrap(angle: f32) -> f32 {
    let a = angle.rem_euclid(360.0);
    if a > 180.0 { a - 360.0 } else { a }
}

/// The engine's angle of a direction, degrees (`Vector::ToAngle` 0x004EE570): 0 along +y, counter-clockwise.
pub fn to_angle(v: Vec2) -> f32 {
    (-v.x).atan2(v.y).to_degrees()
}

/// The direction of an engine angle in degrees (`Vector::FromAngle`).
pub fn from_angle(degrees: f32) -> Vec2 {
    let a = degrees.to_radians();
    Vec2::new(-a.sin(), a.cos())
}

/// `PlayerSteering::ReadInput`: (right - left, forward - back) with each pressed way worth 1.0 when the party runs, else
/// [`WALK_SCALE`]. `ways` are forward, back, right, left.
pub fn scale(ways: [bool; 4], run: bool) -> Vec2 {
    let each = |on: bool| match (on, run) {
        (false, _) => 0.0,
        (true, true) => 1.0,
        (true, false) => WALK_SCALE,
    };
    let [forward, back, right, left] = ways;
    Vec2::new(each(right) - each(left), each(forward) - each(back))
}

/// 0x00763850: the direction `previous` (a unit vector, or zero) turned toward `new` (a unit vector, or zero) in `dt` seconds.
pub fn ease(previous: Vec2, new: Vec2, dt: f32) -> Vec2 {
    if new.length_squared() <= 0.0 || previous.length_squared() <= 0.0 {
        return new;
    }
    let dot = previous.dot(new);
    if dot <= SNAP_ANGLE.to_radians().cos() || dot >= 1.0 {
        return new;
    }
    let from = to_angle(previous);
    let turn = wrap(to_angle(new) - from);
    let most = TURN_RATE * dt;
    from_angle(from + turn.clamp(-most, most))
}

/// Whether a steering of this length (before it was normalized) runs.
pub fn runs(length: f32) -> bool {
    length > RUN_LENGTH
}

/// Whether a standing creature facing `facing` is turned to the camera's way `camera` (both engine degrees).
pub fn turns_to_camera(camera: f32, facing: f32) -> bool {
    wrap(camera - facing).abs() > IDLE_TURN
}

/// The latch of the player's camera turning (0x00763CD0, +0x3E), this frame: whether the creature is turned to the camera's
/// way now. Set while `turning`; once not, cleared, and with the facing `past` 90 degrees either the turn (when the creature
/// is not `moving`) or the latch set again, to ask next frame (the mover's state +0xB20 not 0). A command the creature holds
/// is asked by the caller and drops the turn, as 0x0073C600 does: the latch is cleared either way.
pub fn camera_latch(latch: &mut bool, turning: bool, past: bool, moving: bool) -> bool {
    if turning {
        *latch = true;
        return false;
    }
    if !std::mem::take(latch) || !past {
        return false;
    }
    if moving {
        *latch = true;
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_camera_latch_waits_for_the_creature_to_stand() {
        let mut latch = false;
        assert!(!camera_latch(&mut latch, false, true, false), "no latch, no turn");
        assert!(!camera_latch(&mut latch, true, true, false));
        assert!(latch);
        // Stopped turning while it still moves: the latch stays, and it turns once it stands.
        assert!(!camera_latch(&mut latch, false, true, true));
        assert!(latch);
        assert!(camera_latch(&mut latch, false, true, false));
        assert!(!latch);
        // Within 90 degrees: the latch simply ends.
        camera_latch(&mut latch, true, false, false);
        assert!(!camera_latch(&mut latch, false, false, true));
        assert!(!latch);
    }

    #[test]
    fn a_walk_counts_half_and_a_run_one() {
        assert_eq!(scale([true, false, false, false], false), Vec2::new(0.0, 0.5));
        assert_eq!(scale([true, false, false, false], true), Vec2::new(0.0, 1.0));
        assert_eq!(scale([false, true, true, false], false), Vec2::new(0.5, -0.5));
        assert_eq!(scale([true, true, false, false], true), Vec2::ZERO);
        assert_eq!(scale([false, false, true, true], false), Vec2::ZERO);
    }

    #[test]
    fn the_length_decides_the_gait() {
        // Walking, even a diagonal (0.707) walks; running, one way (1.0) and a diagonal (1.41) run.
        assert!(!runs(scale([true, false, false, false], false).length()));
        assert!(!runs(scale([true, false, true, false], false).length()));
        assert!(runs(scale([true, false, false, false], true).length()));
        assert!(runs(scale([true, false, true, false], true).length()));
    }

    #[test]
    fn angles_are_the_engines() {
        assert!((to_angle(Vec2::Y)).abs() < 1e-4);
        assert!((to_angle(Vec2::NEG_X) - 90.0).abs() < 1e-4);
        assert!((to_angle(Vec2::X) + 90.0).abs() < 1e-4);
        assert!((from_angle(90.0) - Vec2::NEG_X).length() < 1e-5);
        assert!((wrap(270.0) + 90.0).abs() < 1e-4);
    }

    #[test]
    fn a_turn_under_a_hundred_degrees_is_eased() {
        // 90 degrees to the right at 360 degrees a second: 18 degrees in 0.05 s.
        let eased = ease(Vec2::Y, Vec2::X, 0.05);
        assert!((to_angle(eased) + 18.0).abs() < 1e-3, "{}", to_angle(eased));
        // A small turn is reached in one step.
        let near = from_angle(-5.0);
        assert!((ease(Vec2::Y, near, 0.05) - near).length() < 1e-5);
        // Left too.
        let left = ease(Vec2::Y, Vec2::NEG_X, 0.05);
        assert!((to_angle(left) - 18.0).abs() < 1e-3);
    }

    #[test]
    fn a_turn_of_a_hundred_degrees_or_more_snaps() {
        let new = from_angle(100.0);
        assert!((ease(Vec2::Y, new, 0.01) - new).length() < 1e-5);
        let back = -Vec2::Y;
        assert_eq!(ease(Vec2::Y, back, 0.01), back);
        let under = from_angle(99.0);
        assert!((to_angle(ease(Vec2::Y, under, 0.01)) - 3.6).abs() < 1e-3);
    }

    #[test]
    fn nothing_before_or_after_is_taken_at_once() {
        assert_eq!(ease(Vec2::ZERO, Vec2::X, 0.01), Vec2::X);
        assert_eq!(ease(Vec2::X, Vec2::ZERO, 0.01), Vec2::ZERO);
        assert_eq!(ease(Vec2::X, Vec2::X, 0.01), Vec2::X);
    }

    #[test]
    fn the_idle_turn_is_past_ninety_degrees() {
        assert!(!turns_to_camera(0.0, 90.0));
        assert!(turns_to_camera(0.0, 91.0));
        assert!(!turns_to_camera(170.0, -170.0));
        assert!(turns_to_camera(-100.0, 100.0));
        assert!(turns_to_camera(0.0, -179.0));
    }
}
