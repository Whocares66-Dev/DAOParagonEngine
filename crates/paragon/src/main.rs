//! Paragon: Dragon Age: Origins on Bevy (dev/FEASIBILITY.md).
//!
//! For now a level viewer: `paragon [level]` shows `env/<level>` from the
//! game's files with a free camera (WASD, QE, right mouse to look).
//! PARAGON_GAME names the install, else GOG's. PARAGON_SCREENSHOT=<file.png>
//! saves one frame once the level is up and quits, for a look without a window
//! watched (PARAGON_CAMERA="x,y,z,tx,ty,tz" places the camera, in Bevy's space;
//! PARAGON_SIZE="w,h" sizes the window, to match a picture of the game's).

mod audio;
mod camera;
mod conversation;
mod coords;
mod creature;
mod frame;
mod input;
mod log_json;
mod main_setup;
mod modes;
mod mods;
mod movement;
mod render;
mod save;
mod transforms;
mod ui;
mod vector;
mod world;
use paragon_convert as convert;
#[cfg(feature = "remote")]
mod remote;
mod scripting;
#[cfg(test)]
mod test_support;

use bevy::prelude::AppExit;
use bevy::window::CursorGrabMode;
use paragon_core::app::platform::CursorClip;

pub use main_setup::{Platform, create_main_window};
pub(crate) use main_setup::{listed_modes, set_device_window};

use main_setup::build_app;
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

fn main() -> AppExit {
    match build_app() {
        Ok(mut app) => app.run(),
        Err(e) => {
            eprintln!("{e}");
            AppExit::error()
        }
    }
}
