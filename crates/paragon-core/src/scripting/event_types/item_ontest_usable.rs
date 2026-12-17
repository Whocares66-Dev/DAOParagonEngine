//! script.ldf's `EVENT_TYPE_ITEM_ONTEST_USABLE`: an item's restriction asked of a creature, its row's `ConditionScript`
//! run at once on the creature, which answers with `SetCanUseItem`.

use crate::game::data_arrays::{Int, Object};
use crate::scripting::events::EventData;

/// Its type number (0x46).
pub const KIND: i32 = 70;

/// The item asked about (`SetObject(0, ..)` at 0x006AD07D in `CCCreature::MeetsItemPropertyCondition` 0x006ACF60).
pub const ITEM: Object = Object::at(0);
/// The creature asked (`SetObject(1, ..)` at 0x006AD089).
pub const CREATURE: Object = Object::at(1);
/// The property's id, its itemprps row (`SetInteger(0, ..)` at 0x006AD0A4).
pub const PROPERTY: Int = Int::at(0);

/// Part of `CCCreature::MeetsItemPropertyCondition` (0x006ACF60): its event (0x006AD05B..0x006AD0A4), creator the
/// creature, objects 0 and 1, int 0; no target field (the delivery makes it the creature).
pub fn condition(creature: u32, item: u32, property: i32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = creature;
    e.data.set(ITEM, item);
    e.data.set(CREATURE, creature);
    e.data.set(PROPERTY, property);
    e
}
