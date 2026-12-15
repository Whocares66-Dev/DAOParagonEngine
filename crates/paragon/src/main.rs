//! Thin launcher binary running [`paragon_engine`].

// A release build for Windows is a windowed program, as the original is: Windows opens a console window for a console
// program started from Explorer or from the launcher. A dev build keeps its console.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use bevy::prelude::AppExit;

fn main() -> AppExit {
    paragon_engine::paragon_assets::attach_parent_console();
    match paragon_engine::build_app(&[]) {
        Ok(mut app) => app.run(),
        Err(e) => {
            eprintln!("{e}");
            AppExit::error()
        }
    }
}
