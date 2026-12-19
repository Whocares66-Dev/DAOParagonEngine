//! Writes to existing script variable records.

use super::VarTable;

impl<T> VarTable<T> for std::collections::HashMap<String, T> {
    fn set_existing(&mut self, name: &str, value: T) {
        if let Some(slot) = self.get_mut(name) {
            *slot = value;
        }
    }
}

impl<T> VarTable<T> for crate::world::state::script_variables::Vars<T> {
    fn set_existing(&mut self, name: &str, value: T) {
        if let Some(slot) = self.get_mut(name) {
            *slot = value;
        }
    }
}
