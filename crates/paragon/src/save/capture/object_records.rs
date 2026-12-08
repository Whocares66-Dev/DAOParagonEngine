//! An object's record for a save: a creature's, a placeable's, a store's, with their effects, items and stats.

#[cfg(test)]
mod creature_tests;
mod creatures;
#[cfg(test)]
mod item_tests;
mod items;
mod looping;
#[cfg(test)]
mod placeable_tests;
mod placeables;
#[cfg(test)]
mod record_tests;

pub(super) use creatures::creature_of;
pub(crate) use creatures::quickslots_of;
pub(super) use items::{items_of, partition_items_of, store_of};
pub(crate) use looping::LoopingNow;
pub(super) use placeables::placeable_of;

use paragon_assets::save::{Save, SavedEffect, SavedItem, SavedQuest, Var, VarValue};
use paragon_core::world::World;
use paragon_core::world::state::death_effect::Deaths;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::script_variables::{Locals, SavedVar};

/// The corpse decay's total time to keep (field 16499, `Decays::saved_total`): kept where the save it came from had
/// one.
pub(super) fn decay_total(world: &World, base: Option<&Save>) -> Option<i32> {
    let had = base.is_some_and(|b| b.campaign.creature_time_before_decay.is_some());
    world.ecs().resource::<Deaths>().decay.saved_total(had)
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
    paragon_data::saved_effects::saved_effects(effects)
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
        updated: w.updated,
        area: (!e.area.is_empty()).then(|| e.area.clone()),
        offer_id: w.offer_id.filter(|s| !s.is_empty()).map(str::to_owned),
    }
}

pub(super) fn inventory_items_of(world: &World, id: u32) -> Vec<SavedItem> {
    items_of(world, world.holdings(id).map_or(&[][..], |h| &h.inventory[..]))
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
