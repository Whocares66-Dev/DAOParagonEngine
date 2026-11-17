//! Cutscenes: a `.cut` file played against the world, a list of actors each with timed actions on one clock (DAOLib
//! dev/CUTSCENES.md). A script's cutscene plays in game mode 5; a conversation line's staged cut plays inside the dialogue
//! mode, which drives it. Both are one player.
//!
//! The mechanisms, in the order a cut goes through them:
//! - [`cutscene_mode`]: game mode 5 (`GameModeCutscene`): the cut a script asked for handed in, the skip, the subtitle, the
//!   finish and the leave that runs the end script.
//! - [`cutscene_player`]: the player (`CutscenePlayer`): made or refused, started, updated on its [`clock`], skipped, and
//!   at its end where each bound object is left.
//! - [`actor_list`]: the actors as the player lists them: which are kept, bound and stepped in what order, the henchman's
//!   actions, the times a step visits.
//! - [`player`]: which object an actor's tag binds, what a step starts of the sounding actions, and the actors' small rules.
//! - [`step`]: one step of the actors (`CutscenePlayer::Step` down to each action's `Update`), over [`actor`],
//!   [`actions`], [`curve`], [`actor_gads`], [`actor_realign`], [`follower_ani_hack`] and [`shake`].
//!
//! No engine in it: the app (crates/paragon/src/conversation/cutscene.rs) holds the actors' models, clips, voices and the
//! camera, and calls in.

use crate::math::Quat;
use crate::math::Vec2;
use crate::math::Vec3;

pub mod actions;
pub mod actor;
pub mod actor_gads;
pub mod actor_list;
pub mod actor_realign;
pub mod clock;
#[cfg(test)]
mod contract_tests;
pub mod curve;
pub mod cutscene_mode;
pub mod cutscene_player;
pub mod follower_ani_hack;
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
}
