//! An ability whose `abi_base.gda` `ProcessWithEvent` column names a script event id instead of queuing a command.

use crate::game::data_arrays::{Int, Object};
use crate::scripting::events::EventData;

/// The ability id (`SetInteger(0, ..)`).
pub const ABILITY: Int = Int::at(0);
/// The item providing the ability, or `OBJECT_INVALID` (`SetObject(0, ..)`).
pub const ITEM: Object = Object::at(0);

/// Part of `Orders::UseAbility` (0x007F6690): the `ProcessWithEvent != 0` branch's event, creator and target
/// `creature`, int 0 `ability`, object 0 `item`.
pub fn use_ability(kind: i32, creature: u32, ability: i32, item: u32) -> EventData {
    let mut e = EventData::for_self(kind, creature);
    e.data.set(ABILITY, ability);
    e.data.set(ITEM, item);
    e
}
