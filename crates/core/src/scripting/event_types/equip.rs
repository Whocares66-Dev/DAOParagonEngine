//! script.ldf's `EVENT_TYPE_EQUIP`: an item was equipped, run at once on the wearer's script.

use crate::game::data_arrays::{Int, Object};
use crate::scripting::events::EventData;

/// Its type number.
pub const KIND: i32 = 11;

/// The item equipped (`SetObject(0, ..)` at 0x006C192D in `CCCreature::OnItemEquipped` 0x006C16E0).
pub const ITEM: Object = Object::at(0);
/// The slot it went to (`SetInteger(0, ..)` at 0x006C193E).
pub const SLOT: Int = Int::at(0);
/// Bit 7 of the global inventory flags, which the inventory screen's equip sets (`SetInteger(1, ..)` at 0x006C194B).
pub const SCREEN_EQUIP: Int = Int::at(1);

/// `CCCreature::OnItemEquipped` (0x006C16E0, 0x006C190F..0x006C194B): creator the wearer, object 0 the item, ints 0 and
/// 1; no target field (the delivery makes it the wearer).
pub fn on_item_equipped(wearer: u32, item: u32, slot: i32, screen_equip: bool) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = wearer;
    e.data.set(ITEM, item);
    e.data.set(SLOT, slot);
    e.data.set(SCREEN_EQUIP, i32::from(screen_equip));
    e
}
