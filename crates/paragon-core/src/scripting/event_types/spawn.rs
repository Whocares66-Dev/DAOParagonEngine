//! script.ldf's `EVENT_TYPE_SPAWN`: an object entered its area for the first time (`AddToArea`).

use crate::scripting::events::EventData;

/// Its type number.
pub const KIND: i32 = 3;

/// Part of `CCCreature::SetLocation` (0x006B6BC0), `CCPlaceable::SetLocation` (0x00750B10) and `CCTrigger::SetLocation`
/// (0x0079B6B0), the SPAWN each queues on its object's first entry ([`crate::world::World::add_to_area`]): its type alone, creator and target left invalid from `CScriptEvent`'s constructor, no slots.
pub fn add_to_area() -> EventData {
    EventData::new(KIND)
}
