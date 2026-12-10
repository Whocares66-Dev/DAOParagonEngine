use super::Data;
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::Value;
use crate::world::World;
use std::sync::Arc;

/// `command` run with `args` arguments by a script that pushes `cells` (the first at the bottom, the last the first
/// popped), over `world` with `tables` the host's: whether the run ended without an error, the stack it leaves (a
/// failed run's goes back to where it began) and the lines it logged.
pub(super) fn script_run_logged(
    world: &mut World,
    tables: Option<&dyn Data>,
    command: u16,
    cells: &[Value],
    args: u8,
) -> (bool, Vec<Value>, Vec<String>) {
    let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
    ops.extend([Op::Action { command, args }, Op::Retn]);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut f = crate::scripting::delivery::functions(world);
    f.game.tables = tables.unwrap_or(&crate::game::NO_TABLES);
    let run = machine.run(&script, &mut f).is_ok();
    (run, machine.stack().to_vec(), f.game.printed().to_vec())
}

/// [`script_run_logged`] without the log.
pub(super) fn script_run(
    world: &mut World,
    tables: Option<&dyn Data>,
    command: u16,
    cells: &[Value],
    args: u8,
) -> (bool, Vec<Value>) {
    let (run, stack, _) = script_run_logged(world, tables, command, cells, args);
    (run, stack)
}

pub(super) fn text(s: &str) -> Value {
    Value::String(Arc::from(s))
}

pub(super) fn resource(t: &str) -> Value {
    Value::Resource(Arc::from(t))
}
