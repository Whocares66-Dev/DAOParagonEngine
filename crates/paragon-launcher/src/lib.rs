//! Dragon Age: Origins — Paragon Launcher.
//!
//! Self-contained Bevy 0.20 desktop launcher inspired by vanilla `DAOriginsLauncher.exe`,
//! managing real `options.ini` and `paragon.ini` configuration files and launching the sibling `paragon` binary.

pub mod config;
pub mod folder_picker;
pub mod ini;
pub mod install;
pub mod ui;

use bevy::prelude::*;
use bevy::window::WindowPlugin;

/// Launches the windowed Dragon Age: Origins — Paragon Launcher UI, then hands off to `paragon` if Play was clicked.
pub fn run() -> AppExit {
    let pending = ui::PendingLaunch::default();
    let exit = App::new()
        .insert_resource(pending.clone())
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(ui::launcher_window()),
            ..default()
        }))
        .add_plugins(ui::LauncherUiPlugin)
        .run();
    if let Some(plan) = pending.take()
        && let Err(err) = install::exec_paragon(&plan)
    {
        eprintln!("{err}");
        return AppExit::error();
    }
    exit
}
