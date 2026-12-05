//! The tutorial boxes (#162): what popuplayer.gfx reads of the engine's tutorial control, and its Consume.
//!
//! The rules are paragon-core's (`tutorials.rs`, `world.interface.tutorials`): a tutorial plot's flag adds its pages
//! (SetPlotFlag's tail, AddTutorial), ConsumeTutorial takes the head or all, and the control's enabled and paused flags
//! follow the game mode (DAOLib PLOTS.md:22). The movie's PopupLayer (lib-agent-2's FFDec listing) observes the token
//! `Tutorials.TutorialList` and `Tutorials.Enabled`; while the list has entries and Enabled is not 0 it shows the head's
//! `Tutorials.TutorialList.0.Title`, `.Text` and `.CodexResRef`, and its Next / Close send `Tutorials.ConsumeTutorial` with
//! 0 (the head) or 1 (all). The token observers are served by value each frame, so the list's own value changes with the
//! list (its length and head), which wakes the movie as the engine's change notice does.

use crate::conversation::dialogue::talks::Talks;
use crate::scripting::rules;
use crate::ui::gui::SharedTree;
use bevy::prelude::*;

use paragon_core::gui::panels::tutorials::{Entry, View};

/// The tree's copy of the world's tutorial control, each frame.
pub fn refresh(state: rules::State, tree: Res<SharedTree>, talks: Res<Talks>) {
    let control = &state.interface.tutorials;
    let text = |id: u32| {
        if id == u32::MAX {
            String::new()
        } else {
            talks.string(id).unwrap_or_default()
        }
    };
    let view = View {
        enabled: control.enabled,
        entries: control
            .entries
            .iter()
            .map(|t| Entry {
                title: text(t.title),
                text: text(t.text),
                codex: t.codex.clone(),
            })
            .collect(),
        training_step: control.training_step(),
    };
    let mut t = tree.0.lock().unwrap();
    if t.tutorials != view {
        t.tutorials = view;
    }
}

/// `Tutorials.ConsumeTutorial <0 | 1>`: the head or the whole list, as the engine's handler (0x00693630); the tree's copy
/// follows on the next refresh.
pub fn consume(world: &mut paragon_core::world::World, mode: i32) {
    consume_what(world, paragon_core::gui::tutorials::Consume::of(mode));
}

/// `ConsumeTutorial` in the game mode of now (core's `World::consume_tutorial`, its unpause included).
pub fn consume_what(world: &mut paragon_core::world::World, what: paragon_core::gui::tutorials::Consume) {
    world.consume_tutorial(what);
}
