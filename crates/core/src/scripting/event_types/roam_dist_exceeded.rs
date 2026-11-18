//! script.ldf's `EVENT_TYPE_ROAM_DIST_EXCEEDED`: a creature went beyond its roam radius, queued to it.

use crate::scripting::events::EventData;

/// Its type number (0x61).
pub const KIND: i32 = 97;

/// `CCCreature::CheckRoamDistance` (0x006A2D30, 0x006A2DF5): the type alone, no creator, no target field, no slot.
pub fn left_radius() -> EventData {
    EventData::new(KIND)
}
