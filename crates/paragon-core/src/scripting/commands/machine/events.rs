//! The event script commands' handlers (Event, SignalEvent, DelayEvent, HandleEvent, the event's getters and setters),
//! each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::event_delivery::{event_data, pop_event_handle};
use crate::scripting::commands::machine::helpers::opt_bool;
use crate::scripting::commands::names::{
    GET_EVENT_CREATOR, GET_EVENT_FLOAT, GET_EVENT_INTEGER, GET_EVENT_OBJECT, GET_EVENT_TYPE, SET_EVENT_CREATOR,
    SET_EVENT_FLOAT, SET_EVENT_INTEGER, SET_EVENT_OBJECT, SET_EVENT_STRING,
};
use crate::scripting::commands::{EVENT, Functions};
use crate::scripting::events::EventData;
use crate::scripting::machine::Machine;
use crate::scripting::strings::text;
use crate::scripting::value::{Engine, Value};
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;
use crate::world::state::timer;
use std::sync::{Arc, LazyLock};

/// An owned handle can edit its payload in place until another cell shares it; a null handle stays null.
fn event_data_mut(event: &mut Engine) -> Option<&mut EventData> {
    let data = event.data.as_mut()?;
    let EngineData::Event(data) = Arc::make_mut(data) else {
        unreachable!("event handles contain only event data");
    };
    Some(data)
}

#[expect(
    clippy::unused_self,
    reason = "a script command's handler is a member of the commands object, as the exe's CVirtualMachineCommands handlers are, and the handler table calls each alike whether or not it reads the object"
)]
#[expect(
    clippy::unnecessary_wraps,
    reason = "a script command's handler answers a Result, the handler table's slot type, whether or not it can fail"
)]
impl Functions<'_> {
    pub(in crate::scripting::commands) fn signal_event(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // With bProcessImmediate the engine delivers at once (`AIMaster::DeliverNow` 0x0064AD80, which calls
        // `ProcessEvent` before it returns, 0x0064ADD0): the object's script runs inside the call, before the calling
        // script goes on (`run_event_script`); without, through AddEventDeltaTime(0, 0) (0x00657EDE), which waits for
        // the next drain and while the world is held (`World::queue`). The object is the queue's recipient,
        // apart from the event: its target field (+0x28) is not written here (0x00657E40 passes the id to 0x0064ACE0
        // alone), so an event copied from another keeps its target, as a trap's ENTER does for the creature that
        // stepped in; delivery fills a target of -1 with the receiver (0x006985F0, `events::dispatch`). Left: the game
        // pointer's test (`[g_clientExoApp+0x1AC]`, `JZ` at 0x00657EC1): a script runs inside a loaded module alone,
        // and the world always holds one. The null event, handed on unchecked (0x00657ECA, 0x00657EEC) and run by
        // nothing (`CCObject::RunEventScript` 0x00698960 tests its data), is distinct from an allocated Event(0).
        let object = m.pop_object()?;
        let event = Self::pop_event_or_null(m)?;
        // SIGNALEVENT 0x00657E40 (command 105): bProcessImmediate is popped for more than 2 arguments alone (`00657e84
        // CMP argc,2 / JLE 0x00657e9f`), else it stays 0, queued (zeroed at 0x00657E51).
        let immediate = opt_bool(m, args, 3, false)?;
        // An id GetGameObjectById does not answer (`JZ` at 0x00657EB1), the party among them (the object array
        // does not hold it, as IsObjectValid finds), has the event freed (0x00657F18): nothing run or queued.
        if self.game.world.get(object).is_none_or(|o| o.kind == ObjectType::Party) {
            return Ok(());
        }
        let Some(e) = event else { return Ok(()) };
        if immediate {
            self.run_event_script(object, e);
        } else {
            // The entry's caller is the running script's object (`MOV EDX, [ESI+8]` at 0x00657ED3).
            self.game.world.add_event_now_by(m.caller, object, e); // CALL 0x00657EDE
        }
        Ok(())
    }

    // Event 0x006580D0: handler (DAOLib dev/script_commands)
    pub(in crate::scripting::commands) fn event(&self, m: &mut Machine) -> Result<(), String> {
        let kind = m.pop_int()?;
        let mut e = EventData::new(kind);
        e.creator = m.caller;
        let v = Self::event_value(e);
        m.push(v);
        Ok(())
    }

    // IsEventValid 0x006581B0: handler (DAOLib dev/script_commands)
    pub(in crate::scripting::commands) fn is_event_valid(&self, m: &mut Machine) -> Result<(), String> {
        let event = pop_event_handle(m)?;
        m.push(Value::Int(event_data(&event).is_some_and(|e| e.kind != 0).into()));
        Ok(())
    }

    // GetCurrentEvent 0x00658210: handler (DAOLib dev/script_commands)
    pub(in crate::scripting::commands) fn get_current_event(&self, m: &mut Machine) -> Result<(), String> {
        // The running object's own current event (0x00658210: the object by command +8, its event at +0x2A8, an area's
        // at +0x3C4 (0x0065825F), the module's at +0x390), the null event for an object with none or one with no
        // variable table's class (the party, a map or a pin: slot 0x18 null and no area or module type). That null is
        // the pointer itself (EDI zeroed at 0x0065821C, pushed as it is at 0x00658287), not a default event:
        // GetEventInteger answers -1 for it, as for GetLocalEvent's.
        let data = self
            .game
            .world
            .kept_script_state(m.caller)
            .and_then(|o| o.current_event.clone());
        m.push(Value::Engine(Engine { kind: EVENT, data }));
        Ok(())
    }

    // GetEventCreator 0x006582A0, GetEventType 0x00658390, GetEventTarget 0x00659030: handler (DAOLib
    // dev/script_commands)
    /// The handler of `GET_EVENT_CREATOR | GET_EVENT_TYPE | GET_EVENT_TARGET`.
    pub(in crate::scripting::commands) fn get_event_creator(
        &self,
        m: &mut Machine,
        command: u16,
    ) -> Result<(), String> {
        let event = pop_event_handle(m)?;
        let empty = EventData::new(0);
        let e = event_data(&event).unwrap_or(&empty);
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
    // SetEventType 0x006583F0: the event popped, then the type (StackPopInteger 0x0065841E, either failure the
    // script's -639); the type (+0x20) written only on an event that is there (`JZ` at 0x0065842C), and the
    // pointer pushed back as it is (0x00658441): the null event stays null, its type still 0.
    /// The handler of `SET_EVENT_CREATOR | SET_EVENT_TYPE`.
    pub(in crate::scripting::commands) fn set_event_field(&self, m: &mut Machine, command: u16) -> Result<(), String> {
        let mut event = pop_event_handle(m)?;
        if command == SET_EVENT_CREATOR {
            let creator = m.pop_object()?;
            if let Some(data) = event_data_mut(&mut event) {
                data.creator = creator;
            }
        } else {
            let kind = m.pop_int()?;
            if let Some(data) = event_data_mut(&mut event) {
                data.kind = kind;
            }
        }
        m.push(Value::Engine(event));
        Ok(())
    }

    // GetEventInteger 0x00650740, GetEventFloat 0x00650860, GetEventObject 0x00650990, GetEventString 0x00650AB0:
    // handler (DAOLib dev/script_commands)
    /// The handler of `GET_EVENT_INTEGER | GET_EVENT_FLOAT | GET_EVENT_OBJECT | GET_EVENT_STRING`.
    pub(in crate::scripting::commands) fn get_event_integer(
        &self,
        m: &mut Machine,
        command: u16,
    ) -> Result<(), String> {
        // GetEventInteger (handler 0x00650740) answers -1 for the null event, without reading its array (0x0065077F).
        let event = pop_event_handle(m)?;
        let e = event_data(&event);
        let index = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
        if command == GET_EVENT_INTEGER && e.is_none() {
            m.push(Value::Int(-1));
            return Ok(());
        }
        let empty = EventData::new(0);
        let e = e.unwrap_or(&empty);
        m.push(match command {
            GET_EVENT_INTEGER => Value::Int(e.data.ints().get(index).copied().unwrap_or(0)),
            GET_EVENT_FLOAT => Value::Float(e.data.floats().get(index).copied().unwrap_or(0.0)),
            // GetEventObject (handler 0x00650990, its CALL of CDataArrays::GetObject at 0x006509CF): GetObject answers
            // -1, not OBJECT_INVALID, for an index outside the list, and the handler pushes it as it is (0x006509DB).
            GET_EVENT_OBJECT => Value::Object(e.data.objects().get(index).copied().unwrap_or(u32::MAX)),
            // GetEventString (handler 0x00650AB0, its CALL of CDataArrays::GetString 0x00A5A2E0 at 0x00650B3A): the
            // string GetString answers is copied (0x00650B44) and pushed (0x00650B54). Outside the list that is
            // GetString's own static empty string (`s_emptyString` 0x00C4C12C, freed at exit by 0x00AD93C0), not the
            // shared s_default (0x00C1D23C) SetEventString(-1) overwrites: always "". Left: the null event, which
            // the handler hands GetString unchecked (ECX from [ESP+4] at 0x00650B35), a fault in the exe; here
            // it reads as the empty event.
            _ => match e.data.strings().get(index).map(String::as_str) {
                Some(value) if !value.is_empty() => text(value),
                _ => {
                    static EMPTY_STRING: LazyLock<Arc<str>> = LazyLock::new(|| Arc::from(""));
                    text(Arc::clone(&EMPTY_STRING))
                }
            },
        });
        Ok(())
    }

    // SetEventFloat 0x006508F0, SetEventObject 0x00650A10, SetEventString 0x00650BC0: handler (DAOLib
    // dev/script_commands)
    /// The handler of `SET_EVENT_INTEGER | SET_EVENT_FLOAT | SET_EVENT_OBJECT | SET_EVENT_STRING`.
    pub(in crate::scripting::commands) fn set_event_integer(
        &self,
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
        let mut event = pop_event_handle(m)?;
        let index = m.pop_int()?;
        match command {
            SET_EVENT_INTEGER => {
                let value = m.pop_int()?;
                if let Some(data) = event_data_mut(&mut event) {
                    data.data.set_int_at(index, value);
                }
            }
            SET_EVENT_FLOAT => {
                let value = m.pop_float()?;
                if let Some(data) = event_data_mut(&mut event) {
                    data.data.set_float_at(index, value);
                }
            }
            SET_EVENT_OBJECT => {
                let value = m.pop_object()?;
                if let Some(data) = event_data_mut(&mut event) {
                    data.data.set_object_at(index, value);
                }
            }
            SET_EVENT_STRING => {
                let value = m.pop_string()?;
                if let Some(data) = event_data_mut(&mut event) {
                    let text = if index >= 0 { value.to_string() } else { String::new() };
                    data.data.set_string_at(index, text);
                }
            }
            _ => return Err(format!("SetEvent ({command})")),
        }
        m.push(Value::Engine(event));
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
        // A null event handle runs nothing and notifies no listeners: `CCObject::DeliverEventScript` (0x006985F0)
        // returns at `if (!ev)` (0x00698621), and returning early also prevents the exe's null dereference on area
        // (0x0067BFC5) and module (0x005FE855).
        // The handler reads no answer from the run: `CCArea::RunEventScript` (the CALL at 0x0065884C),
        // `CCModule::RunEventScript` (0x00658886) and `CCObject::DeliverEventScript` (0x0065880E) return nothing,
        // each dropping `CVirtualMachine::RunScript`'s EAX (0x0067BFDF, 0x005FE86F, 0x006986A0), and HANDLEEVENT
        // answers 0 (`XOR EAX,EAX` at 0x006588BF). A handed script that fails ends alone; this one goes on.
        self.dispatch_handle_event(m, true, "HandleEvent")
    }

    pub(in crate::scripting::commands) fn delay_event(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // DelayEvent (0x00657F30, DAOLib dev/script_commands/events.md): a non-empty scriptname is the event's own
        // script (+0x2C), as given, the one command that gives an event one; its delivery takes engineevents.gda's
        // first, then that one, then the object's (events::event_script). Left: an empty name leaves the event's +0x2C
        // as it was (`JZ` at 0x00658011), and there is never a name there to keep: every event a script holds is a
        // copy, and CScriptEvent_copy (0x0069CB10) constructs +0x2C empty (0x0069CB66) rather than copying it; the name
        // rides the queued entry here (`Queued::script`). The game pointer's test (`[g_clientExoApp+0x1AC]`, `JZ` at
        // 0x0065800A): a script runs inside a loaded module alone, and the world always holds one. The null event,
        // given no name (`JZ` at 0x00658019) and queued unchecked (0x00658063) for nothing to run
        // (`CCObject::RunEventScript` 0x00698960 tests its data), is dropped after consuming all arguments here.
        let seconds = m.pop_float()?;
        let object = m.pop_object()?;
        let event = Self::pop_event_or_null(m)?;
        // DELAYEVENT 0x00657F30 (command 128): the script name is popped for 4 or more arguments alone (`00657faa CMP
        // argc,4 / JL 0x00657fe8`), else it stays the empty string (constructed at 0x00657FA5): none given.
        let script = if args >= 4 { Some(m.pop_string()?) } else { None };
        let Some(event) = event else { return Ok(()) };
        // AddEventDeltaTime even at 0 s: delivered by AIMaster::Update alone, held with the world. The object receives
        // it and the event's own target field stays as it was (see SignalEvent).
        let Some((days, ms)) = timer::event_delay(seconds) else {
            return Ok(());
        };
        // An object id that is not a live game object queues nothing and the event is freed (0x00657FFA:
        // GetGameObjectById answers null, 0x00658076); the script name is not assigned either. The party is
        // among them: the object array does not hold it (as IsObjectValid finds).
        if self.game.world.get(object).is_some_and(|o| o.kind != ObjectType::Party) {
            let script = script.filter(|name| !name.is_empty()).map(|name| name.to_string());
            // The entry's caller is the running script's object (`MOV ECX, [EBP+8]` at 0x00658064).
            self.game
                .world
                .add_event_delta_time_by(m.caller, object, days, ms, event, script); // CALL 0x0065806F
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::game::commands::CommandData;
    use crate::game::commands::WAIT;
    use crate::game::commands::queue::queue_player_command;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        ADD_NON_PARTY_FOLLOWER, EFFECT as EFFECT_COMMAND, GET_AI_LEVEL, GET_ARRAY_SIZE, GET_COMMAND_BY_INDEX,
        GET_COMMAND_IS_PLAYER_ISSUED, GET_EFFECT_CREATOR, GET_M2DA_FLOAT, GET_M2DA_INT, GET_M2DA_STRING,
        GET_OBJECT_TYPE, GET_RES_REF, REMOVE_NON_PARTY_FOLLOWER, SET_CREATURE_GENDER, SET_GAME_COMPLETION_PERCENTAGE,
        SPAWN_BODY_BAG, SWITCH_WEAPON_SET,
    };
    use crate::scripting::contract_tests::{Given, call_counted, calling, res, run_given, st};
    use crate::scripting::machine::Op;
    use crate::scripting::value::Value::{self, Float as F, Int as I, Object as O};
    use crate::scripting::value::{INTS, Kind, OBJECT_INVALID, OBJECTS};
    use crate::test_support::{call, creature, structure, world};
    use crate::world::World;
    use crate::world::game::Data;
    use crate::world::state::object::ObjectType;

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
    }

    /// A script command called with fewer arguments than script.ldf declares, over a host that has tables.
    fn call_with_data(w: &mut World, command: u16, args: &[Value]) -> Vec<Value> {
        let mut ops = calling(command, args.len() as u8, args);
        ops.push(Op::Retn);
        let given = Given {
            tables: Some(&Unnamed),
            ..Given::default()
        };
        let ran = run_given(w, OBJECT_INVALID, ops, given);
        assert!(ran.ok(), "{:?}", ran.result);
        ran.stack
    }

    /// `RemoveNonPartyFollower` (0x00631E00): an id in the list leaves it and has UpdateAILevel run (0x00631E60); an id
    /// not in the list does nothing at all (0x00631E19).
    #[test]
    fn remove_non_party_follower_0x00631e00_acts_only_on_a_listed_id() {
        let (mut w, area) = world();
        let hero = w.hero();
        let listed = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        let other = creature(&mut w, area, 0, Vec3::new(4.0, 0.0, 0.0));
        assert_eq!(call(&mut w, hero, ADD_NON_PARTY_FOLLOWER, &[O(listed)]), [I(1)]);
        let before = w.object_records(other).unwrap();
        call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(other)]);
        assert_eq!(w.object_records(other).unwrap(), before, "not in the list: no effect");
        assert_eq!(w.party_state().membership.non_party(), [listed]);
        call(&mut w, hero, REMOVE_NON_PARTY_FOLLOWER, &[O(listed)]);
        assert!(w.party_state().membership.non_party().is_empty());
    }

    /// `Effect` (0x0065C460): the effect's creator is the caller where it is a game object, else -1 (0x0065C510).
    #[test]
    fn effect_0x0065c460_takes_its_creator_from_a_caller_that_exists() {
        let (mut w, _) = world();
        let hero = w.hero();
        let e = call(&mut w, hero, EFFECT_COMMAND, &[I(1)])[0].clone();
        assert_eq!(call(&mut w, hero, GET_EFFECT_CREATOR, &[e]), [O(hero)]);
        let e = call(&mut w, 0x12345, EFFECT_COMMAND, &[I(1)])[0].clone();
        assert_eq!(call(&mut w, hero, GET_EFFECT_CREATOR, &[e]), [O(OBJECT_INVALID)]);
    }

    /// `GetObjectType` (0x00659470) and `GetResRef` (0x006594E0): the party is not found by the object array, so type 0
    /// and no resref.
    #[test]
    fn get_object_type_0x00659470_does_not_find_the_party() {
        let (mut w, _) = world();
        let hero = w.hero();
        let party = w.party();
        assert_eq!(call(&mut w, hero, GET_OBJECT_TYPE, &[O(party)]), [I(0)]);
        assert_eq!(call(&mut w, hero, GET_RES_REF, &[O(party)]), [st("")]);
        assert_ne!(call(&mut w, hero, GET_OBJECT_TYPE, &[O(hero)]), [I(0)]);
    }

    /// `SwitchWeaponSet` (0x0065CCC0, into `ForScript_SwitchWeaponSet` 0x006A8FA0): a set below the count is switched
    /// to, -1 is the next of the sets, any other number changes nothing (the unsigned test against the set count).
    #[test]
    fn switch_weapon_set_0x0065ccc0_ignores_a_set_out_of_range() {
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        for (set, active) in [(2, 0), (-5, 0), (-1, 1), (0, 0)] {
            call(&mut w, hero, SWITCH_WEAPON_SET, &[O(c), I(set)]);
            assert_eq!(w.creature_data(c).gear.active_weapon_set, active, "set {set}");
        }
    }

    /// `GetArraySize` (0x006608F0): a value's element count where it is an array the type chain 0x00660964 to
    /// 0x006609AD lets through (`ScriptArray::Size` 0x00A2DB80, called at 0x006609B7, pushed at 0x006609C5), else 0
    /// (ESI zeroed at 0x00660918).
    #[test]
    fn get_array_size_0x006608f0_answers_a_let_through_arrays_count_else_0() {
        let (mut w, _) = world();
        let hero = w.hero();
        let cases = [
            ("an int is no array", I(3), 0),
            ("a float is no array", F(2.0), 0),
            ("a string is no array", st("abc"), 0),
            ("an object is no array", O(hero), 0),
            (
                "an int array (0x40, 0x00660964)",
                Value::array(INTS, vec![I(5), I(6), I(7)]),
                3,
            ),
            ("a float array (0x41)", Value::array(0x41, vec![F(1.0), F(2.0)]), 2),
            ("a string array (0x42)", Value::array(0x42, vec![st("a"), st("b")]), 2),
            (
                "an object array (0x43)",
                Value::array(OBJECTS, vec![O(hero), O(OBJECT_INVALID)]),
                2,
            ),
            (
                "a resource array (0x44)",
                Value::array(0x44, vec![res("r"), res("q")]),
                2,
            ),
            (
                "an engine structure's array (0x53)",
                Value::array(0x53, vec![structure(0x13, 1), structure(0x13, 2)]),
                2,
            ),
            (
                "an engine structure's array (0x59)",
                Value::array(0x59, vec![structure(0x19, 1); 2]),
                2,
            ),
            // The null vector at 0x006609B3, `Size`'s null begin at 0x00A2DBD1.
            ("an empty int array", Value::array(INTS, Vec::new()), 0),
            ("an empty object array", Value::array(OBJECTS, Vec::new()), 0),
            ("an empty structure array", Value::array(0x50, Vec::new()), 0),
            // Tagged between the groups: not let through. Such an array is reserved by `RSADD` (`Kind::of` takes 0x40
            // to 0x59) and empty.
            ("an array tagged 0x45", Kind::of(0x45).unwrap().default_value(), 0),
            ("an array tagged 0x4A", Kind::of(0x4A).unwrap().default_value(), 0),
            ("an array tagged 0x4F", Kind::of(0x4F).unwrap().default_value(), 0),
        ];
        for (name, value, size) in cases {
            assert_eq!(call(&mut w, hero, GET_ARRAY_SIZE, &[value]), [I(size)], "{name}");
        }
    }

    /// `GetArraySize` (0x006608F0): with nothing to pop the command fails (`StackPopValue` at 0x0066092E, -639 at
    /// 0x00660948) and the script stops.
    #[test]
    fn get_array_size_0x006608f0_fails_with_nothing_to_pop() {
        let (mut w, _) = world();
        let hero = w.hero();
        assert!(!call_counted(&mut w, hero, GET_ARRAY_SIZE, 1, &[]).ok());
    }

    /// `SetCreatureGender` (0x0065A470): the stored gender is 1 where the number is not 1 to 3 (0x0065A554).
    #[test]
    fn set_creature_gender_0x0065a470_stores_1_for_a_number_out_of_range() {
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        for (given, stored) in [(9, 1), (2, 2), (0, 1)] {
            call(&mut w, hero, SET_CREATURE_GENDER, &[O(c), I(given)]);
            assert_eq!(w.creature_data(c).identity.gender, stored, "{given}");
        }
    }

    /// `SetGameCompletionPercentage` (0x0073BF80): a NaN is 0 (0x0073BF8D); the rest is clamped to 0..100.
    #[test]
    fn set_game_completion_percentage_0x0073bf80_takes_nan_as_0() {
        let (mut w, _) = world();
        let hero = w.hero();
        call(&mut w, hero, SET_GAME_COMPLETION_PERCENTAGE, &[F(f32::NAN)]);
        assert_eq!(w.interface().completion, 0.0);
        call(&mut w, hero, SET_GAME_COMPLETION_PERCENTAGE, &[F(150.0)]);
        assert_eq!(w.interface().completion, 100.0);
    }

    /// `GetCommandIsPlayerIssued` (0x00651090): the command's player flag, which `QueuePlayerCommand` sets
    /// (0x0073D060).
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
            &mut crate::scripting::delivery::functions(&mut w).game,
            c,
            order,
            false
        ));
        let current = call(&mut w, hero, GET_COMMAND_BY_INDEX, &[O(c), I(0)])[0].clone();
        assert_eq!(call(&mut w, hero, GET_COMMAND_IS_PLAYER_ISSUED, &[current]), [I(1)]);
    }

    /// `GetAILevel` (0x00659DE0): -1 where no object is found (0x00659E08).
    #[test]
    fn get_ai_level_0x00659de0_answers_minus_1_for_no_object() {
        let (mut w, _) = world();
        let hero = w.hero();
        assert_eq!(call(&mut w, hero, GET_AI_LEVEL, &[O(0x12345)]), [I(-1)]);
    }

    /// `GetM2DAInt`, `GetM2DAFloat`, `GetM2DAString` (0x006544F0, 0x006547C0, 0x00653EF0): the file name is popped only
    /// for more than 3 arguments, else it is empty (`CMP argc,3 / JLE`), and the call with the short count runs;
    /// SpawnBodyBag's bForce likewise for more than 1 (0x0065E3D6).
    #[test]
    fn get_m2da_0x006544f0_takes_an_empty_file_name_from_a_short_call() {
        let (mut w, area) = world();
        assert_eq!(call_with_data(&mut w, GET_M2DA_INT, &[I(1), st("A"), I(2)]), [I(7)]);
        assert_eq!(call_with_data(&mut w, GET_M2DA_FLOAT, &[I(1), st("A"), I(2)]), [F(2.5)]);
        assert_eq!(
            call_with_data(&mut w, GET_M2DA_STRING, &[I(1), st("A"), I(2)]),
            [st("x")]
        );
        assert_eq!(
            call_with_data(&mut w, GET_M2DA_INT, &[I(1), st("A"), I(2), st("named")]),
            [I(0)]
        );
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::new(1.0, 0.0, 0.0));
        let hero = w.hero();
        assert!(call(&mut w, hero, SPAWN_BODY_BAG, &[O(c)]).is_empty());
    }

    /// `HandleEvent` (`0x006586D0`) and `HandleEvent_String` (`0x006588E0`) pop a null event cleanly and run neither
    /// the target script nor listeners (`CCObject::DeliverEventScript` `0x006985F0` returns at `if (!ev)`).
    #[test]
    fn handle_event_commands_ignore_null_event_handles() {
        use crate::scripting::commands::EVENT;
        use crate::scripting::commands::names::{HANDLE_EVENT, HANDLE_EVENT_STRING, PRINT_STRING};
        use crate::scripting::contract_tests::{Book, action, i, s};
        use crate::scripting::value::Engine;

        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let listener = creature(&mut w, area, 0, Vec3::ZERO);
        w.script_state_mut(c).unwrap().script = "rec".into();
        w.script_state_mut(listener).unwrap().script = "heard".into();
        w.listen(c, listener, 0);

        let mut book = Book::default()
            .with("rec", vec![i(0), s("rec"), action(PRINT_STRING, 2), Op::Retn])
            .with("heard", vec![i(0), s("heard"), action(PRINT_STRING, 2), Op::Retn]);
        let null = Value::Engine(Engine::null(EVENT));
        for (command, arg) in [(HANDLE_EVENT, res("rec.ncs")), (HANDLE_EVENT_STRING, st("rec"))] {
            let ops = vec![
                Op::Const(arg),
                Op::Const(null.clone()),
                action(command, 2),
                Op::Const(I(5)),
                Op::Retn,
            ];
            let ran = run_given(
                &mut w,
                c,
                ops,
                Given {
                    book: Some(&mut book),
                    ..Given::default()
                },
            );
            assert!(ran.ok(), "command {command}: {:?}", ran.result);
            assert_eq!(ran.stack, [I(5)], "command {command}");
            assert!(ran.printed.is_empty(), "command {command}: {:?}", ran.printed);
        }

        // Still fails with stack underflow if the script-name argument has the wrong type.
        let bad = run_given(
            &mut w,
            c,
            vec![Op::Const(I(1)), Op::Const(null), action(HANDLE_EVENT, 2), Op::Retn],
            Given {
                book: Some(&mut book),
                ..Given::default()
            },
        );
        assert!(!bad.ok());
    }

    /// `SetEventFloat` (`0x006508F0`), `SetEventObject` (`0x00650A10`), and `SetEventString` (`0x00650BC0`) keep a
    /// null event handle null instead of materializing `EventData::new(0)`.
    #[test]
    fn set_event_float_object_string_preserve_null_handle() {
        use crate::scripting::commands::EVENT;
        use crate::scripting::commands::names::{
            GET_EVENT_INTEGER, SET_EVENT_FLOAT, SET_EVENT_OBJECT, SET_EVENT_STRING, SIGNAL_EVENT,
        };
        use crate::scripting::value::Engine;

        let (mut w, _) = world();
        let hero = w.hero();
        let null = Value::Engine(Engine::null(EVENT));
        for (command, value) in [
            (SET_EVENT_FLOAT, F(1.5)),
            (SET_EVENT_OBJECT, O(hero)),
            (SET_EVENT_STRING, st("abc")),
        ] {
            let out = call(&mut w, hero, command, &[null.clone(), I(0), value]);
            assert_eq!(out, std::slice::from_ref(&null), "command {command} keeps null");
            assert_eq!(
                call(&mut w, hero, GET_EVENT_INTEGER, &[out[0].clone(), I(0)]),
                [I(-1)],
                "command {command}: GetEventInteger still answers -1 for null"
            );
            call(&mut w, hero, SIGNAL_EVENT, &[O(hero), out[0].clone()]);
            assert_eq!(w.queue_len(), 0, "command {command}: SignalEvent queues nothing");
        }
    }
}
