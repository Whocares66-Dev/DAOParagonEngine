use super::MAX_AI_LEVEL;
use crate::world::World;

/// The AI level any object holds (`CCObject` +0x2B0): what `UpdateAILevel` last stored, or what a script pinned; -1 as
/// `CCObject::CCObject` (0x00699670) makes it (0x00699B0A), which a creature keeps until `UpdateAILevel` stores one; a
/// placeable, a trigger and an area of effect hold 0 from their making (`AIMaster::SetAILevel(this, 0)` in
/// `CCPlaceable::InitFields` at 0x0074EF7A, `CCTrigger::CCTrigger` at 0x0079B20B,
/// `CCAreaOfEffectObject::CCAreaOfEffectObject` at 0x007E6085) until a script sets another or it is cleared; any other
/// object -1. An object not in the world: -1.
pub fn ai_level(world: &World, o: u32) -> i32 {
    world.activity(o).map_or(-1, |c| c.ai_level.level)
}

/// Whether the engine updates a creature at all: not at level -1 (no commands, no perception;
/// PARTY.md:525).
pub fn updated(world: &World, o: u32) -> bool {
    ai_level(world, o) >= 0
}

/// `AIMaster::SetAILevel` (0x0064B400): a level above 4, -1 included (an unsigned compare, 0x0064B40C), changes
/// nothing. Else the object is cleared from the level it holds ([`clear_ai_level`], the CALL at 0x0064B420, made
/// whenever +0x2B0 is not -1) and `LevelList::AddUnique` (0x0064B2B0) appends it to the new level's (`push_back`),
/// +0x2B0 then holding it. There is no test of the level already held: set again, the object goes to the end of its
/// list. So a turn that changes another object's level moves it in the pass under way: taken from a list the pass has
/// yet to walk, or put at the end of one. The guards against the level held and the pin are `ForScript_SetAILevel`'s
/// ([`super::for_script_set_ai_level`]).
pub(crate) fn store_ai_level(world: &mut World, o: u32, level: i32) {
    if !(0..=MAX_AI_LEVEL).contains(&level) {
        return;
    }
    clear_ai_level(world, o); // CALL 0x0064B420
    if world.get(o).is_none() {
        return;
    }
    world.slice_mut().move_level(o, -1, level);
    ccobject_set_ai_level(world, o, level); // slot 0x150, CALL EAX at 0x0064B467
}

/// `CCObject::SetAILevel` (0x00699FC0, vtable slot 0x150, which every object class inherits): the level stored in
/// +0x2B0 as given, whatever its value, with no list touched and no lock read. `AIMaster::SetAILevel`
/// ([`store_ai_level`]) and `ClearAILevel` ([`clear_ai_level`]) store through it after moving the lists; the instance
/// read (`CCObject::ReadFields`, CALL at 0x0069B18B) calls it alone.
///
/// After that lone call the object is in no list for the level it now holds (nor off the one it was in), until
/// `AIMaster::SetAILevel` or `ClearAILevel` next moves it: nothing in the frame lists an object
/// ([`crate::ai::ai_slice::begin_frame`]).
pub(crate) fn ccobject_set_ai_level(world: &mut World, o: u32, level: i32) {
    if let Some(c) = world.activity_mut(o) {
        c.ai_level.level = level; // MOV [ECX + 0x2B0], EAX at 0x00699FC4
    }
}

/// `AIMaster::ClearAILevel` (0x0064B240): an object at a level of 0..=4 (`CMP ESI, 4; JA` at 0x0064B24D) is erased from
/// that level's list (`LevelList::Remove` 0x0064B210, the rest keeping their order and the list's cursor +0x10 where it
/// is) and stores -1 (slot 0x150 with -1, 0x0064B277); any other held level changes nothing.
pub(crate) fn clear_ai_level(world: &mut World, o: u32) {
    let held = ai_level(world, o); // +0x2B0, read at 0x0064B247
    if !(0..=MAX_AI_LEVEL).contains(&held) {
        return;
    }
    world.slice_mut().move_level(o, held, -1);
    ccobject_set_ai_level(world, o, -1); // slot 0x150, 0x0064B277
}
