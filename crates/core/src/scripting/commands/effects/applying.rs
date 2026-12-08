//! The script commands' handlers that apply, remove and list the effects an object holds, each a slot of the exe's
//! `CVirtualMachineCommands` table.

mod apply;
mod query;
mod remove;

/// The type word of an effect array: the element type 3 (an effect) plus 0x50 (`ScriptArray::ScriptArray` 0x00A2E689).
pub(super) const EFFECTS: u8 = 0x53;

#[cfg(test)]
mod tests;
