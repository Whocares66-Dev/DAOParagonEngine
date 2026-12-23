//! Script functions of items (dev/plan.md, workstream 3), and items as the engine keeps them (DAOLib dev/ITEMS.md, read
//! in the exe by lib-agent-2): objects of the world of type Item, each made from its template (`.uti`), held by a
//! creature (equipped, by slot and weapon set, or in its backpack), a placeable or a store. Equipping adds the item's
//! stats (itemstats × materialrules) to the creature's property modifiers and runs EVENT_TYPE_EQUIP on it at once;
//! unequipping takes them off and runs UNEQUIP. A creature's template items come with `LoadItemsFromTemplate`
//! (`inventory::load_items_from_template`).
//!
//! The party has one inventory (DAOLib dev/script_commands/inventory.md): every member of the party pool's backpack,
//! plot items and purse are the party object's (`World::pack_of`), held once; equipment stays on each creature. A
//! creature outside the pool, a placeable and a store keep their own.
//!
//! `CItem::GetInventorySize` 0x00A66570 is [`get_inventory_size`] (bitm_base's InvSlotWidth and InvSlotHeight, -1 where
//! none; the table has 1x1, 2x1, 2x2 and 2x3 rows) for the item's data tree (`CCItem::RegisterDataTree` 0x007546F0, the
//! call at 0x0075473A), published as its `SizeX` and `SizeY` (`ItemView::size`). Whether the inventory movie reads them
//! is the movie's (INFERRED: 0x0075473A, it does not, observed by Eluvian's `gui` tool on the item's data tree).
//! `ListItemLocation::ReAddItem` 0x007CA770 (a backpack's slot) takes an item out and adds it again with the inventory
//! flags 0x46 (no events, no alert, no new mark): `set_material` does it (SetItemMaterialType 0x00756540).
//!
//! An item's own properties (the `.uti`'s PropertiesList, AddItemProperty) are item_props.rs's. An item's heraldry is
//! kept (SetItemHeraldry); the model it repaints is the host's.

pub mod can_use;
mod data;
pub mod equipment;
mod gui;
pub mod inventory;
pub(crate) mod item_props;
pub mod list_item_location;
pub mod loot;
pub mod model_object;
pub mod money;
mod ops;
pub(crate) mod owner_told;
pub mod runes;
pub mod saved;
pub(crate) mod script_commands;
pub(crate) mod stacking;
pub(crate) mod worth;

#[cfg(test)]
pub(crate) mod contract_tests;
#[cfg(test)]
mod items_tests;
#[cfg(test)]
mod tests;

pub use data::{ItemData, ItemProps, ItemTemplate, PropertyVfx, TemplateItem, TemplateItems};
pub use gui::{
    GuiItemMove, REPAIR_SOUND_ROW, clear_newly_acquired, drop_item_gui, equip_item_gui, equip_sound_row,
    move_lone_off_hands, repair_item_gui, unequip_item_gui, unequip_sound_row,
};
pub(crate) use inventory::NO_ITEM_LIMIT;
#[cfg(test)]
pub(crate) use ops::stats_of;
pub(crate) use ops::{
    active_set, add_item_to, for_each_stat, hand_types, material_type_material, release, remove_before_destroy, stat_of,
};
pub use ops::{destroy_item, get_inventory_size, give_placeable_items, make_ammo, switch_weapon_set};
use ops::{in_slot, resolve_set};

use crate::world::World;

/// script.ldf's `INVENTORY_SLOT_*` the engine treats apart.
pub const SLOT_MAIN: i32 = 0;
pub const SLOT_OFFHAND: i32 = 1;
pub const SLOT_RANGEDAMMO: i32 = 2;
pub const SLOT_BITE: i32 = 13;
/// script.ldf's `INVENTORY_SLOT_CHEST`.
pub const SLOT_CHEST: i32 = 4;
pub const SLOT_INVALID: i32 = 255;

/// The slots each weapon set has its own of (the rest are the creature's whatever the set).
const WEAPON_SLOTS: [i32; 3] = [SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO];

/// Part of `CCCreature::OnItemEquipped` (0x006C16E0) and `OnItemUnequipped` (0x006C19F0):
/// a model rebuilt for a hand or ammunition change keeps the animation. For several changes
/// in the same frame, any other changed slot calls for a fresh play.
pub fn preserves_animation<T: Eq>(before: &[T], after: &[T], slot: impl Fn(&T) -> i32) -> bool {
    let body = |item: &&T| !WEAPON_SLOTS.contains(&slot(item));
    before != after && before.iter().filter(body).eq(after.iter().filter(body))
}

/// The weapon sets a creature's equipment has (`Equipment::GetSetCount` 0x007977B0 of a creature's two sets): a switch
/// to one not below it returns at once (`SwitchToSet` 0x0079780C).
const SETS: i32 = 2;

/// The ids of bitm_base and materialtypes by the names other areas know them: each is its declaration's
/// ([`crate::tables`]).
#[cfg(test)]
pub(crate) use crate::tables::bitm_base::ID as BITM_BASE;
pub use crate::tables::materialtypes::ID as MATERIAL_TYPES;

/// script.ldf's `EVENT_TYPE_*` of items, declared in [`crate::scripting::event_types`].
pub(crate) const EVENT_INVENTORY_ADDED: i32 = crate::scripting::event_types::inventory_added::KIND;
pub(crate) const EVENT_INVENTORY_REMOVED: i32 = crate::scripting::event_types::inventory_removed::KIND;
const EVENT_EQUIP: i32 = crate::scripting::event_types::equip::KIND;
pub(crate) const EVENT_UNEQUIP: i32 = crate::scripting::event_types::unequip::KIND;

/// The bits of the engine's global item flags (0x00C371B4) the item code reads (DAOLib dev/ITEMS.md, "Taking loot"):
/// no inventory events, no "Items received" alert, `Backpack::CanAdd` skipped, the `CanAdd` and `CanRemove` wrappers
/// skipped, and the events delivered at once.
pub(crate) const NO_EVENTS: u32 = 0x2;
/// Bit 0 of the global item flags: `ItemLocation::Add` (0x00762240, the test at 0x0076231D on the flags' low byte)
/// skips both merges, the occupant's and the iterator's, and places the item as its own entry.
pub(crate) const NO_MERGE: u32 = 0x1;
pub(crate) const NO_ALERT: u32 = 0x4;
pub(crate) const NO_CAN_ADD: u32 = 0x10;
/// Bit 3 of the global item flags, which `ItemLocation::AddItemTo` (0x00762B90) sets around its add (`g_inventoryFlags
/// | 8`) and `ItemLocation::MoveItemToSlot` (0x00762C40) around its move (0x00762CA2); no rule ported reads it.
pub(crate) const ADD_ITEM_TO: u32 = 0x8;
pub(crate) const NO_WRAPPER_CHECK: u32 = 0x100;
/// The party's OnItemAdded does not mark the item newly acquired.
pub(crate) const NO_NEW_MARK: u32 = 0x40;
pub(crate) const DELIVER_NOW: u32 = 0x400;
/// No ammunition is made (`MakeAmmunition` 0x006A0750 returns at once, test at 0x006A0780); the weapon-set switch sets
/// 0x202 (DAOLib dev/ITEMS.md).
pub(crate) const NO_AMMO: u32 = 0x200;

/// Bit 7 of the global inventory flags, which `CCCreature::OnItemEquipped` (0x006C16E0) hands the EQUIP event as its
/// int 1 (0x006C194B); `OnItemUnequipped` (0x006C19F0) gives UNEQUIP no int 1. The inventory screen's equip sets it
/// ([`equip_item_gui`]).
pub(crate) const EQUIP_EVENT_FLAG: u32 = 0x80;
/// Bit 5 of the global inventory flags, which `ItemPossessor::RaiseInventoryRemovedEvent` (0x00763240) hands the
/// INVENTORY_REMOVED event as its flag 0 (`SetFlag(0, flags >> 5 & 1)`, 0x00763301..0x00763311); a creature's takes set
/// it (the flags 0x424, `CCCreature::HandleMessage` 0x006A1FD0 at 0x006A7184).
pub(crate) const REMOVED_EVENT_FLAG: u32 = 0x20;

/// script.ldf's `GET_ITEMS_OPTION_*`.
pub(crate) const OPTION_BACKPACK: i32 = 0;
pub(crate) const OPTION_EQUIPPED: i32 = 2;

/// The on-hit property id of a template that has none: the default of the template load's read (`PUSH 0x30d40` at
/// 0x00757626 in `CCItem::ReadFields` 0x007572D0) and the id it adds no property for (`CMP EBX, 0x30d40` at
/// 0x00757657).
pub const NO_ON_HIT_PROPERTY: i32 = 200_000;

impl World {
    /// An item's own values (`CCItem`'s), the part of the object of id `id`: none for an id naming no object and for an
    /// object of another kind.
    pub fn item(&self, id: u32) -> Option<&ItemData> {
        self.part(id)
    }

    /// [`World::item`], to change it: the part is marked changed, not the object.
    pub fn item_mut(&mut self, id: u32) -> Option<&mut ItemData> {
        self.part_mut(id)
    }
}
