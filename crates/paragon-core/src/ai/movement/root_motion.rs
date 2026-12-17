//! A clip's root motion (`RootMotion`, #353): while a start, stop or turn clip with a gob track plays, its gob channels
//! place and turn the creature, not the movement controller (DAOLib #287 reads the file; dev/ANIMATION.md, the reading
//! of #351).
//!
//! The state is the exe's, field by field: the place it started from (+0), its base turn (+0x10, the yaw of the
//! creature's orientation as the clip began, `RootMotion::Start` 0x00A65BD0), the turn its translation is expressed in
//! (+0x20, the base with what the yaw scale adds to the clip's end turn, `SetYawScale` 0x00A65D10), the play rate
//! (+0x30), the translation and yaw scales (+0x34, +0x38), the clip's time in whole milliseconds (+0x3C), the clip
//! (+0x40), a placement's target place and yaw (+0x50, +0x60) with its end time (+0x64) and the three flags +0x68 (ease
//! the place), +0x69 (ease the yaw) and +0x6A (run with no clip, a lunge's), and the second rate +0x6C, the animation's
//! time scale (0 while the animation is paused, `AnimBase::SetAnimationPaused` 0x00A5D820). `RootMotion::Update`
//! (0x00A65ED0) answers the creature's place and orientation vector; the app steps the place through the creature's
//! capsule (`ApplyRootMotion` 0x006A3150, vtable +0x11C) and turns the drawn model.
//!
//! One record a creature, never replaced (the exe's is by value at `AnimBase+0x80`): it lives on the creature
//! ([`crate::game::combat::CreatureData::root_motion`]) from its making, and every play writes into it. A play
//! (`RootMotion::Start` 0x00A65BD0, [`RootMotion::play`]) replaces the clip, its time, the place, the turn and the
//! rate, and leaves the placement's targets, its end time, the three flags and the pause; a swing's lunge
//! ([`RootMotion::start_lunge`], 0x006A3C50) sets its target and flags beside whatever clip is held.

mod clip;
mod placement;
mod update;

pub(crate) use clip::rotation_ms;
pub use clip::{Clip, GobClip, length_ms};
pub use placement::{applied_orientation, plain_placement};
pub use update::{Pose, root_step_ms};

use crate::math::{Quat, Vec3};
use clip::{has_gob_yaw, scaled};

/// A creature's root motion record, as the world holds it.
pub type Record = RootMotion<Clip>;

/// The second rate of an animation that runs, and of one paused (`AnimBase::SetAnimationPaused` 0x00A5D820: 1.0 or
/// 0.0).
const RUNNING: f32 = 1.0;
const PAUSED: f32 = 0.0;

/// A creature's root motion (`RootMotion`): `C` is the clip it holds.
#[derive(Clone, Debug)]
pub struct RootMotion<C> {
    /// The clip held (+0x40); none for a swing's lunge, which runs with no clip (+0x6A).
    clip: Option<C>,
    /// The animation table's row of the clip held (the clip object's +0xC, which `ClearTransition` 0x00A6A2B0 compares
    /// with the transition row at 0x00A6A2CA, and whose name `AnimBase::StopAnimation` 0x00A606B0 compares with the
    /// clip stopped), where its starter named it ([`Self::of_row`]); none for a lunge, which holds no clip.
    clip_row: Option<i32>,
    /// The root motion's place (+0): where it started, moved toward the placement's target while that eases.
    place: Vec3,
    /// The base turn (+0x10): the yaw of the creature's orientation at the start, the controller's turns since added
    /// (`AddRotation` 0x00A65E60) where the clip has no turn of its own, eased toward a placement's yaw.
    base: Quat,
    /// The turn the clip's translation is expressed in (+0x20): the base with the yaw scale's share of the clip's end
    /// turn (`SetYawScale` 0x00A65D10).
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
    /// A placement's target place (+0x50, eased toward while +0x68 is set) and yaw in degrees (+0x60, while +0x69 is
    /// set).
    target: Option<Vec3>,
    target_yaw: Option<f32>,
    /// The time the placement's ease ends at (+0x64), ms.
    end_ms: i32,
    /// +0x6A: the update runs with no clip held (a lunge).
    no_clip: bool,
    /// Whether the clip turns by itself (`AnimClip::HasGobYaw` 0x00A394F0, which `UpdateMovement` 0x006BBA83 asks):
    /// where it does not, the controller's turn of the frame turns the base.
    turns: bool,
    /// The controller's turn this frame, degrees, not yet given to the base ([`Self::turn_by`]).
    turn: f32,
}

impl<C> Default for RootMotion<C> {
    /// The record as the animation base makes it (`RootMotion::RootMotion` 0x00A65B70): no clip, nothing to ease, the
    /// animation running (+0x6C 1.0), the scales 1.0 and the play rate 0.0 (+0x30), so a record no play has started
    /// stands still whatever its flags ask.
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

    /// `RootMotion::Start` (0x00A65BD0), run at a play of a clip on the body or on the transition node: the clip held
    /// is `clip` where it has a gob track (the caller gives none for one without, `AnimClip::HasGobAnim` 0x00A38F20),
    /// the time 0, the place the creature's, the base and the frame the yaw of its orientation (`Quaternion::Yaw`
    /// 0x004EE310, then `FromYawPitchRoll` 0x004EE200), the rate the play's, both scales 1. The placement's targets,
    /// its end time, the three flags +0x68..+0x6A and the pause (+0x6C) stay: a lunge or an effect's placement outlives
    /// the play after it.
    pub fn play(&mut self, clip: Option<C>, place: Vec3, orientation: Vec3, rate: f32) {
        self.turns = clip.as_ref().is_some_and(has_gob_yaw);
        self.clip = clip;
        self.clip_row = None;
        self.time_ms = 0;
        self.init(place, orientation);
        self.rate = rate;
        self.translation_scale = 1.0;
        self.yaw_scale = 1.0;
        self.turn = 0.0;
    }

    /// `RootMotion::Init` (0x00A65C80), which `CCObject::PlayOnAnimBase` (0x006958F0) runs after every play of its
    /// row, the looping row the base kept included: the place the creature's, the base and the frame the yaw of its
    /// orientation; the clip, its time and its rate stay.
    pub fn init(&mut self, place: Vec3, orientation: Vec3) {
        let base = Quat::from_yaw_pitch_roll(orientation.to_angle(), 0.0, 0.0);
        self.place = place;
        self.base = base;
        self.frame = base;
    }

    /// The controller's scales after a transition clip's play (`PlayTransition` 0x00A6A300: `SetTranslationScale`, then
    /// `SetYawScale` 0x00A65D10, which turns the frame).
    pub fn set_scales(&mut self, translation_scale: f32, yaw_scale: f32) {
        self.translation_scale = translation_scale;
        self.set_yaw_scale(yaw_scale);
    }

    /// `RootMotion::SetYawScale` (0x00A65D10): the scale kept (+0x38); within 1e-6 of 1 the frame is the base, else,
    /// with a clip, the base turned by the clip's end rotation (at `GetLengthMs`) with its yaw, pitch and roll each
    /// times (scale - 1). The test is `FCOMP` of |scale - 1| against the float 1e-6 at 0x00B59720 with `TEST AH, 0x41`
    /// (0x00A65D35-0x00A65D40): less, equal or unordered take the base, so a NaN scale (a start's angle of a zero aim,
    /// `start_row`) frames by the base.
    fn set_yaw_scale(&mut self, scale: f32) {
        self.yaw_scale = scale;
        if (scale - 1.0).abs() > crate::math::TOLERANCE {
            if let Some(clip) = self.clip.as_ref() {
                let end = rotation_ms(clip, length_ms(clip));
                self.frame = scaled(end, scale - 1.0) * self.base;
            }
        } else {
            self.frame = self.base;
        }
    }
}

impl<C> RootMotion<C> {
    /// Names the row of the clip held (the clip's +0xC: what `ClearTransition` 0x00A6A2B0 compares with the transition
    /// row and `AnimBase::StopAnimation` 0x00A606B0 names the clip by).
    pub fn of_row(mut self, row: i32) -> Self {
        self.name_row(row);
        self
    }

    /// Names the row of the clip the last play holds (its +0xC).
    pub fn name_row(&mut self, row: i32) {
        self.clip_row = Some(row);
    }

    /// Part of `MovementController::StopClipTravelLeft` (0x00A636B0): the clip held (+0xC0) as the stop's travel
    /// measures it, at its own time (+0xBC, 0x00A6370C): its end translation and its gob translation then; none where
    /// it holds none or the clip has no gob track at its end.
    pub fn clip_translations(&self) -> Option<(Vec3, Option<Vec3>)>
    where
        C: GobClip,
    {
        let clip = self.clip.as_ref()?;
        let end = clip.translation_at(clip.length())?;
        Some((end, clip.translation_at(self.time_ms as f32 / 1000.0)))
    }

    /// `CCObject::IsRootMotionClipHeld` (0x00695670): the animation set's +0xC0 is a clip (a lunge holds none).
    pub fn is_root_motion_clip_held(&self) -> bool {
        self.clip.is_some()
    }

    /// The row of the clip held, where it was named ([`Self::of_row`]).
    pub fn clip_row(&self) -> Option<i32> {
        self.clip_row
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

    /// `AnimBase::SetAnimationPaused` (0x00A5D820), the record's half: the second rate (+0x6C) 0 while `paused`,
    /// else 1.
    pub fn set_paused(&mut self, paused: bool) {
        self.time_scale = if paused { PAUSED } else { RUNNING };
    }

    /// The controller's turn this frame in degrees (`UpdateMovement` 0x006BBA83: where the clip has no turn of its own,
    /// the turn the controller made is added to the root motion, `AddRotation` 0x00A65E60), given at the next update.
    pub fn turn_by(&mut self, degrees: f32) {
        self.turn = degrees;
    }

    /// `RootMotion::AddRotation` (0x00A65E60): the base and the frame each turned by `turn`, multiplied on the left.
    fn add_rotation(&mut self, turn: Quat) {
        self.base = turn * self.base;
        self.frame = turn * self.frame;
    }

    /// `RootMotion::Reset` (0x00A65CF0): with a clip held, the time, the clip, the end time and the flags +0x68..+0x6A
    /// zeroed; with none (a lunge), nothing.
    pub fn reset(&mut self) {
        if self.clip.is_none() {
            return;
        }
        self.time_ms = 0;
        self.clip = None;
        self.end_ms = 0;
        self.clear_flags();
    }

    /// AnimBase::StopTreeAnimations (0x00A60FC0) calls StopAnimation for each node with a clip.
    /// Only the held row's name can match, even when another tree currently supplies that row.
    pub fn stop_tree_animations(&mut self, data: &dyn crate::world::game::Data, tree: &paragon_formats::anb::Tree) {
        let Some(row) = self.clip_row.filter(|_| self.clip.is_some()) else {
            return;
        };
        let name = crate::animation::rows::name_or_empty(data, row);
        if let Some(node) = tree
            .nodes
            .iter()
            .find(|node| !node.file.is_empty() && node.name == name)
        {
            self.stop_animation(data, &node.name);
        }
    }

    /// Part of `AnimBase::StopAnimation` (0x00A606B0): its root motion's half, for the stopped clip named `clip` (its
    /// animation tree node's name, as the stop is given it): where a clip is held (+0xC0 of the set, tested at
    /// 0x00A606C1) and its row's name (`GdaTables::GetAnimNameOrEmpty` 0x005CB810 of the clip's +0xC, called at
    /// 0x00A606C9; [`crate::animation::rows::name_or_empty`]) is `clip`, compared with case (`std::operator==`
    /// 0x004C0DE0, called at 0x00A606D4), the root motion is reset ([`Self::reset`], the call at 0x00A606E3). Any other
    /// clip stopped, or a lunge (no clip held), leaves it running. Answers whether it was reset.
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

#[cfg(test)]
mod ease_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) use tests::holding_a_clip;
