//! The item and inventory script commands: their table (by command number, a handler each) and the handlers' files.

use crate::game::items::script_commands::{GETTERS, SETTERS};
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    ADD_ITEM_PROPERTY, ADD_ITEM_SUB_ITEM, ADD_ITEM_VISUAL_EFFECT, CAN_USE_ITEM, COUNT_ITEMS_BY_TAG,
    CREATE_ITEM_ON_OBJECT, EQUIP_ITEM, GET_ITEM_ATTACK_RATING, GET_ITEM_POSSESSED_BY, GET_ITEM_PROPERTIES,
    GET_ITEM_PROPERTY_POWER, GET_ITEM_STAT, GET_ITEM_SUB_ITEMS, GET_ITEM_VISUAL_EFFECTS_IDS, GET_ITEMS_IN_INVENTORY,
    GET_MAX_INVENTORY_SIZE, LOAD_ITEMS_FROM_TEMPLATE, MOVE_ALL_ITEMS, MOVE_ITEM, REMOVE_ALL_ITEM_VISUAL_EFFECTS,
    REMOVE_ITEM, REMOVE_ITEM_PROPERTY, REMOVE_ITEM_SUB_ITEM, REMOVE_ITEM_VISUAL_EFFECT, REMOVE_ITEMS_BY_TAG,
    RESTORE_FOLLOWER_INVENTORY, RESTORE_PARTY_INVENTORY, SCALE_EQUIPPED_ITEMS, SET_ITEM_ABILITY_ID,
    SET_MAX_INVENTORY_SIZE, STORE_FOLLOWER_INVENTORY, STORE_PARTY_INVENTORY, UNEQUIP_ITEM,
};
use crate::scripting::machine::Machine;

mod inventory;
mod item_properties;
#[cfg(test)]
pub(crate) mod item_props_tests_support;
mod properties;
#[cfg(test)]
pub(crate) mod store_tests_support;
mod stores;

impl Functions<'_> {
    pub(crate) fn item_function(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        match command {
            ADD_ITEM_SUB_ITEM | REMOVE_ITEM_SUB_ITEM => self.add_item_sub_item(m, command),
            GET_ITEM_SUB_ITEMS => self.get_item_sub_items(m),
            ADD_ITEM_VISUAL_EFFECT => self.add_item_visual_effect_command(m),
            // GetItemPropertyPower 0x00665570: handler (DAOLib dev/script_commands)
            ADD_ITEM_PROPERTY | REMOVE_ITEM_PROPERTY | GET_ITEM_PROPERTY_POWER | GET_ITEM_PROPERTIES => {
                self.item_property_function(m, command)
            }
            REMOVE_ITEM_VISUAL_EFFECT | REMOVE_ALL_ITEM_VISUAL_EFFECTS => self.remove_item_visual_effect(m, command),
            c if GETTERS.contains(&c) => self.get_base_item_type(m, command, args),
            c if SETTERS.contains(&c) => self.set_item_material_type(m, command, args),
            c if crate::game::store::is_store_command(c) => self.store_function(m, command),
            GET_MAX_INVENTORY_SIZE => self.get_max_inventory_size(m),
            SET_MAX_INVENTORY_SIZE => self.set_max_inventory_size(m),
            GET_ITEMS_IN_INVENTORY => self.get_items_in_inventory(m, args),
            EQUIP_ITEM => self.equip_item(m),
            UNEQUIP_ITEM => self.unequip_item(m),
            CREATE_ITEM_ON_OBJECT => self.create_item_on_object(m, args),
            LOAD_ITEMS_FROM_TEMPLATE => self.load_items_from_template_command(m),
            REMOVE_ITEM => self.remove_item_command(m, args),
            REMOVE_ITEMS_BY_TAG => self.remove_items_by_tag(m, args),
            COUNT_ITEMS_BY_TAG => self.count_items_by_tag(m),
            GET_ITEM_POSSESSED_BY => self.get_item_possessed_by(m),
            MOVE_ITEM => self.move_item(m),
            SET_ITEM_ABILITY_ID => self.set_item_ability_id(m),
            STORE_PARTY_INVENTORY => self.store_party_inventory(m),
            STORE_FOLLOWER_INVENTORY => self.store_follower_inventory(m),
            RESTORE_PARTY_INVENTORY => self.restore_party_inventory(m),
            RESTORE_FOLLOWER_INVENTORY => self.restore_follower_inventory(m),
            MOVE_ALL_ITEMS => self.move_all_items(m),
            GET_ITEM_STAT => self.get_item_stat(m),
            GET_ITEM_ATTACK_RATING => self.get_item_attack_rating(m),
            SCALE_EQUIPPED_ITEMS => self.scale_equipped_items_command(m),
            GET_ITEM_VISUAL_EFFECTS_IDS => self.get_item_visual_effects_ids(m),
            CAN_USE_ITEM => self.can_use_item_command(m),
            _ => unreachable!("handles() lists only these"),
        }
    }
}
