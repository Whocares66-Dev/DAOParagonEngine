//! A use's target, approach, facing and weapon stance.

use crate::TABLE_ABILITIES;
use crate::game::combat::attack::line_of_sight;
use crate::game::effects::queries;
use crate::game::party::membership;
use crate::game::{Game, combat, items};
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;

/// An ability's `TargetType` bits (ABI_base; the scripts' `TARGET_TYPE_*`): the engine's target test reads them.
pub const TARGET_SELF: i32 = 0x01;
pub const TARGET_FRIENDLY: i32 = 0x02;
pub const TARGET_HOSTILE: i32 = 0x04;
pub const TARGET_PLACEABLE: i32 = 0x08;
pub const TARGET_AREA_OF_EFFECT: i32 = 0x10;
pub const TARGET_GROUND: i32 = 0x20;
pub const TARGET_BODY: i32 = 0x40;
/// Set on an ability that may be used by one follower on another that is hostile to it (an enemy follower).
pub const TARGET_FOLLOWER_VS_FOLLOWER: i32 = 0x80;

/// Whether `target` is valid for an ability of `target_type` cast by `caster`: the engine's test after the cast's
/// checks (`Commands::IsValidAbilityTarget` 0x00742E00; DAOLib dev/ABILITIES.md names it), which ends the command at
/// once, no mana spent, where it fails. The ground bit lets no target (-1) through; an id `GetObjectById` does not find
/// (none, the module, an area, the party) is invalid. A creature (type byte 6): itself needs the self bit; one whose
/// health (slot 0x120, an int) is exactly 0, the body bit (0x00742E68: below 0 goes on as living); a living one that is
/// not hostile to the caster (`IsObjectHostile(target, caster)`, a neutral too), the friendly bit; one that is, the
/// hostile bit, except that where both are in the active party (`CCParty::IsInParty` 0x00631830, not the pool) only the
/// 0x80 bit allows it. A placeable (10) needs the placeable bit, an area of effect (12) its bit; any other object is
/// valid. The scripts' `Ability_IsAbilityTargetValid` checks only death and dying (it is not a hostility test).
pub fn target_valid(world: &World, caster: u32, target: u32, target_type: i32) -> bool {
    use crate::world::state::object::ObjectType;
    if target_type & TARGET_GROUND != 0 && target == OBJECT_INVALID {
        return true;
    }
    let Some(t) = world.object(target) else {
        return false;
    };
    match t.kind {
        ObjectType::Creature => {
            if target == caster {
                return target_type & TARGET_SELF != 0;
            }
            if world.health_of(target) == 0 {
                return target_type & TARGET_BODY != 0;
            }
            if !combat::hostile_to(world, target, caster) {
                return target_type & TARGET_FRIENDLY != 0;
            }
            if membership::in_party(world, caster) && membership::in_party(world, target) {
                return target_type & TARGET_FOLLOWER_VS_FOLLOWER != 0;
            }
            target_type & TARGET_HOSTILE != 0
        }
        ObjectType::Placeable => target_type & TARGET_PLACEABLE != 0,
        ObjectType::AreaOfEffect => target_type & TARGET_AREA_OF_EFFECT != 0,
        _ => true,
    }
}

/// The sub-actions `Commands::UseAbilityStart` (0x00743F50) queues before the use's sub-action 50, by the caster's own
/// effect flags: the builder calls the effects holder's slot 3 (`MOV EAX, [EDX+0xC]; CALL EAX` at 0x00744253 and
/// 0x00744479), which for a creature is its appearance's `DefaultEffectFlags` alone (0x006A9000,
/// [`queries::default_effect_flags`]), not `GetEffectsFlags` (0x00A64740), so no effect the caster is under is in them.
/// None for a use on the caster itself (0x0074424A); else the approach (4, 14 or 15) unless bit 1
/// (`EFFECT_FLAG_DISABLE_MOVEMENT`) is set (`TEST AL, 1` at 0x0074425B), so a creature whose appearance may not move
/// uses it from where it stands; and the turn to face (39 or 40) unless bit 2 is set (`TEST AL, 2` at 0x00744481). A
/// caster an effect holds still is given the approach and the turn all the same, and it is those sub-actions' own tests
/// that then hold or fail the use (`ApproachMelee`'s -8 at 0x007AA870, `TurnToward`'s -8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UseMoves {
    pub approach: bool,
    pub turn: bool,
}

pub fn use_moves(world: &World, data: &dyn Data, caster: u32, target: u32) -> UseMoves {
    if target == caster {
        return UseMoves {
            approach: false,
            turn: false,
        };
    }
    let flags = queries::default_effect_flags(world, Some(data), caster);
    UseMoves {
        approach: flags & crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED == 0,
        turn: flags & crate::game::combat::attack::turn_toward::FLAG_TURN_DISABLED == 0,
    }
}

/// The sub-action `Commands::UseAbilityStart` (0x00743F50) queues to bring the caster to a target it is not: an ability
/// of `Range` 0 (the test at 0x0074427B) goes to melee reach of an object (4, 0x007442E1 not taken); one of another
/// range to within its reach of an object (15, 0x00744431 not taken); either at the ground (`ground`: the target -1) to
/// a point (14).
pub fn approach_kind(range: i32, ground: bool) -> u32 {
    if ground {
        crate::game::commands::SUBACTION_APPROACH_POINT
    } else if range == 0 {
        crate::game::commands::SUBACTION_APPROACH_MELEE
    } else {
        crate::game::commands::SUBACTION_APPROACH_OBJECT
    }
}

/// The sub-action that turns the caster to its target: toward the ground point (40) or an object (39), by the target -1
/// (0x0074449C).
pub fn turn_kind(ground: bool) -> u32 {
    if ground {
        crate::game::commands::SUBACTION_TURN_POINT
    } else {
        crate::game::commands::SUBACTION_TURN_OBJECT
    }
}

/// The target a use-ability command is carried out on (`Commands::UseAbilityStart` 0x00743F50 at
/// 0x007441AC..0x007441D4): its object 0 while an object of that id exists (`GetObjectById` 0x005D5BE0, 0x007441B0: not
/// an area, the module or the party); else, gone or never given, `OBJECT_INVALID`, a use on the ground at the command's
/// vector 0, which the target test then judges by the ground bit.
pub fn use_target(world: &World, target: u32) -> u32 {
    if world.object(target).is_some() {
        target
    } else {
        OBJECT_INVALID
    }
}

/// bitm_base's `Type` of a mage's staff.
const STAFF: i32 = 5;

/// The stance a use of `ability` asks of `caster`: `Some(true)` draws, `Some(false)` sheathes, `None` leaves the
/// weapons as they are (`0x00742F20`, the value `Commands::UseAbilityStart` 0x00743F50 gives its approach as int 2 and
/// its sub-action 50 as int 6). A staff in the main hand draws for a spell and asks nothing of any other ability,
/// whatever its row says; any other hand, or none, takes abi_base's `AutoDraw` (1 draws, 2 sheathes: `0x007A4F90`,
/// where anything but 2 draws).
pub fn ability_stance(world: &World, data: &dyn Data, caster: u32, ability: i32) -> Option<bool> {
    let int = |column: &str| data.m2da_int(TABLE_ABILITIES, column, ability, "").unwrap_or(0);
    let (main, _, _) = items::hand_types(world, data, caster);
    let mode = if main == STAFF {
        i32::from(int("AbilityType") == crate::game::abilities::held::SPELL)
    } else {
        int("AutoDraw")
    };
    match mode {
        0 => None,
        2 => Some(false),
        _ => Some(true),
    }
}

/// `CSSubActionHandler::QueueAimFireIfSeen`'s test (0x007A4DD0): whether the caster sees what the use is aimed at,
/// which decides that the pending step queues the Aim (animation 0xF9), the aim's wait (sub-action 6) and Fire (0xF3)
/// steps (the caller does that only for an ability whose rules column 0xD97C90C5 has bit 0, abi_base `Flags` & 1,
/// 0x007A8752). A target that exists: `Combat::LineOfSight(caster, target, target id, 0)` (0x007A4DF3),
/// [`attack_sight_ray`](crate::game::combat::attack::line_of_sight::attack_sight_ray); none:
/// `Combat::LineOfSightToPoint(caster, point, -1)` (0x007A4DE1),
/// [`point_sight_ray`](crate::game::combat::attack::line_of_sight::point_sight_ray). Seen where the host has no
/// collision; not where the caster is in no area or gone.
pub fn queue_aim_fire_if_seen(game: &mut Game<'_>, caster: u32, target: u32, point: Vec3) -> bool {
    let ray = if game.world.get(target).is_some() {
        line_of_sight::attack_sight_ray(game, caster, target).map(|r| (r, target))
    } else {
        line_of_sight::point_sight_ray(game.world, caster, point).map(|r| (r, line_of_sight::NO_IGNORE))
    };
    ray.is_some_and(|(ray, ignore)| ray.is_clear(game.tables(), ignore))
}
