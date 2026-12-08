//! Writes to existing script variable records.

use super::VarTable;

/// A local variable set as the backends' setters do (`FindOrCreateVariable` 0x00703BF0 with create 0): the name's
/// record must already be there, made by the object's template, area or campaign file, or a load; a name the table
/// lacks is left alone. A variable of the five saved types goes in as a setter's store (the changed byte set,
/// [`crate::world::state::script_variables::Vars`]); an event, effect or command variable is not saved.
pub(crate) fn store<T, V: VarTable<T>>(vars: &mut V, name: String, value: T) {
    if vars.has(&name) {
        vars.put(name, value);
    }
}

impl<T> VarTable<T> for std::collections::HashMap<String, T> {
    fn has(&self, name: &str) -> bool {
        self.contains_key(name)
    }
    fn put(&mut self, name: String, value: T) {
        self.insert(name, value);
    }
}

impl<T> VarTable<T> for crate::world::state::script_variables::Vars<T> {
    fn has(&self, name: &str) -> bool {
        self.contains_key(name)
    }
    fn put(&mut self, name: String, value: T) {
        self.insert(name, value);
    }
}
