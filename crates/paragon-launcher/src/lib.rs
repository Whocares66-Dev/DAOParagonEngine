//! Dragon Age: Origins — Paragon Launcher.
//!
//! Lightweight standalone `eframe`/`egui` desktop launcher inspired by vanilla `DAOriginsLauncher.exe`,
//! managing real `DragonAge.ini` and `paragon.ini` configuration files and launching the sibling `paragon` binary.

pub mod config;
pub mod folder_picker;
pub mod i18n;
pub mod ini;
pub mod install;
pub mod ui;

use std::process::ExitCode;

/// Launches the windowed Dragon Age: Origins — Paragon Launcher UI, then hands off to `paragon` if Play was clicked.
pub fn run() -> ExitCode {
    match ui::run_ui() {
        Ok(Some(plan)) => {
            if let Err(err) = install::exec_paragon(&plan) {
                eprintln!("{err}");
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        Ok(None) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}
