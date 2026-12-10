//! script.ldf's `EVENT_TYPE_SPAWN`: an object entered its area for the first time (`AddToArea`).

use crate::scripting::events::EventData;

/// Its type number.
pub const KIND: i32 = 3;

/// `CCCreature::AddToArea` (0x006B6BC0), `CCPlaceable::AddToArea` (0x00750B10), `CCTrigger::AddToArea` (0x0079B6B0):
/// type alone, creator and target left invalid from `CScriptEvent`'s constructor, no slots.
pub fn add_to_area() -> EventData {
    EventData::new(KIND)
}
