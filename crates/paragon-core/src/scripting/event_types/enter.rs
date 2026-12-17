//! script.ldf's `EVENT_TYPE_ENTER` (and `EVENT_TYPE_EXIT` for area crossings): an object entered the module or entered
//! or left an area, queued to the one entered/left. Area of effect and trigger crossings are in [`super::region`].

use crate::scripting::events::EventData;

/// `EVENT_TYPE_ENTER`.
pub const KIND: i32 = 8;
/// `EVENT_TYPE_EXIT`.
pub const EXIT: i32 = 9;

/// Part of `CCPlayer::RaiseEntryEvents` (0x0069DA70, 0x0069DAE9..0x0069DAF8) (the ENTER event it queues): creator the
/// entering creature, no slot, no target field.
pub fn player_entry(creature: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = creature;
    e
}

/// Part of `CCArea::AddObject` (0x0068BF90) and `CCArea::RemoveObject` (0x0068B050), their event: `kind` (`KIND` ENTER or
/// `EXIT`) with
/// creator the entering or leaving object, no slot, and no target field (left invalid from `CScriptEvent`'s
/// constructor).
pub fn area_crossing(kind: i32, creature: u32) -> EventData {
    let mut e = EventData::new(kind);
    e.creator = creature;
    e
}
