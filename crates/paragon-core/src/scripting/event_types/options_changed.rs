//! script.ldf's `EVENT_TYPE_OPTIONS_CHANGED`: the player committed options on the Options screen.

use crate::scripting::events::EventData;

/// Its type number (0x60).
pub const KIND: i32 = 96;

/// `CClientOptions::HandleMessage_CommitOptionsMessage` (0x005E6B60, 0x005E6BFE): creator and target the module, no
/// slots.
pub fn commit_options(module: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = module;
    e.target = module;
    e
}
