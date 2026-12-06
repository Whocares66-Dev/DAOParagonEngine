//! script.ldf's `EVENT_TYPE_INVENTORY_ADDED`: an item arrived in an owner's inventory, told to the owner (queued, or
//! run inside the call under the inventory flags' 0x400).

use crate::game::data_arrays::{Int, Object};
use crate::scripting::events::EventData;

/// Its type number.
pub const KIND: i32 = 6;

/// The item that arrived (`SetObject(0, ..)` in `ItemPossessor::RaiseInventoryAddedEvent` 0x00763100).
pub const ITEM: Object = Object::at(0);
/// 1 where the event is run inside the call (the inventory flags' 0x400), else 0 (`SetInteger(0, ..)`); the scripts
/// read it as `bProcessImmediate`.
pub const AT_ONCE: Int = Int::at(0);

/// `ItemPossessor::RaiseInventoryAddedEvent` (0x00763100): creator the owner, object 0 the item, int 0 whether it runs
/// at once; no target field (the delivery makes it the owner).
pub fn possessor(owner: u32, item: u32, at_once: bool) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = owner;
    e.data.set(ITEM, item);
    e.data.set(AT_ONCE, i32::from(at_once));
    e
}
