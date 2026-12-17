//! script.ldf's `EVENT_TYPE_MANA_STAM_DEPLETED`: a creature's mana or stamina fell from above 0 to 0 or below, queued
//! to it.

use crate::scripting::events::EventData;

/// Its type number (0x40).
pub const KIND: i32 = 64;

/// Part of `CCCreature::OnManaStaminaChanged` (0x006AFB90, 0x006AFC85..0x006AFC96) (the event it queues): creator the
/// creature, no slot, no target field.
pub fn depleted(creature: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = creature;
    e
}
