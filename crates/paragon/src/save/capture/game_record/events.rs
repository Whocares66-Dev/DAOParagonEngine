//! The pending event queue and the stored times and script fields it can keep.

use paragon_assets::save::{Save, SavedEvent, SavedScriptEvent};
use paragon_core::world::World;
use paragon_core::world::state::timer::DAY_MS;

/// The events waiting in the world's queue as the save keeps them: [`World::write_event_queue`]
/// (`AIMaster::WriteEventQueue` 0x0064A9D0) put in the save's records, a script event's seven lists whole
/// (`CScriptEvent::WriteToSave` 0x0069BF70, `CDataArrays::WriteToSave` 0x00A5AA60): its vectors its locations'
/// positions.
pub(crate) fn events_of(world: &World) -> Vec<SavedEvent> {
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
                    data: paragon_data::saved_effects::saved_arrays(&e.data),
                }
            }),
        })
        .collect()
}

pub(super) fn keep_events(save: &mut Save, base: &Save) {
    // An event due at the same moment, to the millisecond or so of the clocks' rounding, keeps the file's day and time.
    // An event already due when the file was saved keeps its own moment (`World::load`, 0x0064AAD0), and one the file
    // has that is still overdue keeps the file's moment.
    let to_ms = |day, time| i64::from(day) * DAY_MS + i64::from(time);
    let (was, now) = (
        to_ms(base.world_timer.0, base.world_timer.1),
        to_ms(save.world_timer.0, save.world_timer.1),
    );
    // The script's own target is the entry's where the file had none, and the caller the script's creator
    // (`World::load`): an event that is the file's still is written as the file has it, with its none and its caller.
    for e in &mut save.events {
        let m_e = to_ms(e.day, e.time);
        let due = |b: &SavedEvent| {
            let m_b = to_ms(b.day, b.time);
            (m_b - m_e).abs() <= 5 || (m_b <= was && m_e <= now + 5 && m_e >= m_b)
        };
        if let Some(b) = base
            .events
            .iter()
            .find(|b| (b.id, b.target) == (e.id, e.target) && same_event_script(b, e) && due(b))
        {
            e.clone_from(b);
        }
    }
}

fn same_event_script(a: &SavedEvent, b: &SavedEvent) -> bool {
    let target = |event: &SavedEvent, script: &SavedScriptEvent| {
        if script.target == u32::MAX {
            event.target
        } else {
            script.target
        }
    };
    match (&a.script, &b.script) {
        (Some(x), Some(y)) => {
            x.kind == y.kind
                && x.creator == y.creator
                && target(a, x) == target(b, y)
                && x.script == y.script
                && x.data == y.data
        }
        (None, None) => true,
        _ => false,
    }
}
