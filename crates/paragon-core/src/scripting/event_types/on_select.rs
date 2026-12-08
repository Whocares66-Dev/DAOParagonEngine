//! script.ldf's `EVENT_TYPE_ON_SELECT`: a click's select made a creature the selection, run at once on its script.

use crate::scripting::events::EventData;

/// Its type number (0x59).
pub const KIND: i32 = 89;

/// `CCParty::Select` (0x00639E50, 0x00639F34..0x00639F4A): creator and target the creature, no slot.
pub fn party_select(creature: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = creature;
    e.target = creature;
    e
}
