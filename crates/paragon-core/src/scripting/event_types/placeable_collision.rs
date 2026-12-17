//! script.ldf's `EVENT_TYPE_PLACEABLE_COLLISION`: a creature entered a placeable's trigger box.

use crate::game::data_arrays::Object;
use crate::scripting::events::EventData;

/// Its type number.
pub const KIND: i32 = 77;

/// The creature that collided with the placeable (`SetObject(0, ..)`).
pub const CREATURE: Object = Object::at(0);

/// Part of `CCPlaceable::RaisePlaceableCollisionEvent` (0x0074DAA0): creator the placeable, object 0 the creature; the
/// target left invalid (`CScriptEvent::CScriptEvent` 0x0069BAC0: the placeable is the queue's recipient).
pub fn collision(placeable: u32, creature: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = placeable;
    e.data.set(CREATURE, creature);
    e
}
