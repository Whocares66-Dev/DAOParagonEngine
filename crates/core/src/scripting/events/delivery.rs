use std::borrow::Cow;
use std::sync::Arc;

use super::{Dispatched, EventData, LISTENER, Queued, Scripts};
use crate::scripting::commands::Functions;
use crate::scripting::machine::{Error, Machine, Script};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// The table of the engine's events, engineevents.gda (m2da_base 114): a script by event type.
const ENGINE_EVENTS: i32 = 114;

/// Runs a script for `target` with `event` as its current event, through `functions` (whose
/// world it changes); nested runs (`HandleEvent`) come back through here.
pub fn run_event(
    functions: &mut Functions<'_>,
    script: &Arc<Script>,
    target: u32,
    event: EventData,
) -> Result<(), Error> {
    // `DeliverEventScript` (0x006985F0) keeps the event on the object for its script (`MOV [EBP+0x2A8], ECX`,
    // 0x00698669) and puts back the one it had after (0x00698828); `GetCurrentEvent` reads the running object's own
    // (0x0065825F).
    let held = functions
        .game
        .world
        .script_state_mut(target)
        .map(|o| o.current_event.replace(event));
    let mut machine = Machine::default();
    machine.caller = target;
    let result = machine.run(script, functions);
    if let (Some(held), Some(o)) = (held, functions.game.world.script_state_mut(target)) {
        o.current_event = held;
    }
    result
}

/// Whether an object has switched an event type off (`EnablevEvent`: the gate 0x00698490 over its disabled set, DAOLib
/// dev/script_commands/events.md). The module's own is the same set at +0x178 (`CCModule::IsEventEnabled` 0x005FFE90:
/// enabled when the type is not in it; `SetEventEnabled` 0x00601610, whose second argument is `bEnable`, inserts the
/// type when it is 0 and erases it otherwise, as 0x00600E40 and 0x006010C0 do for the object's).
pub(crate) fn gated(world: &World, object: u32, kind: i32) -> bool {
    world
        .script_state(object)
        .is_some_and(|o| o.disabled_events.contains(&kind))
}

/// The script `RunEventScript` (0x00698960, events.md) runs an event with on an object: engineevents.gda's Script at
/// the row whose ID is the event type where it names one (the shipped table sends 33 to 36 and 65, APPLY_EFFECT to
/// COMMAND_COMPLETE and ITEM_ONHIT, to rules_core whatever the object's script); else the event's own (`own`: the
/// wstring at the event's +0x2C, which `DELAYEVENT` 0x00657F30 sets from its scriptname argument at 0x00658020; used
/// when its length, +0x40, is not 0); else the object's (+0x26C). Empty for none.
/// Borrows the event script name where possible (`own` or the object's own script) to avoid
/// heap allocation on the hot dispatch path.
fn resolve_event_script<'a>(
    world: &'a World,
    data: Option<&dyn Data>,
    object: u32,
    kind: i32,
    own: Option<&'a str>,
) -> Cow<'a, str> {
    if let Some(script) = data
        .and_then(|d| d.m2da_string(ENGINE_EVENTS, "Script", kind, ""))
        .filter(|s| !s.is_empty())
    {
        return Cow::Owned(script);
    }
    if let Some(own) = own.filter(|s| !s.is_empty()) {
        return Cow::Borrowed(own);
    }
    match world.script_state(object) {
        Some(o) if !o.script.is_empty() => Cow::Borrowed(&o.script),
        _ => Cow::Borrowed(""),
    }
}

/// Same resolution as [`resolve_event_script`], taking an owned `own` so [`deliver`] moves it into
/// `Dispatched::ran` without cloning when the event names its own script.
fn resolve_queued_event_script<'a>(
    world: &'a World,
    data: Option<&dyn Data>,
    object: u32,
    kind: i32,
    own: Option<String>,
) -> Cow<'a, str> {
    if let Some(script) = data
        .and_then(|d| d.m2da_string(ENGINE_EVENTS, "Script", kind, ""))
        .filter(|s| !s.is_empty())
    {
        return Cow::Owned(script);
    }
    if let Some(own) = own.filter(|s| !s.is_empty()) {
        return Cow::Owned(own);
    }
    match world.script_state(object) {
        Some(o) if !o.script.is_empty() => Cow::Borrowed(&o.script),
        _ => Cow::Borrowed(""),
    }
}

pub(crate) fn event_script(
    world: &World,
    data: Option<&dyn Data>,
    object: u32,
    kind: i32,
    own: Option<&str>,
) -> String {
    resolve_event_script(world, data, object, kind, own).into_owned()
}

/// An event run at once on `target`'s script, outside the queue (`CCObject::RunEventScript` 0x00698960, as
/// `CCCreature::Update` runs AMBIENT_CONTINUE at 0x006BE68E): through its gate to its script, then its listeners, as a
/// dispatched one is.
pub(crate) fn run_event_now(
    world: &mut World,
    scripts: &mut dyn Scripts,
    data: Option<&dyn Data>,
    done: &mut Dispatched,
    target: u32,
    event: EventData,
) {
    let at = world.world_ms();
    deliver(
        world,
        scripts,
        data,
        done,
        target,
        Queued {
            at,
            event,
            script: None,
        },
    );
}

/// `AIMaster::ProcessEvent` (0x0064A8C0) for a script event: one event delivered to `target`, through its gate to its
/// script, then to its listeners. The drain's delivery and a delivery at once ([`World::deliver_now`]) alike.
pub(crate) fn deliver(
    world: &mut World,
    scripts: &mut dyn Scripts,
    data: Option<&dyn Data>,
    done: &mut Dispatched,
    target: u32,
    queued: Queued,
) {
    let kind = queued.event.kind;
    // ProcessEvent (0x0064A8C0) resolves the target by id (0x005D5840) and, if no object answers, frees the event
    // silently (0x0064A9B5): an event for a destroyed object, or for one of an area let go, is dropped here. So is one
    // for an object with no handler, neither a `CCObject` (its slot 0x18 cast, 0x0064A91D, answers none) nor an area
    // (type 4, 0x0064A95F) nor the module (type 3): the party, a world map or a pin falls through to the same free
    // (0x0064A9BF).
    let Some(obj) = world.get(target) else {
        return;
    };
    if !obj.kind.has_script_state() {
        return;
    }
    if queued.event.plain == Some(crate::world::state::ai_master::NAMED_SCRIPT_EVENT) {
        super::event_handler_runs_named_script(world, scripts, data, done, target, queued.event);
        return;
    }
    // An area's handler (`CCArea::EventHandler` 0x0067F180) runs the area's own script straight away
    // (`RunAreaEventScript` 0x0067D6D0 passes the area's +0x38C to `CCArea::RunEventScript` 0x0067BFB0), and the
    // module's (`CCModule::EventHandler` 0x005FF850) the module's own (`CCModule::RunEventScripts` 0x005FEB00 passes
    // its +0x1F8 to `RunEventScript` 0x005FE840): engineevents.gda is not asked and the event's own script is passed
    // over, there is no switched-off test, the event's target is left as it came, and no listeners are told after. Only
    // `CCObject`'s delivery does those. The add-ins' scripts the module runs after its own (0x005FEB00's loop over
    // +0x26C) are not run: add-ins last (the ledger's note for 0x005FEB00).
    let own_script_alone = matches!(obj.kind, ObjectType::Area | ObjectType::Module);
    if !own_script_alone && gated(world, target, kind) {
        // CALL 0x00698633 in 0x006985F0
        return;
    }
    let name = if own_script_alone {
        Cow::Borrowed(world.script_state(target).map_or("", |o| o.script.as_str()))
    } else {
        resolve_queued_event_script(world, data, target, kind, queued.script)
    };
    if name.is_empty() {
        return;
    }
    if let Some(script) = load_for_log(scripts, done, &name, target, kind) {
        let name = name.into_owned();
        let mut event = queued.event;
        if !own_script_alone && event.target == OBJECT_INVALID {
            event.target = target;
        }
        run_loaded(world, scripts, data, done, name, &script, target, event);
    }
    if !own_script_alone {
        tell_listeners(world, scripts, data, done, target, kind); // CALL 0x006986B8 in 0x006985F0
    }
}

/// `CCObject::EventHandler` (0x00698A50), its case 0x1D ([`crate::world::state::ai_master::NAMED_SCRIPT_EVENT`], `CMP
/// EAX, 0x1d` at 0x00698B2D): the event becomes the object's current one (`MOV [ESI+0x2A8], EDI` at 0x00698B36) and the
/// script its string 0 names (`CDataArrays::GetString(0)`, 0x00698BDD) is run on the object at once
/// (`CVirtualMachine::RunScript` 0x00A31E70 at 0x00698BE9). `RunEventScript` (0x00698960) has no part in it: the
/// object's switched-off types are not asked, engineevents.gda names no script for it, the event's target is left as
/// queued and no listener is told. With no string 0, or an empty one, RunScript runs nothing (its name's length test,
/// 0x00A31EA8).
///
/// The handler's other cases are elsewhere: the script event 10 (0x00698AFD) is the rest of [`deliver`], the destroy
/// 0xB (0x00698B41) `world::destroy::deliver`. Left, each a case nothing here queues an event for (of
/// `AIMaster::AddEventDeltaTime` 0x0064ACE0's callers, the exe's own pass 10, 0xB and 0x1D alone, but the two below):
/// - 1 and 0x1C (0x00698A54, 0x00698A84), a stored script situation run (`RunScriptSituation` 0x00A320B0): queued by
///   AssignFunction and DelayFunction (0x00653C90, 0x00653D20), commands no script of the game calls and this VM does
///   not have, and by the client implementer's WaitFor and WaitUntil (0x006D3B70, 0x006D3BD0), which this host fails;
/// - 3, 4, 5, 0xE and 2 (`Play`, `OnAnimationEvent`, `AddEffect`, `RemoveEffectById`, `RemoveFromArea`) and 8 and 0x13
///   (the script of string 0 where object 0 is the caller, 0x00698BB5): no caller queues them.
///
/// Left too: the exe does not put the object's earlier current event back (+0x2A8 keeps the pointer to an event
/// `AIMaster::ProcessEvent` 0x0064A8C0 then frees); here it is put back as after any script ([`run_event`]).
pub(super) fn run_named_script(
    world: &mut World,
    scripts: &mut dyn Scripts,
    data: Option<&dyn Data>,
    done: &mut Dispatched,
    object: u32,
    event: EventData,
) {
    let Some(name) = event.data.strings().first().filter(|s| !s.is_empty()) else {
        return;
    };
    if let Some(script) = load_for_log(scripts, done, name, object, event.kind) {
        let name = name.to_owned();
        run_loaded(world, scripts, data, done, name, &script, object, event);
    }
}

/// The listeners' part of `CCObject::DeliverEventScript` (0x006985F0) once the object's own script has run: each
/// listener of its events of `kind` (`FindEventEntry` 0x00697350) is sent EVENT_TYPE_LISTENER with the object as its
/// creator. The list is read again at each pass (0x0069880E) and the object's own LISTENER gate asked before each
/// listener (0x00698724), so a listener's script that switches the type off on the object, or changes the list, is seen
/// by the listeners after it. A listener that is no object is passed over (0x00698712). An object listener gets it as
/// its own event (`RunEventScript`, so through this same delivery: its gate, its target set to it); an area or the
/// module through its own script alone (`RunAreaEventScript` 0x0067D6D0, `CCModule::RunEventScripts`, its own script
/// first), with no gate and no target set (0x006987A6, 0x006987D1).
fn tell_listeners(
    world: &mut World,
    scripts: &mut dyn Scripts,
    data: Option<&dyn Data>,
    done: &mut Dispatched,
    target: u32,
    kind: i32,
) {
    let mut next = 0;
    while let Some(listener) = next_listener(world, target, kind, &mut next) {
        if let Some(ObjectType::Area | ObjectType::Module) = world.get(listener).map(|o| o.kind) {
            let name = world.script_state(listener).map_or("", |o| o.script.as_str());
            if !name.is_empty()
                && let Some(script) = load_for_log(scripts, done, name, listener, LISTENER)
            {
                let name = name.to_owned();
                let mut heard = EventData::new(LISTENER);
                heard.creator = target;
                run_loaded(world, scripts, data, done, name, &script, listener, heard);
            }
        } else {
            let mut heard = EventData::new(LISTENER);
            heard.creator = target;
            let at = world.world_ms();
            let queued = Queued {
                at,
                event: heard,
                script: None,
            };
            deliver(world, scripts, data, done, listener, queued);
        }
    }
}

/// The next listener of `object`'s events of `kind` to tell, from index `*next` of the list as it is now, moving
/// `*next` on: none once the list is passed or the object has switched LISTENER off (0x00698724, asked before each
/// listener). A listener that is no object is passed over (0x00698712).
pub(crate) fn next_listener(world: &World, object: u32, kind: i32, next: &mut usize) -> Option<u32> {
    let listeners = world.listeners_of(object, kind);
    if *next >= listeners.len() {
        return None;
    }
    if gated(world, object, LISTENER) {
        *next = listeners.len();
        return None;
    }
    while let Some(&listener) = listeners.get(*next) {
        *next += 1;
        if world.get(listener).is_some() {
            return Some(listener);
        }
    }
    None
}

/// Loads `name` for `runner`, recording a log entry if missing.
fn load_for_log(
    scripts: &mut dyn Scripts,
    done: &mut Dispatched,
    name: &str,
    runner: u32,
    kind: i32,
) -> Option<Arc<Script>> {
    let loaded = scripts.load(name);
    if loaded.is_none() {
        done.log.push(format!("no script {name} for event {kind} of {runner}"));
    }
    loaded
}

/// Runs a loaded script on `runner` for `dispatch`, recording its print log and run result.
fn run_loaded(
    world: &mut World,
    scripts: &mut dyn Scripts,
    data: Option<&dyn Data>,
    done: &mut Dispatched,
    name: String,
    script: &Arc<Script>,
    runner: u32,
    event: EventData,
) {
    let kind = event.kind;
    let mut functions = crate::scripting::delivery::functions(world);
    functions.game.scripts = Some(scripts);
    functions.game.tables = data;
    let result = run_event(&mut functions, script, runner, event);
    done.log.append(&mut functions.game.take_printed());
    done.ran.push((name, runner, kind, result));
}
