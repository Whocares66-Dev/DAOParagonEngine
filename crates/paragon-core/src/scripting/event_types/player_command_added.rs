//! script.ldf's `EVENT_TYPE_PLAYER_COMMAND_ADDED`: a player-issued command was queued on an object.

use crate::game::data_arrays::{Int, Object};
use crate::scripting::events::EventData;

/// Its type number (0x5E).
pub const KIND: i32 = 94;

/// The object receiving the command (`SetObject(0, ..)`).
pub const OWNER: Object = Object::at(0);
/// The command type (`SetInteger(0, ..)`).
pub const COMMAND: Int = Int::at(0);

/// `CCObject::QueueCommand` (0x0073CD10, 0x0073CD94..0x0073CDC5): creator and target `object`, object 0 `object`,
/// int 0 `kind`.
pub fn queue_command(object: u32, kind: i32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = object;
    e.target = object;
    e.data.set(OWNER, object);
    e.data.set(COMMAND, kind);
    e
}
