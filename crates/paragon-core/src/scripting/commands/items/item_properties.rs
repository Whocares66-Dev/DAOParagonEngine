//! The item property script commands' handlers (AddItemProperty, RemoveItemProperty, GetItemPropertyPower,
//! GetItemProperties), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::items::item_props;
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{INTS, OBJECT_INVALID, Value};
use crate::world::World;

/// Append distinct IDs directly to the script array, walking each item's paired properties and powers.
fn append_property_ids(world: &World, item: u32, sub_items: bool, ids: &mut Vec<Value>) {
    let Some(data) = world.item(item) else {
        return;
    };
    for &id in data.props.properties.iter().take(data.props.powers.len()) {
        let value = Value::Int(id);
        if !ids.contains(&value) {
            ids.push(value);
        }
    }
    if sub_items {
        for &rune in &data.runes {
            if rune != OBJECT_INVALID && rune != item {
                append_property_ids(world, rune, true, ids);
            }
        }
    }
}

impl Functions<'_> {
    /// AddItemProperty (`ScriptCommand::ADDITEMPROPERTY` 0x00665290): the item, the property and its power popped;
    /// on an item (`GetItemById`), with both above 0, the property is added (`CCItem::AddProperty`, and the wearer's
    /// `ForScript_AddItemProperty` where a creature wears it):
    /// [`add_item_property`](crate::game::items::item_props::add_item_property).
    pub(crate) fn add_item_property_command(&mut self, m: &mut Machine) -> Result<(), String> {
        let item = m.pop_object()?;
        let (id, power) = (m.pop_int()?, m.pop_int()?);
        item_props::add_item_property(&mut self.game, item, id, power);
        Ok(())
    }

    /// RemoveItemProperty (`ScriptCommand::REMOVEITEMPROPERTY` 0x00665370): the item and the property popped; on an
    /// item the property is removed (`CCItem::RemoveProperty`, and the wearer's `ForScript_RemoveItemProperty`):
    /// [`remove_item_property`](crate::game::items::item_props::remove_item_property).
    pub(crate) fn remove_item_property_command(&mut self, m: &mut Machine) -> Result<(), String> {
        let item = m.pop_object()?;
        let id = m.pop_int()?;
        item_props::remove_item_property(&mut self.game, item, id);
        Ok(())
    }

    /// GetItemPropertyPower (`ScriptCommand::GETITEMPROPERTYPOWER` 0x00665570): the item, the property and the
    /// sub-items flag popped; the property's power summed over the item (`CCItem::SumPropertyPower`), its runes too
    /// where the flag is not 0; 0 for no item.
    pub(crate) fn get_item_property_power(&self, m: &mut Machine) -> Result<(), String> {
        let item = m.pop_object()?;
        let id = m.pop_int()?;
        let sub_items = m.pop_int()? != 0;
        let power = item_props::item_property_power(self.game.world, item, id, sub_items);
        m.push(Value::Int(power));
        Ok(())
    }

    /// GetItemProperties (`ScriptCommand::GETITEMPROPERTIES` 0x00674260): the item and the sub-items flag popped;
    /// the item's property ids as an int array, its runes' too where the flag is not 0.
    pub(crate) fn get_item_properties(&self, m: &mut Machine) -> Result<(), String> {
        let item = m.pop_object()?;
        let sub_items = m.pop_int()? != 0;
        let mut ids = Vec::new();
        append_property_ids(self.game.world, item, sub_items, &mut ids);
        m.push(Value::array(INTS, ids));
        Ok(())
    }
}

#[cfg(test)]
mod tests;
