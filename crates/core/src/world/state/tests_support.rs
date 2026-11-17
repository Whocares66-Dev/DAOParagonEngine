//! Fixtures the world's tests share.

use crate::scripting::events::Queued;
use crate::world::World;

pub(crate) fn event(kind: i32, at: f64) -> Queued {
    Queued {
        at,
        event: crate::scripting::events::EventData::new(kind),
        script: None,
    }
}

/// The kinds of the events waiting, front first.
pub(crate) fn kinds(w: &World) -> Vec<i32> {
    w.pending_events().iter().map(|(_, q)| q.event.kind).collect()
}

/// The due time of the waiting event of `kind`.
pub(crate) fn due(w: &World, kind: i32) -> f64 {
    w.pending_events()
        .iter()
        .find(|(_, q)| q.event.kind == kind)
        .map(|(_, q)| q.at)
        .unwrap()
}
