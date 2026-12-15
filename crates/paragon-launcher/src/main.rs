//! Entry point for the Dragon Age: Origins — Paragon Launcher binary.

// A release build for Windows is a windowed program: Windows opens a console window for a console program started from
// Explorer, and the game the launcher starts would keep it open. A dev build keeps its console.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use bevy::prelude::AppExit;

fn main() -> AppExit {
    paragon_assets::attach_parent_console();
    paragon_launcher::run()
}
