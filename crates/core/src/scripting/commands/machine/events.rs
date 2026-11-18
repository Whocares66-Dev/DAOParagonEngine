//! The event script commands' handlers (Event, SignalEvent, DelayEvent, HandleEvent, the event's getters and setters), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::names::{
    GET_EVENT_CREATOR, GET_EVENT_FLOAT, GET_EVENT_INTEGER, GET_EVENT_OBJECT, GET_EVENT_TYPE, SET_EVENT_INTEGER,
    SET_EVENT_OBJECT,
};
use crate::scripting::commands::{EVENT, EVENT_OBJECT_FILL, Functions, text};
use crate::scripting::events::EventData;
use crate::scripting::machine::Machine;
use crate::scripting::value::{Engine, Value};
use crate::world::state::object::ObjectType;
use std::sync::Arc;

impl Functions<'_> {
    pub(in crate::scripting::commands) fn signal_event(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // With bProcessImmediate the engine delivers at once (`AIMaster::DeliverNow` 0x0064AD80, which calls
        // `ProcessEvent` before it returns, 0x0064ADD0): the object's script runs inside the call, before the
        // calling script goes on (`run_event_script`); without, through AddEventDeltaTime(0, 0) (0x00657EDE), which
        // waits for the next drain and while the world is held (`World::queue_delayed`).
        // The object is the queue's recipient, apart from the event: its target field (+0x28) is not written here
        // (0x00657E40 passes the id to 0x0064ACE0 alone), so an event copied from another keeps its target, as
        // a trap's ENTER does for the creature that stepped in; delivery fills a target of -1 with the receiver
        // (0x006985F0, `events::dispatch`).
        // Left: the game pointer's test (`[g_clientExoApp+0x1AC]`, `JZ` at 0x00657EC1): a script runs inside a
        // loaded module alone, and the world always holds one. The null event, handed on unchecked (0x00657ECA, 0x00657EEC) and run by
        // nothing (`CCObject::RunEventScript` 0x00698960 tests its data): the null handle here is also the one
        // an undefined event variable holds, read as the empty event (`pop_event`). The freed event's
        // destructor (0x00657F18): its drop here.
        let object = m.pop_object()?;
        let e = self.pop_event(m)?;
        // SIGNALEVENT 0x00657E40 (command 105): bProcessImmediate is popped for more than 2 arguments alone (`00657e84
        // CMP argc,2 / JLE 0x00657e9f`), else it stays 0, queued (zeroed at 0x00657E51).
        let immediate = (if args > 2 { m.pop_int()? } else { 0 }) != 0;
        // An id GetGameObjectById does not answer (`JZ` at 0x00657EB1), the party among them (the object array
        // does not hold it, as IsObjectValid finds), has the event freed (0x00657F18): nothing run or queued.
        if self.game.world.get(object).is_none_or(|o| o.kind == ObjectType::Party) {
            return Ok(());
        }
        if immediate {
            self.run_event_script(object, e);
        } else {
            // The entry's caller is the running script's object (`MOV EDX, [ESI+8]` at 0x00657ED3).
            self.game.world.add_event_delta_time_by(m.caller, object, 0, 0, e, None); // CALL 0x00657EDE
        }
        Ok(())
    }

    // Event 0x006580D0: handler (DAOLib dev/script_commands)
    pub(in crate::scripting::commands) fn event(&mut self, m: &mut Machine) -> Result<(), String> {
        let kind = m.pop_int()?;
        let mut e = EventData::new(kind);
        e.creator = m.caller;
        let v = self.event_value(e);
        m.push(v);
        Ok(())
    }

    // IsEventValid 0x006581B0: handler (DAOLib dev/script_commands)
    pub(in crate::scripting::commands) fn is_event_valid(&mut self, m: &mut Machine) -> Result<(), String> {
        let e = self.pop_event(m)?;
        m.push(Value::Int((e.kind != 0).into()));
        Ok(())
    }

    // GetCurrentEvent 0x00658210: handler (DAOLib dev/script_commands)
    pub(in crate::scripting::commands) fn get_current_event(&mut self, m: &mut Machine) -> Result<(), String> {
        // The running object's own current event (0x00658210: the object by command +8, its event at +0x2A8, an area's at
        // +0x3C4 (0x0065825F), the module's at +0x390), the null event for an object with none or one with no
        // variable table's class (the party, a map or a pin: slot 0x18 null and no area or module type). That
        // null is the pointer itself (EDI zeroed at 0x0065821C, pushed as it is at 0x00658287), not a default
        // event: GetEventInteger answers -1 for it, as for GetLocalEvent's.
        let e = self
            .game
            .world
            .get(m.caller)
            .filter(|o| o.kind.has_script_state())
            .and_then(|o| o.current_event.clone());
        let v = match e {
            Some(e) => self.event_value(e),
            None => Value::Engine(Engine { kind: EVENT, id: 0 }),
        };
        m.push(v);
        Ok(())
    }

    // GetEventCreator 0x006582A0, GetEventType 0x00658390, GetEventTarget 0x00659030: handler (DAOLib dev/script_commands)
    /// The handler of `GET_EVENT_CREATOR | GET_EVENT_TYPE | GET_EVENT_TARGET`.
    pub(in crate::scripting::commands) fn get_event_creator(
        &mut self,
        m: &mut Machine,
        command: u16,
    ) -> Result<(), String> {
        let e = self.pop_event(m)?;
        m.push(match command {
            GET_EVENT_CREATOR => Value::Object(e.creator),
            GET_EVENT_TYPE => Value::Int(e.kind),
            _ => Value::Object(e.target),
        });
        Ok(())
    }

    // SetEventCreator 0x00658310: the event popped, then the object (StackPopObject 0x00658343, either failure the
    // script's -639); the creator (+0x24) written only on an event that is there (`JZ` at 0x0065834C), and the
    // pointer pushed back as it is (0x00658361): the null event stays null, its creator still -1.
    pub(in crate::scripting::commands) fn set_event_creator(&mut self, m: &mut Machine) -> Result<(), String> {
        let event = self.pop_event_or_null(m)?;
        let creator = m.pop_object()?;
        let Some(mut e) = event else {
            m.push(Value::Engine(Engine { kind: EVENT, id: 0 }));
            return Ok(());
        };
        e.creator = creator;
        let v = self.event_value(e);
        m.push(v);
        Ok(())
    }

    // SetEventType 0x006583F0: the event popped, then the type (StackPopInteger 0x0065841E, either failure the
    // script's -639); the type (+0x20) written only on an event that is there (`JZ` at 0x0065842C), and the
    // pointer pushed back as it is (0x00658441): the null event stays null, its type still 0.
    pub(in crate::scripting::commands) fn set_event_type(&mut self, m: &mut Machine) -> Result<(), String> {
        let event = self.pop_event_or_null(m)?;
        let kind = m.pop_int()?;
        let Some(mut e) = event else {
            m.push(Value::Engine(Engine { kind: EVENT, id: 0 }));
            return Ok(());
        };
        e.kind = kind;
        let v = self.event_value(e);
        m.push(v);
        Ok(())
    }

    // GetEventInteger 0x00650740, GetEventFloat 0x00650860, GetEventObject 0x00650990, GetEventString 0x00650AB0: handler (DAOLib dev/script_commands)
    /// The handler of `GET_EVENT_INTEGER | GET_EVENT_FLOAT | GET_EVENT_OBJECT | GET_EVENT_STRING`.
    pub(in crate::scripting::commands) fn get_event_integer(
        &mut self,
        m: &mut Machine,
        command: u16,
    ) -> Result<(), String> {
        // GetEventInteger (handler 0x00650740) answers -1 for the null event, without reading its array (0x0065077F).
        let integer = command == GET_EVENT_INTEGER;
        let e = self.pop_event_or_null(m)?;
        let index = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
        if integer && e.is_none() {
            m.push(Value::Int(-1));
            return Ok(());
        }
        let e = e.unwrap_or_else(|| EventData::new(0));
        m.push(match command {
            GET_EVENT_INTEGER => Value::Int(e.ints.get(index).copied().unwrap_or(0)),
            GET_EVENT_FLOAT => Value::Float(e.floats.get(index).copied().unwrap_or(0.0)),
            // GetEventObject (handler 0x00650990, its CALL of CDataArrays::GetObject at 0x006509CF): GetObject answers -1, not
            // OBJECT_INVALID, for an index outside the list, and the handler pushes it as it is (0x006509DB).
            GET_EVENT_OBJECT => Value::Object(e.objects.get(index).copied().unwrap_or(u32::MAX)),
            // GetEventString (handler 0x00650AB0, its CALL of CDataArrays::GetString 0x00A5A2E0 at 0x00650B3A): the
            // string GetString answers is copied (0x00650B44) and pushed (0x00650B54). Outside the list that is
            // GetString's own static empty string (`s_emptyString` 0x00C4C12C, freed at exit by 0x00AD93C0), not the
            // shared s_default (0x00C1D23C) SetEventString(-1) overwrites: always "". Left: the null event, which
            // the handler hands GetString unchecked (ECX from [ESP+4] at 0x00650B35), a fault in the exe; here
            // it reads as the empty event.
            _ => text(e.strings.get(index).cloned().unwrap_or_default()),
        });
        Ok(())
    }

    // SetEventFloat 0x006508F0, SetEventObject 0x00650A10, SetEventString 0x00650BC0: handler (DAOLib dev/script_commands)
    /// The handler of `SET_EVENT_INTEGER | SET_EVENT_FLOAT | SET_EVENT_OBJECT | SET_EVENT_STRING`.
    pub(in crate::scripting::commands) fn set_event_integer(
        &mut self,
        m: &mut Machine,
        command: u16,
    ) -> Result<(), String> {
        // On a copy, pushed back (DAOLib dev/script_commands/events.md: 0x006507C0 and on):
        // the list grown to the index, new slots zero; the object id stored as given. The
        // exe takes the index unsigned: -1 resizes the list to 0, emptying it, and writes
        // the value to a dummy. SetEventFloat, SetEventObject and SetEventString have the same body as
        // SetEventInteger (the setters 0x00A5B7D0, 0x00A5B950 and 0x00A5BA10, events.md); -2 and below
        // ask for ~4G entries, [I] for what follows (an allocation failure).
        // Here -1 empties the list and any lower index changes nothing.
        // SetString's dummy is not a scratch slot: VectorAtOrEmpty 0x004560F0 answers the shared static
        // ECDynArray<ECString>::s_default (0x00C1D23C, `MOV EAX,0xc1d23c` at 0x00456130) and the assignment at
        // 0x00A5BAB5 overwrites it, the empty string every out-of-range read in the exe answers. That write is
        // not ported: only a script passing -1 to SetEventString reaches it (the engine's callers pass fixed
        // indices from 0 up), and Paragon has no such shared default to spoil.
        // SetEventInteger (handler 0x006507C0) leaves the null event as it is: the index and the value are popped
        // (StackPopInteger at 0x006507EE and 0x00650802), SetInteger is skipped (`JZ` at 0x00650810), and the null
        // handle is pushed back, a copy of null being null (CopyGameDefinedStructure 0x00674AF0, type 0).
        if command == SET_EVENT_INTEGER {
            let event = self.pop_event_or_null(m)?;
            let index = m.pop_int()?;
            let value = m.pop_int()?;
            let Some(mut e) = event else {
                m.push(Value::Engine(Engine { kind: EVENT, id: 0 }));
                return Ok(());
            };
            put(&mut e.ints, index, 0, value);
            let v = self.event_value(e);
            m.push(v);
            return Ok(());
        }
        let mut e = self.pop_event(m)?;
        let index = m.pop_int()?;
        fn put<T: Clone>(list: &mut Vec<T>, index: i32, zero: T, value: T) {
            let Ok(index) = usize::try_from(index) else {
                if index == -1 {
                    list.clear();
                }
                return;
            };
            if list.len() <= index {
                list.resize(index + 1, zero);
            }
            list[index] = value;
        }
        match (command, m.pop()?) {
            (116, Value::Float(v)) => put(&mut e.floats, index, 0.0, v),
            (SET_EVENT_OBJECT, Value::Object(v)) => put(&mut e.objects, index, EVENT_OBJECT_FILL, v),
            (120, Value::String(v)) => put(&mut e.strings, index, String::new(), v.to_string()),
            (_, v) => return Err(format!("SetEvent ({command}) given {v:?}")),
        }
        let v = self.event_value(e);
        m.push(v);
        Ok(())
    }

    pub(in crate::scripting::commands) fn handle_event_command(&mut self, m: &mut Machine) -> Result<(), String> {
        // HandleEvent (0x006586D0, DAOLib dev/script_commands/events.md and NCS.md): the
        // script is a resource (R"rules_core.ncs"), cut at its first '.'; an empty one takes
        // OBJECT_SELF's own script. The event is handed at once as HandleEvent_String hands
        // it (hand_on: an area's and the module's script run alone; another object's through
        // 0x006985F0, the gate, the target set to self where it is none, the script, then the
        // listeners), not through engineevents.gda. A script not in the install runs nothing
        // and the caller goes on (handle_event).
        // Left: the null event, which the handler hands on unchecked: 0x006985F0 runs nothing for it (`JZ` at
        // 0x00698621) and the area's 0x0067BFB0 and the module's 0x005FE840 read its type through the null
        // pointer (0x0067BFC5, 0x005FE855), a fault. The null handle here is also the one an undefined event
        // variable holds, read as the empty event (`pop_event`), as SignalEvent takes it; the shipped scripts
        // hand on the event GetCurrentEvent gave them inside an event's own script, never null.
        let e = self.pop_event(m)?;
        let name = m.stack_pop_resource()?; // StackPopResource, 0x0065874C
        let caller = m.caller;
        let stem = name.split_once('.').map_or(&*name, |(stem, _)| stem);
        let name = if stem.is_empty() {
            self.game
                .world
                .get(caller)
                .map(|o| o.script.clone())
                .unwrap_or_default()
        } else {
            stem.to_owned()
        };
        // The handler reads no answer from the run: `CCArea::RunEventScript` (the CALL at 0x0065884C),
        // `CCModule::RunEventScript` (0x00658886) and `CCObject::DeliverEventScript` (0x0065880E) return nothing,
        // each dropping `CVirtualMachine::RunScript`'s EAX (0x0067BFDF, 0x005FE86F, 0x006986A0), and HANDLEEVENT
        // answers 0 (`XOR EAX,EAX` at 0x006588BF). A handed script that fails ends alone; this one goes on.
        if let Err(error) = self.hand_on(caller, e, &name) {
            self.game.print(format!("HandleEvent {name}: {error}"));
        }
        Ok(())
    }

    pub(in crate::scripting::commands) fn delay_event(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // DelayEvent (0x00657F30, DAOLib dev/script_commands/events.md): a non-empty scriptname is the
        // event's own script (+0x2C), as given, the one command that gives an event one; its delivery
        // takes engineevents.gda's first, then that one, then the object's (events::event_script).
        // Left: an empty name leaves the event's +0x2C as it was (`JZ` at 0x00658011), and there is never a
        // name there to keep: every event a script holds is a copy, and CScriptEvent_copy (0x0069CB10)
        // constructs +0x2C empty (0x0069CB66) rather than copying it; the name rides the queued entry here
        // (`Queued::script`). The game pointer's test (`[g_clientExoApp+0x1AC]`, `JZ` at 0x0065800A): a script
        // runs inside a loaded module alone, and the world always holds one. The null event, given no name (`JZ` at 0x00658019) and
        // queued unchecked (0x00658063) for nothing to run (`CCObject::RunEventScript` 0x00698960 tests its
        // data): the null handle here is also the one an undefined event variable holds, read as the empty
        // event (`pop_event`), as SignalEvent takes it. The wide string's and the freed event's destructors
        // (0x004C0DB0, the virtual call at 0x00658084, the event's deleting destructor): their drops here.
        let seconds = m.pop_float()?;
        let object = m.pop_object()?;
        let e = self.pop_event(m)?;
        // DELAYEVENT 0x00657F30 (command 128): the script name is popped for 4 or more arguments alone (`00657faa CMP
        // argc,4 / JL 0x00657fe8`), else it stays the empty string (constructed at 0x00657FA5): none given.
        let script = if args >= 4 { m.pop_string()? } else { Arc::from("") };
        let script = (!script.is_empty()).then(|| script.to_string());
        // AddEventDeltaTime even at 0 s: delivered by AIMaster::Update alone, held with the world. The object
        // receives it; the event's own target field is left as it was (see SignalEvent). The delay goes in as the
        // timer's whole days and milliseconds of the seconds (`SecondsToDays` 0x00A35D80, `SecondsToDayMilliseconds`
        // 0x00A35CF0, as DELAYEVENT 0x00657F30 passes them): a negative count is none, the milliseconds truncated, and exactly one day's
        // seconds is one day and no milliseconds (both loops take an equal count off).
        let (days, ms) = (
            crate::world::state::timer::seconds_to_days(seconds),
            crate::world::state::timer::seconds_to_day_milliseconds(seconds),
        );
        // An object id that is not a live game object queues nothing and the event is freed (0x00657FFA:
        // GetGameObjectById answers null, 0x00658076); the script name is not assigned either. The party is
        // among them: the object array does not hold it (as IsObjectValid finds).
        if self.game.world.get(object).is_some_and(|o| o.kind != ObjectType::Party) {
            // The entry's caller is the running script's object (`MOV ECX, [EBP+8]` at 0x00658064).
            self.game
                .world
                .add_event_delta_time_by(m.caller, object, days, ms, e, script); // CALL 0x0065806F
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use crate::math::Vec3;
    use crate::scripting::commands::EVENT;
    use crate::scripting::commands::machine::tests_support::tests::{
        Table, get_event_float, handle_then_print, r, s, set_event_float, set_event_string, table, with_objects,
        with_strings,
    };
    use crate::scripting::commands::names::{
        DELAY_EVENT, EVENT as EVENT_COMMAND, GET_CURRENT_EVENT, GET_EVENT_INTEGER, GET_EVENT_TARGET, GET_EVENT_TYPE,
        GET_LOCAL_INT, HANDLE_EVENT, HANDLE_EVENT_STRING, INT_TO_STRING, PRINT_OBJECT, PRINT_STRING, SET_LOCAL_INT,
        SIGNAL_EVENT,
    };
    use crate::scripting::commands::names::{GET_EVENT_STRING, SET_EVENT_FLOAT, SET_EVENT_OBJECT, SET_EVENT_STRING};
    use crate::scripting::events::dispatch;
    use crate::scripting::events::{EventData, Queued};
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
    use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
    use crate::world::World;
    use crate::world::state::engine_structures::EngineData;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    /// `ScriptCommand::SETEVENTOBJECT` (0x00650A10) run with these cells, the first on top.
    fn set_event_object_cells(
        world: &mut World,
        cells: &[Value],
    ) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_EVENT_OBJECT,
            args: 3,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.run(&script, &mut crate::scripting::delivery::functions(world))?;
        Ok(machine.stack().to_vec())
    }

    /// SETEVENTOBJECT 0x00650A10 pops the event (0x00650A1F), the index (0x00650A3E), then the object (0x00650A52): a
    /// cell of the wrong type in any of the three fails the command (-639, 0x00650A28).
    #[test]
    fn set_event_object_0x00650a10_a_failed_pop_fails_the_command() {
        let mut world = World::default();
        let id = world.keep(EngineData::Event(with_objects(&[10])));
        let e = Value::Engine(Engine { kind: EVENT, id });
        assert!(set_event_object_cells(&mut world, &[e.clone(), Value::Int(0), Value::Object(7)]).is_ok());
        assert!(set_event_object_cells(&mut world, &[Value::Int(0), Value::Int(0), Value::Object(7)]).is_err());
        assert!(set_event_object_cells(&mut world, &[e.clone(), Value::Float(0.0), Value::Object(7)]).is_err());
        assert!(set_event_object_cells(&mut world, &[e, Value::Int(0), Value::Int(7)]).is_err());
    }

    /// SETEVENTOBJECT 0x00650A10 writes its popped copy and pushes that (0x00650A7A): the event the script passed in
    /// keeps its objects, and the pushed one is a different event.
    #[test]
    fn set_event_object_0x00650a10_leaves_the_event_passed_in() {
        let mut world = World::default();
        let id = world.keep(EngineData::Event(with_objects(&[10, 11])));
        let e = Value::Engine(Engine { kind: EVENT, id });
        let stack = set_event_object_cells(&mut world, &[e, Value::Int(0), Value::Object(99)]).unwrap();
        let [Value::Engine(Engine { kind, id: pushed })] = stack.as_slice() else {
            panic!("one event pushed: {stack:?}");
        };
        assert_eq!(*kind, EVENT);
        match world.engine(id) {
            Some(EngineData::Event(old)) => assert_eq!(old.objects, [10, 11]),
            other => panic!("no event: {other:?}"),
        }
        match world.engine(*pushed) {
            Some(EngineData::Event(new)) => assert_eq!(new.objects, [99, 11]),
            other => panic!("no event: {other:?}"),
        }
    }

    /// GetEventString reads back, from the event SetEventString pushed, the string written and an empty string for a
    /// slot the growth added.
    #[test]
    fn set_string_0x00a5ba10_reads_back_through_get_event_string() {
        fn read_after_set(read: i32) -> Vec<Value> {
            let mut world = World::default();
            let id = world.keep(EngineData::Event(EventData::new(5)));
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    // GetEventString pops the event, then the index: the index lies under SetEventString's result.
                    Op::Const(Value::Int(read)),
                    s("v"),
                    Op::Const(Value::Int(2)),
                    Op::Const(Value::Engine(Engine { kind: EVENT, id })),
                    Op::Action {
                        command: SET_EVENT_STRING,
                        args: 3,
                    },
                    Op::Action {
                        command: GET_EVENT_STRING,
                        args: 2,
                    },
                    Op::Retn,
                ],
            ));
            let mut machine = Machine::default();
            machine
                .run(&script, &mut crate::scripting::delivery::functions(&mut world))
                .unwrap();
            machine.stack().to_vec()
        }
        assert_eq!(read_after_set(2), [Value::String(Arc::from("v"))]);
        assert_eq!(read_after_set(0), [Value::String(Arc::from(""))]);
    }

    /// SETEVENTSTRING 0x00650BC0 writes the string list alone: the pushed event keeps the kind, creator, target and the
    /// other lists (SetString 0x00A5BA10 touches +0x14 only).
    #[test]
    fn set_event_string_0x00650bc0_touches_only_the_string_list() {
        let mut start = with_strings(&["a"]);
        start.ints = vec![1, 2];
        start.floats = vec![0.5];
        start.objects = vec![9];
        start.creator = 7;
        start.target = 8;
        let e = set_event_string(start.clone(), 2, "c");
        assert_eq!(e.strings, ["a", "", "c"]);
        assert_eq!(e.kind, start.kind);
        assert_eq!(e.creator, start.creator);
        assert_eq!(e.target, start.target);
        assert_eq!(e.ints, start.ints);
        assert_eq!(e.floats, start.floats);
        assert_eq!(e.objects, start.objects);
    }

    /// `ScriptCommand::SETEVENTSTRING` (0x00650BC0) run with these cells, the first on top.
    fn set_event_string_cells(
        world: &mut World,
        cells: &[Value],
    ) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SET_EVENT_STRING,
            args: 3,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.run(&script, &mut crate::scripting::delivery::functions(world))?;
        Ok(machine.stack().to_vec())
    }

    /// SETEVENTSTRING 0x00650BC0 pops the event (0x00650C0C), the index (0x00650C3B), then the string (0x00650C4F): a
    /// cell of the wrong type in any of the three fails the command (-639, 0x00650C26).
    #[test]
    fn set_event_string_0x00650bc0_a_failed_pop_fails_the_command() {
        let mut world = World::default();
        let id = world.keep(EngineData::Event(with_strings(&["a"])));
        let e = Value::Engine(Engine { kind: EVENT, id });
        let v = Value::String(Arc::from("v"));
        assert!(set_event_string_cells(&mut world, &[e.clone(), Value::Int(0), v.clone()]).is_ok());
        assert!(set_event_string_cells(&mut world, &[Value::Int(0), Value::Int(0), v.clone()]).is_err());
        assert!(set_event_string_cells(&mut world, &[e.clone(), Value::Float(0.0), v]).is_err());
        assert!(set_event_string_cells(&mut world, &[e, Value::Int(0), Value::Int(7)]).is_err());
    }

    /// SETEVENTSTRING 0x00650BC0 writes its popped copy and pushes that (0x00650C78): the event the script passed in
    /// keeps its strings, and the pushed one is a different event.
    #[test]
    fn set_event_string_0x00650bc0_leaves_the_event_passed_in() {
        let mut world = World::default();
        let id = world.keep(EngineData::Event(with_strings(&["a", "b"])));
        let e = Value::Engine(Engine { kind: EVENT, id });
        let stack = set_event_string_cells(&mut world, &[e, Value::Int(0), Value::String(Arc::from("z"))]).unwrap();
        let [Value::Engine(Engine { kind, id: pushed })] = stack.as_slice() else {
            panic!("one event pushed: {stack:?}");
        };
        assert_eq!(*kind, EVENT);
        match world.engine(id) {
            Some(EngineData::Event(old)) => assert_eq!(old.strings, ["a", "b"]),
            other => panic!("no event: {other:?}"),
        }
        match world.engine(*pushed) {
            Some(EngineData::Event(new)) => assert_eq!(new.strings, ["z", "b"]),
            other => panic!("no event: {other:?}"),
        }
    }

    #[test]
    fn events_queued_delayed_and_handled() {
        let mut world = World::default();
        let creature = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
        world.get_mut(creature).unwrap().script = "creature_core".into();
        // creature_core: print the event's type, then pass it to rules_core.
        let creature_core = Script::assemble(
            "creature_core",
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
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                r("rules_core"),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: HANDLE_EVENT,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        // rules_core: print the event's integer 0, and on a spawn (3) signal itself event 1001
        // with DelayEvent 2 s later.
        let rules_core = Script::assemble(
            "rules_core",
            vec![
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(0)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_INTEGER,
                    args: 2,
                },
                Op::Action {
                    command: INT_TO_STRING,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_TYPE,
                    args: 1,
                },
                Op::Const(Value::Int(3)),
                Op::Equal(crate::scripting::machine::Pair::IntInt),
                Op::Jz(34), // over the DelayEvent call to the RETN: 4 + 6 + 5 + 2 + 6 + 5 bytes after its own 6
                s(""),
                Op::Const(Value::Int(1001)),
                Op::Action {
                    command: EVENT_COMMAND,
                    args: 1,
                },
                Op::SelfObject,
                Op::Const(Value::Float(2.0)),
                Op::Action {
                    command: DELAY_EVENT,
                    args: 4,
                },
                Op::Retn,
            ],
        );
        let mut scripts = Table(
            [("creature_core", creature_core), ("rules_core", rules_core)]
                .into_iter()
                .map(|(n, s)| (n.to_owned(), Arc::new(s)))
                .collect(),
        );
        let mut spawn = EventData::new(3);
        spawn.target = creature;
        spawn.ints = vec![7];
        world.queue(Queued {
            at: 0.0,
            event: spawn,
            script: None,
        });
        let done = dispatch(&mut world, &mut scripts, None);
        assert!(done.ran.iter().all(|r| r.3.is_ok()), "{:?}", done.ran);
        assert_eq!(done.log, ["3", "7"]);
        assert_eq!(world.waiting(), 1);
        // Not yet due; then due two seconds on.
        assert!(dispatch(&mut world, &mut scripts, None).ran.is_empty());
        world.now = 2.0;
        let done = dispatch(&mut world, &mut scripts, None);
        assert_eq!(done.log, ["1001", "0"]);
        assert_eq!(world.waiting(), 0);
    }

    /// The receiver's script for the SignalEvent tests, "recv": SetLocalInt(OBJECT_SELF, "GOT", GetEventType(GetCurrentEvent())).
    fn signal_scripts() -> Table {
        let recv = Script::assemble(
            "recv",
            vec![
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_TYPE,
                    args: 1,
                },
                s("GOT"),
                Op::SelfObject,
                Op::Action {
                    command: SET_LOCAL_INT,
                    args: 3,
                },
                Op::Retn,
            ],
        );
        Table([("recv".to_owned(), Arc::new(recv))].into_iter().collect())
    }

    /// Runs, as the module, `F(1.5)` pushed first, then `SignalEvent(receiver, Event(kind), immediate)` (with `immediate`
    /// left off the call where it is `None`), then `GetLocalInt(receiver, "GOT")`; the stack it leaves.
    fn run_signal(
        world: &mut World,
        scripts: &mut Table,
        receiver: u32,
        kind: i32,
        immediate: Option<i32>,
    ) -> Vec<Value> {
        let mut ops = vec![Op::Const(F(1.5))];
        if let Some(i) = immediate {
            ops.push(Op::Const(I(i)));
        }
        ops.extend([
            Op::Const(I(kind)),
            Op::Action {
                command: EVENT_COMMAND,
                args: 1,
            },
            Op::Const(O(receiver)),
            Op::Action {
                command: SIGNAL_EVENT,
                args: if immediate.is_some() { 3 } else { 2 },
            },
            s("GOT"),
            Op::Const(O(receiver)),
            Op::Action {
                command: GET_LOCAL_INT,
                args: 2,
            },
            Op::Retn,
        ]);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = world.module();
        let mut f = crate::scripting::delivery::functions(world);
        f.game.scripts = Some(scripts);
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    }

    /// A creature in an area whose script is "recv".
    fn signal_receiver(world: &mut World) -> u32 {
        let a = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", a, Vec3::ZERO);
        world.get_mut(c).unwrap().script = "recv".into();
        c
    }

    /// SignalEvent (0x00657E40): with bProcessImmediate the event is delivered at once (AIMaster::DeliverNow at
    /// 0x00657EFC): the receiver's script has run when the calling script reads its local, and nothing is queued.
    #[test]
    fn signal_event_0x00657e40_delivers_at_once_when_immediate() {
        let mut world = World::default();
        let mut scripts = signal_scripts();
        let c = signal_receiver(&mut world);
        assert_eq!(run_signal(&mut world, &mut scripts, c, 5, Some(1)), [F(1.5), I(5)]);
        assert_eq!(world.waiting(), 0);
    }

    /// SignalEvent (0x00657E40): without bProcessImmediate the event is queued with no delay (AddEventDeltaTime(0, 0) at
    /// 0x00657EDE): the calling script goes on first, the receiver's script running at the next drain.
    #[test]
    fn signal_event_0x00657e40_queues_when_not_immediate() {
        let mut world = World::default();
        let mut scripts = signal_scripts();
        let c = signal_receiver(&mut world);
        assert_eq!(run_signal(&mut world, &mut scripts, c, 5, Some(0)), [F(1.5), I(0)]);
        assert_eq!(world.waiting(), 1);
        let done = dispatch(&mut world, &mut scripts, None);
        assert!(done.ran.iter().all(|r| r.3.is_ok()), "{:?}", done.ran);
        assert_eq!(world.waiting(), 0);
        assert_eq!(world.get(c).unwrap().locals.ints.get("GOT"), Some(&5));
    }

    /// SignalEvent (0x00657E40): bProcessImmediate is popped for more than 2 arguments alone (`CMP argc,2 / JLE` at
    /// 0x00657E84), else 0 (0x00657E51): a call of 2 queues the event and leaves the cell under its arguments.
    #[test]
    fn signal_event_0x00657e40_takes_bprocessimmediate_as_0_for_two_arguments() {
        let mut world = World::default();
        let mut scripts = signal_scripts();
        let c = signal_receiver(&mut world);
        assert_eq!(run_signal(&mut world, &mut scripts, c, 5, None), [F(1.5), I(0)]);
        assert_eq!(world.waiting(), 1);
        dispatch(&mut world, &mut scripts, None);
        assert_eq!(world.get(c).unwrap().locals.ints.get("GOT"), Some(&5));
    }

    /// SignalEvent (0x00657E40): an id GetGameObjectById does not answer (`JZ` at 0x00657EB1), the party among them, has
    /// the event freed (0x00657F18): nothing run, nothing queued, immediate or not.
    #[test]
    fn signal_event_0x00657e40_does_nothing_for_an_id_not_found_or_the_party() {
        let mut world = World::default();
        let mut scripts = signal_scripts();
        let party = world.party();
        world.get_mut(party).unwrap().script = "recv".into();
        for o in [0xDEAD, OBJECT_INVALID, party] {
            for immediate in [0, 1] {
                run_signal(&mut world, &mut scripts, o, 5, Some(immediate));
                assert_eq!(world.waiting(), 0, "{o:x} {immediate}");
            }
        }
        assert!(dispatch(&mut world, &mut scripts, None).ran.is_empty());
        assert!(world.get(party).unwrap().locals.ints.get("GOT").is_none());
    }

    /// SignalEvent (0x00657E40): a world map and a pin are found but have no event handler (AIMaster::ProcessEvent
    /// 0x0064A8C0): the event is freed and no script runs, immediate or queued.
    #[test]
    fn signal_event_0x00657e40_runs_nothing_for_a_map_or_a_pin() {
        let mut world = World::default();
        let mut scripts = signal_scripts();
        let module = world.module();
        let map = world.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for o in [map, pin] {
            world.get_mut(o).unwrap().script = "recv".into();
            for immediate in [0, 1] {
                run_signal(&mut world, &mut scripts, o, 5, Some(immediate));
            }
        }
        let done = dispatch(&mut world, &mut scripts, None);
        assert!(!done.ran.iter().any(|r| r.0 == "recv"), "{:?}", done.ran);
        for o in [map, pin] {
            assert!(world.get(o).unwrap().locals.ints.get("GOT").is_none(), "{o:x}");
        }
    }

    /// SignalEvent (0x00657E40): a failed pop of the object (0x00657E60), the event (`JZ` at 0x00657E82) or the int
    /// (`JZ` at 0x00657E9D) fails the script (-639), nothing queued.
    #[test]
    fn signal_event_0x00657e40_fails_on_a_failed_pop() {
        let mut world = World::default();
        let c = signal_receiver(&mut world);
        let event = || {
            [
                Op::Const(I(5)),
                Op::Action {
                    command: EVENT_COMMAND,
                    args: 1,
                },
            ]
        };
        let command = SIGNAL_EVENT;
        let mut cases = Vec::new();
        // The object an int.
        let mut ops = vec![Op::Const(I(0))];
        ops.extend(event());
        ops.extend([Op::Const(I(1)), Op::Action { command, args: 3 }, Op::Retn]);
        cases.push(ops);
        // The event an int.
        cases.push(vec![
            Op::Const(I(0)),
            Op::Const(I(5)),
            Op::Const(O(c)),
            Op::Action { command, args: 3 },
            Op::Retn,
        ]);
        // bProcessImmediate a float.
        let mut ops = vec![Op::Const(F(1.0))];
        ops.extend(event());
        ops.extend([Op::Const(O(c)), Op::Action { command, args: 3 }, Op::Retn]);
        cases.push(ops);
        for ops in cases {
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::delivery::functions(&mut world))
                    .is_err()
            );
            assert_eq!(world.waiting(), 0);
        }
    }

    /// SignalEvent (0x00657E40): nothing pushed (`XOR EAX,EAX` at 0x00657EE3 and 0x00657F01): the three arguments consumed,
    /// the cell under them as it was.
    #[test]
    fn signal_event_0x00657e40_pushes_nothing() {
        let mut world = World::default();
        let c = signal_receiver(&mut world);
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(F(1.5)),
                Op::Const(I(0)),
                Op::Const(I(5)),
                Op::Action {
                    command: EVENT_COMMAND,
                    args: 1,
                },
                Op::Const(O(c)),
                Op::Action {
                    command: SIGNAL_EVENT,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.caller = c;
        machine
            .run(&script, &mut crate::scripting::delivery::functions(&mut world))
            .unwrap();
        assert_eq!(machine.stack(), [F(1.5)]);
    }

    /// [`signal_scripts`] with "own" too: SetLocalInt(OBJECT_SELF, "OWN", 1), the script a DelayEvent may name.
    fn delay_scripts() -> Table {
        let own = Script::assemble(
            "own",
            vec![
                Op::Const(I(1)),
                s("OWN"),
                Op::SelfObject,
                Op::Action {
                    command: SET_LOCAL_INT,
                    args: 3,
                },
                Op::Retn,
            ],
        );
        let mut scripts = signal_scripts();
        scripts.0.insert("own".to_owned(), Arc::new(own));
        scripts
    }

    /// Runs, as the module, `F(1.5)` pushed first, then `DelayEvent(seconds, receiver, Event(kind), script)` (with `script`
    /// left off the call where it is `None`), then, with `read`, `GetLocalInt(receiver, "GOT")`; the stack it leaves.
    fn run_delay(
        world: &mut World,
        scripts: &mut Table,
        receiver: u32,
        kind: i32,
        seconds: f32,
        script: Option<&str>,
        read: bool,
    ) -> Vec<Value> {
        let mut ops = vec![Op::Const(F(1.5))];
        if let Some(name) = script {
            ops.push(s(name));
        }
        ops.extend([
            Op::Const(I(kind)),
            Op::Action {
                command: EVENT_COMMAND,
                args: 1,
            },
            Op::Const(O(receiver)),
            Op::Const(F(seconds)),
            Op::Action {
                command: DELAY_EVENT,
                args: if script.is_some() { 4 } else { 3 },
            },
        ]);
        if read {
            ops.extend([
                s("GOT"),
                Op::Const(O(receiver)),
                Op::Action {
                    command: GET_LOCAL_INT,
                    args: 2,
                },
            ]);
        }
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = world.module();
        let mut f = crate::scripting::delivery::functions(world);
        f.game.scripts = Some(scripts);
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    }

    /// DelayEvent (0x00657F30): the script name is popped for 4 or more arguments alone (`CMP argc,4 / JL` at 0x00657FAA),
    /// else it is empty: a call of 3 queues the event for the object's own script and leaves the cell under its arguments.
    #[test]
    fn delay_event_0x00657f30_takes_no_script_for_three_arguments() {
        let mut world = World::default();
        let mut scripts = delay_scripts();
        let c = signal_receiver(&mut world);
        assert_eq!(
            run_delay(&mut world, &mut scripts, c, 5, 0.0, None, true),
            [F(1.5), I(0)]
        );
        assert_eq!(world.waiting(), 1);
        dispatch(&mut world, &mut scripts, None);
        let l = &world.get(c).unwrap().locals;
        assert_eq!(l.ints.get("GOT"), Some(&5));
        assert!(l.ints.get("OWN").is_none());
    }

    /// DelayEvent (0x00657F30): AddEventDeltaTime (0x0065806F) even at 0 seconds: the event is not delivered inside the
    /// call but at a drain once due, and a delay of 2 seconds is not due before them.
    #[test]
    fn delay_event_0x00657f30_queues_even_at_0_seconds() {
        let mut world = World::default();
        let mut scripts = delay_scripts();
        let c = signal_receiver(&mut world);
        assert_eq!(
            run_delay(&mut world, &mut scripts, c, 5, 0.0, Some(""), true),
            [F(1.5), I(0)]
        );
        assert_eq!(world.waiting(), 1);
        dispatch(&mut world, &mut scripts, None);
        assert_eq!(world.get(c).unwrap().locals.ints.get("GOT"), Some(&5));
        run_delay(&mut world, &mut scripts, c, 6, 2.0, Some(""), false);
        assert!(dispatch(&mut world, &mut scripts, None).ran.is_empty());
        assert_eq!(world.get(c).unwrap().locals.ints.get("GOT"), Some(&5));
        world.now += 2.0;
        dispatch(&mut world, &mut scripts, None);
        assert_eq!(world.get(c).unwrap().locals.ints.get("GOT"), Some(&6));
        assert_eq!(world.waiting(), 0);
    }

    /// DelayEvent (0x00657F30): a non-empty script name is the event's own script (+0x2C, 0x00658023), run at delivery in
    /// place of the object's where engineevents.gda names none; an empty one leaves the object's.
    #[test]
    fn delay_event_0x00657f30_runs_the_named_script_in_place_of_the_objects() {
        let mut world = World::default();
        let mut scripts = delay_scripts();
        let c = signal_receiver(&mut world);
        run_delay(&mut world, &mut scripts, c, 5, 0.0, Some("own"), false);
        dispatch(&mut world, &mut scripts, None);
        let l = &world.get(c).unwrap().locals;
        assert_eq!(l.ints.get("OWN"), Some(&1));
        assert!(l.ints.get("GOT").is_none());
        run_delay(&mut world, &mut scripts, c, 5, 0.0, Some(""), false);
        dispatch(&mut world, &mut scripts, None);
        assert_eq!(world.get(c).unwrap().locals.ints.get("GOT"), Some(&5));
    }

    /// DelayEvent (0x00657F30): an id GetGameObjectById does not answer (`JZ` at 0x00657FFA), the party among them, queues
    /// nothing and has the event freed (0x00658084).
    #[test]
    fn delay_event_0x00657f30_queues_nothing_for_an_id_not_found_or_the_party() {
        let mut world = World::default();
        let mut scripts = delay_scripts();
        let party = world.party();
        world.get_mut(party).unwrap().script = "recv".into();
        for o in [0xDEAD, OBJECT_INVALID, party] {
            run_delay(&mut world, &mut scripts, o, 5, 0.0, Some(""), false);
            assert_eq!(world.waiting(), 0, "{o:x}");
        }
        assert!(dispatch(&mut world, &mut scripts, None).ran.is_empty());
    }

    /// DelayEvent (0x00657F30): a failed pop of the seconds, the object, the event or the script name (each to -639 at
    /// 0x00657FDE) fails the script, nothing queued.
    #[test]
    fn delay_event_0x00657f30_fails_on_a_failed_pop() {
        let mut world = World::default();
        let c = signal_receiver(&mut world);
        let command = DELAY_EVENT;
        let event = [
            Op::Const(I(5)),
            Op::Action {
                command: EVENT_COMMAND,
                args: 1,
            },
        ];
        // Each case: the four cells pushed last first (script, event, object, seconds), one of the wrong type.
        let cases: Vec<Vec<Op>> = vec![
            [vec![s("")], event.to_vec(), vec![Op::Const(O(c)), Op::Const(I(1))]].concat(),
            [vec![s("")], event.to_vec(), vec![Op::Const(I(1)), Op::Const(F(0.0))]].concat(),
            vec![s(""), Op::Const(I(5)), Op::Const(O(c)), Op::Const(F(0.0))],
            [
                vec![Op::Const(I(1))],
                event.to_vec(),
                vec![Op::Const(O(c)), Op::Const(F(0.0))],
            ]
            .concat(),
        ];
        for mut ops in cases {
            ops.extend([Op::Action { command, args: 4 }, Op::Retn]);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::delivery::functions(&mut world))
                    .is_err()
            );
            assert_eq!(world.waiting(), 0);
        }
    }

    /// DelayEvent (0x00657F30): nothing pushed (`XOR EAX,EAX` at 0x0065809F): the four arguments consumed, the cell under
    /// them as it was.
    #[test]
    fn delay_event_0x00657f30_pushes_nothing() {
        let mut world = World::default();
        let mut scripts = delay_scripts();
        let c = signal_receiver(&mut world);
        assert_eq!(
            run_delay(&mut world, &mut scripts, c, 5, 1.0, Some("own"), false),
            [F(1.5)]
        );
    }

    /// SignalEvent and DelayEvent name the receiver apart from the event: a copied event keeps its target field, and an
    /// event with none is given the receiver at delivery (0x00657E40, 0x006985F0). A trap's ENTER, signalled on to the
    /// trap itself, must still name the creature that stepped in (Glyph of Paralysis paralysed the trap otherwise).
    #[test]
    fn a_signalled_event_keeps_its_target() {
        let mut world = World::default();
        let first = world.add(ObjectType::Creature, "a", "a", world.module(), Vec3::ZERO);
        let second = world.add(ObjectType::Creature, "b", "b", world.module(), Vec3::ZERO);
        let third = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
        world.get_mut(first).unwrap().script = "first_core".into();
        world.get_mut(second).unwrap().script = "second_core".into();
        // first_core: signal the event it holds on to the second, with DelayEvent 1 s on to the second again.
        let first_core = Script::assemble(
            "first_core",
            vec![
                Op::Const(Value::Int(0)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Const(Value::Object(second)),
                Op::Action {
                    command: SIGNAL_EVENT,
                    args: 3,
                },
                s(""),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Const(Value::Object(second)),
                Op::Const(Value::Float(1.0)),
                Op::Action {
                    command: DELAY_EVENT,
                    args: 4,
                },
                Op::Retn,
            ],
        );
        // second_core: print whether the event's target is the third creature.
        let second_core = Script::assemble(
            "second_core",
            vec![
                Op::Const(Value::Int(0)),
                Op::Const(Value::Object(third)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_TARGET,
                    args: 1,
                },
                Op::Equal(crate::scripting::machine::Pair::ObjectObject),
                Op::Action {
                    command: INT_TO_STRING,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        let mut scripts = Table(
            [("first_core", first_core), ("second_core", second_core)]
                .into_iter()
                .map(|(n, s)| (n.to_owned(), Arc::new(s)))
                .collect(),
        );
        // An event for the first, whose target field is the third.
        let mut event = EventData::new(1001);
        event.target = third;
        world.queue_to(
            first,
            Queued {
                at: 0.0,
                event,
                script: None,
            },
        );
        let done = dispatch(&mut world, &mut scripts, None);
        assert!(done.ran.iter().all(|r| r.3.is_ok()), "{:?}", done.ran);
        world.now = 1.0;
        let later = dispatch(&mut world, &mut scripts, None);
        assert!(later.ran.iter().all(|r| r.3.is_ok()), "{:?}", later.ran);
        let seen: Vec<_> = done.log.iter().chain(&later.log).collect();
        assert_eq!(seen, ["1", "1"]);
    }

    /// #232: Denerim's area script hands its events to `zz_denar_core`, which no source has. The
    /// exe's HandleEvent (0x006586D0) runs nothing then, the area's 0x0067BFB0 not reading
    /// RunScript's result, and returns 0, so the area's script goes on.
    #[test]
    fn handle_event_with_a_missing_script_goes_on() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "den200ar", "den200ar", world.module(), Vec3::ZERO);
        world.get_mut(area).unwrap().script = "denar_core".into();
        let mut scripts = table(&[]);
        let log = handle_then_print(&mut world, &mut scripts, area, "zz_denar_core.ncs");
        assert_eq!(
            log,
            [
                format!("no script zz_denar_core for event 1001 of {area}"),
                "after".to_owned()
            ]
        );
    }

    /// A script handed an event by HandleEvent (0x006586D0) or HandleEvent_String (0x006588E0) that fails (here a
    /// division by zero) does not stop the script that handed it on: neither handler reads an answer from the run
    /// (`RunScript`'s EAX dropped at 0x0067BFDF for an area and at 0x006986A0 for an object; the handlers answer 0 at
    /// 0x006588BF and 0x00658A77), so the caller's next instruction runs, and an object's listeners are told after the
    /// failed script as after any other (0x006986B8).
    #[test]
    fn handle_event_goes_on_after_the_handed_script_fails() {
        let mut world = World::default();
        let creature = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
        let listener = world.add(ObjectType::Creature, "l", "l", world.module(), Vec3::ZERO);
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        world.get_mut(listener).unwrap().script = "l_core".into();
        world.listen(creature, listener, 1001);
        let mut scripts = table(&["l_core"]);
        let failing = Script::assemble(
            "failing",
            vec![
                Op::Const(Value::Int(1)),
                Op::Const(Value::Int(0)),
                Op::Div(crate::scripting::machine::Pair::IntInt),
                Op::Retn,
            ],
        );
        scripts.0.insert("failing".to_owned(), Arc::new(failing));
        let heard = format!("{}l_core", crate::scripting::events::LISTENER);
        for (command, name) in [(HANDLE_EVENT, r("failing")), (HANDLE_EVENT_STRING, s("failing"))] {
            for caller in [creature, area] {
                let script = Script::assemble(
                    "caller",
                    vec![
                        name.clone(),
                        Op::Const(Value::Int(1001)),
                        Op::Action {
                            command: EVENT_COMMAND,
                            args: 1,
                        },
                        Op::Action { command, args: 2 },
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
                let mut functions = crate::scripting::delivery::functions(&mut world);
                functions.game.scripts = Some(&mut scripts);
                let result = machine.run(&Arc::new(script), &mut functions);
                let log = functions.game.take_printed();
                assert!(
                    result.is_ok(),
                    "command {command} on {caller}: the caller is not stopped: {result:?}"
                );
                assert_eq!(
                    log.last().map(String::as_str),
                    Some("after"),
                    "command {command} on {caller}"
                );
                assert!(
                    log.iter().any(|l| l.contains("division by zero")),
                    "the failure is logged: {log:?}"
                );
                assert_eq!(
                    log.contains(&heard),
                    caller == creature,
                    "the creature's listener is told after the failed script: {log:?}"
                );
            }
        }
    }

    /// For a creature the event goes through 0x006985F0, which ignores RunScript's result too and
    /// tells the creature's listeners after it; an area's (0x0067BFB0) tells none. An empty name
    /// takes OBJECT_SELF's own script.
    #[test]
    fn handle_event_delivers_by_the_kind_of_object() {
        let mut world = World::default();
        let creature = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
        let listener = world.add(ObjectType::Creature, "l", "l", world.module(), Vec3::ZERO);
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        world.get_mut(creature).unwrap().script = "c_core".into();
        world.get_mut(listener).unwrap().script = "l_core".into();
        world.get_mut(area).unwrap().script = "a_core".into();
        world.listen(creature, listener, 1001);
        world.listen(area, listener, 1001);
        let mut scripts = table(&["c_core", "l_core", "a_core"]);
        let heard = format!("{}l_core", crate::scripting::events::LISTENER);
        let log = handle_then_print(&mut world, &mut scripts, creature, "zz_missing");
        assert_eq!(
            log,
            [
                format!("no script zz_missing for event 1001 of {creature}"),
                heard.clone(),
                format!("{creature:x}"),
                "after".to_owned()
            ]
        );
        let log = handle_then_print(&mut world, &mut scripts, creature, "");
        assert_eq!(
            log,
            [
                "1001c_core".to_owned(),
                format!("{creature:x}"),
                heard,
                format!("{creature:x}"),
                "after".to_owned()
            ]
        );
        let log = handle_then_print(&mut world, &mut scripts, area, "");
        assert_eq!(log, ["1001a_core".to_owned(), format!("{area:x}"), "after".to_owned()]);
    }

    /// #46: HandleEvent_String (133) cuts nothing from its name: the loader asks for "<name>.ncs", so "a_core.ncs" is
    /// "a_core.ncs.ncs", which no source has, and nothing runs, with no error; "a_core" runs. HandleEvent (121) cuts
    /// at the first '.' and runs it.
    #[test]
    fn handle_event_string_keeps_an_extension_and_misses() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let mut scripts = table(&["a_core"]);
        let run = |world: &mut World, scripts: &mut Table, name: &str| {
            let script = Script::assemble(
                "caller",
                vec![
                    s(name),
                    Op::Const(Value::Int(1001)),
                    Op::Action {
                        command: EVENT_COMMAND,
                        args: 1,
                    },
                    Op::Action {
                        command: HANDLE_EVENT_STRING,
                        args: 2,
                    },
                    Op::Retn,
                ],
            );
            let mut machine = Machine::default();
            machine.caller = area;
            let mut functions = crate::scripting::delivery::functions(world);
            functions.game.scripts = Some(scripts);
            machine.run(&Arc::new(script), &mut functions).unwrap();
            functions.game.take_printed()
        };
        assert_eq!(
            run(&mut world, &mut scripts, "a_core.ncs"),
            [format!("no script a_core.ncs for event 1001 of {area}")]
        );
        assert_eq!(
            run(&mut world, &mut scripts, "a_core"),
            ["1001a_core".to_owned(), format!("{area:x}")]
        );
        let log = handle_then_print(&mut world, &mut scripts, area, "a_core.ncs");
        assert_eq!(log, ["1001a_core".to_owned(), format!("{area:x}"), "after".to_owned()]);
    }

    /// HANDLEEVENT (0x006586D0) cuts the resource at its FIRST '.' (`find` from 0 at 0x0065878A, `Left` at 0x00658799):
    /// "a_core.x.ncs" runs a_core, at once, before the caller's next line.
    #[test]
    fn handle_event_cuts_the_name_at_its_first_dot() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let mut scripts = table(&["a_core"]);
        let log = handle_then_print(&mut world, &mut scripts, area, "a_core.x.ncs");
        assert_eq!(log, ["1001a_core".to_owned(), format!("{area:x}"), "after".to_owned()]);
    }

    /// A name empty AFTER the cut (the size tests at 0x006587EA, 0x00658828, 0x00658860 follow the `Left`) takes
    /// OBJECT_SELF's own script: ".ncs" runs the creature's, the area's and the module's.
    #[test]
    fn handle_event_empty_after_the_cut_runs_the_own_script() {
        let mut world = World::default();
        let module = world.module();
        let area = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        world.get_mut(creature).unwrap().script = "c_core".into();
        world.get_mut(area).unwrap().script = "a_core".into();
        world.get_mut(module).unwrap().script = "m_core".into();
        let mut scripts = table(&["c_core", "a_core", "m_core"]);
        for (object, own) in [(creature, "c_core"), (area, "a_core"), (module, "m_core")] {
            let log = handle_then_print(&mut world, &mut scripts, object, ".ncs");
            assert_eq!(log, [format!("1001{own}"), format!("{object:x}"), "after".to_owned()]);
        }
    }

    /// The party (which GetGameObjectById does not answer, `JZ` at 0x006587CE), a world map and a pin (no slot 0x18 and
    /// neither type byte 4 nor 3, `JNZ` at 0x00658855) run nothing, their own script or the one named: the event is
    /// freed and the caller goes on.
    #[test]
    fn handle_event_on_the_party_a_map_or_a_pin_runs_nothing() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let party = world.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
        let map = world.add(ObjectType::Map, "m", "m", OBJECT_INVALID, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", area, Vec3::ZERO);
        let mut scripts = table(&["x_core", "own_core"]);
        for object in [party, map, pin] {
            world.get_mut(object).unwrap().script = "own_core".into();
            assert_eq!(handle_then_print(&mut world, &mut scripts, object, "x_core"), ["after"]);
            assert_eq!(handle_then_print(&mut world, &mut scripts, object, ""), ["after"]);
        }
    }

    /// An object that is not there (GetGameObjectById null, `JZ` at 0x006587CE) runs nothing, and HandleEvent succeeds.
    #[test]
    fn handle_event_for_no_object_runs_nothing() {
        let mut world = World::default();
        let mut scripts = table(&["x_core"]);
        assert_eq!(handle_then_print(&mut world, &mut scripts, 0x7777, "x_core"), ["after"]);
    }

    /// A creature's event goes through DeliverEventScript (0x006985F0, called at 0x0065880E), whose gate (IsEventEnabled
    /// at 0x00698633, `JNZ` at 0x0069863C) frees an event of a type the creature switched off: no script and no listener
    /// told. An area's goes to 0x0067BFB0 (at 0x0065884C), which asks no gate: its script runs.
    #[test]
    fn handle_event_is_gated_for_an_object_alone() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let listener = world.add(ObjectType::Creature, "l", "l", area, Vec3::ZERO);
        world.get_mut(listener).unwrap().script = "l_core".into();
        world.listen(creature, listener, 1001);
        world.set_event_enabled(creature, 1001, false);
        world.set_event_enabled(area, 1001, false);
        let mut scripts = table(&["x_core", "l_core"]);
        assert_eq!(
            handle_then_print(&mut world, &mut scripts, creature, "x_core"),
            ["after"]
        );
        let log = handle_then_print(&mut world, &mut scripts, area, "x_core");
        assert_eq!(log, ["1001x_core".to_owned(), format!("{area:x}"), "after".to_owned()]);
    }

    /// A creature's event goes through DeliverEventScript (0x006985F0, called at 0x0065880E), which fills a target of -1
    /// with the receiver before the script runs: GetEventTarget in it answers the creature. An area's (0x0067BFB0) sets
    /// none.
    #[test]
    fn handle_event_delivery_fills_the_target_for_an_object_alone() {
        let target_printer = |name: &str| {
            Script::assemble(
                name,
                vec![
                    Op::Const(Value::Int(0)),
                    Op::Action {
                        command: GET_CURRENT_EVENT,
                        args: 0,
                    },
                    Op::Action {
                        command: GET_EVENT_TARGET,
                        args: 1,
                    },
                    Op::Action {
                        command: PRINT_OBJECT,
                        args: 2,
                    },
                    Op::Retn,
                ],
            )
        };
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let mut scripts = Table(
            [("t_core".to_owned(), Arc::new(target_printer("t_core")))]
                .into_iter()
                .collect(),
        );
        let log = handle_then_print(&mut world, &mut scripts, creature, "t_core");
        assert_eq!(log, [format!("{creature:x}"), "after".to_owned()]);
        let log = handle_then_print(&mut world, &mut scripts, area, "t_core");
        assert_eq!(log, [format!("{OBJECT_INVALID:x}"), "after".to_owned()]);
    }

    /// A first value that is not an event (0x00658721), or a second that is a string, not a resource (StackPopResource
    /// at 0x0065874C), fails the script, -639 (0x0065873B, 0x00658766): nothing runs.
    #[test]
    fn handle_event_fails_on_wrong_arguments() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let event = Op::Action {
            command: EVENT_COMMAND,
            args: 1,
        };
        let cases = [
            vec![
                Op::Const(Value::Resource(Arc::from("a_core"))),
                Op::Const(Value::Int(1001)),
            ],
            vec![s("a_core"), Op::Const(Value::Int(1001)), event],
        ];
        for mut ops in cases {
            ops.push(Op::Action {
                command: HANDLE_EVENT,
                args: 2,
            });
            ops.push(Op::Retn);
            let mut scripts = table(&["a_core"]);
            let mut machine = Machine::default();
            machine.caller = area;
            let mut functions = crate::scripting::delivery::functions(&mut world);
            functions.game.scripts = Some(&mut scripts);
            assert!(
                machine
                    .run(&Arc::new(Script::assemble("caller", ops)), &mut functions)
                    .is_err()
            );
            assert!(
                functions.game.printed().is_empty(),
                "nothing ran: {:?}",
                functions.game.take_printed()
            );
        }
    }

    /// `HandleEvent_String(Event(1001), "<name>")` (133), then a print of "after": the script run with OBJECT_SELF
    /// `caller`, and what it printed.
    fn handle_string_then_print(world: &mut World, scripts: &mut Table, caller: u32, name: &str) -> Vec<String> {
        let script = Script::assemble(
            "caller",
            vec![
                s(name),
                Op::Const(Value::Int(1001)),
                Op::Action {
                    command: EVENT_COMMAND,
                    args: 1,
                },
                Op::Action {
                    command: HANDLE_EVENT_STRING,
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

    /// HANDLEEVENT_STRING (0x006588E0): an empty string (the size tests at 0x006589AF, 0x006589ED, 0x00658A25) runs
    /// OBJECT_SELF's own script, the creature's, the area's and the module's, before the caller's next line.
    #[test]
    fn handle_event_string_empty_runs_the_own_script() {
        let mut world = World::default();
        let module = world.module();
        let area = world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        world.get_mut(creature).unwrap().script = "c_core".into();
        world.get_mut(area).unwrap().script = "a_core".into();
        world.get_mut(module).unwrap().script = "m_core".into();
        let mut scripts = table(&["c_core", "a_core", "m_core"]);
        for (object, own) in [(creature, "c_core"), (area, "a_core"), (module, "m_core")] {
            let log = handle_string_then_print(&mut world, &mut scripts, object, "");
            assert_eq!(log, [format!("1001{own}"), format!("{object:x}"), "after".to_owned()]);
        }
    }

    /// An area's event goes to CCArea::RunEventScript (0x0067BFB0 at 0x00658A11): its script runs with the event current,
    /// and its listeners are not told; a creature's through DeliverEventScript (0x006985F0 at 0x006589D3), which tells
    /// its listeners after the script.
    #[test]
    fn handle_event_string_tells_listeners_for_an_object_alone() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let listener = world.add(ObjectType::Creature, "l", "l", area, Vec3::ZERO);
        world.get_mut(listener).unwrap().script = "l_core".into();
        world.listen(creature, listener, 1001);
        world.listen(area, listener, 1001);
        let mut scripts = table(&["x_core", "l_core"]);
        let heard = format!("{}l_core", crate::scripting::events::LISTENER);
        let log = handle_string_then_print(&mut world, &mut scripts, area, "x_core");
        assert_eq!(log, ["1001x_core".to_owned(), format!("{area:x}"), "after".to_owned()]);
        let log = handle_string_then_print(&mut world, &mut scripts, creature, "x_core");
        assert_eq!(
            log,
            [
                "1001x_core".to_owned(),
                format!("{creature:x}"),
                heard,
                format!("{creature:x}"),
                "after".to_owned()
            ]
        );
    }

    /// The module's event goes to CCModule::RunEventScript (0x005FE840 at 0x00658A4B): its script runs with the module as
    /// OBJECT_SELF and the event current, which it reads back.
    #[test]
    fn handle_event_string_runs_the_module_script() {
        let mut world = World::default();
        let module = world.module();
        let mut scripts = table(&["m_core"]);
        let log = handle_string_then_print(&mut world, &mut scripts, module, "m_core");
        assert_eq!(
            log,
            ["1001m_core".to_owned(), format!("{module:x}"), "after".to_owned()]
        );
    }

    /// DeliverEventScript (0x006985F0) fills the event's target of -1 with the creature before its script runs; the
    /// area's 0x0067BFB0 sets none.
    #[test]
    fn handle_event_string_delivery_fills_the_target_for_an_object_alone() {
        let target_printer = Script::assemble(
            "t_core",
            vec![
                Op::Const(Value::Int(0)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_TARGET,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_OBJECT,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let mut scripts = Table([("t_core".to_owned(), Arc::new(target_printer))].into_iter().collect());
        let log = handle_string_then_print(&mut world, &mut scripts, creature, "t_core");
        assert_eq!(log, [format!("{creature:x}"), "after".to_owned()]);
        let log = handle_string_then_print(&mut world, &mut scripts, area, "t_core");
        assert_eq!(log, [format!("{OBJECT_INVALID:x}"), "after".to_owned()]);
    }

    /// No object (`JZ` at 0x00658993), the party (which GetGameObjectById does not answer), a world map and a pin (no
    /// slot 0x18, neither type byte 4 nor 3: `JNZ` at 0x00658A1A) run nothing, named or own: the caller goes on.
    #[test]
    fn handle_event_string_on_the_party_a_map_a_pin_or_nothing_runs_nothing() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let party = world.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
        let map = world.add(ObjectType::Map, "m", "m", OBJECT_INVALID, Vec3::ZERO);
        let pin = world.add(ObjectType::MapPatch, "p", "p", area, Vec3::ZERO);
        let mut scripts = table(&["x_core", "own_core"]);
        for object in [party, map, pin] {
            world.get_mut(object).unwrap().script = "own_core".into();
            assert_eq!(
                handle_string_then_print(&mut world, &mut scripts, object, "x_core"),
                ["after"]
            );
            assert_eq!(
                handle_string_then_print(&mut world, &mut scripts, object, ""),
                ["after"]
            );
        }
        assert_eq!(
            handle_string_then_print(&mut world, &mut scripts, 0x7777, "x_core"),
            ["after"]
        );
    }

    /// A script not in the install runs nothing, and the command returns 0 (0x00658A77): the caller goes on.
    #[test]
    fn handle_event_string_with_a_missing_script_goes_on() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let mut scripts = table(&[]);
        let log = handle_string_then_print(&mut world, &mut scripts, area, "zz_missing");
        assert_eq!(
            log,
            [
                format!("no script zz_missing for event 1001 of {area}"),
                "after".to_owned()
            ]
        );
    }

    /// A first value that is not an event (0x00658931), or a second that is a resource, not a string (StackPopString at
    /// 0x0065895C), fails the script, -639 (0x0065894B, 0x00658976): nothing runs.
    #[test]
    fn handle_event_string_fails_on_wrong_arguments() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let cases = [
            vec![s("a_core"), Op::Const(Value::Int(1001))],
            vec![
                Op::Const(Value::Resource(Arc::from("a_core"))),
                Op::Const(Value::Int(1001)),
                Op::Action {
                    command: EVENT_COMMAND,
                    args: 1,
                },
            ],
        ];
        for mut ops in cases {
            ops.push(Op::Action {
                command: HANDLE_EVENT_STRING,
                args: 2,
            });
            ops.push(Op::Retn);
            let mut scripts = table(&["a_core"]);
            let mut machine = Machine::default();
            machine.caller = area;
            let mut functions = crate::scripting::delivery::functions(&mut world);
            functions.game.scripts = Some(&mut scripts);
            assert!(
                machine
                    .run(&Arc::new(Script::assemble("caller", ops)), &mut functions)
                    .is_err()
            );
            assert!(
                functions.game.printed().is_empty(),
                "nothing ran: {:?}",
                functions.game.take_printed()
            );
        }
    }

    /// Runs `SetEventFloat(event, index, value)` (0x006508F0) with the three cells pushed as given, the event's on top.
    fn run_set_event_float(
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
                    command: SET_EVENT_FLOAT,
                    args: 3,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut crate::scripting::delivery::functions(world))?;
        Ok(machine.stack().to_vec())
    }

    /// 0x006508F0: the event is popped first (0x006508FF), then the index int (0x0065091E), then the value float
    /// (StackPopFloat at 0x00650932); a cell of the wrong type at any of them fails the command.
    #[test]
    fn set_event_float_0x006508f0_pops_the_event_the_index_then_the_float() {
        let mut world = World::default();
        let ev = crate::scripting::delivery::functions(&mut world).event_value(EventData::new(5));
        let (_, floats) = set_event_float(&mut world, ev.clone(), 1, 2.5);
        assert_eq!(floats, [0.0, 2.5]);
        assert!(run_set_event_float(&mut world, I(1), ev.clone(), F(2.5)).is_err());
        assert!(run_set_event_float(&mut world, ev.clone(), F(1.0), F(2.5)).is_err());
        assert!(run_set_event_float(&mut world, ev, I(1), I(2)).is_err());
    }

    /// 0x006508F0: the pushed event is the copy with the float stored (SetFloat at 0x0065094C), its type, creator, target and
    /// other lists as they were.
    #[test]
    fn set_event_float_0x006508f0_stores_the_float_in_a_copy() {
        let mut world = World::default();
        let mut start = EventData::new(1001);
        start.creator = 7;
        start.target = 9;
        start.ints = vec![1, 2];
        start.floats = vec![0.5, 1.5];
        start.objects = vec![4];
        start.strings = vec!["a".into()];
        let ev = crate::scripting::delivery::functions(&mut world).event_value(start.clone());
        let (out, _) = set_event_float(&mut world, ev, 0, -3.0);
        let Value::Engine(Engine { id, .. }) = out else {
            panic!("{out:?}")
        };
        let Some(EngineData::Event(got)) = world.engine(id) else {
            panic!("no event")
        };
        let mut want = start;
        want.floats = vec![-3.0, 1.5];
        assert_eq!(*got, want);
    }

    /// 0x006508F0: the write goes to the popped copy, so the event passed in still reads its old floats.
    #[test]
    fn set_event_float_0x006508f0_leaves_the_passed_event_unchanged() {
        let mut world = World::default();
        let mut e = EventData::new(5);
        e.floats = vec![1.0, 2.0];
        let ev = crate::scripting::delivery::functions(&mut world).event_value(e);
        let (out, floats) = set_event_float(&mut world, ev.clone(), 1, 8.0);
        assert_eq!(floats, [1.0, 8.0]);
        assert_eq!(get_event_float(&mut world, &ev, 1), Value::Float(2.0));
        assert_eq!(get_event_float(&mut world, &out, 1), Value::Float(8.0));
    }

    mod script_sweep2 {
        use crate::game::commands::CommandData;
        use crate::game::commands::WAIT;
        use crate::game::commands::queue::queue_player_command;
        use crate::math::Vec3;
        use crate::scripting::commands::names::{
            ADD_NON_PARTY_FOLLOWER, DELAY_EVENT, EFFECT as EFFECT_COMMAND, EVENT as EVENT_COMMAND, GET_AI_LEVEL,
            GET_ARRAY_SIZE, GET_COMMAND_BY_INDEX, GET_COMMAND_IS_PLAYER_ISSUED, GET_EFFECT_CREATOR, GET_EVENT_LOCATION,
            GET_FACING_FROM_LOCATION, GET_M2DA_FLOAT, GET_M2DA_INT, GET_M2DA_STRING, GET_OBJECT_TYPE, GET_RES_REF,
            REMOVE_NON_PARTY_FOLLOWER, SET_CREATURE_GENDER, SET_GAME_COMPLETION_PERCENTAGE, SPAWN_BODY_BAG,
            SWITCH_WEAPON_SET,
        };
        use crate::scripting::machine::Machine;
        use crate::scripting::machine::Op;
        use crate::scripting::machine::Script;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O, String as S};
        use crate::test_support::{call, creature, events, world};
        use crate::world::World;
        use crate::world::game::Data;
        use crate::world::state::object::ObjectType;
        use std::sync::Arc;

        fn s(t: &str) -> crate::scripting::value::Value {
            S(Arc::from(t))
        }

        /// A 2DA host that answers only a lookup with no file name.
        struct Unnamed;

        impl Data for Unnamed {
            fn m2da_int(&self, _: i32, _: &str, _: i32, file: &str) -> Option<i32> {
                file.is_empty().then_some(7)
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, file: &str) -> Option<f32> {
                file.is_empty().then_some(2.5)
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, file: &str) -> Option<String> {
                file.is_empty().then(|| "x".to_string())
            }
            fn ini_value(&self, _: &str, _: &str) -> Option<String> {
                None
            }
        }

        /// A script command called with fewer arguments than script.ldf declares, over a host that has tables.
        fn call_with_data(
            w: &mut World,
            command: u16,
            args: &[crate::scripting::value::Value],
        ) -> Vec<crate::scripting::value::Value> {
            let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command,
                args: args.len() as u8,
            });
            ops.push(Op::Retn);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            let mut f = crate::scripting::delivery::functions(w);
            f.game.tables = Some(&Unnamed);
            machine.run(&script, &mut f).unwrap();
            machine.stack().to_vec()
        }

        /// `RemoveNonPartyFollower` (0x00631E00, command 352): an id in the list leaves it and has UpdateAILevel run (0x00631E60); an
        /// id not in the list does nothing at all (0x00631E19).
        #[test]
        fn remove_non_party_follower_0x00631e00_acts_only_on_a_listed_id() {
            let (mut w, area) = world();
            let hero = w.hero();
            let listed = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
            let other = creature(&mut w, area, 0, Vec3::new(4.0, 0.0, 0.0));
            assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(listed)]), [I(1)]);
            let before = w.get(other).unwrap().state.clone();
            call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(other)]);
            assert_eq!(w.get(other).unwrap().state, before, "not in the list: no effect");
            assert_eq!(w.party_state.membership.non_party(), [listed]);
            call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(listed)]);
            assert!(w.party_state.membership.non_party().is_empty());
        }

        /// `DelayEvent` (0x00657F30, command 128): an object id that is not a live game object queues nothing (0x00657FFA).
        #[test]
        fn delay_event_0x00657f30_drops_an_event_for_no_object() {
            let (mut w, _) = world();
            let hero = w.hero();
            let event = call(&mut w, hero, EVENT_COMMAND, &[I(5)])[0].clone();
            call(
                &mut w,
                hero,
                DELAY_EVENT,
                &[F(0.0), O(OBJECT_INVALID), event.clone(), s("")],
            );
            assert!(events(&mut w).is_empty());
            call(&mut w, hero, DELAY_EVENT, &[F(0.0), O(hero), event, s("")]);
            assert_eq!(events(&mut w).len(), 1);
        }

        /// `Effect` (0x0065C460, command 19): the effect's creator is the caller where it is a game object, else -1 (0x0065C510);
        /// GetEffectCreator is command 612.
        #[test]
        fn effect_0x0065c460_takes_its_creator_from_a_caller_that_exists() {
            let (mut w, _) = world();
            let hero = w.hero();
            let e = call(&mut w, hero, EFFECT_COMMAND, &[I(1)])[0].clone();
            assert_eq!(call(&mut w, hero, GET_EFFECT_CREATOR, &[e]), [O(hero)]);
            let e = call(&mut w, 0x12345, EFFECT_COMMAND, &[I(1)])[0].clone();
            assert_eq!(call(&mut w, hero, GET_EFFECT_CREATOR, &[e]), [O(OBJECT_INVALID)]);
        }

        /// `GetObjectType` (0x00659470, command 207) and `GetResRef` (0x006594E0, command 208): the party is not found by the object
        /// array, so type 0 and no resref.
        #[test]
        fn get_object_type_0x00659470_does_not_find_the_party() {
            let (mut w, _) = world();
            let hero = w.hero();
            let party = w.party();
            assert_eq!(call(&mut w, hero, GET_OBJECT_TYPE, &[O(party)]), [I(0)]);
            assert_eq!(call(&mut w, hero, GET_RES_REF, &[O(party)]), [s("")]);
            assert_ne!(call(&mut w, hero, GET_OBJECT_TYPE, &[O(hero)]), [I(0)]);
        }

        /// `SwitchWeaponSet` (0x0065CCC0, command 273, into `ForScript_SwitchWeaponSet` 0x006A8FA0): a set below the count is switched
        /// to, -1 is the next of the sets, any other number changes nothing (the unsigned test against the set count).
        #[test]
        fn switch_weapon_set_0x0065ccc0_ignores_a_set_out_of_range() {
            let (mut w, area) = world();
            let hero = w.hero();
            let c = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
            let set = |w: &World| w.get(c).unwrap().state.get("weapon_set").copied().unwrap_or(0);
            call(&mut w, hero, SWITCH_WEAPON_SET, &[O(c), I(2)]);
            assert_eq!(set(&w), 0);
            call(&mut w, hero, SWITCH_WEAPON_SET, &[O(c), I(-5)]);
            assert_eq!(set(&w), 0);
            call(&mut w, hero, SWITCH_WEAPON_SET, &[O(c), I(-1)]);
            assert_eq!(set(&w), 1);
            call(&mut w, hero, SWITCH_WEAPON_SET, &[O(c), I(0)]);
            assert_eq!(set(&w), 0);
        }

        /// `GetArraySize` (0x006608F0, command 708): a value that is not an array has size 0 (ESI zeroed at 0x00660918,
        /// the type chain's JNZ at 0x006609AD skipping `ScriptArray::Size`).
        #[test]
        fn get_array_size_0x006608f0_answers_0_for_a_non_array() {
            let (mut w, _) = world();
            let hero = w.hero();
            assert_eq!(call(&mut w, hero, GET_ARRAY_SIZE, &[I(3)]), [I(0)]);
            assert_eq!(call(&mut w, hero, GET_ARRAY_SIZE, &[F(2.0)]), [I(0)]);
            assert_eq!(call(&mut w, hero, GET_ARRAY_SIZE, &[s("abc")]), [I(0)]);
            assert_eq!(call(&mut w, hero, GET_ARRAY_SIZE, &[O(hero)]), [I(0)]);
        }

        /// `GetArraySize` (0x006608F0): an int array (0x40, 0x00660964) answers its element count, `ScriptArray::Size`
        /// (0x00A2DB80, called at 0x006609B7) pushed at 0x006609C5.
        #[test]
        fn get_array_size_0x006608f0_answers_an_int_arrays_count() {
            let (mut w, _) = world();
            let hero = w.hero();
            let a = crate::scripting::value::Value::array(0x40, vec![I(5), I(6), I(7)]);
            assert_eq!(call(&mut w, hero, GET_ARRAY_SIZE, &[a]), [I(3)]);
        }

        /// `GetArraySize` (0x006608F0): every array group the chain 0x00660969 to 0x006609AD lets through answers its count:
        /// float, string, object, resource (0x41 to 0x44) and an engine structure's (0x50 to 0x59).
        #[test]
        fn get_array_size_0x006608f0_answers_every_array_groups_count() {
            let (mut w, _) = world();
            let hero = w.hero();
            let cases = [
                crate::scripting::value::Value::array(0x41, vec![F(1.0), F(2.0)]),
                crate::scripting::value::Value::array(0x42, vec![s("a"), s("b")]),
                crate::scripting::value::Value::array(0x43, vec![O(hero), O(OBJECT_INVALID)]),
                crate::scripting::value::Value::array(
                    0x44,
                    vec![
                        crate::scripting::value::Value::Resource(Arc::from("r")),
                        crate::scripting::value::Value::Resource(Arc::from("q")),
                    ],
                ),
                crate::scripting::value::Value::array(
                    0x53,
                    vec![
                        crate::scripting::value::Value::Engine(crate::scripting::value::Engine { kind: 0x13, id: 1 }),
                        crate::scripting::value::Value::Engine(crate::scripting::value::Engine { kind: 0x13, id: 2 }),
                    ],
                ),
                crate::scripting::value::Value::array(
                    0x59,
                    vec![
                        crate::scripting::value::Value::Engine(crate::scripting::value::Engine { kind: 0x19, id: 1 });
                        2
                    ],
                ),
            ];
            for a in cases {
                assert_eq!(
                    call(&mut w, hero, GET_ARRAY_SIZE, std::slice::from_ref(&a)),
                    [I(2)],
                    "{a:?}"
                );
            }
        }

        /// `GetArraySize` (0x006608F0): an empty array answers 0 (the null vector at 0x006609B3, `Size`'s null begin at
        /// 0x00A2DBD1).
        #[test]
        fn get_array_size_0x006608f0_answers_0_for_an_empty_array() {
            let (mut w, _) = world();
            let hero = w.hero();
            for tag in [0x40, 0x43, 0x50] {
                assert_eq!(
                    call(
                        &mut w,
                        hero,
                        GET_ARRAY_SIZE,
                        &[crate::scripting::value::Value::array(tag, Vec::new())]
                    ),
                    [I(0)]
                );
            }
        }

        /// `GetArraySize` (0x006608F0): an array tagged 0x45 to 0x4F is not let through by the chain at 0x00660964 to
        /// 0x006609AD, so it answers 0. Such an array is reserved by `RSADD` (`Kind::of` takes 0x40 to 0x59) and empty.
        #[test]
        fn get_array_size_0x006608f0_answers_0_for_a_tag_between_the_groups() {
            let (mut w, _) = world();
            let hero = w.hero();
            for tag in [0x45, 0x4A, 0x4F] {
                let a = crate::scripting::value::Kind::of(tag).unwrap().default_value();
                assert_eq!(call(&mut w, hero, GET_ARRAY_SIZE, &[a]), [I(0)]);
            }
        }

        /// `GetArraySize` (0x006608F0): with nothing to pop the command fails (`StackPopValue` at 0x0066092E, -639 at
        /// 0x00660948) and the script stops.
        #[test]
        fn get_array_size_0x006608f0_fails_with_nothing_to_pop() {
            let (mut w, _) = world();
            let hero = w.hero();
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Action {
                        command: GET_ARRAY_SIZE,
                        args: 1,
                    },
                    Op::Retn,
                ],
            ));
            let mut machine = Machine::default();
            machine.caller = hero;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::delivery::functions(&mut w))
                    .is_err()
            );
        }

        /// `SetCreatureGender` (0x0065A470, command 264): the stored gender is 1 where the number is not 1 to 3 (0x0065A554).
        #[test]
        fn set_creature_gender_0x0065a470_stores_1_for_a_number_out_of_range() {
            let (mut w, area) = world();
            let hero = w.hero();
            let c = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
            call(&mut w, hero, SET_CREATURE_GENDER, &[O(c), I(9)]);
            assert_eq!(w.get(c).unwrap().state.get("gender"), Some(&1));
            call(&mut w, hero, SET_CREATURE_GENDER, &[O(c), I(2)]);
            assert_eq!(w.get(c).unwrap().state.get("gender"), Some(&2));
            call(&mut w, hero, SET_CREATURE_GENDER, &[O(c), I(0)]);
            assert_eq!(w.get(c).unwrap().state.get("gender"), Some(&1));
        }

        /// `SetGameCompletionPercentage` (0x0073BF80, command 844): a NaN is 0 (0x0073BF8D); the rest is clamped to 0..100.
        #[test]
        fn set_game_completion_percentage_0x0073bf80_takes_nan_as_0() {
            let (mut w, _) = world();
            let hero = w.hero();
            call(&mut w, hero, SET_GAME_COMPLETION_PERCENTAGE, &[F(f32::NAN)]);
            assert_eq!(w.interface.completion, 0.0);
            call(&mut w, hero, SET_GAME_COMPLETION_PERCENTAGE, &[F(150.0)]);
            assert_eq!(w.interface.completion, 100.0);
        }

        /// `GetCommandIsPlayerIssued` (0x00651090, command 628): the command's player flag, which `QueuePlayerCommand` sets (0x0073D060).
        #[test]
        fn get_command_is_player_issued_0x00651090_reads_the_commands_flag() {
            let (mut w, area) = world();
            let hero = w.hero();
            let c = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
            let order = CommandData {
                kind: WAIT,
                ..CommandData::default()
            };
            assert!(queue_player_command(
                &mut crate::scripting::delivery::functions(&mut w),
                c,
                order,
                false
            ));
            let current = call(&mut w, hero, GET_COMMAND_BY_INDEX, &[O(c), I(0)])[0].clone();
            assert_eq!(call(&mut w, hero, GET_COMMAND_IS_PLAYER_ISSUED, &[current]), [I(1)]);
        }

        /// `GetAILevel` (0x00659DE0, command 221): -1 where no object is found (0x00659E08).
        #[test]
        fn get_ai_level_0x00659de0_answers_minus_1_for_no_object() {
            let (mut w, _) = world();
            let hero = w.hero();
            assert_eq!(call(&mut w, hero, GET_AI_LEVEL, &[O(0x12345)]), [I(-1)]);
        }

        /// `GetEventLocation` (0x00658470, command 131): the event's orientation is the empty one, which `GetFacingFromLocation`
        /// (command 463) reads back as -90 (0x00658577).
        #[test]
        fn get_event_location_0x00658470_gives_the_empty_orientation() {
            let (mut w, _) = world();
            let hero = w.hero();
            let event = call(&mut w, hero, EVENT_COMMAND, &[I(5)])[0].clone();
            let location = call(&mut w, hero, GET_EVENT_LOCATION, &[event, I(0)])[0].clone();
            // -pi/2 in the exe's degrees (ToAngle 0x004EE570 by the double at 0x00AF0E50): -90.00008.
            let minus_90 = (f64::from(-std::f32::consts::FRAC_PI_2) * crate::math::angle::DEGREES_PER_RADIAN) as f32;
            assert_eq!(call(&mut w, hero, GET_FACING_FROM_LOCATION, &[location]), [F(minus_90)]);
        }

        /// `GetM2DAInt`, `GetM2DAFloat`, `GetM2DAString` (0x006544F0, 0x006547C0, 0x00653EF0): the file name is popped only for more
        /// than 3 arguments, else it is empty (`CMP argc,3 / JLE`), and the call with the short count runs; SpawnBodyBag's bForce
        /// likewise for more than 1 (0x0065E3D6).
        #[test]
        fn get_m2da_0x006544f0_takes_an_empty_file_name_from_a_short_call() {
            let (mut w, area) = world();
            assert_eq!(call_with_data(&mut w, GET_M2DA_INT, &[I(1), s("A"), I(2)]), [I(7)]);
            assert_eq!(call_with_data(&mut w, GET_M2DA_FLOAT, &[I(1), s("A"), I(2)]), [F(2.5)]);
            assert_eq!(call_with_data(&mut w, GET_M2DA_STRING, &[I(1), s("A"), I(2)]), [s("x")]);
            assert_eq!(
                call_with_data(&mut w, GET_M2DA_INT, &[I(1), s("A"), I(2), s("named")]),
                [I(0)]
            );
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::new(1.0, 0.0, 0.0));
            let hero = w.hero();
            assert!(call(&mut w, hero, SPAWN_BODY_BAG, &[O(c)]).is_empty());
        }
    }

    /// `GetEventObject` (0x00650990, command 117): an index past the list gives what CDataArrays::GetObject answers for it,
    /// 0xFFFFFFFF (`GetObject` 0x00A5A2B0 returns it), pushed as it is (0x006509DB): OBJECT_INVALID.
    #[test]
    fn get_event_object_0x00650990_past_the_list_gives_minus_one() {
        use crate::scripting::commands::names::{EVENT as EVENT_COMMAND, GET_EVENT_OBJECT};
        use crate::scripting::machine::{Machine, Op, Script};
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{creature, world};
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let ops = vec![
            Op::Const(I(0)),
            Op::Const(I(1)),
            Op::Action {
                command: EVENT_COMMAND,
                args: 1,
            },
            Op::Action {
                command: GET_EVENT_OBJECT,
                args: 2,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = me;
        machine
            .run(&script, &mut crate::scripting::delivery::functions(&mut w))
            .unwrap();
        assert_eq!(machine.stack(), [O(crate::scripting::value::OBJECT_INVALID)]);
    }

    /// `ScriptCommand::GETEVENTOBJECT` (0x00650990): the event popped, then the index, and the object
    /// `CDataArrays::GetObject` (0x00A5A2B0) answers for it pushed as it is.
    mod get_event_object_0x00650990 {
        use crate::math::Vec3;
        use crate::scripting::commands::names::GET_EVENT_OBJECT;
        use crate::scripting::events::EventData;
        use crate::scripting::value::Engine;
        use crate::scripting::value::Value::{self, Float as F, Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        use crate::world::state::engine_structures::EngineData;
        use crate::{
            scripting::{
                machine::{Machine, Op, Script},
                value::OBJECT_INVALID,
            },
            world::World,
        };
        use std::sync::Arc;

        /// An event of kind 5 holding these objects, kept by the world, and its handle.
        fn event_with(w: &mut World, objects: &[u32]) -> (u64, Value) {
            let mut e = EventData::new(5);
            e.objects = objects.to_vec();
            let id = w.keep(EngineData::Event(e));
            (id, Value::Engine(Engine { kind: super::EVENT, id }))
        }

        /// The command run with these cells, the first on top, as a failing call leaves its answer.
        fn run(w: &mut World, caller: u32, cells: &[Value]) -> Result<Vec<Value>, String> {
            let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command: GET_EVENT_OBJECT,
                args: 2,
            });
            ops.push(Op::Retn);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = caller;
            machine
                .run(&script, &mut crate::scripting::delivery::functions(w))
                .map_err(|e| format!("{e:?}"))?;
            Ok(machine.stack().to_vec())
        }

        /// An index inside the list gives the id stored there (0x00A5A2CF, pushed at 0x006509DB).
        #[test]
        fn gives_the_object_at_the_index() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (_, e) = event_with(&mut w, &[me, 7, 9]);
            assert_eq!(call(&mut w, me, GET_EVENT_OBJECT, &[e.clone(), I(0)]), [O(me)]);
            assert_eq!(call(&mut w, me, GET_EVENT_OBJECT, &[e.clone(), I(1)]), [O(7)]);
            assert_eq!(call(&mut w, me, GET_EVENT_OBJECT, &[e, I(2)]), [O(9)]);
        }

        /// An index at or past the end gives 0xFFFFFFFF (`JNC` at 0x00A5A2CC to `OR EAX,-1` at 0x00A5A2D9): OBJECT_INVALID.
        #[test]
        fn past_the_end_gives_object_invalid() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (_, e) = event_with(&mut w, &[me, 7]);
            assert_eq!(
                call(&mut w, me, GET_EVENT_OBJECT, &[e.clone(), I(2)]),
                [O(OBJECT_INVALID)]
            );
            assert_eq!(call(&mut w, me, GET_EVENT_OBJECT, &[e, I(100)]), [O(OBJECT_INVALID)]);
        }

        /// The index is compared unsigned (JNC at 0x00A5A2CC): a negative one is past the end.
        #[test]
        fn a_negative_index_gives_object_invalid() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (_, e) = event_with(&mut w, &[me, 7]);
            assert_eq!(
                call(&mut w, me, GET_EVENT_OBJECT, &[e.clone(), I(-1)]),
                [O(OBJECT_INVALID)]
            );
            assert_eq!(
                call(&mut w, me, GET_EVENT_OBJECT, &[e, I(i32::MIN)]),
                [O(OBJECT_INVALID)]
            );
        }

        /// An event with no object list (`JZ` at 0x00A5A2B5 and 0x00A5A2BC) gives OBJECT_INVALID at index 0 too.
        #[test]
        fn an_event_with_no_objects_gives_object_invalid() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (_, e) = event_with(&mut w, &[]);
            assert_eq!(
                call(&mut w, me, GET_EVENT_OBJECT, &[e.clone(), I(0)]),
                [O(OBJECT_INVALID)]
            );
            assert_eq!(call(&mut w, me, GET_EVENT_OBJECT, &[e, I(1)]), [O(OBJECT_INVALID)]);
        }

        /// The stored id is not looked up: one that names no object, and 0, come back as stored.
        #[test]
        fn the_id_is_pushed_unchecked() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let stray = 0x1234_5678;
            assert!(w.get(stray).is_none());
            let (_, e) = event_with(&mut w, &[stray, 0]);
            assert_eq!(call(&mut w, me, GET_EVENT_OBJECT, &[e.clone(), I(0)]), [O(stray)]);
            assert_eq!(call(&mut w, me, GET_EVENT_OBJECT, &[e, I(1)]), [O(0)]);
        }

        /// The event is popped first (0x0065099F), then the index (0x006509BE): a cell of the wrong type in either place
        /// fails the command (-639, 0x006509A8).
        #[test]
        fn a_failed_pop_fails_the_command() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (_, e) = event_with(&mut w, &[me]);
            assert_eq!(run(&mut w, me, &[e.clone(), I(0)]), Ok(vec![O(me)]));
            assert!(run(&mut w, me, &[I(0), e.clone()]).is_err());
            assert!(run(&mut w, me, &[I(0), I(0)]).is_err());
            assert!(run(&mut w, me, &[e, F(0.0)]).is_err());
        }

        /// The event is only read (GetObject reads, the handler frees its own copy at 0x006509FC): the script's event keeps
        /// its objects and can be read again.
        #[test]
        fn the_event_is_left_as_it_was() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (id, e) = event_with(&mut w, &[me, 7]);
            assert_eq!(call(&mut w, me, GET_EVENT_OBJECT, &[e.clone(), I(1)]), [O(7)]);
            assert_eq!(call(&mut w, me, GET_EVENT_OBJECT, &[e, I(1)]), [O(7)]);
            let Some(EngineData::Event(kept)) = w.engine(id) else {
                panic!("the event is gone")
            };
            assert_eq!(kept.objects, [me, 7]);
            assert_eq!(kept.kind, 5);
        }
    }

    /// `ScriptCommand::GETEVENTSTRING` (0x00650AB0): the event popped, then the index, and a copy of the string
    /// `CDataArrays::GetString` (0x00A5A2E0) answers for it pushed.
    mod get_event_string_0x00650ab0 {
        use crate::math::Vec3;
        use crate::scripting::commands::names::{GET_EVENT_STRING, SET_EVENT_STRING};
        use crate::scripting::events::EventData;
        use crate::scripting::value::Engine;
        use crate::scripting::value::Value::{self, Float as F, Int as I};
        use crate::test_support::{call, creature, world};
        use crate::world::state::engine_structures::EngineData;
        use crate::{
            scripting::machine::{Machine, Op, Script},
            world::World,
        };
        use std::sync::Arc;

        fn s(t: &str) -> Value {
            Value::String(Arc::from(t))
        }

        /// An event of kind 5 holding these strings, kept by the world, and its handle.
        fn event_with(w: &mut World, strings: &[&str]) -> (u64, Value) {
            let mut e = EventData::new(5);
            e.strings = strings.iter().map(|t| t.to_string()).collect();
            let id = w.keep(EngineData::Event(e));
            (id, Value::Engine(Engine { kind: super::EVENT, id }))
        }

        /// The command run with these cells, the first on top, as a failing call leaves its answer.
        fn run(w: &mut World, caller: u32, cells: &[Value]) -> Result<Vec<Value>, String> {
            let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command: GET_EVENT_STRING,
                args: 2,
            });
            ops.push(Op::Retn);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = caller;
            machine
                .run(&script, &mut crate::scripting::delivery::functions(w))
                .map_err(|e| format!("{e:?}"))?;
            Ok(machine.stack().to_vec())
        }

        /// The event is popped (0x00650AFC), then the index (0x00650B28), and one string pushed (0x00650B54): a cell
        /// under the two arguments stays, the answer on top of it.
        #[test]
        fn pops_the_event_then_the_index_and_pushes_one_string() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (_, e) = event_with(&mut w, &["a", "b"]);
            assert_eq!(run(&mut w, me, &[e, I(1), I(77)]), Ok(vec![I(77), s("b")]));
        }

        /// An index inside the list gives the string kept there (the CALL at 0x00650B3A, copied at 0x00650B44).
        #[test]
        fn gives_the_string_at_the_index() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (_, e) = event_with(&mut w, &["first", "", "third"]);
            assert_eq!(call(&mut w, me, GET_EVENT_STRING, &[e.clone(), I(0)]), [s("first")]);
            assert_eq!(call(&mut w, me, GET_EVENT_STRING, &[e.clone(), I(1)]), [s("")]);
            assert_eq!(call(&mut w, me, GET_EVENT_STRING, &[e, I(2)]), [s("third")]);
        }

        /// An index outside the list (past the end, negative, or an event with no strings) gives GetString's static
        /// empty string (`s_emptyString` 0x00C4C12C).
        #[test]
        fn outside_the_list_gives_the_empty_string() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (_, e) = event_with(&mut w, &["a", "b"]);
            for index in [2, 100, -1, i32::MIN] {
                assert_eq!(
                    call(&mut w, me, GET_EVENT_STRING, &[e.clone(), I(index)]),
                    [s("")],
                    "{index}"
                );
            }
            let (_, none) = event_with(&mut w, &[]);
            assert_eq!(call(&mut w, me, GET_EVENT_STRING, &[none.clone(), I(0)]), [s("")]);
            assert_eq!(call(&mut w, me, GET_EVENT_STRING, &[none, I(1)]), [s("")]);
        }

        /// SetEventString(-1) writes its string to the shared s_default (0x00C1D23C), not to GetString's own
        /// s_emptyString (0x00C4C12C): a read outside the list is still empty afterwards.
        #[test]
        fn outside_the_list_stays_empty_after_set_event_string_minus_one() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (_, e) = event_with(&mut w, &["a"]);
            let set = call(&mut w, me, SET_EVENT_STRING, &[e.clone(), I(-1), s("spoil")]).remove(0);
            assert_eq!(call(&mut w, me, GET_EVENT_STRING, &[set, I(0)]), [s("")]);
            assert_eq!(call(&mut w, me, GET_EVENT_STRING, &[e, I(5)]), [s("")]);
        }

        /// A cell of the wrong type in the event's place (0xFFFFFD81 at 0x00650B16) or the index's (`JZ` at 0x00650B2F to
        /// the same exit) fails the command.
        #[test]
        fn a_failed_pop_fails_the_command() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (_, e) = event_with(&mut w, &["a"]);
            assert_eq!(run(&mut w, me, &[e.clone(), I(0)]), Ok(vec![s("a")]));
            assert!(run(&mut w, me, &[I(0), e.clone()]).is_err());
            assert!(run(&mut w, me, &[I(0), I(0)]).is_err());
            assert!(run(&mut w, me, &[e, F(0.0)]).is_err());
        }

        /// The event is only read (the handler frees its own copy at 0x00650B83): the script's event keeps its strings
        /// and can be read again.
        #[test]
        fn the_event_is_left_as_it_was() {
            let (mut w, area) = world();
            let me = creature(&mut w, area, 0, Vec3::ZERO);
            let (id, e) = event_with(&mut w, &["a", "b"]);
            assert_eq!(call(&mut w, me, GET_EVENT_STRING, &[e.clone(), I(1)]), [s("b")]);
            assert_eq!(call(&mut w, me, GET_EVENT_STRING, &[e, I(1)]), [s("b")]);
            let Some(EngineData::Event(kept)) = w.engine(id) else {
                panic!("the event is gone")
            };
            assert_eq!(kept.strings, ["a", "b"]);
            assert_eq!(kept.kind, 5);
        }
    }
}

/// Script commands as a script runs them, through the machine and the host's `Data`: the ini reader, the locals, the log
/// and the maths and string commands.
#[cfg(test)]
mod script_command_tests {
    use crate::math::Vec3;
    use crate::scripting::machine::{Machine, Op, Script};
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use crate::world::World;
    use std::sync::Arc;
    // The event commands' tests (GetEventInteger 0x00650740, SetEventInteger 0x006507C0, GetEventFloat 0x00650860).
    use crate::scripting::commands::EVENT;
    use crate::scripting::commands::machine::tests_support::script_command_tests::{
        event_of, get_event_integer, kept_event, set_event_integer,
    };

    use crate::scripting::commands::names::{GET_EVENT_FLOAT, GET_EVENT_INTEGER};
    use crate::scripting::events::EventData;
    use crate::scripting::value::Engine;
    use crate::scripting::value::Value::{Float as F, Int as I};
    use crate::world::state::engine_structures::EngineData;

    /// 0x00650740: the event is popped first (StackPopEngineStructure at 0x0065074F), the index after (StackPopInteger at
    /// 0x0065076E); a cell of the wrong type at either fails the command, nothing pushed.
    #[test]
    fn get_event_integer_0x00650740_pops_the_event_then_the_index() {
        let mut world = World::default();
        let e = kept_event(&mut world, vec![5, 6]);
        assert_eq!(get_event_integer(&mut world, e.clone(), I(1)), Ok(vec![I(6)]));
        // The two swapped: the top is an int where the event is wanted.
        assert!(get_event_integer(&mut world, I(1), e.clone()).is_err());
        // The index not an int.
        assert!(get_event_integer(&mut world, e, F(1.0)).is_err());
    }

    /// 0x00650740: the null event answers -1 without GetInteger being called (`OR EAX,-1` at 0x0065077A, `JZ` at 0x0065077F).
    #[test]
    fn get_event_integer_0x00650740_answers_minus_one_for_the_null_event() {
        let mut world = World::default();
        let null = Value::Engine(Engine {
            kind: EVENT,
            id: u64::MAX,
        });
        assert_eq!(get_event_integer(&mut world, null.clone(), I(0)), Ok(vec![I(-1)]));
        assert_eq!(get_event_integer(&mut world, null, I(7)), Ok(vec![I(-1)]));
    }

    /// 0x00650740: a valid event answers its int at the index (CDataArrays::GetInteger at 0x00650786).
    #[test]
    fn get_event_integer_0x00650740_answers_the_events_int_at_the_index() {
        let mut world = World::default();
        let e = kept_event(&mut world, vec![-1, 42, 9]);
        assert_eq!(get_event_integer(&mut world, e.clone(), I(0)), Ok(vec![I(-1)]));
        assert_eq!(get_event_integer(&mut world, e.clone(), I(1)), Ok(vec![I(42)]));
        assert_eq!(get_event_integer(&mut world, e, I(2)), Ok(vec![I(9)]));
    }

    /// 0x00650740 through CDataArrays::GetInteger (0x00A5A220): an index outside a valid event's int list, past its end or
    /// negative, answers 0, not the null event's -1.
    #[test]
    fn get_event_integer_0x00650740_answers_zero_outside_the_list() {
        let mut world = World::default();
        let e = kept_event(&mut world, vec![3]);
        assert_eq!(get_event_integer(&mut world, e.clone(), I(1)), Ok(vec![I(0)]));
        assert_eq!(get_event_integer(&mut world, e.clone(), I(-1)), Ok(vec![I(0)]));
        let empty = kept_event(&mut world, Vec::new());
        assert_eq!(get_event_integer(&mut world, empty, I(0)), Ok(vec![I(0)]));
    }

    /// 0x006507C0: the event is popped first (0x006507CF), then the index (0x006507EE), then the value (0x00650802), each
    /// an int; a cell of the wrong type at any of them fails the command.
    #[test]
    fn set_event_integer_0x006507c0_pops_the_event_the_index_then_the_value() {
        let mut world = World::default();
        let e = kept_event(&mut world, Vec::new());
        let stack = set_event_integer(&mut world, e.clone(), I(1), I(8)).unwrap();
        assert_eq!(event_of(&world, &stack[0]).unwrap().ints, vec![0, 8]);
        assert!(set_event_integer(&mut world, I(1), e.clone(), I(8)).is_err());
        assert!(set_event_integer(&mut world, e.clone(), F(1.0), I(8)).is_err());
        assert!(set_event_integer(&mut world, e, I(1), F(8.0)).is_err());
    }

    /// 0x006507C0: the null event is pushed back null, nothing written (`JZ` at 0x00650810; CopyGameDefinedStructure
    /// 0x00674AF0 copies null as null), so GetEventInteger on it then answers -1.
    #[test]
    fn set_event_integer_0x006507c0_keeps_the_null_event_null() {
        let mut world = World::default();
        let null = Value::Engine(Engine { kind: EVENT, id: 0 });
        let stack = set_event_integer(&mut world, null, I(0), I(5)).unwrap();
        assert_eq!(stack.len(), 1);
        assert_eq!(event_of(&world, &stack[0]), None);
        assert_eq!(get_event_integer(&mut world, stack[0].clone(), I(0)), Ok(vec![I(-1)]));
    }

    /// CopyGameDefinedStructure (0x00674AF0): a null event (type 0) copies as null (`JZ 0x00674c5b` at 0x00674B20,
    /// `XOR EAX,EAX` at 0x00674C5B), so the handle a setter pushes back is the null one, not a default event.
    #[test]
    fn copy_game_defined_structure_0x00674af0_copies_the_null_event_as_null() {
        let mut world = World::default();
        let null = Value::Engine(Engine { kind: EVENT, id: 0 });
        let stack = set_event_integer(&mut world, null.clone(), I(1), I(7)).unwrap();
        assert_eq!(stack, vec![null]);
    }

    /// 0x006507C0: a valid event's copy is pushed with the value at the index, its type, creator, target and other lists
    /// as they were.
    #[test]
    fn set_event_integer_0x006507c0_stores_the_value_in_a_copy() {
        let mut world = World::default();
        let mut start = EventData::new(1001);
        start.creator = 7;
        start.target = 9;
        start.ints = vec![1, 2, 3];
        start.floats = vec![0.5];
        start.objects = vec![4];
        start.strings = vec!["a".into()];
        let id = world.keep(EngineData::Event(start.clone()));
        let e = Value::Engine(Engine { kind: EVENT, id });
        let stack = set_event_integer(&mut world, e, I(1), I(20)).unwrap();
        let got = event_of(&world, &stack[0]).unwrap();
        let mut want = start;
        want.ints = vec![1, 20, 3];
        assert_eq!(got, want);
    }

    /// 0x006507C0 through CDataArrays::SetInteger (0x00A5B710): an index past the end grows the list to it, the new slots 0.
    #[test]
    fn set_event_integer_0x006507c0_grows_the_list_with_zeros() {
        let mut world = World::default();
        let e = kept_event(&mut world, vec![6]);
        let stack = set_event_integer(&mut world, e, I(3), I(-4)).unwrap();
        assert_eq!(event_of(&world, &stack[0]).unwrap().ints, vec![6, 0, 0, -4]);
    }

    /// 0x006507C0 through CDataArrays::SetInteger (0x00A5B710): -1, taken unsigned, resizes the list to 0.
    #[test]
    fn set_event_integer_0x006507c0_index_minus_one_empties_the_list() {
        let mut world = World::default();
        let e = kept_event(&mut world, vec![1, 2]);
        let stack = set_event_integer(&mut world, e, I(-1), I(9)).unwrap();
        assert_eq!(event_of(&world, &stack[0]).unwrap().ints, Vec::<i32>::new());
    }

    /// 0x006507C0: the write goes to the popped copy (0x0065081C), so the event passed in still reads its old ints.
    #[test]
    fn set_event_integer_0x006507c0_leaves_the_passed_event_unchanged() {
        let mut world = World::default();
        let e = kept_event(&mut world, vec![1, 2]);
        let stack = set_event_integer(&mut world, e.clone(), I(0), I(9)).unwrap();
        assert_eq!(event_of(&world, &e).unwrap().ints, vec![1, 2]);
        assert_eq!(event_of(&world, &stack[0]).unwrap().ints, vec![9, 2]);
        assert_eq!(get_event_integer(&mut world, e, I(0)), Ok(vec![I(1)]));
    }

    /// Runs `GetEventFloat(event, index)` (0x00650860) with the two cells pushed as given, the event's on top: the run's
    /// answer and what it leaves on the stack.
    fn run_get_event_float(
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
                    command: GET_EVENT_FLOAT,
                    args: 2,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut crate::scripting::delivery::functions(world))?;
        Ok(machine.stack().to_vec())
    }

    fn kept_float_event(world: &mut World, floats: Vec<f32>) -> Value {
        let mut e = EventData::new(1);
        e.floats = floats;
        let id = world.keep(EngineData::Event(e));
        Value::Engine(Engine { kind: EVENT, id })
    }

    /// 0x00650860: the event is popped first (0x0065086F), the index after (StackPopInteger at 0x0065088E); a cell of the
    /// wrong type at either fails the command.
    #[test]
    fn get_event_float_0x00650860_pops_the_event_then_the_index() {
        let mut world = World::default();
        let e = kept_float_event(&mut world, vec![0.5, 2.5]);
        assert_eq!(run_get_event_float(&mut world, e.clone(), I(1)), Ok(vec![F(2.5)]));
        assert!(run_get_event_float(&mut world, I(1), e.clone()).is_err());
        assert!(run_get_event_float(&mut world, e, F(1.0)).is_err());
    }

    /// 0x00650860: the event's float at the index, pushed as a float (GetFloat 0x00A5A250 reads the float list at `[ECX+8]`,
    /// 0x00A5A250; StackPushFloat at 0x006508B6), whatever the event's ints hold.
    #[test]
    fn get_event_float_0x00650860_answers_the_events_float_at_the_index() {
        let mut world = World::default();
        let mut ev = EventData::new(1);
        ev.ints = vec![7, 8, 9];
        ev.floats = vec![-1.25, 3.0, 0.75];
        let id = world.keep(EngineData::Event(ev));
        let e = Value::Engine(Engine { kind: EVENT, id });
        assert_eq!(run_get_event_float(&mut world, e.clone(), I(0)), Ok(vec![F(-1.25)]));
        assert_eq!(run_get_event_float(&mut world, e.clone(), I(1)), Ok(vec![F(3.0)]));
        assert_eq!(run_get_event_float(&mut world, e, I(2)), Ok(vec![F(0.75)]));
    }

    /// 0x00650860 through GetFloat (0x00A5A250): an index past the end, a negative one (the unsigned `JNC` at 0x00A5A26C)
    /// and any index of an event with no floats answer 0.0 (`FLDZ` at 0x00A5A279).
    #[test]
    fn get_event_float_0x00650860_answers_zero_outside_the_list() {
        let mut world = World::default();
        let e = kept_float_event(&mut world, vec![4.0]);
        assert_eq!(run_get_event_float(&mut world, e.clone(), I(1)), Ok(vec![F(0.0)]));
        assert_eq!(run_get_event_float(&mut world, e, I(-1)), Ok(vec![F(0.0)]));
        let empty = kept_float_event(&mut world, Vec::new());
        assert_eq!(run_get_event_float(&mut world, empty, I(0)), Ok(vec![F(0.0)]));
    }

    /// `ScriptCommand::EVENT` (0x006580D0, command `EVENT`): a new CScriptEvent (0x0069BAC0) of the popped type, its
    /// creator the script's object, pushed as an engine structure.
    mod event_0x006580d0 {
        use super::*;
        use crate::scripting::commands::names::{
            EVENT as EVENT_COMMAND, GET_EVENT_CREATOR, GET_EVENT_TARGET, SET_EVENT_INTEGER,
        };
        use crate::scripting::value::Value::Object as O;
        use crate::test_support::call;

        /// The event a pushed handle stands for.
        fn held(w: &World, v: &Value) -> EventData {
            match v {
                Value::Engine(Engine { kind: EVENT, id }) => match w.engine(*id) {
                    Some(EngineData::Event(e)) => e.clone(),
                    other => panic!("no event held: {other:?}"),
                },
                v => panic!("an event wanted, {v:?} found"),
            }
        }

        /// The type is the popped integer (StackPopInteger at 0x00658102, stored at +0x20, 0x0065814F).
        #[test]
        fn event_takes_the_popped_type() {
            let mut w = World::default();
            let hero = w.hero();
            let out = call(&mut w, hero, EVENT_COMMAND, &[I(17)]);
            assert_eq!(out.len(), 1);
            assert_eq!(held(&w, &out[0]).kind, 17);
        }

        /// The creator is the running command's object, OBJECT_SELF (`[EDI+8]` to +0x24, 0x00658152/0x00658156), even
        /// an id that is no object: it is not looked up.
        #[test]
        fn event_creator_is_the_scripts_object() {
            let mut w = World::default();
            let hero = w.hero();
            let out = call(&mut w, hero, EVENT_COMMAND, &[I(1)]);
            assert_eq!(held(&w, &out[0]).creator, hero);
            assert_eq!(call(&mut w, hero, GET_EVENT_CREATOR, &[out[0].clone()]), [O(hero)]);
            let out = call(&mut w, 0x12345, EVENT_COMMAND, &[I(1)]);
            assert_eq!(held(&w, &out[0]).creator, 0x12345);
        }

        /// The target is the constructor's -1 (0x0069BB06), which the handler does not write.
        #[test]
        fn event_target_is_unset() {
            let mut w = World::default();
            let hero = w.hero();
            let out = call(&mut w, hero, EVENT_COMMAND, &[I(1)]);
            assert_eq!(held(&w, &out[0]).target, OBJECT_INVALID);
            assert_eq!(
                call(&mut w, hero, GET_EVENT_TARGET, &[out[0].clone()]),
                [O(OBJECT_INVALID)]
            );
        }

        /// The data lists are empty (CDataArrays::CDataArrays 0x00A59E10 zeroes them): an integer read past them is 0.
        #[test]
        fn event_lists_are_empty() {
            let mut w = World::default();
            let hero = w.hero();
            let out = call(&mut w, hero, EVENT_COMMAND, &[I(1)]);
            let e = held(&w, &out[0]);
            assert!(e.ints.is_empty());
            assert!(e.floats.is_empty());
            assert!(e.objects.is_empty());
            assert!(e.strings.is_empty());
            assert!(e.locations.is_empty());
            assert!(e.effects.is_empty());
            assert_eq!(call(&mut w, hero, GET_EVENT_INTEGER, &[out[0].clone(), I(0)]), [I(0)]);
        }

        /// A value that is not an integer fails the pop, -639 (0x0065810B): the script fails, no event pushed.
        #[test]
        fn event_fails_on_a_non_integer() {
            let mut w = World::default();
            let hero = w.hero();
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(F(1.0)),
                    Op::Action {
                        command: EVENT_COMMAND,
                        args: 1,
                    },
                    Op::Retn,
                ],
            ));
            let mut machine = Machine::default();
            machine.caller = hero;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::delivery::functions(&mut w))
                    .is_err()
            );
            assert!(!machine.stack().iter().any(|v| matches!(v, Value::Engine(_))));
        }

        /// Each call makes its own event (operator_new at 0x00658126): setting an integer on one leaves the other.
        #[test]
        fn event_each_call_is_its_own() {
            let mut w = World::default();
            let hero = w.hero();
            let a = call(&mut w, hero, EVENT_COMMAND, &[I(3)])[0].clone();
            let b = call(&mut w, hero, EVENT_COMMAND, &[I(3)])[0].clone();
            let a = call(&mut w, hero, SET_EVENT_INTEGER, &[a, I(0), I(9)])[0].clone();
            assert_eq!(call(&mut w, hero, GET_EVENT_INTEGER, &[a, I(0)]), [I(9)]);
            assert_eq!(call(&mut w, hero, GET_EVENT_INTEGER, &[b.clone(), I(0)]), [I(0)]);
            assert!(held(&w, &b).ints.is_empty());
        }
    }

    /// `ScriptCommand::ISEVENTVALID` (0x006581B0, command `IS_EVENT_VALID`): TRUE for an event whose type (+0x20) is not 0,
    /// FALSE for one of type 0 and for the null event.
    mod is_event_valid_0x006581b0 {
        use super::*;
        use crate::scripting::commands::names::{
            EVENT as EVENT_COMMAND, GET_EVENT_CREATOR, IS_EVENT_VALID, SET_EVENT_INTEGER,
        };
        use crate::scripting::value::Value::Object as O;
        use crate::test_support::call;

        fn valid(w: &mut World, event: Value) -> Vec<Value> {
            let hero = w.hero();
            call(w, hero, IS_EVENT_VALID, &[event])
        }

        /// A type that is not 0 answers 1 (0x006581D8-0x006581DD), a negative one too.
        #[test]
        fn is_event_valid_answers_true_for_a_nonzero_type() {
            let mut w = World::default();
            let hero = w.hero();
            for kind in [1, 42, -1] {
                let e = call(&mut w, hero, EVENT_COMMAND, &[I(kind)])[0].clone();
                assert_eq!(valid(&mut w, e), [I(1)], "type {kind}");
            }
        }

        /// Type 0 answers 0 (`JZ` at 0x006581DB).
        #[test]
        fn is_event_valid_answers_false_for_type_zero() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(0)])[0].clone();
            assert_eq!(valid(&mut w, e), [I(0)]);
        }

        /// The null event answers 0 (`TEST ECX,ECX / JZ` at 0x006581D4).
        #[test]
        fn is_event_valid_answers_false_for_the_null_event() {
            let mut w = World::default();
            assert_eq!(valid(&mut w, Value::Engine(Engine { kind: EVENT, id: 0 })), [I(0)]);
        }

        /// A value that is not an event fails the pop, -639 (0x006581C6): the script fails, no answer pushed.
        #[test]
        fn is_event_valid_fails_on_a_non_event() {
            let mut w = World::default();
            let hero = w.hero();
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(I(1)),
                    Op::Action {
                        command: IS_EVENT_VALID,
                        args: 1,
                    },
                    Op::Retn,
                ],
            ));
            let mut machine = Machine::default();
            machine.caller = hero;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::delivery::functions(&mut w))
                    .is_err()
            );
            assert!(machine.stack().len() <= 1, "no answer pushed over the argument");
        }

        /// Only the type is read (0x006581D8): a type 0 event with a creator and an integer set still answers 0.
        #[test]
        fn is_event_valid_reads_only_the_type() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(0)])[0].clone();
            let e = call(&mut w, hero, SET_EVENT_INTEGER, &[e, I(0), I(9)])[0].clone();
            assert_eq!(
                call(&mut w, hero, GET_EVENT_CREATOR, std::slice::from_ref(&e)),
                [O(hero)]
            );
            assert_eq!(valid(&mut w, e), [I(0)]);
        }
    }

    /// `ScriptCommand::GETCURRENTEVENT` (0x00658210, command `GET_CURRENT_EVENT`): the running object's own current event
    /// (+0x2A8; an area's +0x3C4, the module's +0x390), else the null pointer pushed as it is.
    mod get_current_event_0x00658210 {
        use super::*;
        use crate::scripting::commands::names::{
            GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_TYPE, SET_EVENT_INTEGER,
        };
        use crate::scripting::value::Value::Object as O;
        use crate::test_support::call;
        use crate::world::state::object::ObjectType;

        fn current(w: &mut World, caller: u32) -> Value {
            let out = call(w, caller, GET_CURRENT_EVENT, &[]);
            assert_eq!(out.len(), 1);
            out[0].clone()
        }

        fn null() -> Value {
            Value::Engine(Engine { kind: EVENT, id: 0 })
        }

        fn handled(creator: u32) -> EventData {
            let mut e = EventData::new(7);
            e.creator = creator;
            e.ints = vec![11, 12];
            e
        }

        /// While handling an event (+0x2A8, 0x00658243) the object reads it: type, creator and data.
        #[test]
        fn get_current_event_answers_the_event_being_handled() {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let me = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            w.get_mut(me).unwrap().current_event = Some(handled(me));
            let e = current(&mut w, me);
            assert_eq!(call(&mut w, me, GET_EVENT_TYPE, std::slice::from_ref(&e)), [I(7)]);
            assert_eq!(call(&mut w, me, GET_EVENT_CREATOR, std::slice::from_ref(&e)), [O(me)]);
            assert_eq!(call(&mut w, me, GET_EVENT_INTEGER, &[e, I(1)]), [I(12)]);
        }

        /// The object read is the command's own (`[ECX+8]`, 0x00658210): another with none answers the null event
        /// though one elsewhere is handling an event.
        #[test]
        fn get_current_event_reads_the_running_objects_own() {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let me = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let other = w.add(ObjectType::Creature, "d", "d", area, Vec3::ZERO);
            w.get_mut(me).unwrap().current_event = Some(handled(me));
            assert_eq!(current(&mut w, other), null());
        }

        /// With none the null pointer is pushed (EDI zeroed at 0x0065821C), not a default event: GetEventInteger
        /// answers -1 for it.
        #[test]
        fn get_current_event_with_none_is_the_null_event() {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let me = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let e = current(&mut w, me);
            assert_eq!(e, null());
            assert_eq!(call(&mut w, me, GET_EVENT_INTEGER, &[e, I(0)]), [I(-1)]);
        }

        /// A running id that is no game object answers the null event (`JZ` at 0x00658227).
        #[test]
        fn get_current_event_for_no_object_is_the_null_event() {
            let mut w = World::default();
            assert_eq!(current(&mut w, 0x12345), null());
            assert_eq!(current(&mut w, OBJECT_INVALID), null());
        }

        /// The party has no holder (slot 0x18 null, type neither 4 nor 3): the null event even with one set on it.
        #[test]
        fn get_current_event_for_the_party_is_the_null_event() {
            let mut w = World::default();
            let party = w.party();
            w.get_mut(party).unwrap().current_event = Some(handled(party));
            assert_eq!(current(&mut w, party), null());
        }

        /// An area's (+0x3C4, 0x0065825F) and the module's (+0x390, 0x00658278) current events are answered.
        #[test]
        fn get_current_event_answers_an_areas_and_the_modules() {
            let mut w = World::default();
            let module = w.module();
            let area = w.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
            w.get_mut(area).unwrap().current_event = Some(EventData::new(3));
            w.get_mut(module).unwrap().current_event = Some(EventData::new(4));
            let e = current(&mut w, area);
            assert_eq!(call(&mut w, area, GET_EVENT_TYPE, &[e]), [I(3)]);
            let e = current(&mut w, module);
            assert_eq!(call(&mut w, module, GET_EVENT_TYPE, &[e]), [I(4)]);
        }

        /// The answer is a copy (StackPushEngineStructure 0x00A2D920): a set on it leaves the object's own event.
        #[test]
        fn get_current_event_answers_a_copy() {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let me = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            w.get_mut(me).unwrap().current_event = Some(handled(me));
            let e = current(&mut w, me);
            let changed = call(&mut w, me, SET_EVENT_INTEGER, &[e, I(0), I(99)])[0].clone();
            assert_eq!(call(&mut w, me, GET_EVENT_INTEGER, &[changed, I(0)]), [I(99)]);
            assert_eq!(w.get(me).unwrap().current_event, Some(handled(me)));
            let again = current(&mut w, me);
            assert_eq!(call(&mut w, me, GET_EVENT_INTEGER, &[again, I(0)]), [I(11)]);
        }
    }

    /// `ScriptCommand::GETEVENTCREATOR` (0x006582A0, command `GET_EVENT_CREATOR`): the event's +0x24 as stored, -1 for the
    /// null event.
    mod get_event_creator_0x006582a0 {
        use super::*;
        use crate::scripting::commands::names::{EVENT as EVENT_COMMAND, GET_EVENT_CREATOR, SET_EVENT_CREATOR};
        use crate::scripting::value::Value::Object as O;
        use crate::test_support::call;
        use crate::world::state::object::ObjectType;

        /// The creator field (+0x24, 0x006582D5): Event() made by the hero answers the hero.
        #[test]
        fn get_event_creator_answers_the_creator_field() {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let maker = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let e = call(&mut w, maker, EVENT_COMMAND, &[I(1)])[0].clone();
            assert_eq!(call(&mut w, maker, GET_EVENT_CREATOR, &[e]), [O(maker)]);
        }

        /// The id is pushed as stored, never looked up (StackPushObject at 0x006582DF): one that is no object, set by
        /// SetEventCreator, comes back as it is.
        #[test]
        fn get_event_creator_answers_the_id_as_stored() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(1)])[0].clone();
            let e = call(&mut w, hero, SET_EVENT_CREATOR, &[e, O(0x12345)])[0].clone();
            assert_eq!(call(&mut w, hero, GET_EVENT_CREATOR, &[e]), [O(0x12345)]);
        }

        /// The null event answers -1 (`OR ESI,0xffffffff` at 0x006582B7, kept by the `JZ` at 0x006582D3).
        #[test]
        fn get_event_creator_of_the_null_event_is_invalid() {
            let mut w = World::default();
            let hero = w.hero();
            let null = Value::Engine(Engine { kind: EVENT, id: 0 });
            assert_eq!(call(&mut w, hero, GET_EVENT_CREATOR, &[null]), [O(OBJECT_INVALID)]);
        }

        /// A value that is not an event fails the pop, -639 (0x006582C3): the script fails, no answer pushed.
        #[test]
        fn get_event_creator_fails_on_a_non_event() {
            let mut w = World::default();
            let hero = w.hero();
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(O(hero)),
                    Op::Action {
                        command: GET_EVENT_CREATOR,
                        args: 1,
                    },
                    Op::Retn,
                ],
            ));
            let mut machine = Machine::default();
            machine.caller = hero;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::delivery::functions(&mut w))
                    .is_err()
            );
            assert!(machine.stack().len() <= 1, "no answer pushed over the argument");
        }
    }

    /// `ScriptCommand::GETEVENTTYPE` (0x00658390, command `GET_EVENT_TYPE`): the event's type (+0x20) as an integer, 0 for
    /// the null event.
    mod get_event_type_0x00658390 {
        use super::*;
        use crate::scripting::commands::names::{
            EVENT as EVENT_COMMAND, GET_EVENT_CREATOR, GET_EVENT_TYPE, GET_LOCAL_EVENT, SET_EVENT_INTEGER,
            SET_EVENT_TYPE,
        };
        use crate::scripting::value::Value::Object as O;
        use crate::test_support::call;

        fn null() -> Value {
            Value::Engine(Engine { kind: EVENT, id: 0 })
        }

        /// The type field (+0x20, 0x006583B8): Event(n) answers n, and so does an event given type n by SetEventType.
        #[test]
        fn get_event_type_answers_the_type_field() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(23)])[0].clone();
            assert_eq!(call(&mut w, hero, GET_EVENT_TYPE, std::slice::from_ref(&e)), [I(23)]);
            let e = call(&mut w, hero, SET_EVENT_TYPE, &[e, I(41)])[0].clone();
            assert_eq!(call(&mut w, hero, GET_EVENT_TYPE, &[e]), [I(41)]);
        }

        /// The null event answers 0 (`XOR EAX,EAX` at 0x006583B2, kept by the `JZ` at 0x006583B6): handed directly, and
        /// as GetLocalEvent answers it for an object that is not there.
        #[test]
        fn get_event_type_of_the_null_event_is_zero() {
            let mut w = World::default();
            let hero = w.hero();
            assert_eq!(call(&mut w, hero, GET_EVENT_TYPE, &[null()]), [I(0)]);
            let e = call(
                &mut w,
                hero,
                GET_LOCAL_EVENT,
                &[O(OBJECT_INVALID), Value::String(Arc::from("x"))],
            )[0]
            .clone();
            assert_eq!(e, null());
            assert_eq!(call(&mut w, hero, GET_EVENT_TYPE, &[e]), [I(0)]);
        }

        /// A value that is not an event fails the pop, -639 (0x006583A6): the script fails, no answer pushed.
        #[test]
        fn get_event_type_fails_on_a_non_event() {
            let mut w = World::default();
            let hero = w.hero();
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(I(5)),
                    Op::Action {
                        command: GET_EVENT_TYPE,
                        args: 1,
                    },
                    Op::Retn,
                ],
            ));
            let mut machine = Machine::default();
            machine.caller = hero;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::delivery::functions(&mut w))
                    .is_err()
            );
            assert!(machine.stack().len() <= 1, "no answer pushed over the argument");
        }

        /// The event read is left as it was (only a popped copy is read and freed, 0x006583E1): it answers its type,
        /// creator and integers again afterwards.
        #[test]
        fn get_event_type_leaves_the_event() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(9)])[0].clone();
            let e = call(&mut w, hero, SET_EVENT_INTEGER, &[e, I(0), I(77)])[0].clone();
            assert_eq!(call(&mut w, hero, GET_EVENT_TYPE, std::slice::from_ref(&e)), [I(9)]);
            assert_eq!(call(&mut w, hero, GET_EVENT_TYPE, std::slice::from_ref(&e)), [I(9)]);
            assert_eq!(
                call(&mut w, hero, GET_EVENT_CREATOR, std::slice::from_ref(&e)),
                [O(hero)]
            );
            assert_eq!(call(&mut w, hero, GET_EVENT_INTEGER, &[e, I(0)]), [I(77)]);
        }
    }

    /// `ScriptCommand::GETEVENTTARGET` (0x00659030, command `GET_EVENT_TARGET`): the event's +0x28 as stored, an object.
    mod get_event_target_0x00659030 {
        use super::*;
        use crate::scripting::commands::names::{
            EVENT as EVENT_COMMAND, GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_TARGET, GET_EVENT_TYPE,
            HANDLE_EVENT, PRINT_OBJECT,
        };
        use crate::scripting::value::Value::Object as O;
        use crate::test_support::call;
        use crate::world::state::object::ObjectType;

        /// The one script the delivery test runs, by its name.
        struct One(&'static str, Arc<Script>);

        impl crate::scripting::events::Scripts for One {
            fn load(&mut self, name: &str) -> Option<Arc<Script>> {
                (name == self.0).then(|| self.1.clone())
            }
        }

        /// Event() leaves the target -1 (OBJECT_INVALID); one stored on the event comes back as it is, an id that is no
        /// object too (StackPushObject of +0x28, 0x00659052, never looked up).
        #[test]
        fn get_event_target_answers_the_target_as_stored() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(1)])[0].clone();
            assert_eq!(call(&mut w, hero, GET_EVENT_TARGET, &[e]), [O(OBJECT_INVALID)]);
            let mut stored = EventData::new(1);
            stored.target = 0x12345;
            let id = w.keep(EngineData::Event(stored));
            let e = Value::Engine(Engine { kind: EVENT, id });
            assert_eq!(call(&mut w, hero, GET_EVENT_TARGET, &[e]), [O(0x12345)]);
        }

        /// Delivery to a creature (DeliverEventScript 0x006985F0, here by HandleEvent) fills a target of -1 with the
        /// receiver: GetEventTarget(GetCurrentEvent()) in its script answers the creature.
        #[test]
        fn get_event_target_in_a_delivered_script_is_the_receiver() {
            let reader = Script::assemble(
                "t_core",
                vec![
                    Op::Const(Value::Int(0)),
                    Op::Action {
                        command: GET_CURRENT_EVENT,
                        args: 0,
                    },
                    Op::Action {
                        command: GET_EVENT_TARGET,
                        args: 1,
                    },
                    Op::Action {
                        command: PRINT_OBJECT,
                        args: 2,
                    },
                    Op::Retn,
                ],
            );
            let caller = Script::assemble(
                "caller",
                vec![
                    Op::Const(Value::Resource(Arc::from("t_core"))),
                    Op::Const(Value::Int(1001)),
                    Op::Action {
                        command: EVENT_COMMAND,
                        args: 1,
                    },
                    Op::Action {
                        command: HANDLE_EVENT,
                        args: 2,
                    },
                    Op::Retn,
                ],
            );
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let creature = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let mut scripts = One("t_core", Arc::new(reader));
            let mut machine = Machine::default();
            machine.caller = creature;
            let mut functions = crate::scripting::delivery::functions(&mut w);
            functions.game.scripts = Some(&mut scripts);
            machine.run(&Arc::new(caller), &mut functions).unwrap();
            assert_eq!(functions.game.printed(), [format!("{creature:x}")]);
        }

        /// A value that is not an event fails the pop, -639 (0x00659046): the script fails, no answer pushed.
        #[test]
        fn get_event_target_fails_on_a_non_event() {
            let mut w = World::default();
            let hero = w.hero();
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(O(hero)),
                    Op::Action {
                        command: GET_EVENT_TARGET,
                        args: 1,
                    },
                    Op::Retn,
                ],
            ));
            let mut machine = Machine::default();
            machine.caller = hero;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::delivery::functions(&mut w))
                    .is_err()
            );
            assert!(machine.stack().len() <= 1, "no answer pushed over the argument");
        }

        /// The event read is left as it was (only a popped copy is read and freed, 0x0065907B): it answers its target,
        /// type and creator again afterwards.
        #[test]
        fn get_event_target_leaves_the_event() {
            let mut w = World::default();
            let hero = w.hero();
            let mut stored = EventData::new(9);
            stored.target = 0x2222;
            stored.creator = hero;
            let id = w.keep(EngineData::Event(stored));
            let e = Value::Engine(Engine { kind: EVENT, id });
            let one = std::slice::from_ref(&e);
            assert_eq!(call(&mut w, hero, GET_EVENT_TARGET, one), [O(0x2222)]);
            assert_eq!(call(&mut w, hero, GET_EVENT_TARGET, one), [O(0x2222)]);
            assert_eq!(call(&mut w, hero, GET_EVENT_TYPE, one), [I(9)]);
            assert_eq!(call(&mut w, hero, GET_EVENT_CREATOR, one), [O(hero)]);
        }
    }

    /// `ScriptCommand::SETEVENTTYPE` (0x006583F0, command `SET_EVENT_TYPE`): the event's +0x20 set to the popped integer
    /// on a copy, pushed back; the null event pushed back null, unwritten.
    mod set_event_type_0x006583f0 {
        use super::*;
        use crate::scripting::commands::names::{
            EVENT as EVENT_COMMAND, GET_EVENT_TYPE, SET_EVENT_INTEGER, SET_EVENT_TYPE,
        };
        use crate::test_support::call;

        fn held(w: &World, v: &Value) -> EventData {
            match v {
                Value::Engine(Engine { kind: EVENT, id }) => match w.engine(*id) {
                    Some(EngineData::Event(e)) => e.clone(),
                    other => panic!("no event held: {other:?}"),
                },
                v => panic!("an event wanted, {v:?} found"),
            }
        }

        fn null() -> Value {
            Value::Engine(Engine { kind: EVENT, id: 0 })
        }

        /// The type is the popped integer (the write at 0x00658432): GetEventType on the answer gives it.
        #[test]
        fn set_event_type_sets_the_type() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(3)])[0].clone();
            let e = call(&mut w, hero, SET_EVENT_TYPE, &[e, I(58)])[0].clone();
            assert_eq!(call(&mut w, hero, GET_EVENT_TYPE, std::slice::from_ref(&e)), [I(58)]);
            assert_eq!(held(&w, &e).kind, 58);
        }

        /// Only the type changes (the one write at 0x00658432): creator, target and lists come back as they were.
        #[test]
        fn set_event_type_changes_only_the_type() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(6)])[0].clone();
            let e = call(&mut w, hero, SET_EVENT_INTEGER, &[e, I(1), I(8)])[0].clone();
            let before = held(&w, &e);
            let after = call(&mut w, hero, SET_EVENT_TYPE, &[e, I(12)])[0].clone();
            let after = held(&w, &after);
            assert_eq!(after.kind, 12);
            assert_eq!(
                EventData {
                    kind: before.kind,
                    ..after
                },
                before
            );
        }

        /// The answer is a copy: the event given keeps its type (the pop and push copy, 0x006583FF, 0x00658441).
        #[test]
        fn set_event_type_leaves_the_given_event() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(4)])[0].clone();
            call(&mut w, hero, SET_EVENT_TYPE, &[e.clone(), I(99)]);
            assert_eq!(call(&mut w, hero, GET_EVENT_TYPE, &[e]), [I(4)]);
        }

        /// The null event is not written (`JZ` at 0x0065842C) and is pushed back null: its type reads 0, an integer -1.
        #[test]
        fn set_event_type_leaves_the_null_event_null() {
            let mut w = World::default();
            let hero = w.hero();
            let out = call(&mut w, hero, SET_EVENT_TYPE, &[null(), I(7)]);
            assert_eq!(out, [null()]);
            assert_eq!(call(&mut w, hero, GET_EVENT_TYPE, &[out[0].clone()]), [I(0)]);
            assert_eq!(call(&mut w, hero, GET_EVENT_INTEGER, &[out[0].clone(), I(0)]), [I(-1)]);
        }

        /// A first value that is not an event, or a second that is not an integer, fails the script (-639 at 0x00658408).
        #[test]
        fn set_event_type_fails_on_wrong_arguments() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(1)])[0].clone();
            for (first, second) in [(I(1), I(2)), (e, Value::Float(2.0))] {
                let script = Arc::new(Script::assemble(
                    "test",
                    vec![
                        Op::Const(second),
                        Op::Const(first),
                        Op::Action {
                            command: SET_EVENT_TYPE,
                            args: 2,
                        },
                        Op::Retn,
                    ],
                ));
                let mut machine = Machine::default();
                machine.caller = hero;
                assert!(
                    machine
                        .run(&script, &mut crate::scripting::delivery::functions(&mut w))
                        .is_err()
                );
                assert!(machine.stack().len() <= 2, "no event pushed over the arguments");
            }
        }
    }

    /// `ScriptCommand::SETEVENTCREATOR` (0x00658310, command `SET_EVENT_CREATOR`): the event's +0x24 set to the popped
    /// object on a copy, pushed back; the null event pushed back null, unwritten.
    mod set_event_creator_0x00658310 {
        use super::*;
        use crate::scripting::commands::names::{
            EVENT as EVENT_COMMAND, GET_EVENT_CREATOR, SET_EVENT_CREATOR, SET_EVENT_INTEGER,
        };
        use crate::scripting::value::Value::Object as O;
        use crate::test_support::call;

        fn held(w: &World, v: &Value) -> EventData {
            match v {
                Value::Engine(Engine { kind: EVENT, id }) => match w.engine(*id) {
                    Some(EngineData::Event(e)) => e.clone(),
                    other => panic!("no event held: {other:?}"),
                },
                v => panic!("an event wanted, {v:?} found"),
            }
        }

        fn null() -> Value {
            Value::Engine(Engine { kind: EVENT, id: 0 })
        }

        /// The creator is the popped object as given (0x00658352), not looked up: an id that is no object is stored.
        #[test]
        fn set_event_creator_stores_the_object_as_given() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(1)])[0].clone();
            let e = call(&mut w, hero, SET_EVENT_CREATOR, &[e, O(0x12345)])[0].clone();
            assert_eq!(
                call(&mut w, hero, GET_EVENT_CREATOR, std::slice::from_ref(&e)),
                [O(0x12345)]
            );
            assert_eq!(held(&w, &e).creator, 0x12345);
        }

        /// Only the creator changes (the one write at 0x00658352): type, target and lists come back as they were.
        #[test]
        fn set_event_creator_changes_only_the_creator() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(6)])[0].clone();
            let e = call(&mut w, hero, SET_EVENT_INTEGER, &[e, I(1), I(8)])[0].clone();
            let before = held(&w, &e);
            let after = call(&mut w, hero, SET_EVENT_CREATOR, &[e, O(0x777)])[0].clone();
            let after = held(&w, &after);
            assert_eq!(after.creator, 0x777);
            assert_eq!(
                EventData {
                    creator: before.creator,
                    ..after
                },
                before
            );
        }

        /// The answer is a copy: the event given keeps its creator (the pop and push copy, 0x0065831F, 0x00658361).
        #[test]
        fn set_event_creator_leaves_the_given_event() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(1)])[0].clone();
            call(&mut w, hero, SET_EVENT_CREATOR, &[e.clone(), O(0x777)]);
            assert_eq!(call(&mut w, hero, GET_EVENT_CREATOR, &[e]), [O(hero)]);
        }

        /// The null event is not written (`JZ` at 0x0065834C) and is pushed back null: its creator reads -1, an integer -1.
        #[test]
        fn set_event_creator_leaves_the_null_event_null() {
            let mut w = World::default();
            let hero = w.hero();
            let out = call(&mut w, hero, SET_EVENT_CREATOR, &[null(), O(hero)]);
            assert_eq!(out, [null()]);
            assert_eq!(
                call(&mut w, hero, GET_EVENT_CREATOR, &[out[0].clone()]),
                [O(OBJECT_INVALID)]
            );
            assert_eq!(call(&mut w, hero, GET_EVENT_INTEGER, &[out[0].clone(), I(0)]), [I(-1)]);
        }

        /// A first value that is not an event, or a second that is not an object, fails the script (-639 at 0x00658328).
        #[test]
        fn set_event_creator_fails_on_wrong_arguments() {
            let mut w = World::default();
            let hero = w.hero();
            let e = call(&mut w, hero, EVENT_COMMAND, &[I(1)])[0].clone();
            for (first, second) in [(I(1), O(hero)), (e, I(1))] {
                let script = Arc::new(Script::assemble(
                    "test",
                    vec![
                        Op::Const(second),
                        Op::Const(first),
                        Op::Action {
                            command: SET_EVENT_CREATOR,
                            args: 2,
                        },
                        Op::Retn,
                    ],
                ));
                let mut machine = Machine::default();
                machine.caller = hero;
                assert!(
                    machine
                        .run(&script, &mut crate::scripting::delivery::functions(&mut w))
                        .is_err()
                );
                assert!(machine.stack().len() <= 2, "no event pushed over the arguments");
            }
        }
    }
}
