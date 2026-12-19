//! An object's record for a save: a creature's, a placeable's, a store's, with their effects, items and stats.

#[cfg(test)]
mod creature_tests;
mod creatures;
#[cfg(test)]
mod item_tests;
mod items;
#[cfg(test)]
mod placeable_tests;
mod placeables;
#[cfg(test)]
mod record_tests;

pub(crate) use creatures::quickslots_of;
pub(super) use creatures::{creature_of, creature_of_with_commands};
pub(super) use items::{items_of, partition_items_of, store_of};
#[cfg(test)]
pub(super) use placeables::placeable_of;
pub(super) use placeables::placeable_of_with_commands;

use paragon_core::world::World;
use paragon_core::world::state::death_effect::Deaths;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::script_variables::{Locals, SavedVar, ScriptState};
use paragon_formats::save::{SavedEffect, SavedItem, SavedQuest, Var, VarValue};

/// The corpse decay's total time (field 16499, `Decays::saved_total`), which every save writes.
pub(super) fn decay_total(world: &World) -> i32 {
    world.ecs().resource::<Deaths>().decay.saved_total()
}

/// An object's variables as `ScriptVariableTable::WriteToSave` (0x00705A70) writes them (`Locals::write_to_save`).
/// Called as the exe does: `CCObject::SaveToStruct` for an object (0x006980E8), `CCArea::WriteToSave` for an area
/// (0x00683D6A), `CCModule::WriteToSave` for the module (0x005FEF26).
pub(super) fn script_variable_table_write_to_save(l: &Locals) -> Vec<Var> {
    l.write_to_save()
        .into_iter()
        .map(|(name, value)| Var {
            name,
            value: match value {
                SavedVar::Int(i) => VarValue::Int(i),
                SavedVar::Float(f) => VarValue::Float(f),
                SavedVar::Text(t) => VarValue::Text(t),
                SavedVar::Object(o) => VarValue::Object(o),
                SavedVar::Resource(r) => VarValue::Resource(r),
            },
        })
        .collect()
}

pub(in crate::save) fn effects_of(effects: &paragon_core::game::effects::EffectList) -> Vec<SavedEffect> {
    crate::saved_effects::saved_effects(effects)
}

/// A journal entry as `Journal::write_to_save` gives it (0x006ED770): Updated and the offer only where its list writes
/// them.
pub(super) fn quest_of(w: &paragon_core::world::plots::journal::JournalWritten<'_>) -> SavedQuest {
    let e = w.entry;
    SavedQuest {
        resref: e.resref.clone(),
        parent: e.parent.clone(),
        group: e.group.clone(),
        completed: e.completed,
        title: e.title,
        text: e.text,
        // Each string whole, the text of its own beside its id (`SetTlkString` of the entry's title and description).
        title_string: e.title_string.clone(),
        text_string: e.text_string.clone(),
        updated: w.updated.unwrap_or(false),
        area: (!e.area.is_empty()).then(|| e.area.clone()),
        offer_id: w.offer_id.filter(|s| !s.is_empty()).map(str::to_owned),
    }
}

pub(super) fn inventory_items_of(world: &World, id: u32) -> Vec<SavedItem> {
    items_of(world, world.holdings(id).map_or(&[][..], |h| &h.inventory[..]))
}

/// The save overlay treats None as "keep the old field". Write an empty name
/// when there is no override so a previous override cannot leak into this save.
pub(super) fn saved_event_script(state: Option<&ScriptState>) -> String {
    state
        .and_then(ScriptState::event_script_override)
        .cloned()
        .unwrap_or_default()
}

pub(super) fn is_active(world: &World, id: u32) -> bool {
    world.activity(id).is_some_and(|a| a.active)
}

pub(super) fn object_pose(world: &World, id: u32, o: &Object, place: &Place) -> ([f32; 3], [f32; 4]) {
    (
        place.position.to_array(),
        place.saved_rotation(o, world.placeable(id)).to_array(),
    )
}
