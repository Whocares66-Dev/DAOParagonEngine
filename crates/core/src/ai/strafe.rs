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

use crate::game::combat::attack::reach;
use crate::game::combat::melee_ring;
use crate::game::items::equipment;
use crate::math::Vec3;
use crate::world::World;
use crate::world::game::Data;

/// The range a melee creature takes its target as the move target from, beyond both its personal space and the target's (the
/// float 0x00C021FC).
pub const APPROACH_EXTRA: f32 = 1.5;
/// How much farther the range is while the creature already has a move target (the float 0x00C02200, read through creature
/// +0xB28, the controller's +0xF8).
pub const APPROACH_HYSTERESIS: f32 = 0.25;
/// The point the drive asks about is this far ahead along its facing (the float 0.1 at 0x007A8F00).
pub const DRIVE_AHEAD: f32 = 0.1;

/// Flag 2 of the data a command's walk runs on, where its start sets it: `Commands::UseObjectStart` (0x00745920) sets it on
/// its sub-action 4's fresh data (`SetFlag(2, 1)` at 0x007459D3). The move update's walk part reads it each run (`GetFlag(2)`
/// at 0x007A93F6): set, [`within_approach_range`] is not asked and the move target is cleared (`JNZ 0x007a9482`,
/// `ClearMoveTarget` 0x00742D30), so a creature walking to use an object in combat does not strafe about its attack target.
pub fn walk_takes_no_move_target(command: &crate::game::commands::CommandData) -> bool {
    command.kind == crate::game::commands::USE_OBJECT
}

fn combat_state(world: &World, o: u32) -> crate::game::combat::combat_data::CombatState {
    world.creature(o).map(|o| o.combat.state()).unwrap_or_default()
}

// `Vector3::Normalized` (0x00451A30, called at 0x006A8514): [`Vec3::normalized`], which gives (1, 0, 0) for a
// vector under 1e-3 m long, where the facing test's dot product then takes that vector's x.

/// The creature's attack target for the move target: `CCCreature::IsWithinCombatApproachRange` (0x006A8380). In combat only;
/// its attack target (the combat data's +4) must be an active object; and only a melee fighter (no ranged
/// weapon). The target's place is its position, or, for a creature, the centre of the nearest usable melee ring (`MeleeRings::
/// NearestUsableRing`) with the ring's radius in place of the target's personal space (a non-creature's 0.0). The range is
/// [`APPROACH_EXTRA`] (plus [`APPROACH_HYSTERESIS`] `has_target`) + the target's radius + the creature's, squared: both the
/// creature and `point` are to be nearer than that to the target's place in 3-D, and with `check_facing` the direction to
/// `point` must not point away from the one to the target (a negative dot product fails). Answers the target.
pub fn within_approach_range(
    world: &World,
    tables: &dyn Data,
    me: u32,
    point: Vec3,
    check_facing: bool,
    has_target: bool,
) -> Option<u32> {
    // `IsInCombat` (0x006A83A7) compares the combat state with 1 exactly.
    if !combat_state(world, me).is_in_combat() {
        return None;
    }
    let (o, target) = (world.place(me)?, world.creature(me)?.combat.attack_target()?);
    let t = world.get(target)?;
    let t_place = world.place(target)?;
    let here = o.position;
    // Slot 0x6C of the target's +0x70 (0x006A83D9) is `CCObject::IsActive` (0x00699FA0): active, no deactivation pending.
    if !world.activity(target).is_some_and(|a| a.is_active()) {
        return None;
    }
    // The target's place and radius: its position and slot 39 (0x006A840B: a creature's `PersonalSpace`, any other object's
    // 0.0), else, for a creature (its slot 0x10 cast, 0x006A8418), its nearest usable ring from the creature (0x006A842B).
    let ring = match t.kind {
        crate::world::state::object::ObjectType::Creature => melee_ring::nearest_usable_ring(world, target, here),
        _ => None,
    };
    let (place, radius) = ring.unwrap_or_else(|| (t_place.position, reach::space_of_target(world, tables, target)));
    if equipment::has_ranged_weapon(world, tables, me) {
        return None;
    }
    let extra = APPROACH_EXTRA + if has_target { APPROACH_HYSTERESIS } else { 0.0 };
    // The three summed on the x87 stack and stored once as a float (0x006A8494..0x006A84AA), then squared to a float.
    let reach = (f64::from(extra) + f64::from(radius) + f64::from(reach::per_space(world, tables, me))) as f32;
    let limit = reach * reach;
    // `FCOMPP`, `TEST AH, 0x41` (0x006A84C4, 0x006A84E4): on only where the limit is greater, a NaN distance failing.
    let within = |p: Vec3| place.distance_squared(p) < limit;
    if !within(here) || !within(point) {
        return None;
    }
    if check_facing {
        let ahead = (point - here).normalized();
        let to = (place - here).normalized();
        if ahead.dot(to) < 0.0 {
            return None;
        }
    }
    Some(target)
}

/// The controller's move target point (+0xC0..+0xC8), which `DirectionToTarget` (0x00A6377B..0x00A637A2) aims at where the
/// move target's object is not found: zeroed by both its writers, `SetMoveTarget` (0x007A3400) and `ClearMoveTarget`
/// (0x00742D30), so the world's origin.
pub const MOVE_TARGET_POINT: Vec3 = Vec3::ZERO;

/// Where a creature with a move target faces and strafes toward (`MovementController::DirectionToTarget` 0x00A63770 with the
/// aim mode the drive and the move update give, 1, at 0x00A637A8): the target's strike point from `from` (its slot 29 at
/// 0x00A637BC, `CCCreature::GetStrikePoint` 0x006A4EA0: the nearest usable melee ring's centre, else its position; a
/// placeable's its own). Where the target's object is gone (the input's +0x38, `GetObjectById` of the move target at
/// 0x006BB890, null: 0x00A637A6) the controller's own point, [`MOVE_TARGET_POINT`].
pub fn aim_point(world: &World, target: u32, from: Vec3) -> Vec3 {
    if world.get(target).is_none() {
        return MOVE_TARGET_POINT;
    }
    melee_ring::striking_point(world, target, from)
}

/// The direction a creature with a move target turns toward (`MovementController::DirectionToTarget` 0x00A63770): the 3D delta
/// from `from` to its aim point `to` normalised by `Vector3::Normalized`, which gives (1, 0, 0) where its squared length is at
/// most [`crate::math::NO_DIRECTION_SQUARED`] (0x00A637E2), so a creature standing on its target's point turns to +x, and a
/// delta that is nearly vertical keeps the bearing its plane part has (`TurnTowardMovement` reads it by `Vector3::ToAngle`).
pub fn direction_to_target(from: Vec3, to: Vec3) -> Vec3 {
    let (Vec3 { x: fx, y: fy, z: fz }, Vec3 { x: tx, y: ty, z: tz }) = (from, to);
    Vec3::new(tx - fx, ty - fy, tz - fz).normalized()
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

/// `ComputeMoveFlags`' strafing branch (0x00A6A14C..0x00A6A21C, [`crate::ai::movement::compute_move_flags`]): `angle` the degrees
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
/// (`UpdateStrafeWeights` 0x00A6B9B0): the half the backward flag (2) picks takes `s` on its straight leaf, `1 - s` on its
/// left leaf with flag 0x10 set, else `1 - s` on its right leaf with flag 0x20 set, and 0 on each side with neither
/// (0x00A6BB6A..0x00A6BB71 forward and 0x00A6BA4C..0x00A6BA61 backward store 0 into both sides; an angle of exactly 1
/// degree or a NaN one reads no side with `s` under 1). The other half's three leaves are 0.
pub fn weights(st: Strafe) -> [f32; 6] {
    let side = 1.0 - st.s;
    let left = if st.left { side } else { 0.0 };
    let right = if st.right && !st.left { side } else { 0.0 };
    if st.backward {
        [0.0, 0.0, 0.0, st.s, left, right]
    } else {
        [st.s, left, right, 0.0, 0.0, 0.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::state::object::ObjectType;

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

    fn st(backward: bool, s: f32, left: bool, right: bool) -> Strafe {
        Strafe {
            forward: !backward,
            backward,
            s,
            left,
            right,
        }
    }

    /// 0x00A6BB6A..0x00A6BB71: forward with neither side flag stores 0 into both side leaves, whatever `s` is.
    #[test]
    fn an_unsided_forward_move_gives_neither_side_leaf_weight() {
        assert_eq!(weights(st(false, 0.25, false, false)), [0.25, 0.0, 0.0, 0.0, 0.0, 0.0]);
        // Exactly 1 degree is forward with s under 1 and no side read.
        let one = strafe(1.0, -1.0);
        assert!(!one.left && !one.right && one.s < 1.0);
        assert_eq!(weights(one), [one.s, 0.0, 0.0, 0.0, 0.0, 0.0]);
        // A NaN angle is the dead zone, s 0 and no side: every leaf 0.
        assert_eq!(weights(strafe(f32::NAN, 1.0)), [0.0; 6]);
        // The thresholds: 89 is not forward, 91 not yet backward.
        assert!(!strafe(89.0, 1.0).forward && !strafe(91.0, 1.0).backward && strafe(91.1, 1.0).backward);
    }

    /// 0x00A6BA9D..0x00A6BACD: forward on the left, `walkfl` takes 1 - s and `walkfr` none.
    #[test]
    fn a_forward_move_to_the_left_shares_walkf_and_walkfl() {
        assert_eq!(weights(st(false, 0.25, true, false)), [0.25, 0.75, 0.0, 0.0, 0.0, 0.0]);
    }

    /// 0x00A6BB77..0x00A6BB9C: forward on the right alone, `walkfr` takes 1 - s and `walkfl` none.
    #[test]
    fn a_forward_move_to_the_right_shares_walkf_and_walkfr() {
        assert_eq!(weights(st(false, 0.25, false, true)), [0.25, 0.0, 0.75, 0.0, 0.0, 0.0]);
    }

    /// 0x00A6B9F8..0x00A6BA7D: backward, `walkb` takes s and the side the flags give 1 - s; no side, neither; the forward
    /// leaves none.
    #[test]
    fn a_backward_move_weighs_only_the_backward_leaves() {
        assert_eq!(weights(st(true, 0.25, true, false)), [0.0, 0.0, 0.0, 0.25, 0.75, 0.0]);
        assert_eq!(weights(st(true, 0.25, false, true)), [0.0, 0.0, 0.0, 0.25, 0.0, 0.75]);
        assert_eq!(weights(st(true, 0.25, false, false)), [0.0, 0.0, 0.0, 0.25, 0.0, 0.0]);
    }

    /// 0x00A6BA0F, 0x00A6BA96: flag 0x10 is tested before 0x20, so with both the left leaf takes the side.
    #[test]
    fn with_both_side_flags_the_left_leaf_wins() {
        assert_eq!(weights(st(false, 0.25, true, true)), [0.25, 0.75, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(weights(st(true, 0.25, true, true)), [0.0, 0.0, 0.0, 0.25, 0.75, 0.0]);
    }

    /// 0x00A6BB25..0x00A6BBC9: the backward flag gives `paramWalkForward` and `paramWalkBackward` 1 and 0 or 0 and 1, so
    /// only the half it picks carries weight, with the same flags and `s` on either.
    #[test]
    fn only_the_half_the_backward_flag_picks_carries_weight() {
        for (left, right) in [(false, false), (true, false), (false, true), (true, true)] {
            let forward = weights(st(false, 0.25, left, right));
            let backward = weights(st(true, 0.25, left, right));
            assert_eq!(forward[3..], [0.0; 3]);
            assert_eq!(backward[..3], [0.0; 3]);
            assert_eq!(forward[..3], backward[3..]);
        }
    }

    /// `IsWithinCombatApproachRange` (0x006A8380): in combat, a melee fighter within 1.5 m beyond both radii of its attack
    /// target takes it as its move target; 0.25 m farther once it has one; and with the facing checked not for a point
    /// pointing away from the target.
    #[test]
    fn a_melee_fighter_near_its_target_takes_it_as_the_move_target() {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.module();
        let foe = w.add(ObjectType::Creature, "foe", "", area, Vec3::new(2.2, 0.0, 0.0));
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .combat
            .set_attack_target(Some(foe));
        let toward = Vec3::new(0.1, 0.0, 0.0);
        {
            let f = crate::scripting::delivery::functions(&mut w);
            assert_eq!(
                within_approach_range(f.game.world, f.game.tables(), hero, toward, true, false),
                None,
                "not in combat"
            );
        }
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        w.place_mut(foe).unwrap().position = Vec3::new(1.0, 0.0, 0.0);
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            within_approach_range(f.game.world, f.game.tables(), hero, toward, true, false),
            Some(foe)
        );
        // Away from the target: the facing check fails it; unchecked (a move's goal) it holds.
        assert_eq!(
            within_approach_range(
                f.game.world,
                f.game.tables(),
                hero,
                Vec3::new(-0.1, 0.0, 0.0),
                true,
                false
            ),
            None
        );
        assert_eq!(
            within_approach_range(
                f.game.world,
                f.game.tables(),
                hero,
                Vec3::new(-0.1, 0.0, 0.0),
                false,
                false
            ),
            Some(foe)
        );
        drop(f);
        // Far beyond the range (the foe's ring and both radii and the 1.5 m): no, hysteresis or not.
        w.place_mut(foe).unwrap().position = Vec3::new(30.0, 0.0, 0.0);
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            within_approach_range(f.game.world, f.game.tables(), hero, toward, true, true),
            None
        );
    }

    /// The gate is per creature, not the controlled one's: an enemy in combat whose attack target is a party member takes it as
    /// its move target as a follower does (0x007A9430 asks it of every mover), and a creature with no attack target, or whose
    /// target is not active, does not.
    #[test]
    fn any_creature_in_combat_with_a_standing_target_takes_it() {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.module();
        let foe = w.add(ObjectType::Creature, "foe", "", area, Vec3::new(1.0, 0.0, 0.0));
        crate::test_support::creature_data_mut(w.get_mut(foe).unwrap())
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            within_approach_range(
                f.game.world,
                f.game.tables(),
                foe,
                Vec3::new(0.9, 0.0, 0.0),
                true,
                false
            ),
            None,
            "no attack target"
        );
        drop(f);
        crate::test_support::creature_data_mut(w.get_mut(foe).unwrap())
            .combat
            .set_attack_target(Some(hero));
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            within_approach_range(
                f.game.world,
                f.game.tables(),
                foe,
                Vec3::new(0.9, 0.0, 0.0),
                true,
                false
            ),
            Some(hero)
        );
        drop(f);
        // A target that is not active (0x006A83D9) is not taken.
        w.activity_mut(hero).unwrap().active = false;
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            within_approach_range(
                f.game.world,
                f.game.tables(),
                foe,
                Vec3::new(0.9, 0.0, 0.0),
                true,
                false
            ),
            None
        );
    }

    /// `IsInCombat` compares the combat state with 1 (0x006A83A7): another non-zero state is no combat.
    #[test]
    fn approach_range_needs_the_combat_state_to_be_exactly_1_0x006a83a7() {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.module();
        let foe = w.add(ObjectType::Creature, "foe", "", area, Vec3::new(1.0, 0.0, 0.0));
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .combat
            .set_attack_target(Some(foe));
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            within_approach_range(
                f.game.world,
                f.game.tables(),
                hero,
                Vec3::new(0.1, 0.0, 0.0),
                false,
                false
            ),
            Some(foe)
        );
        drop(f);
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::from_script(2));
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            within_approach_range(
                f.game.world,
                f.game.tables(),
                hero,
                Vec3::new(0.1, 0.0, 0.0),
                false,
                false
            ),
            None
        );
    }

    /// The hero in combat (state 1) at the origin, its attack target a creature at `at`.
    fn fight(at: Vec3) -> (World, u32, u32) {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.module();
        let foe = w.add(ObjectType::Creature, "foe", "", area, at);
        w.place_mut(hero).unwrap().position = Vec3::ZERO;
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .combat
            .set_attack_target(Some(foe));
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        (w, hero, foe)
    }

    /// The hero's attack target made a placeable at `at` (no ring, slot 39's 0.0).
    fn chest(w: &mut World, hero: u32, at: Vec3) -> u32 {
        let area = w.module();
        let chest = w.add(ObjectType::Placeable, "chest", "", area, at);
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .combat
            .set_attack_target(Some(chest));
        chest
    }

    /// Every apr_base row with a `PerSpace` of 0.5 and every ring offset `offset`: a range to a placeable of 1.5 + 0.0 + 0.5 =
    /// 2.0 exactly.
    fn spaces(offset: Option<f32>) -> crate::test_support::TableRows {
        use crate::tables::apr_base;
        use crate::test_support::{ANY, TableRows};
        let rows = TableRows::default().float(apr_base::ID, "PerSpace", ANY, 0.5);
        match offset {
            Some(offset) => rows.float(apr_base::ID, "MeleeRingOffset", ANY, offset),
            None => rows,
        }
    }

    fn asked(w: &mut World, data: &dyn crate::world::game::Data, hero: u32, point: Vec3, facing: bool) -> Option<u32> {
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(data);
        // Every creature's rings as its model's build makes them, centred where it stands now (the client update's).
        for id in f.game.world.ids() {
            crate::game::combat::melee_ring::create_melee_rings(f.game.world, f.game.tables(), id);
        }
        within_approach_range(f.game.world, f.game.tables(), hero, point, facing, false)
    }

    /// An attack target id that names no object (0x006A83CA, `GetObjectById` null) is not taken.
    #[test]
    fn an_attack_target_not_in_the_world_is_not_taken_0x006a83ca() {
        let (mut w, hero, foe) = fight(Vec3::new(1.0, 0.0, 0.0));
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            within_approach_range(
                f.game.world,
                f.game.tables(),
                hero,
                Vec3::new(0.1, 0.0, 0.0),
                false,
                false
            ),
            Some(foe)
        );
        drop(f);
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .combat
            .set_attack_target(Some(foe + 1000));
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            within_approach_range(
                f.game.world,
                f.game.tables(),
                hero,
                Vec3::new(0.1, 0.0, 0.0),
                false,
                false
            ),
            None
        );
    }

    /// `HasRangedWeapon` (0x006A2AD0, tested at 0x006A8462): a humanoid holding a bow takes no move target, even beside its target.
    #[test]
    fn a_ranged_fighter_takes_no_move_target_0x006a8462() {
        const BOW: crate::test_support::Tables = crate::test_support::Tables {
            ints: &[(crate::tables::bitm_base::ID, "Type", 9, 6)],
            strings: &[(
                crate::tables::apr_base::ID,
                "CombatModelTree",
                crate::test_support::ANY,
                "combat_humanoid",
            )],
            ..crate::test_support::Tables::NONE
        };
        let (mut w, hero, foe) = fight(Vec3::new(1.0, 0.0, 0.0));
        let point = Vec3::new(0.1, 0.0, 0.0);
        assert_eq!(
            asked(&mut w, &BOW, hero, point, false),
            Some(foe),
            "a humanoid with nothing in hand is melee"
        );
        let bow = w.add(
            ObjectType::Item,
            "bow",
            "bow",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        w.get_mut(bow).unwrap().item = Some(crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
            base_item: 9,
            stack: 1,
            ..Default::default()
        }));
        w.holdings_mut(hero)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_MAIN, bow);
        assert_eq!(asked(&mut w, &BOW, hero, point, false), None);
    }

    /// A target that is not a creature is measured from its position with slot 39's 0.0 (0x006A840B): the range is 1.5 + the
    /// hero's 0.6 = 2.1, where a creature's ring would add its radius.
    #[test]
    fn a_non_creature_target_has_no_radius_0x006a840b() {
        let (mut w, hero, _) = fight(Vec3::new(1.0, 0.0, 0.0));
        let chest = chest(&mut w, hero, Vec3::new(2.0, 0.0, 0.0));
        let point = Vec3::new(0.5, 0.0, 0.0);
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            within_approach_range(f.game.world, f.game.tables(), hero, point, false, false),
            Some(chest)
        );
        drop(f);
        w.place_mut(chest).unwrap().position = Vec3::new(2.2, 0.0, 0.0);
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            within_approach_range(f.game.world, f.game.tables(), hero, point, false, false),
            None
        );
    }

    /// A creature target is measured from its nearest usable ring's centre with the ring's radius (0x006A842B): PerSpace 0.5
    /// makes ring 0's radius 0.5 + 1.2 + 0.1 = 1.8, so the range is 1.5 + 1.8 + 0.5 = 3.8. A ring 0.4 m before a creature 4.0 m
    /// off, toward the hero, is in; turned away (4.4 m) it is out; the personal space alone (a 2.5 m range) would not take
    /// the near centre.
    #[test]
    fn a_creature_target_is_measured_from_its_nearest_ring_0x006a842b() {
        let data = spaces(Some(0.4));
        let (mut w, hero, foe) = fight(Vec3::new(4.0, 0.0, 0.0));
        let point = Vec3::new(0.5, 0.0, 0.0);
        w.place_mut(foe).unwrap().orientation = Vec3::new(-1.0, 0.0, 0.0);
        assert_eq!(asked(&mut w, &data, hero, point, false), Some(foe));
        w.place_mut(foe).unwrap().orientation = Vec3::new(1.0, 0.0, 0.0);
        assert_eq!(asked(&mut w, &data, hero, point, false), None);
    }

    /// The slot 0x10 cast is null for a non-creature (0x006A841C): a placeable is never measured from a ring, whatever its
    /// appearance row's ring offset and personal space. The range is 1.5 + 0.0 + the hero's 0.5 = 2.0.
    #[test]
    fn a_non_creature_target_is_never_measured_from_a_ring_0x006a841c() {
        let data = spaces(Some(0.5));
        let (mut w, hero, _) = fight(Vec3::new(1.0, 0.0, 0.0));
        let chest = chest(&mut w, hero, Vec3::new(1.9, 0.0, 0.0));
        w.place_mut(chest).unwrap().orientation = Vec3::new(-1.0, 0.0, 0.0);
        let point = Vec3::new(0.5, 0.0, 0.0);
        assert_eq!(asked(&mut w, &data, hero, point, false), Some(chest));
        w.place_mut(chest).unwrap().position = Vec3::new(2.1, 0.0, 0.0);
        assert_eq!(asked(&mut w, &data, hero, point, false), None);
    }

    /// The range is [`APPROACH_EXTRA`], the target's radius (a placeable's 0.0) and the creature's own (0.6 with no tables),
    /// [`APPROACH_HYSTERESIS`] farther while the creature already has a move target (+0xB28, 0x006A8468).
    #[test]
    fn the_range_is_the_extra_and_both_radii_and_the_hysteresis_with_a_target() {
        let r = crate::game::combat::attack::reach::APPEARANCE_RADIUS;
        let (mut w, hero, _) = fight(Vec3::new(1.0, 0.0, 0.0));
        let chest = chest(
            &mut w,
            hero,
            Vec3::new(APPROACH_EXTRA + r + APPROACH_HYSTERESIS / 2.0, 0.0, 0.0),
        );
        let point = Vec3::new(0.5, 0.0, 0.0);
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            within_approach_range(f.game.world, f.game.tables(), hero, point, false, false),
            None
        );
        assert_eq!(
            within_approach_range(f.game.world, f.game.tables(), hero, point, false, true),
            Some(chest)
        );
        drop(f);
        w.place_mut(chest).unwrap().position = Vec3::new(APPROACH_EXTRA + r - 0.05, 0.0, 0.0);
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            within_approach_range(f.game.world, f.game.tables(), hero, point, false, false),
            Some(chest)
        );
        drop(f);
        w.place_mut(chest).unwrap().position = Vec3::new(APPROACH_EXTRA + r + APPROACH_HYSTERESIS + 0.05, 0.0, 0.0);
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            within_approach_range(f.game.world, f.game.tables(), hero, point, false, true),
            None
        );
    }

    /// The creature must be strictly nearer than the range (`FCOMPP`, `TEST AH, 0x41` at 0x006A84C4): exactly 2.0 m fails.
    #[test]
    fn the_creature_exactly_at_the_range_is_out_0x006a84c4() {
        let data = spaces(None);
        let (mut w, hero, _) = fight(Vec3::new(1.0, 0.0, 0.0));
        let chest = chest(&mut w, hero, Vec3::new(2.0, 0.0, 0.0));
        let point = Vec3::new(1.0, 0.0, 0.0);
        assert_eq!(asked(&mut w, &data, hero, point, false), None);
        w.place_mut(chest).unwrap().position = Vec3::new(1.99, 0.0, 0.0);
        assert_eq!(asked(&mut w, &data, hero, point, false), Some(chest));
    }

    /// The point must be strictly nearer too (0x006A84E0): a creature within range whose point is 2.0 m off the target is out.
    #[test]
    fn the_point_must_be_strictly_within_the_range_too_0x006a84e0() {
        let data = spaces(None);
        let (mut w, hero, _) = fight(Vec3::new(1.0, 0.0, 0.0));
        let chest = chest(&mut w, hero, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(asked(&mut w, &data, hero, Vec3::new(3.0, 0.0, 0.0), false), None);
        assert_eq!(
            asked(&mut w, &data, hero, Vec3::new(2.99, 0.0, 0.0), false),
            Some(chest)
        );
        assert_eq!(asked(&mut w, &data, hero, Vec3::new(0.0, 1.5, 0.0), false), Some(chest));
        assert_eq!(asked(&mut w, &data, hero, Vec3::new(1.0, 2.0, 0.0), false), None);
    }

    /// The facing test fails only a negative dot (`TEST AH, 0x5`, `JP` at 0x006A8552): a point square to the target passes.
    #[test]
    fn a_point_square_to_the_target_passes_the_facing_test_0x006a8552() {
        let (mut w, hero, foe) = fight(Vec3::new(1.0, 0.0, 0.0));
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            within_approach_range(
                f.game.world,
                f.game.tables(),
                hero,
                Vec3::new(0.0, 1.0, 0.0),
                true,
                false
            ),
            Some(foe)
        );
        assert_eq!(
            within_approach_range(
                f.game.world,
                f.game.tables(),
                hero,
                Vec3::new(-0.1, 1.0, 0.0),
                true,
                false
            ),
            None
        );
        assert_eq!(
            within_approach_range(
                f.game.world,
                f.game.tables(),
                hero,
                Vec3::new(-0.1, 1.0, 0.0),
                false,
                false
            ),
            Some(foe)
        );
    }

    /// Every apr_base row with a `PerSpace` of `space` and ring 0 closed all round (a disabled arc of 360 degrees, which
    /// `NearestUsableRing` 0x007CC1A0 passes over), 0.4 m along the facing.
    fn closed(space: f32) -> crate::test_support::TableRows {
        use crate::tables::apr_base;
        use crate::test_support::{ANY, TableRows};
        TableRows::default()
            .float(apr_base::ID, "PerSpace", ANY, space)
            .float(apr_base::ID, "MeleeRingDisabledEnd", ANY, 360.0)
            .float(apr_base::ID, "MeleeRingOffset", ANY, 0.4)
    }

    /// Slot 0x6C (0x006A83DD) is `CCObject::IsActive` (0x00699FA0): a target switched off, or one whose deactivation is
    /// pending, is not taken.
    #[test]
    fn a_target_that_is_not_active_is_not_taken_0x006a83dd() {
        let point = Vec3::new(0.1, 0.0, 0.0);
        let (mut w, hero, foe) = fight(Vec3::new(1.0, 0.0, 0.0));
        w.activity_mut(foe).unwrap().deactivating = true;
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            within_approach_range(f.game.world, f.game.tables(), hero, point, false, false),
            None
        );
        drop(f);
        w.activity_mut(foe).unwrap().deactivating = false;
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            within_approach_range(f.game.world, f.game.tables(), hero, point, false, false),
            Some(foe)
        );
        drop(f);
        w.activity_mut(foe).unwrap().active = false;
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            within_approach_range(f.game.world, f.game.tables(), hero, point, false, false),
            None
        );
    }

    /// A creature with no usable ring (`NearestUsableRing` null, 0x006A8432) keeps its position and its personal space
    /// (0x006A840B): the range is 1.5 + 0.5 + 0.5 = 2.5 from where it stands, not 3.8 from the closed ring's centre 0.4 m
    /// nearer.
    #[test]
    fn a_creature_with_no_usable_ring_is_measured_from_its_position_0x006a8432() {
        let data = closed(0.5);
        let (mut w, hero, foe) = fight(Vec3::new(2.6, 0.0, 0.0));
        w.place_mut(foe).unwrap().orientation = Vec3::new(-1.0, 0.0, 0.0);
        let point = Vec3::new(0.5, 0.0, 0.0);
        assert_eq!(asked(&mut w, &data, hero, point, false), None);
        w.place_mut(foe).unwrap().position = Vec3::new(2.4, 0.0, 0.0);
        assert_eq!(asked(&mut w, &data, hero, point, false), Some(foe));
    }

    /// The range's three terms are summed before the one store as a float (0x006A8494..0x006A84AA). With both personal
    /// spaces 0.5 + 2^-23, 1.5 + s + s is 2.5 + 2^-22 exactly, where a float sum of each step is 2.5 (1.5 + s rounds down to
    /// 2.0, then 2.0 + s down to 2.5): a target 2.5 m off is within the range, one 2.5 + 2^-22 m off is at it and out.
    #[test]
    fn the_range_is_rounded_to_a_float_once_0x006a84aa() {
        let data = closed(0.5 + f32::EPSILON);
        let (mut w, hero, foe) = fight(Vec3::new(2.5, 0.0, 0.0));
        let point = Vec3::new(0.5, 0.0, 0.0);
        assert_eq!(asked(&mut w, &data, hero, point, false), Some(foe));
        w.place_mut(foe).unwrap().position = Vec3::new(2.5 + 2.0 * f32::EPSILON, 0.0, 0.0);
        assert_eq!(asked(&mut w, &data, hero, point, false), None);
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-6
    }

    /// `DirectionToTarget` (0x00A63770) aims at the target's strike point (slot 29, 0x00A637BC): a creature's nearest usable
    /// ring's centre, not its position. Ring 0 keeps 0.6 of its row's `MeleeRingOffset` (`CreateMeleeRings` 0x006AC39E), so
    /// an offset of 0.5 puts the centre 0.3 m before the target along its facing, here toward the hero.
    #[test]
    fn the_direction_aims_at_the_rings_centre_0x00a637bc() {
        let data = spaces(Some(0.5));
        let (mut w, _, foe) = fight(Vec3::new(4.0, 3.0, 0.0));
        w.place_mut(foe).unwrap().orientation = Vec3::new(-1.0, 0.0, 0.0);
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        crate::game::combat::melee_ring::create_melee_rings(f.game.world, f.game.tables(), foe);
        let from = Vec3::new(0.7, 0.0, 0.0);
        let aim = aim_point(f.game.world, foe, from);
        assert!(near(aim, Vec3::new(3.7, 3.0, 0.0)), "{aim:?}");
        let half = 0.5_f32.sqrt();
        assert!(near(direction_to_target(from, aim), Vec3::new(half, half, 0.0)));
    }

    /// A creature with no usable ring (a disabled arc of a whole turn, 0x007CC2B0) is aimed at its position
    /// (`GetStrikePoint` 0x006A4EA0), whatever its ring offset.
    #[test]
    fn a_target_with_no_usable_ring_is_aimed_at_its_position_0x006a4ea0() {
        let data = closed(0.5);
        let (mut w, _, foe) = fight(Vec3::new(4.0, 0.0, 0.0));
        w.place_mut(foe).unwrap().orientation = Vec3::new(-1.0, 0.0, 0.0);
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        assert_eq!(aim_point(f.game.world, foe, Vec3::ZERO), Vec3::new(4.0, 0.0, 0.0));
    }

    /// Slot 29 is the target's own class's (0x00A637B1..0x00A637BC): a placeable has no ring, so it is aimed at where it
    /// stands (`CCPlaceable::GetStrikePoint` 0x0074D580, no crust hook node), whatever its appearance row's ring offset.
    #[test]
    fn a_placeable_target_is_aimed_at_by_its_own_slot_29_0x00a637bc() {
        let data = spaces(Some(0.4));
        let (mut w, hero, _) = fight(Vec3::new(1.0, 0.0, 0.0));
        let chest = chest(&mut w, hero, Vec3::new(0.0, 4.0, 0.0));
        w.place_mut(chest).unwrap().orientation = Vec3::new(0.0, -1.0, 0.0);
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        let aim = aim_point(f.game.world, chest, Vec3::ZERO);
        assert_eq!(aim, Vec3::new(0.0, 4.0, 0.0));
        assert_eq!(direction_to_target(Vec3::ZERO, aim), Vec3::new(0.0, 1.0, 0.0));
    }

    /// A move target whose object is gone (the input's +0x38 null, 0x00A637A6) is aimed at the controller's own point
    /// ([`MOVE_TARGET_POINT`], +0xC0, zeroed by `SetMoveTarget`): the creature faces the world's origin.
    #[test]
    fn a_gone_move_target_aims_at_the_controllers_point_0x00a637a6() {
        let (mut w, _, foe) = fight(Vec3::new(4.0, 0.0, 0.0));
        let f = crate::scripting::delivery::functions(&mut w);
        let from = Vec3::new(3.0, 4.0, 0.0);
        let aim = aim_point(f.game.world, foe + 1000, from);
        assert_eq!(aim, MOVE_TARGET_POINT);
        assert!(near(direction_to_target(from, aim), Vec3::new(-0.6, -0.8, 0.0)));
    }

    /// The aim only reads: the target and the creature are where they were, and asking again answers the same.
    #[test]
    fn aiming_changes_neither_creature() {
        let data = spaces(Some(0.4));
        let (mut w, hero, foe) = fight(Vec3::new(4.0, 0.0, 0.0));
        w.place_mut(foe).unwrap().orientation = Vec3::new(-1.0, 0.0, 0.0);
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        let first = aim_point(f.game.world, foe, Vec3::ZERO);
        assert_eq!(aim_point(f.game.world, foe, Vec3::ZERO), first);
        drop(f);
        assert_eq!(w.place(foe).unwrap().position, Vec3::new(4.0, 0.0, 0.0));
        assert_eq!(w.place(foe).unwrap().orientation, Vec3::new(-1.0, 0.0, 0.0));
        assert_eq!(w.place(hero).unwrap().position, Vec3::ZERO);
        assert_eq!(
            crate::test_support::creature_data(w.get(hero).unwrap())
                .combat
                .attack_target(),
            Some(foe)
        );
    }

    /// `Vector3::Normalized` of a vector under 1e-3 m long is (1, 0, 0) (0x006A8514): a point at the creature's own place faces
    /// "along +x", so with the target behind (-x) the facing test fails where a zero vector would pass it.
    #[test]
    fn approach_range_normalizes_a_degenerate_direction_to_x_0x006a8514() {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.module();
        let foe = w.add(ObjectType::Creature, "foe", "", area, Vec3::new(-1.0, 0.0, 0.0));
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .combat
            .set_attack_target(Some(foe));
        crate::test_support::creature_data_mut(w.get_mut(hero).unwrap())
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(
            within_approach_range(
                f.game.world,
                f.game.tables(),
                hero,
                Vec3::new(0.0, 0.0, 0.0),
                true,
                false
            ),
            None
        );
        assert_eq!(
            within_approach_range(
                f.game.world,
                f.game.tables(),
                hero,
                Vec3::new(0.0, 0.0, 0.0),
                false,
                false
            ),
            Some(foe)
        );
    }
}
