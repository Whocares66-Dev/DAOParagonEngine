//! The local variable script commands' handlers (GetLocalInt to SetLocalObject, GetLocalEvent, SetLocalEvent), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::names::{
    GET_LOCAL_FLOAT, GET_LOCAL_INT, GET_LOCAL_STRING, SET_LOCAL_FLOAT, SET_LOCAL_INT, SET_LOCAL_OBJECT,
    SET_LOCAL_STRING,
};
use crate::scripting::commands::{EVENT, Functions, store, text};
use crate::scripting::events::EventData;
use crate::scripting::machine::Machine;
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};

impl Functions<'_> {
    // GetLocalInt 0x00655FA0, GetLocalFloat 0x00656290, GetLocalString 0x00656590, GetLocalObject 0x006568D0: handler (DAOLib dev/script_commands)
    /// The handler of `GET_LOCAL_INT | GET_LOCAL_FLOAT | GET_LOCAL_STRING | GET_LOCAL_OBJECT`.
    pub(in crate::scripting::commands) fn get_local_int(
        &mut self,
        m: &mut Machine,
        command: u16,
    ) -> Result<(), String> {
        // ForScript_GetLocalInt (0x00702E90), Float (0x00702EC0), String (0x00702EF0), Object (0x00702FB0): the
        // type's own table, so one name can be an int and a float apart; the type's default on a miss, a
        // destroyed object's stored id returned as it is.
        let object = m.pop_object()?;
        let name = m.pop_string()?;
        // The table (GETLOCALINT 0x00655FA0, the other three alike): an area's (type byte 4, slot 8's +0x260,
        // 0x00656056), the module's (3, slot 0x1C's +0x394, 0x0065606B), else slot 0x18's +0x2E0, which the party,
        // a world map and a pin do not answer (0x00656085): no table, the type's default whatever was stored.
        let locals = self
            .game
            .world
            .get(object)
            .filter(|o| o.kind.has_script_state())
            .map(|o| &o.locals);
        m.push(match command {
            GET_LOCAL_INT => Value::Int(locals.and_then(|l| l.ints.get(&*name)).copied().unwrap_or(0)),
            GET_LOCAL_FLOAT => Value::Float(locals.and_then(|l| l.floats.get(&*name)).copied().unwrap_or(0.0)),
            GET_LOCAL_STRING => text(locals.and_then(|l| l.strings.get(&*name)).cloned().unwrap_or_default()),
            _ => Value::Object(
                locals
                    .and_then(|l| l.objects.get(&*name))
                    .copied()
                    .unwrap_or(OBJECT_INVALID),
            ),
        });
        Ok(())
    }

    // SetLocalInt 0x00656120, SetLocalFloat 0x00656420, SetLocalString 0x00656750, SetLocalObject 0x00656A50: handler (DAOLib dev/script_commands)
    /// The handler of `SET_LOCAL_INT | SET_LOCAL_FLOAT | SET_LOCAL_STRING | SET_LOCAL_OBJECT`.
    pub(in crate::scripting::commands) fn set_local_int(
        &mut self,
        m: &mut Machine,
        command: u16,
    ) -> Result<(), String> {
        // ForScript_SetLocalInt (0x00703DB0), Float (0x00703DF0), String (0x00703E30), Object (0x00703E70): the
        // handler asks for no creation (`create` 0), so a name the object's template did not declare under this
        // type, which makes FindOrCreateVariable answer null (the `JZ` at 0x00703E03 then writes nothing), is left alone (DAOLib dev/script_commands/vars.md). That holds where the host says its objects'
        // locals are declared first (`Data::locals_declared_first`); until then a set makes the name.
        let declared_first = self.game.tables.is_some_and(|d| d.locals_declared_first());
        let object = m.pop_object()?;
        let name = m.pop_string()?.to_string();
        // The value's typed pop comes before the object is looked up (SETLOCALINT 0x00656120: StackPopInteger at
        // 0x006561C5, GetGameObjectById at 0x006561D9; the other three alike): a value of the wrong type fails
        // the script whatever the object.
        let value = match (command, m.pop()?) {
            (SET_LOCAL_INT, v @ Value::Int(_))
            | (SET_LOCAL_FLOAT, v @ Value::Float(_))
            | (SET_LOCAL_STRING, v @ Value::String(_))
            | (SET_LOCAL_OBJECT, v @ Value::Object(_)) => v,
            (_, v) => return Err(format!("SetLocal ({command}) given {v:?}")),
        };
        // The table as the getters find it (0x006561E7-0x0065621F): an area's, the module's, else slot 0x18's,
        // which the party, a world map and a pin do not answer (`JZ` at 0x00656214): nothing is written.
        if let Some(o) = self.game.world.get_mut(object).filter(|o| o.kind.has_script_state()) {
            let l = &mut o.locals;
            // The setters' flag argument is 1 (0x0065685C): the variable's changed byte is set, which every
            // write through `Vars` does.
            match value {
                Value::Int(v) => store(&mut l.ints, name, v, declared_first),
                Value::Float(v) => store(&mut l.floats, name, v, declared_first),
                Value::String(v) => store(&mut l.strings, name, v.to_string(), declared_first),
                Value::Object(v) => store(&mut l.objects, name, v, declared_first),
                _ => unreachable!("matched above"),
            }
        }
        Ok(())
    }

    // GetLocalEvent 0x006571F0: handler (DAOLib dev/script_commands)
    pub(in crate::scripting::commands) fn get_local_event(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetLocalEvent: the object popped (0x0065723E), then the name (0x00657269). The table as the other
        // getters find it: an area's (type byte 4, slot 8's +0x260, 0x006572B3), the module's (3, slot 0x1C's
        // +0x394, 0x006572C6), else slot 0x18's +0x2E0, which the party, a world map and a pin do not answer
        // (`JZ` at 0x006572D5). There ForScript_GetLocalEvent (0x007030C0) answers a copy of the stored event,
        // or a new default one (type 0) for a name not stored. With no object, or no table, the pointer stays
        // null (EDI zeroed at 0x0065723C) and StackPushEngineStructure(0, null) (0x0065731D) pushes the null
        // event, which GetEventInteger answers -1 for, not the default one.
        let object = m.pop_object()?;
        let name = m.pop_string()?;
        let Some(locals) = self
            .game
            .world
            .get(object)
            .filter(|o| o.kind.has_script_state())
            .map(|o| &o.locals)
        else {
            m.push(Value::Engine(Engine { kind: EVENT, id: 0 }));
            return Ok(());
        };
        let e = locals.events.get(&*name).cloned().unwrap_or_else(|| EventData::new(0));
        let v = self.event_value(e);
        m.push(v);
        Ok(())
    }

    // SetLocalEvent 0x00657380: handler (DAOLib dev/script_commands)
    pub(in crate::scripting::commands) fn set_local_event(&mut self, m: &mut Machine) -> Result<(), String> {
        let object = m.pop_object()?;
        let name = m.pop_string()?.to_string();
        let e = self.pop_event(m)?;
        // ForScript_SetLocalEvent (0x00703F80): a declared name only, as the other setters (`create` 0, pushed at
        // 0x006574AD); a copy of the event stored. The table as GetLocalEvent finds it (0x00657446-0x00657489):
        // an area's, the module's, else slot 0x18's, which the party, a world map and a pin do not answer (`JZ`
        // at 0x00657476): nothing is written. The three pops come before the object is looked up (0x0065743B).
        // Left: the null event, which the handler hands ForScript_SetLocalEvent unchecked (0x006574A7) and
        // CScriptEvent_copy (0x0069CB10) reads through, a fault in the exe; here it stores the empty event. And
        // a set over an event already held: CScriptEvent::operator= (0x00702650) copies the popped event's array
        // pointers, not the arrays, and the handler then frees the popped event (0x006574CA), so the exe's
        // stored event is left on freed memory; here the stored event is the value given.
        let declared_first = self.game.tables.is_some_and(|d| d.locals_declared_first());
        if let Some(o) = self.game.world.get_mut(object).filter(|o| o.kind.has_script_state()) {
            store(&mut o.locals.events, name, e, declared_first);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use crate::math::Vec3;
    use crate::scripting::commands::EVENT;
    use crate::scripting::commands::machine::tests_support::tests::{run_ops, s, st};
    use crate::scripting::commands::names::{
        GET_EVENT_INTEGER, GET_LOCAL_FLOAT, GET_LOCAL_INT, SET_LOCAL_FLOAT, SET_LOCAL_INT,
    };
    use crate::scripting::commands::names::{
        GET_LOCAL_EVENT, GET_LOCAL_OBJECT, GET_LOCAL_STRING, SET_LOCAL_EVENT, SET_LOCAL_OBJECT, SET_LOCAL_STRING,
    };
    use crate::scripting::events::EventData;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
    use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
    use crate::world::World;
    use crate::world::state::engine_structures::EngineData;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    /// Runs `GetLocalInt(object, name)` and answers the stack it leaves.
    fn get_local_int(world: &mut World, object: u32, name: &str) -> Vec<Value> {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                s(name),
                Op::Const(Value::Object(object)),
                Op::Action {
                    command: GET_LOCAL_INT,
                    args: 2,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine
            .run(&script, &mut crate::scripting::delivery::functions(world))
            .unwrap();
        machine.stack().to_vec()
    }

    /// ForScript_GetLocalInt 0x00702E90: a name in the int table answers its value (+0xC of the variable, 0x00702EA3).
    #[test]
    fn for_script_get_local_int_0x00702e90_answers_the_stored_int() {
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
        world.get_mut(c).unwrap().locals.ints.insert("COUNTER".into(), -7);
        assert_eq!(get_local_int(&mut world, c, "COUNTER"), [I(-7)]);
        // The area's table too, as UpdatePortraitsForArea reads AREA_PARTY_CAMP.
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        world
            .get_mut(area)
            .unwrap()
            .locals
            .ints
            .insert("AREA_PARTY_CAMP".into(), 1);
        assert_eq!(get_local_int(&mut world, area, "AREA_PARTY_CAMP"), [I(1)]);
    }

    /// A name not in the int table answers 0 (ESI zeroed at 0x00702E98), even where the name is held under another type:
    /// FindVariable searches the type-1 bucket alone (`PUSH 0x1` at 0x00702E95).
    #[test]
    fn for_script_get_local_int_0x00702e90_a_miss_answers_zero_whatever_other_tables_hold() {
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
        assert_eq!(get_local_int(&mut world, c, "NOT_THERE"), [I(0)]);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.floats.insert("SHARED".into(), 2.5);
        l.strings.insert("SHARED".into(), "5".into());
        l.objects.insert("SHARED".into(), 9);
        assert_eq!(get_local_int(&mut world, c, "SHARED"), [I(0)]);
    }

    /// GetLocalInt (0x00655FA0): the object popped first, then the name; the int stored under it (0x00702EA3).
    #[test]
    fn get_local_int_0x00655fa0_answers_the_stored_int() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world.get_mut(c).unwrap().locals.set_int("N", 42);
        world.get_mut(c).unwrap().locals.set_int("M", -7);
        assert_eq!(call(&mut world, a, GET_LOCAL_INT, &[O(c), st("N")]), [I(42)]);
        assert_eq!(call(&mut world, a, GET_LOCAL_INT, &[O(c), st("M")]), [I(-7)]);
    }

    /// GetLocalInt (0x00655FA0): a name the table does not hold answers 0 (0x00702EAA).
    #[test]
    fn get_local_int_0x00655fa0_answers_0_for_a_missing_name() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world.get_mut(c).unwrap().locals.set_int("N", 42);
        assert_eq!(call(&mut world, a, GET_LOCAL_INT, &[O(c), st("X")]), [I(0)]);
        assert_eq!(call(&mut world, a, GET_LOCAL_INT, &[O(c), st("")]), [I(0)]);
    }

    /// GetLocalInt (0x00655FA0): the int table alone (FindVariable 0x00702D50 with type 1); a name held only as another
    /// type answers 0.
    #[test]
    fn get_local_int_0x00655fa0_reads_the_int_table_alone() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.floats.insert("F".to_owned(), 3.0);
        l.strings.insert("S".to_owned(), "5".to_owned());
        l.objects.insert("O".to_owned(), a);
        for name in ["F", "S", "O"] {
            assert_eq!(call(&mut world, a, GET_LOCAL_INT, &[O(c), st(name)]), [I(0)], "{name}");
        }
    }

    /// GetLocalInt (0x00655FA0): an area (type byte 4, 0x00656056) and the module (3, 0x0065606B) answer from their own
    /// tables, as any placeable or item does from its own.
    #[test]
    fn get_local_int_0x00655fa0_reads_an_areas_and_the_modules_own_table() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let a = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        let chest = world.add(ObjectType::Placeable, "p", "", a, Vec3::ZERO);
        let item = world.add(ObjectType::Item, "i", "", a, Vec3::ZERO);
        for (o, v) in [(a, 1), (module, 2), (chest, 3), (item, 4)] {
            world.get_mut(o).unwrap().locals.set_int("N", v);
        }
        for (o, v) in [(a, 1), (module, 2), (chest, 3), (item, 4)] {
            assert_eq!(
                call(&mut world, chest, GET_LOCAL_INT, &[O(o), st("N")]),
                [I(v)],
                "{o:x}"
            );
        }
    }

    /// GetLocalInt (0x00655FA0): the party, a world map and a pin have no table (slot 0x18 null, 0x00656085): 0, whatever
    /// is stored under the name.
    #[test]
    fn get_local_int_0x00655fa0_answers_0_for_an_object_with_no_table() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let party = world.party();
        let map = world.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for o in [party, map, pin] {
            world.get_mut(o).unwrap().locals.set_int("N", 9);
            assert_eq!(
                call(&mut world, module, GET_LOCAL_INT, &[O(o), st("N")]),
                [I(0)],
                "{o:x}"
            );
        }
    }

    /// GetLocalInt (0x00655FA0): an id GetGameObjectById does not find answers 0 (0x00656051).
    #[test]
    fn get_local_int_0x00655fa0_answers_0_for_an_id_not_found() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        for o in [0xDEAD, OBJECT_INVALID] {
            assert_eq!(
                call(&mut world, module, GET_LOCAL_INT, &[O(o), st("N")]),
                [I(0)],
                "{o:x}"
            );
        }
    }

    /// GetLocalInt (0x00655FA0): a failed pop of the object (0x00656006) or of the name (0x00656031) fails the script.
    #[test]
    fn get_local_int_0x00655fa0_fails_on_a_failed_pop() {
        let mut world = World::default();
        let module = world.module();
        let command = GET_LOCAL_INT;
        for ops in [
            vec![
                Op::Const(st("N")),
                Op::Const(I(1)),
                Op::Action { command, args: 2 },
                Op::Retn,
            ],
            vec![
                Op::Const(I(1)),
                Op::Const(O(module)),
                Op::Action { command, args: 2 },
                Op::Retn,
            ],
            vec![Op::Const(O(module)), Op::Action { command, args: 2 }, Op::Retn],
        ] {
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = module;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::delivery::functions(&mut world))
                    .is_err()
            );
        }
    }

    /// GetLocalInt (0x00655FA0): one int pushed over what was there, and a read makes no variable.
    #[test]
    fn get_local_int_0x00655fa0_pushes_one_int_and_creates_nothing() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let ops = vec![
            Op::Const(F(1.5)),
            Op::Const(st("X")),
            Op::Const(O(c)),
            Op::Action {
                command: GET_LOCAL_INT,
                args: 2,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        machine
            .run(&script, &mut crate::scripting::delivery::functions(&mut world))
            .unwrap();
        assert_eq!(machine.stack(), [F(1.5), I(0)]);
        assert!(world.get(c).unwrap().locals.ints.get("X").is_none());
    }

    /// The event a handle stands for, `None` for the null handle.
    fn event_of(world: &World, v: &Value) -> Option<EventData> {
        match v {
            Value::Engine(Engine { kind: EVENT, id }) => match world.engine(*id) {
                Some(EngineData::Event(e)) => Some(e.clone()),
                _ => None,
            },
            v => panic!("an event wanted, {v:?} found"),
        }
    }

    /// An event of `kind` holding `n` as its first int.
    fn stored_event(kind: i32, n: i32) -> EventData {
        let mut e = EventData::new(kind);
        e.data.push_int(n);
        e
    }

    /// GetLocalEvent (0x006571F0): the object popped first (0x0065723E), then the name (0x00657269); a copy of the event
    /// stored under it (ForScript_GetLocalEvent 0x007030C0, CScriptEvent_copy), from a creature's, an area's (type byte
    /// 4, 0x006572B3) and the module's (3, 0x006572C6) own table.
    #[test]
    fn get_local_event_0x006571f0_answers_the_stored_event() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let a = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        for (o, n) in [(c, 1), (a, 2), (module, 3)] {
            world
                .get_mut(o)
                .unwrap()
                .locals
                .events
                .insert("E".to_owned(), stored_event(7, n));
        }
        for (o, n) in [(c, 1), (a, 2), (module, 3)] {
            let stack = call(&mut world, c, GET_LOCAL_EVENT, &[O(o), st("E")]);
            assert_eq!(stack.len(), 1, "{o:x}");
            assert_eq!(event_of(&world, &stack[0]), Some(stored_event(7, n)), "{o:x}");
        }
    }

    /// GetLocalEvent (0x006571F0): the event pushed is a copy; a change to it leaves the one stored as it was.
    #[test]
    fn get_local_event_0x006571f0_pushes_a_copy() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world
            .get_mut(c)
            .unwrap()
            .locals
            .events
            .insert("E".to_owned(), stored_event(7, 1));
        // SetEventInteger(GetLocalEvent(c, "E"), 0, 99).
        let stack = run_ops(
            &mut world,
            c,
            vec![
                Op::Const(I(99)),
                Op::Const(I(0)),
                Op::Const(st("E")),
                Op::Const(O(c)),
                Op::Action {
                    command: GET_LOCAL_EVENT,
                    args: 2,
                },
                Op::Action {
                    command: crate::scripting::commands::names::SET_EVENT_INTEGER,
                    args: 3,
                },
                Op::Retn,
            ],
        );
        assert_eq!(event_of(&world, &stack[0]).unwrap().data.ints(), [99]);
        assert_eq!(world.get(c).unwrap().locals.events["E"], stored_event(7, 1));
    }

    /// GetLocalEvent (0x006571F0): a name the table does not hold answers a new default event, type 0
    /// (ForScript_GetLocalEvent's CScriptEvent() branch), not the null one: GetEventInteger reads it as 0, not -1.
    #[test]
    fn get_local_event_0x006571f0_answers_a_default_event_for_a_missing_name() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world
            .get_mut(c)
            .unwrap()
            .locals
            .events
            .insert("E".to_owned(), stored_event(7, 1));
        let stack = call(&mut world, c, GET_LOCAL_EVENT, &[O(c), st("X")]);
        assert_eq!(event_of(&world, &stack[0]), Some(EventData::new(0)));
        // A name held only as an int is not an event.
        world.get_mut(c).unwrap().locals.set_int("N", 5);
        let stack = call(&mut world, c, GET_LOCAL_EVENT, &[O(c), st("N")]);
        assert_eq!(event_of(&world, &stack[0]), Some(EventData::new(0)));
        // GetEventInteger(GetLocalEvent(c, "X"), 0).
        let stack = run_ops(
            &mut world,
            c,
            vec![
                Op::Const(I(0)),
                Op::Const(st("X")),
                Op::Const(O(c)),
                Op::Action {
                    command: GET_LOCAL_EVENT,
                    args: 2,
                },
                Op::Action {
                    command: GET_EVENT_INTEGER,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        assert_eq!(stack, [I(0)]);
    }

    /// GetLocalEvent (0x006571F0): the event table alone is searched (FindVariable 0x00702D50 with type 8, `PUSH 0x8` at
    /// 0x007030E5): a name held only as an int, a float, a string or an object answers the default event, type 0 with
    /// creator and target -1 (CScriptEvent() 0x0069BAC0).
    #[test]
    fn get_local_event_0x006571f0_reads_the_event_table_alone() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.ints.insert("I".to_owned(), 3);
        l.floats.insert("F".to_owned(), 1.5);
        l.strings.insert("S".to_owned(), "x".to_owned());
        l.objects.insert("O".to_owned(), a);
        for name in ["I", "F", "S", "O"] {
            let stack = call(&mut world, c, GET_LOCAL_EVENT, &[O(c), st(name)]);
            let e = event_of(&world, &stack[0]).expect("not the null event");
            assert_eq!(e, EventData::new(0), "{name}");
            assert_eq!(
                (e.kind, e.creator, e.target),
                (0, OBJECT_INVALID, OBJECT_INVALID),
                "{name}"
            );
        }
    }

    /// GetLocalEvent (0x006571F0): an id GetGameObjectById does not find (`JZ` at 0x006572A1) pushes the null event
    /// (StackPushEngineStructure(0, null) at 0x0065731D), which GetEventInteger answers -1 for.
    #[test]
    fn get_local_event_0x006571f0_pushes_the_null_event_for_an_id_not_found() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        for o in [0xDEAD, OBJECT_INVALID] {
            let stack = call(&mut world, module, GET_LOCAL_EVENT, &[O(o), st("E")]);
            assert_eq!(stack, [Value::Engine(Engine { kind: EVENT, id: 0 })], "{o:x}");
            assert_eq!(event_of(&world, &stack[0]), None, "{o:x}");
        }
        // GetEventInteger(GetLocalEvent(0xDEAD, "E"), 0).
        let stack = run_ops(
            &mut world,
            module,
            vec![
                Op::Const(I(0)),
                Op::Const(st("E")),
                Op::Const(O(0xDEAD)),
                Op::Action {
                    command: GET_LOCAL_EVENT,
                    args: 2,
                },
                Op::Action {
                    command: GET_EVENT_INTEGER,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        assert_eq!(stack, [I(-1)]);
    }

    /// GetLocalEvent (0x006571F0): the party, a world map and a pin have no table (slot 0x18 null, `JZ` at 0x006572D5):
    /// the null event, whatever is stored under the name.
    #[test]
    fn get_local_event_0x006571f0_pushes_the_null_event_for_an_object_with_no_table() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let party = world.party();
        let map = world.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for o in [party, map, pin] {
            world
                .get_mut(o)
                .unwrap()
                .locals
                .events
                .insert("E".to_owned(), stored_event(7, 1));
            let stack = call(&mut world, module, GET_LOCAL_EVENT, &[O(o), st("E")]);
            assert_eq!(stack, [Value::Engine(Engine { kind: EVENT, id: 0 })], "{o:x}");
        }
    }

    /// GetLocalEvent (0x006571F0): a failed pop of the object (0x00657258) or of the name (0x00657283) fails the script.
    #[test]
    fn get_local_event_0x006571f0_fails_on_a_failed_pop() {
        let mut world = World::default();
        let module = world.module();
        let command = GET_LOCAL_EVENT;
        for ops in [
            vec![
                Op::Const(st("E")),
                Op::Const(I(1)),
                Op::Action { command, args: 2 },
                Op::Retn,
            ],
            vec![
                Op::Const(I(1)),
                Op::Const(O(module)),
                Op::Action { command, args: 2 },
                Op::Retn,
            ],
            vec![Op::Const(O(module)), Op::Action { command, args: 2 }, Op::Retn],
        ] {
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = module;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::delivery::functions(&mut world))
                    .is_err()
            );
        }
    }

    /// GetLocalEvent (0x006571F0): one event pushed over what was there, the two arguments consumed, and a read makes
    /// no variable.
    #[test]
    fn get_local_event_0x006571f0_pushes_one_event_and_creates_nothing() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let stack = run_ops(
            &mut world,
            c,
            vec![
                Op::Const(F(1.5)),
                Op::Const(st("X")),
                Op::Const(O(c)),
                Op::Action {
                    command: GET_LOCAL_EVENT,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        assert_eq!(stack.len(), 2);
        assert_eq!(stack[0], F(1.5));
        assert_eq!(event_of(&world, &stack[1]), Some(EventData::new(0)));
        assert!(!world.get(c).unwrap().locals.events.contains_key("X"));
    }

    /// The locals declared first, as a host with the templates' VarTables says.
    struct LocalsDeclared;
    impl crate::world::game::Data for LocalsDeclared {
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

    /// The script `SetLocalEvent(object, name, event)` with `event` kept in the world, run with `data` over a float 1.5
    /// pushed first; the stack it leaves.
    fn set_local_event(
        world: &mut World,
        object: u32,
        name: &str,
        event: EventData,
        data: Option<&dyn crate::world::game::Data>,
    ) -> Vec<Value> {
        let id = world.keep(EngineData::Event(event));
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(F(1.5)),
                Op::Const(Value::Engine(Engine { kind: EVENT, id })),
                Op::Const(st(name)),
                Op::Const(O(object)),
                Op::Action {
                    command: SET_LOCAL_EVENT,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.caller = world.module();
        let mut f = crate::scripting::delivery::functions(world);
        f.game.tables = data;
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    }

    /// SetLocalEvent (0x00657380): the object popped first (0x006573CB), then the name (0x006573F6), then the event
    /// (0x00657427); a copy stored in a creature's, a placeable's, an item's, an area's (type byte 4, 0x00657456) and the
    /// module's (3, 0x00657467) table, which GetLocalEvent reads back.
    #[test]
    fn set_local_event_0x00657380_stores_the_event_for_get_local_event() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let a = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let p = world.add(ObjectType::Placeable, "p", "", a, Vec3::ZERO);
        let i = world.add(ObjectType::Item, "i", "", a, Vec3::ZERO);
        for (n, o) in [c, p, i, a, module].into_iter().enumerate() {
            set_local_event(&mut world, o, "E", stored_event(7, n as i32), None);
            assert_eq!(
                world.get(o).unwrap().locals.events["E"],
                stored_event(7, n as i32),
                "{o:x}"
            );
            let stack = call(&mut world, c, GET_LOCAL_EVENT, &[O(o), st("E")]);
            assert_eq!(event_of(&world, &stack[0]), Some(stored_event(7, n as i32)), "{o:x}");
        }
    }

    /// SetLocalEvent (0x00657380): a copy is stored (ForScript_SetLocalEvent 0x00703F80: CScriptEvent_copy, or operator=
    /// over the one held): the event the script holds is left as it was, the stored one apart from it, and a second set
    /// of the name replaces it.
    #[test]
    fn set_local_event_0x00657380_stores_a_copy_and_replaces() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let id = world.keep(EngineData::Event(stored_event(7, 1)));
        // SetLocalEvent(c, "E", e); then SetEventInteger(GetLocalEvent(c, "E"), 0, 99), the copy read back changed alone.
        let handle = Value::Engine(Engine { kind: EVENT, id });
        let ops = vec![
            Op::Const(handle.clone()),
            Op::Const(st("E")),
            Op::Const(O(c)),
            Op::Action {
                command: SET_LOCAL_EVENT,
                args: 3,
            },
            Op::Const(I(99)),
            Op::Const(I(0)),
            Op::Const(st("E")),
            Op::Const(O(c)),
            Op::Action {
                command: GET_LOCAL_EVENT,
                args: 2,
            },
            Op::Action {
                command: crate::scripting::commands::names::SET_EVENT_INTEGER,
                args: 3,
            },
            Op::Retn,
        ];
        let stack = run_ops(&mut world, c, ops);
        assert_eq!(event_of(&world, &stack[0]).unwrap().data.ints(), [99]);
        assert_eq!(world.get(c).unwrap().locals.events["E"], stored_event(7, 1));
        assert_eq!(event_of(&world, &handle), Some(stored_event(7, 1)));
        set_local_event(&mut world, c, "E", stored_event(8, 2), None);
        assert_eq!(world.get(c).unwrap().locals.events["E"], stored_event(8, 2));
        assert_eq!(world.get(c).unwrap().locals.events.len(), 1);
    }

    /// SetLocalEvent (0x00657380): create 0 (`PUSH 0x0` at 0x006574AD): with the locals declared first, a name the event
    /// table does not hold is not made, one held only as an int neither, and a declared one is overwritten.
    #[test]
    fn set_local_event_0x00657380_creates_no_variable() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.events.insert("KNOWN".to_owned(), EventData::new(0));
        l.ints.declare("INT".to_owned(), 1);
        for name in ["NEW", "INT", "KNOWN"] {
            set_local_event(&mut world, c, name, stored_event(7, 1), Some(&LocalsDeclared));
        }
        let l = &world.get(c).unwrap().locals;
        assert_eq!(l.events.get("KNOWN"), Some(&stored_event(7, 1)));
        assert!(!l.events.contains_key("NEW"));
        assert!(!l.events.contains_key("INT"));
        assert_eq!(l.ints.get("INT"), Some(&1));
    }

    /// ForScript_SetLocalEvent (0x00703F80): a variable already holding an event takes the given one over it
    /// (CScriptEvent::operator= at 0x00703FF6), its kind and its arrays alike; the name still holds one event.
    #[test]
    fn for_script_set_local_event_0x00703f80_a_held_event_is_replaced() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world
            .get_mut(c)
            .unwrap()
            .locals
            .events
            .insert("E".to_owned(), stored_event(7, 1));
        set_local_event(&mut world, c, "E", stored_event(8, 2), Some(&LocalsDeclared));
        let events = &world.get(c).unwrap().locals.events;
        assert_eq!(events.get("E"), Some(&stored_event(8, 2)));
        assert_eq!(events.len(), 1);
    }

    /// SetLocalEvent (0x00657380): an id GetGameObjectById does not find (`JZ` at 0x00657444) stores nothing and the
    /// script goes on.
    #[test]
    fn set_local_event_0x00657380_stores_nothing_for_an_id_not_found() {
        let mut world = World::default();
        let module = world.module();
        for o in [0xDEAD, OBJECT_INVALID] {
            assert_eq!(
                set_local_event(&mut world, o, "E", stored_event(7, 1), None),
                [F(1.5)],
                "{o:x}"
            );
        }
        assert!(world.get(module).unwrap().locals.events.is_empty());
    }

    /// SetLocalEvent (0x00657380): the party, a world map and a pin have no table (slot 0x18 null, `JZ` at 0x00657476):
    /// nothing is written, and GetLocalEvent answers them the null event.
    #[test]
    fn set_local_event_0x00657380_writes_nothing_for_an_object_with_no_table() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let party = world.party();
        let map = world.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for o in [party, map, pin] {
            set_local_event(&mut world, o, "E", stored_event(7, 1), None);
            assert!(world.get(o).unwrap().locals.events.is_empty(), "{o:x}");
            let stack = call(&mut world, module, GET_LOCAL_EVENT, &[O(o), st("E")]);
            assert_eq!(stack, [Value::Engine(Engine { kind: EVENT, id: 0 })], "{o:x}");
        }
    }

    /// SetLocalEvent (0x00657380): a failed pop of the object (0x006573E5), the name (0x00657410) or the event
    /// (`JZ` at 0x0065742E) fails the script, and nothing is stored.
    #[test]
    fn set_local_event_0x00657380_fails_on_a_failed_pop() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let id = world.keep(EngineData::Event(stored_event(7, 1)));
        let event = Op::Const(Value::Engine(Engine { kind: EVENT, id }));
        let command = SET_LOCAL_EVENT;
        for ops in [
            vec![
                event.clone(),
                Op::Const(st("E")),
                Op::Const(I(1)),
                Op::Action { command, args: 3 },
                Op::Retn,
            ],
            vec![
                event.clone(),
                Op::Const(I(1)),
                Op::Const(O(c)),
                Op::Action { command, args: 3 },
                Op::Retn,
            ],
            vec![
                Op::Const(I(1)),
                Op::Const(st("E")),
                Op::Const(O(c)),
                Op::Action { command, args: 3 },
                Op::Retn,
            ],
        ] {
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::delivery::functions(&mut world))
                    .is_err()
            );
        }
        assert!(world.get(c).unwrap().locals.events.is_empty());
    }

    /// SetLocalEvent (0x00657380): the name (0x006573F6) and the event (0x00657427) are popped before the object is
    /// looked up (GetGameObjectById at 0x0065743B): one of the wrong type fails the script for an id that is no object.
    #[test]
    fn set_local_event_0x00657380_pops_before_the_object_is_looked_up() {
        let mut world = World::default();
        let id = world.keep(EngineData::Event(stored_event(7, 1)));
        let event = Op::Const(Value::Engine(Engine { kind: EVENT, id }));
        let command = SET_LOCAL_EVENT;
        for ops in [
            vec![
                event,
                Op::Const(I(1)),
                Op::Const(O(OBJECT_INVALID)),
                Op::Action { command, args: 3 },
                Op::Retn,
            ],
            vec![
                Op::Const(I(1)),
                Op::Const(st("E")),
                Op::Const(O(OBJECT_INVALID)),
                Op::Action { command, args: 3 },
                Op::Retn,
            ],
        ] {
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = world.module();
            assert!(
                machine
                    .run(&script, &mut crate::scripting::delivery::functions(&mut world))
                    .is_err()
            );
        }
    }

    /// SetLocalEvent (0x00657380): nothing pushed (`XOR EAX,EAX` at 0x006574DD, no push): the three arguments consumed,
    /// the stack under them as it was.
    #[test]
    fn set_local_event_0x00657380_pushes_nothing() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        assert_eq!(set_local_event(&mut world, c, "E", stored_event(7, 1), None), [F(1.5)]);
    }

    /// GetLocalFloat (0x00656290): the object popped first, then the name; the float stored under it, as stored
    /// (ForScript_GetLocalFloat 0x00702EC0, the variable's +0xC).
    #[test]
    fn get_local_float_0x00656290_answers_the_stored_float() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.floats.insert("F".to_owned(), 2.75);
        l.floats.insert("G".to_owned(), -0.125);
        assert_eq!(call(&mut world, a, GET_LOCAL_FLOAT, &[O(c), st("F")]), [F(2.75)]);
        assert_eq!(call(&mut world, a, GET_LOCAL_FLOAT, &[O(c), st("G")]), [F(-0.125)]);
    }

    /// GetLocalFloat (0x00656290): a name the float table does not hold answers 0.0 (FLDZ at 0x00702EC5).
    #[test]
    fn get_local_float_0x00656290_answers_0_for_a_missing_name() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world.get_mut(c).unwrap().locals.floats.insert("F".to_owned(), 1.0);
        assert_eq!(call(&mut world, a, GET_LOCAL_FLOAT, &[O(c), st("X")]), [F(0.0)]);
        assert_eq!(call(&mut world, a, GET_LOCAL_FLOAT, &[O(c), st("")]), [F(0.0)]);
    }

    /// GetLocalFloat (0x00656290): the float table alone (FindVariable with type 2); a name held only as another type
    /// answers 0.0.
    #[test]
    fn get_local_float_0x00656290_reads_the_float_table_alone() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.ints.insert("I".to_owned(), 3);
        l.strings.insert("S".to_owned(), "4.5".to_owned());
        l.objects.insert("O".to_owned(), a);
        for name in ["I", "S", "O"] {
            assert_eq!(
                call(&mut world, a, GET_LOCAL_FLOAT, &[O(c), st(name)]),
                [F(0.0)],
                "{name}"
            );
        }
    }

    /// GetLocalFloat (0x00656290): an area (type byte 4, 0x00656346) and the module (3, 0x0065635B) answer from their
    /// own tables.
    #[test]
    fn get_local_float_0x00656290_reads_an_areas_and_the_modules_own_table() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let a = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        world.get_mut(a).unwrap().locals.floats.insert("F".to_owned(), 1.5);
        world.get_mut(module).unwrap().locals.floats.insert("F".to_owned(), 2.5);
        assert_eq!(call(&mut world, a, GET_LOCAL_FLOAT, &[O(a), st("F")]), [F(1.5)]);
        assert_eq!(call(&mut world, a, GET_LOCAL_FLOAT, &[O(module), st("F")]), [F(2.5)]);
    }

    /// GetLocalFloat (0x00656290): the party, a world map and a pin have no table (slot 0x18 null, 0x00656375): 0.0,
    /// whatever is stored under the name.
    #[test]
    fn get_local_float_0x00656290_answers_0_for_an_object_with_no_table() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let party = world.party();
        let map = world.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for o in [party, map, pin] {
            world.get_mut(o).unwrap().locals.floats.insert("F".to_owned(), 9.5);
            assert_eq!(
                call(&mut world, module, GET_LOCAL_FLOAT, &[O(o), st("F")]),
                [F(0.0)],
                "{o:x}"
            );
        }
    }

    /// GetLocalFloat (0x00656290): an id GetGameObjectById does not find answers 0.0 (0x00656341, the FLDZ at
    /// 0x00656388).
    #[test]
    fn get_local_float_0x00656290_answers_0_for_an_id_not_found() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        for o in [0xDEAD, OBJECT_INVALID] {
            assert_eq!(
                call(&mut world, module, GET_LOCAL_FLOAT, &[O(o), st("F")]),
                [F(0.0)],
                "{o:x}"
            );
        }
    }

    /// GetLocalFloat (0x00656290): a failed pop of the object (0x006562F6) or of the name (0x00656321) fails the script.
    #[test]
    fn get_local_float_0x00656290_fails_on_a_failed_pop() {
        let mut world = World::default();
        let module = world.module();
        let command = GET_LOCAL_FLOAT;
        for ops in [
            vec![
                Op::Const(st("F")),
                Op::Const(I(1)),
                Op::Action { command, args: 2 },
                Op::Retn,
            ],
            vec![
                Op::Const(I(1)),
                Op::Const(O(module)),
                Op::Action { command, args: 2 },
                Op::Retn,
            ],
            vec![Op::Const(O(module)), Op::Action { command, args: 2 }, Op::Retn],
        ] {
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = module;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::delivery::functions(&mut world))
                    .is_err()
            );
        }
    }

    /// GetLocalFloat (0x00656290): one float pushed over what was there, and a read makes no variable.
    #[test]
    fn get_local_float_0x00656290_pushes_one_float_and_creates_nothing() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let ops = vec![
            Op::Const(I(7)),
            Op::Const(st("X")),
            Op::Const(O(c)),
            Op::Action {
                command: GET_LOCAL_FLOAT,
                args: 2,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        machine
            .run(&script, &mut crate::scripting::delivery::functions(&mut world))
            .unwrap();
        assert_eq!(machine.stack(), [I(7), F(0.0)]);
        assert!(world.get(c).unwrap().locals.floats.get("X").is_none());
    }

    /// GetLocalString (0x00656590): the object popped first (0x006565E8), then the name (0x00656624); a creature's or a
    /// placeable's own table (slot 0x18's +0x2E0, 0x00656684) gives the string stored under it (0x00702EF0's copy).
    #[test]
    fn get_local_string_0x00656590_answers_the_stored_string() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let p = world.add(ObjectType::Placeable, "p", "", a, Vec3::ZERO);
        world
            .get_mut(c)
            .unwrap()
            .locals
            .strings
            .insert("S".to_owned(), "Alistair".to_owned());
        world
            .get_mut(p)
            .unwrap()
            .locals
            .strings
            .insert("S".to_owned(), "chest".to_owned());
        assert_eq!(
            call(&mut world, a, GET_LOCAL_STRING, &[O(c), st("S")]),
            [st("Alistair")]
        );
        assert_eq!(call(&mut world, a, GET_LOCAL_STRING, &[O(p), st("S")]), [st("chest")]);
    }

    /// GetLocalString (0x00656590): an area (type byte 4, slot 8's +0x260 at 0x00656657) and the module (3, slot 0x1C's
    /// +0x394 at 0x0065666A) answer from their own tables.
    #[test]
    fn get_local_string_0x00656590_reads_an_areas_and_the_modules_own_table() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let a = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        world
            .get_mut(a)
            .unwrap()
            .locals
            .strings
            .insert("S".to_owned(), "area".to_owned());
        world
            .get_mut(module)
            .unwrap()
            .locals
            .strings
            .insert("S".to_owned(), "module".to_owned());
        assert_eq!(call(&mut world, a, GET_LOCAL_STRING, &[O(a), st("S")]), [st("area")]);
        assert_eq!(
            call(&mut world, a, GET_LOCAL_STRING, &[O(module), st("S")]),
            [st("module")]
        );
    }

    /// GetLocalString (0x00656590): a name with no string variable gives the empty string (g_emptyString in 0x00702EF0),
    /// the string table alone being read (FindVariable's type 3): an int, a float or an object of the name is not answered.
    #[test]
    fn get_local_string_0x00656590_answers_empty_for_a_name_not_a_string() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.strings.insert("S".to_owned(), "x".to_owned());
        l.ints.insert("I".to_owned(), 3);
        l.floats.insert("F".to_owned(), 1.5);
        l.objects.insert("O".to_owned(), a);
        for name in ["X", "", "I", "F", "O"] {
            assert_eq!(
                call(&mut world, a, GET_LOCAL_STRING, &[O(c), st(name)]),
                [st("")],
                "{name}"
            );
        }
    }

    /// GetLocalString (0x00656590): an id GetGameObjectById does not find (`JZ` at 0x00656641), or the party, a world map
    /// or a pin, which have no table (slot 0x18 null, 0x00656679), push the string constructed empty at 0x006565D3,
    /// whatever is stored under the name.
    #[test]
    fn get_local_string_0x00656590_answers_empty_with_no_table() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let party = world.party();
        let map = world.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for o in [party, map, pin] {
            world
                .get_mut(o)
                .unwrap()
                .locals
                .strings
                .insert("S".to_owned(), "kept".to_owned());
        }
        for o in [party, map, pin, 0xDEAD, OBJECT_INVALID] {
            assert_eq!(
                call(&mut world, module, GET_LOCAL_STRING, &[O(o), st("S")]),
                [st("")],
                "{o:x}"
            );
        }
    }

    /// GetLocalString (0x00656590): a failed pop of the object (0x006565E8) or of the name (0x00656624) fails the script
    /// (-639 at 0x0065660F).
    #[test]
    fn get_local_string_0x00656590_fails_on_a_failed_pop() {
        let mut world = World::default();
        let module = world.module();
        let command = GET_LOCAL_STRING;
        for ops in [
            vec![
                Op::Const(st("S")),
                Op::Const(I(1)),
                Op::Action { command, args: 2 },
                Op::Retn,
            ],
            vec![
                Op::Const(I(1)),
                Op::Const(O(module)),
                Op::Action { command, args: 2 },
                Op::Retn,
            ],
            vec![Op::Const(O(module)), Op::Action { command, args: 2 }, Op::Retn],
        ] {
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = module;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::delivery::functions(&mut world))
                    .is_err()
            );
        }
    }

    /// GetLocalString (0x00656590): one string pushed (0x006566E3) in the two arguments' place, over what was there, on a
    /// hit and a miss alike; a read makes no variable.
    #[test]
    fn get_local_string_0x00656590_pushes_one_string_and_creates_nothing() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world
            .get_mut(c)
            .unwrap()
            .locals
            .strings
            .insert("S".to_owned(), "v".to_owned());
        for (name, answer) in [("S", "v"), ("X", "")] {
            let ops = vec![
                Op::Const(I(7)),
                Op::Const(st(name)),
                Op::Const(O(c)),
                Op::Action {
                    command: GET_LOCAL_STRING,
                    args: 2,
                },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            machine
                .run(&script, &mut crate::scripting::delivery::functions(&mut world))
                .unwrap();
            assert_eq!(machine.stack(), [I(7), st(answer)], "{name}");
        }
        assert!(world.get(c).unwrap().locals.strings.get("X").is_none());
    }

    /// GetLocalObject (0x006568D0): the object popped first (0x0065691C), then the name (0x00656947); a creature's,
    /// placeable's or item's own table (slot 0x18's +0x2E0, 0x006569C0) gives the id stored under it (0x00702FC7).
    #[test]
    fn get_local_object_0x006568d0_answers_the_stored_id() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let p = world.add(ObjectType::Placeable, "p", "", a, Vec3::ZERO);
        let i = world.add(ObjectType::Item, "i", "", a, Vec3::ZERO);
        for (o, v) in [(c, p), (p, i), (i, c)] {
            world.get_mut(o).unwrap().locals.objects.insert("O".to_owned(), v);
        }
        for (o, v) in [(c, p), (p, i), (i, c)] {
            assert_eq!(call(&mut world, a, GET_LOCAL_OBJECT, &[O(o), st("O")]), [O(v)], "{o:x}");
        }
    }

    /// GetLocalObject (0x006568D0): the stored dword is pushed as it is (0x00702FC7, no lookup before 0x006569FE): a
    /// destroyed object's id, or a number that was never an object's, comes back unchanged.
    #[test]
    fn get_local_object_0x006568d0_gives_the_stored_id_unchecked() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let gone = world.add(ObjectType::Creature, "g", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.objects.insert("GONE".to_owned(), gone);
        l.objects.insert("NONE".to_owned(), 0xDEAD);
        world.destroy(gone);
        assert!(world.get(gone).is_none());
        assert_eq!(call(&mut world, a, GET_LOCAL_OBJECT, &[O(c), st("GONE")]), [O(gone)]);
        assert_eq!(call(&mut world, a, GET_LOCAL_OBJECT, &[O(c), st("NONE")]), [O(0xDEAD)]);
    }

    /// GetLocalObject (0x006568D0): an area (type byte 4, slot 8's +0x260 at 0x00656993) and the module (3, slot 0x1C's
    /// +0x394 at 0x006569A6) answer from their own tables.
    #[test]
    fn get_local_object_0x006568d0_reads_an_areas_and_the_modules_own_table() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let a = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world.get_mut(a).unwrap().locals.objects.insert("O".to_owned(), c);
        world.get_mut(module).unwrap().locals.objects.insert("O".to_owned(), a);
        assert_eq!(call(&mut world, a, GET_LOCAL_OBJECT, &[O(a), st("O")]), [O(c)]);
        assert_eq!(call(&mut world, a, GET_LOCAL_OBJECT, &[O(module), st("O")]), [O(a)]);
    }

    /// GetLocalObject (0x006568D0): a name the object table does not hold, the empty one too, gives OBJECT_INVALID (the
    /// dword at 0x00B5940C, returned at 0x00702FD3), whatever other names the table holds.
    #[test]
    fn get_local_object_0x006568d0_answers_invalid_for_a_missing_name() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world.get_mut(c).unwrap().locals.objects.insert("O".to_owned(), a);
        assert_eq!(
            call(&mut world, a, GET_LOCAL_OBJECT, &[O(c), st("X")]),
            [O(OBJECT_INVALID)]
        );
        assert_eq!(
            call(&mut world, a, GET_LOCAL_OBJECT, &[O(c), st("")]),
            [O(OBJECT_INVALID)]
        );
    }

    /// GetLocalObject (0x006568D0): a name with no object variable gives OBJECT_INVALID (0x00702FCE), the object table
    /// alone being read (FindVariable's type 4, 0x00702FBB): an int, a float or a string of the name is not answered.
    #[test]
    fn get_local_object_0x006568d0_answers_invalid_for_a_name_not_an_object() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.objects.insert("O".to_owned(), a);
        l.ints.insert("I".to_owned(), 3);
        l.floats.insert("F".to_owned(), 1.5);
        l.strings.insert("S".to_owned(), "x".to_owned());
        for name in ["X", "", "I", "F", "S"] {
            assert_eq!(
                call(&mut world, a, GET_LOCAL_OBJECT, &[O(c), st(name)]),
                [O(OBJECT_INVALID)],
                "{name}"
            );
        }
    }

    /// GetLocalObject (0x006568D0): an id GetGameObjectById does not find (`JZ` at 0x00656981), or the party, a world map
    /// or a pin, which have no table (`JZ` at 0x006569B5), push -1 (`OR ESI,0xffffffff` at 0x006569C6), OBJECT_INVALID,
    /// whatever is stored under the name.
    #[test]
    fn get_local_object_0x006568d0_answers_invalid_with_no_table() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let module = world.module();
        let party = world.party();
        let map = world.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for o in [party, map, pin] {
            world.get_mut(o).unwrap().locals.objects.insert("O".to_owned(), module);
        }
        for o in [party, map, pin, 0xDEAD, OBJECT_INVALID] {
            assert_eq!(
                call(&mut world, module, GET_LOCAL_OBJECT, &[O(o), st("O")]),
                [O(OBJECT_INVALID)],
                "{o:x}"
            );
        }
    }

    /// GetLocalObject (0x006568D0): a failed pop of the object (0x0065691C) or of the name (0x00656947) fails the script
    /// (-639 at 0x00656936 and 0x00656961).
    #[test]
    fn get_local_object_0x006568d0_fails_on_a_failed_pop() {
        let mut world = World::default();
        let module = world.module();
        let command = GET_LOCAL_OBJECT;
        for ops in [
            vec![
                Op::Const(st("O")),
                Op::Const(I(1)),
                Op::Action { command, args: 2 },
                Op::Retn,
            ],
            vec![
                Op::Const(I(1)),
                Op::Const(O(module)),
                Op::Action { command, args: 2 },
                Op::Retn,
            ],
            vec![Op::Const(O(module)), Op::Action { command, args: 2 }, Op::Retn],
        ] {
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = module;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::delivery::functions(&mut world))
                    .is_err()
            );
        }
    }

    /// GetLocalObject (0x006568D0): one object pushed (0x006569FE) in the two arguments' place, over what was there, on a
    /// hit and a miss alike; a read makes no variable.
    #[test]
    fn get_local_object_0x006568d0_pushes_one_object_and_creates_nothing() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world.get_mut(c).unwrap().locals.objects.insert("O".to_owned(), a);
        for (name, answer) in [("O", a), ("X", OBJECT_INVALID)] {
            let ops = vec![
                Op::Const(I(7)),
                Op::Const(st(name)),
                Op::Const(O(c)),
                Op::Action {
                    command: GET_LOCAL_OBJECT,
                    args: 2,
                },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            machine
                .run(&script, &mut crate::scripting::delivery::functions(&mut world))
                .unwrap();
            assert_eq!(machine.stack(), [I(7), O(answer)], "{name}");
        }
        assert!(world.get(c).unwrap().locals.objects.get("X").is_none());
    }

    /// SetLocalInt (0x00656120) run on its own: the int, the name, then the object pushed (the object on top), with
    /// `below` under them; the run's result and the stack it leaves.
    fn set_local_int(
        world: &mut World,
        below: &[Value],
        object: Value,
        name: Value,
        value: Value,
    ) -> (Result<(), crate::scripting::machine::Error>, Vec<Value>) {
        let mut ops: Vec<Op> = below.iter().cloned().map(Op::Const).collect();
        ops.extend([
            Op::Const(value),
            Op::Const(name),
            Op::Const(object),
            Op::Action {
                command: SET_LOCAL_INT,
                args: 3,
            },
            Op::Retn,
        ]);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = world.module();
        let result = machine.run(&script, &mut crate::scripting::delivery::functions(world));
        (result, machine.stack().to_vec())
    }

    /// SetLocalInt (0x00656120): the object, the name, then the int popped; the int stored under the name, which
    /// GetLocalInt (0x00655FA0) gives back, and a second set overwrites it.
    #[test]
    fn set_local_int_0x00656120_stores_the_int_under_the_name() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let (r, _) = set_local_int(&mut world, &[], O(c), st("N"), I(42));
        assert!(r.is_ok());
        assert_eq!(world.get(c).unwrap().locals.ints.get("N"), Some(&42));
        assert_eq!(call(&mut world, a, GET_LOCAL_INT, &[O(c), st("N")]), [I(42)]);
        set_local_int(&mut world, &[], O(c), st("N"), I(-3)).0.unwrap();
        assert_eq!(world.get(c).unwrap().locals.ints.get("N"), Some(&-3));
    }

    /// SetLocalInt (0x00656120): the store's flag 1 (0x00656249) sets the variable's changed byte (+0x10), a declared
    /// variable's too.
    #[test]
    fn set_local_int_0x00656120_marks_the_variable_changed() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.ints.declare("D".to_owned(), 1);
        assert!(!l.is_changed(crate::world::state::script_variables::LocalKind::Int, "D"));
        set_local_int(&mut world, &[], O(c), st("D"), I(2)).0.unwrap();
        set_local_int(&mut world, &[], O(c), st("N"), I(3)).0.unwrap();
        let l = &world.get(c).unwrap().locals;
        assert!(l.is_changed(crate::world::state::script_variables::LocalKind::Int, "D"));
        assert!(l.is_changed(crate::world::state::script_variables::LocalKind::Int, "N"));
    }

    /// SetLocalInt (0x00656120): the int table alone; a name held as a float, string or object keeps it, and the int
    /// is a variable of its own.
    #[test]
    fn set_local_int_0x00656120_writes_the_int_table_alone() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.floats.insert("V".to_owned(), 1.5);
        l.strings.insert("V".to_owned(), "s".to_owned());
        l.objects.insert("V".to_owned(), a);
        set_local_int(&mut world, &[], O(c), st("V"), I(9)).0.unwrap();
        let l = &world.get(c).unwrap().locals;
        assert_eq!(l.ints.get("V"), Some(&9));
        assert_eq!(l.floats.get("V"), Some(&1.5));
        assert_eq!(l.strings.get("V").map(String::as_str), Some("s"));
        assert_eq!(l.objects.get("V"), Some(&a));
    }

    /// SetLocalInt (0x00656120): an area (type byte 4, 0x006561E7) and the module (3, 0x006561FC) are written in their
    /// own tables.
    #[test]
    fn set_local_int_0x00656120_writes_an_areas_and_the_modules_own_table() {
        let mut world = World::default();
        let module = world.module();
        let a = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        set_local_int(&mut world, &[], O(a), st("N"), I(1)).0.unwrap();
        set_local_int(&mut world, &[], O(module), st("N"), I(2)).0.unwrap();
        assert_eq!(world.get(a).unwrap().locals.ints.get("N"), Some(&1));
        assert_eq!(world.get(module).unwrap().locals.ints.get("N"), Some(&2));
    }

    /// SetLocalInt (0x00656120): the party, a world map and a pin have no table (slot 0x18 null, `JZ` at 0x00656214):
    /// nothing is written and the script goes on.
    #[test]
    fn set_local_int_0x00656120_writes_nothing_on_an_object_with_no_table() {
        let mut world = World::default();
        let module = world.module();
        let party = world.party();
        let map = world.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for o in [party, map, pin] {
            let (r, _) = set_local_int(&mut world, &[], O(o), st("N"), I(5));
            assert!(r.is_ok(), "{o:x}");
            assert!(world.get(o).unwrap().locals.ints.get("N").is_none(), "{o:x}");
        }
    }

    /// SetLocalInt (0x00656120): an id GetGameObjectById does not find writes nothing, with no error (0x006561E2).
    #[test]
    fn set_local_int_0x00656120_writes_nothing_for_an_id_not_found() {
        let mut world = World::default();
        for o in [0xDEAD, OBJECT_INVALID] {
            let (r, _) = set_local_int(&mut world, &[], O(o), st("N"), I(5));
            assert!(r.is_ok(), "{o:x}");
        }
        assert!(world.get(0xDEAD).is_none());
    }

    /// SetLocalInt (0x00656120): a failed pop of the object (0x00656185), the name (0x006561B0) or the int (0x006561CC)
    /// fails the script; the int's is popped before the lookup, so an object not found fails the same.
    #[test]
    fn set_local_int_0x00656120_fails_on_a_failed_pop() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        assert!(set_local_int(&mut world, &[], I(1), st("N"), I(5)).0.is_err(), "object");
        assert!(set_local_int(&mut world, &[], O(c), I(1), I(5)).0.is_err(), "name");
        assert!(set_local_int(&mut world, &[], O(c), st("N"), F(5.0)).0.is_err(), "int");
        assert!(
            set_local_int(&mut world, &[], O(0xDEAD), st("N"), F(5.0)).0.is_err(),
            "int, no object"
        );
        assert!(world.get(c).unwrap().locals.ints.get("N").is_none());
    }

    /// SetLocalInt (0x00656120): create 0 (`PUSH 0x0` at 0x0065624B): with the locals declared first, a name the int table
    /// does not hold is not made (`JZ` at 0x00703DC3), and a declared one is overwritten.
    #[test]
    fn set_local_int_0x00656120_creates_no_variable() {
        struct Declared;
        impl crate::world::game::Data for Declared {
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
        fn set(world: &mut World, object: u32, name: &str, value: i32) {
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(I(value)),
                    Op::Const(st(name)),
                    Op::Const(O(object)),
                    Op::Action {
                        command: SET_LOCAL_INT,
                        args: 3,
                    },
                    Op::Retn,
                ],
            ));
            let mut machine = Machine::default();
            machine.caller = world.module();
            let mut f = crate::scripting::delivery::functions(world);
            f.game.tables = Some(&Declared);
            machine.run(&script, &mut f).unwrap();
        }
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.ints.declare("KNOWN".to_owned(), 1);
        // Declared as a float alone: the int table does not hold it.
        l.floats.declare("FLOAT".to_owned(), 1.0);
        for name in ["NEW", "FLOAT"] {
            set(&mut world, c, name, 7);
            assert!(world.get(c).unwrap().locals.ints.get(name).is_none(), "{name}");
        }
        set(&mut world, c, "KNOWN", 7);
        assert_eq!(world.get(c).unwrap().locals.ints.get("KNOWN"), Some(&7));
    }

    /// SetLocalInt (0x00656120) pushes nothing: what was under its arguments is left as it was.
    #[test]
    fn set_local_int_0x00656120_pushes_nothing() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let (r, stack) = set_local_int(&mut world, &[F(1.5)], O(c), st("N"), I(5));
        assert!(r.is_ok());
        assert_eq!(stack, [F(1.5)]);
    }

    /// SetLocalFloat (0x00656420) run on its own: the float, the name, then the object pushed (the object on top), with
    /// `below` under them and `data` as the host's; the run's result and the stack it leaves.
    fn set_local_float(
        world: &mut World,
        data: Option<&dyn crate::world::game::Data>,
        below: &[Value],
        object: Value,
        name: Value,
        value: Value,
    ) -> (Result<(), crate::scripting::machine::Error>, Vec<Value>) {
        let mut ops: Vec<Op> = below.iter().cloned().map(Op::Const).collect();
        ops.extend([
            Op::Const(value),
            Op::Const(name),
            Op::Const(object),
            Op::Action {
                command: SET_LOCAL_FLOAT,
                args: 3,
            },
            Op::Retn,
        ]);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = world.module();
        let mut f = crate::scripting::delivery::functions(world);
        f.game.tables = data;
        let result = machine.run(&script, &mut f);
        (result, machine.stack().to_vec())
    }

    /// SetLocalFloat (0x00656420): the object, the name, then the float popped; the float stored as given, which
    /// GetLocalFloat (0x00656290) gives back, and a second set overwrites it.
    #[test]
    fn set_local_float_0x00656420_stores_the_float_under_the_name() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        set_local_float(&mut world, None, &[], O(c), st("F"), F(2.75))
            .0
            .unwrap();
        assert_eq!(world.get(c).unwrap().locals.floats.get("F"), Some(&2.75));
        assert_eq!(call(&mut world, a, GET_LOCAL_FLOAT, &[O(c), st("F")]), [F(2.75)]);
        set_local_float(&mut world, None, &[], O(c), st("F"), F(-0.125))
            .0
            .unwrap();
        assert_eq!(world.get(c).unwrap().locals.floats.get("F"), Some(&-0.125));
    }

    /// SetLocalFloat (0x00656420): the store's flag 1 (0x00656549) sets the variable's changed byte, a declared
    /// variable's too.
    #[test]
    fn set_local_float_0x00656420_marks_the_variable_changed() {
        use crate::world::state::script_variables::LocalKind;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world.get_mut(c).unwrap().locals.floats.declare("D".to_owned(), 1.0);
        assert!(!world.get(c).unwrap().locals.is_changed(LocalKind::Float, "D"));
        set_local_float(&mut world, None, &[], O(c), st("D"), F(2.0)).0.unwrap();
        assert!(world.get(c).unwrap().locals.is_changed(LocalKind::Float, "D"));
    }

    /// SetLocalFloat (0x00656420): create 0 (0x0065654B): with the locals declared first, a name the float table does not
    /// hold is not made, and a declared one is overwritten.
    #[test]
    fn set_local_float_0x00656420_creates_no_variable() {
        struct Declared;
        impl crate::world::game::Data for Declared {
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
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.floats.declare("KNOWN".to_owned(), 1.0);
        // Declared as an int alone: the float table does not hold it.
        l.ints.declare("INT".to_owned(), 1);
        for name in ["NEW", "INT"] {
            set_local_float(&mut world, Some(&Declared), &[], O(c), st(name), F(7.5))
                .0
                .unwrap();
            assert!(world.get(c).unwrap().locals.floats.get(name).is_none(), "{name}");
        }
        set_local_float(&mut world, Some(&Declared), &[], O(c), st("KNOWN"), F(7.5))
            .0
            .unwrap();
        assert_eq!(world.get(c).unwrap().locals.floats.get("KNOWN"), Some(&7.5));
    }

    /// SetLocalFloat (0x00656420): the float table alone (type 2); a name held as an int, string or object keeps it.
    #[test]
    fn set_local_float_0x00656420_writes_the_float_table_alone() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.ints.insert("V".to_owned(), 3);
        l.strings.insert("V".to_owned(), "s".to_owned());
        l.objects.insert("V".to_owned(), a);
        set_local_float(&mut world, None, &[], O(c), st("V"), F(9.5)).0.unwrap();
        let l = &world.get(c).unwrap().locals;
        assert_eq!(l.floats.get("V"), Some(&9.5));
        assert_eq!(l.ints.get("V"), Some(&3));
        assert_eq!(l.strings.get("V").map(String::as_str), Some("s"));
        assert_eq!(l.objects.get("V"), Some(&a));
    }

    /// SetLocalFloat (0x00656420): an area (type byte 4, 0x006564E7) and the module (3, 0x006564FC) are written in their
    /// own tables.
    #[test]
    fn set_local_float_0x00656420_writes_an_areas_and_the_modules_own_table() {
        let mut world = World::default();
        let module = world.module();
        let a = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        set_local_float(&mut world, None, &[], O(a), st("F"), F(1.5)).0.unwrap();
        set_local_float(&mut world, None, &[], O(module), st("F"), F(2.5))
            .0
            .unwrap();
        assert_eq!(world.get(a).unwrap().locals.floats.get("F"), Some(&1.5));
        assert_eq!(world.get(module).unwrap().locals.floats.get("F"), Some(&2.5));
    }

    /// SetLocalFloat (0x00656420): the party, a world map and a pin have no table (`JZ` at 0x00656514): nothing is
    /// written and the script goes on.
    #[test]
    fn set_local_float_0x00656420_writes_nothing_on_an_object_with_no_table() {
        let mut world = World::default();
        let module = world.module();
        let party = world.party();
        let map = world.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for o in [party, map, pin] {
            let (r, _) = set_local_float(&mut world, None, &[], O(o), st("F"), F(5.0));
            assert!(r.is_ok(), "{o:x}");
            assert!(world.get(o).unwrap().locals.floats.get("F").is_none(), "{o:x}");
        }
    }

    /// SetLocalFloat (0x00656420): an id GetGameObjectById does not find writes nothing, with no error (0x006564E2).
    #[test]
    fn set_local_float_0x00656420_writes_nothing_for_an_id_not_found() {
        let mut world = World::default();
        for o in [0xDEAD, OBJECT_INVALID] {
            let (r, _) = set_local_float(&mut world, None, &[], O(o), st("F"), F(5.0));
            assert!(r.is_ok(), "{o:x}");
        }
        assert!(world.get(0xDEAD).is_none());
    }

    /// SetLocalFloat (0x00656420): a failed pop of the object (0x00656485), the name (0x006564B0) or the float
    /// (0x006564CC) fails the script; the float's comes before the lookup, so an object not found fails the same.
    #[test]
    fn set_local_float_0x00656420_fails_on_a_failed_pop() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        assert!(
            set_local_float(&mut world, None, &[], I(1), st("F"), F(5.0)).0.is_err(),
            "object"
        );
        assert!(
            set_local_float(&mut world, None, &[], O(c), I(1), F(5.0)).0.is_err(),
            "name"
        );
        assert!(
            set_local_float(&mut world, None, &[], O(c), st("F"), I(5)).0.is_err(),
            "float"
        );
        assert!(
            set_local_float(&mut world, None, &[], O(0xDEAD), st("F"), I(5))
                .0
                .is_err(),
            "float, no object"
        );
        assert!(world.get(c).unwrap().locals.floats.get("F").is_none());
        assert!(world.get(c).unwrap().locals.ints.get("F").is_none());
    }

    /// SetLocalFloat (0x00656420) pushes nothing: what was under its arguments is left as it was.
    #[test]
    fn set_local_float_0x00656420_pushes_nothing() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let (r, stack) = set_local_float(&mut world, None, &[I(4)], O(c), st("F"), F(5.0));
        assert!(r.is_ok());
        assert_eq!(stack, [I(4)]);
    }

    /// SetLocalString (0x00656750) run on its own: the string, the name, then the object pushed (the object on top), with
    /// `below` under them and `data` as the host's; the run's result and the stack it leaves.
    fn set_local_string_run(
        world: &mut World,
        data: Option<&dyn crate::world::game::Data>,
        below: &[Value],
        object: Value,
        name: Value,
        value: Value,
    ) -> (Result<(), crate::scripting::machine::Error>, Vec<Value>) {
        let mut ops: Vec<Op> = below.iter().cloned().map(Op::Const).collect();
        ops.extend([
            Op::Const(value),
            Op::Const(name),
            Op::Const(object),
            Op::Action {
                command: SET_LOCAL_STRING,
                args: 3,
            },
            Op::Retn,
        ]);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = world.module();
        let mut f = crate::scripting::delivery::functions(world);
        f.game.tables = data;
        let result = machine.run(&script, &mut f);
        (result, machine.stack().to_vec())
    }

    /// SetLocalString (0x00656750): the object, the name, then the string popped; a creature's or a placeable's table
    /// (slot 0x18's +0x2E0, 0x00656852) takes the string as given, which GetLocalString (0x00656590) gives back, and a
    /// second set overwrites it.
    #[test]
    fn set_local_string_0x00656750_stores_the_string_under_the_name() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let p = world.add(ObjectType::Placeable, "p", "", a, Vec3::ZERO);
        for o in [c, p] {
            set_local_string_run(&mut world, None, &[], O(o), st("S"), st(" Hello, Warden "))
                .0
                .unwrap();
            assert_eq!(
                call(&mut world, a, GET_LOCAL_STRING, &[O(o), st("S")]),
                [st(" Hello, Warden ")],
                "{o:x}"
            );
            set_local_string_run(&mut world, None, &[], O(o), st("S"), st(""))
                .0
                .unwrap();
            assert_eq!(
                world.get(o).unwrap().locals.strings.get("S").map(String::as_str),
                Some(""),
                "{o:x}"
            );
        }
    }

    /// SetLocalString (0x00656750): the store's flag 1 (`PUSH 0x1` at 0x00656878) sets the variable's changed byte
    /// (+0x10, 0x00703E5C), a declared variable's too.
    #[test]
    fn set_local_string_0x00656750_marks_the_variable_changed() {
        use crate::world::state::script_variables::LocalKind;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world
            .get_mut(c)
            .unwrap()
            .locals
            .strings
            .declare("D".to_owned(), String::new());
        assert!(!world.get(c).unwrap().locals.is_changed(LocalKind::Text, "D"));
        set_local_string_run(&mut world, None, &[], O(c), st("D"), st("x"))
            .0
            .unwrap();
        assert!(world.get(c).unwrap().locals.is_changed(LocalKind::Text, "D"));
    }

    /// SetLocalString (0x00656750): create 0 (`PUSH EBX` at 0x0065687A): with the locals declared first, a name the string
    /// table does not hold is not made (`JZ` at 0x00703E46), and a declared one is overwritten.
    #[test]
    fn set_local_string_0x00656750_creates_no_variable() {
        struct Declared;
        impl crate::world::game::Data for Declared {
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
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.strings.declare("KNOWN".to_owned(), String::new());
        // Declared as a float alone: the string table does not hold it.
        l.floats.declare("FLOAT".to_owned(), 1.0);
        for name in ["NEW", "FLOAT"] {
            set_local_string_run(&mut world, Some(&Declared), &[], O(c), st(name), st("v"))
                .0
                .unwrap();
            assert!(world.get(c).unwrap().locals.strings.get(name).is_none(), "{name}");
        }
        set_local_string_run(&mut world, Some(&Declared), &[], O(c), st("KNOWN"), st("v"))
            .0
            .unwrap();
        assert_eq!(
            world.get(c).unwrap().locals.strings.get("KNOWN").map(String::as_str),
            Some("v")
        );
    }

    /// SetLocalString (0x00656750): the string table alone (type 3, 0x00703E3A); a name held as an int, float or object
    /// keeps it.
    #[test]
    fn set_local_string_0x00656750_writes_the_string_table_alone() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.ints.insert("V".to_owned(), 3);
        l.floats.insert("V".to_owned(), 1.5);
        l.objects.insert("V".to_owned(), a);
        set_local_string_run(&mut world, None, &[], O(c), st("V"), st("s"))
            .0
            .unwrap();
        let l = &world.get(c).unwrap().locals;
        assert_eq!(l.strings.get("V").map(String::as_str), Some("s"));
        assert_eq!(l.ints.get("V"), Some(&3));
        assert_eq!(l.floats.get("V"), Some(&1.5));
        assert_eq!(l.objects.get("V"), Some(&a));
    }

    /// SetLocalString (0x00656750): an area (type byte 4, slot 8's +0x260 at 0x00656827) and the module (3, slot 0x1C's
    /// +0x394 at 0x00656838) are written in their own tables.
    #[test]
    fn set_local_string_0x00656750_writes_an_areas_and_the_modules_own_table() {
        let mut world = World::default();
        let module = world.module();
        let a = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        set_local_string_run(&mut world, None, &[], O(a), st("S"), st("area"))
            .0
            .unwrap();
        set_local_string_run(&mut world, None, &[], O(module), st("S"), st("module"))
            .0
            .unwrap();
        assert_eq!(
            world.get(a).unwrap().locals.strings.get("S").map(String::as_str),
            Some("area")
        );
        assert_eq!(
            world.get(module).unwrap().locals.strings.get("S").map(String::as_str),
            Some("module")
        );
    }

    /// SetLocalString (0x00656750): an id GetGameObjectById does not find (`JZ` at 0x00656815), or the party, a world map
    /// or a pin, which have no table (`JZ` at 0x00656847): nothing is written and the script goes on.
    #[test]
    fn set_local_string_0x00656750_writes_nothing_with_no_table() {
        let mut world = World::default();
        let module = world.module();
        let party = world.party();
        let map = world.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for o in [party, map, pin] {
            let (r, _) = set_local_string_run(&mut world, None, &[], O(o), st("S"), st("v"));
            assert!(r.is_ok(), "{o:x}");
            assert!(world.get(o).unwrap().locals.strings.get("S").is_none(), "{o:x}");
        }
        for o in [0xDEAD, OBJECT_INVALID] {
            let (r, _) = set_local_string_run(&mut world, None, &[], O(o), st("S"), st("v"));
            assert!(r.is_ok(), "{o:x}");
        }
        assert!(world.get(0xDEAD).is_none());
    }

    /// SetLocalString (0x00656750): a failed pop of the object (0x006567A8), the name (0x006567E4) or the string
    /// (0x006567F8) fails the script (-639 at 0x006567CF); the string's comes before the lookup, so an object not found
    /// fails the same.
    #[test]
    fn set_local_string_0x00656750_fails_on_a_failed_pop() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        assert!(
            set_local_string_run(&mut world, None, &[], I(1), st("S"), st("v"))
                .0
                .is_err(),
            "object"
        );
        assert!(
            set_local_string_run(&mut world, None, &[], O(c), I(1), st("v"))
                .0
                .is_err(),
            "name"
        );
        assert!(
            set_local_string_run(&mut world, None, &[], O(c), st("S"), I(5))
                .0
                .is_err(),
            "string"
        );
        assert!(
            set_local_string_run(&mut world, None, &[], O(0xDEAD), st("S"), F(5.0))
                .0
                .is_err(),
            "string, no object"
        );
        let l = &world.get(c).unwrap().locals;
        assert!(l.strings.get("S").is_none());
        assert!(l.ints.get("S").is_none());
    }

    /// SetLocalString (0x00656750) pushes nothing (EAX 0 at 0x006568AA): what was under its arguments is left as it was.
    #[test]
    fn set_local_string_0x00656750_pushes_nothing() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let (r, stack) = set_local_string_run(&mut world, None, &[I(4)], O(c), st("S"), st("v"));
        assert!(r.is_ok());
        assert_eq!(stack, [I(4)]);
    }

    /// SetLocalObject (0x00656A50) run on its own: the value, the name, then the object pushed (the object on top), with
    /// `below` under them and `data` as the host's; the run's result and the stack it leaves.
    fn set_local_object_run(
        world: &mut World,
        data: Option<&dyn crate::world::game::Data>,
        below: &[Value],
        object: Value,
        name: Value,
        value: Value,
    ) -> (Result<(), crate::scripting::machine::Error>, Vec<Value>) {
        let mut ops: Vec<Op> = below.iter().cloned().map(Op::Const).collect();
        ops.extend([
            Op::Const(value),
            Op::Const(name),
            Op::Const(object),
            Op::Action {
                command: SET_LOCAL_OBJECT,
                args: 3,
            },
            Op::Retn,
        ]);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = world.module();
        let mut f = crate::scripting::delivery::functions(world);
        f.game.tables = data;
        let result = machine.run(&script, &mut f);
        (result, machine.stack().to_vec())
    }

    /// SetLocalObject (0x00656A50): the object, the name, then the value popped; a creature's, placeable's or item's table
    /// (slot 0x18's +0x2E0, 0x00656B4F) takes the id, which GetLocalObject (0x006568D0) gives back, and a second set
    /// overwrites it.
    #[test]
    fn set_local_object_0x00656a50_stores_the_id_under_the_name() {
        use crate::game::combat::tests::call;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let p = world.add(ObjectType::Placeable, "p", "", a, Vec3::ZERO);
        let i = world.add(ObjectType::Item, "i", "", a, Vec3::ZERO);
        for o in [c, p, i] {
            set_local_object_run(&mut world, None, &[], O(o), st("O"), O(a))
                .0
                .unwrap();
            assert_eq!(call(&mut world, a, GET_LOCAL_OBJECT, &[O(o), st("O")]), [O(a)], "{o:x}");
            set_local_object_run(&mut world, None, &[], O(o), st("O"), O(c))
                .0
                .unwrap();
            assert_eq!(world.get(o).unwrap().locals.objects.get("O"), Some(&c), "{o:x}");
        }
    }

    /// SetLocalObject (0x00656A50): the value is stored as popped (`MOV EDX,[ESP+0x8]` at 0x00656B75), never looked up:
    /// OBJECT_INVALID, a destroyed object's id and a number that was never an object's are kept as they are.
    #[test]
    fn set_local_object_0x00656a50_stores_the_id_unchecked() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let gone = world.add(ObjectType::Creature, "g", "", a, Vec3::ZERO);
        world.destroy(gone);
        for (name, v) in [("INVALID", OBJECT_INVALID), ("GONE", gone), ("NONE", 0xDEAD)] {
            set_local_object_run(&mut world, None, &[], O(c), st(name), O(v))
                .0
                .unwrap();
            assert_eq!(world.get(c).unwrap().locals.objects.get(name), Some(&v), "{name}");
        }
    }

    /// SetLocalObject (0x00656A50): the store's flag 1 (`PUSH 0x1` at 0x00656B79) sets the variable's changed byte, a
    /// declared variable's too.
    #[test]
    fn set_local_object_0x00656a50_marks_the_variable_changed() {
        use crate::world::state::script_variables::LocalKind;
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world
            .get_mut(c)
            .unwrap()
            .locals
            .objects
            .declare("D".to_owned(), OBJECT_INVALID);
        assert!(!world.get(c).unwrap().locals.is_changed(LocalKind::Object, "D"));
        set_local_object_run(&mut world, None, &[], O(c), st("D"), O(a))
            .0
            .unwrap();
        assert!(world.get(c).unwrap().locals.is_changed(LocalKind::Object, "D"));
    }

    /// SetLocalObject (0x00656A50): an area (type byte 4, slot 8's +0x260 at 0x00656B24) and the module (3, slot 0x1C's
    /// +0x394 at 0x00656B35) are written in their own tables.
    #[test]
    fn set_local_object_0x00656a50_writes_an_areas_and_the_modules_own_table() {
        let mut world = World::default();
        let module = world.module();
        let a = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        set_local_object_run(&mut world, None, &[], O(a), st("O"), O(module))
            .0
            .unwrap();
        set_local_object_run(&mut world, None, &[], O(module), st("O"), O(a))
            .0
            .unwrap();
        assert_eq!(world.get(a).unwrap().locals.objects.get("O"), Some(&module));
        assert_eq!(world.get(module).unwrap().locals.objects.get("O"), Some(&a));
    }

    /// SetLocalObject (0x00656A50): the object table alone (ForScript_SetLocalObject 0x00703E70); a name held as an int,
    /// float or string keeps it.
    #[test]
    fn set_local_object_0x00656a50_writes_the_object_table_alone() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.ints.insert("V".to_owned(), 3);
        l.floats.insert("V".to_owned(), 1.5);
        l.strings.insert("V".to_owned(), "s".to_owned());
        set_local_object_run(&mut world, None, &[], O(c), st("V"), O(a))
            .0
            .unwrap();
        let l = &world.get(c).unwrap().locals;
        assert_eq!(l.objects.get("V"), Some(&a));
        assert_eq!(l.ints.get("V"), Some(&3));
        assert_eq!(l.floats.get("V"), Some(&1.5));
        assert_eq!(l.strings.get("V").map(String::as_str), Some("s"));
    }

    /// SetLocalObject (0x00656A50): create 0 (`PUSH 0x0` at 0x00656B7B): with the locals declared first, a name the object
    /// table does not hold is not made, and a declared one is overwritten.
    #[test]
    fn set_local_object_0x00656a50_creates_no_variable() {
        struct Declared;
        impl crate::world::game::Data for Declared {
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
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let l = &mut world.get_mut(c).unwrap().locals;
        l.objects.declare("KNOWN".to_owned(), OBJECT_INVALID);
        // Declared as a string alone: the object table does not hold it.
        l.strings.declare("STRING".to_owned(), String::new());
        for name in ["NEW", "STRING"] {
            set_local_object_run(&mut world, Some(&Declared), &[], O(c), st(name), O(a))
                .0
                .unwrap();
            assert!(world.get(c).unwrap().locals.objects.get(name).is_none(), "{name}");
        }
        set_local_object_run(&mut world, Some(&Declared), &[], O(c), st("KNOWN"), O(a))
            .0
            .unwrap();
        assert_eq!(world.get(c).unwrap().locals.objects.get("KNOWN"), Some(&a));
    }

    /// SetLocalObject (0x00656A50): an id GetGameObjectById does not find (`JZ` at 0x00656B12), or the party, a world map
    /// or a pin, which have no table (`JZ` at 0x00656B44): nothing is written and the script goes on.
    #[test]
    fn set_local_object_0x00656a50_writes_nothing_with_no_table() {
        let mut world = World::default();
        let module = world.module();
        let party = world.party();
        let map = world.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for o in [party, map, pin] {
            let (r, _) = set_local_object_run(&mut world, None, &[], O(o), st("O"), O(module));
            assert!(r.is_ok(), "{o:x}");
            assert!(world.get(o).unwrap().locals.objects.get("O").is_none(), "{o:x}");
        }
        for o in [0xDEAD, OBJECT_INVALID] {
            let (r, _) = set_local_object_run(&mut world, None, &[], O(o), st("O"), O(module));
            assert!(r.is_ok(), "{o:x}");
        }
        assert!(world.get(0xDEAD).is_none());
    }

    /// SetLocalObject (0x00656A50): a failed pop of the object (0x00656A9B), the name (0x00656AC6) or the value
    /// (0x00656AF5) fails the script (-639 at 0x00656AB5 and 0x00656AE0); the value's comes before the lookup, so an
    /// object not found fails the same.
    #[test]
    fn set_local_object_0x00656a50_fails_on_a_failed_pop() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        assert!(
            set_local_object_run(&mut world, None, &[], I(1), st("O"), O(a))
                .0
                .is_err(),
            "object"
        );
        assert!(
            set_local_object_run(&mut world, None, &[], O(c), I(1), O(a)).0.is_err(),
            "name"
        );
        assert!(
            set_local_object_run(&mut world, None, &[], O(c), st("O"), I(5))
                .0
                .is_err(),
            "value"
        );
        assert!(
            set_local_object_run(&mut world, None, &[], O(0xDEAD), st("O"), st("x"))
                .0
                .is_err(),
            "value, no object"
        );
        let l = &world.get(c).unwrap().locals;
        assert!(l.objects.get("O").is_none());
        assert!(l.ints.get("O").is_none());
    }

    /// SetLocalObject (0x00656A50) pushes nothing (EAX 0 at 0x00656B9B): what was under its arguments is left as it was.
    #[test]
    fn set_local_object_0x00656a50_pushes_nothing() {
        let mut world = World::default();
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        let (r, stack) = set_local_object_run(&mut world, None, &[I(4)], O(c), st("O"), O(a));
        assert!(r.is_ok());
        assert_eq!(stack, [I(4)]);
    }

    #[test]
    fn a_local_is_set_only_where_declared_when_the_host_declares_first() {
        // SetLocalInt creates nothing in the exe (create 0, 0x00703BF0; vars.md): a template's VarTable declares every
        // name, and a set of another is dropped. The host turns that on once it loads the declarations.
        struct Declared;
        impl crate::world::game::Data for Declared {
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
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        world.get_mut(c).unwrap().locals.ints.insert("KNOWN".into(), 1);
        let set = |name: &str, data: Option<&dyn crate::world::game::Data>, world: &mut World| {
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(Value::Int(7)),
                    s(name),
                    Op::Const(Value::Object(c)),
                    Op::Action {
                        command: SET_LOCAL_INT,
                        args: 3,
                    },
                    Op::Retn,
                ],
            ));
            let mut f = crate::scripting::delivery::functions(world);
            f.game.tables = data;
            Machine::default().run(&script, &mut f).unwrap();
        };
        set("NEW", Some(&Declared), &mut world);
        assert!(!world.get(c).unwrap().locals.ints.contains_key("NEW"));
        set("KNOWN", Some(&Declared), &mut world);
        assert_eq!(world.get(c).unwrap().locals.ints["KNOWN"], 7);
        set("NEW", None, &mut world);
        assert_eq!(world.get(c).unwrap().locals.ints["NEW"], 7);
    }

    /// GetLocalString(object, name) as a script calls it: the one value it pushes.
    fn get_local_string(w: &mut World, object: u32, name: &str) -> Value {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                s(name),
                Op::Const(O(object)),
                Op::Action {
                    command: GET_LOCAL_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine
            .run(&script, &mut crate::scripting::delivery::functions(w))
            .unwrap();
        match machine.stack() {
            [v] => v.clone(),
            stack => panic!("GetLocalString left {stack:?}"),
        }
    }

    /// SetLocalString(object, name, value) as a script calls it.
    fn set_local_string(w: &mut World, object: u32, name: &str, value: &str) {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                s(value),
                s(name),
                Op::Const(O(object)),
                Op::Action {
                    command: SET_LOCAL_STRING,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        Machine::default()
            .run(&script, &mut crate::scripting::delivery::functions(w))
            .unwrap();
    }

    fn text_value(t: &str) -> Value {
        Value::String(Arc::from(t))
    }

    /// `ForScript_GetLocalString` (0x00702EF0): a string variable found gives its string as stored (the copy of its +0xC at
    /// 0x00702F5C), spaces and case kept.
    #[test]
    fn for_script_get_local_string_0x00702ef0_gives_the_variables_string() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        set_local_string(&mut w, c, "GREETING", " Hello, Warden ");
        assert_eq!(get_local_string(&mut w, c, "GREETING"), text_value(" Hello, Warden "));
        w.get_mut(c)
            .unwrap()
            .locals
            .strings
            .insert("PLAIN".to_string(), "x".to_string());
        assert_eq!(get_local_string(&mut w, c, "PLAIN"), text_value("x"));
    }

    /// 0x00702F54 `JZ` to 0x00702F63: no string variable under the name gives the empty string (g_emptyString 0x00C2BE00).
    #[test]
    fn for_script_get_local_string_0x00702ef0_gives_the_empty_string_for_a_missing_name() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        set_local_string(&mut w, c, "GREETING", "hello");
        assert_eq!(get_local_string(&mut w, c, "FAREWELL"), text_value(""));
        assert_eq!(get_local_string(&mut w, c, ""), text_value(""));
    }

    /// `FindVariable`'s type 3 (`PUSH 0x3` at 0x00702F40) walks the string variables' array (this + 3 × 0x10) alone: with an
    /// int, a float and an object of the name but no string, the empty string is copied (0x00702F6F).
    #[test]
    fn for_script_get_local_string_0x00702ef0_reads_the_string_table_alone() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let l = &mut w.get_mut(c).unwrap().locals;
        l.ints.insert("SHARED".to_string(), 7);
        l.floats.insert("SHARED".to_string(), 2.5);
        l.objects.insert("SHARED".to_string(), c);
        assert_eq!(get_local_string(&mut w, c, "SHARED"), text_value(""));
        set_local_string(&mut w, c, "SHARED", "s");
        assert_eq!(get_local_string(&mut w, c, "SHARED"), text_value("s"));
        assert_eq!(w.get(c).unwrap().locals.ints.get("SHARED"), Some(&7));
    }

    /// `CCPlaceable::HasLosMask` (0x0074D250) reads the door's PLC_AT_DEST_AREA_TAG through 0x00702EF0: set by SetLocalString
    /// to an area's tag, the door is a transition; never set, or set empty (the empty string either way), it is not.
    #[test]
    fn for_script_get_local_string_0x00702ef0_is_what_has_los_mask_reads() {
        let mut w = World::default();
        let door = w.add(ObjectType::Placeable, "d", "d", w.module(), Vec3::ZERO);
        w.get_mut(door).unwrap().state.insert(
            "base_type",
            crate::game::combat::attack::line_of_sight::SIGHT_BLOCKING_DOOR,
        );
        assert!(
            !crate::game::combat::attack::line_of_sight::has_los_mask(w.get(door).unwrap()),
            "no local: the empty string"
        );
        set_local_string(
            &mut w,
            door,
            crate::game::combat::attack::line_of_sight::PLC_AT_DEST_AREA_TAG,
            "",
        );
        assert!(
            !crate::game::combat::attack::line_of_sight::has_los_mask(w.get(door).unwrap()),
            "set empty"
        );
        set_local_string(
            &mut w,
            door,
            crate::game::combat::attack::line_of_sight::PLC_AT_DEST_AREA_TAG,
            "den01al",
        );
        assert_eq!(
            get_local_string(
                &mut w,
                door,
                crate::game::combat::attack::line_of_sight::PLC_AT_DEST_AREA_TAG
            ),
            text_value("den01al")
        );
        assert!(crate::game::combat::attack::line_of_sight::has_los_mask(
            w.get(door).unwrap()
        ));
    }
}

/// Script commands as a script runs them, through the machine and the host's `Data`: the ini reader, the locals, the log
/// and the maths and string commands.
#[cfg(test)]
mod script_command_tests {
    use crate::scripting::commands::machine::tests_support::script_command_tests::{Declared, text};
    use crate::scripting::commands::names::{GET_LOCAL_OBJECT, SET_LOCAL_FLOAT, SET_LOCAL_OBJECT, SET_LOCAL_STRING};
    use crate::scripting::machine::{Machine, Op, Script};
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::world::World;
    use std::sync::Arc;

    /// `ForScript_SetLocalFloat` (0x00703DF0) and `ForScript_SetLocalString` (0x00703E30) ask for no creation (create 0, 0x00703E03,
    /// 0x00703E46): a name the object's table declares takes the value, an undeclared name is left alone.
    #[test]
    fn set_local_0x00703df0_and_0x00703e30_store_only_a_declared_name() {
        let mut world = World::default();
        let hero = world.hero();
        world
            .get_mut(hero)
            .unwrap()
            .locals
            .floats
            .insert("DECLARED".into(), 0.0);
        world
            .get_mut(hero)
            .unwrap()
            .locals
            .strings
            .insert("DECLARED".into(), String::new());
        let o = |h| Value::Object(h);
        let ops = vec![
            Op::Const(Value::Float(2.5)),
            Op::Const(text("DECLARED")),
            Op::Const(o(hero)),
            Op::Action {
                command: SET_LOCAL_FLOAT,
                args: 3,
            },
            Op::Const(Value::Float(2.5)),
            Op::Const(text("UNDECLARED")),
            Op::Const(o(hero)),
            Op::Action {
                command: SET_LOCAL_FLOAT,
                args: 3,
            },
            Op::Const(text("x")),
            Op::Const(text("DECLARED")),
            Op::Const(o(hero)),
            Op::Action {
                command: SET_LOCAL_STRING,
                args: 3,
            },
            Op::Const(text("x")),
            Op::Const(text("UNDECLARED")),
            Op::Const(o(hero)),
            Op::Action {
                command: SET_LOCAL_STRING,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = hero;
        let mut functions = crate::scripting::delivery::functions(&mut world);
        functions.game.tables = Some(&Declared);
        machine.run(&script, &mut functions).unwrap();
        let locals = &world.get(hero).unwrap().locals;
        assert_eq!(locals.floats.get("DECLARED"), Some(&2.5));
        assert_eq!(locals.strings.get("DECLARED").map(String::as_str), Some("x"));
        assert!(!locals.floats.contains_key("UNDECLARED"));
        assert!(!locals.strings.contains_key("UNDECLARED"));
    }

    /// SetLocalFloat (SETLOCALFLOAT 0x00656420 into ForScript_SetLocalFloat 0x00703DF0, create 0 and flag 1) run by a
    /// script on the hero, with the locals declared first.
    fn set_local_float(world: &mut World, name: &str, value: f32) {
        let hero = world.hero();
        let ops = vec![
            Op::Const(Value::Float(value)),
            Op::Const(text(name)),
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: SET_LOCAL_FLOAT,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = hero;
        let mut functions = crate::scripting::delivery::functions(world);
        functions.game.tables = Some(&Declared);
        machine.run(&script, &mut functions).unwrap();
    }

    /// ForScript_SetLocalFloat (0x00703DF0): a float set on a name the float table holds replaces its value
    /// (`MOV [EAX+0xC], ECX` at 0x00703E0E).
    #[test]
    fn for_script_set_local_float_0x00703df0_replaces_a_held_value() {
        let mut world = World::default();
        let hero = world.hero();
        world.get_mut(hero).unwrap().locals.floats.declare("F".into(), 1.0);
        set_local_float(&mut world, "F", 4.5);
        assert_eq!(world.get(hero).unwrap().locals.floats.get("F"), Some(&4.5));
    }

    /// ForScript_SetLocalFloat (0x00703DF0) with create 0 (`PUSH 0x0` at 0x0065654B): a name the float table lacks is
    /// not made and nothing is written (`JZ` at 0x00703E03).
    #[test]
    fn for_script_set_local_float_0x00703df0_makes_nothing_with_create_0() {
        let mut world = World::default();
        let hero = world.hero();
        set_local_float(&mut world, "MISSING", 4.5);
        let floats = &world.get(hero).unwrap().locals.floats;
        assert!(!floats.contains_key("MISSING"));
        assert!(!floats.is_changed("MISSING"));
    }

    /// ForScript_SetLocalFloat (0x00703DF0) with create 1, as the VarTable reader (0x00704240) calls it: a name the float
    /// table lacks is made and takes the value.
    #[test]
    fn for_script_set_local_float_0x00703df0_makes_a_missing_name_with_create_1() {
        let mut locals = crate::world::state::script_variables::Locals::default();
        locals.floats.set_local("NEW".into(), 2.5, false);
        assert_eq!(locals.floats.get("NEW"), Some(&2.5));
    }

    /// ForScript_SetLocalFloat (0x00703DF0) looks in the float table alone (`PUSH 0x2` at 0x00703DF9): a name declared
    /// only as an int is missing for the float set, which writes nothing, the int untouched.
    #[test]
    fn for_script_set_local_float_0x00703df0_reads_the_float_table_alone() {
        let mut world = World::default();
        let hero = world.hero();
        world.get_mut(hero).unwrap().locals.ints.declare("N".into(), 3);
        set_local_float(&mut world, "N", 4.5);
        let locals = &world.get(hero).unwrap().locals;
        assert!(!locals.floats.contains_key("N"));
        assert_eq!(locals.ints.get("N"), Some(&3));
        assert!(!locals.ints.is_changed("N"));
    }

    /// ForScript_SetLocalFloat (0x00703DF0): a non-zero flag sets the record's changed byte (`MOV byte [EAX+0x10], 1` at
    /// 0x00703E13); SETLOCALFLOAT passes 1 (`PUSH 0x1` at 0x00656549), so a script's set marks a declared variable changed.
    #[test]
    fn for_script_set_local_float_0x00703df0_flag_1_sets_the_changed_byte() {
        let mut world = World::default();
        let hero = world.hero();
        world.get_mut(hero).unwrap().locals.floats.declare("F".into(), 1.0);
        assert!(!world.get(hero).unwrap().locals.floats.is_changed("F"));
        set_local_float(&mut world, "F", 4.5);
        assert!(world.get(hero).unwrap().locals.floats.is_changed("F"));
    }

    /// ForScript_SetLocalFloat (0x00703DF0): a flag of 0 stores the value and leaves the changed byte as it was (`JZ` at
    /// 0x00703E11): clear stays clear, set stays set.
    #[test]
    fn for_script_set_local_float_0x00703df0_flag_0_leaves_the_changed_byte() {
        let mut locals = crate::world::state::script_variables::Locals::default();
        locals.floats.declare("CLEAR".into(), 1.0);
        locals.floats.insert("SET".into(), 1.0);
        locals.floats.set_local("CLEAR".into(), 2.0, false);
        locals.floats.set_local("SET".into(), 3.0, false);
        assert_eq!(locals.floats.get("CLEAR"), Some(&2.0));
        assert_eq!(locals.floats.get("SET"), Some(&3.0));
        assert!(!locals.floats.is_changed("CLEAR"));
        assert!(locals.floats.is_changed("SET"));
    }

    /// SetLocalString (SETLOCALSTRING 0x00656750 into ForScript_SetLocalString 0x00703E30, create 0 and flag 1) run by a
    /// script on the hero, with the locals declared first.
    fn set_local_string(world: &mut World, name: &str, value: &str) {
        let hero = world.hero();
        let ops = vec![
            Op::Const(text(value)),
            Op::Const(text(name)),
            Op::Const(Value::Object(hero)),
            Op::Action {
                command: SET_LOCAL_STRING,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = hero;
        let mut functions = crate::scripting::delivery::functions(world);
        functions.game.tables = Some(&Declared);
        machine.run(&script, &mut functions).unwrap();
    }

    /// ForScript_SetLocalString (0x00703E30): a string set on a name the string table holds replaces its value
    /// (`std::wstring::operator=` at 0x00703E50 on the record's +0xC).
    #[test]
    fn for_script_set_local_string_0x00703e30_replaces_a_held_value() {
        let mut world = World::default();
        let hero = world.hero();
        world
            .get_mut(hero)
            .unwrap()
            .locals
            .strings
            .declare("S".into(), "old".into());
        set_local_string(&mut world, "S", "new");
        assert_eq!(
            world.get(hero).unwrap().locals.strings.get("S").map(String::as_str),
            Some("new")
        );
    }

    /// ForScript_SetLocalString (0x00703E30) with create 0, as SETLOCALSTRING passes it: a name the string table lacks
    /// is not made and nothing is written (`JZ` at 0x00703E46).
    #[test]
    fn for_script_set_local_string_0x00703e30_makes_nothing_with_create_0() {
        let mut world = World::default();
        let hero = world.hero();
        set_local_string(&mut world, "MISSING", "x");
        let strings = &world.get(hero).unwrap().locals.strings;
        assert!(!strings.contains_key("MISSING"));
        assert!(!strings.is_changed("MISSING"));
    }

    /// ForScript_SetLocalString (0x00703E30): a non-zero flag sets the record's changed byte (`MOV byte [ESI+0x10], 1`
    /// at 0x00703E5C); SETLOCALSTRING passes 1, so a script's set marks a declared variable changed.
    #[test]
    fn for_script_set_local_string_0x00703e30_flag_1_sets_the_changed_byte() {
        let mut world = World::default();
        let hero = world.hero();
        world
            .get_mut(hero)
            .unwrap()
            .locals
            .strings
            .declare("S".into(), String::new());
        assert!(!world.get(hero).unwrap().locals.strings.is_changed("S"));
        set_local_string(&mut world, "S", "x");
        assert!(world.get(hero).unwrap().locals.strings.is_changed("S"));
    }

    /// ForScript_SetLocalString (0x00703E30) with create 1 and flag 0, as the VarTable reader (0x00704240) calls it for
    /// a template: a missing name is made with the value, and the changed byte is left as it was (`JZ` at 0x00703E5A):
    /// clear stays clear, set stays set.
    #[test]
    fn for_script_set_local_string_0x00703e30_create_1_flag_0_makes_the_name_unchanged() {
        let mut locals = crate::world::state::script_variables::Locals::default();
        locals.strings.insert("SET".into(), "a".into());
        locals.strings.set_local("NEW".into(), "b".into(), false);
        locals.strings.set_local("SET".into(), "c".into(), false);
        assert_eq!(locals.strings.get("NEW").map(String::as_str), Some("b"));
        assert_eq!(locals.strings.get("SET").map(String::as_str), Some("c"));
        assert!(!locals.strings.is_changed("NEW"));
        assert!(locals.strings.is_changed("SET"));
    }

    /// ForScript_SetLocalString (0x00703E30) looks in the string table alone (`PUSH 0x3` at 0x00703E3A): a name declared
    /// only as an int is missing for the string set, which writes nothing, the int untouched.
    #[test]
    fn for_script_set_local_string_0x00703e30_reads_the_string_table_alone() {
        let mut world = World::default();
        let hero = world.hero();
        world.get_mut(hero).unwrap().locals.ints.declare("N".into(), 3);
        set_local_string(&mut world, "N", "x");
        let locals = &world.get(hero).unwrap().locals;
        assert!(!locals.strings.contains_key("N"));
        assert_eq!(locals.ints.get("N"), Some(&3));
        assert!(!locals.ints.is_changed("N"));
    }

    /// Runs `SetLocalObject(object, name, value)` by `caller` under a host whose locals are declared first, then
    /// `GetLocalObject(object, name)`: what the read answers.
    fn set_then_get_local_object(world: &mut World, object: u32, name: &str, value: u32) -> Vec<Value> {
        let ops = vec![
            Op::Const(Value::Object(value)),
            Op::Const(text(name)),
            Op::Const(Value::Object(object)),
            Op::Action {
                command: SET_LOCAL_OBJECT,
                args: 3,
            },
            Op::Const(text(name)),
            Op::Const(Value::Object(object)),
            Op::Action {
                command: GET_LOCAL_OBJECT,
                args: 2,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = object;
        let mut functions = crate::scripting::delivery::functions(world);
        functions.game.tables = Some(&Declared);
        machine.run(&script, &mut functions).unwrap();
        machine.stack().to_vec()
    }

    /// `ForScript_SetLocalObject` (0x00703E70) looks the name up in the object table alone (type 4, `PUSH 0x4` at
    /// 0x00703E79): an int of the same name does not let it store, and is left as it was.
    #[test]
    fn set_local_object_0x00703e70_looks_in_the_object_table_alone() {
        let mut world = World::default();
        let hero = world.hero();
        world.get_mut(hero).unwrap().locals.ints.declare("SAME".into(), 5);
        let read = set_then_get_local_object(&mut world, hero, "SAME", hero);
        assert_eq!(read, [Value::Object(OBJECT_INVALID)]);
        let locals = &world.get(hero).unwrap().locals;
        assert!(!locals.objects.contains_key("SAME"));
        assert_eq!(locals.ints.get("SAME"), Some(&5));
        assert!(!locals.ints.is_changed("SAME"));
    }

    /// SETLOCALOBJECT (0x00656A50) asks for no creation: an undeclared name makes FindOrCreateVariable (0x00703BF0) answer
    /// null, and the `JZ` at 0x00703E83 writes nothing; GetLocalObject still answers OBJECT_INVALID.
    #[test]
    fn set_local_object_0x00703e70_makes_no_undeclared_name() {
        let mut world = World::default();
        let hero = world.hero();
        let read = set_then_get_local_object(&mut world, hero, "UNDECLARED", hero);
        assert_eq!(read, [Value::Object(OBJECT_INVALID)]);
        assert!(!world.get(hero).unwrap().locals.objects.contains_key("UNDECLARED"));
    }

    /// A declared object variable takes the id as given (`MOV [EAX+0xC], ECX` at 0x00703E8E), live object or not.
    #[test]
    fn set_local_object_0x00703e70_stores_the_id_as_given() {
        let mut world = World::default();
        let hero = world.hero();
        world
            .get_mut(hero)
            .unwrap()
            .locals
            .objects
            .declare("TARGET".into(), OBJECT_INVALID);
        let read = set_then_get_local_object(&mut world, hero, "TARGET", hero);
        assert_eq!(read, [Value::Object(hero)]);
        let gone = 0x7777;
        assert!(world.get(gone).is_none());
        let read = set_then_get_local_object(&mut world, hero, "TARGET", gone);
        assert_eq!(read, [Value::Object(gone)]);
    }

    /// SETLOCALOBJECT passes the flag 1, so the variable's changed byte is set (0x00703E93) and a save writes it; the
    /// template's declaration (flag 0, `Vars::declare`) leaves it clear.
    #[test]
    fn set_local_object_0x00703e70_sets_the_changed_byte_a_declaration_does_not() {
        let mut world = World::default();
        let hero = world.hero();
        world
            .get_mut(hero)
            .unwrap()
            .locals
            .objects
            .declare("TARGET".into(), OBJECT_INVALID);
        assert!(!world.get(hero).unwrap().locals.objects.is_changed("TARGET"));
        set_then_get_local_object(&mut world, hero, "TARGET", hero);
        assert!(world.get(hero).unwrap().locals.objects.is_changed("TARGET"));
    }
}
