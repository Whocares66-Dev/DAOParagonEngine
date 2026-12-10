//! script.ldf's `EVENT_TYPE_LOAD_TACTICS_PRESET`: a predefined tactics preset loaded on a party member.

use crate::game::data_arrays::{Int, Object};
use crate::scripting::events::EventData;

/// Its type number.
pub const KIND: i32 = 83;

/// The creature whose preset is loaded (`SetObject(0, ..)`).
pub const CREATURE: Object = Object::at(0);
/// The predefined preset id (`SetInteger(0, ..)`).
pub const PRESET: Int = Int::at(0);

/// `PartyTactics::SetPresetId` (0x007ADB40, 0x007ADC4E): creator the creature (target left unset for delivery),
/// object 0 the creature, int 0 the preset id.
pub fn set_preset_id(creature: u32, id: i32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = creature;
    e.data.set(CREATURE, creature);
    e.data.set(PRESET, id);
    e
}
