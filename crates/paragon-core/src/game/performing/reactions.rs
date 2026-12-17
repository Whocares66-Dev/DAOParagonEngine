//! Combat swing masks and evade reactions.

use crate::game::Game;
use crate::game::commands::queue::Orders;
use crate::game::commands::{ATTACK, CommandData, SUBACTION_SWING};
use crate::math::Vec3;
use crate::world::World;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType};

/// anim_combat's Evade v1 and v2 (rows 181 and 176): the target's block or dodge on a miss. The clip is the weapon
/// style's (`rct_ow_block`, `rct_sw_block`, `rct_tw_block_v2`, `rct_dw_block`, else `rct_ev_v1`; lib-agent-2, anim2hit
/// 3).
pub const EVADE_V1: i32 = 181;
pub const EVADE_V2: i32 = 176;
/// The angle within which a target must face its attacker to evade (0x006AAE20: 30 degrees).
const EVADE_FACING: f32 = 30.0;

/// Which hands a swing's row must fit (`CCCreature::GetSwingResults` 0x006A40D0): for a creature whose weapon style is
/// 2 (dual weapons, `GetWeaponStyle` now, whatever it was drawn with) bit 0 if the main hand's blow landed and bit 1 if
/// the off hand's; 3 (any row) for every other style.
pub fn swing_hand_mask(weapon_style: crate::game::combat::combat_data::WeaponStyle, landed: [bool; 2]) -> u8 {
    if weapon_style == crate::game::combat::combat_data::WeaponStyle::DualWield {
        u8::from(landed[0]) | (u8::from(landed[1]) << 1)
    } else {
        3
    }
}

/// The next of a small generator (xorshift), for the picks the engine makes with rand().
pub fn xorshift(state: &mut u32) -> u32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    *state
}

/// The target's evade on a miss (lib-agent-2, anim2hit 3 and cbt-ev, 0x006AAE20): the gate (cbt-ev, "Q3", read at
/// 0x006AAE9E to 0x006AAF4E), after the clip and facing: the target is idle (no command) and the attacker's own queue
/// is empty ([`waiting_commands`]: the command under way is not in it); or its own attack command is in its Swing
/// sub-action (1: `0x0073C7B0`), aimed at this attacker, with a melee weapon, and both its hands' results still 0 or 3
/// (no result yet, or a miss), which is `swinging_at_attacker`. Never while it walks up (sub-actions 4, 50, 39), turns
/// or uses an ability. `current` is the kind of the target's command under way.
pub fn evade_allowed(current: Option<i32>, attacker_queue: usize, swinging_at_attacker: bool) -> bool {
    match current {
        None => attacker_queue == 0,
        Some(kind) if kind == ATTACK => swinging_at_attacker,
        Some(_) => false,
    }
}

/// The attacker's queue as `PlayMissEvadeReaction` counts it (0x006AAEC6: `Stub::GetDword_0x8` of the list at +0x2CC,
/// the size at +0x2D4): the commands waiting. `StartNextCommand` (0x0073C7D0) pops the head into the command under way,
/// so that one is not in the count, and an attacker mid-attack with nothing queued after it counts 0.
pub fn waiting_commands(world: &World, object: u32) -> usize {
    world.orders(object).map_or(0, |o| o.commands.len())
}

/// The target must face the attacker within 30 degrees (0x006AAE20): the way from the target to the attacker,
/// normalised in 3-D (`Vector3::Normalized`, CALL 0x006AAF88: (1, 0, 0) where they stand within a millimetre), against
/// the target's orientation vector (+0x130) by `Vector3::AngleBetween` (CALL 0x006AAF99), which takes both on the
/// ground. More than 30 refuses (0x006AAFB4); a NaN does not.
pub fn evade_faces(target: Vec3, attacker: Vec3, orientation: Vec3) -> bool {
    let (Vec3 { x: ax, y: ay, z: az }, Vec3 { x: tx, y: ty, z: tz }) = (attacker, target);
    let to = Vec3::new(ax - tx, ay - ty, az - tz).normalized(); // CALL 0x006AAF88
    orientation.angle_between(to).partial_cmp(&EVADE_FACING) != Some(std::cmp::Ordering::Greater)
}

/// Evade v1 (181) or v2 (176) by the parity of rand() (0x006AAFBA to 0x006AAFD2): 176 on an even draw whatever the
/// creature's clips; only 181's clip was asked for, before (0x006AAEA5).
pub fn evade_row(random: u32) -> i32 {
    if random & 1 == 0 { EVADE_V2 } else { EVADE_V1 }
}

/// The hand-record results that leave a swinging target free to evade (0x006AAF24 to 0x006AAF4E): 0, no result yet, and
/// 3, a miss (`RESULT_MISS`).
const EVADE_FREE_RESULTS: [i32; 2] = [0, crate::game::combat::attack::RESULT_MISS];

/// The add behaviour `QueuePlayAnimation` (0x0073D150) is given (`PUSH 0x2` at 0x006AAFE0): in front, the queue cleared
/// hard first (`ClearAllCommands(1, 0)`).
const EVADE_QUEUE_BEHAVIOUR: i32 = 2;

/// The evade's block as `PlayMissEvadeReaction` (0x006AAE20) fills it: its +4, the command's data int 7, set to 1
/// (0x006AAFFC), the play's fade at 3.0 ([`crate::game::commands::animation::BLOCK_BLEND_FOLLOW_ON`]).
const EVADE_BLOCK_BLEND: i32 = crate::game::commands::animation::BLOCK_BLEND_FOLLOW_ON;

/// The evade's block's +8, the command's data int 1, as `CommandParameterBlock`'s constructor leaves it (0x0069F68D): a
/// tree kind of 1, which with the block's empty tree name changes no tree (`PlayAnimationStart` 0x00744870,
/// 0x007449B5).
const EVADE_BLOCK_KIND: i32 = crate::animation::trees::APPLY_FIRST;

/// `CCCreature::PlayMissEvadeReaction` (0x006AAE20), for an attacker's hand whose record is a miss (3) on `target`, the
/// caller's (`OnAttackImpactReactionEvent` 0x006AB040) part: the target, a creature found (0x006AAE8F), must have Evade
/// v1's clip (`HasAnimation(0xB5)` 0x006AAEA5: `has_evade`), and then either be idle with the attacker's queue empty
/// ([`waiting_commands`], 0x006AAEC6), or be in its own attack's Swing sub-action (`IsConjuring` 1, 0x006AAEE4: the
/// swing itself, not the side turn attack's clip, sub-action 37, nor a shot's steps) at this attacker (its combat
/// data +4, 0x006AAEFD), with no ranged weapon now (`HasRangedWeapon` 0x006AAF07) and both its hands' records 0 or 3
/// (its swing, the front step of its list). The attacker must have it in striking reach (`InStrikingReach` 0x006A3DC0)
/// and it must face the attacker ([`evade_faces`]). Only then is rand() drawn (`random`), the row picked
/// ([`evade_row`]) and queued as a PlayAnimation in front of a cleared queue (`QueuePlayAnimation` 0x0073D150 with
/// front 1, static 0 and behaviour 2): of the row alone, no loops and no play next (the data's int 2 and flag 4 are not
/// set), fading in at 3.0 (its int 7 of 1), its speed the block's 1.0. The row queued, or none. `f` carries the game's
/// tables, which the ranged weapon and the reach read.
///
/// Left out: the answer in AL (0 for a null event or record or a record's result of 0, else 1), which the one caller
/// (0x006AB040) drops, going straight from its CALL (0x006AB0D2) to its epilogue; and the record's own test for a miss
/// (0x006AAE7C), made where the reaction is raised (`crate::game::swing::carry_out`), with the hand the event names.
pub fn play_miss_evade_reaction(
    f: &mut Game<'_>,
    attacker: u32,
    target: u32,
    has_evade: bool,
    random: impl FnOnce(&mut crate::random::Randoms) -> u32,
) -> Option<i32> {
    if !has_evade || f.world.creature_dead(target) || f.world.update_held(target) {
        return None;
    }
    let world = &*f.world;
    let ecs = world.ecs();
    let attacker_ref = ecs.get_entity(world.entity_of(attacker)?).ok()?;
    let from = attacker_ref.get::<Place>()?.position;
    let target_ref = ecs.get_entity(world.entity_of(target)?).ok()?;
    target_ref.get::<Object>().filter(|o| o.kind == ObjectType::Creature)?;
    let target_place = target_ref.get::<Place>()?;
    let orders = target_ref.get::<Orders>()?;
    let (at, orientation, current) = (
        target_place.position,
        target_place.orientation,
        orders.current.as_ref().map(|c| c.kind),
    );
    // ForScript_IsConjuring asks only the front step's type. The combat target can
    // change while the old swing remains uninterruptible (0x006AAEE4..0x006AAF4E).
    let swinging_at_attacker = orders.sub_actions.front_type() == Some(SUBACTION_SWING)
        && target_ref.get::<crate::game::combat::CreatureData>().is_some_and(|c| {
            c.combat.attack_target() == Some(attacker)
                && c.attack.hands.iter().all(|h| EVADE_FREE_RESULTS.contains(&h.result))
        })
        && !crate::game::items::equipment::has_ranged_weapon(world, f.tables, target);
    let allowed = evade_allowed(current, waiting_commands(world, attacker), swinging_at_attacker);
    if !allowed || !evade_faces(at, from, orientation) {
        return None;
    }
    // CALL 0x006A3DC0 at 0x006AAF5D
    if !crate::game::combat::attack::reach::in_striking_reach(world, f.tables, attacker, target) {
        return None;
    }
    let row = evade_row(random(f.world.random_mut())); // CALL 0x008E6A8E at 0x006AAFBF
    crate::game::commands::queue::queue_new_command(
        f,
        target,
        CommandData {
            kind: crate::game::commands::PLAY_ANIMATION,
            ints: crate::game::commands::animation::block_ints(row, EVADE_BLOCK_KIND, EVADE_BLOCK_BLEND),
            ..CommandData::default()
        },
        EVADE_QUEUE_BEHAVIOUR,
        true,
    ); // CALL 0x0073D150 at 0x006AB004
    Some(row)
}
