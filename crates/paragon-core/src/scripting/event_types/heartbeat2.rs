//! script.ldf's `EVENT_TYPE_HEARTBEAT2`: a creature's heartbeat interval passed, queued to it by its world update.

use crate::game::data_arrays::Float;
use crate::scripting::events::EventData;

/// Its type number (0x51).
pub const KIND: i32 = 81;

/// The seconds summed since the last beat (+0xC9C, `SetFloat(0, ..)` at 0x006BE918).
pub const SECONDS: Float = Float::at(0);

/// `CCCreature::Update` (0x006BE4B0), its heartbeat (0x006BE901..0x006BE918): creator the creature, float 0; no target
/// field (the delivery makes it the creature).
pub fn beat(creature: u32, seconds: f32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = creature;
    e.data.set(SECONDS, seconds);
    e
}
