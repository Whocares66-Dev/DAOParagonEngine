//! An item's places: how an item is made, put into a place, taken out of it and moved between places.
//!
//! A place is a list (a creature's or the party's backpack and plot items, a placeable's or a store's stock) or a slot
//! of a creature's equipment (equipment.rs). An item is in at most one place at a time, and every taker goes through
//! the same two steps the exe has:
//! 1. the removal ([`take_item`](crate::game::items::inventory::take_item), `ItemLocation::Remove` 0x007619E0): out of
//!    its place, its wearer's numbers taken off where it was worn, then the owner told (owner_told.rs);
//! 2. the add ([`add_item`](crate::game::items::inventory::add_item), `Inventory::Add` 0x00740950 and
//!    `ItemLocation::Add` 0x00762240): money and recipes taken by the party's inventory, else merged onto stacks
//!    (stacking.rs) or placed, then the owner told.
//!
//! A move ([`move_into`](crate::game::items::inventory::move_into), `ItemLocation::MoveItemTo` 0x00762990) asks the
//! destination for room before anything moves, so a refused move leaves the item where it was; one whose stack merged
//! in part and whose rest was then refused leaves the rest in no place, for the taker to move back
//! ([`move_items_to`](crate::game::items::inventory::move_items_to), 0x00762FB0). The global item flags
//! (`g_inventoryFlags` 0x00C371B4, [`with_flags`](crate::game::items::inventory::with_flags)) are how a taker says how:
//! no events, no room asked, no merging, no newly-acquired mark.
//!
//! Here too: making an item from its template and from a creature's or a placeable's template lists, the lists of what
//! an object holds as the script commands walk them, and a removal of part of a stack.

mod lists;
mod loadout;
mod material;
mod query;
mod removal;
mod templates;
mod transfer;

pub(crate) use lists::{InventoryList, ListItemLocation, NO_ITEM_LIMIT, find_location_for_or_invalid, in_backpack};
pub use loadout::load_items_from_template;
pub(crate) use loadout::{add_listed, load_equip_item_list, read_entry_fields};
pub(crate) use material::{notify_holder, set_damaged, set_material};
pub(crate) use query::{
    backpack_then_plot, count_of, held, held_by_tag, held_iter, is_placeable, location_items, possessor,
    stored_equipment, stored_in,
};
pub use removal::for_script_destroy_object;
pub(crate) use removal::{
    consume_one, for_script_remove_items_by_tag, remove_by_tag, remove_item, take_count, take_item,
};
pub use templates::{LOCALIZED_NAME, UNREAD_ITEM_NAME, create_items, read_fields};
pub(crate) use templates::{copy_from, items_from_template, make_item};
pub(super) use transfer::place_at_owner;
pub(crate) use transfer::{
    add_item, add_to_location, detach, forget_party_item_ability, move_into, move_items_to, move_whole_into, put_in,
    re_add_item, with_flags,
};
