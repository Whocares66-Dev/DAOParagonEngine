//! Test helpers the interface command tests of several files share.

pub(crate) mod tests {

    use crate::scripting::value::Value;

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
    pub(crate) fn show_party_picker_gui(
        w: &mut crate::world::World,
        ops: Vec<crate::scripting::machine::Op>,
    ) -> (bool, Vec<Value>, Vec<String>) {
        use crate::scripting::commands::names::SHOW_PARTY_PICKER_GUI;
        use crate::scripting::machine::{Machine, Op, Script};
        let mut ops = ops;
        ops.push(Op::Action {
            command: SHOW_PARTY_PICKER_GUI,
            args: 0,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut functions = crate::scripting::delivery::functions(w);
        let ran = machine.run(&script, &mut functions).is_ok();
        let log = functions.game.take_printed();
        (ran, machine.stack().to_vec(), log)
    }

    pub(crate) fn string(s: &str) -> Value {
        Value::String(std::sync::Arc::from(s))
    }

    /// `command` run over the cells `cells` (the last on top) with one argument: the run's result and the stack it leaves.
    pub(crate) fn run_one_argument(command: u16, cells: &[Value]) -> (Result<(), String>, Vec<Value>) {
        run_one_argument_in(&mut crate::world::World::default(), command, cells)
    }

    /// [`run_one_argument`] over the world `w`, with no tables.
    pub(crate) fn run_one_argument_in(
        w: &mut crate::world::World,
        command: u16,
        cells: &[Value],
    ) -> (Result<(), String>, Vec<Value>) {
        use crate::scripting::machine::{Machine, Op, Script};
        use std::sync::Arc;
        let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
        ops.push(Op::Action { command, args: 1 });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let result = machine
            .run(&script, &mut crate::scripting::delivery::functions(w))
            .map_err(|e| e.to_string());
        (result, machine.stack().to_vec())
    }

    /// [`run_one_argument_in`] over the tables given.
    pub(crate) fn run_one_argument_over(
        w: &mut crate::world::World,
        tables: &dyn crate::world::game::Data,
        command: u16,
        cells: &[Value],
    ) -> (Result<(), String>, Vec<Value>) {
        use crate::scripting::machine::{Machine, Op, Script};
        use std::sync::Arc;
        let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
        ops.push(Op::Action { command, args: 1 });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut functions = crate::scripting::delivery::functions(w);
        functions.game.tables = Some(tables);
        let result = machine.run(&script, &mut functions).map_err(|e| e.to_string());
        (result, machine.stack().to_vec())
    }
}
