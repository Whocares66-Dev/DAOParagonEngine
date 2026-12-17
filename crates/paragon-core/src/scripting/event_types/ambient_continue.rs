//! events_h's `EVENT_TYPE_AMBIENT_CONTINUE`: a creature's ambient behaviour is told to go on, a party member being near
//! or a conversation letting it go, run at once on its script.

use crate::game::data_arrays::Object;
use crate::scripting::events::EventData;

/// Its type number (0x402).
pub const KIND: i32 = 1026;

/// Object 0 is the member found in range (0x006BE6B8) or the released creature itself (0x007F2780).
pub const MEMBER: Object = Object::at(0);

/// Shared payload for the ambient timer and the conversation release. The creature is both creator and target.
pub fn event(creature: u32, member: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = creature;
    e.data.set(MEMBER, member);
    e.target = creature;
    e
}
