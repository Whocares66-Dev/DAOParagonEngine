//! script.ldf's `EVENT_TYPE_ABILITY_CAST_START`: a use begins, run at once on the caster with `ability_core`, which
//! takes the cost.

use crate::game::data_arrays::{Int, Object};
use crate::scripting::events::EventData;

/// Its type number (0x20).
pub const KIND: i32 = 32;

/// The ability (`SetInteger(0, ..)`).
pub const ABILITY: Int = Int::at(0);
/// The caster (`SetObject(0, ..)`).
pub const CASTER: Object = Object::at(0);
/// The item of an item ability (`AbilityType` 4, 0x007A757B), else none (`SetObject(1, ..)`).
pub const ITEM: Object = Object::at(1);
/// The use's target (`SetObject(2, ..)`).
pub const TARGET: Object = Object::at(2);

/// Part of `CSSubActionHandler::UseAbility` (0x007A7440, 0x007A75A9..0x007A75DF): sub-action 8's start event, creator
/// the caster, objects 0 to 2, int 0, and no vector. It sets no target field (the constructor's -1, 0x0069BAC0): the
/// delivery (`CCObject::DeliverEventScript` 0x006985F0) makes it the caster it runs on.
pub fn use_ability(caster: u32, ability: i32, item: u32, target: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = caster;
    e.data.set(CASTER, caster);
    e.data.set(ITEM, item);
    e.data.set(TARGET, target);
    e.data.set(ABILITY, ability);
    e
}
