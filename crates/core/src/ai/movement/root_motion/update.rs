//! The root motion clock and the pose it produces each frame.

use super::super::ms_seconds;
use super::clip::{rotation, translation, translation_ms};
use super::placement::{lerp_toward, lerp_yaw};
use super::{GobClip, RootMotion, length_ms, scaled};
use crate::math::{Quat, Vec3};

/// What one update of the root motion gives the creature.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// The place it is to be stepped to (the update's first out-parameter), none where it gives none (a lunge whose
    /// ease is off).
    pub place: Option<Vec3>,
    /// Its orientation vector (`Quaternion::GetYAxis` 0x004CBD30 of the turn, the update's second out-parameter), none
    /// where it gives none.
    pub orientation: Option<Vec3>,
    /// The clip ran out this update (its time past `GetLengthMs`): the root motion is reset after this last pose
    /// (`RootMotion::Reset` 0x00A65CF0 at the update's end).
    pub ended: bool,
}

impl<C: GobClip> RootMotion<C> {
    /// The pose at the clip's time: `AnimClip::GetRootTranslation` (0x00A39260), the place plus the gob translation
    /// turned by the frame (a placement's yaw where +0x69 is set, 0x00A660A1) and scaled, and `GetRootRotation`
    /// (0x00A39300), the y axis of the gob rotation times the base (`Quaternion::Multiply` 0x004CB640 with the gob as a
    /// and the base as b, pushed at 0x00A393F0 to 0x00A393FC), the gob's yaw, pitch and roll scaled by the yaw scale
    /// where that is not 1.
    pub(super) fn root_pose(&self, clip: &C) -> (Vec3, Vec3) {
        let frame = match self.target_yaw {
            Some(yaw) => Quat::from_yaw_pitch_roll(yaw, 0.0, 0.0),
            None => self.frame,
        };
        let seconds = ms_seconds(self.time_ms);
        let place = self.place + frame.rotate(translation(clip, seconds)) * self.translation_scale;
        let gob = rotation(clip, seconds);
        let gob = if self.yaw_scale == 1.0 {
            gob
        } else {
            scaled(gob, self.yaw_scale)
        };
        (place, (gob * self.base).y_axis())
    }

    /// `RootMotion::Rebase` (0x00A661E0) with the creature's place `at` (0x006A3150's call from `SyncAlign::SetRate`
    /// 0x007C1690 for a negative rate): with a clip held, the place is moved so that the clip's translation at its
    /// time, turned by the base (+0x10, `RotateVector` 0x004CB6D0) and scaled, ends at `at`; with none, nothing.
    pub fn rebase(&mut self, at: Vec3) {
        let Some(clip) = self.clip.as_ref() else { return };
        self.place = at - self.base.rotate(translation_ms(clip, self.time_ms)) * self.translation_scale;
    }

    /// One update over the creature's whole `ms` (`ApplyRootMotion` 0x006A3150's `ftol(dt x 1000)`): the controller's
    /// turn added first where the clip does not turn by itself (0x006BBA83); then `RootMotion::Update` (0x00A65ED0). A
    /// step `ftol(ms x rate)` under 1 does nothing (none answered). The time goes on by the step; with a clip or the
    /// no-clip byte, before the placement's end the place and the base are eased toward the target's by the share `ms /
    /// (end - time)` (at most 1); with a clip, the time is held at the clip's length and the pose is the clip's
    /// ([`Self::root_pose`]), the root motion done once the time ran past it; with none, the place (ease on) and the
    /// base's y axis (yaw ease on).
    pub fn update(&mut self, ms: i32) -> Option<Pose> {
        let turn = std::mem::take(&mut self.turn);
        if !self.turns && turn != 0.0 {
            self.add_rotation(Quat::from_yaw_pitch_roll(turn, 0.0, 0.0));
        }
        let step = root_motion_update(ms, self.rate * self.time_scale)?;
        self.time_ms += step.step_ms;
        if !self.runs() {
            return Some(Pose {
                place: None,
                orientation: None,
                ended: false,
            });
        }
        if let Some(target) = self.target {
            self.place = lerp_toward(self.place, target, step.lerp_ms, self.time_ms, self.end_ms);
        }
        if let Some(yaw) = self.target_yaw {
            self.base = lerp_yaw(self.base, yaw, step.lerp_ms, self.time_ms, self.end_ms);
        }
        let Some(clip) = self.clip.as_ref() else {
            return Some(Pose {
                place: self.target.map(|_| self.place),
                orientation: self.target_yaw.map(|_| self.base.y_axis()),
                ended: false,
            });
        };
        let length = length_ms(clip);
        let ran_out = length < self.time_ms;
        if ran_out {
            self.time_ms = length;
        }
        let (place, orientation) = self.root_pose(clip);
        if ran_out {
            self.reset();
        }
        Some(Pose {
            place: Some(place),
            orientation: Some(orientation),
            ended: ran_out,
        })
    }
}

/// A clip's root motion step in whole milliseconds (`RootMotion::Update` 0x00A65ED0 at its entry: `ftol(ms x [+0x30] x
/// [+0x6C])` of the integer `ms` `ApplyRootMotion` (0x006A3150, `ftol(dt x 1000)`) gave it, the play rate and the
/// second rate `rate` is the product of). Under 1 the update does nothing; the clip's time (+0x3C, an integer) goes on
/// by this.
pub fn root_step_ms(ms: i32, rate: f32) -> i32 {
    (ms as f32 * rate) as i32
}

/// What one `RootMotion::Update` (0x00A65ED0) takes of its integer `ms`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RootUpdate {
    /// The clip's time goes on by this: `ftol(ms x rate)` ([`root_step_ms`], 0x00A65F0F).
    pub step_ms: i32,
    /// The numerator of the lerps' share (`FIDIV` at 0x00A65F4C): the `ms` as given, which the x87 stack still holds
    /// after the `ftol` took the scaled step off its top (0x00A65EF0 `FLD ST0`, 0x00A65EF8 `FMULP`, 0x00A65F0D `FXCH`,
    /// 0x00A65F0F), not the step: a rate under or over 1 does not change how fast a placement is eased to its target.
    pub lerp_ms: i32,
}

/// The update's step and the lerps' ms, or none for a step under 1, which returns at once (0x00A65F16).
pub(super) fn root_motion_update(ms: i32, rate: f32) -> Option<RootUpdate> {
    let step_ms = root_step_ms(ms, rate);
    (step_ms >= 1).then_some(RootUpdate { step_ms, lerp_ms: ms })
}
