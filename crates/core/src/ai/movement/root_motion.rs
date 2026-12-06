//! A clip's root motion (`RootMotion`, #353): while a start, stop or turn clip with a gob track plays, its gob channels place
//! and turn the creature, not the movement controller (DAOLib #287 reads the file; dev/ANIMATION.md, the reading of #351).
//!
//! The state is the exe's, field by field: the place it started from (+0), its base turn (+0x10, the yaw of the creature's
//! orientation as the clip began, `RootMotion::Start` 0x00A65BD0), the turn its translation is expressed in (+0x20, the base
//! with what the yaw scale adds to the clip's end turn, `SetYawScale` 0x00A65D10), the play rate (+0x30), the translation and
//! yaw scales (+0x34, +0x38), the clip's time in whole milliseconds (+0x3C), the clip (+0x40), a placement's target place and
//! yaw (+0x50, +0x60) with its end time (+0x64) and the three flags +0x68 (ease the place), +0x69 (ease the yaw) and +0x6A (run
//! with no clip, a lunge's), and the second rate +0x6C, the animation's time scale (0 while the animation is paused,
//! `AnimBase::SetAnimationPaused` 0x00A5D820). `RootMotion::Update` (0x00A65ED0) answers the creature's place and orientation vector; the app
//! steps the place through the creature's capsule (`ApplyRootMotion` 0x006A3150, vtable +0x11C) and turns the drawn model.
//!
//! One record a creature, never replaced (the exe's is by value at `AnimBase+0x80`): it lives on the creature
//! ([`crate::game::combat::CreatureData::root_motion`]) from its making, and every play writes into it. A play
//! (`RootMotion::Start` 0x00A65BD0, [`RootMotion::play`]) replaces the clip, its time, the place, the turn and the rate, and
//! leaves the placement's targets, its end time, the three flags and the pause; a swing's lunge
//! ([`RootMotion::start_lunge`], 0x006A3C50) sets its target and flags beside whatever clip is held.

use super::ms_seconds;
use crate::ai::ai_slice::MS_PER_SECOND;
use crate::math::{Quat, Vec3};
use std::sync::Arc;

/// A clip's gob track as the root motion reads it (`AnimClip`, the `.gad`): its length and its root's translation and
/// rotation at a time. The app's is the install's `.gad`.
pub trait GobClip {
    /// The clip's length in seconds (the `.gad`'s field 4009).
    fn length(&self) -> f32;
    /// `AnimClip::GetGobTranslation` (0x00A390F0): the root's translation `seconds` into the clip, none without a track.
    fn translation_at(&self, seconds: f32) -> Option<Vec3>;
    /// `AnimClip::GetGobRotation` (0x00A38F70): the root's rotation `seconds` into the clip, none without a track.
    fn rotation_at(&self, seconds: f32) -> Option<Quat>;
}

/// The clip a creature's record holds: the host's gob track behind a shared handle, so that the record lives in the world.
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

/// A creature's root motion record, as the world holds it.
pub type Record = RootMotion<Clip>;

/// `AnimClip::GetLengthMs` (0x00A38ED0): the clip's length in whole milliseconds, times the double 1000.0 at 0x00AEBC00
/// ([`MS_PER_SECOND`]) then `ftol`. The product is the double's (`FMUL double` at 0x00A38F0B), exact before the
/// truncation, so no length a float step under a millisecond rounds up to it.
pub fn length_ms(clip: &impl GobClip) -> i32 {
    (f64::from(clip.length()) * f64::from(MS_PER_SECOND)) as i32
}

/// The gob translation at `ms` (`GetGobTranslation` 0x00A390F0 with the clip's whole milliseconds), zero without a track (the
/// caller's zeroed vector, 0x00A39286).
fn translation_ms(clip: &impl GobClip, ms: i32) -> Vec3 {
    clip.translation_at(ms_seconds(ms)).unwrap_or(Vec3::ZERO)
}

/// The gob rotation at `ms` (`GetGobRotation` 0x00A38F70), the identity without a track (the caller's (0, 0, 0, 1)).
pub(crate) fn rotation_ms(clip: &impl GobClip, ms: i32) -> Quat {
    clip.rotation_at(ms_seconds(ms)).unwrap_or(Quat::IDENTITY)
}

/// `AnimClip::HasGobYaw` (0x00A394F0, from `UpdateMovement` 0x006BBA83): the yaw (`Quaternion::Yaw` 0x004EE310, called at
/// 0x00A39528) of the gob rotation sampled at the clip's length in ms (`GetLengthMs` 0x00A38ED0, `GetGobRotation` 0x00A38F70
/// at 0x00A3951A), with no first-key turn taken off, is above [`GOB_YAW_EPSILON`] in absolute value; false where there is
/// no rotation track or no key (0x00A39521).
fn has_gob_yaw(clip: &impl GobClip) -> bool {
    clip.rotation_at(ms_seconds(length_ms(clip)))
        .is_some_and(rotation_turns)
}

/// The turn a rotation makes with its yaw, pitch and roll each scaled by `scale` (`Quaternion::Yaw` 0x004EE310, `Pitch`
/// 0x004EE370, `Roll` 0x004EE420, then `FromYawPitchRoll` 0x004EE200), as `SetYawScale` (0x00A65D10) and `GetRootRotation`
/// (0x00A39300) make it.
fn scaled(rotation: Quat, scale: f32) -> Quat {
    Quat::from_yaw_pitch_roll(
        rotation.yaw() * scale,
        rotation.pitch() * scale,
        rotation.roll() * scale,
    )
}

/// The orientation `CCCreature::ApplyRootMotion` (0x006A3150) sets (`CCObject::SetOrientation`, the call at 0x006A34F9): the
/// vector's z zeroed (`FLDZ` at 0x006A34CF) and `Vector3::Normalized` (0x00451A30, the call at 0x006A34E2) of it, so the creature
/// turns about the vertical only, and one with no ground length faces (1, 0, 0).
pub fn applied_orientation(orientation: Vec3) -> Vec3 {
    Vec3::new(orientation.x, orientation.y, 0.0).normalized()
}

/// The second rate of an animation that runs, and of one paused (`AnimBase::SetAnimationPaused` 0x00A5D820: 1.0 or 0.0).
const RUNNING: f32 = 1.0;
const PAUSED: f32 = 0.0;

/// What one update of the root motion gives the creature.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// The place it is to be stepped to (the update's first out-parameter), none where it gives none (a lunge whose ease is
    /// off).
    pub place: Option<Vec3>,
    /// Its orientation vector (`Quaternion::GetYAxis` 0x004CBD30 of the turn, the update's second out-parameter), none where it
    /// gives none.
    pub orientation: Option<Vec3>,
    /// The clip ran out this update (its time past `GetLengthMs`): the root motion is reset after this last pose
    /// (`RootMotion::Reset` 0x00A65CF0 at the update's end).
    pub ended: bool,
}

/// A creature's root motion (`RootMotion`): `C` is the clip it holds.
#[derive(Clone, Debug)]
pub struct RootMotion<C> {
    /// The clip held (+0x40); none for a swing's lunge, which runs with no clip (+0x6A).
    clip: Option<C>,
    /// The animation table's row of the clip held (the clip object's +0xC, which `ClearTransition` 0x00A6A2B0 compares with
    /// the transition row at 0x00A6A2CA, and whose name `AnimBase::StopAnimation` 0x00A606B0 compares with the clip stopped),
    /// where its starter named it ([`Self::of_row`]); none for a lunge, which holds no clip.
    clip_row: Option<i32>,
    /// The root motion's place (+0): where it started, moved toward the placement's target while that eases.
    place: Vec3,
    /// The base turn (+0x10): the yaw of the creature's orientation at the start, the controller's turns since added
    /// (`AddRotation` 0x00A65E60) where the clip has no turn of its own, eased toward a placement's yaw.
    base: Quat,
    /// The turn the clip's translation is expressed in (+0x20): the base with the yaw scale's share of the clip's end turn
    /// (`SetYawScale` 0x00A65D10).
    frame: Quat,
    /// The play rate (+0x30).
    rate: f32,
    /// The second rate (+0x6C, the animation's +0xEC): 1 while the animation runs, 0 while it is paused
    /// (`AnimBase::SetAnimationPaused` 0x00A5D820 writes both), so a paused clip's root motion stands with its clip.
    time_scale: f32,
    /// The translation scale (+0x34) and the yaw scale (+0x38).
    translation_scale: f32,
    yaw_scale: f32,
    /// The clip's time in whole milliseconds (+0x3C): each update adds `ftol(ms x rate)`.
    time_ms: i32,
    /// A placement's target place (+0x50, eased toward while +0x68 is set) and yaw in degrees (+0x60, while +0x69 is set).
    target: Option<Vec3>,
    target_yaw: Option<f32>,
    /// The time the placement's ease ends at (+0x64), ms.
    end_ms: i32,
    /// +0x6A: the update runs with no clip held (a lunge).
    no_clip: bool,
    /// Whether the clip turns by itself (`AnimClip::HasGobYaw` 0x00A394F0, which `UpdateMovement` 0x006BBA83 asks): where it
    /// does not, the controller's turn of the frame turns the base.
    turns: bool,
    /// The controller's turn this frame, degrees, not yet given to the base ([`Self::turn_by`]).
    turn: f32,
}

impl<C> Default for RootMotion<C> {
    /// The record as the animation base makes it (`RootMotion::RootMotion` 0x00A65B70): no clip, nothing to ease, the
    /// animation running (+0x6C 1.0), the scales 1.0 and the play rate 0.0 (+0x30), so a record no play has started stands
    /// still whatever its flags ask.
    fn default() -> Self {
        Self {
            clip: None,
            clip_row: None,
            place: Vec3::ZERO,
            base: Quat::IDENTITY,
            frame: Quat::IDENTITY,
            rate: 0.0,
            time_scale: RUNNING,
            translation_scale: 1.0,
            yaw_scale: 1.0,
            time_ms: 0,
            target: None,
            target_yaw: None,
            end_ms: 0,
            no_clip: false,
            turns: false,
            turn: 0.0,
        }
    }
}

impl<C: GobClip> RootMotion<C> {
    /// A record made and started on `clip` ([`Self::play`], then [`Self::set_scales`]).
    pub fn start(clip: C, place: Vec3, orientation: Vec3, translation_scale: f32, yaw_scale: f32, rate: f32) -> Self {
        let mut motion = Self::default();
        motion.play(Some(clip), place, orientation, rate);
        motion.set_scales(translation_scale, yaw_scale);
        motion
    }

    /// `RootMotion::Start` (0x00A65BD0), run at a play of a clip on the body or on the transition node: the clip held is
    /// `clip` where it has a gob track (the caller gives none for one without, `AnimClip::HasGobAnim` 0x00A38F20), the time
    /// 0, the place the creature's, the base and the frame the yaw of its orientation (`Quaternion::Yaw` 0x004EE310, then
    /// `FromYawPitchRoll` 0x004EE200), the rate the play's, both scales 1. The placement's targets, its end time, the three
    /// flags +0x68..+0x6A and the pause (+0x6C) stay: a lunge or an effect's placement outlives the play after it.
    pub fn play(&mut self, clip: Option<C>, place: Vec3, orientation: Vec3, rate: f32) {
        let base = Quat::from_yaw_pitch_roll(orientation.to_angle(), 0.0, 0.0);
        self.turns = clip.as_ref().is_some_and(has_gob_yaw);
        self.clip = clip;
        self.clip_row = None;
        self.time_ms = 0;
        self.place = place;
        self.base = base;
        self.frame = base;
        self.rate = rate;
        self.translation_scale = 1.0;
        self.yaw_scale = 1.0;
        self.turn = 0.0;
    }

    /// The controller's scales after a transition clip's play (`PlayTransition` 0x00A6A300: `SetTranslationScale`, then
    /// `SetYawScale` 0x00A65D10, which turns the frame).
    pub fn set_scales(&mut self, translation_scale: f32, yaw_scale: f32) {
        self.translation_scale = translation_scale;
        self.set_yaw_scale(yaw_scale);
    }

    /// `RootMotion::SetYawScale` (0x00A65D10): the scale kept (+0x38); within 1e-6 of 1 the frame is the base, else, with a clip,
    /// the base turned by the clip's end rotation (at `GetLengthMs`) with its yaw, pitch and roll each times (scale - 1).
    /// The test is `FCOMP` of |scale - 1| against the float 1e-6 at 0x00B59720 with `TEST AH, 0x41` (0x00A65D35-0x00A65D40):
    /// less, equal or unordered take the base, so a NaN scale (a start's angle of a zero aim, `start_row`) frames by the base.
    fn set_yaw_scale(&mut self, scale: f32) {
        self.yaw_scale = scale;
        if (scale - 1.0).abs() > super::transition::EPSILON {
            if let Some(clip) = self.clip.as_ref() {
                let end = rotation_ms(clip, length_ms(clip));
                self.frame = scaled(end, scale - 1.0) * self.base;
            }
        } else {
            self.frame = self.base;
        }
    }

    /// The pose at the clip's time: `AnimClip::GetRootTranslation` (0x00A39260), the place plus the gob translation turned by
    /// the frame (a placement's yaw where +0x69 is set, 0x00A660A1) and scaled, and `GetRootRotation` (0x00A39300), the y axis
    /// of the gob rotation times the base (`Quaternion::Multiply` 0x004CB640 with the gob as a and the base as b, pushed at
    /// 0x00A393F0 to 0x00A393FC), the gob's yaw, pitch and roll scaled by the yaw scale where that is not 1.
    fn root_pose(&self, clip: &C) -> (Vec3, Vec3) {
        let frame = match self.target_yaw {
            Some(yaw) => Quat::from_yaw_pitch_roll(yaw, 0.0, 0.0),
            None => self.frame,
        };
        let place = self.place + frame.rotate(translation_ms(clip, self.time_ms)) * self.translation_scale;
        let gob = rotation_ms(clip, self.time_ms);
        let gob = if self.yaw_scale != 1.0 {
            scaled(gob, self.yaw_scale)
        } else {
            gob
        };
        (place, (gob * self.base).y_axis())
    }
}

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

    /// `CCCreature::StartRootMotionLunge` (0x006A3C50) after a swing's play: the target the attacker's ring place (+0x50),
    /// the ease-position byte +0x68 and the run-without-a-clip byte +0x6A set, the end `end_ms` (+0x64). The clip held, its
    /// time, the place and the rate stay the play's. `RootMotion::Update` (0x00A65ED0) eases the place toward the target by
    /// the share of the time left and, with no clip, answers that place; `ApplyRootMotion` (0x006A3150) steps the creature
    /// there. The flags last until the command's end (`EndShared`).
    pub fn start_lunge(&mut self, target: Vec3, end_ms: i32) {
        self.target = Some(target);
        self.end_ms = end_ms;
        self.no_clip = true;
    }

    /// `CCCreature::IsRootMotionLunging` (0x006A3CB0): the run-without-a-clip byte +0x6A.
    pub fn is_lunging(&self) -> bool {
        self.no_clip
    }

    /// The run-without-a-clip byte +0x6A set alone, as `DisableControllerCollision` (0x006A0DF0, at 0x006A0DFB) sets it.
    pub fn run_without_clip(&mut self) {
        self.no_clip = true;
    }

    /// The root motion of a victim's clip, its output stepped by the movement controller: eased to the placement's `target`
    /// place and `yaw` (degrees, +0x60), where it has them, by `end_ms` (`ApplyAnimationPlacement` 0x007A3370: +0x50 with
    /// +0x68, +0x60 with +0x69, +0x64).
    pub fn placed(mut self, target: Option<Vec3>, yaw: Option<f32>, end_ms: i32) -> Self {
        self.place_toward(target, yaw, end_ms);
        self
    }

    /// `ApplyAnimationPlacement` (0x007A3370) on the record: the target place (+0x50 with +0x68) and yaw (+0x60 with +0x69)
    /// and the end time (+0x64).
    pub fn place_toward(&mut self, target: Option<Vec3>, yaw: Option<f32>, end_ms: i32) {
        self.target = target;
        self.target_yaw = yaw;
        self.end_ms = end_ms;
    }

    /// Names the row of the clip held (the clip's +0xC: what `ClearTransition` 0x00A6A2B0 compares with the transition row
    /// and `AnimBase::StopAnimation` 0x00A606B0 names the clip by).
    pub fn of_row(mut self, row: i32) -> Self {
        self.name_row(row);
        self
    }

    /// Names the row of the clip the last play holds (its +0xC).
    pub fn name_row(&mut self, row: i32) {
        self.clip_row = Some(row);
    }

    /// `CCObject::IsRootMotionClipHeld` (0x00695670): the animation set's +0xC0 is a clip (a lunge holds none).
    pub fn is_root_motion_clip_held(&self) -> bool {
        self.clip.is_some()
    }

    /// The row of the clip held, where it was named ([`Self::of_row`]).
    pub fn clip_row(&self) -> Option<i32> {
        self.clip_row
    }

    /// The placement's end time (+0x64), ms: the time the ease toward the target ends at.
    pub fn end_ms(&self) -> i32 {
        self.end_ms
    }

    /// Whether `RootMotion::Update` (0x00A65ED0) runs at all: a clip held (+0x40) or the no-clip byte (+0x6A).
    pub fn runs(&self) -> bool {
        self.clip.is_some() || self.no_clip
    }

    /// The root motion's place (+0): the origin its clip's translation is taken from, which `CCCreature::MoveTo`
    /// (0x006BBB70) measures a step's chord from ([`crate::ai::movement::move_to::chord_growth`]). A reset leaves it.
    pub fn origin(&self) -> Vec3 {
        self.place
    }

    /// `EndShared`'s `animation +0xE8..+0xEA = 0` (0x00746AE8 region): the flags +0x68..+0x6A off, so the place and the yaw stop
    /// easing to the target and a lunge's update stops; the clip held, its time and the place reached stay
    /// (the app's movement/command_end.rs runs it at a command's end).
    pub fn clear_flags(&mut self) {
        self.target = None;
        self.target_yaw = None;
        self.no_clip = false;
    }

    /// `CCCreature::ClearRootMotionFlags` (0x006A3CD0), which `Commands::AttackEnd` (0x00746B30, at 0x00746B7E) runs before
    /// `EndShared`: the animation's (vtable +0x60 of the creature's +0x70, none answered doing nothing) +0xE8..+0xEA zeroed,
    /// the three flags +0x68..+0x6A ([`Self::clear_flags`]), and its +0xE4, the placement's end time (+0x64); the clip held,
    /// its time and the place reached stay.
    pub fn clear_root_motion_flags(&mut self) {
        self.clear_flags();
        self.end_ms = 0;
    }

    /// `AnimBase::SetAnimationPaused` (0x00A5D820), the record's half: the second rate (+0x6C) 0 while `paused`, else 1.
    pub fn set_paused(&mut self, paused: bool) {
        self.time_scale = if paused { PAUSED } else { RUNNING };
    }

    /// The controller's turn this frame in degrees (`UpdateMovement` 0x006BBA83: where the clip has no turn of its own, the
    /// turn the controller made is added to the root motion, `AddRotation` 0x00A65E60), given at the next update.
    pub fn turn_by(&mut self, degrees: f32) {
        self.turn = degrees;
    }

    /// `RootMotion::AddRotation` (0x00A65E60): the base and the frame each turned by `turn`, multiplied on the left.
    fn add_rotation(&mut self, turn: Quat) {
        self.base = turn * self.base;
        self.frame = turn * self.frame;
    }
}

impl<C: GobClip> RootMotion<C> {
    /// `RootMotion::Rebase` (0x00A661E0) with the creature's place `at` (0x006A3150's call from `SyncAlign::SetRate` 0x007C1690
    /// for a negative rate): with a clip held, the place is moved so that the clip's translation at its time, turned by the base
    /// (+0x10, `RotateVector` 0x004CB6D0) and scaled, ends at `at`; with none, nothing.
    pub fn rebase(&mut self, at: Vec3) {
        let Some(clip) = self.clip.as_ref() else { return };
        self.place = at - self.base.rotate(translation_ms(clip, self.time_ms)) * self.translation_scale;
    }

    /// One update over the creature's whole `ms` (`ApplyRootMotion` 0x006A3150's `ftol(dt x 1000)`): the controller's turn added
    /// first where the clip does not turn by itself (0x006BBA83); then `RootMotion::Update` (0x00A65ED0). A step `ftol(ms x
    /// rate)` under 1 does nothing (none answered). The time goes on by the step; with a clip or the no-clip byte, before the
    /// placement's end the place and the base are eased toward the target's by the share `ms / (end - time)` (at most 1); with a
    /// clip, the time is held at the clip's length and the pose is the clip's ([`Self::root_pose`]), the root motion done once
    /// the time ran past it; with none, the place (ease on) and the base's y axis (yaw ease on).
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

    /// `RootMotion::Reset` (0x00A65CF0): with a clip held, the time, the clip, the end time and the flags +0x68..+0x6A zeroed;
    /// with none (a lunge), nothing.
    pub fn reset(&mut self) {
        if self.clip.is_none() {
            return;
        }
        self.time_ms = 0;
        self.clip = None;
        self.end_ms = 0;
        self.clear_flags();
    }

    /// `AnimBase::StopAnimation` (0x00A606B0), its root motion's half, for the stopped clip named `clip` (its animation tree
    /// node's name, as the stop is given it): where a clip is held (+0xC0 of the set, tested at 0x00A606C1) and its row's name
    /// (`GdaTables::GetAnimNameOrEmpty` 0x005CB810 of the clip's +0xC, called at 0x00A606C9; [`crate::animation::rows::name_or_empty`])
    /// is `clip`, compared with case (`std::operator==` 0x004C0DE0, called at 0x00A606D4), the root motion is reset
    /// ([`Self::reset`], the call at 0x00A606E3). Any other clip stopped, or a lunge (no clip held), leaves it running. Answers
    /// whether it was reset.
    pub fn stop_animation(&mut self, data: &dyn crate::world::game::Data, clip: &str) -> bool {
        let Some(row) = self.clip_row.filter(|_| self.clip.is_some()) else {
            return false;
        };
        if crate::animation::rows::name_or_empty(data, row) != clip {
            return false;
        }
        self.reset();
        true
    }
}

/// A clip's root motion step in whole milliseconds (`RootMotion::Update` 0x00A65ED0 at its entry: `ftol(ms x [+0x30] x [+0x6C])`
/// of the integer `ms` `ApplyRootMotion` (0x006A3150, `ftol(dt x 1000)`) gave it, the play rate and the second rate `rate`
/// is the product of). Under 1 the update does nothing; the clip's time (+0x3C, an integer) goes on by this.
pub fn root_step_ms(ms: i32, rate: f32) -> i32 {
    (ms as f32 * rate) as i32
}

/// What one `RootMotion::Update` (0x00A65ED0) takes of its integer `ms`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RootUpdate {
    /// The clip's time goes on by this: `ftol(ms x rate)` ([`root_step_ms`], 0x00A65F0F).
    pub step_ms: i32,
    /// The numerator of the lerps' share (`FIDIV` at 0x00A65F4C): the `ms` as given, which the x87 stack still holds after the
    /// `ftol` took the scaled step off its top (0x00A65EF0 `FLD ST0`, 0x00A65EF8 `FMULP`, 0x00A65F0D `FXCH`, 0x00A65F0F), not the
    /// step: a rate under or over 1 does not change how fast a placement is eased to its target.
    pub lerp_ms: i32,
}

/// The update's step and the lerps' ms, or none for a step under 1, which returns at once (0x00A65F16).
fn root_motion_update(ms: i32, rate: f32) -> Option<RootUpdate> {
    let step_ms = root_step_ms(ms, rate);
    (step_ms >= 1).then_some(RootUpdate { step_ms, lerp_ms: ms })
}

/// What is left at or under which `RootMotion::Update` (0x00A65ED0) eases no further: the float 1e-6 at 0x00B59720,
/// compared with the distance left to the target place at 0x00A65F92 (metres) and with the turn left to the target yaw at
/// 0x00A66072 (degrees).
const ROOT_EASE_EPSILON: f32 = 1e-6;

/// One update's lerp of a place toward its target (`RootMotion::Update` 0x00A65ED0 with the place flag +0x68): while the
/// time is before the end, the share of what is left that this step's `ms` is of the time left, at most 1 (0x00A65F4C-
/// 0x00A65F67). The distance left is `Vector3::Magnitude` (0x00451990) of the target less the place; at or under
/// [`ROOT_EASE_EPSILON`] (or NaN: `TEST AH, 5` / `JP` at 0x00A65FA1) the place stays, else it goes along the difference's
/// `Vector3::Normalized` (0x00451A30) by the distance times the share (0x00A65FB5-0x00A65FFB). A difference whose squared
/// length is 1e-6 or less normalizes to (1, 0, 0), so a place within a millimetre of its target is stepped along +x.
fn lerp_toward(from: Vec3, target: Vec3, ms: i32, time_ms: i32, end_ms: i32) -> Vec3 {
    if time_ms >= end_ms {
        return from;
    }
    let share = (ms as f32 / (end_ms - time_ms) as f32).min(1.0);
    let left = target - from;
    let distance = left.length();
    if distance.is_nan() || distance <= ROOT_EASE_EPSILON {
        return from;
    }
    from + left.normalized() * (distance * share)
}

/// The same for the turn (`RootMotion::Update` 0x00A65ED0 with the yaw flag +0x69): the root motion's orientation `from`
/// (+0x10) eased toward the target yaw `target` (+0x60, degrees) by the share. The turn left is `Quaternion::Yaw`
/// (0x004EE310) of `FromYawPitchRoll(target)` times `from`'s conjugate (`Quaternion::Multiply` 0x004CB640, `Conjugate`), the
/// shorter way; at or under [`ROOT_EASE_EPSILON`] degrees (0x00A66072) `from` stays, else it is made `FromYawPitchRoll` (0x004EE200) of `from`'s yaw plus
/// that share of the turn left, its pitch and roll dropped.
fn lerp_yaw(from: Quat, target: f32, ms: i32, time_ms: i32, end_ms: i32) -> Quat {
    if time_ms >= end_ms {
        return from;
    }
    let share = (ms as f32 / (end_ms - time_ms) as f32).min(1.0);
    let left = (Quat::from_yaw_pitch_roll(target, 0.0, 0.0) * from.conjugate()).yaw();
    if left.abs() <= ROOT_EASE_EPSILON {
        return from;
    }
    Quat::from_yaw_pitch_roll(left * share + from.yaw(), 0.0, 0.0)
}

/// `CCObject::SetPosition` without the controller (0x006A3150's `+0x420` set branch): the root motion's x and y at the ground's z,
/// whatever z the clip's translation gives (the new z is the ground under the place before the step).
pub fn plain_placement(place: Vec3, ground_z: f32) -> Vec3 {
    Vec3::new(place.x, place.y, ground_z)
}

/// The yaw (degrees) at or under which a clip does not turn: the float at 0x00B58C98 `HasGobYaw` compares against (0x00A3953A).
const GOB_YAW_EPSILON: f32 = 1e-6;

/// The comparison of `HasGobYaw` on a sampled rotation (x, y, z, w): its yaw's absolute value above the epsilon (0x00A39540).
fn rotation_turns(rotation: crate::math::Quat) -> bool {
    rotation.yaw().abs() > GOB_YAW_EPSILON
}

/// A record holding a one-second clip with a gob track that walks along +y, for the tests of what lets a clip go.
#[cfg(test)]
pub(crate) fn holding_a_clip() -> Record {
    struct Walk;
    impl GobClip for Walk {
        fn length(&self) -> f32 {
            1.0
        }
        fn translation_at(&self, seconds: f32) -> Option<Vec3> {
            Some(Vec3::new(0.0, seconds, 0.0))
        }
        fn rotation_at(&self, _: f32) -> Option<Quat> {
            Some(Quat::IDENTITY)
        }
    }
    RootMotion::start(Clip(Arc::new(Walk)), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A clip that walks along its own +y at `speed` metres a second and turns about z at `turn` degrees a second, for
    /// `length` seconds.
    struct Straight {
        length: f32,
        speed: f32,
        turn: f32,
    }

    impl GobClip for Straight {
        fn length(&self) -> f32 {
            self.length
        }
        fn translation_at(&self, seconds: f32) -> Option<Vec3> {
            Some(Vec3::new(0.0, self.speed * seconds, 0.0))
        }
        fn rotation_at(&self, seconds: f32) -> Option<Quat> {
            Some(Quat::from_yaw_pitch_roll(self.turn * seconds, 0.0, 0.0))
        }
    }

    /// Fixture: a clip's length, seconds.
    const LENGTH: f32 = 1.0;
    /// Fixture: a frame at 30 Hz in whole milliseconds.
    const FRAME_MS: i32 = 33;

    fn walking() -> Straight {
        Straight {
            length: LENGTH,
            speed: 1.0,
            turn: 0.0,
        }
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        a.distance(b) < 1e-4
    }

    /// `ApplyRootMotion` (0x006A3150) gives the root motion `ftol(dt x 1000)` whole milliseconds (0x006A327A-0x006A3283): a frame
    /// under a millisecond is 0, which updates nothing (no pose, the creature left alone); a longer one is truncated, and each
    /// update moves the clip's time on.
    #[test]
    fn a_frame_is_its_whole_milliseconds_and_one_under_a_millisecond_updates_nothing() {
        assert_eq!(crate::ai::movement::controller_ms(0.0009), 0);
        assert_eq!(crate::ai::movement::controller_ms(0.0339), FRAME_MS);
        let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
        assert_eq!(motion.update(crate::ai::movement::controller_ms(0.0009)), None);
        let first = motion.update(FRAME_MS).and_then(|p| p.place).expect("a place");
        let second = motion.update(FRAME_MS).and_then(|p| p.place).expect("a place");
        assert!(
            second.distance(Vec3::ZERO) > first.distance(Vec3::ZERO),
            "{first:?} {second:?}"
        );
    }

    /// `ApplyRootMotion` (0x006A3150) sets the orientation with its z zeroed (0x006A34CF) and normalised (`Vector3::Normalized`
    /// 0x00451A30 at 0x006A34E2): a tilted one is laid flat and made unit, and one straight up faces (1, 0, 0).
    #[test]
    fn the_orientation_set_is_flat_and_unit() {
        assert!(near(
            applied_orientation(Vec3::new(3.0, 4.0, 5.0)),
            Vec3::new(0.6, 0.8, 0.0)
        ));
        assert!(near(applied_orientation(Vec3::new(0.0, 2.0, 0.0)), Vec3::Y));
        assert_eq!(applied_orientation(Vec3::Z), Vec3::X);
    }

    /// `GetRootTranslation` (0x00A39260): the clip's translation turned by the frame, the yaw of the creature's orientation
    /// (`Start` 0x00A65BD0), from the place it started: a clip walking its +y, begun facing -x (a bearing of 90), carries the
    /// creature along -x; its orientation stays the creature's.
    #[test]
    fn a_clip_carries_the_creature_along_its_facing() {
        let mut motion = RootMotion::start(walking(), Vec3::new(10.0, 0.0, 0.0), -Vec3::X, 1.0, 1.0, 1.0);
        let mut last = None;
        for _ in 0..40 {
            if let Some(pose) = motion.update(FRAME_MS) {
                last = Some(pose);
                if pose.ended {
                    break;
                }
            }
        }
        let pose = last.expect("a pose");
        assert!(pose.ended);
        assert!(near(pose.place.expect("a place"), Vec3::new(9.0, 0.0, 0.0)), "{pose:?}");
        assert!(near(pose.orientation.expect("a turn"), -Vec3::X), "{pose:?}");
        assert!(!motion.is_root_motion_clip_held(), "reset at the end (0x00A65CF0)");
    }

    /// `RootMotion::Start` (0x00A65BD0, +0x3C = 0 at 0x00A65BE2): the clip's clock starts at 0, so the first update's pose
    /// is the clip at that update's milliseconds.
    #[test]
    fn root_motion_start_0x00a65bd0_starts_the_clock_at_zero() {
        let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
        let pose = motion.update(FRAME_MS).expect("a step");
        let walked = ms_seconds(FRAME_MS);
        assert!(
            near(pose.place.expect("a place"), Vec3::new(0.0, walked, 0.0)),
            "{pose:?}"
        );
    }

    /// `RootMotion::Start` (0x00A65BD0, +0x40 = the clip at 0x00A65BF6): a clip with a gob track is held, and the root
    /// motion runs.
    #[test]
    fn root_motion_start_0x00a65bd0_holds_a_clip_with_a_gob_track() {
        let motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
        assert!(motion.is_root_motion_clip_held());
        assert!(motion.runs());
    }

    /// `RootMotion::Start` (0x00A65BD0, +0x0 from the position at 0x00A65C0A-0x00A65C14): the clip's translation is measured
    /// from the place given.
    #[test]
    fn root_motion_start_0x00a65bd0_places_the_clip_from_the_position_given() {
        let from = Vec3::new(10.0, -4.0, 2.0);
        let mut motion = RootMotion::start(walking(), from, Vec3::Y, 1.0, 1.0, 1.0);
        let pose = motion.update(FRAME_MS).expect("a step");
        let walked = ms_seconds(FRAME_MS);
        assert!(
            near(pose.place.expect("a place"), from + Vec3::new(0.0, walked, 0.0)),
            "{pose:?}"
        );
    }

    /// `RootMotion::Start` (0x00A65BD0, `Quaternion::Yaw` 0x004EE310 then `FromYawPitchRoll(yaw, 0, 0)` 0x004EE200): the base
    /// is the yaw alone; an orientation tipped up out of the ground keeps only its bearing, so a clip that does not turn
    /// answers a level orientation.
    #[test]
    fn root_motion_start_0x00a65bd0_keeps_only_the_yaw_of_the_orientation() {
        let tipped = Vec3::new(-1.0, 0.0, 1.0);
        let mut motion = RootMotion::start(walking(), Vec3::ZERO, tipped, 1.0, 1.0, 1.0);
        let pose = motion.update(FRAME_MS).expect("a step");
        assert!(near(pose.orientation.expect("a turn"), -Vec3::X), "{pose:?}");
    }

    /// `RootMotion::Start` (0x00A65BD0, +0x20 = +0x10 at 0x00A65C48-0x00A65C5D): the frame is the base, so a clip walking its
    /// +y, begun facing +x (a bearing of -90), carries the creature along +x.
    #[test]
    fn root_motion_start_0x00a65bd0_frames_the_translation_by_the_start_yaw() {
        let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::X, 1.0, 1.0, 1.0);
        let pose = motion.update(FRAME_MS).expect("a step");
        let walked = ms_seconds(FRAME_MS);
        assert!(
            near(pose.place.expect("a place"), Vec3::new(walked, 0.0, 0.0)),
            "{pose:?}"
        );
    }

    /// `RootMotion::Start` (0x00A65BD0, +0x30 = the rate at 0x00A65C60): the clock goes on by `ftol(ms x rate)`; at a rate
    /// of 2 a frame's update plays twice its milliseconds of the clip.
    #[test]
    fn root_motion_start_0x00a65bd0_keeps_the_play_rate() {
        let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 2.0);
        let pose = motion.update(FRAME_MS).expect("a step");
        let walked = ms_seconds(2 * FRAME_MS);
        assert!(
            near(pose.place.expect("a place"), Vec3::new(0.0, walked, 0.0)),
            "{pose:?}"
        );
    }

    /// `RootMotion::Start` (0x00A65BD0, +0x34 and +0x38 = 1.0 at 0x00A65C66-0x00A65C6B): with the scales left at 1 the clip's
    /// translation and turn are its own, unscaled.
    #[test]
    fn root_motion_start_0x00a65bd0_sets_both_scales_to_one() {
        let clip = Straight {
            length: LENGTH,
            speed: 1.0,
            turn: 90.0,
        };
        let mut motion = RootMotion::start(clip, Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
        let pose = motion.update(FRAME_MS).expect("a step");
        let walked = ms_seconds(FRAME_MS);
        assert!(
            near(pose.place.expect("a place"), Vec3::new(0.0, walked, 0.0)),
            "{pose:?}"
        );
        let facing = pose.orientation.expect("a turn").to_angle();
        let expected = 90.0 * walked;
        assert!((facing - expected).abs() < 1e-2, "{facing} against {expected}");
    }

    /// `RootMotion::Update` (0x00A65ED0): a step under a millisecond does nothing, and the time is whole milliseconds of the
    /// rate's share (0x00A65F0F).
    #[test]
    fn root_motion_update_0x00a65ed0_does_nothing_under_a_millisecond() {
        let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 0.5);
        assert_eq!(motion.update(1), None);
        let pose = motion.update(FRAME_MS).expect("a step");
        // 16 ms of the clip: 0.016 m along +y.
        assert!(
            near(pose.place.expect("a place"), Vec3::new(0.0, 0.016, 0.0)),
            "{pose:?}"
        );
    }

    /// `SetYawScale` (0x00A65D10): with a scale of 2, a clip turning 90 degrees over its length has its frame turned a further 90,
    /// so a start that walks its +y sets off along the scaled way; its orientation turns by twice the clip's.
    #[test]
    fn set_yaw_scale_0x00a65d10_turns_the_frame_by_the_scaled_end_turn() {
        let clip = Straight {
            length: LENGTH,
            speed: 1.0,
            turn: 90.0,
        };
        let mut motion = RootMotion::start(clip, Vec3::ZERO, Vec3::Y, 1.0, 2.0, 1.0);
        let pose = motion.update(FRAME_MS).expect("a step");
        // The frame is a quarter turn: +y becomes -x.
        let place = pose.place.expect("a place");
        assert!(place.x < 0.0 && place.y.abs() < 1e-4, "{place:?}");
        let facing = pose.orientation.expect("a turn").to_angle();
        let expected = 2.0 * 90.0 * ms_seconds(FRAME_MS);
        assert!((facing - expected).abs() < 1e-2, "{facing} against {expected}");
    }

    /// `UpdateMovement` (0x006BBA83, `AddRotation` 0x00A65E60): the controller's turn turns the base and the frame of a clip with
    /// no turn of its own, and not one that turns by itself.
    #[test]
    fn the_controllers_turn_turns_only_a_clip_without_its_own() {
        let mut still = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
        still.turn_by(90.0);
        let pose = still.update(FRAME_MS).expect("a step");
        assert!(near(pose.orientation.expect("a turn"), -Vec3::X), "{pose:?}");
        let turning = Straight {
            length: LENGTH,
            speed: 0.0,
            turn: 90.0,
        };
        let mut own = RootMotion::start(turning, Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
        own.turn_by(90.0);
        let pose = own.update(FRAME_MS).expect("a step");
        assert!(pose.orientation.expect("a turn").to_angle() < 10.0, "{pose:?}");
    }

    /// `CCCreature::UpdateMovement` (0x006BBAF3..0x006BBB2A): the yaw handed to `FromYawPitchRoll` is the plain difference of the
    /// two `ToAngle`s, not wrapped; a turn 360 degrees off is the same rotation of the base and the frame.
    #[test]
    fn update_movement_turns_the_root_motion_alike_for_a_yaw_a_full_turn_off() {
        let mut short = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
        short.turn_by(90.0);
        let mut long = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
        long.turn_by(-270.0);
        let a = short.update(FRAME_MS).expect("a step");
        let b = long.update(FRAME_MS).expect("a step");
        assert!(
            near(a.orientation.expect("a turn"), b.orientation.expect("a turn")),
            "{a:?} {b:?}"
        );
        assert!(
            near(a.place.expect("a place"), b.place.expect("a place")),
            "{a:?} {b:?}"
        );
    }

    /// `CCCreature::UpdateMovement` (0x006BBB2A) adds the turn once, at the update after it is given: a second update with no
    /// new turn turns no further.
    #[test]
    fn update_movement_turn_is_added_once() {
        let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
        motion.turn_by(90.0);
        let first = motion.update(FRAME_MS).expect("a step");
        let second = motion.update(FRAME_MS).expect("a step");
        assert!(near(first.orientation.expect("a turn"), -Vec3::X), "{first:?}");
        assert!(near(second.orientation.expect("a turn"), -Vec3::X), "{second:?}");
    }

    /// `RootMotion::Rebase` (0x00A661E0): the place moved so the clip's translation at its time, turned by the base, ends at the
    /// place given.
    #[test]
    fn rebase_0x00a661e0_ends_the_clips_translation_at_the_place() {
        let mut motion = RootMotion::start(walking(), Vec3::ZERO, -Vec3::X, 1.0, 1.0, 1.0);
        motion.update(FRAME_MS);
        let at = Vec3::new(5.0, 5.0, 0.0);
        motion.rebase(at);
        let pose = motion.root_pose(motion.clip.as_ref().expect("a clip"));
        assert!(near(pose.0, at), "{pose:?}");
    }

    /// A lunge (`StartRootMotionLunge` 0x006A3C50): no clip, the place eased to the target by the share of the time left, the
    /// orientation not given; its flags cleared (`EndShared`) it runs no more, and `Reset` (0x00A65CF0) leaves it.
    #[test]
    fn a_lunge_eases_its_place_until_its_flags_are_cleared() {
        let target = Vec3::new(1.0, 0.0, 0.0);
        let mut lunge: RootMotion<Straight> = RootMotion::lunge(Vec3::ZERO, Vec3::Y, target, 100, 1.0);
        assert!(!lunge.is_root_motion_clip_held());
        lunge.reset();
        assert!(lunge.runs(), "Reset leaves a lunge");
        // Half the time: the share of what is left is 50 / (100 - 50), the whole way.
        let pose = lunge.update(50).expect("a step");
        assert!(near(pose.place.expect("a place"), target), "{pose:?}");
        assert_eq!(pose.orientation, None);
        lunge.clear_flags();
        assert!(!lunge.runs());
    }

    /// `StartRootMotionLunge` (0x006A3C50, the target at +0x50 by 0x006A3C90 and +0x68 set at 0x006A3C97): the place is eased
    /// from where it started straight toward the place given, step by step.
    #[test]
    fn start_root_motion_lunge_0x006a3c50_eases_the_place_to_the_target() {
        let target = Vec3::new(2.0, 0.0, 0.0);
        let mut lunge: RootMotion<Straight> = RootMotion::lunge(
            Vec3::ZERO,
            Vec3::Y,
            target,
            crate::game::combat::attack::swing::LUNGE_MS,
            1.0,
        );
        let first = lunge.update(FRAME_MS).expect("a step").place.expect("a place");
        assert!(first.x > 0.0 && first.x < target.x && first.y == 0.0, "{first:?}");
        let second = lunge.update(FRAME_MS).expect("a step").place.expect("a place");
        assert!(second.x > first.x && second.x < target.x, "{second:?}");
    }

    /// `StartRootMotionLunge` (0x006A3C50, +0x6A set at 0x006A3C86): the lunge runs with no clip held.
    #[test]
    fn start_root_motion_lunge_0x006a3c50_runs_with_no_clip() {
        let lunge: RootMotion<Straight> = RootMotion::lunge(
            Vec3::ZERO,
            Vec3::Y,
            Vec3::X,
            crate::game::combat::attack::swing::LUNGE_MS,
            1.0,
        );
        assert!(lunge.runs());
        assert!(!lunge.is_root_motion_clip_held());
    }

    /// `StartRootMotionLunge` (0x006A3C50, +0x69 cleared at 0x006A3C7D): the yaw is not eased, so no update gives an
    /// orientation, not even after the controller's turn.
    #[test]
    fn start_root_motion_lunge_0x006a3c50_eases_no_yaw() {
        let mut lunge: RootMotion<Straight> = RootMotion::lunge(
            Vec3::ZERO,
            Vec3::Y,
            Vec3::X,
            crate::game::combat::attack::swing::LUNGE_MS,
            1.0,
        );
        for turn in [0.0, 90.0] {
            lunge.turn_by(turn);
            let pose = lunge.update(FRAME_MS).expect("a step");
            assert_eq!(pose.orientation, None, "turn {turn}");
            assert!(pose.place.is_some());
        }
    }

    /// `StartRootMotionLunge` (0x006A3C50, +0x64 = 0x1F4 at 0x006A3C9E): the ease ends at [`crate::game::combat::attack::swing::LUNGE_MS`]. In frames of a
    /// fifth of it, the share of what is left after each step's time is 1/4, 1/3, 1/2, then all of it, so the place is three
    /// quarters of the way after three frames and at the target after the fourth, where it stays.
    #[test]
    fn start_root_motion_lunge_0x006a3c50_reaches_the_target_by_its_500_ms_end() {
        let target = Vec3::new(4.0, 0.0, 0.0);
        let mut lunge: RootMotion<Straight> = RootMotion::lunge(
            Vec3::ZERO,
            Vec3::Y,
            target,
            crate::game::combat::attack::swing::LUNGE_MS,
            1.0,
        );
        assert_eq!(lunge.end_ms(), crate::game::combat::attack::swing::LUNGE_MS);
        let frame = crate::game::combat::attack::swing::LUNGE_MS / 5;
        let mut place = Vec3::ZERO;
        for _ in 0..3 {
            place = lunge.update(frame).expect("a step").place.expect("a place");
        }
        assert!(near(place, target * 0.75), "{place:?}");
        for _ in 0..3 {
            place = lunge.update(frame).expect("a step").place.expect("a place");
            assert!(near(place, target), "{place:?}");
        }
    }

    /// `CCCreature::ClearRootMotionFlags` (0x006A3CD0, 0x006A3CE1-0x006A3CED): the three flags +0x68..+0x6A zeroed, so a
    /// lunge under way runs no more and gives no place.
    #[test]
    fn clear_root_motion_flags_0x006a3cd0_stops_a_lunge() {
        let target = Vec3::new(1.0, 0.0, 0.0);
        let mut lunge: RootMotion<Straight> = RootMotion::lunge(Vec3::ZERO, Vec3::Y, target, 100, 1.0);
        lunge.update(FRAME_MS);
        lunge.clear_root_motion_flags();
        assert!(!lunge.runs(), "the no-clip byte +0x6A is off");
        let pose = lunge.update(FRAME_MS).expect("a step");
        assert_eq!(pose.place, None, "no ease of the place (+0x68)");
        assert_eq!(pose.orientation, None);
    }

    /// `ClearRootMotionFlags` (0x006A3CF3): the placement's end time (+0xE4 of the animation, +0x64 here) is zeroed.
    #[test]
    fn clear_root_motion_flags_0x006a3cd0_zeroes_the_end_time() {
        let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0).placed(
            Some(Vec3::new(2.0, 0.0, 0.0)),
            Some(90.0),
            500,
        );
        assert_eq!(motion.end_ms(), 500);
        motion.clear_root_motion_flags();
        assert_eq!(motion.end_ms(), 0);
    }

    /// `EndShared` (0x00746AD3-0x00746AE1) clears the flags alone: the end time stays, which only `ClearRootMotionFlags`
    /// (0x006A3CD0, an attack's end) zeroes.
    #[test]
    fn end_shareds_clear_keeps_the_end_time() {
        let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0).placed(None, Some(90.0), 500);
        motion.clear_flags();
        assert_eq!(motion.end_ms(), 500);
    }

    /// `ClearRootMotionFlags` (0x006A3CD0) makes only its four stores: the clip held, its time and the place stay, so the clip's
    /// own root motion goes on from where it was, unplaced (its translation in the start's frame, not the placement's yaw).
    #[test]
    fn clear_root_motion_flags_0x006a3cd0_keeps_the_clip_its_time_and_place() {
        let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0).placed(None, Some(90.0), 101);
        motion.update(FRAME_MS);
        motion.clear_root_motion_flags();
        assert!(motion.is_root_motion_clip_held());
        assert!(motion.runs());
        let pose = motion.update(FRAME_MS).expect("a step");
        assert!(!pose.ended);
        // Two frames of the clip walking +y at 1 m/s, along +y: the time went on from the first frame.
        let place = pose.place.expect("a place");
        let walked = 2.0 * ms_seconds(FRAME_MS);
        assert!(place.x.abs() < 1e-4 && (place.y - walked).abs() < 1e-4, "{place:?}");
    }

    /// `SEffectsHolder_OnSyncEffectApplied` (0x006B9229..0x006B9237) clears the animation's +0xE8..+0xEA of the root motion
    /// under way, before the effect's own clip is played: a placement so cleared no longer eases, and the clip held goes on
    /// as an unplaced start of it does.
    #[test]
    fn cleared_flags_0x006b9237_leave_no_placement_for_the_effects_clip() {
        let mut placed = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0).placed(
            Some(Vec3::new(5.0, 0.0, 0.0)),
            Some(90.0),
            101,
        );
        placed.clear_flags();
        let mut plain = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
        for _ in 0..10 {
            assert_eq!(placed.update(FRAME_MS), plain.update(FRAME_MS));
        }
    }

    /// `CCObject::IsRootMotionClipHeld` (0x00695670): with no animation (`GetAnimation` answering null, the `JZ` at
    /// 0x0069567D) no clip is held; the callers ask through the creature's optional root motion.
    #[test]
    fn is_root_motion_clip_held_0x00695670_is_false_without_an_animation() {
        let none: Option<&RootMotion<Straight>> = None;
        assert!(!none.is_some_and(RootMotion::is_root_motion_clip_held));
    }

    /// `CCObject::IsRootMotionClipHeld` (0x00695670): the animation's +0xC0 set (`SETNZ` at 0x00695687) is a clip held; a
    /// clip started is held until `Reset` (0x00A65CF0) clears it.
    #[test]
    fn is_root_motion_clip_held_0x00695670_is_true_with_a_clip() {
        let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
        assert!(motion.is_root_motion_clip_held());
        assert!(Some(&motion).is_some_and(RootMotion::is_root_motion_clip_held));
        motion.reset();
        assert!(!motion.is_root_motion_clip_held());
    }

    /// `CCObject::IsRootMotionClipHeld` (0x00695670): a lunge's root motion runs with no clip at +0xC0, so none is held, even
    /// while it runs.
    #[test]
    fn is_root_motion_clip_held_0x00695670_is_false_for_a_lunge() {
        let lunge: RootMotion<Straight> = RootMotion::lunge(Vec3::ZERO, Vec3::Y, Vec3::X, 100, 1.0);
        assert!(lunge.runs());
        assert!(!lunge.is_root_motion_clip_held());
    }

    /// `RootMotion::Update` (0x00A65ED0, the +0x69 branch): a placement's yaw eases the base, and the translation is in the
    /// target yaw's frame.
    #[test]
    fn a_placement_eases_the_turn_and_frames_the_translation_by_its_yaw() {
        let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0).placed(None, Some(90.0), 101);
        let mut pose = None;
        for _ in 0..10 {
            pose = motion.update(FRAME_MS).or(pose);
        }
        let pose = pose.expect("a pose");
        assert!(near(pose.orientation.expect("a turn"), -Vec3::X), "{pose:?}");
        let place = pose.place.expect("a place");
        assert!(place.x < 0.0 && place.y.abs() < 1e-4, "{place:?}");
    }

    /// `RootMotion::Update` (0x00A65ED0, `FIDIV` at 0x00A65F4C): the eases' share is the frame's ms as given over the time left
    /// after the step, not the rate-scaled step: at half rate, 50 ms with the time gone to 25 of 100 is two thirds of the way.
    #[test]
    fn root_motion_update_0x00a65ed0_eases_by_the_frames_ms_not_the_step() {
        let target = Vec3::new(3.0, 0.0, 0.0);
        let mut lunge: RootMotion<Straight> = RootMotion::lunge(Vec3::ZERO, Vec3::Y, target, 100, 0.5);
        let place = lunge.update(50).expect("a step").place.expect("a place");
        assert!(near(place, Vec3::new(2.0, 0.0, 0.0)), "{place:?}");
    }

    /// `RootMotion::Update` (0x00A65ED0): the place is eased (0x00A65F6B-0x00A65FFB) before the clip's pose is taken from it
    /// (`GetRootTranslation` at 0x00A66151), so a frame's pose is the clip's translation from this frame's eased place.
    #[test]
    fn root_motion_update_0x00a65ed0_takes_the_pose_from_the_place_eased_this_frame() {
        let target = Vec3::new(2.0, 0.0, 0.0);
        let mut motion =
            RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0).placed(Some(target), None, 2 * FRAME_MS);
        let pose = motion.update(FRAME_MS).expect("a step");
        // The share is 33 / (66 - 33): the whole way, then the clip's 33 ms along +y.
        let walked = ms_seconds(FRAME_MS);
        assert!(
            near(pose.place.expect("a place"), Vec3::new(2.0, walked, 0.0)),
            "{pose:?}"
        );
    }

    /// `RootMotion::Update` (0x00A65ED0, `ADD [ESI+0x3C], EAX` at 0x00A65F25, before the test of the clip and of +0x6A at
    /// 0x00A65F28-0x00A65F35): a root motion that does not run still has the step added to its time, and answers false with
    /// neither a place nor an orientation.
    #[test]
    fn root_motion_update_0x00a65ed0_adds_the_step_to_the_time_of_one_that_does_not_run() {
        let mut lunge: RootMotion<Straight> = RootMotion::lunge(Vec3::ZERO, Vec3::Y, Vec3::X, 100, 1.0);
        lunge.clear_flags();
        let pose = lunge.update(40).expect("a step");
        assert_eq!((pose.place, pose.orientation, pose.ended), (None, None, false));
        assert_eq!(lunge.time_ms, 40);
    }

    /// `RootMotion::Update` (0x00A65ED0, `CMP ECX, EAX` / `JGE` at 0x00A65F3E): a time that reaches the end time (+0x64) with
    /// this step eases nothing; the lunge answers the place where it was.
    #[test]
    fn root_motion_update_0x00a65ed0_eases_nothing_once_the_time_reaches_the_end() {
        let start = Vec3::new(1.0, 1.0, 0.0);
        let mut lunge: RootMotion<Straight> = RootMotion::lunge(start, Vec3::Y, Vec3::new(5.0, 1.0, 0.0), 100, 1.0);
        let pose = lunge.update(100).expect("a step");
        assert_eq!(pose.place, Some(start));
    }

    /// `RootMotion::Update` (0x00A65ED0, 0x00A65F75-0x00A65FFB): the place goes straight toward the target by the distance left
    /// times the share: 20 ms with the time gone to 20 of 100 is a quarter of the way to (3, 4, 0); a share over 1 is 1
    /// (0x00A65F65) and lands on the target.
    #[test]
    fn root_motion_update_0x00a65ed0_moves_the_place_the_share_of_the_way_to_its_target() {
        let target = Vec3::new(3.0, 4.0, 0.0);
        let mut lunge: RootMotion<Straight> = RootMotion::lunge(Vec3::ZERO, Vec3::Y, target, 100, 1.0);
        let place = lunge.update(20).expect("a step").place.expect("a place");
        assert!(near(place, Vec3::new(0.75, 1.0, 0.0)), "{place:?}");
        // 70 ms with the time gone to 90: 70 / 10, held to 1.
        let place = lunge.update(70).expect("a step").place.expect("a place");
        assert!(near(place, target), "{place:?}");
    }

    /// `RootMotion::Update` (0x00A65ED0, `CMP [ESI+0x3C], EAX` / `JLE` at 0x00A660E0): a time equal to the clip's length is not
    /// past it, so the clip is still held; one past it is held at the length (0x00A660ED) and the pose is the clip's end.
    #[test]
    fn root_motion_update_0x00a65ed0_holds_the_time_at_the_clips_length() {
        let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
        let whole = length_ms(&walking());
        let pose = motion.update(whole).expect("a step");
        assert!(!pose.ended, "{pose:?}");
        assert!(motion.is_root_motion_clip_held());
        assert!(near(pose.place.expect("a place"), Vec3::new(0.0, 1.0, 0.0)), "{pose:?}");
        let pose = motion.update(FRAME_MS).expect("a step");
        assert!(pose.ended, "{pose:?}");
        assert!(near(pose.place.expect("a place"), Vec3::new(0.0, 1.0, 0.0)), "{pose:?}");
    }

    /// `RootMotion::Update` (0x00A65ED0, `GetRootRotation` at 0x00A6616D given +0x10 after the ease at 0x00A66008-0x00A660CA):
    /// the orientation answered is from the base as eased this frame: a placement's yaw of 90 with the whole share turns a
    /// clip that does not turn to -x in its first frame.
    #[test]
    fn root_motion_update_0x00a65ed0_answers_the_orientation_of_the_base_eased_this_frame() {
        let mut motion =
            RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0).placed(None, Some(90.0), 2 * FRAME_MS);
        let pose = motion.update(FRAME_MS).expect("a step");
        assert!(near(pose.orientation.expect("a turn"), -Vec3::X), "{pose:?}");
    }

    /// A play of a clip with no gob track holds no clip in the root motion (`RootMotion::Start` 0x00A65BD0 keeps the clip only
    /// where `AnimClip::HasGobAnim` 0x00A38F20 says it has one), and a placement's yaw then given to it
    /// (`ApplyAnimationPlacement` 0x007A3370) turns nothing: `RootMotion::Update` (0x00A65ED0) eases toward the targets only
    /// while a clip is held or the no-clip byte is set. So a deathblow whose cast clip has no gob track (the dual-wield cast
    /// row 305, `mh_c.dw_dblow_atk_v2`, whose `.gad` has AnimationHasGobAnim 0) leaves its attacker facing as it stood, while
    /// one with a gob track (row 329, `mh_c.sw_decap_atk`) turns it toward its victim (#567).
    #[test]
    fn root_motion_start_0x00a65bd0_without_a_gob_clip_turns_nothing_for_a_placement() {
        let mut motion: RootMotion<Straight> = RootMotion::default();
        motion.play(None, Vec3::ZERO, Vec3::Y, 1.0);
        motion.place_toward(None, Some(90.0), 2 * FRAME_MS);
        assert!(!motion.runs());
        let pose = motion.update(FRAME_MS).expect("a step");
        assert_eq!((pose.place, pose.orientation, pose.ended), (None, None, false));
    }

    /// `RootMotion::Update` (0x00A65ED0, `Reset` 0x00A65CF0 called at 0x00A66178 after the two outputs are written): the update
    /// whose time ran past the clip's length still answers its pose; the next one does not run and answers nothing.
    #[test]
    fn root_motion_update_0x00a65ed0_resets_after_the_pose_of_a_clip_run_out() {
        let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0);
        let last = motion.update(length_ms(&walking()) + 1).expect("a step");
        assert!(
            last.ended && last.place.is_some() && last.orientation.is_some(),
            "{last:?}"
        );
        assert!(!motion.runs());
        let after = motion.update(FRAME_MS).expect("a step");
        assert_eq!((after.place, after.orientation, after.ended), (None, None, false));
    }

    /// `RootMotion::RootMotion` (0x00A65B70) stores the play rate 0.0, so a record no play started (`Start` 0x00A65BD0 gives
    /// the rate), with the no-clip byte and a placement's target, steps nothing (`Update` 0x00A65ED0: `ftol(ms x 0)` is under 1)
    /// and eases nothing.
    #[test]
    fn root_motion_0x00a65b70_a_record_never_started_stands_still() {
        let mut motion: RootMotion<Straight> = RootMotion::default();
        motion.run_without_clip();
        motion.place_toward(Some(Vec3::new(1.0, 0.0, 0.0)), Some(90.0), 100);
        assert_eq!(motion.update(FRAME_MS), None);
        assert_eq!(motion.place, Vec3::ZERO);
    }

    /// `RootMotion::Update` (0x00A65ED0, 0x00A6618A-0x00A661D0), with no clip and the no-clip flag: the place is answered only
    /// with the place flag (+0x68), the orientation, the eased base's y axis (`GetYAxis` 0x004CBD30), only with the yaw flag
    /// (+0x69), and neither with neither (the answer false).
    #[test]
    fn root_motion_update_0x00a65ed0_answers_with_no_clip_only_what_its_flags_ease() {
        let target = Vec3::new(1.0, 0.0, 0.0);
        let mut place_only: RootMotion<Straight> = RootMotion::lunge(Vec3::ZERO, Vec3::Y, target, 100, 1.0);
        let pose = place_only.update(50).expect("a step");
        assert!(near(pose.place.expect("a place"), target), "{pose:?}");
        assert_eq!(pose.orientation, None);

        let mut yaw_only: RootMotion<Straight> =
            RootMotion::lunge(Vec3::ZERO, Vec3::Y, target, 100, 1.0).placed(None, Some(90.0), 100);
        let pose = yaw_only.update(50).expect("a step");
        assert_eq!(pose.place, None);
        assert!(near(pose.orientation.expect("a turn"), -Vec3::X), "{pose:?}");

        let mut neither: RootMotion<Straight> =
            RootMotion::lunge(Vec3::ZERO, Vec3::Y, target, 100, 1.0).placed(None, None, 100);
        let pose = neither.update(50).expect("a step");
        assert_eq!((pose.place, pose.orientation), (None, None));
    }

    /// Fixture: a held clip's row, and its `AnimName` as the Animations table gives it (padded, as `LoadAnimNames` trims).
    const TURN_ROW: i32 = 59;
    const TURN_NAME: &str = "turnr90";

    /// The Animations table's names of [`TURN_ROW`] alone: [`TURN_NAME`] padded as the table gives it.
    const NAMES: crate::test_support::Tables = crate::test_support::Tables {
        strings: &[(crate::tables::anim_base::ID, "AnimName", TURN_ROW, " turnr90	")],
        ..crate::test_support::Tables::NONE
    };

    /// `AnimBase::StopAnimation` (0x00A606B0): stopping the clip the root motion holds, by its row's name, resets it at once
    /// (`RootMotion::Reset` 0x00A65CF0, called at 0x00A606E3): it no longer runs, so the clip's travel left is not made.
    #[test]
    fn stop_animation_0x00a606b0_resets_the_root_motion_of_the_clip_stopped() {
        let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0).of_row(TURN_ROW);
        motion.update(FRAME_MS);
        assert!(motion.stop_animation(&NAMES, TURN_NAME));
        assert!(!motion.is_root_motion_clip_held());
        assert!(!motion.runs(), "a reset root motion runs nothing");
    }

    /// `AnimBase::StopAnimation` (0x00A606B0): another clip stopped, or the held one's name in another case (`std::operator==`
    /// 0x004C0DE0 compares with case), leaves the root motion running.
    #[test]
    fn stop_animation_0x00a606b0_leaves_the_root_motion_for_another_clip() {
        let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0).of_row(TURN_ROW);
        assert!(!motion.stop_animation(&NAMES, "walkf"));
        assert!(!motion.stop_animation(&NAMES, "TurnR90"));
        assert!(motion.is_root_motion_clip_held());
        assert!(motion.runs());
    }

    /// `AnimBase::StopAnimation` (0x00A606B0, the test of +0xC0 at 0x00A606C1): a lunge holds no clip, so no stop resets it.
    #[test]
    fn stop_animation_0x00a606b0_leaves_a_lunge() {
        let mut lunge: RootMotion<Straight> =
            RootMotion::lunge(Vec3::ZERO, Vec3::Y, Vec3::X, 100, 1.0).of_row(TURN_ROW);
        assert!(!lunge.stop_animation(&NAMES, TURN_NAME));
        assert!(lunge.runs());
    }

    /// `RootMotion::Reset` (0x00A65CF0, the `JZ` at 0x00A65CF5): with no clip held (a lunge), nothing changes: its clock, end
    /// time and flags stay, and it goes on easing its place and yaw.
    #[test]
    fn reset_0x00a65cf0_leaves_a_root_motion_holding_no_clip() {
        let target = Vec3::new(4.0, 0.0, 0.0);
        let mut lunge: RootMotion<Straight> =
            RootMotion::lunge(Vec3::ZERO, Vec3::Y, target, 100, 1.0).placed(Some(target), Some(90.0), 100);
        lunge.update(20);
        lunge.reset();
        assert_eq!(lunge.end_ms(), 100);
        assert_eq!(lunge.time_ms, 20);
        assert!(lunge.runs(), "the no-clip flag +0x6A stays");
        let pose = lunge.update(20).expect("a step");
        assert!(pose.place.is_some(), "the place ease +0x68 stays");
        assert!(pose.orientation.is_some(), "the yaw ease +0x69 stays");
    }

    /// `RootMotion::Reset` (0x00A65CF0, 0x00A65CF7-0x00A65CFD): with a clip held, the clip is let go and the clock and the end
    /// time go to 0.
    #[test]
    fn reset_0x00a65cf0_lets_the_clip_go_with_its_clock_and_end_time() {
        let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0).placed(None, None, 500);
        motion.update(FRAME_MS);
        assert_eq!(motion.time_ms, FRAME_MS);
        motion.reset();
        assert!(!motion.is_root_motion_clip_held());
        assert_eq!(motion.time_ms, 0);
        assert_eq!(motion.end_ms(), 0);
    }

    /// `RootMotion::Reset` (0x00A65CF0, 0x00A65D00-0x00A65D06): with a clip held, the three flags go off with it, so the root
    /// motion runs nothing after: its update gives neither a place nor an orientation, though the placement eased both.
    #[test]
    fn reset_0x00a65cf0_clears_the_flags_so_nothing_runs() {
        let mut motion = RootMotion::start(walking(), Vec3::ZERO, Vec3::Y, 1.0, 1.0, 1.0).placed(
            Some(Vec3::new(2.0, 0.0, 0.0)),
            Some(90.0),
            500,
        );
        motion.update(FRAME_MS);
        motion.reset();
        assert!(!motion.runs());
        let pose = motion.update(FRAME_MS).expect("a step");
        assert_eq!((pose.place, pose.orientation, pose.ended), (None, None, false));
    }

    /// `RootMotion::Reset` (0x00A65CF0) makes only its six stores: the place (+0), the base (+0x10), the frame (+0x20), the
    /// rate (+0x30) and the scales (+0x34, +0x38) stay as they were.
    #[test]
    fn reset_0x00a65cf0_leaves_the_place_turns_rate_and_scales() {
        let clip = Straight {
            length: LENGTH,
            speed: 1.0,
            turn: 90.0,
        };
        let mut motion = RootMotion::start(clip, Vec3::new(1.0, 2.0, 0.0), -Vec3::X, 0.5, 2.0, 0.75);
        motion.update(FRAME_MS);
        let (place, base, frame) = (motion.place, motion.base, motion.frame);
        motion.reset();
        assert_eq!((motion.place, motion.base, motion.frame), (place, base, frame));
        assert_eq!(
            (motion.rate, motion.translation_scale, motion.yaw_scale),
            (0.75, 0.5, 2.0)
        );
    }

    fn same_turn(a: Quat, b: Quat) -> bool {
        (a.x - b.x).abs() < 1e-5 && (a.y - b.y).abs() < 1e-5 && (a.z - b.z).abs() < 1e-5 && (a.w - b.w).abs() < 1e-5
    }

    /// A clip turning a quarter about z over its length.
    fn quarter_turn() -> Straight {
        Straight {
            length: LENGTH,
            speed: 1.0,
            turn: 90.0,
        }
    }

    /// `RootMotion::SetYawScale` (0x00A65D10, `FST [ESI+0x38]` at 0x00A65D1A): the scale is kept as given in either branch, one
    /// within the epsilon of 1 not made 1.
    #[test]
    fn set_yaw_scale_0x00a65d10_keeps_the_scale_given() {
        let near_one = 1.0 + super::super::transition::EPSILON / 2.0;
        for scale in [2.0, 0.5, near_one] {
            let motion = RootMotion::start(quarter_turn(), Vec3::ZERO, Vec3::Y, 1.0, scale, 1.0);
            assert_eq!(motion.yaw_scale, scale);
        }
    }

    /// `RootMotion::SetYawScale` (0x00A65D10, 0x00A65D35-0x00A65D40 then 0x00A65E40): a scale within the epsilon of 1 frames by
    /// the base, though the clip turns.
    #[test]
    fn set_yaw_scale_0x00a65d10_frames_by_the_base_within_the_epsilon_of_one() {
        let near_one = 1.0 + super::super::transition::EPSILON / 2.0;
        let motion = RootMotion::start(quarter_turn(), Vec3::ZERO, -Vec3::X, 1.0, near_one, 1.0);
        assert_eq!(motion.frame, motion.base);
    }

    /// `RootMotion::SetYawScale` (0x00A65D10, `TEST AH, 0x41` at 0x00A65D3D): a NaN scale is unordered against the epsilon, which
    /// takes the base's branch: the frame is the base, not a NaN turn.
    #[test]
    fn set_yaw_scale_0x00a65d10_frames_a_nan_scale_by_the_base() {
        let motion = RootMotion::start(quarter_turn(), Vec3::ZERO, -Vec3::X, 1.0, f32::NAN, 1.0);
        assert_eq!(motion.frame, motion.base);
        assert!(motion.yaw_scale.is_nan());
    }

    /// `RootMotion::SetYawScale` (0x00A65D10, 0x00A65D6A-0x00A65E1A): the clip's rotation at its length in whole ms, its yaw,
    /// pitch and roll each times (scale - 1), made a turn (`FromYawPitchRoll` 0x004EE200) and multiplied by the base with that
    /// turn on the left (`Multiply` 0x004CB640 of (scaled, base)): a clip ending pitched 30 degrees, with scale 2, begun facing
    /// -x, frames by the pitch then the base's yaw, not the other order.
    #[test]
    fn set_yaw_scale_0x00a65d10_turns_the_base_by_the_scaled_end_rotation_on_the_left() {
        let pitched = Quat::from_yaw_pitch_roll(0.0, 30.0, 0.0);
        let motion = RootMotion::start(keys(Quat::IDENTITY, Some(pitched)), Vec3::ZERO, -Vec3::X, 1.0, 2.0, 1.0);
        let scaled = Quat::from_yaw_pitch_roll(pitched.yaw(), pitched.pitch(), pitched.roll());
        assert!(same_turn(motion.frame, scaled * motion.base), "{:?}", motion.frame);
        assert!(!same_turn(motion.frame, motion.base * scaled));

        // Scale 3 doubles the clip's quarter turn: the frame is the base turned a further half turn.
        let motion = RootMotion::start(quarter_turn(), Vec3::ZERO, Vec3::Y, 1.0, 3.0, 1.0);
        assert!(near(motion.frame.y_axis(), -Vec3::Y), "{:?}", motion.frame.y_axis());
    }

    /// `RootMotion::SetYawScale` (0x00A65D10, the identity stored at 0x00A65D51-0x00A65D66 before `GetGobRotation`): a clip with
    /// no rotation track leaves the identity, so the frame is the base whatever the scale.
    #[test]
    fn set_yaw_scale_0x00a65d10_frames_by_the_base_without_a_rotation_track() {
        let motion = RootMotion::start(keys(Quat::IDENTITY, None), Vec3::ZERO, -Vec3::X, 1.0, 2.0, 1.0);
        assert!(same_turn(motion.frame, motion.base), "{:?}", motion.frame);
    }

    /// `RootMotion::SetYawScale` (0x00A65D10) stores only the scale (+0x38) and the frame (+0x20): the base (+0x10) stays the
    /// yaw of the orientation `Start` (0x00A65BD0) gave it, in the base's branch and in the clip's alike.
    #[test]
    fn set_yaw_scale_0x00a65d10_leaves_the_base() {
        let started = Quat::from_yaw_pitch_roll((-Vec3::X).to_angle(), 0.0, 0.0);
        for scale in [1.0, 2.0, f32::NAN] {
            let motion = RootMotion::start(quarter_turn(), Vec3::ZERO, -Vec3::X, 1.0, scale, 1.0);
            assert_eq!(motion.base, started, "scale {scale}");
        }
    }

    /// `RootMotion::SetYawScale` (0x00A65D10, the `JNZ` at 0x00A65D40 not taken): a scale past the epsilon of 1, however near,
    /// takes the clip's branch: the frame is no longer the base where the clip turns.
    #[test]
    fn set_yaw_scale_0x00a65d10_turns_the_frame_past_the_epsilon_of_one() {
        let motion = RootMotion::start(quarter_turn(), Vec3::ZERO, -Vec3::X, 1.0, 1.01, 1.0);
        assert_ne!(motion.frame, motion.base);
        let added = Quat::from_yaw_pitch_roll(90.0 * (1.01 - 1.0), 0.0, 0.0);
        assert!(same_turn(motion.frame, added * motion.base), "{:?}", motion.frame);
    }

    /// `RootMotion::AddRotation` (0x00A65E60, `Multiply` 0x004CB640 at 0x00A65E76 of (turn, base)): the base becomes the turn
    /// times the base; a clip with no turn, begun facing -x, turned a quarter left, has its base face -y.
    #[test]
    fn add_rotation_0x00a65e60_turns_the_base_on_the_left() {
        let mut motion = RootMotion::start(walking(), Vec3::ZERO, -Vec3::X, 1.0, 1.0, 1.0);
        let before = motion.base;
        motion.turn_by(90.0);
        motion.update(FRAME_MS);
        assert!(same_turn(motion.base, yawed(90.0) * before), "{:?}", motion.base);
        assert!(near(motion.base.y_axis(), -Vec3::Y), "{:?}", motion.base.y_axis());
    }

    /// `RootMotion::AddRotation` (0x00A65E60, `Multiply` at 0x00A65E9B of (turn, frame)): the frame becomes the turn times the
    /// old frame, not the new base: a clip ending pitched (no yaw of its own, so the controller's turn is added) with yaw scale
    /// 2 has its frame the pitch on the base (`SetYawScale` 0x00A65D10), and the turn goes on the left of that, keeping the pitch.
    #[test]
    fn add_rotation_0x00a65e60_turns_the_old_frame_on_the_left() {
        let pitched = Quat::from_yaw_pitch_roll(0.0, 30.0, 0.0);
        let mut motion = RootMotion::start(keys(Quat::IDENTITY, Some(pitched)), Vec3::ZERO, Vec3::Y, 1.0, 2.0, 1.0);
        let before = motion.frame;
        assert!(
            !same_turn(before, motion.base),
            "the frame has the pitch beyond the base"
        );
        motion.turn_by(90.0);
        motion.update(FRAME_MS);
        let turn = yawed(90.0);
        assert!(same_turn(motion.frame, turn * before), "{:?}", motion.frame);
        assert!(!same_turn(motion.frame, before * turn));
        assert!(!same_turn(motion.frame, motion.base));
    }

    /// A clip whose rotation track has its first key `first` and its last `last` (none: no rotation track), and that keeps
    /// the time it was last asked at.
    struct Keys {
        length: f32,
        first: Quat,
        last: Option<Quat>,
        asked: std::cell::Cell<Option<f32>>,
    }

    impl GobClip for Keys {
        fn length(&self) -> f32 {
            self.length
        }
        fn translation_at(&self, _: f32) -> Option<Vec3> {
            None
        }
        fn rotation_at(&self, seconds: f32) -> Option<Quat> {
            self.asked.set(Some(seconds));
            let last = self.last?;
            Some(if seconds >= self.length { last } else { self.first })
        }
    }

    fn keys(first: Quat, last: Option<Quat>) -> Keys {
        Keys {
            length: LENGTH,
            first,
            last,
            asked: std::cell::Cell::new(None),
        }
    }

    fn yawed(degrees: f32) -> Quat {
        Quat::from_yaw_pitch_roll(degrees, 0.0, 0.0)
    }

    /// `AnimClip::GetRootRotation` (0x00A39300): the orientation is the y axis of `Multiply(gob, base)` (0x00A393F0 to
    /// 0x00A393FC push the base as b and the scaled gob as a; `Quaternion::Multiply` 0x004CB640 is a*b): a gob track that
    /// pitches, on a base yawed 90, gives gob × base, not base × gob.
    #[test]
    fn get_root_rotation_0x00a39300_multiplies_the_gob_by_the_base() {
        let pitched = Quat::from_yaw_pitch_roll(0.0, 30.0, 0.0);
        let motion = RootMotion::start(
            keys(pitched, Some(pitched)),
            Vec3::ZERO,
            Vec3::from_angle(90.0),
            1.0,
            1.0,
            1.0,
        );
        let (_, orientation) = motion.root_pose(motion.clip.as_ref().unwrap());
        assert_eq!(orientation, (pitched * motion.base).y_axis());
        assert_ne!(orientation, (motion.base * pitched).y_axis());
    }

    /// `AnimClip::HasGobYaw` (0x00A394F0, the `JZ` at 0x00A39521): with no rotation track, `GetGobRotation` (0x00A38F70)
    /// answers false and so does `HasGobYaw`.
    #[test]
    fn has_gob_yaw_0x00a394f0_is_false_without_a_rotation_track() {
        assert!(!has_gob_yaw(&keys(yawed(90.0), None)));
    }

    /// `AnimClip::HasGobYaw` (0x00A394F0, `GetLengthMs` 0x00A38ED0 handed to `GetGobRotation` at 0x00A3951A): the rotation is
    /// sampled at the clip's length in whole milliseconds, so a turn keyed only at the end decides it; a length with a
    /// fraction of a millisecond is sampled at the whole milliseconds under it.
    #[test]
    fn has_gob_yaw_0x00a394f0_samples_the_rotation_at_the_length_in_whole_ms() {
        let end_turn = keys(Quat::IDENTITY, Some(yawed(90.0)));
        assert!(has_gob_yaw(&end_turn));
        assert_eq!(end_turn.asked.get(), Some(ms_seconds(length_ms(&end_turn))));

        let ragged = Keys {
            length: 1.0006,
            ..keys(Quat::IDENTITY, Some(yawed(90.0)))
        };
        assert_eq!(length_ms(&ragged), 1000);
        has_gob_yaw(&ragged);
        assert_eq!(ragged.asked.get(), Some(ms_seconds(1000)));
    }

    /// `AnimClip::HasGobYaw` (0x00A394F0, `FABS` at 0x00A3952D, `FCOMP` against [`GOB_YAW_EPSILON`] at
    /// 0x00A3953A): a yaw above the epsilon in absolute value is a turn, either way.
    #[test]
    fn has_gob_yaw_0x00a394f0_is_true_for_a_turn_either_way() {
        for degrees in [90.0, -90.0, 0.5, -0.5] {
            assert!(has_gob_yaw(&keys(Quat::IDENTITY, Some(yawed(degrees)))), "{degrees}");
        }
    }

    /// `AnimClip::HasGobYaw` (0x00A394F0, `TEST AH, 0x41` / `JNZ` at 0x00A39542): a rotation with no yaw (the identity, a pitch
    /// alone, a roll alone) is no turn.
    #[test]
    fn has_gob_yaw_0x00a394f0_is_false_for_a_rotation_with_no_yaw() {
        for last in [
            Quat::IDENTITY,
            Quat::from_yaw_pitch_roll(0.0, 30.0, 0.0),
            Quat::from_yaw_pitch_roll(0.0, 0.0, 30.0),
        ] {
            assert!(!has_gob_yaw(&keys(Quat::IDENTITY, Some(last))), "{last:?}");
        }
    }

    /// `AnimClip::HasGobYaw` (0x00A394F0, `Quaternion::Yaw` at 0x00A39528 of the rotation `GetGobRotation` wrote): the yaw is
    /// the end rotation's own, with no first key taken off: a clip turned 90 from its first key to its last turns, and one
    /// that ends at no yaw does not, whatever its first key.
    #[test]
    fn has_gob_yaw_0x00a394f0_takes_no_first_key_off() {
        assert!(has_gob_yaw(&keys(yawed(90.0), Some(yawed(90.0)))));
        assert!(!has_gob_yaw(&keys(yawed(90.0), Some(Quat::IDENTITY))));
    }
}

#[cfg(test)]
mod ease_tests {
    use super::*;

    /// A corpse is placed plainly (ApplyRootMotion 0x006A3150, +0x420 set): the clip's x and y, the ground's z, never a z
    /// the clip or a table under it gives.
    #[test]
    fn a_dead_creatures_root_motion_is_a_plain_placement_at_the_ground() {
        assert_eq!(
            plain_placement(Vec3::new(-1.5, -3.3, 0.83), 0.0),
            Vec3::new(-1.5, -3.3, 0.0)
        );
    }

    /// Fixture: a frame's whole milliseconds.
    const FRAME_MS: i32 = 16;
    /// Fixture: a play rate of one half.
    const HALF_RATE: f32 = 0.5;
    /// Fixture: the milliseconds a frame of [`FRAME_MS`] makes at [`HALF_RATE`].
    const HALF_RATE_STEP_MS: i32 = 8;
    /// Fixture: the plain play rate.
    const PLAIN_RATE: f32 = 1.0;
    /// Fixture: a frame too short to step at a rate under 1 (a millisecond at nine tenths is under 1).
    const SHORT_FRAME_MS: i32 = 1;
    /// Fixture: nine tenths.
    const SLOW_RATE: f32 = 0.9;

    #[test]
    fn root_motion_update_0x00a65ed0_eases_by_the_ms_not_the_scaled_step() {
        // At a rate of one half a frame advances the clip half its ms, and the lerps' share is the whole ms over what is left (0x00A65F4C).
        assert_eq!(
            root_motion_update(FRAME_MS, HALF_RATE),
            Some(RootUpdate {
                step_ms: HALF_RATE_STEP_MS,
                lerp_ms: FRAME_MS
            })
        );
        assert_eq!(
            root_motion_update(FRAME_MS, PLAIN_RATE),
            Some(RootUpdate {
                step_ms: FRAME_MS,
                lerp_ms: FRAME_MS
            })
        );
        // A step under 1 returns before anything is eased (0x00A65F16).
        assert_eq!(root_motion_update(SHORT_FRAME_MS, SLOW_RATE), None);
    }

    #[test]
    fn the_lerp_closes_on_its_target_by_the_end_time() {
        let (from, target) = (Vec3::ZERO, Vec3::new(3.0, 0.0, 0.0));
        // A step of 17 ms with 341 ms left covers a twentieth of the way; the last step, all that is left.
        let p = lerp_toward(from, target, 17, 17, 341);
        assert!((p.x - 3.0 * 17.0 / 324.0).abs() < 1e-5, "{p:?}");
        let last = lerp_toward(from, target, 400, 17, 341);
        assert!(last.distance(target) < 1e-5, "a share capped at 1: {last:?}");
        // Past the end it holds.
        assert_eq!(
            lerp_toward(Vec3::new(1.0, 0.0, 0.0), target, 17, 341, 341),
            Vec3::new(1.0, 0.0, 0.0)
        );
        // Frames of 17 ms reach the target at the end.
        let (mut at, mut ms) = (from, 0);
        while ms < 341 {
            ms += 17;
            at = lerp_toward(at, target, 17, ms, 341);
        }
        assert!((at.x - target.x).abs() < 1e-4, "{at:?}");
    }

    /// `RootMotion::Update` (0x00A65ED0, 0x00A65F92-0x00A65FA4): a place at or within [`ROOT_EASE_EPSILON`] of its target is
    /// left where it is, whatever the share.
    #[test]
    fn root_motion_update_0x00a65ed0_leaves_a_place_on_its_target() {
        let from = Vec3::new(1.0, 2.0, 0.0);
        let target = from + Vec3::new(ROOT_EASE_EPSILON / 2.0, 0.0, 0.0);
        assert_eq!(lerp_toward(from, target, 100, 0, 100), from);
    }

    /// `RootMotion::Update` (0x00A65ED0, 0x00A65FB0): the place goes along `Vector3::Normalized` (0x00451A30) of what is left,
    /// which is (1, 0, 0) for a squared length of 1e-6 or less: half a millimetre short along +y, the whole share steps it half
    /// a millimetre along +x.
    #[test]
    fn root_motion_update_0x00a65ed0_steps_a_place_within_a_millimetre_along_x() {
        let target = Vec3::new(0.0, 0.0005, 0.0);
        let p = lerp_toward(Vec3::ZERO, target, 100, 0, 100);
        assert!((p.x - 0.0005).abs() < 1e-8 && p.y == 0.0 && p.z == 0.0, "{p:?}");
    }

    #[test]
    fn the_yaw_takes_the_shortest_way() {
        // 0x00A65ED0: from 170 to -170 degrees is 20 to the left across the half turn, not 340 to the right; half the
        // share is half of it.
        let from = Quat::from_yaw_pitch_roll(170.0, 0.0, 0.0);
        let half = lerp_yaw(from, -170.0, 25, 50, 100);
        assert!(
            (half.yaw() + 180.0).abs() < 1e-3 || (half.yaw() - 180.0).abs() < 1e-3,
            "{}",
            half.yaw()
        );
        let whole = lerp_yaw(from, -170.0, 50, 50, 100);
        assert!((whole.yaw() + 170.0).abs() < 1e-3, "{}", whole.yaw());
    }

    /// 0x00A65ED0: at or past the end the orientation stays; a turn left of 1e-6 degrees or less leaves it as it is.
    #[test]
    fn root_motion_update_0x00a65ed0_eases_nothing_past_the_end_or_when_faced() {
        let from = Quat::from_yaw_pitch_roll(40.0, 0.0, 0.0);
        assert_eq!(lerp_yaw(from, -90.0, 10, 100, 100), from);
        assert_eq!(lerp_yaw(from, 40.0, 10, 0, 100), from);
    }

    /// `HasGobYaw` (0x00A394F0): a rotation sampled at the clip's length that is not a yaw (identity, or a pitch alone) is no turn;
    /// a quarter turn about z is one, whatever the first key was.
    #[test]
    fn has_gob_yaw_tests_the_absolute_rotation_at_the_length() {
        let half = std::f32::consts::FRAC_PI_4.sin_cos();
        assert!(!rotation_turns(crate::math::Quat::IDENTITY));
        assert!(
            !rotation_turns(crate::math::Quat::from_xyzw(half.0, 0.0, 0.0, half.1)),
            "a pitch about x is not a yaw"
        );
        assert!(rotation_turns(crate::math::Quat::from_xyzw(0.0, 0.0, half.0, half.1)));
    }
}
