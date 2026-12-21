//! First-class non-exclusive [`bevy_ecs::system::System`] wrapper for WASM mod systems.
//!
//! Each system registered by a WASM mod during `init()` becomes a real Bevy system returning
//! [`SystemAccess::Shared`] with ONLY the exact `ComponentId` / resource accesses resolved from
//! its declared reflected type paths and capabilities, so Bevy's multi-threaded `Update` executor
//! runs it in parallel with non-conflicting engine and mod systems (zero `&mut World` barriers).

use std::any::TypeId;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use bevy_ecs::change_detection::{CheckChangeTicks, Tick};
use bevy_ecs::component::ComponentId;
use bevy_ecs::query::{FilteredAccess, FilteredAccessSet};
use bevy_ecs::reflect::{AppTypeRegistry, ReflectComponent, ReflectResource};
use bevy_ecs::schedule::SystemSet;
use bevy_ecs::system::{RunSystemError, System, SystemAccess, SystemStateFlags};
use bevy_ecs::world::unsafe_world_cell::UnsafeWorldCell;
use bevy_ecs::world::{CommandQueue, DeferredWorld, World};
use bevy_input::ButtonInput;
use bevy_input::keyboard::KeyCode;
use bevy_state::state::State;
use paragon_core::modding::{EffectClockControl, ModHooks};
use paragon_core::world::properties::set::CreatureProperties;
use paragon_core::world::state::object_table::Objects;
use paragon_plugin::actions::ModActions;
use paragon_plugin::camera::ModCameraDirector;
use paragon_plugin::combat::ModTables;
use paragon_plugin::gui::ModScaleform;
use paragon_plugin::hooks::{ModHudOverrides, ModPauseGate, ModSaveLifecycle, ModSpeedOverride};
use paragon_plugin::options::{ModCoSave, ModOptionsRegistry};
use paragon_plugin::world_draw::ModWorldDraw;
use paragon_types::GameMode;

use crate::abi::types::{self, CapabilityFlags as Cap, SystemRunCondition as Cond};
use crate::ecs::{HostEngineAdapter, ModComponents, ModSharedResources, WasmEventInbox, WasmInputFrame};
use crate::host::{RegisteredWasmSystem, with_parallel_world};
use crate::reflect_ecs::{ModReflectPolicy, is_custom_mod_type, resolve_type_registration};
use crate::runtime::{WasmInstanceInner, cleanup_mod_resources};

/// Schedule tag applied to all dynamically installed WASM mod systems and their support snapshotters
/// so hot-reload cleanly removes the previous generation from `Update`.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WasmModSystemsSet;

/// Resolved Bevy `ComponentId` / capability access set built once during [`WasmBevySystem::initialize`].
/// Every host call inside parallel `Update` execution validates against this exact set before
/// dereferencing `UnsafeWorldCell`.
#[derive(Clone, Debug, Default)]
pub struct ResolvedSystemAccess {
    pub read_resources: BTreeMap<TypeId, ComponentId>,
    pub write_resources: BTreeMap<TypeId, ComponentId>,
    pub read_components: BTreeMap<TypeId, ComponentId>,
    pub write_components: BTreeMap<TypeId, ComponentId>,
    pub read_custom_resources: BTreeSet<String>,
    pub write_custom_resources: BTreeSet<String>,
    pub read_custom_components: BTreeSet<String>,
    pub write_custom_components: BTreeSet<String>,
    pub capabilities: types::CapabilityFlags,
    /// True when the system declared `CapabilityFlags::COMBAT_QUERY`, granting non-exclusive read-only
    /// `&World` access (`set.read_all()`) while routing all host writes through deferred `CommandQueue`.
    pub world_read_all: bool,
}

impl ResolvedSystemAccess {
    pub fn can_read_resource(&self, type_id: TypeId) -> Option<ComponentId> {
        self.write_resources
            .get(&type_id)
            .or_else(|| self.read_resources.get(&type_id))
            .copied()
    }

    pub fn can_write_resource(&self, type_id: TypeId) -> Option<ComponentId> {
        self.write_resources.get(&type_id).copied()
    }

    pub fn can_read_component(&self, type_id: TypeId) -> Option<ComponentId> {
        self.write_components
            .get(&type_id)
            .or_else(|| self.read_components.get(&type_id))
            .copied()
    }

    pub fn can_write_component(&self, type_id: TypeId) -> Option<ComponentId> {
        self.write_components.get(&type_id).copied()
    }

    pub fn can_read_custom_resource(&self, key: &str) -> bool {
        self.write_custom_resources.contains(key)
            || self.read_custom_resources.contains(key)
            || self.write_custom_resources.contains("*")
            || self.read_custom_resources.contains("*")
    }

    pub fn can_write_custom_resource(&self, key: &str) -> bool {
        self.write_custom_resources.contains(key) || self.write_custom_resources.contains("*")
    }

    pub fn can_read_custom_component(&self, key: &str) -> bool {
        self.write_custom_components.contains(key)
            || self.read_custom_components.contains(key)
            || self.write_custom_components.contains("*")
            || self.read_custom_components.contains("*")
    }

    pub fn can_write_custom_component(&self, key: &str) -> bool {
        self.write_custom_components.contains(key) || self.write_custom_components.contains("*")
    }

    pub fn has_mod_components_read(&self) -> bool {
        !self.read_custom_components.is_empty() || !self.write_custom_components.is_empty()
    }
}

/// Non-exclusive parallel Bevy [`System`] executing one named WASM mod system.
pub struct WasmBevySystem {
    mod_id: String,
    spec: RegisteredWasmSystem,
    debug_name: String,
    resolved: Arc<ResolvedSystemAccess>,
    instance: Arc<Mutex<WasmInstanceInner>>,
    fuel_per_call: u64,
    active: Arc<AtomicBool>,
    commands: CommandQueue,
    last_run: Tick,
}

impl WasmBevySystem {
    pub(crate) fn new(
        mod_id: String,
        spec: RegisteredWasmSystem,
        instance: Arc<Mutex<WasmInstanceInner>>,
        fuel_per_call: u64,
        active: Arc<AtomicBool>,
    ) -> Self {
        let debug_name = format!("wasm::{mod_id}::{}", spec.name);
        Self {
            mod_id,
            spec,
            debug_name,
            resolved: Arc::new(ResolvedSystemAccess::default()),
            instance,
            fuel_per_call,
            active,
            commands: CommandQueue::default(),
            last_run: Tick::new(0),
        }
    }

    pub fn spec(&self) -> &RegisteredWasmSystem {
        &self.spec
    }

    pub fn resolved_access(&self) -> &ResolvedSystemAccess {
        &self.resolved
    }
}

/// Resolves a [`RegisteredWasmSystem`]'s declared reflected type paths and capabilities against
/// `AppTypeRegistry` and `ModReflectPolicy`, returning the exact Bevy [`FilteredAccessSet`]
/// and runtime validation table.
pub(crate) fn resolve_and_build_access(
    world: &mut World,
    mod_id: &str,
    spec: &RegisteredWasmSystem,
) -> (ResolvedSystemAccess, FilteredAccessSet) {
    let world_read_all = spec.capabilities.contains(Cap::COMBAT_QUERY);
    let mut resolved = ResolvedSystemAccess {
        capabilities: spec.capabilities,
        world_read_all,
        ..ResolvedSystemAccess::default()
    };
    let mut set = FilteredAccessSet::default();
    if world_read_all {
        // Non-exclusive read-only access to the full World (runs in parallel with all other readers).
        // All writes during this system execute via deferred `CommandQueue` so no mutable World borrow occurs.
        set.read_all();
        // Still resolve declared read-only reflected resource/component IDs for host validation.
        // Direct in-place writes (`write_resources`/`write_components`) are disallowed under `set.read_all()`;
        // capability writes (`ACTIONS`, `HOOKS`, `SCALEFORM`, etc.) automatically defer through `CommandQueue`.
        let registry_arc = world.get_resource_or_init::<AppTypeRegistry>().0.clone();
        for path in &spec.read_resources {
            if is_custom_mod_type(path) {
                resolved.read_custom_resources.insert(path.clone());
                continue;
            }
            let lookup = {
                let registry = registry_arc.read();
                resolve_type_registration(&registry, path).and_then(|reg| {
                    reg.data::<ReflectResource>()?;
                    reg.data::<ReflectComponent>().cloned().map(|rc| (reg.type_id(), rc))
                })
            };
            if let Some((type_id, reflect_comp)) = lookup {
                let comp_id = reflect_comp.register_component(world);
                resolved.read_resources.insert(type_id, comp_id);
            }
        }
        for path in &spec.write_resources {
            bevy_log::warn!(
                "[mod:{mod_id}] system {:?} declared write_resource({path:?}) alongside COMBAT_QUERY; direct ECS writes are disabled in read-all systems",
                spec.name
            );
        }
        for path in &spec.read_components {
            if is_custom_mod_type(path) {
                resolved.read_custom_components.insert(path.clone());
                continue;
            }
            let lookup = {
                let registry = registry_arc.read();
                resolve_type_registration(&registry, path)
                    .and_then(|reg| reg.data::<ReflectComponent>().cloned().map(|rc| (reg.type_id(), rc)))
            };
            if let Some((type_id, reflect_comp)) = lookup {
                let comp_id = reflect_comp.register_component(world);
                resolved.read_components.insert(type_id, comp_id);
            }
        }
        for path in &spec.write_components {
            bevy_log::warn!(
                "[mod:{mod_id}] system {:?} declared write_component({path:?}) alongside COMBAT_QUERY; direct ECS writes are disabled in read-all systems",
                spec.name
            );
        }
        if spec.capabilities.contains(Cap::INPUT) {
            let frame_id = world.register_component::<WasmInputFrame>();
            resolved.read_resources.insert(TypeId::of::<WasmInputFrame>(), frame_id);
        }
        return (resolved, set);
    }
    let mut comp_filter = FilteredAccess::default();
    let mut has_comp_access = false;

    // Reflection metadata & write policy are always read-only during `Update`.
    let atr_id = world.register_component::<AppTypeRegistry>();
    set.add_resource_read(atr_id);
    let policy_id = world.register_component::<ModReflectPolicy>();
    set.add_resource_read(policy_id);

    let registry_arc = world.get_resource_or_init::<AppTypeRegistry>().0.clone();
    let policy = world.get_resource_or_init::<ModReflectPolicy>().clone();

    // 1. Declared resource reads.
    for path in &spec.read_resources {
        if is_custom_mod_type(path) {
            resolved.read_custom_resources.insert(path.clone());
            continue;
        }
        let lookup = {
            let registry = registry_arc.read();
            resolve_type_registration(&registry, path).and_then(|reg| {
                reg.data::<ReflectResource>()?;
                reg.data::<ReflectComponent>().cloned().map(|rc| (reg.type_id(), rc))
            })
        };
        if let Some((type_id, reflect_comp)) = lookup {
            let comp_id = reflect_comp.register_component(world);
            set.add_resource_read(comp_id);
            resolved.read_resources.insert(type_id, comp_id);
        } else {
            bevy_log::warn!(
                "[mod:{mod_id}] system {:?} declared read_resource({path:?}), which is not a registered reflected Resource",
                spec.name
            );
        }
    }

    // 2. Declared resource writes.
    for path in &spec.write_resources {
        if is_custom_mod_type(path) {
            resolved.write_custom_resources.insert(path.clone());
            continue;
        }
        let lookup = {
            let registry = registry_arc.read();
            resolve_type_registration(&registry, path).and_then(|reg| {
                reg.data::<ReflectResource>()?;
                reg.data::<ReflectComponent>().cloned().map(|rc| (reg.type_id(), rc))
            })
        };
        if let Some((type_id, reflect_comp)) = lookup {
            if policy.is_resource_writable(type_id) {
                let comp_id = reflect_comp.register_component(world);
                set.add_resource_write(comp_id);
                resolved.write_resources.insert(type_id, comp_id);
            } else {
                bevy_log::warn!(
                    "[mod:{mod_id}] system {:?} requested write_resource({path:?}), which is read-only by policy",
                    spec.name
                );
            }
        } else {
            bevy_log::warn!(
                "[mod:{mod_id}] system {:?} declared write_resource({path:?}), which is not a registered reflected Resource",
                spec.name
            );
        }
    }

    // 3. Declared component reads.
    for path in &spec.read_components {
        if is_custom_mod_type(path) {
            resolved.read_custom_components.insert(path.clone());
            continue;
        }
        let lookup = {
            let registry = registry_arc.read();
            resolve_type_registration(&registry, path)
                .and_then(|reg| reg.data::<ReflectComponent>().cloned().map(|rc| (reg.type_id(), rc)))
        };
        if let Some((type_id, reflect_comp)) = lookup {
            let comp_id = reflect_comp.register_component(world);
            comp_filter.add_read(comp_id);
            has_comp_access = true;
            resolved.read_components.insert(type_id, comp_id);
        } else {
            bevy_log::warn!(
                "[mod:{mod_id}] system {:?} declared read_component({path:?}), which is not a registered reflected Component",
                spec.name
            );
        }
    }

    // 4. Declared component writes.
    for path in &spec.write_components {
        if is_custom_mod_type(path) {
            resolved.write_custom_components.insert(path.clone());
            continue;
        }
        let lookup = {
            let registry = registry_arc.read();
            resolve_type_registration(&registry, path)
                .and_then(|reg| reg.data::<ReflectComponent>().cloned().map(|rc| (reg.type_id(), rc)))
        };
        if let Some((type_id, reflect_comp)) = lookup {
            let comp_id = reflect_comp.register_component(world);
            if policy.is_component_writable(type_id, world.components()) {
                comp_filter.add_write(comp_id);
                has_comp_access = true;
                resolved.write_components.insert(type_id, comp_id);
            } else {
                bevy_log::warn!(
                    "[mod:{mod_id}] system {:?} requested write_component({path:?}), which is read-only or immutable",
                    spec.name
                );
            }
        } else {
            bevy_log::warn!(
                "[mod:{mod_id}] system {:?} declared write_component({path:?}), which is not a registered reflected Component",
                spec.name
            );
        }
    }

    // Custom mod storage accesses.
    if !resolved.write_custom_resources.is_empty() {
        let id = world.register_component::<ModSharedResources>();
        set.add_resource_write(id);
    } else if !resolved.read_custom_resources.is_empty() {
        let id = world.register_component::<ModSharedResources>();
        set.add_resource_read(id);
    }

    if !resolved.write_custom_components.is_empty() {
        let id = world.register_component::<ModComponents>();
        comp_filter.add_write(id);
        has_comp_access = true;
    } else if !resolved.read_custom_components.is_empty() {
        let id = world.register_component::<ModComponents>();
        comp_filter.add_read(id);
        has_comp_access = true;
    }

    // Run-condition resource reads.
    if spec.condition.contains(Cond::EXPLORE_OR_COMBAT) {
        let id = world.register_component::<State<GameMode>>();
        set.add_resource_read(id);
    }
    if spec.condition.contains(Cond::ON_SAVE_CAPTURE) || spec.condition.contains(Cond::ON_SAVE_RESTORE) {
        let id = world.register_component::<ModSaveLifecycle>();
        set.add_resource_read(id);
    }

    // Non-reflected host capabilities & conflict coordinators.
    let caps = spec.capabilities;
    if caps.contains(Cap::INPUT) {
        let frame_id = world.register_component::<WasmInputFrame>();
        set.add_resource_read(frame_id);
        resolved.read_resources.insert(TypeId::of::<WasmInputFrame>(), frame_id);
        let keys_id = world.register_component::<ButtonInput<KeyCode>>();
        set.add_resource_read(keys_id);
        let adapter_id = world.register_component::<HostEngineAdapter>();
        set.add_resource_read(adapter_id);
        if let Some(adapter) = world.get_resource::<HostEngineAdapter>().cloned() {
            adapter.0.declare_input_access(world, &mut set);
        }
    }
    if caps.contains(Cap::OBJECTS) {
        let objs_id = world.register_component::<Objects>();
        set.add_resource_read(objs_id);
        let props_id = world.register_component::<CreatureProperties>();
        comp_filter.add_read(props_id);
        has_comp_access = true;
    }
    if caps.contains(Cap::TABLES) {
        let id = world.register_component::<ModTables>();
        set.add_resource_read(id);
    }
    if caps.contains(Cap::EVENTS) {
        let id = world.register_component::<WasmEventInbox>();
        set.add_resource_read(id);
    }
    if caps.contains(Cap::OPTIONS_WRITE) {
        let opts_id = world.register_component::<ModOptionsRegistry>();
        set.add_resource_write(opts_id);
        let cosave_id = world.register_component::<ModCoSave>();
        set.add_resource_write(cosave_id);
    } else if caps.contains(Cap::OPTIONS_READ) {
        let opts_id = world.register_component::<ModOptionsRegistry>();
        set.add_resource_read(opts_id);
        let cosave_id = world.register_component::<ModCoSave>();
        set.add_resource_read(cosave_id);
    }
    if caps.contains(Cap::CAMERA_DIRECTOR) {
        let id = world.register_component::<ModCameraDirector>();
        set.add_resource_write(id);
    }
    if caps.contains(Cap::HUD) {
        let hud_id = world.register_component::<ModHudOverrides>();
        set.add_resource_write(hud_id);
        let gate_id = world.register_component::<ModPauseGate>();
        set.add_resource_write(gate_id);
        let speed_id = world.register_component::<ModSpeedOverride>();
        set.add_resource_write(speed_id);
    }
    if caps.contains(Cap::ACTIONS) {
        let id = world.register_component::<ModActions>();
        set.add_resource_write(id);
        let adapter_id = world.register_component::<HostEngineAdapter>();
        set.add_resource_read(adapter_id);
    }
    if caps.contains(Cap::WORLD_DRAW) {
        let id = world.register_component::<ModWorldDraw>();
        set.add_resource_write(id);
    }
    if caps.contains(Cap::SCALEFORM) {
        // `ModScaleform` uses internal `Arc<Mutex<...>>`, so shared `Res` read suffices.
        let id = world.register_component::<ModScaleform>();
        set.add_resource_read(id);
    }
    if caps.contains(Cap::HOOKS) {
        let hooks_id = world.register_component::<ModHooks>();
        set.add_resource_write(hooks_id);
        let clocks_id = world.register_component::<EffectClockControl>();
        set.add_resource_write(clocks_id);
    }

    if has_comp_access {
        set.add(comp_filter);
    }
    (resolved, set)
}

fn condition_matches_cell(world: UnsafeWorldCell<'_>, condition: types::SystemRunCondition) -> bool {
    if condition == Cond::empty() || condition.contains(Cond::ALWAYS) {
        return true;
    }
    if condition.contains(Cond::EXPLORE_OR_COMBAT) {
        // SAFETY: `resolve_and_build_access` registered `State<GameMode>` read whenever `EXPLORE_OR_COMBAT` is set.
        let in_mode =
            unsafe { world.get_resource::<State<GameMode>>() }.is_some_and(|m| m.get().is_explore_or_combat());
        if !in_mode {
            return false;
        }
    }
    if condition.contains(Cond::ON_SAVE_CAPTURE) {
        // SAFETY: `resolve_and_build_access` registered `ModSaveLifecycle` read whenever `ON_SAVE_CAPTURE` is set.
        let capturing = unsafe { world.get_resource::<ModSaveLifecycle>() }.is_some_and(|l| l.capturing);
        if !capturing {
            return false;
        }
    }
    if condition.contains(Cond::ON_SAVE_RESTORE) {
        // SAFETY: `resolve_and_build_access` registered `ModSaveLifecycle` read whenever `ON_SAVE_RESTORE` is set.
        let restoring = unsafe { world.get_resource::<ModSaveLifecycle>() }.is_some_and(|l| l.restoring);
        if !restoring {
            return false;
        }
    }
    true
}

impl System for WasmBevySystem {
    type In = ();
    type Out = ();

    fn name(&self) -> bevy_utils::prelude::DebugName {
        Cow::<str>::Owned(self.debug_name.clone()).into()
    }

    fn flags(&self) -> SystemStateFlags {
        SystemStateFlags::DEFERRED
    }

    unsafe fn run_unsafe(&mut self, _input: (), world: UnsafeWorldCell) -> Result<(), RunSystemError> {
        if !self.active.load(Ordering::Relaxed) {
            return Ok(());
        }
        if !condition_matches_cell(world, self.spec.condition) {
            return Ok(());
        }

        let mut guard = self.instance.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.faulted.is_some() {
            let owned = std::mem::take(&mut guard.store.data_mut().owned);
            let mod_id = self.mod_id.clone();
            self.active.store(false, Ordering::Relaxed);
            self.commands.push(move |world: &mut World| {
                cleanup_mod_resources(world, &mod_id, &owned);
            });
            return Ok(());
        }

        let _ = guard.store.set_fuel(self.fuel_per_call);
        let WasmInstanceInner { store, bindings, .. } = &mut *guard;
        let call_res = with_parallel_world(
            store,
            world,
            Arc::clone(&self.resolved),
            &mut self.commands,
            &self.spec.name,
            |store| bindings.paragon_modding_guest().call_run_system(store, &self.spec.name),
        );

        if let Err(err) = call_res {
            let reason = format!("trap in system {:?}: {err:#}", self.spec.name);
            bevy_log::error!("[mod:{}] {reason} — disabling mod and releasing overrides", self.mod_id);
            guard.faulted = Some(reason);
            let owned = std::mem::take(&mut guard.store.data_mut().owned);
            let mod_id = self.mod_id.clone();
            self.active.store(false, Ordering::Relaxed);
            self.commands.push(move |world: &mut World| {
                cleanup_mod_resources(world, &mod_id, &owned);
            });
        }
        self.last_run = world.change_tick();
        Ok(())
    }

    fn apply_deferred(&mut self, world: &mut World) {
        self.commands.apply(world);
    }

    fn queue_deferred(&mut self, mut world: DeferredWorld) {
        world.commands().append(&mut self.commands);
    }

    fn initialize(&mut self, world: &mut World) -> SystemAccess {
        let (resolved, access_set) = resolve_and_build_access(world, &self.mod_id, &self.spec);
        self.resolved = Arc::new(resolved);
        SystemAccess::Shared(access_set)
    }

    fn check_change_tick(&mut self, check: CheckChangeTicks) {
        self.last_run.check_tick(check);
    }

    fn get_last_run(&self) -> Tick {
        self.last_run
    }

    fn set_last_run(&mut self, last_run: Tick) {
        self.last_run = last_run;
    }
}
