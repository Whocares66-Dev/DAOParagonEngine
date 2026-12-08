//! Gob track sampling and rotation scaling.

use super::super::ms_seconds;
use crate::ai::ai_slice::MS_PER_SECOND;
use crate::math::{Quat, Vec3};
use std::sync::Arc;

/// A clip's gob track as the root motion reads it (`AnimClip`, the `.gad`): its length and its root's translation and
/// rotation at a time. The app's is the install's `.gad`.
pub trait GobClip {
    /// The clip's length in seconds (the `.gad`'s field 4009).
    fn length(&self) -> f32;
    /// `AnimClip::GetGobTranslation` (0x00A390F0): the root's translation `seconds` into the clip, none without a
    /// track.
    fn translation_at(&self, seconds: f32) -> Option<Vec3>;
    /// `AnimClip::GetGobRotation` (0x00A38F70): the root's rotation `seconds` into the clip, none without a track.
    fn rotation_at(&self, seconds: f32) -> Option<Quat>;
}

/// The clip a creature's record holds: the host's gob track behind a shared handle, so that the record lives in the
/// world.
#[derive(Clone)]
pub struct Clip(pub Arc<dyn GobClip + Send + Sync>);

impl std::fmt::Debug for Clip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Clip({} s)", self.0.length())
    }
}

impl GobClip for Clip {
    fn length(&self) -> f32 {
        self.0.length()
    }
    fn translation_at(&self, seconds: f32) -> Option<Vec3> {
        self.0.translation_at(seconds)
    }
    fn rotation_at(&self, seconds: f32) -> Option<Quat> {
        self.0.rotation_at(seconds)
    }
}

/// `AnimClip::GetLengthMs` (0x00A38ED0): the clip's length in whole milliseconds, times the double 1000.0 at 0x00AEBC00
/// ([`MS_PER_SECOND`]) then `ftol`. The product is the double's (`FMUL double` at 0x00A38F0B), exact before the
/// truncation, so no length a float step under a millisecond rounds up to it.
pub fn length_ms(clip: &impl GobClip) -> i32 {
    (f64::from(clip.length()) * f64::from(MS_PER_SECOND)) as i32
}

/// The gob translation at `ms` (`GetGobTranslation` 0x00A390F0 with the clip's whole milliseconds), zero without a
/// track (the caller's zeroed vector, 0x00A39286).
pub(super) fn translation_ms(clip: &impl GobClip, ms: i32) -> Vec3 {
    translation(clip, ms_seconds(ms))
}

/// The gob rotation at `ms` (`GetGobRotation` 0x00A38F70), the identity without a track (the caller's (0, 0, 0, 1)).
pub(crate) fn rotation_ms(clip: &impl GobClip, ms: i32) -> Quat {
    rotation(clip, ms_seconds(ms))
}

pub(super) fn translation(clip: &impl GobClip, seconds: f32) -> Vec3 {
    clip.translation_at(seconds).unwrap_or(Vec3::ZERO)
}

pub(super) fn rotation(clip: &impl GobClip, seconds: f32) -> Quat {
    clip.rotation_at(seconds).unwrap_or(Quat::IDENTITY)
}

/// `AnimClip::HasGobYaw` (0x00A394F0, from `UpdateMovement` 0x006BBA83): the yaw (`Quaternion::Yaw` 0x004EE310, called
/// at 0x00A39528) of the gob rotation sampled at the clip's length in ms (`GetLengthMs` 0x00A38ED0, `GetGobRotation`
/// 0x00A38F70 at 0x00A3951A), with no first-key turn taken off, is above [`GOB_YAW_EPSILON`] in absolute value; false
/// where there is no rotation track or no key (0x00A39521).
pub(super) fn has_gob_yaw(clip: &impl GobClip) -> bool {
    clip.rotation_at(ms_seconds(length_ms(clip)))
        .is_some_and(rotation_turns)
}

/// The turn a rotation makes with its yaw, pitch and roll each scaled by `scale` (`Quaternion::Yaw` 0x004EE310, `Pitch`
/// 0x004EE370, `Roll` 0x004EE420, then `FromYawPitchRoll` 0x004EE200), as `SetYawScale` (0x00A65D10) and
/// `GetRootRotation` (0x00A39300) make it.
pub(super) fn scaled(rotation: Quat, scale: f32) -> Quat {
    Quat::from_yaw_pitch_roll(
        rotation.yaw() * scale,
        rotation.pitch() * scale,
        rotation.roll() * scale,
    )
}

/// The yaw (degrees) at or under which a clip does not turn: the float at 0x00B58C98 `HasGobYaw` compares against
/// (0x00A3953A).
const GOB_YAW_EPSILON: f32 = 1e-6;

/// The comparison of `HasGobYaw` on a sampled rotation (x, y, z, w): its yaw's absolute value above the epsilon
/// (0x00A39540).
pub(super) fn rotation_turns(rotation: crate::math::Quat) -> bool {
    rotation.yaw().abs() > GOB_YAW_EPSILON
}
