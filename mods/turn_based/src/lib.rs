//! Built-in Bevy-native tactical turn-based combat mod for Paragon.
//!
//! Ported from `DAOTurnBased` to work natively with Paragon's Bevy ECS and [`paragon_plugin`] SDK.

pub mod core;
pub mod plugin;

use paragon_plugin::prelude::*;

/// The built-in Turn-Based Combat mod entry point registered via [`AppModExt`].
#[derive(Clone, Copy, Debug, Default)]
pub struct TurnBasedMod;

impl ParagonMod for TurnBasedMod {
    fn metadata(&self) -> ModMetadata {
        ModMetadata {
            id: "turn_based".to_owned(),
            name: "Turn-Based Combat".to_owned(),
            version: "1.0.0".to_owned(),
            author: "Paragon".to_owned(),
            description:
                "Tactical turn-based combat mode with initiative, time budgets, 3D path preview, and stat sheet."
                    .to_owned(),
            dependencies: Vec::new(),
        }
    }

    fn register(&self, app: &mut App) {
        app.add_plugins(plugin::TurnBasedPlugin);
    }
}
