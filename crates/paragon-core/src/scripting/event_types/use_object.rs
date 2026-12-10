//! script.ldf's `EVENT_TYPE_USE`: a creature used a placeable (`CSSubActionHandler::UseObject` 0x007A78F0).

use crate::game::data_arrays::Int;
use crate::scripting::events::EventData;

/// Its type number (0xE).
pub const KIND: i32 = 14;

/// Whether the user approached from the placeable's front (`SetInteger(0, ..)`).
pub const FRONT: Int = Int::at(0);

/// `CSSubActionHandler::UseObject` (0x007A78F0, 0x007A7B8D): target the placeable, creator the user, int 0 `front`.
pub fn use_object(user: u32, target: u32, front: bool) -> EventData {
    let mut e = EventData::new(KIND);
    e.target = target;
    e.creator = user;
    e.data.set(FRONT, i32::from(front));
    e
}
