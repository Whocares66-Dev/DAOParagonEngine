//! Thin launcher binary wiring [`paragon_engine`] with the built-in mods.
//!
//! Because all engine subsystems live in the [`paragon_engine`] library crate, mods depend
//! directly on [`paragon_engine`] and access the real Bevy ECS resources, components, messages,
//! and system sets without circular dependencies or shadow proxy layers.

use bevy::prelude::AppExit;

fn main() -> AppExit {
    match paragon_engine::build_app(&[&turn_based::TurnBasedMod, &photo_cam::PhotoCamMod]) {
        Ok(mut app) => app.run(),
        Err(e) => {
            eprintln!("{e}");
            AppExit::error()
        }
    }
}
