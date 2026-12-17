//! script.ldf's `EVENT_TYPE_AREALOAD_SPECIAL` / `AREALOADSAVE_SPECIAL`, `AREALOAD_PRELOADEXIT` /
//! `AREALOADSAVE_PRELOADEXIT`, and `AREALOAD_POSTLOADEXIT` / `AREALOADSAVE_POSTLOADEXIT`.

/// `EVENT_TYPE_AREALOAD_PRELOADEXIT` (`0x26`, +4 after a saved game's load).
pub const PRELOADEXIT: i32 = 0x26;
/// `EVENT_TYPE_AREALOAD_POSTLOADEXIT` (`0x27`, +4 after a saved game's load).
pub const POSTLOADEXIT: i32 = 0x27;
/// `EVENT_TYPE_AREALOAD_SPECIAL` (`0x28`, +1 after a saved game's load).
pub const SPECIAL: i32 = 0x28;
/// Saved-game offset for `PRELOADEXIT` (42) and `POSTLOADEXIT` (43).
pub const SAVED_STEP: i32 = 4;
