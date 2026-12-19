//! A saved object applied to the world: a creature, a placeable, a store, with their variables, effects and items.

mod creature;
mod placeable;
mod record;
mod store;
#[cfg(test)]
mod tests;

pub(super) use crate::saved_effects::effect as effect_of;
pub(super) use creature::read_creature;
pub use creature::{CreatureLoad, apply_creature};
pub use placeable::apply_placeable;
#[cfg(test)]
pub(super) use record::item_of;
pub(crate) use record::set_vars;
pub(super) use record::{apply_effects, apply_script_state, item_of_in, load_inventory, turn_of};
pub use store::apply_store;

use crate::save::savegame::SavedObject;
#[cfg(test)]
pub(crate) use creature::restore_quickbars;
use paragon_core::scripting::commands::Functions;
use paragon_formats::save::SavedPlaceable;
use record::restore_item;

/// A placeable's record of Paragon's own model as the PLC1 struct it stands for, by label: what the model
/// (paragon-data's read of a `.das` save). A field the record keeps as absent (none) is
/// absent here, as a struct without it.
pub struct PlaceableRecord<'a>(pub &'a SavedPlaceable);

/// A placeable's lists as its record keeps them, each loaded where its class's load reads it.
pub struct PlaceableLists<'a>(pub &'a SavedPlaceable);

/// A saved creature or placeable restored onto an object just made for it.
pub fn apply_saved(f: &mut Functions<'_>, id: u32, saved: &SavedObject, raw: Option<&crate::fields::SavedFile>) {
    match saved {
        SavedObject::Creature(c) => apply_creature(f, id, c),
        SavedObject::Placeable(p) => apply_placeable(f, id, p, raw),
        SavedObject::Trigger(t) => {
            if let Some(active) = t.active
                && let Some(a) = f.game.world.activity_mut(id)
            {
                a.active = active;
            }
            // The trap's saved difficulties (16105, 16106) are not read back: `CCTriggerTrap::LoadFromStruct`
            // (0x0079A9B0) reads only the base trigger's struct (0x0079A7E0).
            if let Some(trigger) = f.game.world.trigger_mut(id)
                && (t.trigger_type == Some(2) || t.kind == "TRTP")
                && !matches!(
                    trigger.class,
                    paragon_core::world::objects::trigger::TriggerClass::Trap(_)
                )
            {
                trigger.class = paragon_core::world::objects::trigger::TriggerClass::made(2);
            }
            // Its event script, where the save kept one: the common read `CCObject::LoadFromStruct` 0x00698ED0
            // reads 16221 (0x3f5d) and sets it over the template's only past 0x00699177 `CMP dword ptr [ESP +
            // 0x48],0x0; JZ 0x006991b0` (an empty one is left) and 0x0069919B `JZ 0x006991b0` (one equal to the
            // script it has, +0x26C, is left).
            apply_script_state(f.game.world, id, &t.vars, t.event_script.as_deref().unwrap_or(""));
            if f.game.world.save_marks().loaded_from_save() {
                crate::save::savecommand::restore_commands(
                    f.game.world,
                    id,
                    t.current_command.as_ref(),
                    &t.commands,
                    t.current_subactions.as_deref(),
                );
            }
        }
        SavedObject::Waypoint(w) => {
            if let Some(active) = w.active
                && let Some(a) = f.game.world.activity_mut(id)
            {
                a.active = active;
            }
            crate::save::map_notes::set_saved_map_note(f.game.world.waypoint_mut(id), w.map_note.as_ref());
        }
        SavedObject::Store(s) => {
            let template = f.game.tables.store_template(s.template.as_deref().unwrap_or(""));
            apply_store(f, id, template.as_ref(), s);
        }
    }
}
