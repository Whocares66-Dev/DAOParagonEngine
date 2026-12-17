//! script.ldf's `EVENT_TYPE_TRAP_TRIGGERED`: a trap sprung by using a trapped placeable or by entering its collision
//! shape.

use crate::game::data_arrays::{Object, Vector};
use crate::math::Vec3;
use crate::scripting::events::EventData;

/// Its type number.
pub const KIND: i32 = 16;

/// The triggering object (`SetObject(0, ..)`, 0x0074F97A).
pub const TRIGGERER: Object = Object::at(0);
/// The trigger position (`SetVector(0, ..)`, 0x0074F988).
pub const AT: Vector = Vector::at(0);

/// `CSSubActionHandler::UseObject` (0x007A78F0): creator the user creature, no slots. The target, here and in
/// [`triggered`], is left invalid (`CScriptEvent::CScriptEvent` 0x0069BAC0): the placeable is the queue's recipient.
pub fn on_use(user: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = user;
    e
}

/// `CCPlaceable::RaiseTrapTriggeredEvent` (0x0074F900): creator the placeable, object 0 `object`, vector 0 `position`.
pub fn triggered(placeable: u32, object: u32, position: Vec3) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = placeable;
    e.data.set(TRIGGERER, object);
    e.data.set(AT, position);
    e
}
