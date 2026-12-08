use super::ActionHost;
use crate::game::combat::is_creature;
use crate::game::commands::{ATTACK, CommandData, USE_ABILITY};
use crate::game::party::membership::in_party;
use crate::gui::GameMode;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::interact::interactive;
use crate::world::state::object::ObjectType;

/// The kinds `GetPrimaryActionKind` and `GetSecondaryActionKind` answer, and `PerformActionOnTarget` switches on.
pub const KIND_NONE: i32 = 0;
/// A conversation with the creature.
pub const KIND_TALK: i32 = 3;
/// An attack on it.
pub const KIND_ATTACK: i32 = 4;
/// `CCParty::Select`: no kind answers it, a caller may give it.
pub const KIND_SELECT: i32 = 5;
/// `CCParty::Deselect`: likewise.
pub const KIND_DESELECT: i32 = 6;
/// An item's kind: `PerformActionOnTarget` has no case for it.
pub const KIND_ITEM: i32 = 7;
/// A use of the placeable, or of the corpse's bag.
pub const KIND_USE: i32 = 8;
/// Nothing, as 0, but the cursor shows it as invalid (0x0070CDA0): a party member where the click does not talk.
pub const KIND_INVALID: i32 = -1;

/// A creature's body bag with something to take (`CCCreature::HasLootableBodyBag` 0x006AB100), for the primary kind.
fn lootable_bag(world: &World, host: &dyn ActionHost, creature: u32) -> Option<u32> {
    crate::game::items::loot::lootable_body_bag(world, host.data().unwrap_or(&crate::game::NoTables), creature)
}

/// Which of the two kinds is asked for: they differ for a party member, a corpse and a placeable.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Which {
    Primary,
    Secondary,
}

/// `GetPrimaryActionKind` (0x0070CAD0, ID 16224), the kind a click on `object` carries out.
///
/// A creature: the controlled one 0. A member of the party 3 (talk, to swap control) while the controlled creature's
/// combat word is 0, else -1. Another not stealthed (+0x7F0 clear; a stealthed one 0): a corpse 8 where it has a
/// lootable bag, else 0; a hostile 4; one with a conversation 3 (not in combat); else 0. An item 7. A placeable 8 when
/// it is active and either action it offers is not 0.
pub fn get_primary_action_kind(world: &World, host: &dyn ActionHost, object: u32) -> i32 {
    kind(world, host, object, Which::Primary)
}

/// `GetSecondaryActionKind` (0x0070CC50, ID 16226): the kind Shift's click carries out.
///
/// A creature: the controlled one 0; a member of the party -1; then straight to slot 0x1D0 (0x0070CCC3..0x0070CCEE,
/// where the primary tests +0x7F0 first), so a stealthed one is read as any other; a corpse 8 where its body bag link
/// (+0x790) is not -1 (lootable or not, there still or not), else 0; then as the primary. A placeable: active and with
/// an Action1 not 0 gives 8, or 4 (an attack) when that action is 4, Destroy.
pub(crate) fn get_secondary_action_kind(world: &World, host: &dyn ActionHost, object: u32) -> i32 {
    kind(world, host, object, Which::Secondary)
}

/// `placeable_interactions`, the table (100) `GameModeExplore::GetObjectCursorName` reads a placeable's cursor from
fn kind(world: &World, host: &dyn ActionHost, object: u32, which: Which) -> i32 {
    let Some(o) = world.get(object) else {
        return KIND_NONE;
    };
    match o.kind {
        ObjectType::Creature => creature_kind(world, host, object, which),
        ObjectType::Item => KIND_ITEM,
        ObjectType::Placeable if world.standing(object).is_some_and(interactive) => {
            let action = |n| crate::world::objects::placeable::placeable_action(world, host.data(), object, n);
            match which {
                Which::Primary if action(0) != 0 || action(1) != 0 => KIND_USE,
                Which::Secondary => match action(1) {
                    0 => KIND_NONE,
                    // Destroy: the secondary click on a destructible placeable attacks it.
                    4 => KIND_ATTACK,
                    _ => KIND_USE,
                },
                Which::Primary => KIND_NONE,
            }
        }
        _ => KIND_NONE,
    }
}

fn creature_kind(world: &World, host: &dyn ActionHost, creature: u32, which: Which) -> i32 {
    let controlled = crate::game::party::selection::controlled(world.party_state());
    if creature == controlled {
        return KIND_NONE;
    }
    if in_party(world, creature) {
        return match which {
            Which::Secondary => KIND_INVALID,
            // A member talks only while the controlled creature's combat word is 0: the click swaps control to it.
            Which::Primary => match world.creature(controlled) {
                Some(c) if c.combat.state().is_out() => KIND_TALK,
                _ => KIND_INVALID,
            },
        };
    }
    // The primary kind asks the rest only of a creature whose stealth flag (+0x7F0, `Concealment::stealth_mode`) is
    // clear: a stealthed creature can't be attacked, talked to or looted by a click (`0070cb79 CMP dword ptr
    // [ESI+0x7f0],0x0 / JNZ 0x0070cc30`, the answer 0). The secondary has no such test (0x0070CC50 reads +0x1D0, +0x790
    // and +0x4E8 alone).
    if which == Which::Primary
        && world
            .creature(creature)
            .is_some_and(|c| c.concealment.stealth_mode != 0)
    {
        return KIND_NONE;
    }
    if world.creature_dead(creature) {
        let bag = match which {
            Which::Primary => lootable_bag(world, host, creature).is_some(),
            // `0070ccf5 MOV EAX,[ESI+0x790] / SUB EAX,-0x1 / NEG / SBB / AND EAX,0x8`: the link as it stands, not -1,
            // whether or not that bag is still there.
            Which::Secondary => crate::game::combat::body_bag::get_creature_body_bag(world, creature) != OBJECT_INVALID,
        };
        return if bag { KIND_USE } else { KIND_NONE };
    }
    // `0070cbab LEA ECX,[ESI+0x4e8] / CALL 0x00838210 / TEST AL,AL / JZ 0x0070cbc3`: the cached IsHostile byte.
    if is_hostile(world, creature) {
        KIND_ATTACK
    } else if host.has_conversation(creature) && world.game_mode_controller().mode() != GameMode::Combat {
        KIND_TALK
    } else {
        KIND_NONE
    }
}

/// `PerformActionOnTarget` (0x00712830, ID 16313): `kind` carried out on `target` by the selected members whose effects
/// A creature's cached IsHostile byte (+0x4E8, [`Hostility::is_hostile`](crate::world::creature::records::Hostility)):
/// hostility to the party's group as `OnGroupChanged` (0x006B8250) and the group-hostility refresh write it, which the
/// kinds (`0070cbab LEA ECX,[ESI+0x4e8] / CALL 0x00838210 / TEST AL,AL / JZ 0x0070cbc3`) and the hostile target
/// (`0070f375 LEA ECX,[EAX+0x4e8]`) read.
pub fn is_hostile(world: &World, creature: u32) -> bool {
    world.creature(creature).is_some_and(|c| c.hostility.is_hostile)
}

/// `GameModeExplore::GetHostileTargetOfCreature` (0x0070F2F0, ID 16281): the hostile creature `creature` is going for,
/// none for a dead one. Its queued commands are looked through newest first, then the command under way: the first
/// ATTACK (1) or USE_ABILITY (25) whose object 0 is a creature flagged hostile (+0x4E8, [`is_hostile`]) is the answer.
pub(crate) fn hostile_target_of_creature(world: &World, creature: u32) -> Option<u32> {
    if world.creature_dead(creature) {
        return None;
    }
    let o = world.orders(creature)?;
    let hostile_object = |c: &CommandData| {
        if !matches!(c.kind, ATTACK | USE_ABILITY) {
            return None;
        }
        let id = c.objects.first().copied()?;
        (is_creature(world, id) && is_hostile(world, id)).then_some(id)
    };
    o.commands
        .iter()
        .rev()
        .find_map(hostile_object)
        .or_else(|| o.current.as_ref().and_then(hostile_object))
}
