//! script.ldf's `EVENT_TYPE_PLACEABLE_ONCLICK`: a player ordered a creature to use a placeable.

use crate::game::data_arrays::Int;
use crate::scripting::events::EventData;

/// Its type number (0x4E).
pub const KIND: i32 = 78;

/// The placeable action index (`SetInteger(0, ..)`).
pub const ACTION: Int = Int::at(0);

/// `Orders::UseObject` (0x007F6550): target the placeable, creator the user creature, int 0 the action.
pub fn use_object(user: u32, target: u32, action: i32) -> EventData {
    let mut e = EventData::new(KIND);
    e.target = target;
    e.creator = user;
    e.data.set(ACTION, action);
    e
}
