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

/// A conversation asked for with its data, as `GameModeController::SetGameMode(4, force, data)` files one (0x006414A0):
/// under a mode that takes no request it waits on the stack, and the take hands it to the host, which enters the mode
/// with `World::enter_conversation`.
pub(crate) fn ask_conversation(w: &mut crate::world::World) {
    let owner = w.hero();
    w.ask_conversation(crate::gui::ConversationRequest {
        owner,
        other: crate::scripting::value::OBJECT_INVALID,
        tag: "talker".to_owned(),
        file: "talk".to_owned(),
        forced: false,
    });
}
