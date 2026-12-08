//! script.ldf's `EVENT_TYPE_ENTER`: an object entered the module, an area or an area of effect, queued to the one
//! entered. The player's hero entering the module is declared here; the area's and the area of effect's ENTER keep
//! their own raise sites in their areas.

use crate::scripting::events::EventData;

/// Its type number.
pub const KIND: i32 = 8;

/// `CCPlayer::RaiseEntryEvents` (0x0069DA70, 0x0069DAE9..0x0069DAF8): creator the entering creature, no slot, no target
/// field.
pub fn player_entry(creature: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = creature;
    e
}
