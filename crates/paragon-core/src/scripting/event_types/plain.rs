//! Engine-handled plain AI events (`CAIEvent` with no script data: `DESTROY_EVENT`, restored plain save events,
//! and empty save-fallback events).

use crate::scripting::events::EventData;

/// Engine event `0xB` queued by `DestroyObject` (`CCObject` slot 0x198, 0x00696A60).
pub const DESTROY: i32 = 0xB;

/// Plain events use the queue header as their payload. Live destroys and restored records have the same layout.
pub(crate) fn event(id: i32, caller: u32, target: u32) -> EventData {
    EventData {
        target,
        plain: Some(id),
        ..EventData::from_creator(id, caller)
    }
}
