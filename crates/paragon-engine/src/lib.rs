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
mod trace_spans;
pub mod transforms;
pub mod ui;
pub mod vector;
pub mod world;

use paragon_convert as convert;

pub use bevy;
pub use main_setup::{Platform, build_app, create_main_window};
#[cfg(feature = "gui")]
pub(crate) use main_setup::{listed_modes, set_device_window};
pub use paragon_assets;
pub use paragon_core;
pub use paragon_plugin;

use bevy::window::CursorGrabMode;
use paragon_core::app::platform::CursorClip;
use std::path::{Path, PathBuf};

const GOG_INSTALL: &str = r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins";

pub(crate) fn default_game_install() -> PathBuf {
    #[cfg(not(windows))]
    if let Some(home) = std::env::var_os("HOME") {
        let mac_default = PathBuf::from(home).join("Games").join("Dragon Age Origins");
        if mac_default.exists() {
            return mac_default;
        }
    }
    PathBuf::from(GOG_INSTALL)
}

/// Resolves the Dragon Age: Origins install directory with precedence:
/// 1. `PARAGON_GAME` environment variable override (when non-empty)
/// 2. `[Launcher] GameDir` in `paragon.ini` (alongside `options.ini`, respecting `PARAGON_OPTIONS`)
/// 3. Existing platform default / `GOG_INSTALL` fallback
pub fn resolve_game_dir(env_game: Option<&Path>, options_file: Option<&Path>) -> PathBuf {
    resolve_game_dir_with_fallback(env_game, options_file, default_game_install)
}

fn resolve_game_dir_with_fallback(
    env_game: Option<&Path>,
    options_file: Option<&Path>,
    fallback: impl FnOnce() -> PathBuf,
) -> PathBuf {
    env_game
        .filter(|path| !path.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .or_else(|| mods::native_options::read_launcher_game_dir(options_file))
        .unwrap_or_else(fallback)
}

/// Bevy's grab mode for the platform's clip.
fn grab_mode(clip: CursorClip) -> CursorGrabMode {
    match clip {
        CursorClip::Confined => CursorGrabMode::Confined,
        CursorClip::None => CursorGrabMode::None,
    }
}

#[cfg(test)]
mod game_dir_tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            static SEQ: AtomicU64 = AtomicU64::new(0);
            let seq = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("paragon-gamedir-test-{label}-{}-{seq}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("create temp dir");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn game_dir_precedence_prefers_env_then_launcher_ini_then_gog_fallback() {
        let dir = TempDir::new("precedence");
        let options_file = dir.0.join("options.ini");
        let paragon_ini = dir.0.join("paragon.ini");
        let gog_fallback = || PathBuf::from(GOG_INSTALL);

        // Neither PARAGON_GAME nor paragon.ini -> falls back to GOG_INSTALL.
        assert_eq!(
            resolve_game_dir_with_fallback(None, Some(&options_file), gog_fallback),
            PathBuf::from(GOG_INSTALL)
        );
        assert_eq!(resolve_game_dir(None, Some(&options_file)), default_game_install());

        // paragon.ini [Launcher] GameDir -> beats GOG_INSTALL fallback.
        std::fs::write(&paragon_ini, "[Launcher]\nGameDir = /custom/dao/install\n").unwrap();
        assert_eq!(
            resolve_game_dir_with_fallback(None, Some(&options_file), gog_fallback),
            PathBuf::from("/custom/dao/install")
        );
        assert_eq!(
            resolve_game_dir_with_fallback(Some(Path::new("")), Some(&options_file), gog_fallback),
            PathBuf::from("/custom/dao/install")
        );

        // PARAGON_GAME -> beats [Launcher] GameDir and fallback.
        assert_eq!(
            resolve_game_dir_with_fallback(Some(Path::new("/env/override/dao")), Some(&options_file), gog_fallback),
            PathBuf::from("/env/override/dao")
        );
    }
}
