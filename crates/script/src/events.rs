//! Events (dev/plan.md, workstream 5): what wakes a script. An event is one of the engine's
//! structures (script.ldf's ENGINE_STRUCTURE_0): its type (script.ldf's `EVENT_TYPE_*` under
//! 1000, the scripts' own in `events_h` from 1000), its creator and target, and its arguments by
//! index, of each kind. `SignalEvent` queues one to an object, `DelayEvent` after a time and
//! perhaps to another script, and the dispatcher hands each due event to its target's script,
//! which handles it or passes it on (`HandleEvent`, usually to `rules_core`).

use std::sync::Arc;

use crate::functions::Functions;
use crate::machine::{Error, Machine, Script};
use crate::world::World;

/// An event's contents.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EventData {
    pub kind: i32,
    pub creator: u32,
    pub target: u32,
    pub ints: Vec<i32>,
    pub floats: Vec<f32>,
    pub objects: Vec<u32>,
    pub strings: Vec<String>,
    pub locations: Vec<crate::commands::Location>,
    pub resources: Vec<String>,
    /// Its effects: an APPLY_EFFECT or REMOVE_EFFECT event's effect is effect 0
    /// (`GetCurrentEffect`, effects.rs).
    pub effects: Vec<crate::effects::EffectData>,
}

impl EventData {
    pub fn new(kind: i32) -> Self {
        Self {
            kind,
            creator: crate::value::OBJECT_INVALID,
            target: crate::value::OBJECT_INVALID,
            ..Self::default()
        }
    }
}

/// An event waiting for its time.
#[derive(Clone, Debug)]
pub struct Queued {
    /// The world's time it is due at, in seconds.
    pub at: f64,
    pub event: EventData,
    /// The script to run in place of the target's own (`DelayEvent`'s `scriptname`).
    pub script: Option<String>,
}

/// Where the scripts come from: a compiled script by its name (no extension).
pub trait Scripts {
    fn load(&mut self, name: &str) -> Option<Arc<Script>>;
}

/// What a dispatch did: each script run and how it ended, and what the scripts printed.
#[derive(Debug, Default)]
pub struct Dispatched {
    pub ran: Vec<(String, u32, i32, Result<(), Error>)>,
    pub log: Vec<String>,
}

/// Runs a script for `target` with `event` as its current event, through `functions` (whose
/// world it changes); nested runs (`HandleEvent`) come back through here.
pub fn run_event(
    functions: &mut Functions<'_>,
    script: &Arc<Script>,
    target: u32,
    event: EventData,
) -> Result<(), Error> {
    let previous = functions.event.replace(event);
    let mut machine = Machine::default();
    machine.caller = target;
    let result = machine.run(script, functions);
    functions.event = previous;
    result
}

/// Delivers every queued event due by the world's time, in the order they fall due (and queued),
/// each to its target's script or the one it names; events queued by those scripts and due are
/// delivered in the same call.
pub fn dispatch(world: &mut World, scripts: &mut dyn Scripts, data: Option<&dyn crate::game::Data>) -> Dispatched {
    let mut done = Dispatched::default();
    // Bounded, so a script that signals itself each time cannot hold the frame.
    for _ in 0..10_000 {
        let Some((target, queued)) = world.next_due_to() else {
            break;
        };
        let kind = queued.event.kind;
        // An event type its object has switched off (EnablevEvent) is not sent; who listens to the
        // target's events of the type (RegisterEventListener) is sent it too, after (the order
        // the engine sends them in is not read).
        let disabled = world.get(target).is_some_and(|o| o.disabled_events.contains(&kind));
        let mut runs: Vec<(u32, Option<String>)> = Vec::new();
        if !disabled {
            runs.push((target, queued.script.clone()));
        }
        runs.extend(world.listeners_of(target, kind).into_iter().map(|l| (l, None)));
        for (runner, named) in runs {
            let name = named
                .or_else(|| world.get(runner).map(|o| o.script.clone()))
                .unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            let Some(script) = scripts.load(&name) else {
                done.log.push(format!("no script {name} for event {kind} of {target}"));
                continue;
            };
            let mut functions = Functions::new(world);
            functions.scripts = Some(scripts);
            functions.data = data;
            let result = run_event(&mut functions, &script, runner, queued.event.clone());
            done.log.append(&mut functions.log);
            done.ran.push((name, runner, kind, result));
        }
    }
    done
}
