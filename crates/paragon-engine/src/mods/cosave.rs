//! Per-save mod co-save capture and restore.
//!
//! Each saved game gets an optional `<save_path>.cosave.json` sidecar encoded by [`ModCoSave`].
//! On capture, Paragon flips [`ModSaveLifecycle::capturing`] and runs the `OnSaveCapture` stage;
//! on load, Paragon decodes any sidecar into [`ModCoSave`] and fires `OnSaveRestore` + [`GameLoaded`].

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bevy::ecs::schedule::graph::DiGraph;
use bevy::ecs::schedule::{
    BoxedCondition, Chain, FlattenedDependencies, NodeId, ScheduleBuildError, ScheduleBuildPass, ScheduleCleanupPolicy,
    ScheduleConfigs, ScheduleGraph, ScheduleLabel, Schedules, SystemKey, SystemSetKey, SystemWithAccess,
};
use bevy::ecs::system::ScheduleSystem;
use bevy::platform::hash::FixedHasher;
use bevy::prelude::*;
use indexmap::IndexSet;
use paragon_core::modding::ModCoreEvents;
use paragon_plugin::ModStage;
use paragon_plugin::hooks::ModSaveLifecycle;
use paragon_plugin::options::ModCoSave;

/// Dedicated schedule running [`ModStage::OnSaveCapture`] systems both during `Update` (when
/// [`ModSaveLifecycle::capturing`] is raised) and synchronously from [`capture_cosave_now`] / [`ensure_captured`],
/// without touching `Update`'s executor or evaluating unrelated `Update` conditions.
#[derive(ScheduleLabel, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ModSaveCaptureSchedule;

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

/// One-shot build pass that moves every [`ModStage::OnSaveCapture`] system (and its run conditions) out of `Update`
/// in topological order so they can be hosted on [`ModSaveCaptureSchedule`] without `unsafe` or executor swapping.
struct ExtractCaptureSystemsPass {
    keys: HashSet<SystemKey>,
    out: Arc<Mutex<Vec<(SystemWithAccess, Vec<BoxedCondition>)>>>,
}

impl std::fmt::Debug for ExtractCaptureSystemsPass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExtractCaptureSystemsPass")
            .field("keys", &self.keys.len())
            .finish()
    }
}

impl ScheduleBuildPass for ExtractCaptureSystemsPass {
    type EdgeOptions = ();

    fn add_dependency(&mut self, _from: NodeId, _to: NodeId, _options: Option<&Self::EdgeOptions>) {}

    fn collapse_set(
        &mut self,
        _set: SystemSetKey,
        _systems: &IndexSet<SystemKey, FixedHasher>,
        _dependency_flattening: &DiGraph<NodeId>,
    ) -> impl Iterator<Item = (NodeId, NodeId)> {
        std::iter::empty()
    }

    fn build(
        &mut self,
        world: &mut World,
        graph: &mut ScheduleGraph,
        mut dependency_flattened: FlattenedDependencies<'_>,
    ) -> Result<(), ScheduleBuildError> {
        let ordered: Vec<SystemKey> = dependency_flattened
            .toposort()
            .map_err(ScheduleBuildError::FlatDependencySort)?
            .iter()
            .copied()
            .filter(|key| self.keys.contains(key))
            .collect();

        let mut extracted = self.out.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for key in ordered {
            let Some(slot) = graph.systems.get_mut(key) else {
                continue;
            };
            let mut placeholder = SystemWithAccess::new(Box::new(IntoSystem::into_system(|| {})));
            placeholder.initialize(world);
            let system = std::mem::replace(slot, placeholder);
            let conditions = graph
                .systems
                .get_conditions_mut(key)
                .map_or_else(Vec::new, |conds| conds.drain(..).map(|c| c.condition).collect());
            extracted.push((system, conditions));
        }
        Ok(())
    }
}

/// Moves any systems registered in `Update`'s [`ModStage::OnSaveCapture`] set into [`ModSaveCaptureSchedule`] in
/// topological order, preserving run conditions and leaving `Update`'s executor intact.
pub(super) fn migrate_capture_systems(world: &mut World) {
    if !world.get_resource::<Schedules>().is_some_and(|s| s.contains(Update)) {
        return;
    }

    let extracted = Arc::new(Mutex::new(Vec::<(SystemWithAccess, Vec<BoxedCondition>)>::new()));

    world.schedule_scope(Update, |world, schedule| {
        if let Err(err) = schedule.initialize(world) {
            warn!("mod cosave capture: Update schedule init failed: {err}");
            return;
        }
        let Ok(capture_keys) = schedule.graph().systems_in_set(ModStage::OnSaveCapture.intern()) else {
            return;
        };
        if capture_keys.is_empty() {
            return;
        }
        let keys: HashSet<SystemKey> = capture_keys.iter().copied().collect();

        schedule.add_build_pass(ExtractCaptureSystemsPass {
            keys,
            out: Arc::clone(&extracted),
        });
        schedule.configure_sets(ModStage::OnSaveCapture);
        if let Err(err) = schedule.initialize(world) {
            warn!("mod cosave capture: Update schedule extract failed: {err}");
        }
        schedule.remove_build_pass::<ExtractCaptureSystemsPass>();
        if let Err(err) =
            schedule.remove_systems_in_set(ModStage::OnSaveCapture, world, ScheduleCleanupPolicy::RemoveSystemsOnly)
        {
            warn!("mod cosave capture: failed to remove migrated systems from Update: {err}");
        } else if let Err(err) = schedule.initialize(world) {
            warn!("mod cosave capture: Update schedule re-init failed: {err}");
        }
    });

    let systems = std::mem::take(&mut *extracted.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    if systems.is_empty() {
        return;
    }

    let configs: Vec<ScheduleConfigs<ScheduleSystem>> = systems
        .into_iter()
        .map(|(system, conditions)| {
            let mut cfg = (Box::new(system) as ScheduleSystem).into_configs();
            for condition in conditions {
                cfg.run_if_dyn(condition);
            }
            cfg
        })
        .collect();

    let group = ScheduleConfigs::Configs {
        configs,
        collective_conditions: Vec::new(),
        metadata: Chain::default(),
    }
    .chain();

    world
        .get_resource_or_init::<Schedules>()
        .add_systems(ModSaveCaptureSchedule, group);
}

/// Synchronously runs [`begin_save_capture`], executes [`ModSaveCaptureSchedule`], and clears
/// [`ModSaveLifecycle::capturing`].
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
/// (e.g. headless tests that only step `Last`), runs [`ModSaveCaptureSchedule`] synchronously before serialization.
pub(crate) fn ensure_captured(world: &mut World) {
    if world.get_resource::<ModSaveLifecycle>().is_some_and(|l| l.capturing) {
        run_capture_stage(world);
        if let Some(mut life) = world.get_resource_mut::<ModSaveLifecycle>() {
            life.capturing = false;
        }
    }
}

fn run_capture_stage(world: &mut World) {
    migrate_capture_systems(world);
    let _ = world.try_run_schedule(ModSaveCaptureSchedule);
}

/// Runs [`ModSaveCaptureSchedule`] inside `Update` when [`ModSaveLifecycle::capturing`] is active.
pub(super) fn run_save_capture_in_update(world: &mut World) {
    let _ = world.try_run_schedule(ModSaveCaptureSchedule);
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

    #[test]
    fn capture_cosave_now_preserves_update_executor_and_skips_update_conditions() {
        use bevy::ecs::schedule::{FixedBitSet, SingleThreadedExecutor, SystemExecutor, SystemSchedule};
        use std::sync::atomic::{AtomicU32, Ordering};

        struct CountingExecutor {
            inner: SingleThreadedExecutor,
            runs: Arc<AtomicU32>,
        }

        impl SystemExecutor for CountingExecutor {
            fn init(&mut self, schedule: &SystemSchedule) {
                self.inner.init(schedule);
            }

            fn run(
                &mut self,
                schedule: &mut SystemSchedule,
                world: &mut World,
                skip_systems: Option<&FixedBitSet>,
                error_handler: fn(bevy::ecs::error::BevyError, bevy::ecs::error::ErrorContext),
            ) {
                self.runs.fetch_add(1, Ordering::Relaxed);
                self.inner.run(schedule, world, skip_systems, error_handler);
            }

            fn set_apply_final_deferred(&mut self, value: bool) {
                self.inner.set_apply_final_deferred(value);
            }
        }

        let executor_runs = Arc::new(AtomicU32::new(0));
        let condition_ticks = Arc::new(AtomicU32::new(0));
        let cond_counter = Arc::clone(&condition_ticks);

        let mut app = App::new();
        app.add_plugins(paragon_plugin::ParagonModHostPlugin)
            .insert_resource(LiveModState {
                tactics: "cautious".into(),
            })
            .init_resource::<OtherUpdateRan>()
            .add_systems(
                Update,
                (|mut ran: ResMut<OtherUpdateRan>| ran.0 = true)
                    .in_set(ModStage::PostWorldTick)
                    .run_if(move || {
                        cond_counter.fetch_add(1, Ordering::Relaxed);
                        true
                    }),
            )
            .add_systems(
                Update,
                (|state: Res<LiveModState>, mut cosave: ResMut<ModCoSave>| {
                    cosave.write_value("test_mod", serde_json::json!({ "tactics": state.tactics }));
                })
                .in_set(ModStage::OnSaveCapture)
                .run_if(paragon_plugin::hooks::on_save_capture),
            );

        app.world_mut()
            .resource_mut::<Schedules>()
            .entry(Update)
            .set_executor(CountingExecutor {
                inner: SingleThreadedExecutor::new(),
                runs: Arc::clone(&executor_runs),
            });

        capture_cosave_now(app.world_mut());

        assert_eq!(executor_runs.load(Ordering::Relaxed), 0, "Update executor must not run");
        assert_eq!(
            condition_ticks.load(Ordering::Relaxed),
            0,
            "unrelated Update run conditions must not tick during synchronous capture"
        );
        assert!(!app.world().resource::<OtherUpdateRan>().0);
        assert_eq!(
            app.world().resource::<ModCoSave>().read_value("test_mod"),
            Some(&serde_json::json!({ "tactics": "cautious" }))
        );

        // Subsequent normal update must still run our custom CountingExecutor on Update.
        app.update();
        assert_eq!(
            executor_runs.load(Ordering::Relaxed),
            1,
            "Update's custom executor must be preserved after capture_cosave_now"
        );
        assert_eq!(condition_ticks.load(Ordering::Relaxed), 1);
        assert!(app.world().resource::<OtherUpdateRan>().0);
    }

    #[test]
    fn migrated_capture_runs_in_update_and_preserves_order() {
        #[derive(Resource, Default)]
        struct CaptureOrder(Vec<&'static str>);

        let mut app = App::new();
        app.add_plugins((
            AssetPlugin::default(),
            bevy::gizmos::GizmoPlugin,
            crate::frame::FrameOrderPlugin,
            crate::mods::ModsHostPlugin,
        ))
        .init_resource::<ButtonInput<MouseButton>>()
        .init_asset::<Mesh>()
        .init_asset::<bevy::mesh::skinning::SkinnedMeshInverseBindposes>()
        .init_asset::<Image>()
        .init_asset::<StandardMaterial>()
        .init_resource::<CaptureOrder>();
        paragon_core::world::World::install(app.world_mut());

        app.add_systems(
            Update,
            (
                (|mut order: ResMut<CaptureOrder>| order.0.push("first")),
                (|mut order: ResMut<CaptureOrder>, mut cosave: ResMut<ModCoSave>| {
                    order.0.push("second");
                    cosave.write_value("ordered_mod", serde_json::json!(order.0.len()));
                }),
            )
                .chain()
                .in_set(ModStage::OnSaveCapture)
                .run_if(paragon_plugin::hooks::on_save_capture),
        );

        // Idle frame: PostStartup migrates the systems; Update does not run them.
        app.update();
        assert!(app.world().resource::<CaptureOrder>().0.is_empty());

        // Capturing frame in Update: runs migrated schedule once in order and clears capturing flag.
        begin_save_capture(app.world_mut());
        app.update();
        assert_eq!(app.world().resource::<CaptureOrder>().0, vec!["first", "second"]);
        assert!(!app.world().resource::<ModSaveLifecycle>().capturing);
        assert_eq!(
            app.world().resource::<ModCoSave>().read_value("ordered_mod"),
            Some(&serde_json::json!(2))
        );

        // Subsequent idle frame does not re-run capture.
        app.update();
        assert_eq!(app.world().resource::<CaptureOrder>().0, vec!["first", "second"]);

        // Synchronous capture also runs the migrated schedule in the same order.
        capture_cosave_now(app.world_mut());
        assert_eq!(
            app.world().resource::<CaptureOrder>().0,
            vec!["first", "second", "first", "second"]
        );
        assert!(!app.world().resource::<ModSaveLifecycle>().capturing);
        assert_eq!(
            app.world().resource::<ModCoSave>().read_value("ordered_mod"),
            Some(&serde_json::json!(4))
        );
    }
}
