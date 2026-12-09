//! Per-save mod co-save capture and restore.
//!
//! Each saved game gets an optional `<save_path>.mods.dat` sidecar encoded by [`ModCoSave`].
//! On capture, Paragon flips [`ModSaveLifecycle::capturing`] and runs the `OnSaveCapture` stage;
//! on load, Paragon decodes any sidecar into [`ModCoSave`] and fires `OnSaveRestore` + [`GameLoaded`].

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use paragon_core::modding::ModCoreEvents;
use paragon_plugin::hooks::ModSaveLifecycle;
use paragon_plugin::options::ModCoSave;

/// Returns the deterministic sidecar path for a saved game file or directory.
pub(crate) fn sidecar_path(save_path: &Path) -> PathBuf {
    let mut os = save_path.as_os_str().to_owned();
    os.push(".mods.dat");
    PathBuf::from(os)
}

/// Writes the current [`ModCoSave`] sidecar beside `save_path` (or removes any stale sidecar if
/// no mod wrote data).
pub(crate) fn write_cosave(world: &World, save_path: &Path) {
    let encoded = world
        .get_resource::<ModCoSave>()
        .filter(|c| !c.entries().is_empty())
        .map(ModCoSave::encode);
    let sidecar = sidecar_path(save_path);
    if let Some(text) = encoded {
        if let Err(err) = std::fs::write(&sidecar, text) {
            warn!("mod cosave write failed ({}): {err}", sidecar.display());
        } else {
            info!("mod cosave written: {}", sidecar.display());
        }
    } else if sidecar.exists() {
        let _ = std::fs::remove_file(&sidecar);
    }
}

/// Clears the one-frame capture/restore flags after the save stage systems have run.
pub(super) fn finish_save_capture(mut life: ResMut<ModSaveLifecycle>) {
    life.capturing = false;
}

pub(super) fn finish_save_restore(mut life: ResMut<ModSaveLifecycle>) {
    life.restoring = false;
}

/// Loads any `<save_path>.mods.dat` sidecar into [`ModCoSave`] and marks a restore pending so
/// [`paragon_plugin::ModStage::OnSaveRestore`] systems and [`paragon_plugin::hooks::GameLoaded`] run
/// on the very next frame.
pub(crate) fn load_cosave(world: &mut World, save_path: Option<&Path>) {
    let restored = save_path
        .map(sidecar_path)
        .filter(|p| p.is_file())
        .and_then(|p| std::fs::read_to_string(&p).ok())
        .and_then(|txt| ModCoSave::decode(&txt));

    if let Some(mut cosave) = world.get_resource_mut::<ModCoSave>() {
        if let Some(loaded) = restored {
            *cosave = loaded;
        } else {
            cosave.clear();
        }
    }
    if let Some(mut life) = world.get_resource_mut::<ModSaveLifecycle>() {
        life.restoring = true;
    }
    if let Some(mut events) = world.get_resource_mut::<ModCoreEvents>() {
        events.mark_game_loaded();
    }
}
