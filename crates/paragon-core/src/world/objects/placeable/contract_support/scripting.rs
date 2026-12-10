//! Script command execution and event queue reads for contract tests.

use crate::scripting::commands::Functions;
use crate::scripting::events::{EventData, Scripts};
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::Value;
use crate::world::World;
use crate::world::game::Data;
use std::sync::Arc;

/// A call into the game over `w`, with the game's data `data` and, where given, its scripts.
pub(crate) fn functions<'a>(
    w: &'a mut World,
    data: &'a dyn Data,
    scripts: Option<&'a mut dyn Scripts>,
) -> Functions<'a> {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = data;
    f.game.scripts = scripts;
    f
}

/// A script that pushes `args` (the first on top), calls `command` on them and returns.
fn command_script(command: u16, args: &[Value]) -> Arc<Script> {
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    Arc::new(Script::assemble("contract", ops))
}

/// Script command `command` run by `caller` with `args` (the first on top) in the call `f`, as a script's ACTION runs
/// it; what it left on the stack.
pub(crate) fn run_command(f: &mut Functions<'_>, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
    let mut machine = Machine::default();
    machine.caller = caller;
    machine.run(&command_script(command, args), f).unwrap();
    machine.stack().to_vec()
}

/// Whether script command `command` run by `caller` with `args` in the call `f` fails the script.
pub(crate) fn command_fails(f: &mut Functions<'_>, caller: u32, command: u16, args: &[Value]) -> bool {
    let mut machine = Machine::default();
    machine.caller = caller;
    machine.run(&command_script(command, args), f).is_err()
}

/// Script command `command` run by `caller` with `args`, with the tables `data` where given (none loaded otherwise) and
/// no scripts; what it left on the stack.
pub(crate) fn call_with(
    w: &mut World,
    data: Option<&dyn Data>,
    caller: u32,
    command: u16,
    args: &[Value],
) -> Vec<Value> {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = data.unwrap_or(&crate::game::NO_TABLES);
    run_command(&mut f, caller, command, args)
}

/// The events due to anyone, taken, of `kind`, in the order queued.
pub(crate) fn events(w: &mut World, kind: i32) -> Vec<EventData> {
    w.take_due_for_test()
        .into_iter()
        .map(|(_, e)| e)
        .filter(|e| e.kind == kind)
        .collect()
}

/// The events of `kind` queued and not yet due or taken, in the order queued.
pub(crate) fn queued(w: &World, kind: i32) -> Vec<EventData> {
    w.event_queue()
        .0
        .iter()
        .filter(|q| q.1.event.kind == kind)
        .map(|q| q.1.event.clone())
        .collect()
}

/// A call into the game with no rules loaded (`g_rules` null): no tables and no scripts.
pub(crate) fn no_rules(w: &mut World) -> Functions<'_> {
    crate::scripting::delivery::functions(w)
}

/// The objects the SPAWN events queued go to.
pub(crate) fn spawns(w: &World) -> Vec<u32> {
    w.pending_events()
        .iter()
        .filter(|(_, q)| q.event.kind == 3)
        .map(|(to, _)| *to)
        .collect()
}
