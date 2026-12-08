//! The follower script commands' handlers (a follower's state, sub-state, lock, approval, the non-party followers, the
//! would-be location), each a slot of the exe's `CVirtualMachineCommands` table.

mod approval;
mod formation;
mod membership;
mod state;

#[cfg(test)]
mod tests;

use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;

impl Functions<'_> {
    fn party_object_int(&mut self, m: &mut Machine, read: impl FnOnce(&mut Self, u32) -> i32) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = if self.has_party() { read(self, o) } else { 0 };
        m.push(Value::Int(v));
        Ok(())
    }

    fn party_object_set_int(&mut self, m: &mut Machine, write: impl FnOnce(&mut Self, u32, i32)) -> Result<(), String> {
        let o = m.pop_object()?;
        let v = m.pop_int()?;
        if self.has_party() {
            write(self, o, v);
        }
        Ok(())
    }
}
