//! Shared argument decoding for object property commands.

use super::{Functions, names};
use crate::scripting::machine::Machine;

/// The commands `ScriptCommand::GetObjectProperty` (0x00668A20) serves, registered by `InitializeCommands`
/// (0x00675210): one handler that pops for them all ([`Functions::pop_object_property`]) and then switches on the
/// number.
pub(crate) const OBJECT_PROPERTY_GETTERS: [u16; 19] = [
    names::GET_OBJECT_ACTIVE,
    names::GET_WEAPONS_UNSHEATHED_STATUS,
    names::IS_PERCEIVING_HOSTILES,
    names::IS_PARTY_PERCEIVING_HOSTILES,
    names::GET_ITEM_ABILITY_ID,
    names::GET_EFFECTS_FLAGS,
    names::IS_ITEM_DROPPABLE,
    names::HAS_DEATH_EFFECT,
    names::GET_AOE_FLAGS,
    names::GET_WEAPON_STYLE,
    names::GET_ITEM_UNIQUE,
    names::GET_TRAP_DETECTION_DIFFICULTY,
    names::GET_TRAP_DISARM_DIFFICULTY,
    names::GET_ABILITY_COUNT,
    names::IS_ITEM_STEALABLE,
    names::GET_ITEM_DAMAGED,
    names::GET_OBJECT_INTERACTIVE,
    names::GET_STEALTH_ENABLED,
    names::GET_CREATURE_CAN_BE_TRACKED,
];

/// The commands `ScriptCommand::SetObjectProperty` (0x0066BE50) serves: one handler that pops for them all
/// ([`Functions::pop_object_property_value`]) and then switches on the number.
pub(crate) const OBJECT_PROPERTY_SETTERS: [u16; 15] = [
    names::SET_ITEM_DROPPABLE,
    names::SET_QUICKSLOT_BAR,
    names::LOCK_QUICKSLOT_BAR,
    names::CLEAR_CREATURE_PROPERTIES,
    names::SET_AOE_FLAGS,
    names::SET_CREATURE_IS_STATUE,
    names::SET_CREATURE_IS_GHOST,
    names::SET_ITEM_DAMAGED,
    names::SET_OBJECT_INTERACTIVE,
    names::SET_BODYBAG_DECAY_DELAY,
    names::SET_STEALTH_ENABLED,
    names::SET_CREATURE_CAN_BE_TRACKED,
    names::SET_LOOK_AT_ENABLED,
    names::SET_CAN_USE_ITEM,
    names::SET_PHYSICS_CONTROLLER,
];

impl Functions<'_> {
    /// The pops of `ScriptCommand::GetObjectProperty` (0x00668A20), made once before its switch for every command it
    /// serves ([`OBJECT_PROPERTY_GETTERS`]): the object; an integer for more than 1 argument and another for more than
    /// 2, each -1 where the call is shorter.
    pub(crate) fn pop_object_property(m: &mut Machine, args: u8) -> Result<(u32, i32, i32), String> {
        let object = m.pop_object()?;
        let first = if args > 1 { m.pop_int()? } else { -1 };
        let second = if args > 2 { m.pop_int()? } else { -1 };
        Ok((object, first, second))
    }

    /// The pops of `ScriptCommand::SetObjectProperty` (0x0066BE50), made once before its switch for every command it
    /// serves ([`OBJECT_PROPERTY_SETTERS`]): the object, and the value for more than 1 argument, 0 where the call is
    /// shorter.
    pub(crate) fn pop_object_property_value(m: &mut Machine, args: u8) -> Result<(u32, i32), String> {
        let object = m.pop_object()?;
        let value = if args > 1 { m.pop_int()? } else { 0 };
        Ok((object, value))
    }

    /// Only `GetObjectProperty` consumes extra integers in a handler shared with ordinary getters.
    pub(super) fn pop_getter_object(m: &mut Machine, command: u16, args: u8) -> Result<u32, String> {
        if OBJECT_PROPERTY_GETTERS.contains(&command) {
            Ok(Self::pop_object_property(m, args)?.0)
        } else {
            m.pop_object()
        }
    }

    /// Only `SetObjectProperty` lets a short count omit the value.
    pub(super) fn pop_setter_arguments(m: &mut Machine, command: u16, args: u8) -> Result<(u32, i32), String> {
        if OBJECT_PROPERTY_SETTERS.contains(&command) {
            Self::pop_object_property_value(m, args)
        } else {
            Ok((m.pop_object()?, m.pop_int()?))
        }
    }
}
