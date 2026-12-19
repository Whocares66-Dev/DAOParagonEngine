//! Synchronous script event delivery and event stack values.

use std::borrow::Cow;
use std::sync::Arc;

use super::Functions;
use crate::game::Game;
use crate::scripting::events::{self, EventData};
use crate::scripting::machine::Machine;
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::scripting::{delivery, trace};
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;

/// The type byte of an event's handle: ENGINE_STRUCTURE_0 (script.ldf), 0x10 and up as NWN's.
pub(super) const EVENT: u8 = 0x10;

/// engineevents.gda (m2da_base 114), the first source of a script name for an object event.
const ENGINE_EVENTS: i32 = 114;

/// Pop the handle without copying its payload. An event cell with no event payload is a null event.
pub(super) fn pop_event_handle(m: &mut Machine) -> Result<Engine, String> {
    match m.pop()? {
        Value::Engine(Engine { kind: EVENT, data }) => Ok(Engine {
            kind: EVENT,
            data: data.filter(|data| matches!(data.as_ref(), EngineData::Event(_))),
        }),
        v => Err(format!("an event wanted, {v:?} found")),
    }
}

pub(super) fn event_data(event: &Engine) -> Option<&EventData> {
    match event.data() {
        Some(EngineData::Event(data)) => Some(data),
        _ => None,
    }
}

/// Whether a call has to borrow the installed machine's scripts: it was given none, as a rule run under
/// [`World::with_installed_tables`](crate::world::World::with_installed_tables) is, and the world has a machine.
fn borrows_installed_scripts(game: &Game<'_>) -> bool {
    game.scripts.is_none() && game.world.has_script_host()
}

impl Game<'_> {
    /// Runs `run` with a game that can load scripts: this one where it was given scripts or the world has no machine,
    /// else the installed machine's (`World::with_script_host`), with its tables. A machine that hands over no scripts
    /// runs it as a world with none does.
    pub(crate) fn with_scripts<T>(&mut self, run: impl FnOnce(&mut Game<'_>) -> T) -> T {
        if borrows_installed_scripts(self) {
            self.world.with_script_host(run)
        } else {
            run(self)
        }
    }
}

impl Functions<'_> {
    /// Runs a script on an event at once, for `caller` (HandleEvent, HandleEvent_String): the script by its name as
    /// given, the loader (0x00A2DC10) appending ".ncs" and `Resources::Find` (0x004D5BA0) lower-casing it in ASCII and
    /// stripping nothing (DAOLib dev/FILES.md, "A name asked of `Resources::Find`", read 2026-10-29 by lib-agent-2): a
    /// name with an extension misses ("x.ncs" is asked as "x.ncs.ncs"), so the commands that cut one (HandleEvent,
    /// SetEventScript) cut it before. Empty runs nothing.
    ///
    /// A script the install does not have runs nothing and the caller goes on (#232: Denerim's
    /// `denar_core` hands its events to `zz_denar_core`, which ships nowhere). The exe's delivery
    /// 0x006985F0 calls `CVirtualMachine::RunScript` (0x00A31E70) and does not read its result:
    /// its loader 0x00A2DC10 finds no `<name>.ncs` (`Resources::Find` 0x004D5BA0), RunScript runs
    /// nothing, and the delivery goes on to its listeners; HANDLEEVENT (0x006586D0) and
    /// HandleEvent_String (0x006588E0) then return 0 (`XOR EAX,EAX` at 0x006588BF and 0x00658A77), so the calling
    /// script carries on. The loader's miss writes nothing a player sees (the strings it formats
    /// are dropped); the line logged here is Paragon's, for the logs.
    pub(crate) fn handle_event(&mut self, caller: u32, e: EventData, name: &str) -> Result<(), String> {
        self.handle_event_script(caller, e, Some(name))
    }

    /// As [`Game::with_scripts`] for a call of the script functions, which is nested anew over the installed machine's
    /// game.
    fn with_scripts<T>(&mut self, run: impl FnOnce(&mut Functions<'_>) -> T) -> T {
        if borrows_installed_scripts(&self.game) {
            self.game
                .world
                .with_script_host(|host| delivery::nested(host, None, run))
        } else {
            run(self)
        }
    }

    /// The script an event runs with on `object`, and the trace's line of the call: `name` where one is given, else
    /// the object's own. None, the trace told so, for an empty name.
    fn script_for<'n>(
        &mut self,
        object: u32,
        e: &EventData,
        name: Option<&'n str>,
    ) -> Option<(Cow<'n, str>, Option<String>)> {
        let call = trace::death_call(self.game.world, object, e, name);
        let script = match name {
            Some(name) => Cow::Borrowed(name),
            None => Cow::Owned(
                self.game
                    .world
                    .script_state(object)
                    .map_or_else(String::new, |state| state.script.clone()),
            ),
        };
        if script.is_empty() {
            trace::outcome(self.game.world, call, "no script assigned");
            return None;
        }
        Some((script, call))
    }

    /// Loads the script `name` and runs it on `object` as its valid OBJECT_SELF, under the name as given (`RunScript`
    /// 0x00A31E70 with its third argument 1). The object's current event is the caller's to set and to put back. A
    /// script the scripts do not have runs nothing and fails nothing: a line for the log, and the caller goes on.
    fn run_named(&mut self, object: u32, kind: i32, name: &str, call: Option<String>) -> Result<(), String> {
        let Some(script) = self.game.scripts.as_deref_mut().and_then(|scripts| scripts.load(name)) else {
            self.game
                .print(format!("no script {name} for event {kind} of {object}"));
            trace::outcome(self.game.world, call, "script not found");
            return Ok(());
        };
        let result = delivery::nested(&mut self.game, None, |inner| {
            let mut machine = Machine::default();
            machine.caller = object;
            machine.set_self_valid(true);
            machine.run_as(&script, name, inner)
        });
        match &result {
            Ok(()) => trace::outcome(self.game.world, call, "ok"),
            Err(error) => trace::outcome(self.game.world, call, format_args!("failed: {error}")),
        }
        result.map_err(|err| format!("in {err}"))
    }

    /// With no explicit name, reads the receiver's script name. Empty names run nothing. The event is the receiver's
    /// current one for the run and the one it had is put back after.
    fn handle_event_script(&mut self, caller: u32, e: EventData, name: Option<&str>) -> Result<(), String> {
        self.with_scripts(|f| -> Result<(), String> {
            let Some((script, call)) = f.script_for(caller, &e, name) else {
                return Ok(());
            };
            if f.game.scripts.is_none() {
                trace::outcome(f.game.world, call, "no script host");
                return Err("HandleEvent with no scripts to run".into());
            }
            let kind = e.kind;
            let held = f
                .game
                .world
                .script_state_mut(caller)
                .map(|o| o.replace_current_event(e));
            let ran = f.run_named(caller, kind, &script, call);
            if let (Some(held), Some(o)) = (held, f.game.world.script_state_mut(caller)) {
                o.current_event = held;
            }
            ran
        })
    }

    /// The same list as queued module delivery, also for a module listening to another object.
    /// Explicit HandleEvent calls still run just the requested script.
    fn run_area_or_module(&mut self, object: u32, e: EventData) -> Result<(), String> {
        if object != self.game.world.module() {
            return self.handle_event_script(object, e, None);
        }
        let mut result = Ok(());
        for name in self.game.world.module_event_scripts() {
            result = result.and(self.handle_event(object, e.clone(), &name));
        }
        result
    }

    /// Runs an event at once on an object, as the engine's `CCObject::RunEventScript` (0x00698960)
    /// does (APPLY_EFFECT, REMOVE_EFFECT, COMMAND_PENDING): not queued, the object its OBJECT_SELF,
    /// the script engineevents.gda names for the type (rules_core for these), else the object's.
    /// Delivery follows [`Self::deliver`].
    pub(crate) fn run_on_object(&mut self, object: u32, e: EventData) -> Result<(), String> {
        self.run_on_object_with(object, e, None)
    }

    /// [`Self::run_on_object`] with the event's own script (`own`, the wstring at the event's +0x2C), which
    /// `RunEventScript` (0x00698960) runs where engineevents.gda names none and before the object's own.
    ///
    /// An area or the module is no `CCObject`: an event run at once on one reaches `CCArea::EventHandler` (0x0067F180)
    /// or `CCModule::EventHandler` (0x005FF850), which run the receiver's own script whatever engineevents.gda or the
    /// event names, with no gate, no target set and no listeners ([`Self::hand_on`]).
    fn run_on_object_with(&mut self, object: u32, e: EventData, own: Option<&str>) -> Result<(), String> {
        // No machine in this call's hands: the world's own makes the delivery, inside this call
        // ([`World::deliver_now`]).
        if self.game.scripts.is_none() {
            self.game.world.deliver_now(object, e, own.map(str::to_owned));
            return Ok(());
        }
        if let Some(receiver) = self.game.world.get(object)
            && matches!(receiver.kind, ObjectType::Area | ObjectType::Module)
        {
            return self.run_area_or_module(object, e);
        }
        self.deliver_resolved(object, e, own)
    }

    /// `CCObject::RunEventScript` (0x00698960) as the orders call it: `Orders::OrderReceived` (0x007F6370),
    /// `Orders::UseObject`'s PLACEABLE_ONCLICK (0x007F6550) and `QueueCommand`'s PLAYER_COMMAND_ADDED (0x0073CD10) run
    /// their event at once on the object's script ([`Self::run_on_object`]), a failure logged.
    pub fn run_event_script(&mut self, object: u32, e: EventData) {
        self.run_event_script_with(object, e, None);
    }

    /// [`Self::run_event_script`] for an event that carries its own script (`own`, the event's +0x2C; none or empty for
    /// none), as `AIMaster::DeliverNow` (0x0064AD80) hands it on: the script run in place of the object's own. The
    /// delivery is made inside this call: by this call's machine as a nested run where it has one (a script command's
    /// handler), else by the world's installed one ([`World::deliver_now`](crate::world::World::deliver_now)).
    pub(crate) fn run_event_script_with(&mut self, object: u32, e: EventData, own: Option<&str>) {
        let own = own.filter(|s| !s.is_empty());
        // An object with no event handler (the party, a world map, a pin: `AIMaster::ProcessEvent` 0x0064A8C0 finds no
        // `CCObject` behind it nor an area or module type, 0x0064A95C..0x0064A9BF) has the event freed, nothing run.
        if self.game.world.get(object).is_some_and(|o| !o.kind.has_script_state()) {
            return;
        }
        let kind = e.kind;
        if let Err(error) = self.run_on_object_with(object, e, own) {
            self.game.print(format!("event {kind} on {object}: {error}"));
        }
    }

    /// An event delivered at once to an object with a script, as the engine's 0x006985F0 does
    /// (DAOLib dev/script_commands/events.md): nothing for an object not there, a type it has
    /// switched off (`EnablevEvent`) or no script; the target set to the object where the event
    /// names none; the script run; then each listener of the object's events of the type told, as
    /// `events::dispatch` tells them.
    pub(crate) fn deliver(&mut self, object: u32, e: EventData, name: &str) -> Result<(), String> {
        self.deliver_named(object, e, Some(name))
    }

    /// Uses the same precedence as [`events::event_script`], borrowing the receiver's name when it loads the script.
    fn deliver_resolved(&mut self, object: u32, e: EventData, own: Option<&str>) -> Result<(), String> {
        let table_script = self.game.tables.m2da_string(ENGINE_EVENTS, "Script", e.kind, "");
        let name = table_script
            .as_deref()
            .filter(|name| !name.is_empty())
            .or_else(|| own.filter(|name| !name.is_empty()));
        self.deliver_named(object, e, name)
    }

    fn deliver_named(&mut self, object: u32, mut e: EventData, name: Option<&str>) -> Result<(), String> {
        self.with_scripts(|f| -> Result<(), String> {
            let absent = f.game.world.get(object).is_none();
            if absent || events::gated(f.game.world, object, e.kind) {
                let call = trace::death_call(f.game.world, object, &e, name);
                trace::outcome(f.game.world, call, if absent { "missing object" } else { "gated" });
                return Ok(());
            }
            let Some((script, call)) = f.script_for(object, &e, name) else {
                return Ok(());
            };
            if f.game.scripts.is_none() {
                trace::outcome(f.game.world, call, "no script host");
                return Ok(());
            }
            if e.target == OBJECT_INVALID {
                e.target = object;
            }
            let kind = e.kind;
            // `CCObject::DeliverEventScript` (0x006985F0): `currentScriptEvent` stays set across both the script run
            // (0x006986A0) and the listener loop (0x006986B8..0x0069880E), restored only after all listeners finish
            // (0x00698828).
            let held = f
                .game
                .world
                .script_state_mut(object)
                .map(|o| o.replace_current_event(e));
            let ran = f.run_named(object, kind, &script, call);
            let mut heard = Ok(());
            // The listeners, as `events::tell_listeners` walks them: the list read again at each pass and the object's
            // LISTENER gate asked before each one, an area or the module told through its own script with no gate and
            // no target.
            let mut next = 0;
            while let Some(listener) = events::next_listener(f.game.world, object, kind, &mut next) {
                let mut heard_event = EventData::new(events::LISTENER);
                heard_event.creator = object;
                heard = heard.and(
                    if let Some(ObjectType::Area | ObjectType::Module) = f.game.world.get(listener).map(|o| o.kind) {
                        f.run_area_or_module(listener, heard_event)
                    } else {
                        f.deliver_resolved(listener, heard_event, None)
                    },
                );
            }
            if let (Some(held), Some(o)) = (held, f.game.world.script_state_mut(object)) {
                o.current_event = held;
            }
            ran.and(heard)
        })
    }

    /// The event HandleEvent (0x006586D0) and HandleEvent_String (0x006588E0) hand to OBJECT_SELF
    /// at once, by its kind: an area's goes to 0x0067BFB0 and the module's to 0x005FE840, which set
    /// the current event, run the script (`CVirtualMachine::RunScript` 0x00A31E70, its result not
    /// read) and free the event, with no gate, no target set and no listeners; any other object's
    /// to 0x006985F0 (`deliver`). Nothing for an object not there, and nothing for one with no slot 0x18 that is
    /// neither an area nor the module: the party (which GetGameObjectById does not answer), a world map and a pin
    /// have the event freed and no script run (HANDLEEVENT's `JNZ 0x0065888d` at 0x00658855, HandleEvent_String's
    /// at 0x00658A1A).
    pub(crate) fn hand_on(&mut self, object: u32, e: EventData, name: &str) -> Result<(), String> {
        match self.game.world.get(object).map(|o| o.kind) {
            None => Ok(()),
            Some(ObjectType::Area | ObjectType::Module) => self.handle_event(object, e, name),
            Some(kind) if !kind.has_script_state() => Ok(()),
            Some(_) => self.deliver(object, e, name),
        }
    }

    /// An event's handle, kept in the world.
    pub(crate) fn event_value(event: EventData) -> Value {
        let id = EngineData::Event(event);
        Value::Engine(Engine::new(EVENT, id))
    }

    /// The event a handle on the stack stands for; an empty one for the null handle. That is the
    /// event `RSADD` makes (type 0, no creator or target), which the null handle stands for here.
    /// The exe also has a null event, an array's element past its end, which most event functions
    /// do not test for and fault on, and a few answer apart (SetEventType pushes it back null,
    /// GetEventInteger answers -1: DAOLib dev/script_commands/events.md); here it is the empty
    /// event, as safe.
    pub(crate) fn pop_event(m: &mut Machine) -> Result<EventData, String> {
        Ok(Self::pop_event_or_null(m)?.unwrap_or_else(|| EventData::new(0)))
    }

    /// As [`Self::pop_event`], with `None` for the null event, the handle that stands for nothing (the exe's null
    /// pointer).
    pub(crate) fn pop_event_or_null(m: &mut Machine) -> Result<Option<EventData>, String> {
        let handle = pop_event_handle(m)?;
        Ok(match handle.data.map(Arc::unwrap_or_clone) {
            Some(EngineData::Event(event)) => Some(event),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{ENGINE_EVENTS, EventData, Functions};
    use crate::game::Game;
    use crate::math::Vec3;
    use crate::scripting::commands::names::PRINT_STRING;
    use crate::scripting::contract_tests::{Book, action, i, s};
    use crate::scripting::machine::Op;
    use crate::test_support::{TableRows, creature, world};

    #[test]
    fn an_event_tag_with_another_payload_is_null_even_when_shared() {
        use super::{EVENT, Engine, EngineData, Machine, Value};
        use crate::game::commands::{Location, script_commands::location_value};
        use crate::scripting::commands::names::{GET_EVENT_INTEGER, GET_EVENT_LOCATION, GET_EVENT_RESOURCE};
        use crate::scripting::machine::Host;

        let (mut world, _) = world();
        let mut functions = crate::scripting::delivery::functions(&mut world);
        let mut m = Machine::default();
        let malformed = Value::Engine(Engine::new(EVENT, EngineData::Player(1)));
        for (command, expected) in [
            (GET_EVENT_INTEGER, Value::Int(-1)),
            (GET_EVENT_RESOURCE, Value::Resource("".into())),
            (
                GET_EVENT_LOCATION,
                location_value(Location {
                    area: 0,
                    ..Location::empty()
                }),
            ),
        ] {
            m.push(Value::Int(0));
            m.push(malformed.clone());
            functions.call(&mut m, command, 2).unwrap();
            assert_eq!(m.pop().unwrap(), expected);
        }

        m.push(malformed.clone());
        m.push(malformed);
        assert_eq!(Functions::pop_event_or_null(&mut m).unwrap(), None, "shared");
        assert_eq!(Functions::pop_event_or_null(&mut m).unwrap(), None, "unique");
    }

    #[test]
    fn death_trace_reports_the_actual_dispatch_result_and_receiver() {
        use crate::scripting::{event_types::death, trace::ScriptTrace};
        let (mut world, area) = world();
        let victim = creature(&mut world, area, 0, Vec3::ZERO);
        let killer = world.hero();
        world.ecs_mut().insert_resource(ScriptTrace::new(true));
        world.clock_mut().now = 1.25;
        let tables = TableRows::default();
        let mut scripts = Book::default().with("victim", vec![Op::Retn]);
        let mut f = Functions::new(Game::new(&mut world, &tables, Some(&mut scripts)));
        f.run_on_object(victim, death::finished(killer)).unwrap();
        f.game.world.script_state_mut(victim).unwrap().script = "missing".into();
        f.run_on_object(victim, death::finished(killer)).unwrap();
        f.game.world.script_state_mut(victim).unwrap().script = "victim".into();
        f.run_on_object(victim, death::finished(killer)).unwrap();
        f.game
            .world
            .script_state_mut(victim)
            .unwrap()
            .disabled_events
            .insert(death::KIND);
        f.run_on_object(victim, death::finished(killer)).unwrap();
        let lines = world
            .ecs()
            .resource::<ScriptTrace>()
            .since(0)
            .map(|(_, line)| line)
            .collect::<Vec<_>>();
        assert_eq!(lines.len(), 4);
        assert!(lines[0].ends_with("no script assigned"));
        assert!(lines[1].ends_with("script not found"));
        assert!(lines[2].starts_with(&format!(
            "1.25 s: event 4 to {victim}: victim creator={killer} area={area}"
        )));
        assert!(lines[2].ends_with(" ok"));
        assert!(lines[3].ends_with(" gated"));
    }

    #[test]
    fn immediate_object_event_uses_the_table_then_the_event_then_the_receiver() {
        let (mut world, area) = world();
        let object = creature(&mut world, area, 0, Vec3::ZERO);
        world.script_state_mut(object).unwrap().script = "receiver".into();
        let mut scripts = ["table", "event", "receiver"]
            .into_iter()
            .fold(Book::default(), |book, name| {
                book.with(name, vec![i(0), s(name), action(PRINT_STRING, 2), Op::Retn])
            });
        let tables =
            TableRows::default()
                .text(ENGINE_EVENTS, "Script", 100, "table")
                .text(ENGINE_EVENTS, "Script", 101, "");
        let mut functions = Functions::new(Game::new(&mut world, &tables, Some(&mut scripts)));

        for (kind, own, expected) in [
            (100, Some("event"), "table"),
            (101, Some("event"), "event"),
            (101, Some(""), "receiver"),
            (102, None, "receiver"),
        ] {
            functions.run_event_script_with(object, EventData::new(kind), own);
            assert_eq!(functions.game.take_printed(), [expected]);
        }
    }

    #[test]
    fn deliver_named_keeps_current_event_alive_while_notifying_listeners() {
        use crate::scripting::commands::names::{
            DEPRECATED_EXECUTE_SCRIPT, GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_TYPE, INT_TO_STRING,
        };

        let (mut world, area) = world();
        let target = creature(&mut world, area, 0, Vec3::ZERO);
        let listener = creature(&mut world, area, 0, Vec3::ZERO);
        world.script_state_mut(listener).unwrap().script = "listener_script".into();
        world
            .script_state_mut(target)
            .unwrap()
            .replace_current_event(EventData::new(777));
        world.listen(target, listener, 1002);

        let listener_ops = vec![
            action(GET_CURRENT_EVENT, 0),
            action(GET_EVENT_CREATOR, 1),
            s("inspect"),
            action(DEPRECATED_EXECUTE_SCRIPT, 2),
            Op::Retn,
        ];
        let inspect_ops = vec![
            i(0),
            action(GET_CURRENT_EVENT, 0),
            action(GET_EVENT_TYPE, 1),
            action(INT_TO_STRING, 1),
            action(PRINT_STRING, 2),
            Op::Retn,
        ];
        let mut scripts = Book::default()
            .with("direct_script", vec![Op::Retn])
            .with("listener_script", listener_ops)
            .with("inspect", inspect_ops);
        let tables = TableRows::default();
        let mut functions = Functions::new(Game::new(&mut world, &tables, Some(&mut scripts)));
        functions
            .deliver(target, EventData::new(1002), "direct_script")
            .unwrap();
        assert_eq!(functions.game.take_printed(), ["1002"]);
        assert_eq!(
            world
                .script_state(target)
                .and_then(|o| o.current_event_ref())
                .map(|e| e.kind),
            Some(777)
        );
    }

    #[test]
    fn deliver_named_uses_installed_script_host_bypassing_engineevents() {
        use crate::scripting::commands::names::SET_LOCAL_INT;
        use crate::scripting::delivery::ScriptHost;
        use crate::scripting::events::Scripts;
        use crate::scripting::machine::Script;
        use crate::world::game::Data;
        use std::collections::HashMap;
        use std::sync::Arc;

        struct TestHost {
            scripts: HashMap<String, Arc<Script>>,
            tables: TableRows,
        }

        impl ScriptHost for TestHost {
            fn with(&self, run: &mut dyn FnMut(&mut dyn Scripts, &dyn Data)) {
                let mut book = Book(self.scripts.clone());
                run(&mut book, &self.tables);
            }
        }

        let (mut world, area) = world();
        let object = creature(&mut world, area, 0, Vec3::ZERO);
        world
            .script_state_mut(object)
            .unwrap()
            .locals
            .ints
            .declare("ran".into(), 0);

        let write_ran = |value: i32| vec![i(value), s("ran"), Op::SelfObject, action(SET_LOCAL_INT, 3), Op::Retn];
        let book = Book::default()
            .with("table_script", write_ran(1))
            .with("named_script", write_ran(2));
        let tables = TableRows::default().text(ENGINE_EVENTS, "Script", 70, "table_script");
        world.set_script_host(Arc::new(TestHost {
            scripts: book.0,
            tables,
        }));

        world.with_installed_tables(|game| {
            crate::scripting::delivery::deliver_named(game, object, EventData::new(70), "named_script").unwrap();
        });
        assert_eq!(
            world.script_state(object).unwrap().locals.ints.get("ran").copied(),
            Some(2),
            "must run named_script via ScriptHost without consulting engineevents.gda"
        );
    }
}
