//! WIT host trait implementations backed by either one-time `init()` `&mut World` access or
//! parallel non-exclusive Bevy `UnsafeWorldCell` + `ResolvedSystemAccess` + deferred `CommandQueue`.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy_ecs::component::Mutable;
use bevy_ecs::entity::Entity;
use bevy_ecs::reflect::{AppTypeRegistry, ReflectComponent, ReflectResource};
use bevy_ecs::resource::Resource;
use bevy_ecs::world::unsafe_world_cell::UnsafeWorldCell;
use bevy_ecs::world::{CommandQueue, World};
use bevy_input::ButtonInput;
use bevy_input::keyboard::KeyCode;
use bevy_reflect::ReflectFromPtr;
use paragon_core::modding::{EffectClockControl, ModHooks};
use paragon_core::world::World as ParagonWorld;
use paragon_core::world::properties::PropertyValue;
use paragon_core::world::properties::set::CreatureProperties;
use paragon_core::world::state::object_table::Objects;
use paragon_plugin::actions::ModActions;
use paragon_plugin::camera::{FreeCameraPose, ModCameraDirector};
use paragon_plugin::combat::{self as plugin_combat, ModTables};
use paragon_plugin::gui::{Install, ModMovieSpec, ModScaleform};
use paragon_plugin::hooks::{ModHudOverrides, ModPauseGate, ModSpeedOverride};
use paragon_plugin::options::{ModCoSave, ModOptionsRegistry, parse_key_code};
use paragon_plugin::world_draw::ModWorldDraw;
use wasmtime_wasi::{ResourceTable, WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView};

use crate::abi::{
    attack_approach_to_wit, color_from_wit, decal_kind_from_wit, host_actions, host_assets, host_camera, host_combat,
    host_ecs, host_events, host_hooks, host_hud, host_log, host_options, host_remote, host_scaleform, host_schedule,
    host_world_draw, option_section_from_wit, scaleform_scale_mode_from_wit, scaleform_value_from_wit, types,
    vec3_from_wit, vec3_to_wit,
};
use crate::ecs::{HostEngineAdapter, ModComponents, ModOwnedEntity, ModSharedResources, WasmEventInbox};
use crate::paths::resolve_sandboxed_mod_file;
use crate::reflect_ecs::{
    ModReflectPolicy, apply_field_patch, describe_type_schema, deserialize_reflect, is_custom_mod_type, list_ecs_types,
    patch_json_field, resolve_type_registration, serialize_reflect,
};
use crate::system::ResolvedSystemAccess;

use types::CapabilityFlags as Cap;

/// One ECS system registered by a WASM mod during `init()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegisteredWasmSystem {
    pub name: String,
    pub stage: types::ModStage,
    pub condition: types::SystemRunCondition,
    pub read_resources: Vec<String>,
    pub write_resources: Vec<String>,
    pub read_components: Vec<String>,
    pub write_components: Vec<String>,
    pub capabilities: types::CapabilityFlags,
}

/// One remote / MCP tool registered by a WASM mod via `host-remote::register-tool`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteToolDescriptor {
    pub mod_id: String,
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
    pub read_only: bool,
}

/// Subscription to Scaleform `ExternalInterface` or `fscommand` calls declared by a WASM mod.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrefixSubscription {
    pub prefix: String,
    pub priority: i32,
}

/// Records all host resources owned by a WASM mod so fault isolation and hot-reload can clean them up cleanly.
#[derive(Default, Debug)]
pub struct OwnedModHandles {
    pub movies: BTreeSet<String>,
    pub child_swfs: BTreeSet<String>,
    pub child_loads: BTreeSet<(String, String)>,
    pub external_handler_ids: BTreeSet<String>,
    pub fscommand_handler_ids: BTreeSet<String>,
    pub active_keymaps: BTreeSet<String>,
    pub registered_options: bool,
    pub external_subscriptions: Vec<PrefixSubscription>,
    pub fscommand_subscriptions: Vec<PrefixSubscription>,
    pub command_gate_priority: Option<i32>,
    pub has_command_gate: bool,
    pub set_damage_scale: bool,
    pub suppressed_script_pause: bool,
    pub held_effects: bool,
}

/// Active world-access context bound onto [`WasmModStoreData`] for the duration of one synchronous host-to-guest call.
pub(crate) enum ScopedExecution {
    /// One-time `init()` / `Startup` execution before the parallel frame loop begins.
    Exclusive(NonNull<World>),
    /// Parallel non-exclusive Bevy `Update` execution.
    ///
    /// Every read/write checks `resolved` before dereferencing `world_cell`, matching the exact
    /// `FilteredAccessSet` returned by `WasmBevySystem::initialize`.
    Parallel {
        world_cell: UnsafeWorldCell<'static>,
        resolved: Arc<ResolvedSystemAccess>,
        commands: NonNull<CommandQueue>,
        system_name: String,
    },
}

/// Per-instance Wasmtime `Store` state for a loaded WASM mod.
pub struct WasmModStoreData {
    pub mod_id: String,
    pub mod_root: PathBuf,
    pub game_locale: String,
    pub wasi: WasiCtx,
    pub table: ResourceTable,
    pub(crate) execution: Option<ScopedExecution>,
    pub(crate) registered_systems: Vec<RegisteredWasmSystem>,
    pub(crate) remote_tools: Vec<RemoteToolDescriptor>,
    pub(crate) owned: OwnedModHandles,
    pub(crate) command_gate_enabled: Arc<AtomicBool>,
}

// SAFETY: `WasmModStoreData` is owned inside a `Mutex<WasmInstanceInner>` and `execution` is only
// ever populated for the synchronous duration of one `System::run_unsafe` or `init()` call on the
// executing thread, and cleared unconditionally before returning or unwinding.
unsafe impl Send for WasmModStoreData {}

impl WasmModStoreData {
    pub fn new(mod_id: String, mod_root: PathBuf, game_locale: String) -> Self {
        let wasi = WasiCtxBuilder::new().build();
        Self {
            mod_id,
            mod_root,
            game_locale,
            wasi,
            table: ResourceTable::new(),
            execution: None,
            registered_systems: Vec::new(),
            remote_tools: Vec::new(),
            owned: OwnedModHandles::default(),
            command_gate_enabled: Arc::new(AtomicBool::new(true)),
        }
    }

    fn require_capability(&self, required: types::CapabilityFlags, op: &str) -> bool {
        match &self.execution {
            Some(ScopedExecution::Exclusive(_)) => true,
            Some(ScopedExecution::Parallel {
                resolved, system_name, ..
            }) => {
                if resolved.capabilities.contains(required) {
                    true
                } else {
                    bevy_log::warn!(
                        "[mod:{}] system {system_name:?} called {op} without declaring required capability ({required:?})",
                        self.mod_id
                    );
                    false
                }
            }
            None => false,
        }
    }

    fn read_capability_resource<R: Resource, T>(
        &self,
        required: types::CapabilityFlags,
        op: &str,
        f: impl FnOnce(&R) -> T,
    ) -> Option<T> {
        if !self.require_capability(required, op) {
            return None;
        }
        match &self.execution {
            Some(ScopedExecution::Exclusive(ptr)) => {
                // SAFETY: Exclusive borrow held for the synchronous duration of `with_scoped_world`.
                let world = unsafe { ptr.as_ref() };
                world.get_resource::<R>().map(f)
            }
            Some(ScopedExecution::Parallel { world_cell, .. }) => {
                // SAFETY: `required` was verified in `resolved.capabilities`, matching `FilteredAccessSet`.
                unsafe { world_cell.get_resource::<R>() }.map(f)
            }
            None => None,
        }
    }

    fn write_capability_resource<R: Resource<Mutability = Mutable>>(
        &mut self,
        required: types::CapabilityFlags,
        op: &str,
        f: impl FnOnce(&mut R) + Send + 'static,
    ) {
        if !self.require_capability(required, op) {
            return;
        }
        match &mut self.execution {
            Some(ScopedExecution::Exclusive(ptr)) => {
                // SAFETY: Exclusive borrow held for the synchronous duration of `with_scoped_world`.
                let world = unsafe { ptr.as_mut() };
                if let Some(mut r) = world.get_resource_mut::<R>() {
                    f(&mut r);
                }
            }
            Some(ScopedExecution::Parallel {
                world_cell,
                resolved,
                commands,
                ..
            }) => {
                if resolved.world_read_all {
                    // System declared `COMBAT_QUERY` (`set.read_all()`); route mutations through `CommandQueue`
                    // so we never create a mutable alias alongside `&World`.
                    // SAFETY: `commands` points to this system's private `CommandQueue`.
                    let queue = unsafe { commands.as_mut() };
                    queue.push(move |world: &mut World| {
                        if let Some(mut r) = world.get_resource_mut::<R>() {
                            f(&mut r);
                        }
                    });
                } else {
                    // SAFETY: `required` was verified in `resolved.capabilities`, which registered a write
                    // access in `WasmBevySystem::initialize`, and single-threaded WASM prevents re-entrancy.
                    if let Some(mut r) = unsafe { world_cell.get_resource_mut::<R>() } {
                        f(&mut r);
                    }
                }
            }
            None => {}
        }
    }

    /// Runs a read-only closure against `&World` when executing exclusively or inside a `COMBAT_QUERY`
    /// system (`set.read_all()`).
    fn read_world<T>(&self, required: types::CapabilityFlags, op: &str, f: impl FnOnce(&World) -> T) -> Option<T> {
        if !self.require_capability(required, op) {
            return None;
        }
        match &self.execution {
            Some(ScopedExecution::Exclusive(ptr)) => {
                // SAFETY: Exclusive borrow held for the synchronous duration of `with_scoped_world`.
                Some(f(unsafe { ptr.as_ref() }))
            }
            Some(ScopedExecution::Parallel {
                world_cell, resolved, ..
            }) if resolved.world_read_all => {
                // SAFETY: `resolved.world_read_all` means `FilteredAccessSet::read_all()` was registered
                // and all writes are deferred to `CommandQueue`, so read-only `&World` is sound.
                Some(f(unsafe { world_cell.world() }))
            }
            _ => None,
        }
    }

    fn push_command(
        &mut self,
        required: types::CapabilityFlags,
        op: &str,
        cmd: impl FnOnce(&mut World) + Send + 'static,
    ) {
        if !self.require_capability(required, op) {
            return;
        }
        match &mut self.execution {
            Some(ScopedExecution::Exclusive(ptr)) => {
                // SAFETY: Exclusive borrow held during `init()`/`Startup`; apply immediately.
                let world = unsafe { ptr.as_mut() };
                cmd(world);
            }
            Some(ScopedExecution::Parallel { commands, .. }) => {
                // SAFETY: `commands` points to this system's private `CommandQueue` for the
                // synchronous duration of `with_parallel_world`.
                let queue = unsafe { commands.as_mut() };
                queue.push(cmd);
            }
            None => {}
        }
    }

    /// Returns a read-only `UnsafeWorldCell` unconditionally (safe for metadata like `AppTypeRegistry`,
    /// `ModReflectPolicy`, `Components`, `Archetypes` which are always registered read-only).
    fn metadata_world_cell(&self) -> Option<UnsafeWorldCell<'_>> {
        match &self.execution {
            Some(ScopedExecution::Exclusive(ptr)) => {
                // SAFETY: Exclusive borrow held for the duration of `with_scoped_world`.
                Some(unsafe { ptr.as_ref().as_unsafe_world_cell_readonly() })
            }
            Some(ScopedExecution::Parallel { world_cell, .. }) => Some(*world_cell),
            None => None,
        }
    }

    fn world_cell_with_cap(&self, required: types::CapabilityFlags, op: &str) -> Option<UnsafeWorldCell<'_>> {
        if !self.require_capability(required, op) {
            return None;
        }
        self.metadata_world_cell()
    }
}

impl WasiView for WasmModStoreData {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

/// Runs `f` during one-time `init()` / `Startup` with exclusive `&mut World`, clearing the pointer unconditionally.
pub(crate) fn with_scoped_world<R>(
    store: &mut wasmtime::Store<WasmModStoreData>,
    world: &mut World,
    f: impl FnOnce(&mut wasmtime::Store<WasmModStoreData>) -> R,
) -> R {
    store.data_mut().execution = Some(ScopedExecution::Exclusive(NonNull::from(world)));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(store)));
    store.data_mut().execution = None;
    match result {
        Ok(value) => value,
        Err(payload) => std::panic::resume_unwind(payload),
    }
}

/// Runs `f` inside a parallel non-exclusive Bevy `System::run_unsafe` call using `UnsafeWorldCell` + `CommandQueue`,
/// clearing the scoped pointers unconditionally on return or unwind.
pub(crate) fn with_parallel_world<R>(
    store: &mut wasmtime::Store<WasmModStoreData>,
    world_cell: UnsafeWorldCell<'_>,
    resolved: Arc<ResolvedSystemAccess>,
    commands: &mut CommandQueue,
    system_name: &str,
    f: impl FnOnce(&mut wasmtime::Store<WasmModStoreData>) -> R,
) -> R {
    // SAFETY: Lifetime erasure of `UnsafeWorldCell<'_>` is strictly bounded to this function call;
    // `execution` is unconditionally cleared to `None` before returning or resuming any unwind.
    let erased_cell: UnsafeWorldCell<'static> = unsafe { std::mem::transmute(world_cell) };
    store.data_mut().execution = Some(ScopedExecution::Parallel {
        world_cell: erased_cell,
        resolved,
        commands: NonNull::from(commands),
        system_name: system_name.to_owned(),
    });
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(store)));
    store.data_mut().execution = None;
    match result {
        Ok(value) => value,
        Err(payload) => std::panic::resume_unwind(payload),
    }
}

// ---------------------------------------------------------------------------
// WIT Host Interface Implementations
// ---------------------------------------------------------------------------

impl types::Host for WasmModStoreData {}

impl host_log::Host for WasmModStoreData {
    fn log(&mut self, level: types::LogLevel, message: String) {
        let id = &self.mod_id;
        match level {
            types::LogLevel::Trace => bevy_log::trace!("[mod:{id}] {message}"),
            types::LogLevel::Debug => bevy_log::debug!("[mod:{id}] {message}"),
            types::LogLevel::Info => bevy_log::info!("[mod:{id}] {message}"),
            types::LogLevel::Warn => bevy_log::warn!("[mod:{id}] {message}"),
            types::LogLevel::Error => bevy_log::error!("[mod:{id}] {message}"),
        }
    }
}

impl host_schedule::Host for WasmModStoreData {
    fn register_system(&mut self, spec: types::SystemSpec) {
        let entry = RegisteredWasmSystem {
            name: spec.name,
            stage: spec.stage,
            condition: spec.condition,
            read_resources: spec.read_resources,
            write_resources: spec.write_resources,
            read_components: spec.read_components,
            write_components: spec.write_components,
            capabilities: spec.capabilities,
        };
        if let Some(existing) = self
            .registered_systems
            .iter_mut()
            .find(|s| s.name == entry.name && s.stage == entry.stage)
        {
            *existing = entry;
        } else {
            self.registered_systems.push(entry);
        }
    }
}

impl host_ecs::Host for WasmModStoreData {
    fn list_types(&mut self) -> Vec<String> {
        let Some(cell) = self.metadata_world_cell() else {
            return Vec::new();
        };
        // SAFETY: `AppTypeRegistry` is always registered read-only in `WasmBevySystem::initialize`.
        let Some(atr) = (unsafe { cell.get_resource::<AppTypeRegistry>() }) else {
            return Vec::new();
        };
        let registry = atr.read();
        list_ecs_types(&registry)
    }

    fn describe_type(&mut self, type_path: String) -> Option<String> {
        let cell = self.metadata_world_cell()?;
        // SAFETY: `AppTypeRegistry` and `ModReflectPolicy` are always registered read-only.
        let atr = unsafe { cell.get_resource::<AppTypeRegistry>() }?;
        let policy = unsafe { cell.get_resource::<ModReflectPolicy>() }
            .cloned()
            .unwrap_or_default();
        let registry = atr.read();
        let reg = resolve_type_registration(&registry, &type_path)?;
        Some(describe_type_schema(reg, &policy, cell.components()))
    }

    fn entity_from_object(&mut self, object_id: u32) -> Option<u64> {
        self.read_capability_resource::<Objects, _>(Cap::OBJECTS, "entity_from_object", |objs| {
            objs.entity(object_id).map(Entity::to_bits)
        })
        .flatten()
    }

    fn get_creature_property(&mut self, object_id: u32, property_id: i32) -> Option<types::PropertyValues> {
        let cell = self.world_cell_with_cap(Cap::OBJECTS, "get_creature_property")?;
        // SAFETY: `Cap::OBJECTS` registers `Objects` resource read and `CreatureProperties` component read.
        let entity = unsafe { cell.get_resource::<Objects>() }?.entity(object_id)?;
        let entity_cell = cell.get_entity(entity).ok()?;
        let props = unsafe { entity_cell.get::<CreatureProperties>() }?;
        Some(types::PropertyValues {
            base: props.value(property_id, PropertyValue::Base),
            modifier: props.value(property_id, PropertyValue::Modifier),
            total: props.value(property_id, PropertyValue::Total),
            current: props.value(property_id, PropertyValue::Current),
        })
    }

    fn spawn_entity(&mut self) -> u64 {
        if !self.require_capability(Cap::COMMANDS, "spawn_entity") {
            return 0;
        }
        let mod_id = self.mod_id.clone();
        match &mut self.execution {
            Some(ScopedExecution::Exclusive(ptr)) => {
                // SAFETY: Exclusive borrow held during `init()`/`Startup`.
                let world = unsafe { ptr.as_mut() };
                world
                    .spawn((ModOwnedEntity { mod_id }, ModComponents::default()))
                    .id()
                    .to_bits()
            }
            Some(ScopedExecution::Parallel {
                world_cell, commands, ..
            }) => {
                let entity = world_cell.entity_allocator().alloc();
                // SAFETY: `commands` points to this system's private `CommandQueue`.
                let queue = unsafe { commands.as_mut() };
                queue.push(move |world: &mut World| {
                    let _ = world.spawn_at(entity, (ModOwnedEntity { mod_id }, ModComponents::default()));
                });
                entity.to_bits()
            }
            None => 0,
        }
    }

    fn despawn_entity(&mut self, entity_id: u64) -> bool {
        if !self.require_capability(Cap::COMMANDS, "despawn_entity") {
            return false;
        }
        let entity = Entity::from_bits(entity_id);
        let mod_id = self.mod_id.clone();
        match &mut self.execution {
            Some(ScopedExecution::Exclusive(ptr)) => {
                // SAFETY: Exclusive borrow held during `init()`/`Startup`.
                let world = unsafe { ptr.as_mut() };
                let owned = world
                    .get::<ModOwnedEntity>(entity)
                    .is_some_and(|owner| owner.mod_id == mod_id);
                owned && world.despawn(entity)
            }
            Some(ScopedExecution::Parallel { commands, .. }) => {
                // SAFETY: `commands` points to this system's private `CommandQueue`.
                let queue = unsafe { commands.as_mut() };
                queue.push(move |world: &mut World| {
                    let owned = world
                        .get::<ModOwnedEntity>(entity)
                        .is_some_and(|owner| owner.mod_id == mod_id);
                    if owned {
                        let _ = world.despawn(entity);
                    }
                });
                true
            }
            None => false,
        }
    }

    fn query(&mut self, with_types: Vec<String>, without_types: Vec<String>) -> Vec<u64> {
        let Some(cell) = self.metadata_world_cell() else {
            return Vec::new();
        };

        let mut with_native = Vec::new();
        let mut with_custom = Vec::new();
        let mut without_native = Vec::new();
        let mut without_custom = Vec::new();

        // SAFETY: `AppTypeRegistry` is always registered read-only.
        let atr = unsafe { cell.get_resource::<AppTypeRegistry>() };
        let registry_guard = atr.map(|r| r.read());

        for name in &with_types {
            if is_custom_mod_type(name) {
                with_custom.push(name.as_str());
            } else {
                let Some(registry) = registry_guard.as_deref() else {
                    return Vec::new();
                };
                let Some(reg) = resolve_type_registration(registry, name) else {
                    return Vec::new();
                };
                let Some(comp_id) = cell.components().get_valid_id(reg.type_id()) else {
                    // Component type has never been spawned in this world yet -> zero matches.
                    return Vec::new();
                };
                with_native.push(comp_id);
            }
        }
        for name in &without_types {
            if is_custom_mod_type(name) {
                without_custom.push(name.as_str());
            } else if let Some(registry) = registry_guard.as_deref()
                && let Some(reg) = resolve_type_registration(registry, name)
                && let Some(comp_id) = cell.components().get_valid_id(reg.type_id())
            {
                without_native.push(comp_id);
            }
        }
        drop(registry_guard);

        let need_custom = !with_custom.is_empty() || !without_custom.is_empty();
        if need_custom
            && let Some(ScopedExecution::Parallel {
                resolved, system_name, ..
            }) = &self.execution
            && !resolved.has_mod_components_read()
        {
            bevy_log::warn!(
                "[mod:{}] system {system_name:?} queried custom mod components without declaring read_components/write_components for them",
                self.mod_id
            );
            return Vec::new();
        }

        let id_custom = cell.components().component_id::<ModComponents>();
        let mut results = Vec::new();
        for archetype in cell.archetypes().iter() {
            if archetype.is_empty() {
                continue;
            }
            if !with_native.iter().all(|&id| archetype.contains(id)) {
                continue;
            }
            if without_native.iter().any(|&id| archetype.contains(id)) {
                continue;
            }
            if !with_custom.is_empty() && !id_custom.is_some_and(|id| archetype.contains(id)) {
                continue;
            }
            for arch_entity in archetype.entities() {
                let entity = arch_entity.id();
                if need_custom {
                    let custom = cell
                        .get_entity(entity)
                        .ok()
                        // SAFETY: `has_mod_components_read` verified above whenever `need_custom` is true.
                        .and_then(|ec| unsafe { ec.get::<ModComponents>() });
                    if !with_custom.is_empty() {
                        let Some(c) = custom else {
                            continue;
                        };
                        if !with_custom.iter().all(|name| c.contains(name)) {
                            continue;
                        }
                    }
                    if !without_custom.is_empty()
                        && let Some(c) = custom
                        && without_custom.iter().any(|name| c.contains(name))
                    {
                        continue;
                    }
                }
                results.push(entity.to_bits());
            }
        }
        results
    }

    fn get_component(&mut self, entity_id: u64, type_path: String) -> Option<String> {
        let entity = Entity::from_bits(entity_id);
        if is_custom_mod_type(&type_path) {
            return match &self.execution {
                Some(ScopedExecution::Exclusive(ptr)) => {
                    // SAFETY: Exclusive borrow held during `init()`/`Startup`.
                    let world = unsafe { ptr.as_ref() };
                    world
                        .get::<ModComponents>(entity)
                        .and_then(|c| c.get(&type_path))
                        .map(ToOwned::to_owned)
                }
                Some(ScopedExecution::Parallel {
                    world_cell,
                    resolved,
                    system_name,
                    ..
                }) => {
                    if !resolved.can_read_custom_component(&type_path) {
                        bevy_log::warn!(
                            "[mod:{}] system {system_name:?} called get_component({type_path:?}) without declaring it",
                            self.mod_id
                        );
                        return None;
                    }
                    let ec = world_cell.get_entity(entity).ok()?;
                    // SAFETY: `resolved.can_read_custom_component` ensures `ModComponents` read/write in `FilteredAccessSet`.
                    unsafe { ec.get::<ModComponents>() }
                        .and_then(|c| c.get(&type_path))
                        .map(ToOwned::to_owned)
                }
                None => None,
            };
        }

        let cell = self.metadata_world_cell()?;
        // SAFETY: `AppTypeRegistry` is always registered read-only.
        let atr = unsafe { cell.get_resource::<AppTypeRegistry>() }?;
        let registry = atr.read();
        let reg = resolve_type_registration(&registry, &type_path)?;
        let type_id = reg.type_id();
        let reflect_from_ptr = reg.data::<ReflectFromPtr>()?;

        let comp_id = match &self.execution {
            Some(ScopedExecution::Exclusive(_)) => cell.components().get_valid_id(type_id)?,
            Some(ScopedExecution::Parallel {
                resolved, system_name, ..
            }) => {
                let Some(id) = resolved.can_read_component(type_id) else {
                    bevy_log::warn!(
                        "[mod:{}] system {system_name:?} called get_component({type_path:?}) without declaring read_components/write_components",
                        self.mod_id
                    );
                    return None;
                };
                id
            }
            None => return None,
        };

        let entity_cell = cell.get_entity(entity).ok()?;
        // SAFETY: Exclusive borrow or `resolved.can_read_component(type_id)` verified above.
        let ptr = unsafe { entity_cell.get_by_id(comp_id) }?;
        // SAFETY: `comp_id` corresponds to `type_id` == `reflect_from_ptr.type_id()`.
        let reflect = unsafe { reflect_from_ptr.ptr_as_reflect(ptr) };
        serialize_reflect(reflect, &registry).ok()
    }

    fn set_component(&mut self, entity_id: u64, type_path: String, json: String) -> Result<(), String> {
        let entity = Entity::from_bits(entity_id);
        if is_custom_mod_type(&type_path) {
            return match &mut self.execution {
                Some(ScopedExecution::Exclusive(ptr)) => {
                    // SAFETY: Exclusive borrow held during `init()`/`Startup`.
                    let world = unsafe { ptr.as_mut() };
                    let Ok(mut entity_mut) = world.get_entity_mut(entity) else {
                        return Err(format!("entity {entity_id} does not exist"));
                    };
                    if let Some(mut comps) = entity_mut.get_mut::<ModComponents>() {
                        comps.set(type_path, json);
                    } else {
                        let mut comps = ModComponents::default();
                        comps.set(type_path, json);
                        entity_mut.insert(comps);
                    }
                    Ok(())
                }
                Some(ScopedExecution::Parallel {
                    world_cell,
                    resolved,
                    commands,
                    ..
                }) => {
                    let allowed_write = resolved.can_write_custom_component(&type_path);
                    let allowed_cmd = resolved.capabilities.contains(Cap::COMMANDS);
                    if !allowed_write && !allowed_cmd {
                        return Err(format!(
                            "system did not declare write_components({type_path:?}) or COMMANDS capability"
                        ));
                    }
                    // If the entity already exists and has `ModComponents`, update immediately in-place when write access is held.
                    if allowed_write
                        && let Ok(ec) = world_cell.get_entity(entity)
                        // SAFETY: `allowed_write` guarantees `ModComponents` write access in `FilteredAccessSet`.
                        && let Some(mut comps) = unsafe { ec.get_mut::<ModComponents>() }
                    {
                        comps.set(type_path, json);
                        return Ok(());
                    }
                    // Otherwise (newly spawned entity or missing `ModComponents`), attach via deferred `CommandQueue`.
                    // SAFETY: `commands` points to this system's private `CommandQueue`.
                    let queue = unsafe { commands.as_mut() };
                    queue.push(move |world: &mut World| {
                        if let Ok(mut entity_mut) = world.get_entity_mut(entity) {
                            if let Some(mut comps) = entity_mut.get_mut::<ModComponents>() {
                                comps.set(type_path, json);
                            } else {
                                let mut comps = ModComponents::default();
                                comps.set(type_path, json);
                                entity_mut.insert(comps);
                            }
                        }
                    });
                    Ok(())
                }
                None => Err("no active ECS execution context".to_owned()),
            };
        }

        // Native reflected Bevy component.
        match &mut self.execution {
            Some(ScopedExecution::Exclusive(ptr)) => {
                // SAFETY: Exclusive borrow held during `init()`/`Startup`.
                let world = unsafe { ptr.as_mut() };
                let atr = world
                    .get_resource::<AppTypeRegistry>()
                    .cloned()
                    .ok_or_else(|| "AppTypeRegistry not available".to_owned())?;
                let policy = world.get_resource::<ModReflectPolicy>().cloned().unwrap_or_default();
                let registry = atr.read();
                let reg = resolve_type_registration(&registry, &type_path)
                    .ok_or_else(|| format!("unknown reflected type {type_path:?}"))?;
                let type_id = reg.type_id();
                if !policy.is_component_writable(type_id, world.components()) {
                    return Err(format!("component {type_path:?} is read-only or immutable"));
                }
                let reflect_comp = reg
                    .data::<ReflectComponent>()
                    .cloned()
                    .ok_or_else(|| format!("type {type_path:?} is not a reflected Component"))?;
                let reflect_from_ptr = reg
                    .data::<ReflectFromPtr>()
                    .cloned()
                    .ok_or_else(|| format!("type {type_path:?} lacks ReflectFromPtr"))?;
                let partial = deserialize_reflect(&json, reg, &registry)?;
                let comp_id = world.components().get_valid_id(type_id);
                if let Some(comp_id) = comp_id
                    && let Some(mut mut_untyped) = world.get_mut_by_id(entity, comp_id)
                {
                    // SAFETY: `comp_id` matches `type_id`.
                    let reflect_mut = unsafe { reflect_from_ptr.ptr_as_reflect_mut(mut_untyped.as_mut()) };
                    return reflect_mut
                        .try_apply(partial.as_ref())
                        .map_err(|e| format!("failed to apply {type_path:?}: {e}"));
                }
                let Ok(mut entity_mut) = world.get_entity_mut(entity) else {
                    return Err(format!("entity {entity_id} does not exist"));
                };
                reflect_comp.insert(&mut entity_mut, partial.as_ref(), &registry);
                Ok(())
            }
            Some(ScopedExecution::Parallel {
                world_cell,
                resolved,
                commands,
                ..
            }) => {
                // SAFETY: `AppTypeRegistry` and `ModReflectPolicy` are always registered read-only.
                let atr = unsafe { world_cell.get_resource::<AppTypeRegistry>() }
                    .ok_or_else(|| "AppTypeRegistry not available".to_owned())?;
                let policy = unsafe { world_cell.get_resource::<ModReflectPolicy>() }
                    .cloned()
                    .unwrap_or_default();
                let registry = atr.read();
                let reg = resolve_type_registration(&registry, &type_path)
                    .ok_or_else(|| format!("unknown reflected type {type_path:?}"))?;
                let type_id = reg.type_id();
                if !policy.is_component_writable(type_id, world_cell.components()) {
                    return Err(format!("component {type_path:?} is read-only or immutable"));
                }
                let reflect_from_ptr = reg
                    .data::<ReflectFromPtr>()
                    .cloned()
                    .ok_or_else(|| format!("type {type_path:?} lacks ReflectFromPtr"))?;
                let reflect_comp = reg
                    .data::<ReflectComponent>()
                    .cloned()
                    .ok_or_else(|| format!("type {type_path:?} is not a reflected Component"))?;
                let partial = deserialize_reflect(&json, reg, &registry)?;

                if let Some(comp_id) = resolved.can_write_component(type_id)
                    && let Ok(ec) = world_cell.get_entity(entity)
                    // SAFETY: `resolved.can_write_component(type_id)` verified write access in `FilteredAccessSet`.
                    && let Ok(mut mut_untyped) = unsafe { ec.get_mut_by_id(comp_id) }
                {
                    let reflect_mut = unsafe { reflect_from_ptr.ptr_as_reflect_mut(mut_untyped.as_mut()) };
                    return reflect_mut
                        .try_apply(partial.as_ref())
                        .map_err(|e| format!("failed to apply {type_path:?}: {e}"));
                }

                // Entity does not currently hold this component -> insert via deferred `CommandQueue`.
                if !resolved.capabilities.contains(Cap::COMMANDS) {
                    return Err(format!(
                        "system did not declare write_components({type_path:?}) or COMMANDS capability"
                    ));
                }
                // SAFETY: `commands` points to this system's private `CommandQueue`.
                let queue = unsafe { commands.as_mut() };
                queue.push(move |world: &mut World| {
                    let Some(atr) = world.get_resource::<AppTypeRegistry>().cloned() else {
                        return;
                    };
                    let registry = atr.read();
                    if let Ok(mut entity_mut) = world.get_entity_mut(entity) {
                        reflect_comp.insert(&mut entity_mut, partial.as_ref(), &registry);
                    }
                });
                Ok(())
            }
            None => Err("no active ECS execution context".to_owned()),
        }
    }

    fn patch_component(
        &mut self,
        entity_id: u64,
        type_path: String,
        field_path: String,
        json: String,
    ) -> Result<(), String> {
        let entity = Entity::from_bits(entity_id);
        if is_custom_mod_type(&type_path) {
            return match &mut self.execution {
                Some(ScopedExecution::Exclusive(ptr)) => {
                    // SAFETY: Exclusive borrow held during `init()`/`Startup`.
                    let world = unsafe { ptr.as_mut() };
                    let mut comps = world
                        .get_mut::<ModComponents>(entity)
                        .ok_or_else(|| format!("entity {entity_id} has no custom component {type_path:?}"))?;
                    let existing = comps
                        .get(&type_path)
                        .ok_or_else(|| format!("entity {entity_id} has no custom component {type_path:?}"))?;
                    let patched = patch_json_field(existing, &field_path, &json)?;
                    comps.set(type_path, patched);
                    Ok(())
                }
                Some(ScopedExecution::Parallel {
                    world_cell, resolved, ..
                }) => {
                    if !resolved.can_write_custom_component(&type_path) {
                        return Err(format!("system did not declare write_components({type_path:?})"));
                    }
                    let ec = world_cell
                        .get_entity(entity)
                        .map_err(|_| format!("entity {entity_id} does not exist"))?;
                    // SAFETY: `can_write_custom_component` guarantees `ModComponents` write in `FilteredAccessSet`.
                    let mut comps = unsafe { ec.get_mut::<ModComponents>() }
                        .ok_or_else(|| format!("entity {entity_id} has no custom component {type_path:?}"))?;
                    let existing = comps
                        .get(&type_path)
                        .ok_or_else(|| format!("entity {entity_id} has no custom component {type_path:?}"))?;
                    let patched = patch_json_field(existing, &field_path, &json)?;
                    comps.set(type_path, patched);
                    Ok(())
                }
                None => Err("no active ECS execution context".to_owned()),
            };
        }

        // Native reflected Bevy component patch.
        match &mut self.execution {
            Some(ScopedExecution::Exclusive(ptr)) => {
                // SAFETY: Exclusive borrow held during `init()`/`Startup`.
                let world = unsafe { ptr.as_mut() };
                let atr = world
                    .get_resource::<AppTypeRegistry>()
                    .cloned()
                    .ok_or_else(|| "AppTypeRegistry not available".to_owned())?;
                let policy = world.get_resource::<ModReflectPolicy>().cloned().unwrap_or_default();
                let registry = atr.read();
                let reg = resolve_type_registration(&registry, &type_path)
                    .ok_or_else(|| format!("unknown reflected type {type_path:?}"))?;
                let type_id = reg.type_id();
                if !policy.is_component_writable(type_id, world.components()) {
                    return Err(format!("component {type_path:?} is read-only or immutable"));
                }
                let reflect_from_ptr = reg
                    .data::<ReflectFromPtr>()
                    .ok_or_else(|| format!("type {type_path:?} lacks ReflectFromPtr"))?;
                let comp_id = world
                    .components()
                    .get_valid_id(type_id)
                    .ok_or_else(|| format!("component {type_path:?} not present in world"))?;
                let mut mut_untyped = world
                    .get_mut_by_id(entity, comp_id)
                    .ok_or_else(|| format!("entity {entity_id} does not have component {type_path:?}"))?;
                // SAFETY: `comp_id` matches `type_id`.
                let reflect_mut = unsafe { reflect_from_ptr.ptr_as_reflect_mut(mut_untyped.as_mut()) };
                apply_field_patch(reflect_mut, &field_path, &json, &registry)
            }
            Some(ScopedExecution::Parallel {
                world_cell, resolved, ..
            }) => {
                // SAFETY: `AppTypeRegistry` and `ModReflectPolicy` are always registered read-only.
                let atr = unsafe { world_cell.get_resource::<AppTypeRegistry>() }
                    .ok_or_else(|| "AppTypeRegistry not available".to_owned())?;
                let policy = unsafe { world_cell.get_resource::<ModReflectPolicy>() }
                    .cloned()
                    .unwrap_or_default();
                let registry = atr.read();
                let reg = resolve_type_registration(&registry, &type_path)
                    .ok_or_else(|| format!("unknown reflected type {type_path:?}"))?;
                let type_id = reg.type_id();
                if !policy.is_component_writable(type_id, world_cell.components()) {
                    return Err(format!("component {type_path:?} is read-only or immutable"));
                }
                let comp_id = resolved
                    .can_write_component(type_id)
                    .ok_or_else(|| format!("system did not declare write_components({type_path:?})"))?;
                let reflect_from_ptr = reg
                    .data::<ReflectFromPtr>()
                    .ok_or_else(|| format!("type {type_path:?} lacks ReflectFromPtr"))?;
                let ec = world_cell
                    .get_entity(entity)
                    .map_err(|_| format!("entity {entity_id} does not exist"))?;
                // SAFETY: `resolved.can_write_component(type_id)` guarantees exclusive write access.
                let mut mut_untyped = unsafe { ec.get_mut_by_id(comp_id) }
                    .map_err(|_| format!("entity {entity_id} does not have mutable component {type_path:?}"))?;
                let reflect_mut = unsafe { reflect_from_ptr.ptr_as_reflect_mut(mut_untyped.as_mut()) };
                apply_field_patch(reflect_mut, &field_path, &json, &registry)
            }
            None => Err("no active ECS execution context".to_owned()),
        }
    }

    fn remove_component(&mut self, entity_id: u64, type_path: String) -> bool {
        let entity = Entity::from_bits(entity_id);
        if is_custom_mod_type(&type_path) {
            return match &mut self.execution {
                Some(ScopedExecution::Exclusive(ptr)) => {
                    // SAFETY: Exclusive borrow held during `init()`/`Startup`.
                    let world = unsafe { ptr.as_mut() };
                    world
                        .get_mut::<ModComponents>(entity)
                        .is_some_and(|mut c| c.remove(&type_path))
                }
                Some(ScopedExecution::Parallel {
                    world_cell,
                    resolved,
                    commands,
                    ..
                }) => {
                    if resolved.can_write_custom_component(&type_path)
                        && let Ok(ec) = world_cell.get_entity(entity)
                        // SAFETY: `can_write_custom_component` guarantees `ModComponents` write access.
                        && let Some(mut c) = unsafe { ec.get_mut::<ModComponents>() }
                    {
                        return c.remove(&type_path);
                    }
                    if !resolved.capabilities.contains(Cap::COMMANDS) {
                        return false;
                    }
                    // SAFETY: `commands` points to this system's private `CommandQueue`.
                    let queue = unsafe { commands.as_mut() };
                    queue.push(move |world: &mut World| {
                        if let Some(mut c) = world.get_mut::<ModComponents>(entity) {
                            c.remove(&type_path);
                        }
                    });
                    true
                }
                None => false,
            };
        }

        // Native reflected component removal (requires writable policy + COMMANDS in parallel).
        match &mut self.execution {
            Some(ScopedExecution::Exclusive(ptr)) => {
                // SAFETY: Exclusive borrow held during `init()`/`Startup`.
                let world = unsafe { ptr.as_mut() };
                let Some(atr) = world.get_resource::<AppTypeRegistry>().cloned() else {
                    return false;
                };
                let policy = world.get_resource::<ModReflectPolicy>().cloned().unwrap_or_default();
                let reflect_comp = {
                    let registry = atr.read();
                    let Some(reg) = resolve_type_registration(&registry, &type_path) else {
                        return false;
                    };
                    if !policy.is_component_writable(reg.type_id(), world.components()) {
                        return false;
                    }
                    reg.data::<ReflectComponent>().cloned()
                };
                let Some(reflect_comp) = reflect_comp else {
                    return false;
                };
                let Ok(mut entity_mut) = world.get_entity_mut(entity) else {
                    return false;
                };
                reflect_comp.remove(&mut entity_mut);
                true
            }
            Some(ScopedExecution::Parallel {
                world_cell,
                resolved,
                commands,
                ..
            }) => {
                if !resolved.capabilities.contains(Cap::COMMANDS) {
                    return false;
                }
                // SAFETY: `AppTypeRegistry` and `ModReflectPolicy` are always registered read-only.
                let Some(atr) = (unsafe { world_cell.get_resource::<AppTypeRegistry>() }) else {
                    return false;
                };
                let policy = unsafe { world_cell.get_resource::<ModReflectPolicy>() }
                    .cloned()
                    .unwrap_or_default();
                let reflect_comp = {
                    let registry = atr.read();
                    let Some(reg) = resolve_type_registration(&registry, &type_path) else {
                        return false;
                    };
                    if !policy.is_component_writable(reg.type_id(), world_cell.components()) {
                        return false;
                    }
                    reg.data::<ReflectComponent>().cloned()
                };
                let Some(reflect_comp) = reflect_comp else {
                    return false;
                };
                // SAFETY: `commands` points to this system's private `CommandQueue`.
                let queue = unsafe { commands.as_mut() };
                queue.push(move |world: &mut World| {
                    if let Ok(mut entity_mut) = world.get_entity_mut(entity) {
                        reflect_comp.remove(&mut entity_mut);
                    }
                });
                true
            }
            None => false,
        }
    }

    fn get_resource(&mut self, type_path: String) -> Option<String> {
        if is_custom_mod_type(&type_path) {
            return match &self.execution {
                Some(ScopedExecution::Exclusive(ptr)) => {
                    // SAFETY: Exclusive borrow held during `init()`/`Startup`.
                    unsafe { ptr.as_ref() }
                        .get_resource::<ModSharedResources>()
                        .and_then(|r| r.get(&type_path))
                        .map(ToOwned::to_owned)
                }
                Some(ScopedExecution::Parallel {
                    world_cell,
                    resolved,
                    system_name,
                    ..
                }) => {
                    if !resolved.can_read_custom_resource(&type_path) {
                        bevy_log::warn!(
                            "[mod:{}] system {system_name:?} called get_resource({type_path:?}) without declaring it",
                            self.mod_id
                        );
                        return None;
                    }
                    // SAFETY: `can_read_custom_resource` guarantees `ModSharedResources` read/write access.
                    unsafe { world_cell.get_resource::<ModSharedResources>() }
                        .and_then(|r| r.get(&type_path))
                        .map(ToOwned::to_owned)
                }
                None => None,
            };
        }

        let cell = self.metadata_world_cell()?;
        // SAFETY: `AppTypeRegistry` is always registered read-only.
        let atr = unsafe { cell.get_resource::<AppTypeRegistry>() }?;
        let registry = atr.read();
        let reg = resolve_type_registration(&registry, &type_path)?;
        reg.data::<ReflectResource>()?;
        let type_id = reg.type_id();
        let reflect_from_ptr = reg.data::<ReflectFromPtr>()?;

        let comp_id = match &self.execution {
            Some(ScopedExecution::Exclusive(_)) => cell.components().get_valid_id(type_id)?,
            Some(ScopedExecution::Parallel {
                resolved, system_name, ..
            }) => {
                let Some(id) = resolved.can_read_resource(type_id) else {
                    bevy_log::warn!(
                        "[mod:{}] system {system_name:?} called get_resource({type_path:?}) without declaring read_resources/write_resources",
                        self.mod_id
                    );
                    return None;
                };
                id
            }
            None => return None,
        };

        // SAFETY: Exclusive borrow or `resolved.can_read_resource(type_id)` verified above.
        let ptr = unsafe { cell.get_resource_by_id(comp_id) }?;
        // SAFETY: `comp_id` matches `type_id` == `reflect_from_ptr.type_id()`.
        let reflect = unsafe { reflect_from_ptr.ptr_as_reflect(ptr) };
        serialize_reflect(reflect, &registry).ok()
    }

    fn set_resource(&mut self, type_path: String, json: String) -> Result<(), String> {
        if is_custom_mod_type(&type_path) {
            return match &mut self.execution {
                Some(ScopedExecution::Exclusive(ptr)) => {
                    // SAFETY: Exclusive borrow held during `init()`/`Startup`.
                    let world = unsafe { ptr.as_mut() };
                    world.get_resource_or_init::<ModSharedResources>().set(type_path, json);
                    Ok(())
                }
                Some(ScopedExecution::Parallel {
                    world_cell, resolved, ..
                }) => {
                    if !resolved.can_write_custom_resource(&type_path) {
                        return Err(format!("system did not declare write_resources({type_path:?})"));
                    }
                    // SAFETY: `can_write_custom_resource` guarantees `ModSharedResources` write access.
                    let mut res = unsafe { world_cell.get_resource_mut::<ModSharedResources>() }
                        .ok_or_else(|| "ModSharedResources not initialized".to_owned())?;
                    res.set(type_path, json);
                    Ok(())
                }
                None => Err("no active ECS execution context".to_owned()),
            };
        }

        // Native reflected resource (must be opted-in via `ModReflectPolicy::allow_resource_write`).
        match &mut self.execution {
            Some(ScopedExecution::Exclusive(ptr)) => {
                // SAFETY: Exclusive borrow held during `init()`/`Startup`.
                let world = unsafe { ptr.as_mut() };
                let atr = world
                    .get_resource::<AppTypeRegistry>()
                    .cloned()
                    .ok_or_else(|| "AppTypeRegistry not available".to_owned())?;
                let policy = world.get_resource::<ModReflectPolicy>().cloned().unwrap_or_default();
                let registry = atr.read();
                let reg = resolve_type_registration(&registry, &type_path)
                    .ok_or_else(|| format!("unknown reflected type {type_path:?}"))?;
                if reg.data::<ReflectResource>().is_none() {
                    return Err(format!("type {type_path:?} is not a reflected Resource"));
                }
                let type_id = reg.type_id();
                if !policy.is_resource_writable(type_id) {
                    return Err(format!("resource {type_path:?} is read-only"));
                }
                let reflect_from_ptr = reg
                    .data::<ReflectFromPtr>()
                    .ok_or_else(|| format!("type {type_path:?} lacks ReflectFromPtr"))?;
                let partial = deserialize_reflect(&json, reg, &registry)?;
                let comp_id = world
                    .components()
                    .get_valid_id(type_id)
                    .ok_or_else(|| format!("resource {type_path:?} does not exist in world"))?;
                let mut mut_untyped = world
                    .get_resource_mut_by_id(comp_id)
                    .ok_or_else(|| format!("resource {type_path:?} is not present in world"))?;
                let reflect_mut = unsafe { reflect_from_ptr.ptr_as_reflect_mut(mut_untyped.as_mut()) };
                reflect_mut
                    .try_apply(partial.as_ref())
                    .map_err(|e| format!("failed to apply resource {type_path:?}: {e}"))
            }
            Some(ScopedExecution::Parallel {
                world_cell, resolved, ..
            }) => {
                // SAFETY: `AppTypeRegistry` and `ModReflectPolicy` are always registered read-only.
                let atr = unsafe { world_cell.get_resource::<AppTypeRegistry>() }
                    .ok_or_else(|| "AppTypeRegistry not available".to_owned())?;
                let policy = unsafe { world_cell.get_resource::<ModReflectPolicy>() }
                    .cloned()
                    .unwrap_or_default();
                let registry = atr.read();
                let reg = resolve_type_registration(&registry, &type_path)
                    .ok_or_else(|| format!("unknown reflected type {type_path:?}"))?;
                if reg.data::<ReflectResource>().is_none() {
                    return Err(format!("type {type_path:?} is not a reflected Resource"));
                }
                let type_id = reg.type_id();
                if !policy.is_resource_writable(type_id) {
                    return Err(format!("resource {type_path:?} is read-only"));
                }
                let comp_id = resolved
                    .can_write_resource(type_id)
                    .ok_or_else(|| format!("system did not declare write_resources({type_path:?})"))?;
                let reflect_from_ptr = reg
                    .data::<ReflectFromPtr>()
                    .ok_or_else(|| format!("type {type_path:?} lacks ReflectFromPtr"))?;
                let partial = deserialize_reflect(&json, reg, &registry)?;
                // SAFETY: `resolved.can_write_resource(type_id)` verified exclusive resource write access.
                let mut mut_untyped = unsafe { world_cell.get_resource_mut_by_id(comp_id) }
                    .ok_or_else(|| format!("resource {type_path:?} is not present in world"))?;
                let reflect_mut = unsafe { reflect_from_ptr.ptr_as_reflect_mut(mut_untyped.as_mut()) };
                reflect_mut
                    .try_apply(partial.as_ref())
                    .map_err(|e| format!("failed to apply resource {type_path:?}: {e}"))
            }
            None => Err("no active ECS execution context".to_owned()),
        }
    }

    fn patch_resource(&mut self, type_path: String, field_path: String, json: String) -> Result<(), String> {
        if is_custom_mod_type(&type_path) {
            return match &mut self.execution {
                Some(ScopedExecution::Exclusive(ptr)) => {
                    // SAFETY: Exclusive borrow held during `init()`/`Startup`.
                    let world = unsafe { ptr.as_mut() };
                    let mut res = world
                        .get_resource_mut::<ModSharedResources>()
                        .ok_or_else(|| "ModSharedResources not initialized".to_owned())?;
                    let existing = res
                        .get(&type_path)
                        .ok_or_else(|| format!("custom resource {type_path:?} does not exist"))?;
                    let patched = patch_json_field(existing, &field_path, &json)?;
                    res.set(type_path, patched);
                    Ok(())
                }
                Some(ScopedExecution::Parallel {
                    world_cell, resolved, ..
                }) => {
                    if !resolved.can_write_custom_resource(&type_path) {
                        return Err(format!("system did not declare write_resources({type_path:?})"));
                    }
                    // SAFETY: `can_write_custom_resource` guarantees `ModSharedResources` write access.
                    let mut res = unsafe { world_cell.get_resource_mut::<ModSharedResources>() }
                        .ok_or_else(|| "ModSharedResources not initialized".to_owned())?;
                    let existing = res
                        .get(&type_path)
                        .ok_or_else(|| format!("custom resource {type_path:?} does not exist"))?;
                    let patched = patch_json_field(existing, &field_path, &json)?;
                    res.set(type_path, patched);
                    Ok(())
                }
                None => Err("no active ECS execution context".to_owned()),
            };
        }

        // Native reflected resource patch.
        match &mut self.execution {
            Some(ScopedExecution::Exclusive(ptr)) => {
                // SAFETY: Exclusive borrow held during `init()`/`Startup`.
                let world = unsafe { ptr.as_mut() };
                let atr = world
                    .get_resource::<AppTypeRegistry>()
                    .cloned()
                    .ok_or_else(|| "AppTypeRegistry not available".to_owned())?;
                let policy = world.get_resource::<ModReflectPolicy>().cloned().unwrap_or_default();
                let registry = atr.read();
                let reg = resolve_type_registration(&registry, &type_path)
                    .ok_or_else(|| format!("unknown reflected type {type_path:?}"))?;
                if reg.data::<ReflectResource>().is_none() {
                    return Err(format!("type {type_path:?} is not a reflected Resource"));
                }
                let type_id = reg.type_id();
                if !policy.is_resource_writable(type_id) {
                    return Err(format!("resource {type_path:?} is read-only"));
                }
                let reflect_from_ptr = reg
                    .data::<ReflectFromPtr>()
                    .ok_or_else(|| format!("type {type_path:?} lacks ReflectFromPtr"))?;
                let comp_id = world
                    .components()
                    .get_valid_id(type_id)
                    .ok_or_else(|| format!("resource {type_path:?} does not exist in world"))?;
                let mut mut_untyped = world
                    .get_resource_mut_by_id(comp_id)
                    .ok_or_else(|| format!("resource {type_path:?} is not present in world"))?;
                let reflect_mut = unsafe { reflect_from_ptr.ptr_as_reflect_mut(mut_untyped.as_mut()) };
                apply_field_patch(reflect_mut, &field_path, &json, &registry)
            }
            Some(ScopedExecution::Parallel {
                world_cell, resolved, ..
            }) => {
                // SAFETY: `AppTypeRegistry` and `ModReflectPolicy` are always registered read-only.
                let atr = unsafe { world_cell.get_resource::<AppTypeRegistry>() }
                    .ok_or_else(|| "AppTypeRegistry not available".to_owned())?;
                let policy = unsafe { world_cell.get_resource::<ModReflectPolicy>() }
                    .cloned()
                    .unwrap_or_default();
                let registry = atr.read();
                let reg = resolve_type_registration(&registry, &type_path)
                    .ok_or_else(|| format!("unknown reflected type {type_path:?}"))?;
                if reg.data::<ReflectResource>().is_none() {
                    return Err(format!("type {type_path:?} is not a reflected Resource"));
                }
                let type_id = reg.type_id();
                if !policy.is_resource_writable(type_id) {
                    return Err(format!("resource {type_path:?} is read-only"));
                }
                let comp_id = resolved
                    .can_write_resource(type_id)
                    .ok_or_else(|| format!("system did not declare write_resources({type_path:?})"))?;
                let reflect_from_ptr = reg
                    .data::<ReflectFromPtr>()
                    .ok_or_else(|| format!("type {type_path:?} lacks ReflectFromPtr"))?;
                // SAFETY: `resolved.can_write_resource(type_id)` verified exclusive resource write access.
                let mut mut_untyped = unsafe { world_cell.get_resource_mut_by_id(comp_id) }
                    .ok_or_else(|| format!("resource {type_path:?} is not present in world"))?;
                let reflect_mut = unsafe { reflect_from_ptr.ptr_as_reflect_mut(mut_untyped.as_mut()) };
                apply_field_patch(reflect_mut, &field_path, &json, &registry)
            }
            None => Err("no active ECS execution context".to_owned()),
        }
    }

    fn remove_resource(&mut self, type_path: String) -> bool {
        if !is_custom_mod_type(&type_path) {
            return false;
        }
        match &mut self.execution {
            Some(ScopedExecution::Exclusive(ptr)) => {
                // SAFETY: Exclusive borrow held during `init()`/`Startup`.
                unsafe { ptr.as_mut() }
                    .get_resource_mut::<ModSharedResources>()
                    .is_some_and(|mut r| r.remove(&type_path))
            }
            Some(ScopedExecution::Parallel {
                world_cell, resolved, ..
            }) => {
                if !resolved.can_write_custom_resource(&type_path) {
                    return false;
                }
                // SAFETY: `can_write_custom_resource` guarantees `ModSharedResources` write access.
                unsafe { world_cell.get_resource_mut::<ModSharedResources>() }.is_some_and(|mut r| r.remove(&type_path))
            }
            None => false,
        }
    }

    fn is_key_down(&mut self, key_name: String) -> bool {
        let Some(code) = parse_key_code(&key_name) else {
            return false;
        };
        self.read_capability_resource::<ButtonInput<KeyCode>, _>(Cap::INPUT, "is_key_down", |keys| keys.pressed(code))
            .unwrap_or(false)
    }

    fn is_action_down(&mut self, action: String) -> bool {
        let Some(cell) = self.world_cell_with_cap(Cap::INPUT, "is_action_down") else {
            return false;
        };
        // SAFETY: `Cap::INPUT` registers `HostEngineAdapter` and `declare_input_access`.
        unsafe { cell.get_resource::<HostEngineAdapter>() }
            .is_some_and(|adapter| unsafe { adapter.0.is_custom_action_down(cell, &action) })
    }

    fn m2da_int(&mut self, table_id: i32, column: String, row: i32, fallback_table: String) -> Option<i32> {
        self.read_capability_resource::<ModTables, _>(Cap::TABLES, "m2da_int", |t| {
            t.data()?.m2da_int(table_id, &column, row, &fallback_table)
        })
        .flatten()
    }

    fn m2da_float(&mut self, table_id: i32, column: String, row: i32, fallback_table: String) -> Option<f32> {
        self.read_capability_resource::<ModTables, _>(Cap::TABLES, "m2da_float", |t| {
            t.data()?.m2da_float(table_id, &column, row, &fallback_table)
        })
        .flatten()
    }

    fn m2da_string(&mut self, table_id: i32, column: String, row: i32, fallback_table: String) -> Option<String> {
        self.read_capability_resource::<ModTables, _>(Cap::TABLES, "m2da_string", |t| {
            t.data()?.m2da_string(table_id, &column, row, &fallback_table)
        })
        .flatten()
    }

    fn m2da_row_ids(&mut self, table_id: i32) -> Vec<i32> {
        self.read_capability_resource::<ModTables, _>(Cap::TABLES, "m2da_row_ids", |t| t.worksheet_rows(table_id))
            .unwrap_or_default()
    }

    fn talk_string(&mut self, strref: u32) -> Option<String> {
        self.read_capability_resource::<ModTables, _>(Cap::TABLES, "talk_string", |t| t.talk_string(strref))
            .flatten()
    }
}

impl host_camera::Host for WasmModStoreData {
    fn set_free_view(&mut self, priority: i32, pose: types::FreeCameraPose) {
        let mod_id = self.mod_id.clone();
        self.write_capability_resource::<ModCameraDirector>(Cap::CAMERA_DIRECTOR, "set_free_view", move |director| {
            director.set_free_view_for(
                mod_id,
                priority,
                FreeCameraPose {
                    eye: vec3_from_wit(pose.eye),
                    heading: pose.heading,
                    pitch: pose.pitch,
                    fov_degrees: pose.fov_degrees,
                    hold_cursor: pose.hold_cursor,
                },
            );
        });
    }

    fn focus_creature(&mut self, priority: i32, creature_id: u32) {
        let mod_id = self.mod_id.clone();
        self.write_capability_resource::<ModCameraDirector>(Cap::CAMERA_DIRECTOR, "focus_creature", move |director| {
            director.focus_creature_for(mod_id, priority, creature_id);
        });
    }

    fn pan_to(&mut self, priority: i32, position: types::Vec3) {
        let mod_id = self.mod_id.clone();
        self.write_capability_resource::<ModCameraDirector>(Cap::CAMERA_DIRECTOR, "pan_to", move |director| {
            director.pan_to_for(mod_id, priority, vec3_from_wit(position));
        });
    }

    fn release(&mut self) {
        let mod_id = self.mod_id.clone();
        self.write_capability_resource::<ModCameraDirector>(Cap::CAMERA_DIRECTOR, "release", move |director| {
            director.release_for(&mod_id);
        });
    }
}

impl host_hud::Host for WasmModStoreData {
    fn set_hide_hud(&mut self, hide: bool) {
        let mod_id = self.mod_id.clone();
        self.write_capability_resource::<ModHudOverrides>(Cap::HUD, "set_hide_hud", move |hud| {
            hud.set_hide_hud(mod_id, hide);
        });
    }

    fn set_suppress_pause_indicator(&mut self, suppress: bool) {
        let mod_id = self.mod_id.clone();
        self.write_capability_resource::<ModHudOverrides>(Cap::HUD, "set_suppress_pause_indicator", move |hud| {
            hud.set_suppress_pause_indicator(mod_id, suppress);
        });
    }

    fn set_pause_intercept(&mut self, intercept: bool) {
        let mod_id = self.mod_id.clone();
        self.write_capability_resource::<ModPauseGate>(Cap::HUD, "set_pause_intercept", move |gate| {
            gate.set_intercept(mod_id, intercept);
        });
    }

    fn set_speed_override(&mut self, priority: i32, multiplier: Option<f32>) {
        let mod_id = self.mod_id.clone();
        self.write_capability_resource::<ModSpeedOverride>(Cap::HUD, "set_speed_override", move |speed| {
            speed.set_for(mod_id, priority, multiplier);
        });
    }
}

impl host_actions::Host for WasmModStoreData {
    fn set_paused(&mut self, paused: bool, by_player: bool) {
        self.write_capability_resource::<ModActions>(Cap::ACTIONS, "set_paused", move |actions| {
            actions.set_paused(paused, by_player);
        });
    }

    fn take_screenshot(&mut self, hide_mod_ui: bool) {
        self.push_command(Cap::ACTIONS, "take_screenshot", move |world| {
            if let Some(adapter) = world.get_resource::<HostEngineAdapter>().cloned() {
                let mut q = CommandQueue::default();
                adapter.0.queue_screenshot(&mut q, hide_mod_ui);
                q.apply(world);
            }
        });
    }

    fn clear_commands(&mut self, creature: u32, hard: bool) {
        self.write_capability_resource::<ModActions>(Cap::ACTIONS, "clear_commands", move |actions| {
            actions.clear_commands(creature, hard);
        });
    }

    fn select_controlled(&mut self, creature: u32) {
        self.write_capability_resource::<ModActions>(Cap::ACTIONS, "select_controlled", move |actions| {
            actions.select_controlled(creature);
        });
    }

    fn poke_ai(&mut self, creature: u32) {
        self.write_capability_resource::<ModActions>(Cap::ACTIONS, "poke_ai", move |actions| {
            actions.poke_ai(creature);
        });
    }

    fn queue_attack(&mut self, attacker: u32, target: u32) {
        self.write_capability_resource::<ModActions>(Cap::ACTIONS, "queue_attack", move |actions| {
            actions.queue_attack(attacker, target);
        });
    }

    fn queue_use_ability(
        &mut self,
        caster: u32,
        ability: i32,
        target: Option<u32>,
        position: Option<types::Vec3>,
        conjure_secs: f32,
    ) {
        self.write_capability_resource::<ModActions>(Cap::ACTIONS, "queue_use_ability", move |actions| {
            actions.queue_use_ability(caster, ability, target, position.map(vec3_from_wit), conjure_secs);
        });
    }

    fn queue_move_to_object(&mut self, creature: u32, target: u32, within_meters: f32) {
        self.write_capability_resource::<ModActions>(Cap::ACTIONS, "queue_move_to_object", move |actions| {
            actions.queue_move_to_object(creature, target, within_meters);
        });
    }

    fn display_floaty(&mut self, target: u32, text: String, color_rgb: u32) {
        self.write_capability_resource::<ModActions>(Cap::ACTIONS, "display_floaty", move |actions| {
            actions.display_floaty(target, text, color_rgb);
        });
    }

    fn signal_module_event(&mut self, event_id: i32, object_id: Option<u32>, int0: i32, int1: i32) {
        self.write_capability_resource::<ModActions>(Cap::ACTIONS, "signal_module_event", move |actions| {
            actions.signal_module_event(event_id, object_id, int0, int1);
        });
    }

    fn set_cooldown(&mut self, creature: u32, ability: i32, item_tag: String, remaining_secs: f32, total_secs: f32) {
        self.write_capability_resource::<ModActions>(Cap::ACTIONS, "set_cooldown", move |actions| {
            actions.set_cooldown(creature, ability, item_tag, remaining_secs, total_secs);
        });
    }

    fn remove_effect_type(&mut self, creature: u32, effect_type: i32) {
        self.write_capability_resource::<ModActions>(Cap::ACTIONS, "remove_effect_type", move |actions| {
            actions.remove_effect_type(creature, effect_type);
        });
    }

    fn set_animation_frozen(&mut self, creature: u32, frozen: bool) {
        self.write_capability_resource::<ModActions>(Cap::ACTIONS, "set_animation_frozen", move |actions| {
            actions.set_animation_frozen(creature, frozen);
        });
    }

    fn face_target(&mut self, creature: u32, target: u32) {
        self.write_capability_resource::<ModActions>(Cap::ACTIONS, "face_target", move |actions| {
            actions.face_target(creature, target);
        });
    }

    fn spawn_vfx(
        &mut self,
        target: u32,
        vfx_row: i32,
        duration_secs: Option<f32>,
        location: Option<types::Vec3>,
        tag: i32,
    ) {
        self.write_capability_resource::<ModActions>(Cap::ACTIONS, "spawn_vfx", move |actions| {
            actions.spawn_vfx(target, vfx_row, duration_secs, location.map(vec3_from_wit), tag);
        });
    }

    fn remove_vfx(&mut self, target: u32, vfx_row: i32, tag: Option<i32>) {
        self.write_capability_resource::<ModActions>(Cap::ACTIONS, "remove_vfx", move |actions| {
            actions.remove_vfx(target, vfx_row, tag);
        });
    }

    fn play_creature_animation(&mut self, creature: u32, animation_id: i32, interruptible: bool) {
        self.write_capability_resource::<ModActions>(Cap::ACTIONS, "play_creature_animation", move |actions| {
            actions.play_creature_animation(creature, animation_id, interruptible);
        });
    }
}

impl host_options::Host for WasmModStoreData {
    fn register_section(&mut self, section: types::OptionSection) {
        let converted = option_section_from_wit(&self.mod_id, section);
        self.owned.registered_options = true;
        self.write_capability_resource::<ModOptionsRegistry>(Cap::OPTIONS_WRITE, "register_section", move |reg| {
            reg.register_section(converted);
        });
    }

    fn get_toggle(&mut self, key: String) -> Option<bool> {
        let mod_id = self.mod_id.clone();
        let req = if matches!(
            &self.execution,
            Some(ScopedExecution::Parallel { resolved, .. }) if resolved.capabilities.contains(Cap::OPTIONS_WRITE)
        ) {
            Cap::OPTIONS_WRITE
        } else {
            Cap::OPTIONS_READ
        };
        self.read_capability_resource::<ModOptionsRegistry, _>(req, "get_toggle", |reg| reg.get_bool(&mod_id, &key))
            .flatten()
    }

    fn set_toggle(&mut self, key: String, value: bool) {
        let mod_id = self.mod_id.clone();
        self.write_capability_resource::<ModOptionsRegistry>(Cap::OPTIONS_WRITE, "set_toggle", move |reg| {
            reg.set_bool(&mod_id, &key, value);
        });
    }

    fn get_choice(&mut self, key: String) -> Option<u32> {
        let mod_id = self.mod_id.clone();
        let req = if matches!(
            &self.execution,
            Some(ScopedExecution::Parallel { resolved, .. }) if resolved.capabilities.contains(Cap::OPTIONS_WRITE)
        ) {
            Cap::OPTIONS_WRITE
        } else {
            Cap::OPTIONS_READ
        };
        self.read_capability_resource::<ModOptionsRegistry, _>(req, "get_choice", |reg| {
            reg.get_choice(&mod_id, &key).map(|v| v as u32)
        })
        .flatten()
    }

    fn set_keymap_active(&mut self, keymap: String, active: bool) {
        if active {
            self.owned.active_keymaps.insert(keymap.clone());
        } else {
            self.owned.active_keymaps.remove(&keymap);
        }
        self.write_capability_resource::<ModOptionsRegistry>(Cap::OPTIONS_WRITE, "set_keymap_active", move |reg| {
            reg.set_keymap_active(keymap, active);
        });
    }

    fn cosave_write(&mut self, json: String) {
        let mod_id = self.mod_id.clone();
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&json) else {
            bevy_log::warn!("[mod:{mod_id}] cosave_write ignored invalid JSON payload");
            return;
        };
        self.write_capability_resource::<ModCoSave>(Cap::OPTIONS_WRITE, "cosave_write", move |cosave| {
            cosave.write_value(mod_id, value);
        });
    }

    fn cosave_read(&mut self) -> Option<String> {
        let mod_id = self.mod_id.clone();
        let req = if matches!(
            &self.execution,
            Some(ScopedExecution::Parallel { resolved, .. }) if resolved.capabilities.contains(Cap::OPTIONS_WRITE)
        ) {
            Cap::OPTIONS_WRITE
        } else {
            Cap::OPTIONS_READ
        };
        self.read_capability_resource::<ModCoSave, _>(req, "cosave_read", |cosave| {
            cosave.read_value(&mod_id).and_then(|v| serde_json::to_string(v).ok())
        })
        .flatten()
    }
}

impl host_scaleform::Host for WasmModStoreData {
    fn register_movie(
        &mut self,
        name: String,
        swf: Vec<u8>,
        scale_mode: types::ScaleformScaleMode,
        visible: bool,
        is_hud: bool,
        hide_in_screenshots: bool,
    ) {
        self.owned.movies.insert(name.clone());
        self.read_capability_resource::<ModScaleform, _>(Cap::SCALEFORM, "register_movie", |sf| {
            sf.register_movie(ModMovieSpec {
                name,
                swf,
                scale_mode: scaleform_scale_mode_from_wit(scale_mode),
                visible,
                is_hud,
                hide_in_screenshots,
            });
        });
    }

    fn set_movie_visible(&mut self, name: String, visible: bool) {
        self.read_capability_resource::<ModScaleform, _>(Cap::SCALEFORM, "set_movie_visible", |sf| {
            sf.set_movie_visible(&name, visible);
        });
    }

    fn register_child_swf(&mut self, filename: String, swf: Vec<u8>) {
        self.owned.child_swfs.insert(filename.clone());
        self.read_capability_resource::<ModScaleform, _>(Cap::SCALEFORM, "register_child_swf", |sf| {
            sf.register_child_swf(filename, swf);
        });
    }

    fn load_into(&mut self, parent_movie: String, clip_name: String, swf_name: String) {
        self.owned.child_loads.insert((parent_movie.clone(), clip_name.clone()));
        self.read_capability_resource::<ModScaleform, _>(Cap::SCALEFORM, "load_into", |sf| {
            sf.load_into(parent_movie, clip_name, swf_name);
        });
    }

    fn queue_invoke(&mut self, movie: String, target: String, method: String, args: Vec<types::ScaleformValue>) {
        let converted = args.into_iter().map(scaleform_value_from_wit).collect();
        self.read_capability_resource::<ModScaleform, _>(Cap::SCALEFORM, "queue_invoke", |sf| {
            sf.queue_invoke(movie, target, method, converted);
        });
    }

    fn play_gui_sound(&mut self, row: i32, column: String) {
        self.read_capability_resource::<ModScaleform, _>(Cap::SCALEFORM, "play_gui_sound", |sf| {
            sf.play_gui_sound(row, column);
        });
    }

    fn play_sound_event(&mut self, path: String) {
        self.read_capability_resource::<ModScaleform, _>(Cap::SCALEFORM, "play_sound_event", |sf| {
            sf.play_sound_event(path);
        });
    }

    fn register_external_prefix(&mut self, prefix: String, priority: i32) {
        if let Some(existing) = self
            .owned
            .external_subscriptions
            .iter_mut()
            .find(|s| s.prefix == prefix)
        {
            existing.priority = priority;
        } else {
            self.owned
                .external_subscriptions
                .push(PrefixSubscription { prefix, priority });
        }
    }

    fn register_fscommand_prefix(&mut self, prefix: String, priority: i32) {
        if let Some(existing) = self
            .owned
            .fscommand_subscriptions
            .iter_mut()
            .find(|s| s.prefix == prefix)
        {
            existing.priority = priority;
        } else {
            self.owned
                .fscommand_subscriptions
                .push(PrefixSubscription { prefix, priority });
        }
    }
}

impl host_events::Host for WasmModStoreData {
    fn damage_dealt(&mut self) -> Vec<types::DamageDealtEvent> {
        self.read_capability_resource::<WasmEventInbox, _>(Cap::EVENTS, "damage_dealt", |inbox| {
            inbox
                .damage_dealt
                .iter()
                .map(|e| types::DamageDealtEvent {
                    attacker: e.attacker,
                    target: e.target,
                    amount: e.amount,
                    damage_type: e.damage_type,
                    ability_id: e.ability_id,
                })
                .collect()
        })
        .unwrap_or_default()
    }

    fn spell_cast(&mut self) -> Vec<types::SpellCastEvent> {
        self.read_capability_resource::<WasmEventInbox, _>(Cap::EVENTS, "spell_cast", |inbox| {
            inbox
                .spell_cast
                .iter()
                .map(|e| types::SpellCastEvent {
                    caster: e.caster,
                    ability: e.ability,
                    target: e.target,
                    location: e.location.map(vec3_to_wit),
                })
                .collect()
        })
        .unwrap_or_default()
    }

    fn effect_applied(&mut self) -> Vec<types::EffectAppliedEvent> {
        self.read_capability_resource::<WasmEventInbox, _>(Cap::EVENTS, "effect_applied", |inbox| {
            inbox
                .effect_applied
                .iter()
                .map(|e| types::EffectAppliedEvent {
                    holder: e.holder,
                    creator: e.creator,
                    effect_id: e.effect_id,
                    effect_type: e.effect_type,
                    duration_type: e.duration_type,
                    duration: e.duration,
                    ability_id: e.ability_id,
                })
                .collect()
        })
        .unwrap_or_default()
    }

    fn effect_removed(&mut self) -> Vec<types::EffectRemovedEvent> {
        self.read_capability_resource::<WasmEventInbox, _>(Cap::EVENTS, "effect_removed", |inbox| {
            inbox
                .effect_removed
                .iter()
                .map(|e| types::EffectRemovedEvent {
                    holder: e.holder,
                    creator: e.creator,
                    effect_id: e.effect_id,
                    effect_type: e.effect_type,
                    ability_id: e.ability_id,
                })
                .collect()
        })
        .unwrap_or_default()
    }

    fn creature_died(&mut self) -> Vec<types::CreatureDiedEvent> {
        self.read_capability_resource::<WasmEventInbox, _>(Cap::EVENTS, "creature_died", |inbox| {
            inbox
                .creature_died
                .iter()
                .map(|e| types::CreatureDiedEvent {
                    creature: e.creature,
                    killer: e.killer,
                })
                .collect()
        })
        .unwrap_or_default()
    }

    fn command_ended(&mut self) -> Vec<types::CommandEndedEvent> {
        self.read_capability_resource::<WasmEventInbox, _>(Cap::EVENTS, "command_ended", |inbox| {
            inbox
                .command_ended
                .iter()
                .map(|e| types::CommandEndedEvent {
                    object_id: e.object,
                    kind: e.kind,
                    status: e.status,
                    ability: e.ability,
                    target: e.target,
                    player_issued: e.player_issued,
                })
                .collect()
        })
        .unwrap_or_default()
    }

    fn cooldown_started(&mut self) -> Vec<types::CooldownStartedEvent> {
        self.read_capability_resource::<WasmEventInbox, _>(Cap::EVENTS, "cooldown_started", |inbox| {
            inbox
                .cooldown_started
                .iter()
                .map(|e| types::CooldownStartedEvent {
                    creature: e.creature,
                    ability: e.ability,
                    item_tag: e.item_tag.clone(),
                    duration: e.duration,
                })
                .collect()
        })
        .unwrap_or_default()
    }

    fn area_changed(&mut self) -> Vec<types::AreaChangedEvent> {
        self.read_capability_resource::<WasmEventInbox, _>(Cap::EVENTS, "area_changed", |inbox| {
            inbox
                .area_changed
                .iter()
                .map(|e| types::AreaChangedEvent {
                    previous_area: e.previous_area,
                    area: e.area,
                    area_tag: e.area_tag.clone(),
                })
                .collect()
        })
        .unwrap_or_default()
    }

    fn combat_state_changed(&mut self) -> Vec<types::CombatStateChangedEvent> {
        self.read_capability_resource::<WasmEventInbox, _>(Cap::EVENTS, "combat_state_changed", |inbox| {
            inbox
                .combat_state_changed
                .iter()
                .map(|e| types::CombatStateChangedEvent { in_combat: e.in_combat })
                .collect()
        })
        .unwrap_or_default()
    }

    fn dialogue_line(&mut self) -> Vec<types::DialogueLineEvent> {
        self.read_capability_resource::<WasmEventInbox, _>(Cap::EVENTS, "dialogue_line", |inbox| {
            inbox
                .dialogue_line
                .iter()
                .map(|e| types::DialogueLineEvent {
                    speaker: e.speaker,
                    text: e.text.clone(),
                })
                .collect()
        })
        .unwrap_or_default()
    }

    fn game_loaded(&mut self) -> bool {
        self.read_capability_resource::<WasmEventInbox, _>(Cap::EVENTS, "game_loaded", |inbox| inbox.game_loaded)
            .unwrap_or(false)
    }
}

impl host_world_draw::Host for WasmModStoreData {
    fn clear(&mut self) {
        self.write_capability_resource::<ModWorldDraw>(Cap::WORLD_DRAW, "clear", ModWorldDraw::clear);
    }

    fn draw_path(&mut self, points: Vec<types::Vec3>, color: types::ColorRgba) {
        let pts = points.into_iter().map(vec3_from_wit).collect();
        self.write_capability_resource::<ModWorldDraw>(Cap::WORLD_DRAW, "draw_path", move |draw| {
            draw.path(pts, color_from_wit(color));
        });
    }

    fn draw_ring(&mut self, center: types::Vec3, radius: f32, color: types::ColorRgba) {
        self.write_capability_resource::<ModWorldDraw>(Cap::WORLD_DRAW, "draw_ring", move |draw| {
            draw.ring(vec3_from_wit(center), radius, color_from_wit(color));
        });
    }

    fn draw_marker(&mut self, center: types::Vec3, radius: f32, color: types::ColorRgba) {
        self.write_capability_resource::<ModWorldDraw>(Cap::WORLD_DRAW, "draw_marker", move |draw| {
            draw.marker(vec3_from_wit(center), radius, color_from_wit(color));
        });
    }

    fn draw_ground_decal(
        &mut self,
        center: types::Vec3,
        radius: f32,
        kind: types::GroundDecalKind,
        color: types::ColorRgba,
    ) {
        self.write_capability_resource::<ModWorldDraw>(Cap::WORLD_DRAW, "draw_ground_decal", move |draw| {
            draw.ground_decal(
                vec3_from_wit(center),
                radius,
                decal_kind_from_wit(kind),
                color_from_wit(color),
            );
        });
    }
}

impl host_assets::Host for WasmModStoreData {
    fn read_mod_file(&mut self, rel_path: String) -> Result<Vec<u8>, String> {
        let resolved = resolve_sandboxed_mod_file(&self.mod_root, &rel_path)?;
        std::fs::read(&resolved).map_err(|e| format!("failed to read {rel_path:?}: {e}"))
    }

    fn add_virtual_override(&mut self, filename: String, data: Vec<u8>) {
        let mod_id = self.mod_id.clone();
        self.push_command(Cap::COMMANDS, "add_virtual_override", move |world| {
            if let Some(install) = world.get_resource::<Install>() {
                install.0.add_virtual_file(&mod_id, &filename, data);
            }
        });
    }

    fn game_locale(&mut self) -> String {
        self.game_locale.clone()
    }
}

fn is_valid_remote_tool_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with("paragon_")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

impl host_remote::Host for WasmModStoreData {
    fn register_tool(&mut self, spec: host_remote::ToolSpec) {
        if !is_valid_remote_tool_name(&spec.name) {
            bevy_log::warn!(
                "[mod:{}] rejected invalid remote tool name {:?} (must match [A-Za-z0-9_-]+ and not start with \"paragon_\")",
                self.mod_id,
                spec.name
            );
            return;
        }
        let schema: serde_json::Value = if spec.input_schema_json.trim().is_empty() {
            serde_json::json!({ "type": "object", "properties": {} })
        } else {
            match serde_json::from_str::<serde_json::Value>(&spec.input_schema_json) {
                Ok(val) if val.is_object() => val,
                Ok(_) => {
                    bevy_log::warn!(
                        "[mod:{}] rejected remote tool {:?}: input_schema_json must be a JSON object",
                        self.mod_id,
                        spec.name
                    );
                    return;
                }
                Err(err) => {
                    bevy_log::warn!(
                        "[mod:{}] rejected remote tool {:?}: invalid input_schema_json: {err}",
                        self.mod_id,
                        spec.name
                    );
                    return;
                }
            }
        };
        self.remote_tools.retain(|t| t.name != spec.name);
        self.remote_tools.push(RemoteToolDescriptor {
            mod_id: self.mod_id.clone(),
            name: spec.name,
            description: spec.description,
            input_schema: schema,
            read_only: spec.read_only,
        });
    }

    fn unregister_tool(&mut self, name: String) {
        self.remote_tools.retain(|t| t.name != name);
    }
}

impl host_hooks::Host for WasmModStoreData {
    fn register_command_gate(&mut self, priority: i32) {
        self.owned.command_gate_priority = Some(priority);
    }

    fn set_command_gate_enabled(&mut self, enabled: bool) {
        self.command_gate_enabled.store(enabled, Ordering::Relaxed);
    }

    fn set_damage_scale(&mut self, multiplier: f32) {
        let mod_id = self.mod_id.clone();
        self.owned.set_damage_scale = true;
        self.write_capability_resource::<ModHooks>(Cap::HOOKS, "set_damage_scale", move |hooks| {
            hooks.set_damage_scale_factor(mod_id, multiplier);
        });
    }

    fn set_suppress_script_pause(&mut self, suppress: bool) {
        let mod_id = self.mod_id.clone();
        self.owned.suppressed_script_pause = suppress;
        self.write_capability_resource::<ModHooks>(Cap::HOOKS, "set_suppress_script_pause", move |hooks| {
            hooks.set_suppress_script_pause(mod_id, suppress);
        });
    }

    fn set_effects_held(&mut self, held: bool) {
        self.owned.held_effects = held;
        self.write_capability_resource::<EffectClockControl>(Cap::HOOKS, "set_effects_held", move |clocks| {
            clocks.set_held(held);
        });
    }

    fn set_creature_own_clock(&mut self, creature: u32, own: bool) {
        self.write_capability_resource::<EffectClockControl>(Cap::HOOKS, "set_creature_own_clock", move |clocks| {
            clocks.set_own_clock(creature, own);
        });
    }

    fn advance_shared_effects_ms(&mut self, ms: u32) {
        self.write_capability_resource::<EffectClockControl>(Cap::HOOKS, "advance_shared_effects_ms", move |clocks| {
            clocks.advance_shared_ms(ms);
        });
    }

    fn advance_creature_effects_ms(&mut self, creature: u32, ms: u32) {
        self.write_capability_resource::<EffectClockControl>(
            Cap::HOOKS,
            "advance_creature_effects_ms",
            move |clocks| {
                clocks.advance_object_ms(creature, ms);
            },
        );
    }

    fn release_conjure(&mut self, creature: u32) {
        self.write_capability_resource::<EffectClockControl>(Cap::HOOKS, "release_conjure", move |clocks| {
            clocks.release_conjure(creature);
        });
    }
}

impl host_combat::Host for WasmModStoreData {
    fn is_hostile(&mut self, a: u32, b: u32) -> bool {
        self.read_world(Cap::COMBAT_QUERY, "is_hostile", |world| {
            plugin_combat::is_hostile(ParagonWorld::from_ecs(world), a, b)
        })
        .unwrap_or(false)
    }

    fn query_attack_approach(&mut self, attacker: u32, target: u32) -> types::AttackApproach {
        self.read_world(Cap::COMBAT_QUERY, "attack_approach", |world| {
            let default_tables = ModTables::default();
            let tables = world.get_resource::<ModTables>().unwrap_or(&default_tables);
            let rules = ParagonWorld::from_ecs(world);
            let los = match (
                rules.place(attacker).map(|p| p.position),
                rules.place(target).map(|p| p.position),
                world.get_resource::<HostEngineAdapter>(),
            ) {
                (Some(from), Some(to), Some(adapter)) => adapter.0.has_line_of_sight(world, from, to),
                _ => true,
            };
            attack_approach_to_wit(plugin_combat::attack_approach(rules, tables, los, attacker, target))
        })
        .unwrap_or(types::AttackApproach {
            ranged: false,
            in_reach: false,
            line_of_sight: false,
            strike_distance: 0.0,
            straight_distance: f32::INFINITY,
            walk_needed: f32::INFINITY,
        })
    }

    fn find_path(&mut self, from: types::Vec3, to: types::Vec3) -> types::PathResult {
        let from_v = vec3_from_wit(from);
        let to_v = vec3_from_wit(to);
        self.read_world(Cap::COMBAT_QUERY, "find_path", |world| {
            if let Some(adapter) = world.get_resource::<HostEngineAdapter>() {
                let res = adapter.0.find_path(world, from_v, to_v);
                types::PathResult {
                    reachable: res.reachable,
                    waypoints: res.waypoints.into_iter().map(vec3_to_wit).collect(),
                    length: res.length,
                }
            } else {
                types::PathResult {
                    reachable: true,
                    waypoints: vec![from, to],
                    length: (to_v.x - from_v.x).hypot(to_v.y - from_v.y),
                }
            }
        })
        .unwrap_or(types::PathResult {
            reachable: false,
            waypoints: Vec::new(),
            length: 0.0,
        })
    }

    fn request_portrait(&mut self, creature: u32) {
        self.push_command(Cap::COMBAT_QUERY, "request_portrait", move |world| {
            if let Some(adapter) = world.get_resource::<HostEngineAdapter>().cloned() {
                let mut q = CommandQueue::default();
                adapter.0.request_portrait(&mut q, creature);
                q.apply(world);
            }
        });
    }

    fn room_shown(&mut self, creature: u32) -> bool {
        self.read_world(Cap::COMBAT_QUERY, "room_shown", |world| {
            world
                .get_resource::<HostEngineAdapter>()
                .is_none_or(|adapter| adapter.0.room_shown(world, creature))
        })
        .unwrap_or(true)
    }
}
