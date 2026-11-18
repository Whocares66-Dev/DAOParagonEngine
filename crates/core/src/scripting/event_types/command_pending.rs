//! script.ldf's `EVENT_TYPE_COMMAND_PENDING`: a command reached its pending step, run at once on its owner's script,
//! whose answer (`SetCommandResult`) the step reads back.

use crate::game::data_arrays::{Int, Object, Vector};
use crate::math::Vec3;
use crate::scripting::events::EventData;

/// Its type number (0x23).
pub const KIND: i32 = 35;

/// The command's type (`SetInteger(0, ..)`): an attack's 1 (`SignalAttackPending` 0x006A4000), a use's 25.
pub const COMMAND: Int = Int::at(0);
/// The ability used (`SetInteger(1, ..)`), or an attack's 1 (0x006A4000 sets it to 1).
pub const ABILITY: Int = Int::at(1);
/// The command's owner (`SetObject(0, ..)`).
pub const COMMANDER: Object = Object::at(0);
/// The command's target (`SetObject(1, ..)`); a modal ability's switch off names its owner again (0x006B9970).
pub const TARGET: Object = Object::at(1);
/// The item of an item ability's use, else none (`SetObject(2, ..)`, 0x007A83F0).
pub const ITEM: Object = Object::at(2);
/// The place the use's start wrote in its step's vector 0 (`SetVector(0, ..)` at 0x007A8523).
pub const AT: Vector = Vector::at(0);

/// `CCCreature::SignalAttackPending` (0x006A4000), called by `CSSubActionHandler::Swing` (0x007A8949) and inline in
/// `ShotPending` (0x007A6490): creator the attacker, ints 0 and 1 both 1, objects 0 and 1 the attacker and the target.
/// It sets no target field (the constructor's -1, 0x0069BAC0), which the delivery makes the attacker.
pub fn attack(attacker: u32, target: u32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = attacker;
    e.data.set(COMMAND, crate::game::commands::ATTACK);
    e.data.set(ABILITY, 1);
    e.data.set(COMMANDER, attacker);
    e.data.set(TARGET, target);
    e
}

/// Sub-action 50 of a use (`CSSubActionHandler::UseAbilityPending` 0x007A83F0, 0x007A84EE..0x007A8557): creator the
/// caster, int 0 the use's type and 1 the ability, vector 0 the step's place, objects the caster, the target and the
/// item. It sets no target field: the delivery (`CCObject::RunEventScript` 0x00698960, `DeliverEventScript`
/// 0x006985F0) makes it the caster it runs on.
pub fn ability(caster: u32, ability: i32, target: u32, item: u32, at: Vec3) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = caster;
    e.data.set(COMMAND, crate::game::commands::USE_ABILITY);
    e.data.set(ABILITY, ability);
    e.data.set(AT, at);
    e.data.set(COMMANDER, caster);
    e.data.set(TARGET, target);
    e.data.set(ITEM, item);
    e
}

/// A modal ability switched off by its owner's scripts (`CCCreature::SwitchModalAbilityOff` 0x006B9970): creator the
/// creature, int 0 the use's type and 1 the ability, objects 0 and 1 the creature; no target field.
pub fn modal_off(creature: u32, ability: i32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = creature;
    e.data.set(COMMAND, crate::game::commands::USE_ABILITY);
    e.data.set(ABILITY, ability);
    e.data.set(COMMANDER, creature);
    e.data.set(TARGET, creature);
    e
}
