//! Placement and lunge flags, and easing toward their targets.

use super::{GobClip, RootMotion};
use crate::math::{Quat, Vec3};

impl<C> RootMotion<C> {
    /// A record whose last play held no clip, then lunged ([`Self::play`] with none, then [`Self::start_lunge`]).
    pub fn lunge(place: Vec3, orientation: Vec3, target: Vec3, end_ms: i32, rate: f32) -> Self
    where
        C: GobClip,
    {
        let mut motion = Self::default();
        motion.play(None, place, orientation, rate);
        motion.start_lunge(target, end_ms);
        motion
    }

    /// `CCCreature::StartRootMotionLunge` (0x006A3C50) after a swing's play: the target the attacker's ring place
    /// (+0x50), the ease-position byte +0x68 and the run-without-a-clip byte +0x6A set, the end `end_ms` (+0x64). The
    /// clip held, its time, the place and the rate stay the play's. `RootMotion::Update` (0x00A65ED0) eases the place
    /// toward the target by the share of the time left and, with no clip, answers that place; `ApplyRootMotion`
    /// (0x006A3150) steps the creature there. The flags last until the command's end (`EndShared`).
    pub fn start_lunge(&mut self, target: Vec3, end_ms: i32) {
        self.target = Some(target);
        self.target_yaw = None;
        self.end_ms = end_ms;
        self.no_clip = true;
    }

    /// `CCCreature::IsRootMotionLunging` (0x006A3CB0): the run-without-a-clip byte +0x6A.
    pub fn is_lunging(&self) -> bool {
        self.no_clip
    }

    /// The run-without-a-clip byte +0x6A set alone, as `DisableControllerCollision` (0x006A0DF0, at 0x006A0DFB) sets
    /// it.
    pub fn run_without_clip(&mut self) {
        self.no_clip = true;
    }

    /// The root motion of a victim's clip, its output stepped by the movement controller: eased to the placement's
    /// `target` place and `yaw` (degrees, +0x60), where it has them, by `end_ms` (`ApplyAnimationPlacement` 0x007A3370:
    /// +0x50 with +0x68, +0x60 with +0x69, +0x64).
    pub fn placed(mut self, target: Option<Vec3>, yaw: Option<f32>, end_ms: i32) -> Self {
        self.place_toward(target, yaw, end_ms);
        self
    }

    /// Part of `ApplyAnimationPlacement` (0x007A3370), its record: the target place (+0x50 with +0x68) where the
    /// placement gives one (0x007A3381), the yaw (+0x60 with +0x69) where it gives one (0x007A3398), and always the end
    /// time (+0x64); a target it does not give is left as it was (a lunge's place, an earlier placement's yaw).
    pub fn place_toward(&mut self, target: Option<Vec3>, yaw: Option<f32>, end_ms: i32) {
        // SetRootMotionTargetPosition (0x00695720) and SetRootMotionTargetYaw
        // (0x00695750) each set their own value and presence flag independently.
        self.target = target.or(self.target);
        self.target_yaw = yaw.or(self.target_yaw);
        self.end_ms = end_ms;
    }

    /// Names the row of the clip held (the clip's +0xC: what `ClearTransition` 0x00A6A2B0 compares with the transition
    /// The placement's end time (+0x64), ms: the time the ease toward the target ends at.
    pub fn end_ms(&self) -> i32 {
        self.end_ms
    }

    /// `EndShared`'s `animation +0xE8..+0xEA = 0` (0x00746AE8 region): the flags +0x68..+0x6A off, so the place and the
    /// yaw stop easing to the target and a lunge's update stops; the clip held, its time and the place reached stay
    /// (the app's movement/command_end.rs runs it at a command's end).
    pub fn clear_flags(&mut self) {
        self.target = None;
        self.target_yaw = None;
        self.no_clip = false;
    }

    /// `CCCreature::ClearRootMotionFlags` (0x006A3CD0), which `Commands::AttackEnd` (0x00746B30, at 0x00746B7E) runs
    /// before `EndShared`: the animation's (vtable +0x60 of the creature's +0x70, none answered doing nothing)
    /// +0xE8..+0xEA zeroed, the three flags +0x68..+0x6A ([`Self::clear_flags`]), and its +0xE4, the placement's end
    /// time (+0x64); the clip held, its time and the place reached stay.
    pub fn clear_root_motion_flags(&mut self) {
        self.clear_flags();
        self.end_ms = 0;
    }
}

/// What is left at or under which `RootMotion::Update` (0x00A65ED0) eases no further: the float 1e-6 at 0x00B59720,
/// compared with the distance left to the target place at 0x00A65F92 (metres) and with the turn left to the target yaw
/// at 0x00A66072 (degrees).
pub(super) const ROOT_EASE_EPSILON: f32 = 1e-6;

/// One update's lerp of a place toward its target (`RootMotion::Update` 0x00A65ED0 with the place flag +0x68): while
/// the time is before the end, the share of what is left that this step's `ms` is of the time left, at most 1
/// (0x00A65F4C- 0x00A65F67). The distance left is `Vector3::Magnitude` (0x00451990) of the target less the place; at or
/// under [`ROOT_EASE_EPSILON`] (or NaN: `TEST AH, 5` / `JP` at 0x00A65FA1) the place stays, else it goes along the
/// difference's `Vector3::Normalized` (0x00451A30) by the distance times the share (0x00A65FB5-0x00A65FFB). A
/// difference whose squared length is 1e-6 or less normalizes to (1, 0, 0), so a place within a millimetre of its
/// target is stepped along +x.
pub(super) fn lerp_toward(from: Vec3, target: Vec3, ms: i32, time_ms: i32, end_ms: i32) -> Vec3 {
    let Some(share) = ease_share(ms, time_ms, end_ms) else {
        return from;
    };
    let left = target - from;
    let distance = left.length();
    if distance.is_nan() || distance <= ROOT_EASE_EPSILON {
        return from;
    }
    from + left.normalized() * (distance * share)
}

/// The same for the turn (`RootMotion::Update` 0x00A65ED0 with the yaw flag +0x69): the root motion's orientation
/// `from` (+0x10) eased toward the target yaw `target` (+0x60, degrees) by the share. The turn left is
/// `Quaternion::Yaw` (0x004EE310) of `FromYawPitchRoll(target)` times `from`'s conjugate (`Quaternion::Multiply`
/// 0x004CB640, `Conjugate`), the shorter way; at or under [`ROOT_EASE_EPSILON`] degrees (0x00A66072) `from` stays, else
/// it is made `FromYawPitchRoll` (0x004EE200) of `from`'s yaw plus that share of the turn left, its pitch and roll
/// dropped.
pub(super) fn lerp_yaw(from: Quat, target: f32, ms: i32, time_ms: i32, end_ms: i32) -> Quat {
    let Some(share) = ease_share(ms, time_ms, end_ms) else {
        return from;
    };
    let left = (Quat::from_yaw_pitch_roll(target, 0.0, 0.0) * from.conjugate()).yaw();
    if left.abs() <= ROOT_EASE_EPSILON {
        return from;
    }
    Quat::from_yaw_pitch_roll(left * share + from.yaw(), 0.0, 0.0)
}

fn ease_share(ms: i32, time_ms: i32, end_ms: i32) -> Option<f32> {
    (time_ms < end_ms).then(|| (ms as f32 / (end_ms - time_ms) as f32).min(1.0))
}

/// The orientation `CCCreature::ApplyRootMotion` (0x006A3150) sets (`CCObject::SetOrientation`, the call at
/// 0x006A34F9): the vector's z zeroed (`FLDZ` at 0x006A34CF) and `Vector3::Normalized` (0x00451A30, the call at
/// 0x006A34E2) of it, so the creature turns about the vertical only, and one with no ground length faces (1, 0, 0).
pub fn applied_orientation(orientation: Vec3) -> Vec3 {
    Vec3::new(orientation.x, orientation.y, 0.0).normalized()
}

/// `CCObject::SetPosition` without the controller (0x006A3150's `+0x420` set branch): the root motion's x and y at the
/// ground's z, whatever z the clip's translation gives (the new z is the ground under the place before the step).
pub fn plain_placement(place: Vec3, ground_z: f32) -> Vec3 {
    Vec3::new(place.x, place.y, ground_z)
}
