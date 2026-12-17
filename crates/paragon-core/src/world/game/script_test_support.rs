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

/// Failed typed pops keep the mismatched cell (0x00A2F3C0, 0x00A2F410, 0x00A2F4C0, 0x00A2F6D0).
/// Inspect the handler stack before the script abort unwinds it (0x00A31D00).
#[track_caller]
pub(super) fn assert_pop_failure(
    world: &mut World,
    tables: Option<&dyn Data>,
    command: u16,
    cells: &[Value],
    remaining: usize,
) {
    let args = cells.len() as u8;
    let mut stack = vec![Value::Int(7)];
    stack.extend_from_slice(cells);
    let (result, after) = crate::game::party::tests_support::run_with(world, tables, command, &stack, args);
    assert!(result.is_err(), "{command} {cells:?}");
    assert_eq!(after, &stack[..=remaining], "{command} {cells:?}");
    assert_eq!(script_run(world, tables, command, &stack, args), (false, vec![]));
}

pub(super) fn text(s: &str) -> Value {
    Value::String(Arc::from(s))
}

pub(super) fn resource(t: &str) -> Value {
    Value::Resource(Arc::from(t))
}
