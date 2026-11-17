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

/// A host whose dialogue mode answers each conversation offered to its acceptance (`GameModeDialog::AcceptData`
/// 0x0068FDA0) by the conversation's file: refused where `refuse` lists it. Keeps the files offered, in order.
#[derive(Default)]
pub(crate) struct Conversations {
    pub(crate) offered: Vec<String>,
    pub(crate) refuse: Vec<&'static str>,
}

impl crate::game_modes::game_mode_controller::FrameHost for Conversations {
    fn accept_conversation(&mut self, _: &mut crate::world::World, request: crate::gui::ConversationRequest) -> bool {
        let accepted = !self.refuse.contains(&request.file.as_str());
        self.offered.push(request.file);
        accepted
    }
}

/// A conversation asked for with its data, as `GameModeController::SetGameMode(4, force, data)` files one (0x006414A0):
/// it waits on the queue, and the controller's next update offers it to the dialogue mode's acceptance.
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
