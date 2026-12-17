//! script.ldf's `EVENT_TYPE_ORDER_RECEIVED`: a creature received a player order (`Orders::OrderReceived` 0x007F6370).

use crate::scripting::events::EventData;

/// Its type number.
pub const KIND: i32 = 90;

/// Part of `Orders::OrderReceived` (0x007F6370): its event, creator the ordered creature, target the target object
/// (`OBJECT_INVALID` for a move), no slots.
pub fn order(creature: u32, object: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = creature;
    e.target = object;
    e
}
