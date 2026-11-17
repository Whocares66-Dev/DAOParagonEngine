//! A cutscene's rules, as `CutscenePlayer` and `EC::Cutscene::Actor` decide them (DAOLib dev/CUTSCENES.md): the 27 kinds of
//! action the file can hold, when an action is live, the steps' times, a curve's slope, and how a cut's tags name the party.
//! No engine in it; the app (crates/paragon/src/conversation/cutscene.rs) keeps the actors' models, the camera and the
//! systems, and should call these in place of its own copies (the wiring is in the batch report).

use crate::math::Quat;
use crate::math::Vec2;
use crate::math::Vec3;

pub mod actions;
pub mod actor;
pub mod actor_gads;
pub mod actor_realign;
pub mod curve;
pub mod cut_player;
pub mod follower_ani_hack;
pub mod keep_out;
pub mod player;
pub mod shake;
pub mod step;
#[cfg(test)]
pub(crate) mod tests_support;

/// `ForScript_StringToInt`: `_wcstol(str, &end, 0)` (0x004C0975), the one parse of the script world (`vm::strings::wcstol`): the C
/// blanks alone skipped, a sign, the base from the prefix, as far as the digits go, 0 for none, the type's end on overflow.
pub use crate::scripting::strings::wcstol as string_to_int;

/// An action is live this far past its interval (0x00B10B98).
pub const NEAR: f32 = 1e-4;
/// The frames a second of a file with none (`CutsceneFPS` default, 0x007E1910).
pub const DEFAULT_FPS: u32 = 30;

/// The heading a velocity gives (`Vector::ToAngle` 0x004EE570: degrees, 0 along +y, counter-clockwise), which
/// `ActionOrientationFollowsCurve` (0x007CFD60) turns its actor to.
pub fn heading_degrees(velocity: Vec2) -> f32 {
    velocity.extend(0.0).to_angle()
}

/// The seconds the conversation's camera offset fades over at the start of a line's cut (`UpdateBetweenCategories`
/// 0x007D8816..0x007D8904: `1 - t / 3` while `t <= 3`).
pub const OFFSET_FADE: f32 = 3.0;

/// The conversation camera's incoming offset still left at the cut's time `t` (category 50's crossing, once per step): the
/// offset the cut began with faded by `1 - t / 3` while `t <= 3`, zero past it.
pub fn faded_offset(incoming: Vec3, t: f32) -> Vec3 {
    if t <= OFFSET_FADE {
        let k = 1.0 - t / OFFSET_FADE;
        Vec3::new(incoming.x * k, incoming.y * k, incoming.z * k)
    } else {
        Vec3::ZERO
    }
}

/// A turn of a yaw about z, a pitch about x and a roll about y, in degrees, in that order (`FromYawPitchRoll` 0x004EE200).
pub fn euler(yaw: f32, pitch: f32, roll: f32) -> Quat {
    Quat::from_yaw_pitch_roll(yaw, pitch, roll)
}

/// The share of the screen's height each bar takes, in percent, for a window's aspect.
pub fn letterbox(aspect: f32) -> f32 {
    ((1.0 - aspect / (16.0 / 9.0)) * 50.0).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The conversation camera's incoming offset fades out over the cut's first three seconds.
    #[test]
    fn the_incoming_offset_fades_over_three_seconds() {
        assert_eq!(faded_offset(Vec3::new(3.0, 0.0, 0.0), 0.0), Vec3::new(3.0, 0.0, 0.0));
        assert_eq!(faded_offset(Vec3::new(3.0, 0.0, 0.0), 1.5), Vec3::new(1.5, 0.0, 0.0));
        assert_eq!(faded_offset(Vec3::new(3.0, 0.0, 0.0), 3.1), Vec3::ZERO);
    }
}

#[cfg(test)]
mod euler_tests {
    use super::*;
    use crate::conversation::cutscene::cut_player::Clock;

    /// `FromYawPitchRoll` (0x004EE200): the yaw about z, then the pitch about x, then the roll about y.
    #[test]
    fn euler_is_the_exes_yaw_pitch_roll() {
        let (yaw, pitch, roll) = (30.0f32, 20.0f32, 10.0f32);
        let by_axes = Quat::from_axis_angle(Vec3::Z, yaw.to_radians())
            * Quat::from_axis_angle(Vec3::X, pitch.to_radians())
            * Quat::from_axis_angle(Vec3::Y, roll.to_radians());
        let v = Vec3::new(1.0, 2.0, 3.0);
        let got = euler(yaw, pitch, roll).rotate(v);
        assert!((got - by_axes.rotate(v)).length() < 1e-5, "{got:?}");
    }

    /// 0x007E1AEB: the rate read defaults to 30 frames a second, so a file without one runs a second in 30 frames: frame 29
    /// is not the last, frame 30 is.
    #[test]
    fn load_0x007e1910_a_file_without_a_rate_runs_at_30_frames_a_second() {
        assert_eq!(DEFAULT_FPS, 30);
        let mut clock = Clock::new(DEFAULT_FPS as f32, 1.0);
        clock.update(0.0);
        clock.update(0.0);
        clock.update(0.96);
        assert!(!clock.ended, "frame 29 of 30");
        clock.update(0.04);
        assert!(clock.ended);
        assert!((clock.t - 1.0).abs() < 1e-6);
    }
}
