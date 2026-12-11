//! A saved object applied to the world: a creature, a placeable, a store, with their variables, effects and items.

mod creature;
mod placeable;
mod record;
mod store;
#[cfg(test)]
mod tests;

pub(super) use crate::saved_effects::effect as effect_of;
pub(crate) use creature::restore_quickbars;
pub use creature::{apply_creature, hero_turn};
pub use placeable::apply_placeable;
pub(crate) use record::set_vars;
pub(super) use record::{apply_effects, apply_script_state, item_of, turn_of};
pub use store::apply_store;

use crate::save::savegame::SavedObject;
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
            if let Some(a) = f.game.world.activity_mut(id) {
                a.active = t.active.unwrap_or(false);
            }
            if let Some(trigger) = f.game.world.trigger_mut(id) {
                if (t.trigger_type == Some(2) || t.kind == "TRTP")
                    && !matches!(
                        trigger.class,
                        paragon_core::world::objects::trigger::TriggerClass::Trap(_)
                    )
                {
                    trigger.class = paragon_core::world::objects::trigger::TriggerClass::made(2);
                }
                if let paragon_core::world::objects::trigger::TriggerClass::Trap(trap) = &mut trigger.class {
                    if let Some(detect) = t.detect_check {
                        trap.checks.detection = detect;
                    }
                    if let Some(disarm) = t.disarm_check {
                        trap.checks.disarm = disarm;
                    }
                }
            }
            // Its event script, where the save kept one: the common read `CCObject::LoadFromStruct` 0x00698ED0
            // reads 16221 (0x3f5d) and sets it over the template's only past 0x00699177 `CMP dword ptr [ESP +
            // 0x48],0x0; JZ 0x006991b0` (an empty one is left) and 0x0069919B `JZ 0x006991b0` (one equal to the
            // script it has, +0x26C, is left).
            apply_script_state(f.game.world, id, &t.vars, t.event_script.as_deref().unwrap_or(""));
            crate::save::savecommand::restore_commands(
                f.game.world,
                id,
                t.current_command.as_ref(),
                &t.commands,
                t.current_subactions.as_deref(),
            );
        }
        SavedObject::Waypoint(w) => {
            if let Some(a) = f.game.world.activity_mut(id) {
                a.active = w.active.unwrap_or(false);
            }
            crate::save::map_notes::set_saved_map_note(f.game.world.waypoint_mut(id), w.map_note.as_ref());
        }
        SavedObject::Store(s) => {
            let template = f.game.tables.store_template(s.template.as_deref().unwrap_or(""));
            apply_store(f, id, template.as_ref(), s);
        }
    }
}
