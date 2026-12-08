//! The remote control's status, answered while an area load holds the main thread too.

use crate::conversation::dialogue::open_conversation::{Dialogue, RepliesHeld};
use crate::remote::bad;
use crate::remote::talk::cutscene_status;
use crate::scripting::rules;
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
pub(super) fn status(In(_): In<Option<Value>>, world: &World) -> BrpResult {
    let shown = loading(world);
    Ok(status_of(world, shown))
}

/// Whether a load is under way as a player sees it (#570): the engine's load mode, then the load screen until it is
/// down (the area ready to draw and the movie's Outro ended), so a driver waiting on it goes on when a player could.
/// The mode alone ends while the screen is still drawn.
fn loading(world: &World) -> bool {
    crate::ui::loadscreen::load_mode(rules::rules(world))
        || world
            .get_resource::<crate::ui::loadscreen::LoadScreen>()
            .is_some_and(crate::ui::loadscreen::LoadScreen::shown)
}

/// What `paragon/status` answers; `loading` while an area load holds the main thread (#207, [`LoadGate`]) and after it,
/// while the load is still shown ([`loading`]).
fn status_of(world: &World, loading: bool) -> Value {
    let time = world.resource::<Time<Virtual>>();
    let (elapsed, paused) = (time.elapsed_secs_f64(), world.resource::<WorldClock>().paused());
    let area = world
        .resource::<crate::world::level::AreaToShow>()
        .0
        .as_ref()
        .map(|a| a.tag.clone());
    let talking = world.resource::<Dialogue>().is_playing();
    // sf-creatures: the scripts' game mode (GM_*: 2 GM_DEAD once the party is dead).
    let mode = world.resource::<GameModeController>().mode() as i32;
    // A conversation's participants, whose update stops (`Frozen`).
    let frozen: Vec<_> = world
        .resource::<Objects>()
        .iter()
        .filter_map(|(id, entity)| world.get::<Frozen>(entity).map(|_| id))
        .collect();
    let cutscene = cutscene_status(
        world.resource::<crate::conversation::cutscene::Cutscenes>(),
        world.get_resource::<RepliesHeld>().is_some_and(|held| held.0),
    );
    json!({ "seconds": elapsed, "paused": paused, "area": area, "conversation": talking, "gameMode": mode,
        "frozen": frozen, "cutscene": cutscene, "loading": loading, "interfaceHidden": interface_hidden(world) })
}

/// Whether the interface key has the main interface down (the tree's `interface_hidden`:
/// `DragonAgeGUISystem::HandleMessage` 0x00606720 flips +0x1F8 on `ToggleMainInterfaceMessage`), so a driver that wants
/// the frame alone (tools/paragon_mcp.py's paragon_compare, #84) knows whether to press it; None without the game's
/// interface.
#[cfg(feature = "gui")]
fn interface_hidden(world: &World) -> Option<bool> {
    world
        .get_resource::<crate::ui::gui::SharedTree>()
        .and_then(|tree| tree.0.lock().ok().map(|t| t.interface_hidden))
}

#[cfg(not(feature = "gui"))]
fn interface_hidden(_: &World) -> Option<bool> {
    None
}

/// The remote control answering while an area load holds the main thread (#207: a status took over 20 s, and a quit
/// sent then was lost). Bevy's server hands each request to the main world's mailbox, which is read once a frame; while
/// a load runs (a transition, a save loaded) a thread of the gate's reads it instead: `paragon/status` is answered with
/// the state as the load began and `loading` true, `paragon/quit` is answered and the app quits once the load returns,
/// and every other request is put back in the mailbox for the frame after the load, in the order it came.
pub struct LoadGate {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<(Vec<bevy::remote::BrpMessage>, bool)>>,
    sender: async_channel::Sender<bevy::remote::BrpMessage>,
}

impl LoadGate {
    /// Opens the gate, when the remote control runs.
    pub fn open(world: &World) -> Option<Self> {
        let receiver = (**world.get_resource::<bevy::remote::BrpReceiver>()?).clone();
        let sender = (**world.get_resource::<bevy::remote::BrpSender>()?).clone();
        let answer = status_of(world, true);
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::Builder::new()
            .name("remote during a load".into())
            .spawn(move || {
                let (mut held, mut quit) = (Vec::new(), false);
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
                        _ => held.push(message),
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

    /// Closes the gate: the requests held go back to the mailbox, and a quit asked meanwhile is made.
    pub fn close(mut self, world: &mut World) {
        self.stop.store(true, std::sync::atomic::Ordering::Release);
        let Some(Ok((held, quit))) = self.thread.take().map(std::thread::JoinHandle::join) else {
            return;
        };
        for message in held {
            if let Err(e) = self.sender.force_send(message) {
                let _ = e
                    .into_inner()
                    .sender
                    .force_send(Err(bad("the mailbox was closed during a load")));
            }
        }
        if quit {
            world.write_message(AppExit::Success);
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
        use crate::ui::loadscreen::LoadScreen;
        let mut world = bevy::prelude::World::new();
        crate::scripting::rules::rules_into(&mut world, paragon_core::world::World::default());
        assert!(!loading(&world), "no load screen");
        world.init_resource::<LoadScreen>();
        assert!(!loading(&world), "the screen down");
        world.resource_mut::<LoadScreen>().up = true;
        assert!(loading(&world), "the screen up");
        world.resource_mut::<LoadScreen>().outro = true;
        assert!(loading(&world), "its Outro playing");
        world.resource_mut::<LoadScreen>().up = false;
        assert!(!loading(&world), "the screen down");
    }

    /// The status says the main interface is up until the interface key takes it down, and down after (the constructor
    /// leaves +0x1F8 at 1, shown; 0x00606720 flips it on each press), for paragon_compare's picture without it (#84).
    #[cfg(feature = "gui")]
    #[test]
    fn the_status_says_whether_the_interface_key_has_the_interface_down() {
        use super::interface_hidden;
        let mut world = bevy::prelude::World::new();
        assert_eq!(interface_hidden(&world), None);
        let tree = crate::ui::gui::SharedTree::default();
        world.insert_resource(tree.clone());
        assert_eq!(interface_hidden(&world), Some(false));
        tree.0.lock().unwrap().toggle_main_interface();
        assert_eq!(interface_hidden(&world), Some(true));
        tree.0.lock().unwrap().toggle_main_interface();
        assert_eq!(interface_hidden(&world), Some(false));
    }
}
