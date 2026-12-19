//! Placeable records, including container, lock, and trap state.

use super::{
    effects_of, inventory_items_of, is_active, object_pose, saved_event_script, script_variable_table_write_to_save,
};
use crate::save::savecommand::Live;
use paragon_core::world::World;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::place::Place;
use paragon_formats::save::{SavedPlaceable, Source};

#[cfg(test)]
pub(in crate::save::capture) fn placeable_of(
    world: &World,
    id: u32,
    o: &Object,
    place: &Place,
    live: Live<'_>,
) -> SavedPlaceable {
    placeable_of_with_commands(world, id, o, place, live, true)
}

pub(in crate::save::capture) fn placeable_of_with_commands(
    world: &World,
    id: u32,
    o: &Object,
    place: &Place,
    live: Live<'_>,
    save_commands: bool,
) -> SavedPlaceable {
    // The model for `.das` writing, from the placeable's records (the constructor's where
    // none is held): a `.das`'s struct is then written over by the placeable's class (paragon-data's
    // `write_placeables`).
    let default_placeable = Default::default();
    let placeable = world.placeable(id);
    let h = placeable.unwrap_or(&default_placeable);
    let default_standing = Default::default();
    let standing = world.standing(id).unwrap_or(&default_standing);
    let (position, orientation) = object_pose(world, id, o, place);
    let state = world.script_state(id);
    let (commands, current_command, current_subactions) = if save_commands {
        crate::save::savecommand::commands_of(world, id, live)
    } else {
        (Vec::new(), None, None)
    };
    SavedPlaceable {
        plot_giver: Some(standing.map_marker.plot_giver),
        id: Some(id),
        template: Some(o.resref.clone()),
        tag: Some(o.tag.clone()),
        position: Some(position),
        orientation: Some(orientation),
        state: Some(paragon_core::world::objects::placeable::state_of(placeable)),
        useable: Some(paragon_core::world::interact::interactive(standing)),
        active: Some(is_active(world, id)),
        immortal: Some(standing.protection.immortal != 0),
        plot: Some(standing.protection.plot),
        health: Some(h.durability.health),
        max_health: Some(h.durability.max_health),
        event_script: Some(saved_event_script(state)),
        items: inventory_items_of(world, id),
        max_items: Some(world.max_slots(id)), // CALL 0x007CA82B
        treasure_group: Some(h.container.treasure_category),
        rank: Some(h.container.treasure_rank),
        team: Some(standing.allegiance.team),
        pick_lock: Some(h.lock.pick_lock),
        // SavegameObjectTrapDetected (16259), the byte at +0x5EC (DAOLib dev/SAVE_WRITER.md): kept as a flag, the
        // script's value (SetTrapDetected's, an int stored whole at +0x5EC, 0x0074FBD0) being any nonzero; the writer
        // keeps its low byte (0x0074D7D8 `MOV AL, byte ptr [EDI + 0x5ec]`), which scripts' 0 and 1 fill alike.
        trap_detected: Some(h.trap_detected() as u8 != 0),
        // SavegameObjectDCDetectCheck / DCDisarmCheck (16260, 16261: +0x644, +0x648; DAOLib dev/SAVE_WRITER.md),
        // written wherever the struct's template has them (`CCPlaceable::SaveToStruct` 0x0074D600: `HasField`
        // 0x004D9F90 at 0x0074D7FA and 0x0074D81D), whatever value the placeable holds: 0 for one no template or save
        // gave a trap.
        detect_check: Some(h.trap.checks.detection),
        disarm_check: Some(h.trap.checks.disarm),
        // Its name (16255, `CCObject::SaveToStruct` 0x00697EE0 writes both strref and inline text).
        name_strref: o.name.strref.map(|s| s as u32),
        name_text: o.name.text.as_ref().filter(|t| !t.is_empty()).cloned(),
        // IsBodyBag (0x40D9) is the flag `SetIsBodyBag` stores (+0x600, `!= 0`, 0x0074D600), whatever the link;
        // LootableObjectId (0x40DA, +0x664) is the corpse the bag holds the loot of, -1 with none.
        body_bag: Some(h.container.is_body_bag != 0),
        lootable_object: h.container.lootable_object,
        lootable_appearance: Some(h.container.body_bag_appearance)
            .filter(|&a| a != 0)
            .and_then(|a| u16::try_from(a).ok()),
        // The object's +0x3CC, written wherever the struct has the field (`HasField` tested at 0x0074D7B3, SetFloat
        // 0x3F86 at 0x0074D7C3).
        interaction_radius: Some(place.interaction_radius),
        effects: world.effects(id).map_or_default(effects_of),
        vars: state.map_or_default(|s| script_variable_table_write_to_save(&s.locals)), // CALL 0x006980E8
        commands,
        current_command,
        current_subactions,
        source: Source::default(),
    }
}
