use super::{AI_CONTROLLED, AI_MEMBER, for_script_set_ai_level};
use crate::game::combat::CreatureData;
use crate::game::party::membership::in_party;
use crate::game::party::selection::controlled;
use crate::world::World;
use crate::world::properties::health_from_properties;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::object_table::Objects;
use bevy_ecs::world::EntityRef;

/// What the band adds to the chooser's base (0x007C49B0, \[C\]): band 0 +2, band 2 +1, the others 0.
fn band_bonus(band: Option<i32>) -> i32 {
    match band {
        Some(0) => 2,
        Some(2) => 1,
        _ => 0,
    }
}

/// 0x007C49B0(creature, base): a dead creature gets `base - 1` with no band read; any other the base and the band's
/// bonus; clamped to 0..4.
fn banded(object: EntityRef<'_>, kind: ObjectType, creature: Option<&CreatureData>, base: i32) -> i32 {
    if kind == ObjectType::Creature && health_from_properties(object.get()) <= 0 {
        return (base - 1).clamp(0, 4);
    }
    let band = creature.and_then(|c| c.model_levels.level);
    (base + band_bonus(band)).clamp(0, 4)
}

fn ai_object(world: &World, id: u32) -> Option<(EntityRef<'_>, ObjectType)> {
    let entity = world.ecs().get_entity(world.entity_of(id)?).ok()?;
    let kind = entity.get::<Object>()?.kind;
    Some((entity, kind))
}

/// The level `UpdateAILevel` (0x006A53E0, DAOLib dev/PARTY.md:519, lib-agent-2's note of 2026-10-23) chooses, its tests
/// in this order [C 0x006A53EB..0x006A5481]: the controlled creature 4; a creature in combat 0x007C49B0(self, 2), 2..4
/// (before the party and area tests: a member or a creature of another area in combat is not 3 or -1); an active
/// party member 3; a creature in the controlled creature's area 0x007C49B0(self, 1), 1..3; else -1 (in no list: never
/// updated). With nobody controlled the area test fails.
pub fn chosen_ai_level(world: &World, o: u32) -> i32 {
    let Some((object, kind)) = ai_object(world, o) else {
        return -1;
    };
    choose(world, o, object, kind)
}

fn choose(world: &World, o: u32, object: EntityRef<'_>, kind: ObjectType) -> i32 {
    let Some(c_place) = object.get::<Place>() else {
        return -1;
    };
    let controlled_id = controlled(world.party_state());
    if o == controlled_id {
        return AI_CONTROLLED;
    }
    let creature = object.get::<CreatureData>();
    if creature.is_some_and(|cd| !cd.combat.state().is_out()) {
        return banded(object, kind, creature, 2);
    }
    if in_party(world, o) {
        return AI_MEMBER;
    }
    if world
        .place(controlled_id)
        .is_some_and(|there| there.area == c_place.area)
    {
        return banded(object, kind, creature, 1);
    }
    -1
}

/// `UpdateAILevel` run (CCCreature slot 85) for a creature, from where the engine runs it: SetLocation (0x00696F90:
/// `World::after_set_location`), SetCombatState (0x006AE0A0), a change of control (0x0069D540) and the party code
/// (0x006378F8), a band change (0x0069F180) [I: the callers are not exhaustive]. The chosen level goes through
/// `ForScript_SetAILevel` (CALL 0x006A5481), which keeps a script's pin, the level held and a -1's clear
/// ([`for_script_set_ai_level`]). Not a creature: nothing.
pub fn update_ai_level(world: &mut World, o: u32) {
    let Some((object, ObjectType::Creature)) = ai_object(world, o) else {
        return;
    };
    let level = choose(world, o, object, ObjectType::Creature);
    for_script_set_ai_level(world, o, level); // CALL 0x006A5481
}

/// `CCArea::SetCurrent(area, current)` (0x006880E0), the new area's with `true` and the old one's with `false`, for the
/// part the script world holds: each object of the area is asked through slot 0xA4 (`CCObject::RequestAILevelUpdate`
/// 0x00695170, which runs slot 0x154, `UpdateAILevel`), in the list's order, whichever the flag is, slot 0xA4 taking
/// and dropping it (the loop at 0x006880E0 over +0x694). Its other effects are the host's, which shows the area the
/// controlled creature is in. On activation only, the audio host applies the shown area's presets through
/// [`crate::audio::reverb_regions::AreaReverb::make_current`]. The explored map, portraits and minimap are also host-side.
/// the party's byte +0x4AB it clears (0x006880E0) is written there and in the party's constructor and read nowhere (the
/// stored decompiles name no reader). Called by `CCPlayer::SetControlled` (0x0069D540), by `CCArea::RemoveObject`
/// (0x0068B050) as the controlled creature leaves the area, and by `CCArea::AddObject` (0x0068BF90, at 0x0068C0CE) as
/// it is added to one.
pub(crate) fn set_current(world: &mut World, area: u32) {
    for o in world.objects_by_x(area) {
        request_ai_level_update(world, o); // slot 0xA4
    }
}

/// `CCObject::RequestAILevelUpdate` (0x00695170, slot 0xA4, its argument dropped): the object's own `UpdateAILevel`,
/// slot 0x154 (`CALL EDX` at 0x00695178): a creature's `CCCreature::UpdateAILevel` 0x006A53E0 ([`update_ai_level`]), a
/// placeable's `CCPlaceable::UpdateAILevel` 0x0074D840 ([`crate::world::objects::placeables::update_ai_level`]); any
/// other class's slot is `Stub::NoOp` (0x005BDCF0), so nothing.
pub(crate) fn request_ai_level_update(world: &mut World, o: u32) {
    let Some((object, kind)) = ai_object(world, o) else {
        return;
    };
    match kind {
        ObjectType::Creature => {
            let level = choose(world, o, object, kind);
            for_script_set_ai_level(world, o, level);
        }
        ObjectType::Placeable => crate::world::objects::placeables::update_ai_level(world, o),
        _ => {}
    }
}

/// `UpdateAILevel` for every creature: an area load or a change of the controlled creature's area (the exe's show/hide
/// pass 0x006AA890 and the full band pass of an area load, which run it).
pub fn update_all_ai_levels(world: &mut World) {
    let ecs = world.ecs();
    // Level changes append to the AI lists. The object index supplies the order for the snapshot.
    let levels: Vec<_> = ecs
        .resource::<Objects>()
        .iter()
        .filter_map(|(id, entity)| {
            let object = ecs.get_entity(entity).ok()?;
            let kind = object.get::<Object>()?.kind;
            (kind == ObjectType::Creature).then(|| (id, choose(world, id, object, kind)))
        })
        .collect();
    for (id, level) in levels {
        for_script_set_ai_level(world, id, level);
    }
}
