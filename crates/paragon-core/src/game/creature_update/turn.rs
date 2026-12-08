use crate::game::combat::CreatureData;
use crate::world::World;
use crate::world::state::activity::Activity;
use crate::world::state::object::{Object, ObjectType};
use bevy_ecs::world::EntityRef;

/// Whether `CCCreature::Update` runs for the creature at all: a creature in an AI level list (level 0 to 4), active,
/// and not held by a conversation or a cut (`World::update_held`).
pub(crate) fn updates(world: &World, id: u32) -> bool {
    if world.update_skipped(id) {
        return false;
    }
    let Some(entity) = world.entity_of(id) else {
        return false;
    };
    let Ok(entity_ref) = world.ecs().get_entity(entity) else {
        return false;
    };
    entity_ref
        .get::<Object>()
        .is_some_and(|o| o.kind == ObjectType::Creature)
        && eligible(entity_ref, true)
}

/// Whether an object's update runs at all this frame: a creature's as [`updates`] says; a placeable's, a trigger's, an
/// item's or an area of effect's (`CCPlaceable::Update` 0x0074DA40, `CCTrigger::Update` 0x00798DB0, `CCItem::Update`
/// 0x00752B40, `CCAreaOfEffectObject::Update` 0x007E4AF0) when it is active (`World_Update` 0x0064B010 skips +0x2C5
/// clear) and the pass has taken it (or none is made).
pub(crate) fn object_updates(world: &World, id: u32) -> bool {
    if world.update_skipped(id) {
        return false;
    }
    let Some(entity) = world.entity_of(id) else {
        return false;
    };
    let Ok(entity_ref) = world.ecs().get_entity(entity) else {
        return false;
    };
    entity_ref
        .get::<Object>()
        .is_some_and(|o| eligible(entity_ref, o.kind == ObjectType::Creature))
}

fn eligible(entity_ref: EntityRef<'_>, creature: bool) -> bool {
    entity_ref
        .get::<Activity>()
        .is_some_and(|a| a.active && (!creature || a.ai_level.level >= 0))
}

/// The creature's byte +0xC95 (`CCCreature::GetPartyFlag`, `InPartyByte` 0x0069F140): set in the statue block of its
/// update (0x006BE7BF-0x006BE7E8) to its in-party attribute (+0x4F8, `CCParty::IsInParty`) or
/// `CCParty::IsNonPartyFollower` (0x00631870), and kept between: a statue, a non-combatant or a creature whose update
/// has not run keeps the last. Its readers are the push aside (`CanBePushedAside` 0x006A8D10), a UseAbility's end
/// (0x00746BA0) and the property visual's stealth test (`CCItem::ApplyPropertyVfx` 0x00758FD0), among others.
pub fn party_byte(world: &World, id: u32) -> bool {
    world.creature(id).is_some_and(|o| o.timers.party_byte)
}

/// The head of the statue block for one creature, at its turn (`CCCreature::Update` 0x006BE4B0), which its
/// `crate::world_update::Turn` runs: the party byte refreshed ([`party_byte`]). 0x006BE7BC (the in-party attribute)
/// `JNZ` or 0x006BE7D4 `CALL CCParty::IsNonPartyFollower` set 0x006BE7E8 `MOV byte [ESI+0xC95], AL`.
pub(crate) fn refresh_party_byte(world: &mut World, id: u32) {
    let Some(entity) = world.entity_of(id) else {
        return;
    };
    let on = crate::game::party::membership::in_party(world, id)
        || crate::game::party::membership::is_non_party_follower(world, id);
    if world
        .ecs()
        .get::<CreatureData>(entity)
        .is_some_and(|o| o.timers.party_byte != on)
        && let Some(mut o) = world.ecs_mut().get_mut::<CreatureData>(entity)
    {
        o.timers.party_byte = on;
    }
}
