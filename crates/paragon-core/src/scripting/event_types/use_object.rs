//! script.ldf's `EVENT_TYPE_USE`: a creature used a placeable (`CSSubActionHandler::UseObject` 0x007A78F0).

use crate::game::data_arrays::Int;
use crate::scripting::events::EventData;

/// Its type number (0xE).
pub const KIND: i32 = 14;

/// Whether the user approached from the placeable's front (`SetInteger(0, ..)`).
pub const FRONT: Int = Int::at(0);

/// Part of `CSSubActionHandler::UseObject` (0x007A78F0, 0x007A7B8D): creator the user, int 0 `front`; the target left invalid
/// (`CScriptEvent::CScriptEvent` 0x0069BAC0: the placeable is the queue's recipient, `AddEventDeltaTime`'s argument).
pub fn use_object(user: u32, front: bool) -> EventData {
    let mut e = EventData::from_creator(KIND, user);
    e.data.set(FRONT, i32::from(front));
    e
}
