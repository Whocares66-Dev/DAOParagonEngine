//! Wasmtime engine lifecycle, mod loading/reloading, dynamic parallel Bevy system registration,
//! Scaleform callbacks, and fault cleanup.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use bevy_app::Update;
use bevy_ecs::prelude::IntoScheduleConfigs;
use bevy_ecs::resource::Resource;
use bevy_ecs::schedule::{ScheduleCleanupPolicy, Schedules, SystemSet};
use bevy_ecs::system::ScheduleSystem;
use bevy_ecs::world::World;
use paragon_core::game::commands::CommandData;
use paragon_core::game::effects::EffectData;
use paragon_core::modding::{
    CommandDecision, CommandGate, CommandSource, EffectClockControl, EffectDecision, EffectGate, ModHooks,
};
use paragon_core::world::World as ParagonWorld;
use paragon_core::world::game::Data;
use paragon_plugin::camera::ModCameraDirector;
use paragon_plugin::combat::{ability_info_with_data, attack_approach_with_data};
use paragon_plugin::gui::{Install, ModScaleform, ScaleformReply};
use paragon_plugin::hooks::{ModHudOverrides, ModPauseGate, ModSpeedOverride, on_save_capture, on_save_restore};
use paragon_plugin::manifest::{DiscoveredMod, ModManifest};
use paragon_plugin::options::ModOptionsRegistry;
use paragon_plugin::{ModRegistry, ModStage};
use wasmtime::component::{Component, Linker};
use wasmtime::{Config, Engine, Store};

use crate::abi::{
    CommandGateHook, EffectGateHook, ParagonMod, ability_info_to_wit, attack_approach_to_wit,
    command_decision_from_wit, command_source_to_wit, effect_decision_from_wit, scaleform_value_from_wit,
    scaleform_value_to_wit, stage_from_wit, types, vec3_to_wit,
};
use crate::ecs::{refresh_event_inbox, refresh_input_frame_accumulate, refresh_input_frame_start};
use crate::host::{OwnedModHandles, RegisteredWasmSystem, RemoteToolDescriptor, WasmModStoreData, with_scoped_world};
use crate::paths::{
    default_mod_search_dirs, default_mods_state_path, discover_mods_across, load_mod_choices, save_mod_choices,
};
use crate::system::{WasmBevySystem, WasmModSystemsSet};

/// Default Wasmtime fuel budget per mod call (generous for frame math & queries; catches infinite loops).
pub const DEFAULT_CALL_FUEL: u64 = 50_000_000;

/// Configuration for [`crate::WasmModsPlugin`] and [`WasmModManager`].
#[derive(Resource, Clone, Debug)]
pub struct WasmModConfig {
    pub search_dirs: Vec<PathBuf>,
    /// Optional path to `mods.json` storing the player's on/off choices (`<profile>/Settings/mods.json` by default).
    pub state_file: Option<PathBuf>,
    pub fuel_per_call: u64,
}

impl Default for WasmModConfig {
    fn default() -> Self {
        let fuel_per_call = std::env::var("PARAGON_MOD_FUEL")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(DEFAULT_CALL_FUEL);
        Self {
            search_dirs: default_mod_search_dirs(),
            state_file: default_mods_state_path(),
            fuel_per_call,
        }
    }
}

/// Runtime status of a discovered external mod.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WasmModStatus {
    /// WASM component loaded and running normally.
    Active,
    /// Asset-only mod (`override/` mounted, no `.wasm` entry point).
    AssetOnly,
    /// Discovered mod that is off: by the player's choice (`mods.json` / Paragon Mods tab) or its `disabled_default`.
    Disabled,
    /// Load failure or runtime trap; all host overrides were automatically released.
    Faulted(String),
}

/// Live Wasmtime store + instantiated component protected by a per-mod mutex so both parallel Bevy
/// systems and synchronous Ruffle `ExternalInterface`/`fscommand` callbacks can invoke the guest safely.
pub(crate) struct WasmInstanceInner {
    pub(crate) store: Store<WasmModStoreData>,
    pub(crate) bindings: ParagonMod,
    /// Optional `paragon:modding/command-gate-guest` export, present only for mods that export it.
    pub(crate) command_gate: Option<CommandGateHook>,
    /// Optional `paragon:modding/effect-gate-guest` export, present only for mods that export it.
    pub(crate) effect_gate: Option<EffectGateHook>,
    pub(crate) faulted: Option<String>,
}

/// Inspection descriptor for one discovered external mod (used by Downloadable Content UI, `paragon/mods`, and tests).
#[derive(Clone, Debug)]
pub struct WasmModInfo {
    pub manifest: ModManifest,
    pub root: PathBuf,
    pub entry_point: Option<PathBuf>,
    pub override_path: Option<PathBuf>,
    pub status: WasmModStatus,
    pub systems: Vec<RegisteredWasmSystem>,
    pub remote_tools: Vec<RemoteToolDescriptor>,
}

struct LoadedModEntry {
    info: WasmModInfo,
    instance: Option<Arc<Mutex<WasmInstanceInner>>>,
    active_flag: Arc<AtomicBool>,
}

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct WasmSnapshotSet(ModStage);

/// Central host resource owning the shared Wasmtime `Engine` and every discovered WASM / asset-only mod.
#[derive(Resource)]
pub struct WasmModManager {
    engine: Engine,
    linker: Linker<WasmModStoreData>,
    fuel_per_call: u64,
    search_dirs: Vec<PathBuf>,
    state_file: Option<PathBuf>,
    locale_override: Option<String>,
    choices: BTreeMap<String, bool>,
    mods: Vec<LoadedModEntry>,
}

impl WasmModManager {
    /// Creates a new manager with Cranelift JIT, Component Model, and fuel metering enabled.
    pub fn new(config: WasmModConfig) -> Result<Self, String> {
        let mut wt_cfg = Config::new();
        wt_cfg.wasm_component_model(true);
        wt_cfg.consume_fuel(true);
        let engine = Engine::new(&wt_cfg).map_err(|e| format!("wasmtime engine init failed: {e}"))?;
        let mut linker = Linker::<WasmModStoreData>::new(&engine);
        wasmtime_wasi::p2::add_to_linker_sync(&mut linker)
            .map_err(|e| format!("wasmtime WASI p2 linker init failed: {e}"))?;
        ParagonMod::add_to_linker::<_, wasmtime::component::HasSelf<_>>(&mut linker, |state| state)
            .map_err(|e| format!("paragon-mod WIT linker init failed: {e}"))?;
        Ok(Self {
            engine,
            linker,
            fuel_per_call: config.fuel_per_call,
            search_dirs: config.search_dirs,
            state_file: config.state_file,
            locale_override: None,
            choices: BTreeMap::new(),
            mods: Vec::new(),
        })
    }

    /// Overrides the game locale reported by `host-assets::game-locale` (used in tests).
    pub fn set_locale_override(&mut self, locale: Option<String>) {
        self.locale_override = locale;
    }

    pub fn search_dirs(&self) -> &[PathBuf] {
        &self.search_dirs
    }

    pub fn fuel_per_call(&self) -> u64 {
        self.fuel_per_call
    }

    /// The player's choice for the mod (`mods.json`), or its manifest's `disabled_default` where there is none.
    pub fn is_enabled(&self, manifest: &ModManifest) -> bool {
        let choice = self.choices.get(&manifest.id.to_ascii_lowercase());
        choice.copied().unwrap_or(!manifest.disabled_default)
    }

    /// Snapshot of all discovered external mods (active, asset-only, disabled, or faulted).
    pub fn mods_info(&self) -> Vec<WasmModInfo> {
        self.mods
            .iter()
            .map(|entry| {
                let mut info = entry.info.clone();
                if let Some(ref inst) = entry.instance {
                    let guard = inst.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    if let Some(ref reason) = guard.faulted {
                        info.status = WasmModStatus::Faulted(reason.clone());
                        info.remote_tools.clear();
                    } else {
                        info.remote_tools = guard.store.data().remote_tools.clone();
                    }
                }
                info
            })
            .collect()
    }

    /// Lists all remote / MCP tools currently registered by active, non-faulted WASM mods
    /// (in alphabetical mod load order; later mods override earlier ones on name collision).
    pub fn remote_tools(&self) -> Vec<RemoteToolDescriptor> {
        let mut by_name: std::collections::BTreeMap<String, RemoteToolDescriptor> = std::collections::BTreeMap::new();
        for entry in &self.mods {
            if entry.info.status != WasmModStatus::Active {
                continue;
            }
            let Some(ref inst) = entry.instance else {
                continue;
            };
            let guard = inst.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if guard.faulted.is_some() {
                continue;
            }
            for tool in &guard.store.data().remote_tools {
                by_name.insert(tool.name.clone(), tool.clone());
            }
        }
        by_name.into_values().collect()
    }

    /// Invokes a mod-registered remote / MCP tool synchronously on the main thread with live `World` access.
    pub fn call_remote_tool(
        &self,
        world: &mut World,
        name: &str,
        args_json: &str,
    ) -> Result<serde_json::Value, String> {
        // Reverse order so later mods in alphabetical load order override earlier ones on name collision.
        let target = self.mods.iter().rev().find_map(|entry| {
            if entry.info.status != WasmModStatus::Active {
                return None;
            }
            let inst = entry.instance.as_ref()?;
            let guard = inst.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if guard.faulted.is_some() {
                return None;
            }
            guard.store.data().remote_tools.iter().any(|t| t.name == name).then(|| {
                (
                    entry.info.manifest.id.clone(),
                    Arc::clone(inst),
                    Arc::clone(&entry.active_flag),
                )
            })
        });
        let Some((mod_id, instance, active_flag)) = target else {
            return Err(format!("unknown mod tool {name:?}"));
        };

        let mut guard = instance.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(ref reason) = guard.faulted {
            return Err(format!("mod {mod_id:?} is faulted: {reason}"));
        }
        let _ = guard.store.set_fuel(self.fuel_per_call);
        let WasmInstanceInner { store, bindings, .. } = &mut *guard;
        let call_res = with_scoped_world(store, world, |store| {
            bindings
                .paragon_modding_guest()
                .call_on_remote_tool(store, name, args_json)
        });
        match call_res {
            Ok(Ok(reply_json)) => {
                Ok(serde_json::from_str(&reply_json).unwrap_or(serde_json::Value::String(reply_json)))
            }
            Ok(Err(err_msg)) => Err(err_msg),
            Err(trap) => {
                let msg = format!("trap during on_remote_tool({name:?}): {trap:#}");
                bevy_log::error!("[mod:{mod_id}] {msg}");
                active_flag.store(false, Ordering::Relaxed);
                guard.faulted = Some(msg.clone());
                let owned = std::mem::take(&mut guard.store.data_mut().owned);
                guard.store.data_mut().remote_tools.clear();
                drop(guard);
                cleanup_mod_resources(world, &mod_id, &owned);
                Err(msg)
            }
        }
    }

    /// Returns the status of `mod_id`, if discovered.
    pub fn status_of(&self, mod_id: &str) -> Option<WasmModStatus> {
        self.mods_info()
            .into_iter()
            .find(|info| info.manifest.id.eq_ignore_ascii_case(mod_id))
            .map(|info| info.status)
    }

    /// Reads the player's on/off choices from `state_file` (if configured), discovers mods in alphabetical order,
    /// loads enabled mods, tracks disabled mods for the UI, and installs non-exclusive [`WasmBevySystem`]s.
    pub fn load_all(&mut self, world: &mut World) -> usize {
        if let Some(ref path) = self.state_file {
            self.choices = load_mod_choices(path);
        }
        self.load_all_with_current_choices(world)
    }

    fn load_all_with_current_choices(&mut self, world: &mut World) -> usize {
        let dirs = self.search_dirs.clone();
        let (discovered, skipped) = match discover_mods_across(&dirs) {
            Ok(res) => res,
            Err(err) => {
                bevy_log::error!("wasm mods: discovery failed: {err}");
                return 0;
            }
        };
        for (path, err) in skipped {
            bevy_log::warn!("wasm mods: skipping invalid manifest {}: {err}", path.display());
        }
        let mut loaded_count = 0;
        for disc in discovered {
            if !self.is_enabled(&disc.manifest) {
                bevy_log::info!("wasm mods: {:?} is off", disc.manifest.id);
                self.mods.push(LoadedModEntry {
                    info: WasmModInfo {
                        manifest: disc.manifest,
                        root: disc.root,
                        entry_point: disc.wasm_path,
                        override_path: disc.override_path,
                        status: WasmModStatus::Disabled,
                        systems: Vec::new(),
                        remote_tools: Vec::new(),
                    },
                    instance: None,
                    active_flag: Arc::new(AtomicBool::new(false)),
                });
                continue;
            }
            if self.load_discovered(world, disc) {
                loaded_count += 1;
            }
        }
        self.install_update_systems(world);
        loaded_count
    }

    /// Toggles `mod_id` enabled/disabled, persists `mods.json` (if configured), and cleanly reloads all mods
    /// in strict alphabetical order so `override/` precedence and Bevy `Update` systems stay consistent.
    pub fn set_mod_enabled(&mut self, world: &mut World, mod_id: &str, enabled: bool) -> Result<WasmModStatus, String> {
        let key = mod_id.to_ascii_lowercase();
        let Some(entry) = self
            .mods
            .iter()
            .find(|m| m.info.manifest.id.eq_ignore_ascii_case(mod_id))
        else {
            return Err(format!("unknown mod {mod_id:?}"));
        };
        if enabled && !entry.info.manifest.disabled_default {
            // On is this mod's default: nothing to remember.
            self.choices.remove(&key);
        } else {
            self.choices.insert(key, enabled);
        }
        if let Some(ref path) = self.state_file {
            save_mod_choices(path, &self.choices)?;
        }
        self.unload_all(world);
        self.load_all_with_current_choices(world);
        self.status_of(mod_id)
            .ok_or_else(|| format!("mod {mod_id:?} disappeared after reload"))
    }

    /// Loads one discovered mod (asset-only or `.wasm`) into `world`.
    pub fn load_discovered(&mut self, world: &mut World, discovered: DiscoveredMod) -> bool {
        let mod_id = discovered.manifest.id.clone();

        if let Some(ref override_dir) = discovered.override_path
            && let Some(install) = world.get_resource::<Install>()
        {
            let count = install.0.add_override_folder(&mod_id, override_dir);
            bevy_log::info!(
                "wasm mods: mounted override folder for {mod_id:?} ({count} files from {})",
                override_dir.display()
            );
        }

        if let Some(mut registry) = world.get_resource_mut::<ModRegistry>() {
            registry.register_external(discovered.manifest.to_metadata());
        }

        let Some(wasm_path) = discovered.wasm_path.clone() else {
            bevy_log::info!(
                "wasm mods: loaded asset-only mod {mod_id:?} v{}",
                discovered.manifest.version
            );
            self.mods.push(LoadedModEntry {
                info: WasmModInfo {
                    manifest: discovered.manifest,
                    root: discovered.root,
                    entry_point: None,
                    override_path: discovered.override_path,
                    status: WasmModStatus::AssetOnly,
                    systems: Vec::new(),
                    remote_tools: Vec::new(),
                },
                instance: None,
                active_flag: Arc::new(AtomicBool::new(false)),
            });
            return true;
        };

        match self.instantiate_and_init(world, &discovered, &wasm_path) {
            Ok((instance, systems, remote_tools)) => {
                bevy_log::info!(
                    "wasm mods: loaded WASM mod {mod_id:?} v{} ({} system(s), {} tool(s), {})",
                    discovered.manifest.version,
                    systems.len(),
                    remote_tools.len(),
                    wasm_path.display()
                );
                self.mods.push(LoadedModEntry {
                    info: WasmModInfo {
                        manifest: discovered.manifest,
                        root: discovered.root,
                        entry_point: Some(wasm_path),
                        override_path: discovered.override_path,
                        status: WasmModStatus::Active,
                        systems,
                        remote_tools,
                    },
                    instance: Some(instance),
                    active_flag: Arc::new(AtomicBool::new(true)),
                });
                true
            }
            Err(reason) => {
                bevy_log::error!("wasm mods: {mod_id:?} failed to initialize: {reason}");
                self.mods.push(LoadedModEntry {
                    info: WasmModInfo {
                        manifest: discovered.manifest,
                        root: discovered.root,
                        entry_point: Some(wasm_path),
                        override_path: discovered.override_path,
                        status: WasmModStatus::Faulted(reason),
                        systems: Vec::new(),
                        remote_tools: Vec::new(),
                    },
                    instance: None,
                    active_flag: Arc::new(AtomicBool::new(false)),
                });
                false
            }
        }
    }

    /// Registers ONLY the non-exclusive [`WasmBevySystem`]s declared by active WASM mods (plus the
    /// lightweight non-exclusive input/event snapshotters if any mod reads input/events) into `Update`.
    /// Zero `&mut World` systems are ever added to `Update`.
    fn install_update_systems(&self, world: &mut World) {
        let mut needs_input = false;
        let mut needs_events = false;
        let mut stage_systems: Vec<(ModStage, ScheduleSystem)> = Vec::new();

        for entry in &self.mods {
            if entry.info.status != WasmModStatus::Active {
                continue;
            }
            let Some(ref instance) = entry.instance else {
                continue;
            };
            for spec in &entry.info.systems {
                let Some(stage) = stage_from_wit(spec.stage) else {
                    continue;
                };
                if spec.capabilities.contains(types::CapabilityFlags::INPUT)
                    || spec
                        .read_resources
                        .iter()
                        .any(|r| r == "WasmInputFrame" || r.ends_with("::WasmInputFrame"))
                {
                    needs_input = true;
                }
                if spec.capabilities.contains(types::CapabilityFlags::EVENTS) {
                    needs_events = true;
                }
                let sys = WasmBevySystem::new(
                    entry.info.manifest.id.clone(),
                    spec.clone(),
                    Arc::clone(instance),
                    self.fuel_per_call,
                    Arc::clone(&entry.active_flag),
                );
                stage_systems.push((stage, Box::new(sys)));
            }
        }

        if stage_systems.is_empty() {
            return;
        }

        let mut schedules = world.get_resource_or_init::<Schedules>();

        if needs_input {
            schedules.add_systems(
                Update,
                (
                    refresh_input_frame_start
                        .in_set(ModStage::PreInput)
                        .in_set(WasmSnapshotSet(ModStage::PreInput))
                        .in_set(WasmModSystemsSet),
                    refresh_input_frame_accumulate
                        .in_set(ModStage::InputDispatch)
                        .in_set(WasmSnapshotSet(ModStage::InputDispatch))
                        .in_set(WasmModSystemsSet),
                    refresh_input_frame_accumulate
                        .in_set(ModStage::PreWorldTick)
                        .in_set(WasmSnapshotSet(ModStage::PreWorldTick))
                        .in_set(WasmModSystemsSet),
                    refresh_input_frame_accumulate
                        .in_set(ModStage::PostWorldTick)
                        .in_set(WasmSnapshotSet(ModStage::PostWorldTick))
                        .in_set(WasmModSystemsSet),
                    refresh_input_frame_accumulate
                        .in_set(ModStage::FrameStep)
                        .in_set(WasmSnapshotSet(ModStage::FrameStep))
                        .in_set(WasmModSystemsSet),
                ),
            );
        }
        if needs_events {
            schedules.add_systems(
                Update,
                (
                    refresh_event_inbox
                        .in_set(ModStage::PreWorldTick)
                        .in_set(WasmSnapshotSet(ModStage::PreWorldTick))
                        .in_set(WasmModSystemsSet),
                    refresh_event_inbox
                        .in_set(ModStage::PostWorldTick)
                        .in_set(WasmSnapshotSet(ModStage::PostWorldTick))
                        .in_set(WasmModSystemsSet),
                ),
            );
        }

        for (stage, sys) in stage_systems {
            let mut cfg = sys.in_set(stage).in_set(WasmModSystemsSet);
            if needs_input
                && matches!(
                    stage,
                    ModStage::PreInput
                        | ModStage::InputDispatch
                        | ModStage::PreWorldTick
                        | ModStage::PostWorldTick
                        | ModStage::FrameStep
                )
            {
                cfg = cfg.after(WasmSnapshotSet(stage));
            }
            if needs_events && matches!(stage, ModStage::PreWorldTick | ModStage::PostWorldTick) {
                cfg = cfg.after(WasmSnapshotSet(stage));
            }
            match stage {
                ModStage::OnSaveCapture => {
                    schedules.add_systems(Update, cfg.run_if(on_save_capture));
                }
                ModStage::OnSaveRestore => {
                    schedules.add_systems(Update, cfg.run_if(on_save_restore));
                }
                _ => {
                    schedules.add_systems(Update, cfg);
                }
            }
        }
    }

    fn instantiate_and_init(
        &self,
        world: &mut World,
        discovered: &DiscoveredMod,
        wasm_path: &PathBuf,
    ) -> Result<
        (
            Arc<Mutex<WasmInstanceInner>>,
            Vec<RegisteredWasmSystem>,
            Vec<RemoteToolDescriptor>,
        ),
        String,
    > {
        let mod_id = discovered.manifest.id.clone();
        let component = Component::from_file(&self.engine, wasm_path)
            .map_err(|e| format!("failed to compile {}: {e}", wasm_path.display()))?;

        let game_locale = self
            .locale_override
            .clone()
            .or_else(|| {
                world
                    .get_resource::<Install>()
                    .map(|install| install.0.language().to_owned())
            })
            .unwrap_or_else(paragon_assets::language);
        let mut store = Store::new(
            &self.engine,
            WasmModStoreData::new(mod_id.clone(), discovered.root.clone(), game_locale),
        );
        store
            .set_fuel(self.fuel_per_call)
            .map_err(|e| format!("failed to set fuel: {e}"))?;

        let instance = self
            .linker
            .instantiate(&mut store, &component)
            .map_err(|e| format!("failed to instantiate component: {e}"))?;
        let bindings = ParagonMod::new(&mut store, &instance)
            .map_err(|e| format!("component does not export paragon:modding/guest: {e}"))?;
        let command_gate = CommandGateHook::new(&mut store, &instance).ok();
        let effect_gate = EffectGateHook::new(&mut store, &instance).ok();

        let init_result = with_scoped_world(&mut store, world, |store| {
            bindings.paragon_modding_guest().call_init(store)
        });
        if let Err(err) = init_result {
            let owned = std::mem::take(&mut store.data_mut().owned);
            cleanup_mod_resources(world, &mod_id, &owned);
            return Err(format!("trap during init(): {err:#}"));
        }

        let startup_systems: Vec<String> = store
            .data()
            .registered_systems
            .iter()
            .filter(|s| s.stage == types::ModStage::Startup)
            .map(|s| s.name.clone())
            .collect();
        for sys_name in startup_systems {
            let _ = store.set_fuel(self.fuel_per_call);
            let res = with_scoped_world(&mut store, world, |store| {
                bindings.paragon_modding_guest().call_run_system(store, &sys_name)
            });
            if let Err(err) = res {
                let owned = std::mem::take(&mut store.data_mut().owned);
                cleanup_mod_resources(world, &mod_id, &owned);
                return Err(format!("trap during startup system {sys_name:?}: {err:#}"));
            }
        }

        let systems = store.data().registered_systems.clone();
        let remote_tools = store.data().remote_tools.clone();
        let external_subs = store.data().owned.external_subscriptions.clone();
        let fscommand_subs = store.data().owned.fscommand_subscriptions.clone();
        let command_gate_priority = store.data().owned.command_gate_priority;
        let command_gate_enabled = Arc::clone(&store.data().command_gate_enabled);
        let has_command_gate_export = command_gate.is_some();
        let effect_gate_priority = store.data().owned.effect_gate_priority;
        let effect_gate_enabled = Arc::clone(&store.data().effect_gate_enabled);
        let has_effect_gate_export = effect_gate.is_some();

        let shared = Arc::new(Mutex::new(WasmInstanceInner {
            store,
            bindings,
            command_gate,
            effect_gate,
            faulted: None,
        }));

        if let Some(priority) = command_gate_priority {
            if has_command_gate_export {
                let gate = Arc::new(WasmCommandGate {
                    mod_id: mod_id.clone(),
                    instance: Arc::clone(&shared),
                    enabled: command_gate_enabled,
                    fuel_per_call: self.fuel_per_call,
                });
                world
                    .get_resource_or_init::<ModHooks>()
                    .add_command_gate_keyed(mod_id.clone(), priority, gate);
                let mut guard = shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                guard.store.data_mut().owned.has_command_gate = true;
            } else {
                bevy_log::warn!(
                    "[mod:{mod_id}] called register_command_gate({priority}) but does not export paragon:modding/command-gate-guest"
                );
            }
        }

        if let Some(priority) = effect_gate_priority {
            if has_effect_gate_export {
                let gate = Arc::new(WasmEffectGate {
                    mod_id: mod_id.clone(),
                    instance: Arc::clone(&shared),
                    enabled: effect_gate_enabled,
                    fuel_per_call: self.fuel_per_call,
                });
                world
                    .get_resource_or_init::<ModHooks>()
                    .add_effect_gate_keyed(mod_id.clone(), priority, gate);
                let mut guard = shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                guard.store.data_mut().owned.has_effect_gate = true;
            } else {
                bevy_log::warn!(
                    "[mod:{mod_id}] called register_effect_gate({priority}) but does not export paragon:modding/effect-gate-guest"
                );
            }
        }

        if let Some(scaleform) = world.get_resource::<ModScaleform>().cloned() {
            let fuel = self.fuel_per_call;
            let mut ext_ids = Vec::new();
            for sub in external_subs {
                let handler_id = format!("wasm:{mod_id}:ext:{}", sub.prefix);
                let prefix = sub.prefix;
                let instance_ref = Arc::clone(&shared);
                let log_id = mod_id.clone();
                scaleform.add_external_handler(
                    handler_id.clone(),
                    sub.priority,
                    Arc::new(move |movie, call, args| {
                        if !call.starts_with(&prefix) {
                            return None;
                        }
                        let mut guard = instance_ref.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        if guard.faulted.is_some() {
                            return None;
                        }
                        let _ = guard.store.set_fuel(fuel);
                        let wit_args: Vec<types::ScaleformValue> = args.iter().map(scaleform_value_to_wit).collect();
                        let WasmInstanceInner { store, bindings, .. } = &mut *guard;
                        match bindings
                            .paragon_modding_guest()
                            .call_on_external_call(store, movie, call, &wit_args)
                        {
                            Ok(reply) => reply.map(scaleform_value_from_wit),
                            Err(err) => {
                                let msg = format!("trap during on_external_call({call:?}): {err:#}");
                                bevy_log::error!("[mod:{log_id}] {msg}");
                                guard.faulted = Some(msg);
                                None
                            }
                        }
                    }),
                );
                ext_ids.push(handler_id);
            }

            let mut fsc_ids = Vec::new();
            for sub in fscommand_subs {
                let handler_id = format!("wasm:{mod_id}:fsc:{}", sub.prefix);
                let prefix = sub.prefix;
                let instance_ref = Arc::clone(&shared);
                let log_id = mod_id.clone();
                scaleform.add_fscommand_handler(
                    handler_id.clone(),
                    sub.priority,
                    Arc::new(move |movie, cmd, args| {
                        if !cmd.starts_with(&prefix) {
                            return None;
                        }
                        let mut guard = instance_ref.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        if guard.faulted.is_some() {
                            return None;
                        }
                        let _ = guard.store.set_fuel(fuel);
                        let WasmInstanceInner { store, bindings, .. } = &mut *guard;
                        match bindings
                            .paragon_modding_guest()
                            .call_on_fscommand(store, movie, cmd, args)
                        {
                            Ok(Some(val)) => Some(Some(ScaleformReply::from(scaleform_value_from_wit(val)))),
                            Ok(None) => None,
                            Err(err) => {
                                let msg = format!("trap during on_fscommand({cmd:?}): {err:#}");
                                bevy_log::error!("[mod:{log_id}] {msg}");
                                guard.faulted = Some(msg);
                                None
                            }
                        }
                    }),
                );
                fsc_ids.push(handler_id);
            }

            let mut guard = shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            guard.store.data_mut().owned.external_handler_ids.extend(ext_ids);
            guard.store.data_mut().owned.fscommand_handler_ids.extend(fsc_ids);
        }

        Ok((shared, systems, remote_tools))
    }

    /// Cleanly tears down all currently loaded WASM mods and reloads them from disk (`paragon/mods {"reload": true}`).
    pub fn reload_all(&mut self, world: &mut World) -> usize {
        self.unload_all(world);
        self.load_all(world)
    }

    /// Unloads every external mod, removes its scheduled systems from `Update`, and cleans up all host overrides.
    pub fn unload_all(&mut self, world: &mut World) {
        let existing = std::mem::take(&mut self.mods);
        for entry in existing {
            entry.active_flag.store(false, Ordering::Relaxed);
            let mod_id = entry.info.manifest.id;
            if let Some(instance) = entry.instance {
                let owned = {
                    let mut guard = instance.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    std::mem::take(&mut guard.store.data_mut().owned)
                };
                cleanup_mod_resources(world, &mod_id, &owned);
            }
            if entry.info.status != WasmModStatus::Disabled
                && let Some(ref override_dir) = entry.info.override_path
                && let Some(install) = world.get_resource::<Install>()
            {
                install.0.remove_override_folder(&mod_id, override_dir);
            }
            if let Some(mut registry) = world.get_resource_mut::<ModRegistry>() {
                registry.unregister(&mod_id);
            }
        }
        // Remove all previous-generation WASM systems from `Update` cleanly.
        if world.get_resource::<Schedules>().is_some_and(|s| s.contains(Update)) {
            world.schedule_scope(Update, |world, schedule| {
                let _ =
                    schedule.remove_systems_in_set(WasmModSystemsSet, world, ScheduleCleanupPolicy::RemoveSystemsOnly);
            });
        }
    }
}

/// Synchronous [`CommandGate`] bridge forwarding command enqueue checks to a WASM mod's optional
/// `paragon:modding/command-gate-guest::on-command-gate` export.
struct WasmCommandGate {
    mod_id: String,
    instance: Arc<Mutex<WasmInstanceInner>>,
    enabled: Arc<AtomicBool>,
    fuel_per_call: u64,
}

impl CommandGate for WasmCommandGate {
    fn on_command(
        &self,
        world: &ParagonWorld,
        tables: &dyn Data,
        object: u32,
        command: &CommandData,
        source: CommandSource,
    ) -> CommandDecision {
        // Fast atomic exit: zero 2DA lookups, zero mutex locks, and zero WASM calls when idle/disabled.
        if !self.enabled.load(Ordering::Relaxed) {
            return CommandDecision::Allow;
        }
        let ability = if command.kind == paragon_types::constants::command::USE_ABILITY {
            command
                .ints
                .first()
                .copied()
                .map(|ab| ability_info_to_wit(&ability_info_with_data(world, tables, object, ab)))
        } else {
            None
        };
        let ranged = if command.kind == paragon_types::constants::command::ATTACK {
            paragon_core::game::items::equipment::has_ranged_weapon(world, tables, object)
        } else {
            false
        };
        let target = command.objects.first().copied().unwrap_or(0);
        let target_location = command.vectors.first().copied().map(vec3_to_wit);
        let wait_seconds = if command.kind == paragon_types::constants::command::WAIT {
            command.ints.first().copied().unwrap_or(0).max(0) as f32 / 1000.0
        } else {
            0.0
        };
        let approach = if command.kind == paragon_types::constants::command::ATTACK && target != 0 {
            Some(attack_approach_to_wit(attack_approach_with_data(
                world, tables, true, object, target,
            )))
        } else {
            None
        };
        let req = types::CommandGateRequest {
            object,
            command_kind: command.kind,
            source: command_source_to_wit(source),
            ability,
            ranged,
            target,
            target_location,
            wait_seconds,
            approach,
        };

        let mut guard = self.instance.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.faulted.is_some() {
            return CommandDecision::Allow;
        }
        let _ = guard.store.set_fuel(self.fuel_per_call);
        let WasmInstanceInner {
            store, command_gate, ..
        } = &mut *guard;
        let Some(gate_bindings) = command_gate.as_ref() else {
            return CommandDecision::Allow;
        };
        match gate_bindings
            .paragon_modding_command_gate_guest()
            .call_on_command_gate(store, &req)
        {
            Ok(decision) => command_decision_from_wit(decision),
            Err(err) => {
                let msg = format!("trap during on_command_gate: {err:#}");
                bevy_log::error!("[mod:{}] {msg}", self.mod_id);
                guard.faulted = Some(msg);
                CommandDecision::Allow
            }
        }
    }
}

/// Synchronous [`EffectGate`] bridge forwarding effect application checks to a WASM mod's optional
/// `paragon:modding/effect-gate-guest::on-effect-apply` export.
struct WasmEffectGate {
    mod_id: String,
    instance: Arc<Mutex<WasmInstanceInner>>,
    enabled: Arc<AtomicBool>,
    fuel_per_call: u64,
}

impl EffectGate for WasmEffectGate {
    fn on_effect(&self, _world: &ParagonWorld, _tables: &dyn Data, holder: u32, effect: &EffectData) -> EffectDecision {
        // Fast atomic exit: zero mutex locks and zero WASM calls when idle/disabled.
        if !self.enabled.load(Ordering::Relaxed) {
            return EffectDecision::Allow;
        }
        let req = types::EffectGateRequest {
            holder,
            creator: effect.creator,
            effect_type: effect.kind,
            duration_type: effect.duration_type,
            duration_secs: effect.duration_ms as f32 / 1000.0,
            ability_id: effect.ability,
            amount: effect.script.floats().first().copied().unwrap_or(0.0),
            param_int: effect.script.ints().first().copied().unwrap_or(0),
        };

        let mut guard = self.instance.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.faulted.is_some() {
            return EffectDecision::Allow;
        }
        let _ = guard.store.set_fuel(self.fuel_per_call);
        let WasmInstanceInner { store, effect_gate, .. } = &mut *guard;
        let Some(gate_bindings) = effect_gate.as_ref() else {
            return EffectDecision::Allow;
        };
        match gate_bindings
            .paragon_modding_effect_gate_guest()
            .call_on_effect_apply(store, req)
        {
            Ok(decision) => effect_decision_from_wit(decision),
            Err(err) => {
                let msg = format!("trap during on_effect_apply: {err:#}");
                bevy_log::error!("[mod:{}] {msg}", self.mod_id);
                guard.faulted = Some(msg);
                EffectDecision::Allow
            }
        }
    }
}

/// Releases every host override, Scaleform movie/handler, modal keymap, option section, hook, and spawned entity owned by `mod_id`.
pub(crate) fn cleanup_mod_resources(world: &mut World, mod_id: &str, owned: &OwnedModHandles) {
    if let Some(mut hooks) = world.get_resource_mut::<ModHooks>() {
        if owned.has_command_gate {
            hooks.remove_command_gate(mod_id);
        }
        if owned.has_effect_gate {
            hooks.remove_effect_gate(mod_id);
        }
        if owned.set_damage_scale {
            hooks.set_damage_scale_factor(mod_id, 1.0);
        }
        if owned.suppressed_script_pause {
            hooks.set_suppress_script_pause(mod_id, false);
        }
    }
    if owned.held_effects
        && let Some(mut clocks) = world.get_resource_mut::<EffectClockControl>()
    {
        clocks.set_held(false);
    }
    if let Some(mut cam) = world.get_resource_mut::<ModCameraDirector>() {
        cam.release_for(mod_id);
    }
    if let Some(mut hud) = world.get_resource_mut::<ModHudOverrides>() {
        hud.set_hide_hud(mod_id, false);
        hud.set_suppress_pause_indicator(mod_id, false);
    }
    if let Some(mut gate) = world.get_resource_mut::<ModPauseGate>() {
        gate.set_intercept(mod_id, false);
    }
    if let Some(mut speed) = world.get_resource_mut::<ModSpeedOverride>() {
        speed.set_for(mod_id, 0, None);
    }
    if let Some(mut opts) = world.get_resource_mut::<ModOptionsRegistry>() {
        for km in &owned.active_keymaps {
            opts.set_keymap_active(km.clone(), false);
        }
        if owned.registered_options {
            opts.remove_section(mod_id);
        }
    }
    if let Some(sf) = world.get_resource::<ModScaleform>() {
        for movie in &owned.movies {
            sf.unregister_movie(movie);
        }
        for swf in &owned.child_swfs {
            sf.remove_child_swf(swf);
        }
        for (parent, clip) in &owned.child_loads {
            sf.remove_child_load(parent, clip);
        }
        for id in &owned.external_handler_ids {
            sf.remove_external_handler(id);
        }
        for id in &owned.fscommand_handler_ids {
            sf.remove_fscommand_handler(id);
        }
    }
}
