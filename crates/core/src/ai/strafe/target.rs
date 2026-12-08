use crate::game::combat::CreatureData;
use crate::game::combat::attack::deathblow_start::combat_humanoid_look;
use crate::game::combat::attack::reach;
use crate::game::combat::melee_ring;
use crate::game::items::equipment;
use crate::math::Vec3;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::activity::Activity;
use crate::world::state::object::model_state::ModelState;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType};
use bevy_ecs::world::EntityRef;

/// The range a melee creature takes its target as the move target from, beyond both its personal space and the target's
/// (the float 0x00C021FC).
pub const APPROACH_EXTRA: f32 = 1.5;
/// How much farther the range is while the creature already has a move target (the float 0x00C02200, read through
/// creature +0xB28, the controller's +0xF8).
pub const APPROACH_HYSTERESIS: f32 = 0.25;
/// The point the drive asks about is this far ahead along its facing (the float 0.1 at 0x007A8F00).
pub const DRIVE_AHEAD: f32 = 0.1;

/// Flag 2 of the data a command's walk runs on, where its start sets it: `Commands::UseObjectStart` (0x00745920) sets
/// it on its sub-action 4's fresh data (`SetFlag(2, 1)` at 0x007459D3). The move update's walk part reads it each run
/// (`GetFlag(2)` at 0x007A93F6): set, [`within_approach_range`] is not asked and the move target is cleared (`JNZ
/// 0x007a9482`, `ClearMoveTarget` 0x00742D30), so a creature walking to use an object in combat does not strafe about
/// its attack target.
pub fn walk_takes_no_move_target(command: &crate::game::commands::CommandData) -> bool {
    command.kind == crate::game::commands::USE_OBJECT
}

/// The creature's attack target for the move target: `CCCreature::IsWithinCombatApproachRange` (0x006A8380). In combat
/// only; its attack target (the combat data's +4) must be an active object; and only a melee fighter (no ranged
/// weapon). The target's place is its position, or, for a creature, the centre of the nearest usable melee ring
/// (`MeleeRings:: NearestUsableRing`) with the ring's radius in place of the target's personal space (a non-creature's
/// 0.0). The range is [`APPROACH_EXTRA`] (plus [`APPROACH_HYSTERESIS`] `has_target`) + the target's radius + the
/// creature's, squared: both the creature and `point` are to be nearer than that to the target's place in 3-D, and with
/// `check_facing` the direction to `point` must not point away from the one to the target (a negative dot product
/// fails). Answers the target.
pub fn within_approach_range(
    world: &World,
    tables: &dyn Data,
    me: u32,
    point: Vec3,
    check_facing: bool,
    has_target: bool,
) -> Option<u32> {
    // `IsInCombat` (0x006A83A7) compares the combat state with 1 exactly.
    let ecs = world.ecs();
    let mover = ecs.get_entity(world.entity_of(me)?).ok()?;
    let combat = &mover.get::<CreatureData>()?.combat;
    if !combat.state().is_in_combat() {
        return None;
    }
    let here = mover.get::<Place>()?.position;
    let target = combat.attack_target()?;
    let target_entity = ecs.get_entity(world.entity_of(target)?).ok()?;
    let kind = target_entity.get::<Object>()?.kind;
    let target_position = target_entity.get::<Place>()?.position;
    // Slot 0x6C of the target's +0x70 (0x006A83D9) is `CCObject::IsActive` (0x00699FA0): active, no deactivation
    // pending.
    if !target_entity.get::<Activity>().is_some_and(Activity::is_active) {
        return None;
    }
    // The target's place and radius: its position and slot 39 (0x006A840B: a creature's `PersonalSpace`, any other
    // object's 0.0), else, for a creature (its slot 0x10 cast, 0x006A8418), its nearest usable ring from the creature
    // (0x006A842B).
    let (place, radius) = if kind == ObjectType::Creature {
        melee_ring::nearest_usable_ring(world, target, here)
            .unwrap_or_else(|| (target_position, reach::per_space_of(tables, appearance(target_entity))))
    } else {
        (target_position, 0.0)
    };
    let mover_appearance = appearance(mover);
    // The type check avoids fetching the owned CombatModelTree string for an unarmed or melee fighter.
    if matches!(equipment::main_hand_type(world, tables, me), Some(5 | 6))
        && combat_humanoid_look(tables, mover_appearance)
    {
        return None;
    }
    let extra = APPROACH_EXTRA + if has_target { APPROACH_HYSTERESIS } else { 0.0 };
    // The three summed on the x87 stack and stored once as a float (0x006A8494..0x006A84AA), then squared to a float.
    let reach =
        (f64::from(extra) + f64::from(radius) + f64::from(reach::per_space_of(tables, mover_appearance))) as f32;
    let limit = reach * reach;
    // `FCOMPP`, `TEST AH, 0x41` (0x006A84C4, 0x006A84E4): on only where the limit is greater, a NaN distance failing.
    let within = |p: Vec3| place.distance_squared(p) < limit;
    if !within(here) || !within(point) {
        return None;
    }
    if check_facing {
        // `Vector3::Normalized` (0x00451A30, called at 0x006A8514): (1, 0, 0) for a vector under 1e-3 m long, where the
        // dot product then takes that vector's x.
        let ahead = (point - here).normalized();
        let to = (place - here).normalized();
        if ahead.dot(to) < 0.0 {
            return None;
        }
    }
    Some(target)
}

fn appearance(entity: EntityRef<'_>) -> i32 {
    entity.get::<ModelState>().map_or(0, |m| m.appearance)
}

/// The controller's move target point (+0xC0..+0xC8), which `DirectionToTarget` (0x00A6377B..0x00A637A2) aims at where
/// the move target's object is not found: zeroed by both its writers, `SetMoveTarget` (0x007A3400) and
/// `ClearMoveTarget` (0x00742D30), so the world's origin.
pub const MOVE_TARGET_POINT: Vec3 = Vec3::ZERO;

/// Where a creature with a move target faces and strafes toward (`MovementController::DirectionToTarget` 0x00A63770
/// with the aim mode the drive and the move update give, 1, at 0x00A637A8): the target's strike point from `from` (its
/// slot 29 at 0x00A637BC, `CCCreature::GetStrikePoint` 0x006A4EA0: the nearest usable melee ring's centre, else its
/// position; a placeable's its own). Where the target's object is gone (the input's +0x38, `GetObjectById` of the move
/// target at 0x006BB890, null: 0x00A637A6) the controller's own point, [`MOVE_TARGET_POINT`].
pub fn aim_point(world: &World, target: u32, from: Vec3) -> Vec3 {
    if world.get(target).is_none() {
        return MOVE_TARGET_POINT;
    }
    melee_ring::striking_point(world, target, from)
}

/// The direction a creature with a move target turns toward (`MovementController::DirectionToTarget` 0x00A63770): the
/// 3D delta from `from` to its aim point `to` normalised by `Vector3::Normalized`, which gives (1, 0, 0) where its
/// squared length is at most [`crate::math::NO_DIRECTION_SQUARED`] (0x00A637E2), so a creature standing on its target's
/// point turns to +x, and a delta that is nearly vertical keeps the bearing its plane part has (`TurnTowardMovement`
/// reads it by `Vector3::ToAngle`).
pub fn direction_to_target(from: Vec3, to: Vec3) -> Vec3 {
    (to - from).normalized()
}

#[cfg(test)]
mod tests;
