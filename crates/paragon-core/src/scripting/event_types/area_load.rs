//! script.ldf's `EVENT_TYPE_AREALOAD_SPECIAL` / `AREALOADSAVE_SPECIAL`, `AREALOAD_PRELOADEXIT` /
//! `AREALOADSAVE_PRELOADEXIT`, and `AREALOAD_POSTLOADEXIT` / `AREALOADSAVE_POSTLOADEXIT`.

use crate::scripting::events::EventData;

/// `EVENT_TYPE_AREALOAD_PRELOADEXIT` (`0x26`, +4 after a saved game's load).
pub const PRELOADEXIT: i32 = 0x26;
/// `EVENT_TYPE_AREALOAD_POSTLOADEXIT` (`0x27`, +4 after a saved game's load).
pub const POSTLOADEXIT: i32 = 0x27;
/// `EVENT_TYPE_AREALOAD_SPECIAL` (`0x28`, +1 after a saved game's load).
pub const SPECIAL: i32 = 0x28;
/// Saved-game offset for `PRELOADEXIT` (42) and `POSTLOADEXIT` (43).
pub const SAVED_STEP: i32 = 4;

/// `CCArea::RaiseAreaLoadSpecialEvent` (0x0067F1C0): `SPECIAL + saved`, creator set when a live controlled creature
/// exists (`MOV [ESI+0x24], EAX` at 0x0067F25F), target left invalid, no slots.
pub fn special(saved: bool, creator: Option<u32>) -> EventData {
    let mut e = EventData::new(SPECIAL + i32::from(saved));
    if let Some(creator) = creator {
        e.creator = creator;
    }
    e
}

/// `GameModeLoading::AreaLoadSteps` steps 4 and 8 (0x006C90D1, 0x006C92E0): `kind` (preload/postload exit, shifted by
/// [`SAVED_STEP`] on save load), creator the controlled creature, target left invalid, no slots.
pub fn load_step(kind: i32, creator: u32) -> EventData {
    let mut e = EventData::new(kind);
    e.creator = creator;
    e
}
