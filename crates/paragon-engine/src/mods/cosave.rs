//! Per-save mod co-save capture and restore.
//!
//! Each saved game gets an optional `<save_path>.cosave.json` sidecar encoded by [`ModCoSave`].
//! On capture, Paragon flips [`ModSaveLifecycle::capturing`] and runs the `OnSaveCapture` stage;
//! on load, Paragon decodes any sidecar into [`ModCoSave`] and fires `OnSaveRestore` + [`GameLoaded`].

use std::path::{Path, PathBuf};

use bevy::ecs::schedule::{FixedBitSet, Schedules, SystemExecutor, SystemSchedule};
use bevy::prelude::*;
use paragon_core::modding::ModCoreEvents;
use paragon_plugin::ModStage;
use paragon_plugin::hooks::ModSaveLifecycle;
use paragon_plugin::options::ModCoSave;

/// Returns the deterministic JSON sidecar path (`<save_path>.cosave.json`) for a saved game file or directory.
pub(crate) fn sidecar_path(save_path: &Path) -> PathBuf {
    let mut os = save_path.as_os_str().to_owned();
    os.push(".cosave.json");
    PathBuf::from(os)
}

/// Encodes the current [`ModCoSave`] payload as JSON bytes when at least one mod wrote data.
pub(crate) fn encode_cosave(world: &World) -> Option<String> {
    world
        .get_resource::<ModCoSave>()
        .filter(|c| !c.entries().is_empty())
        .map(ModCoSave::encode)
}

/// Begins a save capture cycle by clearing stale mod entries and raising [`ModSaveLifecycle::capturing`].
#[cfg(any(feature = "remote", test))]
pub(crate) fn begin_save_capture(world: &mut World) {
    if let Some(mut cosave) = world.get_resource_mut::<ModCoSave>() {
        cosave.clear();
    }
    if let Some(mut life) = world.get_resource_mut::<ModSaveLifecycle>() {
        life.capturing = true;
    }
}

/// Minimal executor that runs only the system indices belonging to [`ModStage::OnSaveCapture`] in topological order
/// without ticking any other system in `Update`.
struct CaptureOnlyExecutor {
    indices: Vec<usize>,
}

impl SystemExecutor for CaptureOnlyExecutor {
    fn init(&mut self, _schedule: &SystemSchedule) {}

    fn run(
        &mut self,
        schedule: &mut SystemSchedule,
        world: &mut World,
        _skip_systems: Option<&FixedBitSet>,
        error_handler: fn(bevy::ecs::error::BevyError, bevy::ecs::error::ErrorContext),
    ) {
        // SAFETY: We only run existing systems in-place and apply their deferred buffers; we never replace or
        // reorder entries in the returned Vec.
        let systems = unsafe { schedule.systems_mut() };
        for &idx in &self.indices {
            let Some(entry) = systems.get_mut(idx) else {
                continue;
            };
            if let Err(bevy::ecs::system::RunSystemError::Failed(err)) = entry.run((), world) {
                error_handler(
                    err,
                    bevy::ecs::error::ErrorContext::System {
                        name: entry.name(),
                        last_run: entry.get_last_run(),
                    },
                );
            }
            entry.apply_deferred(world);
        }
    }

    fn set_apply_final_deferred(&mut self, _value: bool) {}
}

/// Synchronously runs [`begin_save_capture`], executes every system registered in [`ModStage::OnSaveCapture`] inside
/// the `Update` schedule, and clears [`ModSaveLifecycle::capturing`].
///
/// Direct remote saves use this so mod co-save payloads reflect live mod state rather than stale entries left over
/// from a prior load or menu save.
#[cfg(any(feature = "remote", test))]
pub(crate) fn capture_cosave_now(world: &mut World) {
    begin_save_capture(world);
    run_capture_stage(world);
    if let Some(mut life) = world.get_resource_mut::<ModSaveLifecycle>() {
        life.capturing = false;
    }
}

/// If a save capture was started by [`begin_save_capture`] and `Update` has not yet run [`ModStage::OnSaveCapture`]
/// (e.g. headless tests that only step `Last`), runs it synchronously before serialization.
pub(crate) fn ensure_captured(world: &mut World) {
    if world.get_resource::<ModSaveLifecycle>().is_some_and(|l| l.capturing) {
        run_capture_stage(world);
        if let Some(mut life) = world.get_resource_mut::<ModSaveLifecycle>() {
            life.capturing = false;
        }
    }
}

fn run_capture_stage(world: &mut World) {
    if !world.get_resource::<Schedules>().is_some_and(|s| s.contains(Update)) {
        return;
    }
    world.schedule_scope(Update, |world, schedule| {
        if let Err(err) = schedule.initialize(world) {
            warn!("mod cosave capture: Update schedule init failed: {err}");
            return;
        }
        let Ok(capture_keys) = schedule.graph().systems_in_set(ModStage::OnSaveCapture.intern()) else {
            return;
        };
        let Ok(systems) = schedule.systems() else {
            return;
        };
        let indices: Vec<usize> = systems
            .enumerate()
            .filter_map(|(idx, (key, _))| capture_keys.contains(&key).then_some(idx))
            .collect();
        if indices.is_empty() {
            return;
        }
        schedule.set_executor(CaptureOnlyExecutor { indices });
        schedule.run(world);
        #[cfg(not(target_arch = "wasm32"))]
        schedule.set_executor(bevy::ecs::schedule::MultiThreadedExecutor::new());
        #[cfg(target_arch = "wasm32")]
        schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
    });
}

/// Clears the one-frame capture/restore flags after the save stage systems have run.
pub(super) fn finish_save_capture(mut life: ResMut<ModSaveLifecycle>) {
    life.capturing = false;
}

pub(super) fn finish_save_restore(mut life: ResMut<ModSaveLifecycle>) {
    life.restoring = false;
}

/// Loads any `<save_path>.cosave.json` sidecar into [`ModCoSave`] and marks a restore pending so
/// [`paragon_plugin::ModStage::OnSaveRestore`] systems and [`paragon_plugin::hooks::GameLoaded`] run
/// on the very next frame.
pub(crate) fn load_cosave(world: &mut World, save_path: Option<&Path>) {
    let restored =
        save_path
            .map(sidecar_path)
            .filter(|p| p.is_file())
            .and_then(|p| match std::fs::read_to_string(&p) {
                Ok(txt) => {
                    let decoded = ModCoSave::decode(&txt);
                    if decoded.is_none() {
                        warn!("mod cosave parse failed ({}): expected JSON object", p.display());
                    }
                    decoded
                }
                Err(err) => {
                    warn!("mod cosave read failed ({}): {err}", p.display());
                    None
                }
            });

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidecar_path_appends_cosave_json_extension() {
        assert_eq!(
            sidecar_path(Path::new("/saves/Slot_1/savegame.das")),
            PathBuf::from("/saves/Slot_1/savegame.das.cosave.json")
        );
    }

    #[derive(Resource, Default)]
    struct LiveModState {
        tactics: String,
    }

    #[derive(Resource, Default)]
    struct OtherUpdateRan(bool);

    #[test]
    fn capture_cosave_now_runs_only_on_save_capture_and_replaces_stale_data() {
        let mut app = App::new();
        app.add_plugins(paragon_plugin::ParagonModHostPlugin)
            .insert_resource(LiveModState {
                tactics: "aggressive".into(),
            })
            .init_resource::<OtherUpdateRan>()
            .add_systems(
                Update,
                (|mut ran: ResMut<OtherUpdateRan>| ran.0 = true).in_set(ModStage::PostWorldTick),
            )
            .add_systems(
                Update,
                (|state: Res<LiveModState>, mut cosave: ResMut<ModCoSave>| {
                    cosave.write_value("test_mod", serde_json::json!({ "tactics": state.tactics }));
                })
                .in_set(ModStage::OnSaveCapture)
                .run_if(paragon_plugin::hooks::on_save_capture),
            );

        // Seed stale cosave data left over from an earlier save/load.
        app.world_mut()
            .resource_mut::<ModCoSave>()
            .write_value("test_mod", serde_json::json!({ "tactics": "stale" }));

        capture_cosave_now(app.world_mut());

        assert!(
            !app.world().resource::<OtherUpdateRan>().0,
            "synchronous capture must not tick unrelated Update systems"
        );
        assert!(
            !app.world().resource::<ModSaveLifecycle>().capturing,
            "capturing flag must be cleared after synchronous capture"
        );
        let encoded = encode_cosave(app.world()).expect("fresh cosave captured");
        let decoded = ModCoSave::decode(&encoded).expect("valid json");
        assert_eq!(
            decoded.read_value("test_mod"),
            Some(&serde_json::json!({ "tactics": "aggressive" }))
        );
    }
}
