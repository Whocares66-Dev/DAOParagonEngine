//! The body tilt's rules (issue #72, #392; creature/tilt.rs is the Bevy side): lib-agent-2's reading of the engine (GOG exe):
//! the per-frame routine 0x006A7AE0 over the target 0x006A7520, DAOLib dev/PATHFINDING.md (the tilt section).
//!
//! - **The target:** each ground normal n gives q = ShortestArc(Z, n) * Rz(heading); the pitch is the elevation of q's forward
//!   axis, the roll the twist left once the yaw and pitch are peeled off (positive pitch nose up, positive roll right side
//!   down). Precision 0: the one normal at the creature. Precision 1: GroundHeight's normals at pos +- facing * PerSpace,
//!   from the creature's height up, the two (pitch, roll) pairs averaged; a missed ray gives 0 and 0. Clamped to the limits.
//! - **The slew,** per axis: cur += sign(d) * min(w * k * dt, |d|), w = 180 (1 - t) + 720 t degrees a second, t = min(|d| /
//!   180, 1); k 0.2 running, 0.8 walking, 0.1 standing with a root-motion clip held, 1 otherwise ([`rate`]).
//!
//! - **When the target is taken:** only while the creature's placement mark is set ([`Tilt`]); after `BuildModel` the tilt snaps.
//!
//! The rate factor is chosen by the creature's movement mode (+0xB20) at 0x006A7AF7 to 0x006A7B26: mode 2 the float at 0x00C021E4
//! (0.2), mode 1 the one at 0x00C021E8 (0.8), and mode 0 with a root-motion clip held (`IsRootMotionClipHeld` 0x00695670, the
//! animation set's +0xC0) the one at 0x00C021EC (0.1); else 1.

use crate::math::angle::degrees_to_radians;
use crate::math::{Quat, Vec3};

/// The limit corpses and sleepers take, degrees (`s_terrainTiltMinLimitDegrees`, the float at 0x00C021D8 that
/// `UpdateTerrainTilt` 0x006A7520 raises both limits to at 0x006A75A9).
pub const LYING: f32 = 60.0;

/// What an appearance's row gives the tilt.
#[derive(Clone, Copy, Debug, Default)]
pub struct Params {
    pub pitch: f32,
    pub roll: f32,
    pub precision: i32,
    pub space: f32,
    pub height: f32,
}

/// The (pitch, roll) a ground normal gives a creature of this orientation vector (the object's +0x130); the roll is
/// `Quaternion::Roll` (0x004EE420, [`Quat::roll`]).
pub fn sample(normal: Vec3, orientation: Vec3) -> (f32, f32) {
    // The heading's turn about z: the orientation's bearing (`Vector3::ToAngle`, the call at 0x006A761C, degrees) times
    // the double at 0x00AF14C0 (0x006A7629), the radians `Quaternion::FromAxisAngle` takes about `Vector3::UnitZ`.
    let heading = Quat::from_axis_angle(Vec3::Z, degrees_to_radians(orientation.to_angle()));
    // `Quaternion::FromTo` (0x004EDF80) of `Vector3::UnitZ` and the normal, times that turn (`Multiply`), as
    // `UpdateTerrainTilt` (0x006A7520) builds it.
    let q = Quat::from_to(Vec3::Z, normal) * heading;
    (q.pitch(), q.roll())
}

/// The slew's weight: 180 degrees a second for a small distance, 720 for a half turn or more.
pub fn weight(distance: f32) -> f32 {
    let t = (distance.abs() / 180.0).min(1.0);
    180.0 * (1.0 - t) + 720.0 * t
}

/// The distance, degrees, under which an axis is put on its target rather than slewed (the float at 0x00B0F2A4 that
/// `UpdateBodyTilt` 0x006A7AE0 compares each axis's distance with, 0x006A7BAC and 0x006A7C4C).
pub const ON_TARGET: f32 = 1e-6;

/// An axis's step toward its target, degrees (`UpdateBodyTilt` 0x006A7AE0, 0x006A7B86 to 0x006A7CBA): within [`ON_TARGET`]
/// it is put on the target, else it moves toward it by `w * rate * dt`, not past it.
pub fn step(current: f32, target: f32, w: f32, rate: f32, dt: f32) -> f32 {
    let d = target - current;
    if d.abs() < ON_TARGET {
        return target;
    }
    current + d.signum() * (w * rate * dt).min(d.abs())
}

/// The slew's rate factor in movement mode 2, running (`s_bodyTiltRateScaleMode2`, 0x00C021E4: bytes CD CC 4C 3E).
pub const RATE_RUNNING: f32 = 0.2;
/// In movement mode 1, walking (`s_bodyTiltRateScaleMode1`, 0x00C021E8: CD CC 4C 3F).
pub const RATE_WALKING: f32 = 0.8;
/// At rest while a root-motion clip is held (`s_bodyTiltRateScaleRootMotion`, 0x00C021EC: CD CC CC 3D).
pub const RATE_ROOT_MOTION: f32 = 0.1;

/// The creature's movement state (+0xB20, `MovementController::sound_state`) standing: the one state in which a held
/// root-motion clip slows the tilt (`TEST EAX, EAX` at 0x006A7B11).
pub const STATE_STANDING: u8 = 0;
/// Walking (`CMP EAX, 0x1` at 0x006A7B04).
pub const STATE_WALKING: u8 = 1;
/// Running (`CMP EAX, 0x2` at 0x006A7AF7).
pub const STATE_RUNNING: u8 = 2;

/// The slew's rate factor (`UpdateBodyTilt` 0x006A7AE0, 0x006A7AF7 to 0x006A7B26), by the creature's movement state (+0xB20)
/// alone, no speed read: 0.2 running (2), 0.8 walking (1), 0.1 standing (0) with a root-motion clip held
/// (`IsRootMotionClipHeld` 0x00695670, asked only then, 0x006A7B17), 1 otherwise: stopping (3) and a standing turn (4) too,
/// a clip held or not (`JNZ` at 0x006A7B13 keeps the 1 stored at 0x006A7AF3).
///
/// The tilt it slews is read by the exe from the model's quaternion (`AnimBase::GetOrientation` at 0x006A7B35, its yaw at
/// 0x006A7B3F) and written back with that yaw; here [`Tilt`] keeps the pitch and roll themselves and the app turns a body
/// node under the creature, whose own transform holds the yaw, so no quaternion is read back or rebuilt.
pub fn rate(state: u8, root_motion_clip_held: bool) -> f32 {
    match state {
        STATE_RUNNING => RATE_RUNNING,
        STATE_WALKING => RATE_WALKING,
        STATE_STANDING if root_motion_clip_held => RATE_ROOT_MOTION,
        _ => 1.0,
    }
}

/// The (pitch, roll) in degrees a creature at `at` of orientation vector `orientation` is to tilt to: its limits (raised to [`LYING`] with a
/// precision of 1 while it lies dying), by the normal `probe` finds under a point (the physics scene's), clamped.
pub fn target(
    probe: impl Fn(Vec3) -> Option<Vec3>,
    p: Params,
    at: Vec3,
    orientation: Vec3,
    limits: (f32, f32),
    precision: i32,
) -> (f32, f32) {
    let (pitch, roll) = match precision {
        0 => probe(at).map_or((0.0, 0.0), |n| sample(n, orientation)),
        1 => {
            // The orientation vector times the personal space (`Vector3::Scale3` of +0x130, 0x006A7520), ahead and behind.
            let forward = orientation.xy() * p.space;
            let lift = at.z + p.height;
            let (ahead, behind) = ((at.xy() + forward).extend(lift), (at.xy() - forward).extend(lift));
            match [probe(ahead), probe(behind)] {
                [Some(a), Some(b)] => {
                    let (pa, ra) = sample(a, orientation);
                    let (pb, rb) = sample(b, orientation);
                    ((pa + pb) * 0.5, (ra + rb) * 0.5)
                }
                _ => (0.0, 0.0),
            }
        }
        _ => (0.0, 0.0),
    };
    (clamp_to_limit(pitch, limits.0), clamp_to_limit(roll, limits.1))
}

/// An angle held to ±`limit` as `UpdateTerrainTilt` (0x006A7520) does it, pitch at 0x006A78F4 and roll at 0x006A7953: `v` is
/// the angle where it is above `-limit`, else `-limit`; `limit` where `v` is not below it (a NaN `limit` too), else the angle
/// where it is above `-limit`, else `-limit`. A negative limit gives the limit itself (no panic, as `f32::clamp` would), and a
/// NaN angle gives `-limit`.
pub fn clamp_to_limit(angle: f32, limit: f32) -> f32 {
    let low = -limit;
    let v = if low < angle { angle } else { low };
    // Below the limit: the angle or -limit; not below it, or unordered with it (a NaN limit): the limit (0x006A792A's JP).
    if v < limit {
        if low < angle { angle } else { low }
    } else {
        limit
    }
}

/// The limits and precision a creature tilts by: its appearance's, or while it lies dying at least [`LYING`] and precision 1.
pub fn limits_of(p: &Params, lying: bool) -> ((f32, f32), i32) {
    if lying {
        ((p.pitch.max(LYING), p.roll.max(LYING)), 1)
    } else {
        ((p.pitch, p.roll), p.precision)
    }
}

/// A creature's body tilt as `CCCreature` keeps it: the tilt now (read from the model's orientation in the exe), the target
/// (+0xB30, +0xB34), the slew weights (+0xB38, +0xB3C) and the placement mark (+0xB40 dirty, +0xB41 apply at once).
///
/// The target is not found every frame: `UpdateTerrainTilt` (0x006A7520) takes it only while the mark is set, on a full update
/// outside the dialog and cutscene modes, and clears it at its end (0x006A7ACB). The mark is set by
/// [`mark_placement_dirty`](Self::mark_placement_dirty) (`CCCreature::MarkPlacementDirty` 0x0069EE60, the only setter), which
/// the exe calls from `Play` on a change of the animation's `State` ([`played`](Self::played), 0x006AA884), from
/// `OnPositionChanged` (0x006B60F1) and `OnOrientationChanged` (0x006A019C) with no snap, and from `BuildModel` (0x006BE1E1)
/// with it ([`built`](Self::built)). With the snap set the weights are left alone and `UpdateBodyTilt` (0x006A7AE0) puts the
/// tilt on its target (0x006A7BCD, 0x006A7C57) instead of slewing; the snap flag is never cleared but by the next mark.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tilt {
    pitch: f32,
    roll: f32,
    wanted: (f32, f32),
    weights: (f32, f32),
    dirty: bool,
    at_once: bool,
}

impl Tilt {
    /// A creature as `BuildModel` leaves it (0x006BE1E1: marked, to apply at once); the constructor's (0x006BA523 to 0x006BA549)
    /// target, weights and tilt are 0.
    pub fn built() -> Self {
        let mut tilt = Self::default();
        tilt.mark_placement_dirty(true);
        tilt
    }

    /// `CCCreature::MarkPlacementDirty` (0x0069EE60): the target is to be found again, and `at_once` rewrites the snap flag.
    pub fn mark_placement_dirty(&mut self, at_once: bool) {
        self.dirty = true;
        self.at_once = at_once;
    }

    /// Part of `CCCreature::Play`: `CCCreature::Play` (0x006AA7E0) of an animation the creature has: the mark (0x006AA884, no snap) when the new animation's
    /// `State` is 1 (`iVar3 == 1`) or is not the one of the animation it leaves (`GetAnimState`, [`super::rows::state_of`]).
    /// Left: the app calls this for each play its clip set records, which counts a replacement's clip played for a row the
    /// creature lacks (no mark in the exe, the JZ at 0x006AA852) and the plays made on the animation base without this
    /// function; telling them apart needs each of the clip set's callers read against its own exe function.
    pub fn mark_placement_on_state_change(&mut self, old_state: i32, new_state: i32) {
        if new_state == super::rows::STATE_LYING || old_state != new_state {
            self.mark_placement_dirty(false);
        }
    }

    /// The tilt now, degrees.
    pub fn current(&self) -> (f32, f32) {
        (self.pitch, self.roll)
    }

    /// One full update of the creature (`UpdateBodyTilt` 0x006A7AE0, whose first call is `UpdateTerrainTilt` 0x006A7520): with the
    /// mark set, no dialog or cutscene mode (0x006A7548) and an area (0x006A75EB), `target` finds the target, the weights follow
    /// it unless the snap flag is set, and the mark is cleared; then the tilt slews to the target at `rate`, or snaps to it.
    /// Answers the tilt when it moved.
    pub fn update(
        &mut self,
        mode: crate::gui::GameMode,
        has_area: bool,
        rate: f32,
        dt: f32,
        target: impl FnOnce() -> (f32, f32),
    ) -> Option<(f32, f32)> {
        if self.dirty && !matches!(mode, crate::gui::GameMode::Dialog | crate::gui::GameMode::Cutscene) && has_area {
            self.wanted = target();
            if !self.at_once {
                self.weights = (weight(self.wanted.0 - self.pitch), weight(self.wanted.1 - self.roll));
            }
            self.dirty = false;
        }
        let (pitch, roll) = if self.at_once {
            self.wanted
        } else {
            (
                step(self.pitch, self.wanted.0, self.weights.0, rate, dt),
                step(self.roll, self.wanted.1, self.weights.1, rate, dt),
            )
        };
        let moved = (pitch, roll) != (self.pitch, self.roll);
        (self.pitch, self.roll) = (pitch, roll);
        moved.then_some((pitch, roll))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The orientation vector whose bearing is `yaw` radians from +y.
    fn facing(yaw: f32) -> Vec3 {
        Vec3::new(-yaw.sin(), yaw.cos(), 0.0)
    }

    #[test]
    fn flat_ground_is_level() {
        let (p, r) = sample(Vec3::new(0.0, 0.0, 1.0), facing(0.7));
        assert!(p.abs() < 1e-3 && r.abs() < 1e-3);
    }

    #[test]
    fn a_rise_ahead_is_nose_up() {
        // Heading +y (yaw 0); the ground rises along +y, so its normal leans back (-y).
        let (p, r) = sample(Vec3::new(0.0, -0.2, 1.0), Vec3::Y);
        assert!((p - 11.31).abs() < 0.1, "{p}");
        assert!(r.abs() < 1e-3);
    }

    #[test]
    fn lower_on_the_right_is_roll_positive() {
        // The ground falls toward +x (the right of a creature heading +y): the normal leans to +x.
        let (p, r) = sample(Vec3::new(0.2, 0.0, 1.0), Vec3::Y);
        assert!((r - 11.31).abs() < 0.1, "{r}");
        assert!(p.abs() < 1e-3);
    }

    #[test]
    fn the_slew_is_capped_by_its_distance() {
        assert_eq!(step(0.0, 1.0, 720.0, 1.0, 1.0), 1.0);
        assert!((step(0.0, 10.0, 180.0, 0.8, 0.01) - 1.44).abs() < 1e-4);
        assert_eq!(weight(180.0), 720.0);
    }

    /// A lying creature tilts by at least 60 degrees at precision 1, whatever its appearance.
    #[test]
    fn a_dying_creature_lies_along_the_slope() {
        let p = Params {
            pitch: 16.0,
            roll: 4.0,
            precision: 0,
            ..Params::default()
        };
        assert_eq!(limits_of(&p, false), ((16.0, 4.0), 0));
        assert_eq!(limits_of(&p, true), ((60.0, 60.0), 1));
    }

    use crate::gui::GameMode;
    use std::cell::{Cell, RefCell};

    /// Limits wide enough to leave any angle as it is.
    const WIDE: (f32, f32) = (90.0, 90.0);

    /// UpdateTerrainTilt (0x006A753C-0x006A7555): in the dialog and cutscene modes, or with no mark, no target is taken and the
    /// mark stays for the first update after.
    #[test]
    fn no_target_is_taken_in_dialog_or_cutscene_or_unmarked() {
        let asked = Cell::new(0);
        let target = || {
            asked.set(asked.get() + 1);
            (4.0, 2.0)
        };
        let mut tilt = Tilt::default();
        tilt.update(GameMode::Explore, true, 1.0, 0.01, target);
        assert_eq!(asked.get(), 0, "unmarked");
        tilt.mark_placement_dirty(true);
        for mode in [GameMode::Dialog, GameMode::Cutscene] {
            assert_eq!(tilt.update(mode, true, 1.0, 0.01, target), None);
        }
        assert_eq!(asked.get(), 0);
        assert_eq!(tilt.update(GameMode::Combat, true, 1.0, 0.01, target), Some((4.0, 2.0)));
        assert_eq!(asked.get(), 1);
    }

    /// With no area (slot 0xA0 null, 0x006A75EB) no target is taken and the mark is kept.
    #[test]
    fn no_area_takes_no_target_and_keeps_the_mark() {
        let mut tilt = Tilt::default();
        tilt.mark_placement_dirty(true);
        assert_eq!(tilt.update(GameMode::Explore, false, 1.0, 0.01, || (3.0, 1.0)), None);
        assert_eq!(
            tilt.update(GameMode::Explore, true, 1.0, 0.01, || (3.0, 1.0)),
            Some((3.0, 1.0))
        );
    }

    /// The appearance's limits and precision; lying (State 1) raises each limit to at least LYING (0x00C021D8) and sets the
    /// precision to 1 (0x006A75A0-0x006A75D3), a limit already above it kept.
    #[test]
    fn lying_raises_the_limits_to_at_least_lying_and_the_precision_to_one() {
        let p = Params {
            pitch: 16.0,
            roll: LYING + 10.0,
            precision: 2,
            ..Params::default()
        };
        assert_eq!(limits_of(&p, false), ((16.0, LYING + 10.0), 2));
        assert_eq!(limits_of(&p, true), ((LYING, LYING + 10.0), 1));
    }

    /// Precision 0 (0x006A7654-0x006A76BC): the one normal at the creature under its heading.
    #[test]
    fn precision_zero_takes_the_one_normal_at_the_creature() {
        let at = Vec3::new(1.0, 2.0, 3.0);
        let asked = RefCell::new(Vec::new());
        let normal = Vec3::new(0.1, -0.2, 1.0);
        let probe = |a: Vec3| {
            asked.borrow_mut().push(a);
            Some(normal)
        };
        let p = Params {
            space: 2.0,
            height: 1.0,
            ..Params::default()
        };
        assert_eq!(target(probe, p, at, facing(0.5), WIDE, 0), sample(normal, facing(0.5)));
        assert_eq!(*asked.borrow(), [at]);
    }

    /// Precision 1: the ground ahead and behind by the personal space, raised by the height, the one ahead first; the two
    /// pairs averaged (0.5 at 0x006A78CF), and (0, 0) where either misses (0x006A7792, 0x006A77DD).
    #[test]
    fn precision_one_averages_ahead_and_behind_and_a_miss_is_level() {
        let p = Params {
            space: 2.0,
            height: 1.0,
            ..Params::default()
        };
        let at = Vec3::new(1.0, 2.0, 3.0);
        let ahead = Vec3::new(1.0, 4.0, 4.0);
        let behind = Vec3::new(1.0, 0.0, 4.0);
        let (na, nb) = (Vec3::new(0.0, -0.2, 1.0), Vec3::new(0.1, 0.0, 1.0));
        let asked = RefCell::new(Vec::new());
        let probe = |a: Vec3| {
            asked.borrow_mut().push(a);
            if a == ahead { Some(na) } else { Some(nb) }
        };
        let (pitch, roll) = target(probe, p, at, Vec3::Y, WIDE, 1);
        let (pa, ra) = sample(na, Vec3::Y);
        let (pb, rb) = sample(nb, Vec3::Y);
        assert!((pitch - (pa + pb) * 0.5).abs() < 1e-4 && (roll - (ra + rb) * 0.5).abs() < 1e-4);
        assert_eq!(asked.borrow()[0], ahead);
        assert_eq!(asked.borrow()[1], behind);
        let ahead_missed = |a: Vec3| (a != ahead).then_some(nb);
        assert_eq!(target(ahead_missed, p, at, Vec3::Y, WIDE, 1), (0.0, 0.0));
        let behind_missed = |a: Vec3| (a == ahead).then_some(na);
        assert_eq!(target(behind_missed, p, at, Vec3::Y, WIDE, 1), (0.0, 0.0));
    }

    /// The height the probes are raised by is the creature's `GetHeight(0)` (slot 0x1B0, 0x006A7603 to 0x006A7617): its
    /// appearance's Height, Height_F for a female, 1.8 where the row has none (0x00AFEBA0); the space is `PersonalSpace` (slot
    /// 0x9C, 0x006A76D4): the row's PerSpace, 0.6 where it has none (0x00AF7618).
    #[test]
    fn the_probes_take_the_creatures_own_height_and_personal_space() {
        use crate::world::World;
        use crate::world::state::object::ObjectType;
        struct Rows;
        impl crate::world::game::Data for Rows {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
                match (table, column, row) {
                    (crate::TABLE_APPEARANCE, "Height", 1) => Some(1.75),
                    (crate::TABLE_APPEARANCE, "Height_F", 1) => Some(1.5),
                    (crate::TABLE_APPEARANCE, "PerSpace", 1) => Some(0.25),
                    _ => None,
                }
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        let mut w = World::default();
        let area = w.module();
        let data: Option<&dyn crate::world::game::Data> = Some(&Rows);
        let probes = |w: &World, id: u32| {
            let p = Params {
                space: crate::game::combat::attack::reach::per_space_of(data, w.get(id).unwrap().appearance),
                height: crate::world::objects::get_height(w, data, id, true),
                ..Params::default()
            };
            let asked = RefCell::new(Vec::new());
            let probe = |a: Vec3| {
                asked.borrow_mut().push(a);
                Some(Vec3::Z)
            };
            target(probe, p, Vec3::new(0.0, 0.0, 2.0), Vec3::Y, WIDE, 1);
            asked.into_inner()
        };
        let man = w.add(ObjectType::Creature, "man", "man", area, Vec3::ZERO);
        w.get_mut(man).unwrap().appearance = 1;
        assert_eq!(
            probes(&w, man),
            [Vec3::new(0.0, 0.25, 3.75), Vec3::new(0.0, -0.25, 3.75)]
        );
        let woman = w.add(ObjectType::Creature, "woman", "woman", area, Vec3::ZERO);
        w.get_mut(woman).unwrap().appearance = 1;
        w.get_mut(woman).unwrap().state.insert("gender", 2);
        assert_eq!(
            probes(&w, woman),
            [Vec3::new(0.0, 0.25, 3.5), Vec3::new(0.0, -0.25, 3.5)]
        );
        let bare = w.add(ObjectType::Creature, "bare", "bare", area, Vec3::ZERO);
        w.get_mut(bare).unwrap().appearance = 99;
        let r = crate::game::combat::attack::reach::APPEARANCE_RADIUS;
        assert_eq!(
            probes(&w, bare),
            [Vec3::new(0.0, r, 2.0 + 1.8), Vec3::new(0.0, -r, 2.0 + 1.8)]
        );
    }

    /// A precision other than 0 or 1 is level and probes nothing (0x006A76C4).
    #[test]
    fn another_precision_is_level() {
        for precision in [2, -1] {
            let probe = |_: Vec3| -> Option<Vec3> { panic!("probed at precision {precision}") };
            assert_eq!(
                target(probe, Params::default(), Vec3::ZERO, Vec3::Y, WIDE, precision),
                (0.0, 0.0)
            );
        }
    }

    /// The clamp (0x006A78F4-0x006A79B0): within ±limit; a negative limit answers the limit itself; a NaN angle answers
    /// -limit; a NaN limit answers the limit.
    #[test]
    fn the_clamp_holds_to_the_limit_as_the_exe_does() {
        assert_eq!(clamp_to_limit(20.0, 16.0), 16.0);
        assert_eq!(clamp_to_limit(-20.0, 16.0), -16.0);
        assert_eq!(clamp_to_limit(5.0, 16.0), 5.0);
        assert_eq!(clamp_to_limit(5.0, -3.0), -3.0);
        assert_eq!(clamp_to_limit(-5.0, -3.0), -3.0);
        assert_eq!(clamp_to_limit(f32::NAN, 16.0), -16.0);
        assert!(clamp_to_limit(5.0, f32::NAN).is_nan());
        assert_eq!(clamp_to_limit(-7.0, 0.0), 0.0);
        // Through the target: both axes are clamped, a negative limit giving the limit.
        let steep = |_: Vec3| Some(Vec3::new(0.3, -0.6, 1.0));
        assert_eq!(
            target(steep, Params::default(), Vec3::ZERO, Vec3::Y, (-5.0, -2.0), 0),
            (-5.0, -2.0)
        );
    }

    /// The weights (0x006A7A3D-0x006A7AC5): 180 (1 - t) + 720 t degrees a second, t = min(|target - current| / 180, 1)
    /// measured from the tilt now; with the snap set the tilt goes to its target at once.
    #[test]
    fn the_weights_follow_the_distance_from_the_tilt_now_unless_snapping() {
        let mut tilt = Tilt::default();
        tilt.mark_placement_dirty(false);
        let (pitch, _) = tilt.update(GameMode::Explore, true, 1.0, 0.01, || (10.0, 0.0)).unwrap();
        assert!((pitch - 2.1).abs() < 1e-4, "{pitch}");
        // 180 or more from the tilt now: the full 720.
        tilt.mark_placement_dirty(false);
        let (pitch, roll) = tilt
            .update(GameMode::Explore, true, 1.0, 0.01, || (pitch + 200.0, -200.0))
            .unwrap();
        assert!(
            (pitch - 9.3).abs() < 1e-3 && (roll + 7.2).abs() < 1e-3,
            "{pitch} {roll}"
        );
        tilt.mark_placement_dirty(true);
        assert_eq!(
            tilt.update(GameMode::Explore, true, 1.0, 0.01, || (30.0, 4.0)),
            Some((30.0, 4.0))
        );
    }

    /// The target is kept (+0xB30, +0xB34) and the mark cleared (0x006A7ACB): later updates go on toward it without
    /// taking another.
    #[test]
    fn the_target_is_kept_and_the_mark_cleared() {
        let mut tilt = Tilt::default();
        tilt.mark_placement_dirty(false);
        tilt.update(GameMode::Explore, true, 1.0, 0.01, || (10.0, -10.0));
        for _ in 0..100 {
            tilt.update(GameMode::Explore, true, 1.0, 0.01, || unreachable!());
        }
        assert_eq!(tilt.current(), (10.0, -10.0));
    }

    /// The target of precision 0 is the one normal at the creature, clamped to the limits; a missed ray is level.
    #[test]
    fn the_target_is_clamped_to_the_limits_and_a_miss_is_level() {
        let steep = |_: Vec3| Some(Vec3::new(0.0, -0.6, 1.0));
        let (pitch, _) = target(steep, Params::default(), Vec3::ZERO, Vec3::Y, (16.0, 4.0), 0);
        assert_eq!(pitch, 16.0);
        let missed = |_: Vec3| None;
        assert_eq!(
            target(missed, Params::default(), Vec3::ZERO, Vec3::Y, (16.0, 4.0), 1),
            (0.0, 0.0)
        );
    }

    /// CCCreature::BuildModel 0x006BDC70 (MarkPlacementDirty(1) at 0x006BE1E1) and UpdateBodyTilt 0x006A7AE0 (0x006A7BCD): after a
    /// creature is built its tilt snaps to the target on the first full update instead of slewing.
    #[test]
    fn cccreature_build_model_tilt_snaps_to_its_target() {
        let mut tilt = Tilt::built();
        let moved = tilt.update(GameMode::Explore, true, 1.0, 0.016, || (12.0, -3.0));
        assert_eq!(moved, Some((12.0, -3.0)));
        assert_eq!(tilt.current(), (12.0, -3.0));
    }

    /// UpdateTerrainTilt 0x006A7520 (the gate 0x006A754E, the clear 0x006A7ACB): the target is found only while the mark is set,
    /// so a creature that stands still keeps its last target.
    #[test]
    fn cccreature_update_terrain_tilt_finds_the_target_only_while_marked() {
        let asked = Cell::new(0);
        let target = || {
            asked.set(asked.get() + 1);
            (10.0, 0.0)
        };
        let mut tilt = Tilt::default();
        tilt.update(GameMode::Explore, true, 1.0, 0.016, target);
        assert_eq!(asked.get(), 0, "no mark, no target");
        tilt.mark_placement_dirty(false);
        tilt.update(GameMode::Explore, true, 1.0, 0.016, target);
        tilt.update(GameMode::Explore, true, 1.0, 0.016, target);
        assert_eq!(asked.get(), 1, "the mark is cleared by the update that used it");
        // OnPositionChanged 0x006B5EF0 and OnOrientationChanged 0x006A0190 mark again, with no snap: the tilt slews.
        tilt.mark_placement_dirty(false);
        tilt.update(GameMode::Explore, true, 1.0, 0.016, target);
        assert_eq!(asked.get(), 2);
        assert!(tilt.current().0 < 10.0);
    }

    /// CCCreature::Play 0x006AA7E0 (MarkPlacementDirty(0) at 0x006AA884): marked when the new animation has State 1 or a State other
    /// than the one left's, not otherwise.
    #[test]
    fn cccreature_play_marks_the_tilt_on_a_change_of_state() {
        let marked = |old, new| {
            let mut tilt = Tilt::default();
            tilt.mark_placement_on_state_change(old, new);
            tilt.update(GameMode::Explore, true, 1.0, 0.016, || (7.0, 0.0))
                .is_some()
        };
        let lying = crate::animation::rows::STATE_LYING;
        assert!(marked(0, lying));
        assert!(marked(lying, lying), "a lying animation played again");
        assert!(marked(lying, 0));
        assert!(marked(0, 2));
        assert!(!marked(0, 0));
        assert!(!marked(2, 2));
    }

    /// CCCreature::Play 0x006AA7E0: the mark is `MarkPlacementDirty(0)` (PUSH 0x0 at 0x006AA880), which rewrites the snap flag, and a
    /// play to the State it leaves makes none. So a creature just built (marked to snap) whose first play is of a row with the
    /// State of row 0 (`GetPlayingAnimation` 0x006956B0 answers 0 before any play) still snaps to its target, and one whose
    /// first play changes the State slews to it.
    #[test]
    fn cccreature_play_to_the_same_state_keeps_the_snap_a_build_asked() {
        let first = |old, new| {
            let mut tilt = Tilt::built();
            tilt.mark_placement_on_state_change(old, new);
            tilt.update(GameMode::Explore, true, 1.0, 0.016, || (10.0, 0.0))
                .map(|(pitch, _)| pitch)
        };
        assert_eq!(first(0, 0), Some(10.0), "no mark: the build's snap stands");
        assert!(first(0, 2).is_some_and(|pitch| pitch < 10.0), "marked with no snap");
    }

    /// UpdateBodyTilt 0x006A7AE0 (the slew, weights from 0x006A7A35): with no snap the tilt moves toward its target by the weight
    /// (180 degrees a second for a small distance) times the rate and the time, and not past it.
    #[test]
    fn cccreature_update_body_tilt_slews_by_weight_rate_and_time() {
        let mut tilt = Tilt::default();
        tilt.mark_placement_dirty(false);
        let (pitch, _) = tilt.update(GameMode::Explore, true, 0.8, 0.01, || (10.0, 0.0)).unwrap();
        // w = 180 (1 - t) + 720 t with t = 10 / 180: 210 degrees a second.
        assert!((pitch - 210.0 * 0.8 * 0.01).abs() < 1e-4, "{pitch}");
        for _ in 0..200 {
            tilt.update(GameMode::Explore, true, 0.8, 0.01, || unreachable!());
        }
        assert_eq!(tilt.current().0, 10.0);
    }

    /// UpdateBodyTilt 0x006A7AE0, the rate factor (0x006A7AF7 to 0x006A7B26) by the movement state +0xB20: 2 the float at
    /// 0x00C021E4, 1 the one at 0x00C021E8, 0 with a root-motion clip held the one at 0x00C021EC; else 1, a clip held or not,
    /// stopping (3) and a standing turn (4) too.
    #[test]
    fn cccreature_update_body_tilt_picks_its_rate_by_the_movement_state() {
        for held in [false, true] {
            assert_eq!(rate(STATE_RUNNING, held), RATE_RUNNING);
            assert_eq!(rate(STATE_WALKING, held), RATE_WALKING);
            assert_eq!(rate(3, held), 1.0, "stopping");
            assert_eq!(rate(4, held), 1.0, "a standing turn");
        }
        assert_eq!(rate(STATE_STANDING, true), RATE_ROOT_MOTION);
        assert_eq!(rate(STATE_STANDING, false), 1.0);
        assert_eq!((RATE_RUNNING, RATE_WALKING, RATE_ROOT_MOTION), (0.2, 0.8, 0.1));
    }

    /// UpdateBodyTilt 0x006A7AE0 calls UpdateTerrainTilt 0x006A7520 first (0x006A7AE6): a mark set before the update is slewed
    /// toward on that very update.
    #[test]
    fn cccreature_update_body_tilt_takes_the_target_before_it_slews() {
        let mut tilt = Tilt::default();
        tilt.mark_placement_dirty(false);
        let (pitch, roll) = tilt
            .update(GameMode::Explore, true, 1.0, 0.01, || (-10.0, 10.0))
            .unwrap();
        assert!(pitch < 0.0 && pitch > -10.0, "{pitch}");
        assert!(roll > 0.0 && roll < 10.0, "{roll}");
    }

    /// UpdateBodyTilt 0x006A7AE0 (0x006A7BCD, 0x006A7C57): with the snap flag set both axes go on the target whatever the
    /// distance, rate and time, no time at all too.
    #[test]
    fn cccreature_update_body_tilt_snaps_both_axes_whatever_the_rate_and_time() {
        let mut tilt = Tilt::default();
        tilt.mark_placement_dirty(true);
        assert_eq!(
            tilt.update(GameMode::Explore, true, 0.0, 0.0, || (80.0, -170.0)),
            Some((80.0, -170.0))
        );
    }

    /// UpdateBodyTilt 0x006A7AE0 (0x006A7BAC, 0x006A7C4C): an axis nearer its target than ON_TARGET (0x00B0F2A4) is put on it
    /// exactly, whatever the weight; one farther moves by the weight.
    #[test]
    fn cccreature_update_body_tilt_puts_an_axis_within_on_target_on_it() {
        let target = 5.0 + ON_TARGET / 2.0;
        assert_eq!(step(5.0, target, 0.0, 1.0, 0.01), target);
        assert_eq!(step(5.0, 5.0, 0.0, 1.0, 0.01), 5.0);
        assert_eq!(step(0.0, 4.0 * ON_TARGET, 0.0, 1.0, 0.01), 0.0, "no weight, no move");
    }

    /// UpdateBodyTilt 0x006A7AE0 (0x006A7BD6 to 0x006A7CA8): min(weight * rate * dt, distance) toward the target, down when it is
    /// below, never past it.
    #[test]
    fn cccreature_update_body_tilt_slews_down_and_up_without_passing() {
        assert!((step(10.0, 0.0, 180.0, 1.0, 0.01) - 8.2).abs() < 1e-4);
        assert!((step(-10.0, 0.0, 180.0, 1.0, 0.01) + 8.2).abs() < 1e-4);
        assert_eq!(step(10.0, 9.0, 720.0, 1.0, 1.0), 9.0);
        assert_eq!(step(-10.0, -9.0, 720.0, 1.0, 1.0), -9.0);
    }

    /// UpdateBodyTilt 0x006A7AE0: the pitch slews by its weight (+0xB38), the roll by its own (+0xB3C): a near pitch arrives
    /// while a far roll, with the heavier weight, is still moving.
    #[test]
    fn cccreature_update_body_tilt_slews_each_axis_by_its_own_weight() {
        let mut tilt = Tilt::default();
        tilt.mark_placement_dirty(false);
        let (pitch, roll) = tilt
            .update(GameMode::Explore, true, 1.0, 0.01, || (1.0, 100.0))
            .unwrap();
        assert_eq!(pitch, 1.0);
        // weight(100) = 180 * 80 / 180 + 720 * 100 / 180 = 480 degrees a second.
        assert!((roll - weight(100.0) * 0.01).abs() < 1e-4, "{roll}");
        assert!((weight(100.0) - 480.0).abs() < 1e-3);
    }

    /// UpdateBodyTilt 0x006A7AE0 (0x006A7CC4 to 0x006A7CE8): with neither axis changed the model is not set; it is set when
    /// either moves.
    #[test]
    fn cccreature_update_body_tilt_leaves_the_model_when_nothing_moves() {
        let mut tilt = Tilt::default();
        tilt.mark_placement_dirty(true);
        assert_eq!(
            tilt.update(GameMode::Explore, true, 1.0, 0.01, || (0.0, 3.0)),
            Some((0.0, 3.0))
        );
        assert_eq!(tilt.update(GameMode::Explore, true, 1.0, 0.01, || unreachable!()), None);
        let mut level = Tilt::default();
        level.mark_placement_dirty(false);
        assert_eq!(level.update(GameMode::Explore, true, 1.0, 0.01, || (0.0, 0.0)), None);
    }

    /// CCCreature::OnOrientationChanged 0x006A0190 (MarkPlacementDirty(0) at 0x006A019C): a new facing marks the tilt with no
    /// snap, so the next full update takes a new target and slews to it, a built creature's pending snap replaced by the slew.
    #[test]
    fn cccreature_on_orientation_changed_marks_the_tilt_to_slew() {
        let asked = Cell::new(0);
        let target = |to: (f32, f32)| {
            let asked = &asked;
            move || {
                asked.set(asked.get() + 1);
                to
            }
        };
        let mut tilt = Tilt::default();
        tilt.mark_placement_dirty(false);
        let (pitch, _) = tilt
            .update(GameMode::Explore, true, 1.0, 0.01, target((10.0, 0.0)))
            .unwrap();
        assert_eq!(asked.get(), 1);
        assert!(pitch > 0.0 && pitch < 10.0, "{pitch}");

        let mut tilt = Tilt::built();
        tilt.mark_placement_dirty(false);
        let (pitch, _) = tilt
            .update(GameMode::Explore, true, 1.0, 0.01, target((10.0, 0.0)))
            .unwrap();
        assert_eq!(asked.get(), 2);
        assert!(pitch < 10.0, "the snap is replaced by the slew: {pitch}");
    }

    /// CCCreature::MarkPlacementDirty 0x0069EE60 (0x0069EE64): the mark is set whichever the argument, and marking a creature
    /// already marked leaves it marked, so the next full update takes a target once.
    #[test]
    fn cccreature_mark_placement_dirty_sets_the_mark_whatever_the_argument() {
        for at_once in [false, true] {
            let asked = Cell::new(0);
            let target = || {
                asked.set(asked.get() + 1);
                (5.0, 0.0)
            };
            let mut tilt = Tilt::default();
            tilt.mark_placement_dirty(at_once);
            tilt.mark_placement_dirty(at_once);
            tilt.update(GameMode::Explore, true, 1.0, 0.01, target);
            tilt.update(GameMode::Explore, true, 1.0, 0.01, target);
            assert_eq!(asked.get(), 1, "at_once {at_once}");
        }
    }

    /// CCCreature::MarkPlacementDirty 0x0069EE60 (0x0069EE6B): the snap flag is written with the argument every time, so the last
    /// mark decides: true then false slews, false then true snaps.
    #[test]
    fn cccreature_mark_placement_dirty_rewrites_the_snap_flag_both_ways() {
        let mut tilt = Tilt::default();
        tilt.mark_placement_dirty(true);
        tilt.mark_placement_dirty(false);
        let (pitch, _) = tilt.update(GameMode::Explore, true, 1.0, 0.01, || (10.0, 0.0)).unwrap();
        assert!(pitch < 10.0, "{pitch}");

        let mut tilt = Tilt::default();
        tilt.mark_placement_dirty(false);
        tilt.mark_placement_dirty(true);
        assert_eq!(
            tilt.update(GameMode::Explore, true, 1.0, 0.01, || (10.0, 0.0)),
            Some((10.0, 0.0))
        );

        // A snap left by BuildModel is cleared by the next mark without one.
        let mut tilt = Tilt::built();
        tilt.update(GameMode::Explore, true, 1.0, 0.01, || (10.0, 0.0));
        tilt.mark_placement_dirty(false);
        let (pitch, _) = tilt.update(GameMode::Explore, true, 1.0, 0.01, || (20.0, 0.0)).unwrap();
        assert!(pitch > 10.0 && pitch < 20.0, "{pitch}");
    }
}
