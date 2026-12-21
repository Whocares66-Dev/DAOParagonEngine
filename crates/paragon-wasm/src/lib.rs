//! Sandboxed WebAssembly (Component Model) mod runtime integrated with Paragon's Bevy ECS.
//!
//! [`WasmModsPlugin`] installs [`WasmModManager`], reflection type registrations (`AppTypeRegistry`),
//! [`ModReflectPolicy`], and dynamic mod ECS storage without adding any `&mut World` systems to
//! `Update`. When [`load_discovered_mods`] loads `.wasm` mods, each mod's registered systems are
//! added directly into Bevy's `Update` schedule as non-exclusive [`WasmBevySystem`]s returning
//! [`bevy_ecs::system::SystemAccess::Shared`] with only their declared reflected resource/component
//! accesses and capabilities so Bevy's multi-threaded scheduler runs them in parallel.

pub mod abi;
pub mod ecs;
pub mod host;
pub mod paths;
pub mod reflect_ecs;
pub mod runtime;
pub mod system;

use bevy_app::{App, Plugin};
use bevy_ecs::reflect::AppTypeRegistry;
use bevy_ecs::world::World;
use paragon_plugin::ParagonModHostPlugin;

pub use ecs::{
    EngineHostAdapter, HeadlessEngineAdapter, HostEngineAdapter, HostPathResult, ModComponents, ModOwnedEntity,
    ModSharedResources, WasmEventInbox, WasmInputFrame,
};
pub use host::{RegisteredWasmSystem, RemoteToolDescriptor};
pub use paths::{
    default_mod_search_dirs, default_mods_state_path, discover_mods_across, load_disabled_mods,
    resolve_sandboxed_mod_file, save_disabled_mods,
};
pub use reflect_ecs::ModReflectPolicy;
pub use runtime::{DEFAULT_CALL_FUEL, WasmModConfig, WasmModInfo, WasmModManager, WasmModStatus};
pub use system::{ResolvedSystemAccess, WasmBevySystem, WasmModSystemsSet};

/// Registers all reflected `paragon-core`, `paragon-plugin`, and `paragon-wasm` ECS types into `registry`.
pub fn register_default_reflect_types(registry: &mut bevy_reflect::TypeRegistry) {
    paragon_core::reflect::register_types(registry);
    registry.register::<paragon_plugin::gui::PortraitNames>();
    registry.register::<WasmInputFrame>();
}

/// Installs the WASM mod host runtime resources without adding any frame-loop barriers when unused.
#[derive(Clone, Debug, Default)]
pub struct WasmModsPlugin {
    pub config: WasmModConfig,
}

impl WasmModsPlugin {
    pub fn with_config(config: WasmModConfig) -> Self {
        Self { config }
    }
}

impl Plugin for WasmModsPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<ParagonModHostPlugin>() {
            app.add_plugins(ParagonModHostPlugin);
        }
        app.init_resource::<AppTypeRegistry>()
            .init_resource::<ModSharedResources>()
            .init_resource::<WasmInputFrame>()
            .init_resource::<WasmEventInbox>();

        {
            let registry = app.world().resource::<AppTypeRegistry>().0.clone();
            let mut guard = registry.write();
            register_default_reflect_types(&mut guard);
        }

        if !app.world().contains_resource::<ModReflectPolicy>() {
            let mut policy = ModReflectPolicy::default();
            policy
                .deny_component_write::<ModOwnedEntity>()
                .deny_component_write::<ModComponents>();
            app.insert_resource(policy);
        }

        if !app.world().contains_resource::<HostEngineAdapter>() {
            app.init_resource::<HostEngineAdapter>();
        }
        match WasmModManager::new(self.config.clone()) {
            Ok(manager) => {
                app.insert_resource(manager);
            }
            Err(err) => {
                bevy_log::error!("paragon-wasm: failed to initialize Wasmtime runtime: {err}");
            }
        }
    }
}

/// Discovers, initializes, and schedules all mods configured in [`WasmModManager`] against `world`.
/// Returns the number of successfully loaded mods (WASM + asset-only).
pub fn load_discovered_mods(world: &mut World) -> usize {
    let Some(mut manager) = world.remove_resource::<WasmModManager>() else {
        return 0;
    };
    let count = manager.load_all(world);
    world.insert_resource(manager);
    count
}

/// Cleanly unloads and reloads all discovered mods from disk against `world`.
pub fn reload_discovered_mods(world: &mut World) -> usize {
    let Some(mut manager) = world.remove_resource::<WasmModManager>() else {
        return 0;
    };
    let count = manager.reload_all(world);
    world.insert_resource(manager);
    count
}

/// Enables or disables a discovered mod by folder ID, persists `mods.json`, and reloads active mods in alphabetical order.
pub fn set_discovered_mod_enabled(world: &mut World, mod_id: &str, enabled: bool) -> Result<WasmModStatus, String> {
    let Some(mut manager) = world.remove_resource::<WasmModManager>() else {
        return Err("WasmModManager resource is not installed".to_owned());
    };
    let result = manager.set_mod_enabled(world, mod_id, enabled);
    world.insert_resource(manager);
    result
}

/// Invokes a mod-registered remote / MCP tool synchronously against `world`.
pub fn call_discovered_mod_tool(world: &mut World, name: &str, args_json: &str) -> Result<serde_json::Value, String> {
    let Some(manager) = world.remove_resource::<WasmModManager>() else {
        return Err("WasmModManager resource is not installed".to_owned());
    };
    let result = manager.call_remote_tool(world, name, args_json);
    world.insert_resource(manager);
    result
}

#[cfg(test)]
mod tests;
