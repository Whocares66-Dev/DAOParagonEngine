//! The pending event queue, including each node’s exact deadline and script arguments.

use paragon_core::world::World;
use paragon_formats::save::events::ScriptEventData;
use paragon_formats::save::{SavedEvent, SavedScriptEvent};

/// The events waiting in the world's queue as the save keeps them: [`World::write_event_queue`]
/// (`AIMaster::WriteEventQueue` 0x0064A9D0) put in the save's records, a script event's seven lists whole
/// (`CScriptEvent::WriteToSave` 0x0069BF70, `CDataArrays::WriteToSave` 0x00A5AA60): its vectors its locations'
/// positions.
pub fn events_of(world: &World) -> Vec<SavedEvent> {
    world
        .write_event_queue()
        .into_iter()
        .map(|w| SavedEvent {
            kind: if w.script_template { "ESCR" } else { "EBAS" }.into(),
            day: w.day,
            time: w.time,
            caller: w.caller,
            target: w.target,
            id: w.id,
            script: w.data.map(|q| {
                let e = &q.event;
                SavedScriptEvent {
                    kind: e.kind,
                    creator: e.creator,
                    target: e.target,
                    script: q.script.as_deref().unwrap_or_default().to_owned(),
                    data: ScriptEventData {
                        arrays: crate::saved_effects::saved_arrays(&e.data),
                        resources: e.resources.clone(),
                    },
                }
            }),
        })
        .collect()
}
