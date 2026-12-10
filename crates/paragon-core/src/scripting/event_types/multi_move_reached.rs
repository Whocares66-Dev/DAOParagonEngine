//! Script event `0x4F` raised at each waypoint reached by `CSSubActionHandler::MoveToMultiLocations` (0x007A9BD0).

use crate::game::data_arrays::Int;
use crate::scripting::events::EventData;

/// Its type number (0x4F).
pub const KIND: i32 = 0x4F;

/// The index of the reached place (`SetInteger(0, ..)`).
pub const INDEX: Int = Int::at(0);
/// The total count of places (`SetInteger(1, ..)`).
pub const COUNT: Int = Int::at(1);

/// `CSSubActionHandler::MoveToMultiLocations` (0x007A9BD0): creator and target the creature, int 0 the reached place's
/// index, int 1 the count of places.
pub fn reached(object: u32, index: usize, count: usize) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = object;
    e.target = object;
    e.data.set(INDEX, index as i32);
    e.data.set(COUNT, count as i32);
    e
}
