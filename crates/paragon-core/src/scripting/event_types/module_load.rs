//! script.ldf's `EVENT_TYPE_MODULE_START`, `EVENT_TYPE_MODULE_LOAD`, and `EVENT_TYPE_MODULE_GETCHARSTAGE`, raised by
//! `CCModule::Load` (0x00605430).

use crate::scripting::events::EventData;

/// `EVENT_TYPE_MODULE_START` (0x13, 0x006056F8).
pub const START: i32 = 19;
/// `EVENT_TYPE_MODULE_LOAD` (0x14, 0x006055FE).
pub const LOAD: i32 = 20;
/// `EVENT_TYPE_MODULE_GETCHARSTAGE` (0x3F, 0x0060576A).
pub const GETCHARSTAGE: i32 = 63;

/// `CCModule::Load` (0x00605430) for `LOAD` or `START`: type alone, creator and target left invalid from
/// `CScriptEvent`'s constructor.
pub fn queued(kind: i32) -> EventData {
    EventData::new(kind)
}

/// `CCModule::Load` (0x0060576A) for `GETCHARSTAGE`: creator and target the module, no slots.
pub fn get_char_stage(module: u32) -> EventData {
    let mut e = EventData::new(GETCHARSTAGE);
    e.creator = module;
    e.target = module;
    e
}
