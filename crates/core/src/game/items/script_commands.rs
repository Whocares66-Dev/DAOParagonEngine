//! The script functions of items, by their numbers in script.ldf.

use crate::scripting::commands::names::{
    ADD_ITEM_PROPERTY, ADD_ITEM_SUB_ITEM, ADD_ITEM_VISUAL_EFFECT, CAN_USE_ITEM, COUNT_ITEMS_BY_TAG,
    CREATE_ITEM_ON_OBJECT, EQUIP_ITEM, GET_BASE_ITEM_TYPE, GET_ITEM_ABILITY_ID, GET_ITEM_ATTACK_RATING,
    GET_ITEM_DAMAGED, GET_ITEM_EQUIP_SLOT, GET_ITEM_HERALDRY, GET_ITEM_MATERIAL_PROGRESSION, GET_ITEM_MATERIAL_TYPE,
    GET_ITEM_POSSESSED_BY, GET_ITEM_PROPERTIES, GET_ITEM_PROPERTY_POWER, GET_ITEM_STACK_SIZE, GET_ITEM_STAT,
    GET_ITEM_SUB_ITEMS, GET_ITEM_UNIQUE, GET_ITEM_VALUE, GET_ITEM_VISUAL_EFFECTS_IDS, GET_ITEMS_IN_INVENTORY,
    GET_MAX_INVENTORY_SIZE, GET_MAX_ITEM_STACK_SIZE, IS_ITEM_DROPPABLE, IS_ITEM_INDESTRUCTIBLE, IS_ITEM_IRREMOVABLE,
    IS_ITEM_STEALABLE, LOAD_ITEMS_FROM_TEMPLATE, MOVE_ALL_ITEMS, MOVE_ITEM, REMOVE_ALL_ITEM_VISUAL_EFFECTS,
    REMOVE_ITEM, REMOVE_ITEM_PROPERTY, REMOVE_ITEM_SUB_ITEM, REMOVE_ITEM_VISUAL_EFFECT, REMOVE_ITEMS_BY_TAG,
    RESTORE_FOLLOWER_INVENTORY, RESTORE_PARTY_INVENTORY, SCALE_EQUIPPED_ITEMS, SET_ITEM_ABILITY_ID, SET_ITEM_DAMAGED,
    SET_ITEM_DROPPABLE, SET_ITEM_HERALDRY, SET_ITEM_INDESTRUCTIBLE, SET_ITEM_IRREMOVABLE, SET_ITEM_MATERIAL_TYPE,
    SET_ITEM_STACK_SIZE, SET_MAX_INVENTORY_SIZE, STORE_FOLLOWER_INVENTORY, STORE_PARTY_INVENTORY, UNEQUIP_ITEM,
};

/// The getters of an item's own values (one object, an int back): base type, stack size, equip
/// slot, indestructible, material, value, unique, stealable, ability, material progression,
/// droppable; heraldry, irremovable, damaged, and the maximum stack size. 0 for no item.
pub(crate) const GETTERS: &[u16] = &[
    GET_BASE_ITEM_TYPE,
    GET_ITEM_STACK_SIZE,
    GET_ITEM_EQUIP_SLOT,
    IS_ITEM_INDESTRUCTIBLE,
    GET_ITEM_MATERIAL_TYPE,
    GET_ITEM_VALUE,
    GET_ITEM_UNIQUE,
    IS_ITEM_STEALABLE,
    GET_ITEM_ABILITY_ID,
    GET_ITEM_MATERIAL_PROGRESSION,
    IS_ITEM_DROPPABLE,
    GET_ITEM_HERALDRY,
    IS_ITEM_IRREMOVABLE,
    GET_ITEM_DAMAGED,
    GET_MAX_ITEM_STACK_SIZE,
];

/// The setters of an item's own values (an object and an int): material type, stack size,
/// droppable, irremovable, indestructible, damaged.
pub(crate) const SETTERS: &[u16] = &[
    SET_ITEM_MATERIAL_TYPE,
    SET_ITEM_STACK_SIZE,
    SET_ITEM_DROPPABLE,
    SET_ITEM_IRREMOVABLE,
    SET_ITEM_INDESTRUCTIBLE,
    SET_ITEM_DAMAGED,
    SET_ITEM_HERALDRY,
];

/// SetMaxInventorySize's most slots, `CMP ECX,0x7D` at 0x0066C3A0 (the least is 1, 0x0066C3AA).
pub(crate) const MAX_INVENTORY: i32 = 125;

pub(crate) fn handles(command: u16) -> bool {
    if GETTERS.contains(&command) {
        return true;
    }
    if SETTERS.contains(&command) {
        return true;
    }
    if crate::game::store::is_store_command(command) {
        return true;
    }
    match command {
        GET_ITEMS_IN_INVENTORY => true,
        EQUIP_ITEM => true,
        UNEQUIP_ITEM => true,
        CREATE_ITEM_ON_OBJECT => true,
        LOAD_ITEMS_FROM_TEMPLATE => true, // LoadItemsFromTemplate
        REMOVE_ITEM => true,              // RemoveItem
        SET_ITEM_ABILITY_ID => true,      // SetItemAbilityId (the script's three; the handler pops two)
        STORE_PARTY_INVENTORY | RESTORE_PARTY_INVENTORY => true, // StorePartyInventory, RestorePartyInventory
        STORE_FOLLOWER_INVENTORY | RESTORE_FOLLOWER_INVENTORY => true, // StoreFollowerInventory, RestoreFollowerInventory
        REMOVE_ITEMS_BY_TAG => true,                                   // RemoveItemsByTag
        MOVE_ITEM => true,                                             // MoveItem
        MOVE_ALL_ITEMS => true,                                        // MoveAllItems
        GET_ITEM_PROPERTY_POWER => true,
        ADD_ITEM_PROPERTY => true,    // AddItemProperty
        REMOVE_ITEM_PROPERTY => true, // RemoveItemProperty
        SCALE_EQUIPPED_ITEMS => true,
        GET_ITEM_POSSESSED_BY | COUNT_ITEMS_BY_TAG => true, // GetItemPossessedBy, CountItemsByTag
        GET_ITEM_STAT | GET_ITEM_PROPERTIES => true,        // GetItemStat, GetItemProperties
        GET_MAX_INVENTORY_SIZE => true,                     // GetMaxInventorySize
        SET_MAX_INVENTORY_SIZE => true,                     // SetMaxInventorySize
        ADD_ITEM_VISUAL_EFFECT | REMOVE_ITEM_VISUAL_EFFECT => true, // AddItemVisualEffect, RemoveItemVisualEffect
        REMOVE_ALL_ITEM_VISUAL_EFFECTS => true,             // RemoveAllItemVisualEffects
        GET_ITEM_ATTACK_RATING | GET_ITEM_VISUAL_EFFECTS_IDS | GET_ITEM_SUB_ITEMS => true, // GetItemAttackRating, GetItemVisualEffectsIDs, GetItemSubItems
        ADD_ITEM_SUB_ITEM => true,                                                         // ADDITEMSUBITEM
        REMOVE_ITEM_SUB_ITEM => true,                                                      // REMOVEITEMSUBITEM
        CAN_USE_ITEM => true,                                                              // CanUseItem
        _ => false,
    }
}
