//! Engine-handled plain AI events (`CAIEvent` with no script data: `DESTROY_EVENT`, restored plain save events,
//! and empty save-fallback events).

use crate::scripting::events::EventData;

/// Engine event `0xB` queued by `DestroyObject` (`CCObject` slot 0x198, 0x00696A60).
pub const DESTROY: i32 = 0xB;

/// `CCObject` slot 0x198 (0x00696A60): plain engine event `0xB`, creator and target `id`.
pub fn destroy(id: u32) -> EventData {
    let mut e = EventData::new(DESTROY);
    e.creator = id;
    e.target = id;
    e.plain = Some(DESTROY);
    e
}

/// `AIMaster::Load` (0x0064AAD0) / `CAIEvent::ReadBaseFromSave` (0x0079BF60): a restored plain engine event `id`
/// with its saved `caller` and `target`.
pub fn restored(id: i32, caller: u32, target: u32) -> EventData {
    let mut e = EventData::new(id);
    e.creator = caller;
    e.target = target;
    e.plain = Some(id);
    e
}

/// Empty fallback event (type 0) when a saved script-event record carries no `SCE1` data payload.
pub fn empty() -> EventData {
    EventData::new(0)
}
