//! script.ldf's `EVENT_TYPE_UNEQUIP`: an item was unequipped, run at once on the wearer's script.

use crate::game::data_arrays::{Int, Object};
use crate::scripting::events::EventData;

/// Its type number.
pub const KIND: i32 = 12;

/// The item unequipped (`SetObject(0, ..)` at 0x006C1B4B in `CCCreature::OnItemUnequipped` 0x006C19F0).
pub const ITEM: Object = Object::at(0);
/// The slot it left (`SetInteger(0, ..)` at 0x006C1B59); there is no int 1.
pub const SLOT: Int = Int::at(0);

/// `CCCreature::OnItemUnequipped` (0x006C19F0, 0x006C1B2D..0x006C1B59): creator the wearer, object 0 the item, int 0
/// the slot; no target field (the delivery makes it the wearer).
pub fn on_item_unequipped(wearer: u32, item: u32, slot: i32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = wearer;
    e.data.set(ITEM, item);
    e.data.set(SLOT, slot);
    e
}
