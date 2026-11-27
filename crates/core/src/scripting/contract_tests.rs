//! The scripting page's requirements (scratch-tools/pages/scripting.md, the script machine, the command dispatch and the
//! events as the exe has them, GOG 1.05), each the description of the one test that checks it, a file a mechanism under
//! `contract_tests/`. A test runs a script as the game does (a script of instructions run for an object, a script
//! command called on cells it pushed, an event queued, drained, delivered now or handled) and reads what a script reads
//! (the stack it left, the event current on its object, what it printed), what the drain ran and in which order, and
//! what a save writes of the queue.
//!
//! Each requirement is one sentence, `[scope] [condition] the <component> shall <timing> <response>.`, with the exe
//! functions it stands for in brackets at its end. The timing is one of: `immediately` (inside the call, before it
//! returns), `at the next update` (here: at the next frame's drain), `within N updates`, `for`, `until`, `before`,
//! `after`, `never`, `in this order`; a continuous value carries its tolerance. Several cases of one requirement are one
//! test with a named case table.
//!
//! # Components
//!
//! A sentence's subject is one of these, the module that holds the rule as the exe names it:
//!
//! - the machine: `CVirtualMachine` (`RunScript` 0x00A31E70, `LoadScript` 0x00A2DC10, `RunScriptChunk` 0x00A301B0),
//!   with its stack and values (`CVirtualMachineStack` 0x00A2D420, `ScriptArray` 0x00A2D260);
//! - the dispatch: `CVirtualMachineCommands::ExecuteCommand` (0x0064DD60) over the table `InitializeCommands`
//!   (0x00675210) fills, with the typed pops a handler makes (`StackPopInteger` 0x00A2F3C0 and its like);
//! - the script command: one of the machine's own commands' handlers (printing, maths, strings, conversions, the
//!   scripts', the events'), named in the sentence;
//! - the event: `CScriptEvent` (0x0069BAC0), the record a script makes, reads and changes;
//! - the AI master: `AIMaster`'s event half, its queue (`AddEventDeltaTime` 0x0064ACE0), its drain (`Update` 0x0064AF00,
//!   `UpdateState` 0x0064AE30, `ProcessEvent` 0x0064A8C0), its delivery at once (`DeliverNow` 0x0064AD80), its save
//!   (`WriteEventQueue` 0x0064A9D0, `Load` 0x0064AAD0);
//! - the receiver: the object, area or module an event reaches (`CCObject::EventHandler` 0x00698A50, `RunEventScript`
//!   0x00698960, `DeliverEventScript` 0x006985F0, its gate 0x00698490 and its listeners; `CCArea` 0x0067F180,
//!   0x0067BFB0; `CCModule` 0x005FF850, 0x005FEB00; `CCCreature::EventHandler` 0x006A25C0, the switch that hands a
//!   queued item that is no script event to its owner);
//! - the list scripts: the add-ins' `PRCSCR_*` collection an area list runs (0x006FBA00).
//!
//! # Lodged here, and lodged elsewhere
//!
//! Taken over: the events' own commands from the command chain's `game/commands/contract_tests/places.rs` (an event's
//! location, resource and script, the listeners, EnableEvent; the file emptied and went); the listener records' tests
//! the world's rollout left in `world/state/object.rs`; the creature's event handler and the AI queue's save, read and
//! load tests the abilities' rollout left in `game/combat/ability.rs`. Handed on: the AddAbility and modal tests of
//! `commands/world/creature_abilities.rs` and the SetCooldown tests of `game/commands/queue.rs`, folded into the
//! abilities' requirements (`game/abilities/contract_tests`).
//!
//! Shared with the world: the AI master's list, its clock and its save are the world's requirements
//! (`world/contract_tests/queue.rs`); here are the delivery's orders and the receivers.
//!
//! Left for their areas, their rule another's: the command families under `commands/` whose handler acts on another
//! area (combat, effects, gui, items, party, world, creature_commands) and the tests of other areas still in
//! `commands.rs`, `events.rs`, `strings.rs` and `commands/machine/events.rs`; the machine family's local variables
//! (`commands/machine/local_variables.rs`, `ScriptVariableTable`'s) and object identity
//! (`commands/machine/object_identity.rs`, the object table's), both the world's.
//!
//! # Open list
//!
//! Behaviours that cannot yet be put as an exact requirement, or where Paragon departs from the exe, with the evidence;
//! none of them is a test until it is settled, but a test that states Paragon's own side of one is named by it.
//!
//! 1. Settled: the frame's client pass comes before the drain (queue.rs, #536).
//! 2. Lines the exe never writes. Paragon's log carries a missing event script's "no script <name> for event <type> of
//!    <object>" (events.rs `deliver`, the HandleEvent path), a missing list script's "no list script <name>"
//!    (list_scripts.rs `run_due`); a failed nested or handed script's "Deprecated_ExecuteScript <name>: <error>"
//!    (commands/machine/scripts.rs), "HandleEvent <name>: <error>" and "HandleEvent_String <name>: <error>" are notes
//!    for the host's log (`Game::note`), not print lines; the exe's miss runs nothing and logs nothing (`RunScript` 0x00A31E70, `LoadScript`
//!    0x00A2DC10) and ExecuteScript drops RunScript's answer unlogged (0x00653EA8, 0x00653ECC). The requirements read
//!    the scripts' own lines and leave these out.
//! 3. SHRIGHT of a negative int, and USHRIGHT: Paragon shifts with `wrapping_shr` (machine.rs), where the exe's are
//!    other shifts (0x00A312BB, 0x00A3131C). No shipped script uses them.
//! 4. WAITFOR fails the run where the game machine's implementer drops the state and goes on (slot 11 answers 0,
//!    0x00A21F90). The shipped game makes no saved state.
//! 5. A comparison with a NaN ends the run, where the exe's FCOM compares unordered and the run goes on.
//! 6. MUL and DIV of two vectors end the run, where the exe passes them over.
//! 7. The module's add-in scripts are not run: `CCModule::RunEventScripts` (0x005FEB00) runs the module's own script,
//!    then each add-in's (+0x26C); Paragon runs the own one alone (delivery.rs states that one).
//! 8. A drain stops at 10,000 events (`MOST_EVENTS_A_DISPATCH`); `UpdateState` (0x0064AE30) has no count.
//! 9. Raises queued "now" that the exe runs inside its call (`World::queue_to` due now, the `delayed` flag,
//!    `take_last_queued`): such an event reaches its script at the next drain, after every instruction that follows the
//!    raise. Each raise is its own area's (a command's end, character creation); the requirements here state the exe's
//!    two ways for the raises they name (delivery.rs, queue.rs).
//! 10. The client master's own queue (`ClientAIMaster` 0x0064A2D0, `AddEventDeltaTime` 0x0064A230), which WaitFor and
//!     WaitUntil queue to, is not ported.
//! 11. Settled: 651 and 654 have no handler, as `InitializeCommands` (0x00675210) registers none (dispatch.rs, #537).
//! 12. The commands that take a stored state: the exe registers AssignFunction (6, 0x00653C90), DelayFunction (7,
//!     0x00653D20) and CommandDoFunction (585, 0x006703C0) in `InitializeCommands` (0x00675210), each popping the state
//!     STORE_STATE made (`StackPopCommand` 0x00A2FD10): the first two queue it as an item of kind 1 (`AddEventDeltaTime`
//!     0x0064ACE0) that `RunScriptSituation` (0x00A320B0) runs later, the third makes a command of type 6 of it; script.ldf names none of them, so no script the toolset compiles calls them, but a
//!     script's bytes can. Paragon's table holds none of the three (a script calling one ends with -642), so only the
//!     machine's half is here: machine.rs's `open_12_a_stored_state_resumes_at_its_mark_on_the_cells_taken`, through a
//!     host standing for them. Item 4 (WAITFOR) waits on the same port.

mod conversions;
mod delivery;
mod dispatch;
mod event;
mod handlers;
mod list_scripts;
mod listeners;
mod machine;
mod maths;
mod printing;
mod queue;
mod saves;
mod scripts;
mod strings;
mod values;

use crate::scripting::commands::Functions;
use crate::world::game::Data;
use std::collections::HashMap;

pub(crate) use crate::math::Vec3;
pub(crate) use crate::scripting::events::{Dispatched, EventData, Queued, Scripts};
pub(crate) use crate::scripting::machine::{Error, Machine, Op, Pair, Script};
pub(crate) use crate::scripting::value::Value::{self, Float as F, Int as I, Object as O};
pub(crate) use crate::scripting::value::{Engine, OBJECT_INVALID};
pub(crate) use crate::test_support::TableRows;
pub(crate) use crate::world::World;
pub(crate) use crate::world::state::engine_structures::EngineData;
pub(crate) use crate::world::state::object::ObjectType;
pub(crate) use std::sync::Arc;

/// Fixture: an event type a script raises (the scripts' own begin at 1000).
pub(crate) const SCRIPTS_OWN: i32 = 1001;
/// Fixture: a second event type of the scripts' own.
pub(crate) const SCRIPTS_OTHER: i32 = 1002;

// The world: an area of the module, objects in it.

/// A world with nothing made in it but the module and the hero.
pub(crate) fn world() -> World {
    World::default()
}

/// An area of the module, the hero in it.
pub(crate) fn area(w: &mut World) -> u32 {
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let hero = w.hero();
    w.get_mut(hero).unwrap().area = area;
    area
}

/// An object of `kind` in `area`, tagged `tag`, whose script is `script` (empty for none).
pub(crate) fn object_in(w: &mut World, area: u32, kind: ObjectType, tag: &str, script: &str) -> u32 {
    let o = w.add(kind, tag, tag, area, Vec3::ZERO);
    w.get_mut(o).unwrap().script = script.to_owned();
    o
}

/// A creature in an area of its own, whose script is `script`.
pub(crate) fn creature(w: &mut World, script: &str) -> u32 {
    let a = area(w);
    object_in(w, a, ObjectType::Creature, "c", script)
}

// Scripts: instructions assembled, a book of scripts by name.

/// A string constant pushed.
pub(crate) fn s(text: &str) -> Op {
    Op::Const(Value::String(Arc::from(text)))
}

/// A resource name pushed.
pub(crate) fn r(text: &str) -> Op {
    Op::Const(Value::Resource(Arc::from(text)))
}

/// An int pushed.
pub(crate) fn i(n: i32) -> Op {
    Op::Const(I(n))
}

/// A string cell.
pub(crate) fn st(text: &str) -> Value {
    Value::String(Arc::from(text))
}

/// A resource cell.
pub(crate) fn res(text: &str) -> Value {
    Value::Resource(Arc::from(text))
}

/// ACTION: script command `command` called with `args` arguments.
pub(crate) fn action(command: u16, args: u8) -> Op {
    Op::Action { command, args }
}

/// The instructions that push `cells` (the first on top) and call `command` with a count of `count`.
pub(crate) fn calling(command: u16, count: u8, cells: &[Value]) -> Vec<Op> {
    let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
    ops.push(action(command, count));
    ops
}

/// A script named `name` of `ops`.
pub(crate) fn script(name: &str, ops: Vec<Op>) -> Arc<Script> {
    Arc::new(Script::assemble(name, ops))
}

/// The scripts a test's game has, by name.
#[derive(Default)]
pub(crate) struct Book(pub(crate) HashMap<String, Arc<Script>>);

impl Scripts for Book {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.get(name).cloned()
    }
}

impl Book {
    /// `name` added, of `ops`.
    pub(crate) fn with(mut self, name: &str, ops: Vec<Op>) -> Self {
        self.0.insert(name.to_owned(), script(name, ops));
        self
    }

    /// `name` added, a script that reports itself: it prints its current event's type followed by its name, then its
    /// event's creator ([`reporter`]).
    pub(crate) fn reporting(self, name: &str) -> Self {
        self.with(name, reporter(name))
    }
}

/// A book of reporting scripts.
pub(crate) fn reporters(names: &[&str]) -> Book {
    names.iter().fold(Book::default(), |b, n| b.reporting(n))
}

/// A script printing its current event's type with `name` after it (`"1001rec"`), then the event's creator
/// (PrintObject's line).
pub(crate) fn reporter(name: &str) -> Vec<Op> {
    use crate::scripting::commands::names::{
        GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_TYPE, INT_TO_STRING, PRINT_OBJECT, PRINT_STRING,
    };
    vec![
        i(0),
        action(GET_CURRENT_EVENT, 0),
        action(GET_EVENT_TYPE, 1),
        action(INT_TO_STRING, 1),
        s(name),
        Op::Add(Pair::StringString),
        action(PRINT_STRING, 2),
        i(0),
        i(0),
        action(GET_CURRENT_EVENT, 0),
        action(GET_EVENT_CREATOR, 1),
        action(PRINT_OBJECT, 2),
        Op::Retn,
    ]
}

// Runs: the one place a test makes a script call.

/// What a run left: how it ended, the stack, what it printed (its own lines and those of the runs nested in it).
#[derive(Debug)]
pub(crate) struct Ran {
    pub(crate) result: Result<(), Error>,
    pub(crate) stack: Vec<Value>,
    pub(crate) printed: Vec<String>,
}

impl Ran {
    /// Whether the run ended without an error.
    pub(crate) fn ok(&self) -> bool {
        self.result.is_ok()
    }
}

/// What a run is given beside the world: its scripts, its tables, the event it handles.
#[derive(Default)]
pub(crate) struct Given<'a> {
    pub(crate) book: Option<&'a mut Book>,
    pub(crate) tables: Option<&'a dyn Data>,
    pub(crate) event: Option<EventData>,
}

/// `ops` run as a script named "test" for `caller` (OBJECT_SELF), with what `given` gives.
pub(crate) fn run_given(w: &mut World, caller: u32, ops: Vec<Op>, given: Given<'_>) -> Ran {
    let script = script("test", ops);
    let mut machine = Machine::default();
    machine.caller = caller;
    let mut f: Functions<'_> = crate::scripting::delivery::functions(w);
    f.game.scripts = given.book.map(|b| b as &mut dyn Scripts);
    f.game.tables = given.tables;
    f.event = given.event;
    let result = machine.run(&script, &mut f);
    Ran {
        result,
        stack: machine.stack().to_vec(),
        printed: f.game.take_printed(),
    }
}

/// `ops` run for `caller` with no scripts and no tables.
pub(crate) fn run(w: &mut World, caller: u32, ops: Vec<Op>) -> Ran {
    run_given(w, caller, ops, Given::default())
}

/// `ops` run for `caller` with the scripts of `book`.
pub(crate) fn run_with(w: &mut World, book: &mut Book, caller: u32, ops: Vec<Op>) -> Ran {
    run_given(
        w,
        caller,
        ops,
        Given {
            book: Some(book),
            ..Given::default()
        },
    )
}

/// A script `caller` runs: `cells` pushed (the first on top), then `command` called with their count.
pub(crate) fn call(w: &mut World, caller: u32, command: u16, cells: &[Value]) -> Ran {
    call_counted(w, caller, command, cells.len() as u8, cells)
}

/// [`call`] with the instruction's count given apart from the cells pushed.
pub(crate) fn call_counted(w: &mut World, caller: u32, command: u16, count: u8, cells: &[Value]) -> Ran {
    let mut ops = calling(command, count, cells);
    ops.push(Op::Retn);
    run(w, caller, ops)
}

/// A command called with no object running it (OBJECT_SELF invalid) in a world of its own: what it left.
pub(crate) fn call_alone(command: u16, cells: &[Value]) -> Ran {
    call(&mut world(), OBJECT_INVALID, command, cells)
}

/// The one cell a run left, failing the test where it left another count.
pub(crate) fn one(ran: &Ran) -> &Value {
    match ran.stack.as_slice() {
        [v] => v,
        other => panic!("one cell left, not {other:?} ({:?})", ran.result),
    }
}

// Events: made, kept as a script's value, queued, drained, delivered now.

/// An event of `kind` from `creator` to `target`.
pub(crate) fn event(kind: i32, creator: u32, target: u32) -> EventData {
    let mut e = EventData::new(kind);
    e.creator = creator;
    e.target = target;
    e
}

/// `e` as a script's event value, kept in the world's engine structures.
pub(crate) fn kept_event(w: &mut World, e: EventData) -> Value {
    use crate::scripting::commands::names::EVENT;
    let Value::Engine(Engine { kind, .. }) = *one(&call(w, OBJECT_INVALID, EVENT, &[I(0)])) else {
        panic!("Event pushes an engine structure");
    };
    Value::Engine(Engine {
        kind,
        id: w.keep(EngineData::Event(e)),
    })
}

/// The event a script value holds.
pub(crate) fn event_of(w: &World, v: &Value) -> EventData {
    match v {
        Value::Engine(Engine { id, .. }) => match w.engine(*id) {
            Some(EngineData::Event(e)) => e.clone(),
            other => panic!("no event behind {v:?}: {other:?}"),
        },
        other => panic!("not an engine structure: {other:?}"),
    }
}

/// The event current on `o`, as GetCurrentEvent reads it.
pub(crate) fn current_event(w: &World, o: u32) -> Option<EventData> {
    w.get(o).and_then(|x| x.current_event.clone())
}

/// `e` queued for `to` by the engine, `ms` after now (0: no delay), as `AddEventDeltaTime` queues it.
pub(crate) fn queue(w: &mut World, to: u32, ms: i32, e: EventData) {
    assert!(w.add_event_delta_time(to, 0, ms, e, None));
}

/// The queue's items in its order: (the object each goes to, its event's type).
pub(crate) fn queued(w: &World) -> Vec<(u32, i32)> {
    w.pending_events()
        .into_iter()
        .map(|(to, q)| (to, q.event.kind))
        .collect()
}

/// The world's clock moved on by `ms`.
pub(crate) fn later(w: &mut World, ms: u32) {
    w.now += f64::from(ms) / 1000.0;
}

/// The queue drained with `book`'s scripts and no tables: every event due delivered, those its scripts queue due
/// with them too (`AIMaster::Update(0)`, unbudgeted).
pub(crate) fn drain(w: &mut World, book: &mut Book) -> Dispatched {
    crate::scripting::events::dispatch(w, book, None)
}

/// [`drain`] with tables.
pub(crate) fn drain_with(w: &mut World, book: &mut Book, tables: &dyn Data) -> Dispatched {
    crate::scripting::events::dispatch(w, book, Some(tables))
}

/// The frame's drain, as the host's frame makes it: only where the frame drains, within the budget.
pub(crate) fn frame_drain(w: &mut World, book: &mut Book) -> Dispatched {
    crate::scripting::events::dispatch_budgeted(w, book, None)
}

/// The scripts a drain ran, in order: (the script, the object it ran for, the event's type).
pub(crate) fn ran(d: &Dispatched) -> Vec<(&str, u32, i32)> {
    d.ran
        .iter()
        .map(|(name, o, kind, _)| (name.as_str(), *o, *kind))
        .collect()
}

// The machine's calls: a print, a nested run, a command over a cell beneath.

// From conversions.rs:
/// `command` called on `cells` (the first on top) over a string cell beneath them, in a world of its own: the cells it
/// pushed, the cell beneath asserted kept.
pub(crate) fn pushed(command: u16, cells: &[Value]) -> Vec<Value> {
    let beneath = st("beneath");
    let mut given = cells.to_vec();
    given.push(beneath.clone());
    let ran = call_counted(&mut world(), OBJECT_INVALID, command, cells.len() as u8, &given);
    assert!(ran.ok(), "command {command}: {ran:?}");
    assert_eq!(
        ran.stack.first(),
        Some(&beneath),
        "command {command}: the cell beneath kept"
    );
    ran.stack[1..].to_vec()
}

/// [`pushed`] where the command pushes one cell: that cell.
pub(crate) fn one_pushed(command: u16, cells: &[Value]) -> Value {
    match pushed(command, cells).as_slice() {
        [v] => v.clone(),
        other => panic!("command {command} pushed {other:?}"),
    }
}

// From dispatch.rs:
/// Fixture: the cell a script left under a command's arguments.
pub(crate) const BELOW: i32 = 77;

// From machine.rs:
/// PrintString(`text`): the instructions of a script's print of the line `text`.
pub(crate) fn say(text: &str) -> Vec<Op> {
    vec![
        i(0),
        s(text),
        action(crate::scripting::commands::names::PRINT_STRING, 2),
    ]
}

/// Deprecated_ExecuteScript(`name`, `target`): the instructions of a script running another, nested, for `target`.
pub(crate) fn executing(name: &str, target: u32) -> Vec<Op> {
    vec![
        Op::Const(O(target)),
        s(name),
        action(crate::scripting::commands::names::DEPRECATED_EXECUTE_SCRIPT, 2),
    ]
}

/// `ops` run for no object with no scripts: whether the run counts as run (its stack balanced), and its int answer.
pub(crate) fn answered(w: &mut World, ops: Vec<Op>) -> (bool, Option<i32>) {
    let script = script("test", ops);
    let mut machine = Machine::default();
    machine
        .run(&script, &mut crate::scripting::delivery::functions(w))
        .unwrap();
    (machine.left_balanced(), machine.return_integer())
}

// From printing.rs:
/// The text of a string cell.
pub(crate) fn text_of(v: &Value) -> Option<&str> {
    match v {
        Value::String(s) => Some(s),
        _ => None,
    }
}

// The events' stage: a creature among the objects an event's places and listeners name; a local int; a save's event.

// From event.rs:
/// The null event as a script holds it: an event value whose handle is 0, the one RSADD makes and GetCurrentEvent
/// answers for an object with none.
pub(crate) fn null_event(w: &mut World) -> Value {
    let Value::Engine(Engine { kind, .. }) = kept_event(w, EventData::new(0)) else {
        panic!("an event is an engine structure");
    };
    Value::Engine(Engine { kind, id: 0 })
}

/// Fixture: an id no object has, for a stage's case rows.
pub(crate) const MISSING: u32 = 0x0012_3456;

/// The objects of a test of an event's places and of the listeners: a creature `c` in `area`, a second area `there`, a
/// placeable, a world map and a pin in `area`, three creatures `l` that listen, and a party object.
pub(crate) struct Stage {
    pub(crate) w: World,
    pub(crate) c: u32,
    pub(crate) area: u32,
    pub(crate) there: u32,
    pub(crate) placeable: u32,
    pub(crate) map: u32,
    pub(crate) pin: u32,
    pub(crate) l: [u32; 3],
    pub(crate) party_object: u32,
}

/// Who a case row names, made an id by [`Stage::id`].
#[derive(Clone, Copy, Debug)]
pub(crate) enum Who {
    C,
    Area,
    There,
    Module,
    Party,
    PartyObject,
    Placeable,
    Map,
    Pin,
    L0,
    L1,
    L2,
    Missing,
    Invalid,
}

pub(crate) fn stage() -> Stage {
    let mut w = world();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let there = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let placeable = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let map = w.add(ObjectType::Map, "m", "m", area, Vec3::ZERO);
    let pin = w.add(ObjectType::MapPatch, "pin", "pin", area, Vec3::ZERO);
    let l = [0, 1, 2].map(|i| w.add(ObjectType::Creature, &format!("l{i}"), "l", area, Vec3::ZERO));
    let party_object = w.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
    Stage {
        w,
        c,
        area,
        there,
        placeable,
        map,
        pin,
        l,
        party_object,
    }
}

impl Stage {
    pub(crate) fn id(&self, who: Who) -> u32 {
        match who {
            Who::C => self.c,
            Who::Area => self.area,
            Who::There => self.there,
            Who::Module => self.w.module(),
            Who::Party => self.w.party(),
            Who::PartyObject => self.party_object,
            Who::Placeable => self.placeable,
            Who::Map => self.map,
            Who::Pin => self.pin,
            Who::L0 => self.l[0],
            Who::L1 => self.l[1],
            Who::L2 => self.l[2],
            Who::Missing => MISSING,
            Who::Invalid => OBJECT_INVALID,
        }
    }

    /// One script command run by `c`, the first cell on top: what it left on the stack, the run ending well.
    pub(crate) fn cmd(&mut self, command: u16, cells: &[Value]) -> Vec<Value> {
        let ran = call(&mut self.w, self.c, command, cells);
        assert!(ran.ok(), "{:?}", ran.result);
        ran.stack
    }

    /// A location kept for a script.
    pub(crate) fn keep(&mut self, l: crate::game::commands::Location) -> Value {
        crate::game::commands::script_commands::keep_location(
            crate::scripting::delivery::functions(&mut self.w).game.world,
            l,
        )
    }
}

// From queue.rs:
/// `o`'s local int `name`, none where unset.
pub(crate) fn local_int(w: &World, o: u32, name: &str) -> Option<i32> {
    w.get(o).and_then(|x| x.locals.ints.get(name).copied())
}

// From saves.rs:
/// A save's engine event 24 as `AIMaster::Load` queues it: its time, the place it puts `mover` at, and the creature.
pub(crate) fn location_event(at: i64, place: Vec3, mover: u32) -> Queued {
    let mut event = EventData::new(1001);
    event.data.set_floats(place.to_array().to_vec());
    event.data.set_objects(vec![mover]);
    Queued {
        at,
        event,
        script: None,
    }
}
