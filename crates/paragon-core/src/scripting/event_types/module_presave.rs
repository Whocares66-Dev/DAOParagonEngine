//! script.ldf's `EVENT_TYPE_MODULE_PRESAVE`: raised to the module before a save begins.

use crate::scripting::events::EventData;

/// Its type number.
pub const KIND: i32 = 62;

/// `CClientExoApp::RaiseModulePresave` (0x005D6C40): creator the controlled creature, no slots; the target is left as
/// `CScriptEvent::CScriptEvent` (0x0069BAC0) made it, invalid: the module is `DeliverNow`'s recipient, not the event's.
pub fn begin_save(player: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = player;
    e
}
