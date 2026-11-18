//! Test helpers the scripting command tests of several files share.

pub(crate) mod tests {
    use crate::scripting::commands::EVENT;
    use crate::scripting::commands::names::{
        DEPRECATED_EXECUTE_SCRIPT, EVENT as EVENT_COMMAND, GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_TYPE,
        HANDLE_EVENT, INT_TO_STRING, PRINT_OBJECT, PRINT_STRING,
    };
    use crate::scripting::commands::names::{GET_EVENT_FLOAT, SET_EVENT_FLOAT, SET_EVENT_STRING};
    use crate::scripting::events::{EventData, Scripts};
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::{Engine, Value};
    use crate::world::World;
    use crate::world::state::engine_structures::EngineData;
    use std::sync::Arc;

    pub(crate) fn s(text: &str) -> Op {
        Op::Const(Value::String(Arc::from(text)))
    }

    /// A resource constant, as the exe's `StackPopResource` (0x00A2F5F0) wants where a command takes a resource.
    pub(crate) fn r(text: &str) -> Op {
        Op::Const(Value::Resource(Arc::from(text)))
    }

    pub(crate) fn string(t: &str) -> Vec<Value> {
        vec![Value::String(Arc::from(t))]
    }

    pub(crate) fn with_objects(objects: &[u32]) -> EventData {
        let mut e = EventData::new(5);
        e.objects = objects.to_vec();
        e
    }

    /// Runs `SetEventString(start, index, value)` and answers the event it pushes back.
    pub(crate) fn set_event_string(start: EventData, index: i32, value: &str) -> EventData {
        let mut world = World::default();
        let id = world.keep(EngineData::Event(start));
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                s(value),
                Op::Const(Value::Int(index)),
                Op::Const(Value::Engine(Engine { kind: EVENT, id })),
                Op::Action {
                    command: SET_EVENT_STRING,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine
            .run(&script, &mut crate::scripting::delivery::functions(&mut world))
            .unwrap();
        let [Value::Engine(Engine { id, .. })] = machine.stack() else {
            panic!("one event pushed: {:?}", machine.stack());
        };
        match world.engine(*id) {
            Some(EngineData::Event(e)) => e.clone(),
            other => panic!("no event: {other:?}"),
        }
    }

    pub(crate) fn with_strings(strings: &[&str]) -> EventData {
        let mut e = EventData::new(5);
        e.strings = strings.iter().map(|s| s.to_string()).collect();
        e
    }

    /// Scripts by name, from a table.
    pub(crate) struct Table(pub(crate) std::collections::HashMap<String, Arc<Script>>);

    impl Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(name).cloned()
        }
    }

    pub(crate) fn st(text: &str) -> Value {
        Value::String(Arc::from(text))
    }

    /// Runs `ops` with `caller` as OBJECT_SELF and answers the stack it leaves.
    pub(crate) fn run_ops(world: &mut World, caller: u32, ops: Vec<Op>) -> Vec<Value> {
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        machine
            .run(&script, &mut crate::scripting::delivery::functions(world))
            .unwrap();
        machine.stack().to_vec()
    }

    /// A script printing its event's type and creator.
    pub(crate) fn printer(name: &str) -> Script {
        Script::assemble(
            name,
            vec![
                Op::Const(Value::Int(0)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_TYPE,
                    args: 1,
                },
                Op::Action {
                    command: INT_TO_STRING,
                    args: 1,
                },
                s(name),
                Op::Add(crate::scripting::machine::Pair::StringString),
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(0)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_CREATOR,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_OBJECT,
                    args: 2,
                },
                Op::Retn,
            ],
        )
    }

    pub(crate) fn table(names: &[&str]) -> Table {
        Table(names.iter().map(|&n| (n.to_owned(), Arc::new(printer(n)))).collect())
    }

    /// `HandleEvent(Event(1001), R"<name>")` (121), then a print of "after": the script run with
    /// OBJECT_SELF `caller`, and what it printed.
    pub(crate) fn handle_then_print(world: &mut World, scripts: &mut Table, caller: u32, name: &str) -> Vec<String> {
        let script = Script::assemble(
            "denar_core",
            vec![
                Op::Const(Value::Resource(Arc::from(name))),
                Op::Const(Value::Int(1001)),
                Op::Action {
                    command: EVENT_COMMAND,
                    args: 1,
                },
                Op::Action {
                    command: HANDLE_EVENT,
                    args: 2,
                },
                Op::Const(Value::Int(0)),
                s("after"),
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        let mut machine = Machine::default();
        machine.caller = caller;
        let mut functions = crate::scripting::delivery::functions(world);
        functions.game.scripts = Some(scripts);
        machine.run(&Arc::new(script), &mut functions).unwrap();
        functions.game.take_printed()
    }

    /// `Deprecated_ExecuteScript(name, target)` (0x00653DE0) with these cells, the name's on top, then a print of "after".
    pub(crate) fn execute_then_print(target: Value, name: Value) -> Arc<Script> {
        Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(target),
                Op::Const(name),
                Op::Action {
                    command: DEPRECATED_EXECUTE_SCRIPT,
                    args: 2,
                },
                Op::Const(Value::Int(0)),
                s("after"),
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        ))
    }

    /// SetEventFloat (0x006508F0, through `CDataArrays::SetFloat` 0x00A5B7D0) of `value` at `index` on `ev`: the event it
    /// answers, and its floats.
    pub(crate) fn set_event_float(w: &mut World, ev: Value, index: i32, value: f32) -> (Value, Vec<f32>) {
        let out =
            crate::game::combat::tests::call(w, 0, SET_EVENT_FLOAT, &[ev, Value::Int(index), Value::Float(value)]);
        let ev = out[0].clone();
        let floats = match ev {
            Value::Engine(Engine { id, .. }) => match w.engine(id) {
                Some(EngineData::Event(e)) => e.floats.clone(),
                other => panic!("{other:?}"),
            },
            ref other => panic!("{other:?}"),
        };
        (ev, floats)
    }

    /// GetEventFloat (0x00650860) of `ev` at `index`.
    pub(crate) fn get_event_float(w: &mut World, ev: &Value, index: i32) -> Value {
        crate::game::combat::tests::call(w, 0, GET_EVENT_FLOAT, &[ev.clone(), Value::Int(index)]).remove(0)
    }
}

pub(crate) mod script_command_tests {
    use crate::scripting::commands::names::{FLOAT_TO_INT, INT_TO_STRING};
    use crate::scripting::machine::{Machine, Op, Script};
    use crate::scripting::value::Value;
    use crate::world::World;
    use crate::world::game::Data;
    use std::sync::Arc;
    // The event commands' tests (GetEventInteger 0x00650740, SetEventInteger 0x006507C0, GetEventFloat 0x00650860).
    use crate::scripting::commands::EVENT;
    use crate::scripting::commands::names::{GET_EVENT_INTEGER, SET_EVENT_INTEGER};
    use crate::scripting::events::EventData;
    use crate::scripting::value::Engine;
    use crate::world::state::engine_structures::EngineData;

    pub(crate) fn text(t: &str) -> Value {
        Value::String(Arc::from(t))
    }

    /// A host that says every object's locals are declared before a script runs (as the exe's template loader does).
    pub(crate) struct Declared;

    impl Data for Declared {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn locals_declared_first(&self) -> bool {
            true
        }
    }

    /// A script command run by `caller`: what it leaves on the stack.
    pub(crate) fn run_command(world: &mut World, caller: u32, ops: Vec<Op>) -> Vec<Value> {
        let mut ops = ops;
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        let mut functions = crate::scripting::delivery::functions(world);
        machine.run(&script, &mut functions).unwrap();
        machine.stack().to_vec()
    }

    /// Runs `GetEventInteger(event, index)` (0x00650740) with the two cells pushed as given, the event's on top: the run's
    /// answer and what it leaves on the stack.
    pub(crate) fn get_event_integer(
        world: &mut World,
        event: Value,
        index: Value,
    ) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(index),
                Op::Const(event),
                Op::Action {
                    command: GET_EVENT_INTEGER,
                    args: 2,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut crate::scripting::delivery::functions(world))?;
        Ok(machine.stack().to_vec())
    }

    pub(crate) fn kept_event(world: &mut World, ints: Vec<i32>) -> Value {
        let mut e = EventData::new(1);
        e.ints = ints;
        let id = world.keep(EngineData::Event(e));
        Value::Engine(Engine { kind: EVENT, id })
    }

    /// Runs `SetEventInteger(event, index, value)` (0x006507C0) with the three cells pushed as given, the event's on top:
    /// the run's answer and what it leaves on the stack.
    pub(crate) fn set_event_integer(
        world: &mut World,
        event: Value,
        index: Value,
        value: Value,
    ) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(value),
                Op::Const(index),
                Op::Const(event),
                Op::Action {
                    command: SET_EVENT_INTEGER,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut crate::scripting::delivery::functions(world))?;
        Ok(machine.stack().to_vec())
    }

    /// The event a handle stands for, `None` for the null one.
    pub(crate) fn event_of(world: &World, v: &Value) -> Option<EventData> {
        let Value::Engine(Engine { kind: EVENT, id }) = v else {
            panic!("not an event: {v:?}")
        };
        match world.engine(*id) {
            Some(EngineData::Event(e)) => Some(e.clone()),
            _ => None,
        }
    }

    /// Runs `command` with `cells` pushed (the last on top) and the count the instruction carries.
    pub(crate) fn run_action(
        command: u16,
        cells: Vec<Value>,
        count: u8,
    ) -> (Result<(), String>, Vec<Value>, Vec<String>) {
        let mut world = World::default();
        let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        ops.push(Op::Action { command, args: count });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut functions = crate::scripting::delivery::functions(&mut world);
        let result = machine.run(&script, &mut functions).map_err(|e| e.to_string());
        let log = functions.game.printed().to_vec();
        (result, machine.stack().to_vec(), log)
    }

    pub(crate) fn float_of(command: u16, cells: Vec<Value>, count: u8) -> f32 {
        let (result, stack, _) = run_action(command, cells, count);
        result.unwrap();
        match stack.as_slice() {
            [Value::Float(f)] => *f,
            other => panic!("{other:?}"),
        }
    }

    /// Runs FloatToInt on `f`, answering the int it leaves alone on the stack.
    pub(crate) fn float_to_int(f: f32) -> i32 {
        let (result, stack, _) = run_action(FLOAT_TO_INT, vec![Value::Float(f)], 1);
        result.unwrap();
        match stack.as_slice() {
            [Value::Int(i)] => *i,
            other => panic!("{other:?}"),
        }
    }

    /// Runs IntToString on `i`, answering the stack it leaves.
    pub(crate) fn int_to_string(i: i32) -> Vec<Value> {
        let (result, stack, _) = run_action(INT_TO_STRING, vec![Value::Int(i)], 1);
        result.unwrap();
        stack
    }
}
