//! Event queuing, delivery, and save records.

use super::{bare_world, call, waiting};
use crate::scripting::events::Scripts;
use crate::scripting::machine::Script;
use crate::scripting::value::Value;
use crate::world::World;
use std::sync::Arc;

/// An event of `kind` from the hero to the hero, as an engine caller makes one.
pub(super) fn event_of(w: &World, kind: i32) -> crate::scripting::events::EventData {
    let mut event = crate::scripting::events::EventData::new(kind);
    event.creator = w.hero();
    event.target = w.hero();
    event
}

/// `AIMaster::AddEventDeltaTime` (0x0064ACE0) as an engine caller calls it: `event` (to run `script`) queued to `to`,
/// due `days` and `ms` from now; whether it was queued.
pub(super) fn queue_event(
    w: &mut World,
    to: u32,
    delay: (i32, i32),
    event: crate::scripting::events::EventData,
    script: Option<&str>,
) -> bool {
    w.add_event_delta_time(to, delay.0, delay.1, event, script.map(str::to_owned))
}

/// [`queue_event`] of an event of `kind` to the hero, from the hero, with no script.
pub(super) fn queue_kind(w: &mut World, delay: (i32, i32), kind: i32) -> bool {
    let (to, event) = (w.hero(), event_of(w, kind));
    queue_event(w, to, delay, event, None)
}

/// `AIMaster::DeliverNow` (0x0064AD80): an event of `kind` delivered to the hero inside the call.
pub(super) fn deliver_now(w: &mut World, kind: i32) {
    let (to, event) = (w.hero(), event_of(w, kind));
    w.deliver_now(to, event, None);
}

/// A record of a save's AI event list (field 0x40F6), as `CAIEvent::ReadFromSave` (0x0079C0C0) reads it.
pub(super) fn saved_event(
    due: (i32, i32),
    caller: u32,
    target: u32,
    id: i32,
    data: Option<crate::world::state::ai_master::ReadScriptEvent>,
) -> crate::world::state::ai_master::ReadEvent {
    crate::world::state::ai_master::ReadEvent {
        day: due.0,
        time: due.1,
        caller,
        target,
        id,
        data,
    }
}

/// A save's script event struct (field 0x410A): an event of `kind` from `creator` to `target`, `script` its script, one
/// float of data.
pub(super) fn saved_data(
    kind: i32,
    creator: u32,
    target: u32,
    script: &str,
) -> crate::world::state::ai_master::ReadScriptEvent {
    let mut event = crate::scripting::events::EventData::new(kind);
    event.creator = creator;
    event.target = target;
    event.data.set_floats(vec![1.5]);
    crate::world::state::ai_master::ReadScriptEvent {
        event,
        script: Some(script.to_owned()),
    }
}

/// `AIMaster::Load` (0x0064AAD0) over a save's records; how many were kept.
pub(super) fn load_queue(w: &mut World, records: Vec<crate::world::state::ai_master::ReadEvent>) -> usize {
    w.load(records)
}

/// One record as a save writes it (`CAIEvent::WriteToSave` 0x0079BF10): the engine's id, whether the script template,
/// the due day and milliseconds, the caller, the object it goes to, and its data's type where it is written with data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Written {
    pub(super) id: i32,
    pub(super) script_template: bool,
    pub(super) due: (i32, i32),
    pub(super) caller: u32,
    pub(super) target: u32,
    pub(super) data: Option<i32>,
}

/// The AI event list a save writes (`AIMaster::WriteEventQueue` 0x0064A9D0), front first.
pub(super) fn written(w: &World) -> Vec<Written> {
    w.write_event_queue()
        .iter()
        .map(|e| Written {
            id: e.id,
            script_template: e.script_template,
            due: (e.day, e.time),
            caller: e.caller,
            target: e.target,
            data: e.data.map(|q| q.event.kind),
        })
        .collect()
}

/// The next event the drain hands to a script, with the object it is delivered to, taken off the queue.
pub(super) fn next_due(w: &mut World) -> Option<(u32, crate::scripting::events::Queued)> {
    w.next_due_to()
}

/// How many events wait on the AI master's queue.
pub(super) fn queued(w: &World) -> usize {
    w.queue_len()
}

/// The kinds of the events waiting, front first.
pub(super) fn waiting_kinds(w: &World) -> Vec<i32> {
    waiting(w).into_iter().map(|(_, kind)| kind).collect()
}

/// A world whose drain is out of time at its first reading of the real clock (the clock moves a second at every
/// reading), with `count` events of `kind` queued to the hero for now.
pub(super) fn out_of_time(count: usize, kind: i32) -> World {
    /// A second of real time in microseconds, past any budget of the drain below 500 events.
    const PAST_ANY_BUDGET_US: i64 = 1_000_000;
    let mut w = bare_world();
    crate::ai::ai_slice::begin_frame(&mut w, 16.0, false);
    for _ in 0..count {
        assert!(queue_kind(&mut w, (0, 0), kind));
    }
    let now = std::sync::atomic::AtomicI64::new(0);
    w.slice_mut()
        .set_clock(move || now.fetch_add(PAST_ANY_BUDGET_US, std::sync::atomic::Ordering::Relaxed));
    w
}

/// An event of `kind` from `creator` with `target` in its target field, as an engine caller makes one.
pub(super) fn script_event(kind: i32, creator: u32, target: u32) -> crate::scripting::events::EventData {
    let mut event = crate::scripting::events::EventData::new(kind);
    event.creator = creator;
    event.target = target;
    event
}

/// An event cell of `kind` as a script's Event(kind) makes one, run by the hero.
pub(super) fn event_cell(w: &mut World, kind: i32) -> Value {
    let hero = w.hero();
    let made = call(w, hero, crate::scripting::commands::names::EVENT, &[Value::Int(kind)]);
    made.into_iter().next().expect("Event leaves its event")
}

/// The `i`-th event waiting on the queue, front first: the object it is delivered to, the event and its script.
pub(super) fn waiting_event(w: &World, i: usize) -> (u32, crate::scripting::events::EventData, Option<String>) {
    let pending = w.pending_events();
    let (to, q) = pending[i];
    (to, q.event.clone(), q.script.clone())
}

/// Scripts asked for by name, none of them there: the names asked, in order.
#[derive(Default)]
pub(super) struct Asked(pub(super) Vec<String>);

impl Scripts for Asked {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.push(name.to_owned());
        None
    }
}

/// [`Asked`] installed as `w`'s script machine, with `data` its tables.
pub(super) fn install_asked(
    w: &mut World,
    data: Option<&'static (dyn crate::world::game::Data + Sync)>,
) -> Arc<crate::test_support::Installed<Asked>> {
    crate::test_support::install_scripts(w, Asked::default(), data)
}

/// The kinds of the events waiting for `to`, in the queue's order.
pub(super) fn waiting_for(w: &World, to: u32) -> Vec<i32> {
    waiting(w)
        .into_iter()
        .filter(|&(t, _)| t == to)
        .map(|(_, k)| k)
        .collect()
}
