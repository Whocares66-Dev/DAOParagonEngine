//! A creature that moves in combat facing its target: the movement controller's move target and the combat movement tree's
//! strafe weights, as the exe has them (read in the GOG exe; DAOLib dev/ANIMATION.md, "Movement animation").
//!
//! - `CCCreature::IsWithinCombatApproachRange` (0x006A8380) decides, for the drive (0x007A8EF9, with the point a tenth of a
//!   metre ahead along its facing and the facing checked) and for a move's walk (0x007A9430, with the move's point), whether
//!   the creature takes its attack target as its move target (`MovementController::SetMoveTarget` 0x007A3400, +0xF8) or
//!   clears it (`ClearMoveTarget` 0x00742D30): [`within_approach_range`].
//! - With a move target the controller steps along its desired direction and turns to the target (`StepPosition`
//!   0x00A63D50, `TurnTowardMovement` 0x00A63B20: `DirectionToTarget` 0x00A63770), at `Game_CbtStrFSpeed` (`GetSpeed`
//!   0x00A63120).
//! - The animation controller (0x00A6A0B0, `ComputeMoveFlags`) takes the angle between the move direction and the facing for
//!   the strafe's forward or backward flag and the weight `s`, and its side by the sign of their cross product;
//!   `UpdateStrafeWeights` (0x00A6B9B0) sets the six leaves of the combat movement tree by them: [`weights`].

use crate::vm::functions::Functions;
use crate::world::World;

/// The range a melee creature takes its target as the move target from, beyond both its personal space and the target's (the
/// float 0x00C021FC).
pub const APPROACH_EXTRA: f32 = 1.5;
/// How much farther the range is while the creature already has a move target (the float 0x00C02200, read through creature
/// +0xB28, the controller's +0xF8).
pub const APPROACH_HYSTERESIS: f32 = 0.25;
/// The point the drive asks about is this far ahead along its facing (the float 0.1 at 0x007A8F00).
pub const DRIVE_AHEAD: f32 = 0.1;

fn combat_state(world: &World, o: u32) -> i32 {
    world
        .get(o)
        .and_then(|o| o.state.get("combat_state"))
        .copied()
        .unwrap_or(0)
}

fn distance_squared(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum()
}

// `Vector3::Normalized` (0x00451A30, called at 0x006A8514): [`crate::math::angle::normalized`], which gives (1, 0, 0) for a
// vector under 1e-3 m long, where the facing test's dot product then takes that vector's x.
use crate::math::angle::normalized;

/// The creature's attack target for the move target: `CCCreature::IsWithinCombatApproachRange` (0x006A8380). In combat only;
/// its attack target (the combat data's +4) must be a creature that still stands; and only a melee fighter (no ranged
/// weapon). The target's place is its position, or the centre of the nearest usable melee ring (`MeleeRings::
/// NearestUsableRing`) with the ring's radius in place of the target's personal space. The range is
/// [`APPROACH_EXTRA`] (plus [`APPROACH_HYSTERESIS`] `has_target`) + the target's radius + the creature's, squared: both the
/// creature and `point` are to be nearer than that to the target's place in 3-D, and with `check_facing` the direction to
/// `point` must not point away from the one to the target (a negative dot product fails). Answers the target.
pub fn within_approach_range(
    f: &Functions<'_>,
    me: u32,
    point: [f32; 3],
    check_facing: bool,
    has_target: bool,
) -> Option<u32> {
    // `IsInCombat` (0x006A83A7) compares the combat state with 1 exactly.
    if combat_state(f.world, me) != 1 {
        return None;
    }
    let (o, target) = (f.world.get(me)?, f.world.get(me)?.creature.attack_target?);
    let t = f.world.get(target)?;
    // Slot 0x6C of the target's +0x70 (0x006A83D9) is `CCObject::IsActive` (0x00699FA0): active, no deactivation pending.
    if !t.is_active() {
        return None;
    }
    if crate::combat::attack::ranged_range(f, me).is_some() {
        return None;
    }
    let (place, radius) = crate::combat::melee_ring::nearest_usable_ring(f, target, o.position)
        .unwrap_or((t.position, crate::combat::attack::per_space(f, target)));
    let extra = APPROACH_EXTRA + if has_target { APPROACH_HYSTERESIS } else { 0.0 };
    let limit = (extra + radius + crate::combat::attack::per_space(f, me)).powi(2);
    if distance_squared(place, o.position) >= limit || distance_squared(place, point) >= limit {
        return None;
    }
    if check_facing {
        let ahead = normalized([
            point[0] - o.position[0],
            point[1] - o.position[1],
            point[2] - o.position[2],
        ]);
        let to = normalized([
            place[0] - o.position[0],
            place[1] - o.position[1],
            place[2] - o.position[2],
        ]);
        if ahead.iter().zip(&to).map(|(a, b)| a * b).sum::<f32>() < 0.0 {
            return None;
        }
    }
    Some(target)
}

/// Where a creature with a move target faces and strafes toward (`MovementController::DirectionToTarget` 0x00A63770 with the
/// aim mode the drive and the move update give, 1): the target's strike point from `from` (`CCCreature::GetStrikePoint`
/// 0x006A4EA0: the nearest usable melee ring's centre, else its position).
pub fn aim_point(f: &Functions<'_>, target: u32, from: [f32; 3]) -> Option<[f32; 3]> {
    f.world.get(target)?;
    Some(crate::combat::melee_ring::striking_point(f, target, from))
}

/// The yaw (the walker's: `atan2(-x, y)`, 0 along +y) a creature faces for the direction `delta` from it to its aim point
/// (`DirectionToTarget` 0x00A63770: the 3D delta from `from` to `to` normalised by `Vector3::Normalized`, which gives (1, 0, 0)
/// where its squared length is at most [`crate::math::angle::NO_DIRECTION_SQUARED`], 0x00A637E2), so a creature standing on its
/// target's point turns to +x, and a delta that is nearly vertical keeps the direction its plane part has.
pub fn aim_yaw(from: [f32; 3], to: [f32; 3]) -> f32 {
    let ([fx, fy, fz], [tx, ty, tz]) = (from, to);
    let [x, y, _] = crate::math::angle::normalized([tx - fx, ty - fy, tz - fz]);
    f32::atan2(-x, y)
}

/// The strafe's reading of the angle between the move direction and the facing (`ComputeMoveFlags`, 0x00A6A0B0): which way
/// it moves against the facing, the weight `s` the forward or backward leaf takes (the side leaf takes `1 - s`) and the side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strafe {
    /// Flag 1 (moving forward: under 89 degrees).
    pub forward: bool,
    /// Flag 2 (moving backward: over 91 degrees).
    pub backward: bool,
    pub s: f32,
    /// Flag 0x10 (the cross product's z under 0), flag 0x20 (not under 0): only where the angle is between 1 and 179 degrees.
    pub left: bool,
    pub right: bool,
}

/// The angle, degrees, under which the strafe moves forward (the float at 0x00B59ACC, compared at 0x00A6A170).
pub const STRAFE_FORWARD_UNDER: f32 = 89.0;
/// The angle over which it moves backward (the float at 0x00B59AC4, compared at 0x00A6A1A7).
pub const STRAFE_BACKWARD_OVER: f32 = 91.0;
/// The angle past which the backward leaf takes all and no side is read (the float at 0x00B59AC8, 0x00A6A1B0, 0x00A6A1D3).
pub const STRAFE_BACK_FULL: f32 = 179.0;
/// The right angle the forward and backward weights are measured from and over (the double at 0x00B02CC0, 0x00A6A193 and
/// 0x00A6A1C2).
pub const STRAFE_RIGHT_ANGLE: f64 = 90.0;

/// `ComputeMoveFlags`' strafing branch (0x00A6A14C..0x00A6A21C, [`crate::movement::compute_move_flags`]): `angle` the degrees
/// between the move direction and the facing (`Vector3::AngleBetween`), `cross_z` the z of their cross product (move
/// direction x facing). Every test is the exe's as its `FCOM` falls: an angle that is not under 89 nor over 91 (a NaN too)
/// is the dead zone, and a side whose z is not under 0 (a NaN too, 0x00A6A209) is the right. The weight's difference and
/// quotient stay on the x87 stack against the double 90 and are rounded to a float once, at the store to +0x4C (0x00A6A19B
/// to 0x00A6A19D, 0x00A6A1C8 to 0x00A6A1CA, 0x00A6A1D0).
pub fn strafe(angle: f32, cross_z: f32) -> Strafe {
    let (mut forward, mut backward) = (false, false);
    let s = if angle < STRAFE_FORWARD_UNDER {
        forward = true;
        if angle >= 1.0 {
            ((STRAFE_RIGHT_ANGLE - f64::from(angle)) / STRAFE_RIGHT_ANGLE) as f32
        } else {
            1.0
        }
    } else if angle.partial_cmp(&STRAFE_BACKWARD_OVER) != Some(std::cmp::Ordering::Greater) {
        0.0
    } else {
        backward = true;
        if angle <= STRAFE_BACK_FULL {
            ((f64::from(angle) - STRAFE_RIGHT_ANGLE) / STRAFE_RIGHT_ANGLE) as f32
        } else {
            1.0
        }
    };
    let sided = angle < STRAFE_BACK_FULL && angle > 1.0;
    Strafe {
        forward,
        backward,
        s,
        left: sided && cross_z < 0.0,
        right: sided && cross_z.partial_cmp(&0.0) != Some(std::cmp::Ordering::Less),
    }
}

/// The six leaves of the combat movement tree, in the order `walkf`, `walkfl`, `walkfr`, `walkb`, `walkbl`, `walkbr`
/// (`UpdateStrafeWeights` 0x00A6B9B0): forward (flag 2 clear) `walkf = s`, `walkfl = 1 - s` unless the side is right (flag
/// 0x20 set, 0x10 clear), `walkfr = 1 - s` then; backward `walkb = s`, `walkbl = 1 - s` on the left side, `walkbr = 1 - s`
/// on the right, none with no side.
pub fn weights(st: Strafe) -> [f32; 6] {
    let side = 1.0 - st.s;
    if !st.backward {
        let right = st.right && !st.left;
        [
            st.s,
            if right { 0.0 } else { side },
            if right { side } else { 0.0 },
            0.0,
            0.0,
            0.0,
        ]
    } else {
        let right = st.right && !st.left;
        [
            0.0,
            0.0,
            0.0,
            st.s,
            if st.left { side } else { 0.0 },
            if right { side } else { 0.0 },
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::ObjectType;

    #[test]
    fn moving_toward_the_target_is_forward_with_all_the_weight() {
        let st = strafe(0.5, 0.0);
        assert!(st.forward && !st.backward && st.s == 1.0 && !st.left && !st.right);
        assert_eq!(weights(st), [1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn a_sidestep_takes_the_side_leaf_alone_and_a_slant_both() {
        // Within 89 to 91 degrees, no forward nor backward flag and s 0: the side leaf alone.
        let left = strafe(90.0, -1.0);
        assert!(!left.forward && !left.backward && left.left && !left.right && left.s == 0.0);
        assert_eq!(weights(left), [0.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
        let right = strafe(90.0, 1.0);
        assert_eq!(weights(right), [0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
        // 45 degrees to the right: half walkf, half walkfr.
        let slant = strafe(45.0, 1.0);
        assert_eq!(weights(slant), [0.5, 0.0, 0.5, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn moving_away_from_the_target_is_backward() {
        assert_eq!(weights(strafe(180.0, 0.0)), [0.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        // 135 degrees to the left: half walkb, half walkbl; to the right walkbr.
        assert_eq!(weights(strafe(135.0, -1.0)), [0.0, 0.0, 0.0, 0.5, 0.5, 0.0]);
        assert_eq!(weights(strafe(135.0, 1.0)), [0.0, 0.0, 0.0, 0.5, 0.0, 0.5]);
        // Under a degree or over 179 no side is read.
        assert!(!strafe(0.5, 1.0).right && !strafe(179.5, 1.0).right);
    }

    /// 0x00A6A0B0: 89 to 91 degrees is a pure strafe (s 0), the backward weight is (angle - 90) / 90 up to 179 and held at 1
    /// above it, and the sides are read only between 1 and 179 degrees.
    #[test]
    fn the_dead_zone_and_the_backward_weight_saturate_as_the_exe_has_them() {
        for angle in [89.0, 90.0, 91.0] {
            assert_eq!(strafe(angle, 1.0).s, 0.0);
        }
        assert!((strafe(179.0, 1.0).s - 89.0 / 90.0).abs() < 1e-6);
        assert!(strafe(178.9, 1.0).right && !strafe(179.0, 1.0).right);
        for angle in [179.01, 180.0] {
            let st = strafe(angle, 1.0);
            assert!(st.backward && st.s == 1.0 && !st.left && !st.right);
        }
        assert!((strafe(88.0, 1.0).s - 2.0 / 90.0).abs() < 1e-6);
    }

    #[test]
    fn an_unsided_forward_slant_takes_the_left_leaf_as_the_exe_does() {
        // Straight on (angle under 1 degree: s 1, no side): nothing left to give the side leaf.
        assert_eq!(weights(strafe(0.0, 0.0)), [1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        // The thresholds: 89 is not forward, 91 not yet backward.
        assert!(!strafe(89.0, 1.0).forward && !strafe(91.0, 1.0).backward && strafe(91.1, 1.0).backward);
    }

    /// `IsWithinCombatApproachRange` (0x006A8380): in combat, a melee fighter within 1.5 m beyond both radii of its attack
    /// target takes it as its move target; 0.25 m farther once it has one; and with the facing checked not for a point
    /// pointing away from the target.
    #[test]
    fn a_melee_fighter_near_its_target_takes_it_as_the_move_target() {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.module();
        let foe = w.add(ObjectType::Creature, "foe", "", area, [2.2, 0.0, 0.0]);
        w.get_mut(hero).unwrap().creature.attack_target = Some(foe);
        let toward = [0.1, 0.0, 0.0];
        {
            let f = Functions::new(&mut w);
            assert_eq!(
                within_approach_range(&f, hero, toward, true, false),
                None,
                "not in combat"
            );
        }
        w.get_mut(hero).unwrap().state.insert("combat_state", 1);
        w.get_mut(foe).unwrap().position = [1.0, 0.0, 0.0];
        let f = Functions::new(&mut w);
        assert_eq!(within_approach_range(&f, hero, toward, true, false), Some(foe));
        // Away from the target: the facing check fails it; unchecked (a move's goal) it holds.
        assert_eq!(within_approach_range(&f, hero, [-0.1, 0.0, 0.0], true, false), None);
        assert_eq!(
            within_approach_range(&f, hero, [-0.1, 0.0, 0.0], false, false),
            Some(foe)
        );
        drop(f);
        // Far beyond the range (the foe's ring and both radii and the 1.5 m): no, hysteresis or not.
        w.get_mut(foe).unwrap().position = [30.0, 0.0, 0.0];
        let f = Functions::new(&mut w);
        assert_eq!(within_approach_range(&f, hero, toward, true, true), None);
    }

    /// The gate is per creature, not the controlled one's: an enemy in combat whose attack target is a party member takes it as
    /// its move target as a follower does (0x007A9430 asks it of every mover), and a creature with no attack target, or whose
    /// target is not active, does not.
    #[test]
    fn any_creature_in_combat_with_a_standing_target_takes_it() {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.module();
        let foe = w.add(ObjectType::Creature, "foe", "", area, [1.0, 0.0, 0.0]);
        w.get_mut(foe).unwrap().state.insert("combat_state", 1);
        let f = Functions::new(&mut w);
        assert_eq!(
            within_approach_range(&f, foe, [0.9, 0.0, 0.0], true, false),
            None,
            "no attack target"
        );
        drop(f);
        w.get_mut(foe).unwrap().creature.attack_target = Some(hero);
        let f = Functions::new(&mut w);
        assert_eq!(within_approach_range(&f, foe, [0.9, 0.0, 0.0], true, false), Some(hero));
        drop(f);
        // A target that is not active (0x006A83D9) is not taken.
        w.get_mut(hero).unwrap().active = false;
        let f = Functions::new(&mut w);
        assert_eq!(within_approach_range(&f, foe, [0.9, 0.0, 0.0], true, false), None);
    }

    /// `IsInCombat` compares the combat state with 1 (0x006A83A7): another non-zero state is no combat.
    #[test]
    fn approach_range_needs_the_combat_state_to_be_exactly_1_0x006a83a7() {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.module();
        let foe = w.add(ObjectType::Creature, "foe", "", area, [1.0, 0.0, 0.0]);
        w.get_mut(hero).unwrap().creature.attack_target = Some(foe);
        w.get_mut(hero).unwrap().state.insert("combat_state", 1);
        let f = Functions::new(&mut w);
        assert_eq!(
            within_approach_range(&f, hero, [0.1, 0.0, 0.0], false, false),
            Some(foe)
        );
        drop(f);
        w.get_mut(hero).unwrap().state.insert("combat_state", 2);
        let f = Functions::new(&mut w);
        assert_eq!(within_approach_range(&f, hero, [0.1, 0.0, 0.0], false, false), None);
    }

    /// `Vector3::Normalized` of a vector under 1e-3 m long is (1, 0, 0) (0x006A8514): a point at the creature's own place faces
    /// "along +x", so with the target behind (-x) the facing test fails where a zero vector would pass it.
    #[test]
    fn approach_range_normalizes_a_degenerate_direction_to_x_0x006a8514() {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.module();
        let foe = w.add(ObjectType::Creature, "foe", "", area, [-1.0, 0.0, 0.0]);
        w.get_mut(hero).unwrap().creature.attack_target = Some(foe);
        w.get_mut(hero).unwrap().state.insert("combat_state", 1);
        let f = Functions::new(&mut w);
        assert_eq!(within_approach_range(&f, hero, [0.0, 0.0, 0.0], true, false), None);
        assert_eq!(
            within_approach_range(&f, hero, [0.0, 0.0, 0.0], false, false),
            Some(foe)
        );
    }
}
