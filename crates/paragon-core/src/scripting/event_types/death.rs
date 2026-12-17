//! script.ldf's `EVENT_TYPE_DEATH`: a creature's death finished, run at once on its own script; or the player's hero
//! entered the module dead, queued to the controlled creature.

use crate::scripting::events::EventData;

/// Its type number.
pub const KIND: i32 = 4;

/// `CSSubActionHandler::ExecuteEffect` (0x007AAC10), sub-action 51's death once its time is out (0x007AB461..
/// 0x007AB485): creator the death effect's creator (+0x40), no slot, no target field (the delivery,
/// `CCObject::RunEventScript` 0x00698960, makes it the creature).
pub fn finished(killer: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = killer;
    e
}

/// Part of `CCPlayer::RaiseEntryEvents` (0x0069DA70, 0x0069DB68) (the DEATH event it queues) for an entrant already
/// dead: the type alone, no creator, no slot, no target field.
pub fn entrant_dead() -> EventData {
    EventData::new(KIND)
}
