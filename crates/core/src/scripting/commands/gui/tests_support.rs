//! Test helpers the interface command tests of several files share.

pub(crate) mod tests {
    use crate::scripting::commands::names::SHOW_PARTY_PICKER_GUI;
    use crate::scripting::contract_tests::{Given, action, run_given};
    use crate::scripting::machine::Op;
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::world::World;
    use crate::world::game::Data;

    pub(crate) fn entry(name: &str, flag: bool, is_player: bool) -> crate::gui::BracketEntry {
        crate::gui::BracketEntry {
            name: name.to_owned(),
            flag,
            is_player,
        }
    }

    pub(crate) fn st(text: &str) -> Value {
        Value::String(text.into())
    }

    /// Runs `ops` then ShowPartyPickerGUI then `Retn` in `w`: whether the run succeeded, the stack left and the log.
    pub(crate) fn show_party_picker_gui(w: &mut World, mut ops: Vec<Op>) -> (bool, Vec<Value>, Vec<String>) {
        ops.extend([action(SHOW_PARTY_PICKER_GUI, 0), Op::Retn]);
        let ran = run_given(w, OBJECT_INVALID, ops, Given::default());
        (ran.ok(), ran.stack, ran.printed)
    }

    /// `command` run over the cells `cells` (the last on top) with one argument: the run's result and the stack it
    /// leaves.
    pub(crate) fn run_one_argument(command: u16, cells: &[Value]) -> (Result<(), String>, Vec<Value>) {
        run_one_argument_in(&mut World::default(), command, cells)
    }

    /// [`run_one_argument`] over the world `w`, with no tables.
    pub(crate) fn run_one_argument_in(
        w: &mut World,
        command: u16,
        cells: &[Value],
    ) -> (Result<(), String>, Vec<Value>) {
        run_cells(w, None, command, cells)
    }

    /// [`run_one_argument_in`] over the tables given.
    pub(crate) fn run_one_argument_over(
        w: &mut World,
        tables: &dyn Data,
        command: u16,
        cells: &[Value],
    ) -> (Result<(), String>, Vec<Value>) {
        run_cells(w, Some(tables), command, cells)
    }

    fn run_cells(
        w: &mut World,
        tables: Option<&dyn Data>,
        command: u16,
        cells: &[Value],
    ) -> (Result<(), String>, Vec<Value>) {
        let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
        ops.extend([action(command, 1), Op::Retn]);
        let given = Given {
            tables,
            ..Given::default()
        };
        let ran = run_given(w, OBJECT_INVALID, ops, given);
        (ran.result.map_err(|e| e.to_string()), ran.stack)
    }
}
