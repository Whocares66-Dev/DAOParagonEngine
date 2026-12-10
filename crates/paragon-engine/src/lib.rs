//! Paragon Engine: Dragon Age: Origins on Bevy.
//!
//! Exposes every functional engine subsystem (world, camera, movement/physics, input, audio,
//! conversation, creature animation/appearance, rendering, screenshots, save/load, scripting,
//! and Scaleform GUI) directly as native Bevy ECS resources, components, messages, and system sets
//! so mods can read and compose with the live engine without shadow wrapper layers.

pub mod audio;
pub mod camera;
pub mod conversation;
pub mod coords;
pub mod creature;
pub mod frame;
pub mod input;
mod log_json;
mod main_setup;
pub mod modes;
pub mod mods;
pub mod movement;
#[cfg(feature = "remote")]
pub mod remote;
pub mod render;
pub mod save;
pub mod scripting;
pub mod settings;
#[cfg(test)]
mod test_support;
pub mod transforms;
pub mod ui;
pub mod vector;
pub mod world;

use paragon_convert as convert;

pub use bevy;
pub use main_setup::{Platform, build_app, create_main_window};
pub(crate) use main_setup::{listed_modes, set_device_window};
pub use paragon_assets;
pub use paragon_core;
pub use paragon_plugin;

use bevy::window::CursorGrabMode;
use paragon_core::app::platform::CursorClip;
use std::path::PathBuf;

const GOG_INSTALL: &str = r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins";

pub(crate) fn default_game_install() -> PathBuf {
    #[cfg(not(windows))]
    if let Some(home) = std::env::var_os("HOME") {
        let mac_default = PathBuf::from(home).join("game").join("dao");
        if mac_default.exists() {
            return mac_default;
        }
    }
    PathBuf::from(GOG_INSTALL)
}

/// Bevy's grab mode for the platform's clip.
fn grab_mode(clip: CursorClip) -> CursorGrabMode {
    match clip {
        CursorClip::Confined => CursorGrabMode::Confined,
        CursorClip::None => CursorGrabMode::None,
    }
}
