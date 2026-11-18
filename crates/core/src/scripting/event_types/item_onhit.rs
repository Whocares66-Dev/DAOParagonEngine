//! script.ldf's `EVENT_TYPE_ITEM_ONHIT`: one of an item's on-hit properties landed with a blow, queued to the item.

use crate::game::data_arrays::{Int, Object};
use crate::scripting::events::EventData;

/// Its type number (0x41).
pub const KIND: i32 = 65;

/// The event's creator again: the attacker for a weapon, the struck creature for its armour (`SetObject(0, ..)` at
/// 0x007580D0 in `CCItem::BuildOnHitEvents` 0x00757FC0).
pub const CREATOR: Object = Object::at(0);
/// The property's id, its itemprps row (`SetInteger(0, ..)` at 0x007580DA).
pub const PROPERTY: Int = Int::at(0);
/// The property's power (`SetInteger(1, ..)` at 0x00758118); there is no int 2.
pub const POWER: Int = Int::at(1);
/// The item whose property it is (`SetObject(1, ..)` at 0x0075812E).
pub const ITEM: Object = Object::at(1);

/// One property's event of `CCItem::BuildOnHitEvents` (0x00757FC0, 0x007580B6..0x0075813E): creator, object 0, ints 0
/// and 1, object 1, then the target field, the attack record's target (`[record+4]`).
pub fn build_on_hit(creator: u32, item: u32, property: i32, power: i32, target: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = creator;
    e.data.set(CREATOR, creator);
    e.data.set(PROPERTY, property);
    e.data.set(POWER, power);
    e.data.set(ITEM, item);
    e.target = target;
    e
}
