//! The script commands' table: a command's number to its handler, as the exe keeps it.
//!
//! `CVirtualMachineCommands::InitializeCommands` (0x00675210) registers each number's handler once, into a table of
//! pointers (this+0xC) that `ExecuteCommand` (0x0064DD60) indexes by the number. [`HANDLERS`] is that table: one
//! array, indexed by command number, with registrations grouped by number range. The implementations live in the
//! command family modules. A slot's closure says what its handler reads of the call: the machine alone, or also the command's
//! number (a handler the exe registers for several numbers switches on it) or the call's argument count (a handler
//! that tests the count pops by it).
//!
//! An empty slot is a number with no handler: one the exe registers a null function for or none at all, or one
//! whose handler is not ported. The caller answers both as `ExecuteCommand` answers its null slot, -642 with nothing
//! popped.

use crate::scripting::commands::Functions;
use crate::scripting::commands::names as n;
use crate::scripting::machine::Machine;

/// A command's handler: the functions over the world, the machine whose stack holds the arguments, the command's
/// number and the call's argument count.
pub(crate) type Handler = fn(&mut Functions<'_>, &mut Machine, u16, u8) -> Result<(), String>;

/// `CVirtualMachineCommands::IgnoreString` (0x0064E450) silently consumes one string.
fn ignore_string(_: &mut Functions<'_>, machine: &mut Machine, _: u16, _: u8) -> Result<(), String> {
    machine.pop_string().map(drop)
}

/// The table's length: one past the last number the exe registers (`CMP EDX,0x35F / JGE` at 0x0064DD64; 862 is
/// IsPackageLoaded).
pub(crate) const COMMANDS: usize = 0x35F;

/// The numbers script.ldf declares whose slot the exe leaves null (`InitializeCommands` registers a null function for
/// them): GetLocalItemProperty, SetLocalItemProperty, SetMapPatchState, GetMapPatchState and SetDead. A script that
/// calls one aborts (-642), here as there: their slots in [`HANDLERS`] are empty, and no handler is owed for them.
pub(crate) const NULL_SLOTS: [u16; 5] = [
    n::GET_LOCAL_ITEM_PROPERTY,
    n::SET_LOCAL_ITEM_PROPERTY,
    n::SET_MAP_PATCH_STATE,
    n::GET_MAP_PATCH_STATE,
    n::SET_DEAD,
];

// The closure lets the handler accept Functions with any world lifetime.
macro_rules! full_handler {
    ($method:ident) => {
        |functions, machine, command, args| functions.$method(machine, command, args)
    };
}
mod ids_000_199;
mod ids_200_399;
mod ids_400_599;
mod ids_600_799;
mod ids_800_862;

/// The table, indexed by the command's number.
pub(crate) static HANDLERS: [Option<Handler>; COMMANDS] = {
    let mut handlers = [None; COMMANDS];
    ids_000_199::register(&mut handlers);
    ids_200_399::register(&mut handlers);
    ids_400_599::register(&mut handlers);
    ids_600_799::register(&mut handlers);
    ids_800_862::register(&mut handlers);
    handlers
};

pub(super) fn handler(command: u16) -> Option<Handler> {
    HANDLERS.get(usize::from(command)).copied().flatten()
}
