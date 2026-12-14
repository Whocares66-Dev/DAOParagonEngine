//! The remote control's status, answered while an area load holds the main thread too.

use crate::conversation::cutscene::Cutscenes;
use crate::conversation::dialogue::open_conversation::{Dialogue, RepliesHeld};
use crate::remote::bad;
use crate::remote::talk::cutscene_status;
use crate::save::savegame::loading::{LoadOutcome, LoadRecord, LoadTracker};
use crate::ui::loadscreen::LoadScreen;
use crate::world::level::AreaToShow;
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::prelude::*;
use bevy::remote::BrpResult;
use paragon_core::conversation::dialog_participant::Frozen;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::world::state::{object_table::Objects, timer::WorldClock};
use serde_json::{Value, json};

/// The frame, the time, whether paused, the area, whether a conversation plays and the game mode.
#[expect(
    clippy::unnecessary_wraps,
    reason = "a remote method's handler, registered with Bevy's remote plugin, answers a BrpResult whether or not it can fail"
)]
pub(super) fn status(In(_): In<Option<Value>>, world: &World, fields: StatusFields) -> BrpResult {
    let loading = loading(
        paragon_core::world::World::from_ecs(world),
        fields.screen.as_deref(),
        fields.load.as_deref(),
    );
    Ok(fields.answer(loading))
}

/// Whether a load is under way as a player sees it (#570): a queued or active save load, the engine's load mode,
/// then the load screen until it is down (the area ready to draw and the movie's Outro ended), so a driver waiting
/// on it goes on when a player could. The mode alone ends while the screen is still drawn.
fn loading(world: &paragon_core::world::World, screen: Option<&LoadScreen>, tracker: Option<&LoadTracker>) -> bool {
    tracker.is_some_and(LoadTracker::is_pending)
        || crate::ui::loadscreen::load_mode(world)
        || screen.is_some_and(LoadScreen::shown)
}

pub(super) fn load_record_json(record: &LoadRecord) -> Value {
    match &record.outcome {
        LoadOutcome::Queued => json!({
            "requestId": record.request_id,
            "save": record.save,
            "area": record.area,
            "status": "queued",
        }),
        LoadOutcome::InProgress => json!({
            "requestId": record.request_id,
            "save": record.save,
            "area": record.area,
            "status": "in_progress",
        }),
        LoadOutcome::Loaded => json!({
            "requestId": record.request_id,
            "save": record.save,
            "area": record.area,
            "status": "loaded",
        }),
        LoadOutcome::Failed { error, code } => json!({
            "requestId": record.request_id,
            "save": record.save,
            "area": record.area,
            "status": "failed",
            "error": error,
            "errorCode": code,
        }),
        LoadOutcome::Interrupted => json!({
            "requestId": record.request_id,
            "save": record.save,
            "area": record.area,
            "status": "interrupted",
        }),
    }
}

#[derive(SystemParam)]
pub(super) struct StatusFields<'w, 's> {
    time: Res<'w, Time<Virtual>>,
    clock: Res<'w, WorldClock>,
    area: Res<'w, AreaToShow>,
    dialogue: Res<'w, Dialogue>,
    mode: Res<'w, GameModeController>,
    table: Res<'w, Objects>,
    frozen: Query<'w, 's, (), With<Frozen>>,
    cutscenes: Res<'w, Cutscenes>,
    replies: Option<Res<'w, RepliesHeld>>,
    screen: Option<Res<'w, LoadScreen>>,
    load: Option<Res<'w, LoadTracker>>,
    #[cfg(feature = "gui")]
    tree: Option<Res<'w, crate::ui::gui::SharedTree>>,
}

impl StatusFields<'_, '_> {
    fn answer(&self, loading: bool) -> Value {
        let area = self.area.0.as_ref().map(|area| &area.tag);
        let frozen: Vec<_> = self
            .table
            .iter()
            .filter_map(|(id, entity)| self.frozen.contains(entity).then_some(id))
            .collect();
        let cutscene = cutscene_status(&self.cutscenes, self.replies.as_ref().is_some_and(|held| held.0));
        #[cfg(feature = "gui")]
        let interface_hidden = interface_hidden(self.tree.as_deref());
        #[cfg(not(feature = "gui"))]
        let interface_hidden: Option<bool> = None;
        let load = self.load.as_deref().and_then(LoadTracker::latest).map(load_record_json);
        json!({
            "seconds": self.time.elapsed_secs_f64(), "paused": self.clock.paused(), "area": area,
            "mode": crate::remote::inspection::mode_name(self.mode.mode()),"conversation": self.dialogue.is_playing(), "gameMode": self.mode.mode() as i32,
            "frozen": frozen, "cutscene": cutscene, "loading": loading, "interfaceHidden": interface_hidden,
            "load": load
        })
    }
}

#[cfg(feature = "gui")]
fn interface_hidden(tree: Option<&crate::ui::gui::SharedTree>) -> Option<bool> {
    tree.and_then(|tree| tree.0.lock().ok().map(|t| t.interface_hidden))
}

/// Maximum non-status/quit remote requests buffered while a [`LoadGate`] is open.
/// Requests beyond this cap are rejected immediately with an explicit BRP error so memory stays bounded.
const MAX_HELD_REQUESTS: usize = 64;

/// Remote requests held during a load that did not fit into Bevy's bounded BRP mailbox when [`LoadGate::close`]
/// ran, drained back into the mailbox in FIFO order on subsequent frames without evicting earlier requests.
#[derive(Resource, Default)]
pub(super) struct DeferredRemoteMessages {
    queue: std::collections::VecDeque<bevy::remote::BrpMessage>,
}

fn replay_into_mailbox(
    sender: &async_channel::Sender<bevy::remote::BrpMessage>,
    queue: &mut std::collections::VecDeque<bevy::remote::BrpMessage>,
) {
    while let Some(message) = queue.pop_front() {
        match sender.try_send(message) {
            Ok(()) => {}
            Err(async_channel::TrySendError::Full(message)) => {
                queue.push_front(message);
                break;
            }
            Err(async_channel::TrySendError::Closed(message)) => {
                let _ = message
                    .sender
                    .force_send(Err(bad("the mailbox was closed during a load")));
                while let Some(rest) = queue.pop_front() {
                    let _ = rest.sender.force_send(Err(bad("the mailbox was closed during a load")));
                }
                break;
            }
        }
    }
}

pub(super) fn drain_deferred_messages(
    sender: Option<Res<bevy::remote::BrpSender>>,
    mut deferred: ResMut<DeferredRemoteMessages>,
) {
    if deferred.queue.is_empty() {
        return;
    }
    if let Some(sender) = sender {
        replay_into_mailbox(&sender, &mut deferred.queue);
    } else {
        while let Some(message) = deferred.queue.pop_front() {
            let _ = message
                .sender
                .force_send(Err(bad("the mailbox was closed during a load")));
        }
    }
}

/// The remote control answering while an area load holds the main thread (#207: a status took over 20 s, and a quit
/// sent then was lost). Bevy's server hands each request to the main world's mailbox, which is read once a frame; while
/// a load runs (a transition, a save loaded) a thread of the gate's reads it instead: `paragon/status` is answered with
/// the state as the load began and `loading` true, `paragon/quit` is answered and the app quits once the load returns,
/// and every other request is put back in the mailbox for the frame after the load, in the order it came.
pub struct LoadGate {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<(std::collections::VecDeque<bevy::remote::BrpMessage>, bool)>>,
    sender: async_channel::Sender<bevy::remote::BrpMessage>,
}

impl LoadGate {
    /// Opens the gate, when the remote control runs.
    pub fn open(world: &mut World) -> Option<Self> {
        let receiver = (**world.get_resource::<bevy::remote::BrpReceiver>()?).clone();
        let sender = (**world.get_resource::<bevy::remote::BrpSender>()?).clone();
        let answer = SystemState::<StatusFields>::new(world).get(world).ok()?.answer(true);
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::Builder::new()
            .name("remote during a load".into())
            .spawn(move || {
                let (mut held, mut quit) = (std::collections::VecDeque::new(), false);
                while !stopped.load(std::sync::atomic::Ordering::Acquire) {
                    let Ok(message) = receiver.try_recv() else {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                        continue;
                    };
                    match message.method.as_str() {
                        "paragon/status" => {
                            let _ = message.sender.force_send(Ok(answer.clone()));
                        }
                        "paragon/quit" => {
                            quit = true;
                            let _ = message
                                .sender
                                .force_send(Ok(json!({ "quitting": true, "loading": true })));
                        }
                        _ => {
                            if held.len() >= MAX_HELD_REQUESTS {
                                let _ = message
                                    .sender
                                    .force_send(Err(bad("remote queue full during load; retry once loading finishes")));
                            } else {
                                held.push_back(message);
                            }
                        }
                    }
                }
                (held, quit)
            })
            .ok()?;
        Some(Self {
            stop,
            thread: Some(thread),
            sender,
        })
    }

    /// Closes the gate: the requests held go back to the mailbox without evicting earlier entries (any overflow
    /// waits in [`DeferredRemoteMessages`] to drain on subsequent frames), and a quit asked meanwhile is made.
    pub fn close(mut self, world: &mut World) {
        self.stop.store(true, std::sync::atomic::Ordering::Release);
        let Some(Ok((mut held, quit))) = self.thread.take().map(std::thread::JoinHandle::join) else {
            return;
        };
        if !held.is_empty() {
            let mut deferred = world.get_resource_or_init::<DeferredRemoteMessages>();
            deferred.queue.append(&mut held);
            replay_into_mailbox(&self.sender, &mut deferred.queue);
        }
        if quit {
            world.insert_resource(super::game_control::QuitRequested);
        }
    }
}

#[cfg(test)]
mod tests {

    /// The status says a load is under way while the load screen is up, its Outro included, until the screen is down,
    /// though the load mode is over (#570).
    #[test]
    fn the_status_is_loading_until_the_load_screen_is_down() {
        use super::loading;
        use crate::save::savegame::loading::{LoadOutcome, LoadTracker};
        use crate::ui::loadscreen::LoadScreen;
        let mut world = bevy::prelude::World::new();
        paragon_core::world::World::install(&mut world);
        let is_loading = |world: &bevy::prelude::World| {
            loading(
                paragon_core::world::World::from_ecs(world),
                world.get_resource::<LoadScreen>(),
                world.get_resource::<LoadTracker>(),
            )
        };
        assert!(!is_loading(&world), "no load screen");
        world.init_resource::<LoadScreen>();
        assert!(!is_loading(&world), "the screen down");
        world.resource_mut::<LoadScreen>().up = true;
        assert!(is_loading(&world), "the screen up");
        world.resource_mut::<LoadScreen>().outro = true;
        assert!(is_loading(&world), "its Outro playing");
        world.resource_mut::<LoadScreen>().up = false;
        assert!(!is_loading(&world), "the screen down");

        // Even before GameMode::Loading is entered, a queued LoadTracker request reports loading=true.
        world.init_resource::<LoadTracker>();
        let id = world
            .resource_mut::<LoadTracker>()
            .queue("Hero/Slot_1".into(), "lot100ar_lothering".into());
        assert!(is_loading(&world), "queued remote load");
        world
            .resource_mut::<LoadTracker>()
            .finish(Some(id), LoadOutcome::Loaded);
        assert!(!is_loading(&world), "completed remote load");
    }

    /// The status says the main interface is up until the interface key takes it down, and down after (the constructor
    /// leaves +0x1F8 at 1, shown; 0x00606720 flips it on each press), for paragon_compare's picture without it (#84).
    #[cfg(feature = "gui")]
    #[test]
    fn the_status_says_whether_the_interface_key_has_the_interface_down() {
        use super::interface_hidden;
        assert_eq!(interface_hidden(None), None);
        let tree = crate::ui::gui::SharedTree::default();
        assert_eq!(interface_hidden(Some(&tree)), Some(false));
        tree.0.lock().unwrap().toggle_main_interface();
        assert_eq!(interface_hidden(Some(&tree)), Some(true));
        tree.0.lock().unwrap().toggle_main_interface();
        assert_eq!(interface_hidden(Some(&tree)), Some(false));
    }

    #[test]
    fn load_gate_bounds_held_requests_and_replays_without_silent_eviction() {
        use super::{
            DeferredRemoteMessages, LoadGate, MAX_HELD_REQUESTS, drain_deferred_messages, replay_into_mailbox,
        };
        use bevy::prelude::*;
        use bevy::remote::{BrpMessage, BrpReceiver, BrpSender, RemotePlugin};
        use std::collections::VecDeque;

        // 1. Direct replay test over a tiny 4-slot mailbox: never evicts, preserves FIFO, and fails cleanly on close.
        let (tx, rx) = async_channel::bounded::<BrpMessage>(4);
        let mut queue = VecDeque::new();
        let mut reply_rxs = Vec::new();
        for i in 0..10usize {
            let (reply_tx, reply_rx) = async_channel::bounded(1);
            queue.push_back(BrpMessage {
                method: format!("paragon/m{i}"),
                params: None,
                sender: reply_tx,
            });
            reply_rxs.push(reply_rx);
        }
        replay_into_mailbox(&tx, &mut queue);
        assert_eq!(queue.len(), 6);
        for i in 0..4 {
            assert_eq!(rx.try_recv().unwrap().method, format!("paragon/m{i}"));
        }
        replay_into_mailbox(&tx, &mut queue);
        assert_eq!(queue.len(), 2);
        for i in 4..8 {
            assert_eq!(rx.try_recv().unwrap().method, format!("paragon/m{i}"));
        }
        drop(rx);
        replay_into_mailbox(&tx, &mut queue);
        assert!(queue.is_empty());
        for reply_rx in &reply_rxs[8..] {
            let err = reply_rx
                .try_recv()
                .expect("closed mailbox must fail remaining queued messages")
                .expect_err("expected BRP error");
            assert!(err.message.contains("closed"));
        }

        // 2. Full LoadGate test: overflow above MAX_HELD_REQUESTS fails immediately; held messages replay in FIFO
        // order across Bevy's 16-slot mailbox without evicting any request.
        let mut app = App::new();
        app.add_plugins(RemotePlugin::default());
        app.world_mut().run_schedule(PreStartup);
        let world = app.world_mut();
        paragon_core::world::World::install(world);
        world.init_resource::<Time<Virtual>>();
        world.insert_resource(crate::world::level::AreaToShow(None));
        world.init_resource::<crate::conversation::dialogue::open_conversation::Dialogue>();
        world.init_resource::<crate::conversation::cutscene::Cutscenes>();
        world.init_resource::<DeferredRemoteMessages>();

        let sender = (**world.resource::<BrpSender>()).clone();
        let receiver = (**world.resource::<BrpReceiver>()).clone();
        let gate = LoadGate::open(world).expect("LoadGate opens");

        let total = MAX_HELD_REQUESTS + 3;
        let mut replies = Vec::with_capacity(total);
        for i in 0..total {
            let (reply_tx, reply_rx) = async_channel::bounded(1);
            sender
                .send_blocking(BrpMessage {
                    method: format!("paragon/held_{i}"),
                    params: None,
                    sender: reply_tx,
                })
                .expect("send into mailbox");
            replies.push(reply_rx);
        }

        // Overflow requests must be rejected explicitly by the open gate before close.
        for (idx, reply_rx) in replies.iter().enumerate().skip(MAX_HELD_REQUESTS) {
            let err = reply_rx
                .recv_blocking()
                .unwrap_or_else(|e| panic!("overflow request {idx} had no reply: {e}"))
                .expect_err("overflow request must return an explicit BRP error");
            assert!(err.message.contains("full"), "unexpected error: {}", err.message);
        }

        gate.close(world);

        // Drain the mailbox and DeferredRemoteMessages across frames; all MAX_HELD_REQUESTS must arrive in order.
        let mut received = Vec::with_capacity(MAX_HELD_REQUESTS);
        let mut drain = Schedule::new(First);
        drain.add_systems(drain_deferred_messages);
        for _ in 0..16 {
            while let Ok(msg) = receiver.try_recv() {
                received.push(msg.method);
            }
            if world.resource::<DeferredRemoteMessages>().queue.is_empty() {
                break;
            }
            drain.run(world);
        }
        while let Ok(msg) = receiver.try_recv() {
            received.push(msg.method);
        }
        let expected: Vec<String> = (0..MAX_HELD_REQUESTS).map(|i| format!("paragon/held_{i}")).collect();
        assert_eq!(received, expected);
    }
}
