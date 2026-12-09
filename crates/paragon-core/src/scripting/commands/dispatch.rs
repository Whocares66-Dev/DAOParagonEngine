//! The VM host entry point and command coverage.

use super::{Functions, table};
use crate::scripting::machine::{Host, Machine};

/// Whether a script function is answered here as the exe answers it: its slot of the table ([`table::HANDLERS`]) holds
/// a handler, or it is one of the declared numbers whose slot the exe leaves null ([`table::NULL_SLOTS`]), which
/// `CVirtualMachineCommands::ExecuteCommand` (0x0064DD60) answers with -642 and [`Host::call`] with its `Err`. A number
/// whose handler is not ported is not here.
pub fn is_here(command: u16) -> bool {
    table::handler(command).is_some() || table::NULL_SLOTS.contains(&command)
}

impl Host for Functions<'_> {
    /// `CVirtualMachineCommands::ExecuteCommand` (0x0064DD60): the command's handler, taken from the table by the
    /// command's number ([`table::HANDLERS`], the exe's table of pointers at this+0xC), run with the call's argument
    /// count (CALL EDX at 0x0064DD81), its answer the script's. Neither the count nor a cell's type is looked at before
    /// the handler. A number whose slot is empty answers -642 before anything is popped (`JZ` at 0x0064DD76), and so
    /// does a number at or past the table's bound (`CMP EDX,0x35F / JGE` at 0x0064DD64): an `Err` here.
    fn call(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        if self.game.world.mod_hooks().has_script_interceptors() {
            let interceptors = self.game.world.mod_hooks().script_interceptors_snapshot();
            for interceptor in interceptors {
                match interceptor.on_call(self.game.world, m, command, args) {
                    crate::modding::ScriptCallDecision::Allow => {}
                    crate::modding::ScriptCallDecision::Handled => return Ok(()),
                    crate::modding::ScriptCallDecision::Block { pop_args, return_value } => {
                        for _ in 0..pop_args {
                            let _ = m.pop();
                        }
                        if let Some(val) = return_value {
                            m.push(val);
                        }
                        return Ok(());
                    }
                }
            }
        }
        match table::handler(command) {
            Some(handler) => handler(self, m, command, args),
            None => Err(format!(
                "script function {command} has no handler (-642): the script aborts"
            )),
        }
    }
}
