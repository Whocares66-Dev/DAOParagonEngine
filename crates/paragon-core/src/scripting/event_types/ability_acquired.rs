//! script.ldf's `EVENT_TYPE_ABILITY_ACQUIRED`: an item ability given to or taken from a creature.

use crate::game::data_arrays::{Int, Object};
use crate::scripting::events::EventData;

/// Its type number.
pub const KIND: i32 = 73;

/// Whether the ability was acquired (1) or lost (-1) (`SetInteger(0, ..)`).
pub const SIGN: Int = Int::at(0);
/// The ability id (`SetInteger(1, ..)`).
pub const ABILITY: Int = Int::at(1);
/// The creature (`SetObject(0, ..)`).
pub const CREATURE: Object = Object::at(0);
/// The item providing the ability (`SetObject(1, ..)`).
pub const ITEM: Object = Object::at(1);

/// `CCCreatureStats::QueueAbilityAcquiredEvent` (0x0071A450): creator and target the creature, objects the creature
/// and item, ints `sign` and `ability`.
pub fn item_ability(creature: u32, sign: i32, ability: i32, item: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = creature;
    e.target = creature;
    e.data.set(CREATURE, creature);
    e.data.set(ITEM, item);
    e.data.set(SIGN, sign);
    e.data.set(ABILITY, ability);
    e
}
