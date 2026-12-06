//! Test helpers the scripting command tests of several files share.

pub(crate) mod tests {
    use crate::scripting::events::Scripts;
    use crate::scripting::machine::Script;
    use std::sync::Arc;

    /// Scripts by name, from a table.
    pub(crate) struct Table(pub(crate) std::collections::HashMap<String, Arc<Script>>);

    impl Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(name).cloned()
        }
    }
}

pub(crate) mod script_command_tests {
    use crate::scripting::machine::{Machine, Op, Script};
    use crate::scripting::value::Value;
    use crate::world::World;
    use std::sync::Arc;

    pub(crate) fn text(t: &str) -> Value {
        Value::String(Arc::from(t))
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
}
