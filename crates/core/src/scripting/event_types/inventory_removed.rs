//! script.ldf's `EVENT_TYPE_INVENTORY_REMOVED`: an item left an owner's inventory, told to the owner (queued, or run
//! inside the call under the inventory flags' 0x400).

use crate::game::data_arrays::{Flag, Int, Object};
use crate::scripting::events::EventData;

/// Its type number.
pub const KIND: i32 = 7;

/// The item that left (`SetObject(0, ..)` in `ItemPossessor::RaiseInventoryRemovedEvent` 0x00763240).
pub const ITEM: Object = Object::at(0);
/// Bit 5 (0x20) of the global inventory flags, which a creature's takes set (`SetFlag(0, flags >> 5 & 1)`,
/// 0x00763301..0x00763311); no script reads it.
pub const TAKE_FLAG: Flag = Flag::at(0);
/// 1 where the event is run inside the call (the inventory flags' 0x400), else 0 (`SetInteger(0, ..)`); the scripts
/// read it as `bProcessImmediate`.
pub const AT_ONCE: Int = Int::at(0);

/// `ItemPossessor::RaiseInventoryRemovedEvent` (0x00763240): creator the owner, object 0 the item, flag 0 the flags'
/// bit 0x20, int 0 whether it runs at once; no target field (the delivery makes it the owner).
pub fn possessor(owner: u32, item: u32, take_flag: bool, at_once: bool) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = owner;
    e.data.set(ITEM, item);
    e.data.set(TAKE_FLAG, i32::from(take_flag));
    e.data.set(AT_ONCE, i32::from(at_once));
    e
}
