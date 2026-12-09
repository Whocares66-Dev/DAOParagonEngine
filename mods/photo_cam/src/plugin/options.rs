//! Declarative keybindings and modal keymap registration for Photo Cam.

use paragon_plugin::prelude::*;

pub const MOD_ID: &str = "photo_cam";
pub const KEYMAP_PHOTO_CAM: &str = "photo_cam";

pub const ACTION_TOGGLE: &str = "PhotoCamToggle";
pub const ACTION_LOCK: &str = "PhotoCamLock";
pub const ACTION_EXIT: &str = "PhotoCamExit";
pub const ACTION_FORWARD: &str = "PhotoCamForward";
pub const ACTION_BACK: &str = "PhotoCamBack";
pub const ACTION_LEFT: &str = "PhotoCamLeft";
pub const ACTION_RIGHT: &str = "PhotoCamRight";
pub const ACTION_UP: &str = "PhotoCamUp";
pub const ACTION_DOWN: &str = "PhotoCamDown";

/// Registers Photo Cam's Controls → Key Bindings section and modal flight keymap into `ModOptionsRegistry`.
pub(super) fn register_options(mut registry: ResMut<ModOptionsRegistry>, mut registered: Local<bool>) {
    if *registered {
        return;
    }
    *registered = true;
    registry.register_section(ModOptionSection {
        mod_id: MOD_ID.to_owned(),
        title: "Photo Cam".to_owned(),
        tab: ModOptionsTab::Game,
        column: None,
        entries: vec![
            ModOptionEntry::keybind(
                ACTION_TOGGLE,
                "Photo Cam",
                "Toggle free-fly Photo Cam on or off.",
                KeyChord::key(KeyCode::F8),
            ),
            ModOptionEntry::keybind(
                ACTION_LOCK,
                "Lock camera",
                "Lock or unlock camera movement while in Photo Cam.",
                KeyChord::key(KeyCode::F7),
            ),
            ModOptionEntry::keybind_in_keymap(
                ACTION_EXIT,
                "Exit Photo Cam",
                "Leave Photo Cam without opening the pause menu.",
                KeyChord::key(KeyCode::Escape),
                KEYMAP_PHOTO_CAM,
            ),
            ModOptionEntry::keybind_in_keymap(
                ACTION_FORWARD,
                "Fly forward",
                "Move the Photo Cam forward.",
                KeyChord::key(KeyCode::KeyW),
                KEYMAP_PHOTO_CAM,
            ),
            ModOptionEntry::keybind_in_keymap(
                ACTION_BACK,
                "Fly backward",
                "Move the Photo Cam backward.",
                KeyChord::key(KeyCode::KeyS),
                KEYMAP_PHOTO_CAM,
            ),
            ModOptionEntry::keybind_in_keymap(
                ACTION_LEFT,
                "Fly left",
                "Strafe the Photo Cam left.",
                KeyChord::key(KeyCode::KeyA),
                KEYMAP_PHOTO_CAM,
            ),
            ModOptionEntry::keybind_in_keymap(
                ACTION_RIGHT,
                "Fly right",
                "Strafe the Photo Cam right.",
                KeyChord::key(KeyCode::KeyD),
                KEYMAP_PHOTO_CAM,
            ),
            ModOptionEntry::keybind_in_keymap(
                ACTION_UP,
                "Fly up",
                "Move the Photo Cam straight up.",
                KeyChord::key(KeyCode::KeyQ),
                KEYMAP_PHOTO_CAM,
            ),
            ModOptionEntry::keybind_in_keymap(
                ACTION_DOWN,
                "Fly down",
                "Move the Photo Cam straight down.",
                KeyChord::key(KeyCode::KeyE),
                KEYMAP_PHOTO_CAM,
            ),
        ],
    });
}
