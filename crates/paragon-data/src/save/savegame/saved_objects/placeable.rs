//! Placeable records adapted to core's struct and list loaders.

use super::{PlaceableLists, PlaceableRecord, apply_effects, apply_script_state, restore_item};
use paragon_assets::save::SavedPlaceable;
use paragon_core::game::items::saved::Holding;
use paragon_core::scripting::commands::Functions;

/// A placeable's saved struct over the object its template and its instance made: its class's load
/// (`CCPlaceable::LoadFromStruct` 0x0074FE30, core's `placeable::saved::load_from_struct`) over the struct the record
/// was read from where it was read from an original's file, else over the record by label ([`PlaceableRecord`]:
/// Paragon's own saves and the areas left in this game); its lists (effects, variables, commands, items) from the
/// record, at their places ([`PlaceableLists`]).
pub fn apply_placeable(f: &mut Functions<'_>, id: u32, p: &SavedPlaceable) {
    use paragon_core::world::objects::placeable::saved::load_from_struct;
    let queued = f.game.world.queue_len();
    let mut lists = PlaceableLists(p);
    let loaded = p.fields.as_ref().and_then(|saved| {
        crate::fields::with_saved_struct(saved, |fields| {
            load_from_struct(&mut f.game, id, fields, &mut lists);
        })
    });
    if loaded.is_none() {
        load_from_struct(&mut f.game, id, &PlaceableRecord(p), &mut lists);
    }
    f.game.world.truncate_queue(queued);
}

impl paragon_core::world::state::record::Source for PlaceableRecord<'_> {
    fn get(
        &self,
        label: paragon_core::world::state::record::Label,
        width: paragon_core::world::state::record::Width,
    ) -> Option<paragon_core::world::state::record::Value> {
        use paragon_core::save::labels as l;
        use paragon_core::world::state::object::TlkString;
        use paragon_core::world::state::record::{Label, Value};
        let p = self.0;
        let Label::Number(label) = label else { return None };
        let int = match label {
            l::POSITION => return Some(Value::Floats(p.position.to_vec())),
            l::ORIENTATION => return Some(Value::Floats(p.orientation.to_vec())),
            l::TEMPLATE_RES_REF => return Some(Value::Text(p.template.clone())),
            l::OBJECT_TAG => return Some(Value::Text(p.tag.clone())),
            l::OBJECT_EVENT_SCRIPT => return Some(Value::Text(p.event_script.clone())),
            l::OBJECT_INTERACTION_RADIUS => return p.interaction_radius.map(Value::Float),
            l::OBJECT_NAME => {
                if p.name_strref.is_none() && p.name_text.is_none() {
                    return None;
                }
                return Some(Value::Tlk(TlkString {
                    strref: p.name_strref.map(|s| s as i32),
                    text: p.name_text.clone(),
                }));
            }
            l::OBJECT_ID => Some(p.id as i32),
            l::AREA_PLACEABLE_STATE => Some(p.state.max(0)),
            l::AREA_PLACEABLE_USEABLE => Some(i32::from(p.useable)),
            l::OBJECT_ACTIVE => Some(i32::from(p.active)),
            l::OBJECT_IMMORTAL => Some(i32::from(p.immortal)),
            l::OBJECT_PLOT => Some(i32::from(p.plot)),
            l::OBJECT_HEALTH => Some(p.health as i32),
            l::OBJECT_MAX_HEALTH => Some(p.max_health as i32),
            l::OBJECT_TREASURE_GROUP => Some(p.treasure_group),
            l::OBJECT_RANK => Some(p.rank),
            l::TEAM_ID => Some(p.team),
            l::OBJECT_PICK_LOCK => Some(p.pick_lock),
            l::OBJECT_TRAP_DETECTED => Some(i32::from(p.trap_detected)),
            l::OBJECT_DC_DETECT_CHECK => p.detect_check,
            l::OBJECT_DC_DISARM_CHECK => p.disarm_check,
            l::IS_BODYBAG => Some(i32::from(p.body_bag)),
            l::LOOTABLE_OBJECT_ID => p.lootable_object.map(|o| o as i32),
            l::OBJECT_LOOTABLE_CREATURE_APPEARANCE_TYPE => p.lootable_appearance.map(i32::from),
            l::IS_PLOT_GIVER => Some(i32::from(p.plot_giver)),
            _ => None,
        };
        int.map(|v| Value::Int(width.narrow(i64::from(v))))
    }
}

impl paragon_core::world::state::object::saved::LoadLists for PlaceableLists<'_> {
    fn effects(&mut self, game: &mut paragon_core::game::Game<'_>, id: u32) {
        apply_effects(game.world, id, &self.0.effects, false);
    }

    fn variables(&mut self, game: &mut paragon_core::game::Game<'_>, id: u32) {
        apply_script_state(game.world, id, &self.0.vars, "");
    }

    fn commands(&mut self, game: &mut paragon_core::game::Game<'_>, id: u32) {
        let p = self.0;
        crate::save::savecommand::restore_commands(
            game.world,
            id,
            p.current_command.as_ref(),
            &p.commands,
            p.current_subactions.as_deref(),
        );
    }

    /// MaxItems (16226) read before the list with the current limit as its default and set whatever it reads, 0 and
    /// below (unlimited) included (`ListItemLocation::LoadItemList` 0x007CA990, slot 0x54 at 0x007CA9C6, no test before
    /// it); then each item, whose add tells the placeable (`ItemLocation::Add` 0x00762240, the owner told at
    /// 0x00762589), whose `OnItemAdded` (0x0074BE00) makes it interactive: the marker its class shows is given.
    fn items(&mut self, game: &mut paragon_core::game::Game<'_>, id: u32) {
        if let Some(slots) = self.0.max_items {
            game.world.set_max_slots(id, slots); // CALL 0x007CA9C6
        }
        for item in &self.0.items {
            restore_item(game, id, item, Holding::Pack);
            paragon_core::game::effects::shimmer::set_object_interactive(game, id, true);
        }
    }
}
