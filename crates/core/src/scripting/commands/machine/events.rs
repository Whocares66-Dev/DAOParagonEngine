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
    mod script_sweep2 {
        use crate::game::commands::CommandData;
        use crate::game::commands::WAIT;
        use crate::game::commands::queue::queue_player_command;
        use crate::math::Vec3;
        use crate::scripting::commands::names::{
            ADD_NON_PARTY_FOLLOWER, EFFECT as EFFECT_COMMAND, GET_AI_LEVEL, GET_ARRAY_SIZE, GET_COMMAND_BY_INDEX,
            GET_COMMAND_IS_PLAYER_ISSUED, GET_EFFECT_CREATOR, GET_M2DA_FLOAT, GET_M2DA_INT, GET_M2DA_STRING,
            GET_OBJECT_TYPE, GET_RES_REF, REMOVE_NON_PARTY_FOLLOWER, SET_CREATURE_GENDER,
            SET_GAME_COMPLETION_PERCENTAGE, SPAWN_BODY_BAG, SWITCH_WEAPON_SET,
        };
        use crate::scripting::machine::Machine;
        use crate::scripting::machine::Op;
        use crate::scripting::machine::Script;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O, String as S};
        use crate::test_support::{call, creature, world};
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
}
