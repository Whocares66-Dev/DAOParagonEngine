//! Ergonomic Rust guest SDK for writing sandboxed WebAssembly mods for Paragon.
//!
//! Implement [`ParagonWasmMod`] on your mod state struct and invoke [`export_paragon_mod!`] to
//! export the Component Model entry points. Compile with:
//!
//! ```sh
//! cargo build --target wasm32-wasip2 --release
//! ```

pub mod engine;
pub mod i18n;
mod remote_args;
pub mod types;
#[cfg(target_arch = "wasm32")]
pub mod wit_bridge;

pub use paragon_types::constants::{self, ability, class, command, effect, property, table};
pub use serde;
pub use serde_json;
pub use types::*;

/// Trait implemented by every Rust WASM mod for Paragon.
pub trait ParagonWasmMod: Default + 'static {
    /// Called once when Paragon loads (or reloads) this mod. Register ECS systems, options,
    /// Scaleform movies, and ExternalInterface prefixes here.
    fn init(&mut self);

    /// Called by Paragon's Bevy `ModStage` scheduler for each system registered via [`schedule::register_system`].
    fn run_system(&mut self, name: &str);

    /// Called synchronously when a Scaleform movie invokes `ExternalInterface.call` matching a
    /// prefix registered with [`scaleform::register_external_prefix`].
    fn on_external_call(&mut self, _movie: &str, _call_name: &str, _args: &[ScaleformValue]) -> Option<ScaleformValue> {
        None
    }

    /// Called synchronously when a Scaleform movie invokes `fscommand` matching a prefix
    /// registered with [`scaleform::register_fscommand_prefix`].
    fn on_fscommand(&mut self, _movie: &str, _command: &str, _args: &str) -> Option<ScaleformValue> {
        None
    }

    /// Called synchronously on the main thread when a remote/MCP client invokes a tool
    /// registered via [`remote::register_tool`].
    fn on_remote_tool(&mut self, name: &str, _args_json: &str) -> Result<String, String> {
        Err(format!("unknown remote tool {name:?}"))
    }

    /// Called synchronously when a creature attempts to queue a command (if [`hooks::register_command_gate`]
    /// was called during [`Self::init`]).
    fn on_command_gate(&mut self, _req: &CommandGateRequest) -> CommandDecision {
        CommandDecision::Allow
    }

    /// Called synchronously before an effect is applied to an object (if [`hooks::register_effect_gate`]
    /// was called during [`Self::init`]).
    fn on_effect_apply(&mut self, _req: &EffectGateRequest) -> EffectDecision {
        EffectDecision::Allow
    }
}

/// Internal helper arm for [`export_paragon_mod!`] expanding optional hook world exports cleanly.
#[doc(hidden)]
#[macro_export]
macro_rules! __export_paragon_hook {
    ($guest:ident, $inst:ident, command_gate) => {
        impl $crate::wit_bridge::WitCommandGateGuest for $guest {
            fn on_command_gate(
                req: $crate::wit_bridge::wit_types::CommandGateRequest,
            ) -> $crate::wit_bridge::wit_types::CommandDecision {
                let converted = $crate::wit_bridge::command_gate_request_from_wit(req);
                let decision = $inst.with(|cell| cell.borrow_mut().on_command_gate(&converted));
                $crate::wit_bridge::command_decision_to_wit(decision)
            }
        }

        $crate::wit_bridge::command_gate_world::export_wit_command_gate!(
            $guest with_types_in $crate::wit_bridge::command_gate_world
        );
    };
    ($guest:ident, $inst:ident, effect_gate) => {
        impl $crate::wit_bridge::WitEffectGateGuest for $guest {
            fn on_effect_apply(
                req: $crate::wit_bridge::wit_types::EffectGateRequest,
            ) -> $crate::wit_bridge::wit_types::EffectDecision {
                let converted = $crate::wit_bridge::effect_gate_request_from_wit(req);
                let decision = $inst.with(|cell| cell.borrow_mut().on_effect_apply(&converted));
                $crate::wit_bridge::effect_decision_to_wit(decision)
            }
        }

        $crate::wit_bridge::effect_gate_world::export_wit_effect_gate!(
            $guest with_types_in $crate::wit_bridge::effect_gate_world
        );
    };
}

/// Exports a [`ParagonWasmMod`] implementation as a WebAssembly Component Model guest.
///
/// - `export_paragon_mod!(MyMod);` exports the core `paragon-mod` world (`guest` only).
/// - `export_paragon_mod!(MyMod, command_gate);` additionally exports optional `command-gate-guest`.
/// - `export_paragon_mod!(MyMod, effect_gate);` additionally exports optional `effect-gate-guest`.
/// - `export_paragon_mod!(MyMod, command_gate, effect_gate);` exports both optional hooks.
///
/// Expands to a no-op on non-`wasm32` targets so mod crates can run native unit tests with `cargo test`.
#[macro_export]
macro_rules! export_paragon_mod {
    ($mod_ty:ident $(, $hook:ident)* $(,)?) => {
        #[cfg(target_arch = "wasm32")]
        mod __paragon_wasm_export {
            use std::cell::RefCell;
            use super::$mod_ty;
            use $crate::ParagonWasmMod;
            use $crate::wit_bridge::{
                WitGuest, scaleform_value_from_wit, scaleform_value_to_wit, wit_types,
            };

            std::thread_local! {
                static INSTANCE: RefCell<$mod_ty> = RefCell::new(<$mod_ty as Default>::default());
            }

            struct GuestComponent;

            impl WitGuest for GuestComponent {
                fn init() {
                    INSTANCE.with(|cell| {
                        let mut guard = cell.borrow_mut();
                        *guard = <$mod_ty as Default>::default();
                        guard.init();
                    });
                }

                fn run_system(name: String) {
                    INSTANCE.with(|cell| cell.borrow_mut().run_system(&name));
                }

                fn on_external_call(
                    movie: String,
                    call_name: String,
                    args: Vec<wit_types::ScaleformValue>,
                ) -> Option<wit_types::ScaleformValue> {
                    let converted: Vec<$crate::ScaleformValue> =
                        args.into_iter().map(scaleform_value_from_wit).collect();
                    INSTANCE.with(|cell| {
                        cell.borrow_mut()
                            .on_external_call(&movie, &call_name, &converted)
                            .map(scaleform_value_to_wit)
                    })
                }

                fn on_fscommand(
                    movie: String,
                    command: String,
                    args: String,
                ) -> Option<wit_types::ScaleformValue> {
                    INSTANCE.with(|cell| {
                        cell.borrow_mut()
                            .on_fscommand(&movie, &command, &args)
                            .map(scaleform_value_to_wit)
                    })
                }

                fn on_remote_tool(name: String, args_json: String) -> Result<String, String> {
                    INSTANCE.with(|cell| cell.borrow_mut().on_remote_tool(&name, &args_json))
                }
            }

            $crate::wit_bridge::export_wit_guest!(GuestComponent with_types_in $crate::wit_bridge);
            $(
                $crate::__export_paragon_hook!(GuestComponent, INSTANCE, $hook);
            )*
        }
    };
}

/// Structured host logging.
pub mod log {
    use crate::types::LogLevel;

    pub fn emit(level: LogLevel, message: &str) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_log::log(crate::wit_bridge::log_level_to_wit(level), message);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (level, message);
    }

    pub fn trace(message: &str) {
        emit(LogLevel::Trace, message);
    }
    pub fn debug(message: &str) {
        emit(LogLevel::Debug, message);
    }
    pub fn info(message: &str) {
        emit(LogLevel::Info, message);
    }
    pub fn warn(message: &str) {
        emit(LogLevel::Warn, message);
    }
    pub fn error(message: &str) {
        emit(LogLevel::Error, message);
    }
}

/// System registration onto Paragon's Bevy `ModStage` schedule.
pub mod schedule {
    use crate::types::SystemSpec;

    pub fn register_system(spec: SystemSpec) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_schedule::register_system(&crate::wit_bridge::wit_types::SystemSpec {
            name: spec.name,
            stage: crate::wit_bridge::stage_to_wit(spec.stage),
            condition: crate::wit_bridge::condition_to_wit(spec.condition),
            read_resources: spec.read_resources,
            read_components: spec.read_components,
            capabilities: crate::wit_bridge::capabilities_to_wit(spec.capabilities),
        });
        #[cfg(not(target_arch = "wasm32"))]
        let _ = spec;
    }
}

/// Reflection-driven Bevy ECS world access, dynamic mod components/resources, input polling, and 2DA tables.
pub mod ecs {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use serde::Serialize;
    use serde::de::DeserializeOwned;

    type TableKey = (i32, String, i32, String);

    #[derive(Default)]
    struct TableCache {
        ints: HashMap<TableKey, i32>,
        floats: HashMap<TableKey, f32>,
        strings: HashMap<TableKey, String>,
        row_ids: HashMap<i32, Vec<i32>>,
        talks: HashMap<u32, String>,
    }

    std::thread_local! {
        static TABLE_CACHE: RefCell<TableCache> = RefCell::new(TableCache::default());
    }

    /// Clears the guest-side static 2DA / talk-string cache (useful after changing locale or virtual overrides).
    pub fn clear_table_cache() {
        TABLE_CACHE.with(|c| *c.borrow_mut() = TableCache::default());
    }

    /// Result of a single batched `get_components_json` call on one entity, allowing typed lookups by `EcsComponent`.
    pub struct ComponentBatch {
        entries: Vec<(&'static str, Option<String>)>,
    }

    impl ComponentBatch {
        /// Fetches all `type_paths` from `entity_id` in a single WASM->host FFI call.
        pub fn read(entity_id: u64, type_paths: &[&'static str]) -> Self {
            let values = get_components_json(entity_id, type_paths);
            let entries = type_paths
                .iter()
                .copied()
                .zip(values.into_iter().chain(std::iter::repeat(None)))
                .collect();
            Self { entries }
        }

        /// Deserializes a component included in the batch.
        pub fn get<T: crate::engine::EcsComponent>(&self) -> Option<T> {
            let json = self
                .entries
                .iter()
                .find(|(path, _)| *path == T::TYPE_PATH)
                .and_then(|(_, val)| val.as_deref())?;
            serde_json::from_str(json).ok()
        }
    }

    pub fn list_types() -> Vec<String> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_ecs::list_types()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Vec::new()
    }

    pub fn describe_type(type_path: &str) -> Option<String> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_ecs::describe_type(type_path)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = type_path;
            None
        }
    }

    pub fn entity_from_object(object_id: u32) -> Option<u64> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_ecs::entity_from_object(object_id)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = object_id;
            None
        }
    }

    pub fn get_creature_property(object_id: u32, property_id: i32) -> Option<crate::types::PropertyValues> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_ecs::get_creature_property(object_id, property_id)
                .map(crate::wit_bridge::property_values_from_wit)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = (object_id, property_id);
            None
        }
    }

    pub fn query(with_types: &[&str], without_types: &[&str]) -> Vec<u64> {
        #[cfg(target_arch = "wasm32")]
        {
            let with_vec: Vec<String> = with_types.iter().map(|&s| s.to_owned()).collect();
            let without_vec: Vec<String> = without_types.iter().map(|&s| s.to_owned()).collect();
            crate::wit_bridge::host_ecs::query(&with_vec, &without_vec)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = (with_types, without_types);
            Vec::new()
        }
    }

    pub fn get_component_json(entity_id: u64, type_path: &str) -> Option<String> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_ecs::get_component(entity_id, type_path)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = (entity_id, type_path);
            None
        }
    }

    /// Reads multiple components from `entity_id` in one host call, preserving `type_paths` order.
    pub fn get_components_json(entity_id: u64, type_paths: &[&str]) -> Vec<Option<String>> {
        #[cfg(target_arch = "wasm32")]
        {
            let paths: Vec<String> = type_paths.iter().map(|&s| s.to_owned()).collect();
            crate::wit_bridge::host_ecs::get_components(entity_id, &paths)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = entity_id;
            vec![None; type_paths.len()]
        }
    }

    /// Reads a stored plot flag by plot resref or GUID (requires `OBJECTS`).
    pub fn get_plot_flag(plot: &str, flag: i32) -> bool {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_ecs::get_plot_flag(plot, flag)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = (plot, flag);
            false
        }
    }

    pub fn get_component<T: DeserializeOwned>(entity_id: u64, type_path: &str) -> Option<T> {
        let json = get_component_json(entity_id, type_path)?;
        serde_json::from_str(&json).ok()
    }

    /// Reads a typed reflected engine component ([`crate::engine::EcsComponent`]) from `entity_id`.
    pub fn component<T: crate::engine::EcsComponent>(entity_id: u64) -> Option<T> {
        get_component(entity_id, T::TYPE_PATH)
    }

    /// Resolves `object_id` and reads a typed reflected engine component from its entity in one call.
    pub fn object_component<T: crate::engine::EcsComponent>(object_id: u32) -> Option<T> {
        let entity = entity_from_object(object_id)?;
        component(entity)
    }

    pub fn get_resource_json(type_path: &str) -> Option<String> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_ecs::get_resource(type_path)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = type_path;
            None
        }
    }

    pub fn get_resource<T: DeserializeOwned>(type_path: &str) -> Option<T> {
        let json = get_resource_json(type_path)?;
        serde_json::from_str(&json).ok()
    }

    /// Reads a typed reflected engine resource ([`crate::engine::EcsResource`]).
    pub fn resource<T: crate::engine::EcsResource>() -> Option<T> {
        get_resource(T::TYPE_PATH)
    }

    /// Reads a cross-mod shared JSON entry by key (requires `SHARED_STATE`).
    pub fn get_shared_state_json(key: &str) -> Option<String> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_ecs::get_shared_state(key)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = key;
            None
        }
    }

    /// Reads and deserializes a cross-mod shared JSON entry by key (requires `SHARED_STATE`).
    pub fn get_shared<T: DeserializeOwned>(key: &str) -> Option<T> {
        let json = get_shared_state_json(key)?;
        serde_json::from_str(&json).ok()
    }

    /// Writes a cross-mod shared JSON entry by key (requires `SHARED_STATE`).
    pub fn set_shared_state_json(key: &str, json: &str) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_ecs::set_shared_state(key, json);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (key, json);
    }

    /// Serializes and writes a cross-mod shared JSON entry by key (requires `SHARED_STATE`).
    pub fn set_shared<T: Serialize>(key: &str, value: &T) {
        if let Ok(json) = serde_json::to_string(value) {
            set_shared_state_json(key, &json);
        }
    }

    /// Removes a cross-mod shared JSON entry by key (requires `SHARED_STATE`).
    pub fn remove_shared_state(key: &str) -> bool {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_ecs::remove_shared_state(key)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = key;
            false
        }
    }

    pub fn is_key_down(key_name: &str) -> bool {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_ecs::is_key_down(key_name)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = key_name;
            false
        }
    }

    pub fn is_action_down(action: &str) -> bool {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_ecs::is_action_down(action)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = action;
            false
        }
    }

    pub fn m2da_int(table_id: i32, column: &str, row: i32, fallback_table: &str) -> Option<i32> {
        let key = (table_id, column.to_owned(), row, fallback_table.to_owned());
        if let Some(cached) = TABLE_CACHE.with(|c| c.borrow().ints.get(&key).copied()) {
            return Some(cached);
        }
        #[cfg(target_arch = "wasm32")]
        let val = crate::wit_bridge::host_ecs::m2da_int(table_id, column, row, fallback_table);
        #[cfg(not(target_arch = "wasm32"))]
        let val: Option<i32> = None;
        if let Some(v) = val {
            TABLE_CACHE.with(|c| c.borrow_mut().ints.insert(key, v));
        }
        val
    }

    pub fn m2da_float(table_id: i32, column: &str, row: i32, fallback_table: &str) -> Option<f32> {
        let key = (table_id, column.to_owned(), row, fallback_table.to_owned());
        if let Some(cached) = TABLE_CACHE.with(|c| c.borrow().floats.get(&key).copied()) {
            return Some(cached);
        }
        #[cfg(target_arch = "wasm32")]
        let val = crate::wit_bridge::host_ecs::m2da_float(table_id, column, row, fallback_table);
        #[cfg(not(target_arch = "wasm32"))]
        let val: Option<f32> = None;
        if let Some(v) = val {
            TABLE_CACHE.with(|c| c.borrow_mut().floats.insert(key, v));
        }
        val
    }

    pub fn m2da_string(table_id: i32, column: &str, row: i32, fallback_table: &str) -> Option<String> {
        let key = (table_id, column.to_owned(), row, fallback_table.to_owned());
        if let Some(cached) = TABLE_CACHE.with(|c| c.borrow().strings.get(&key).cloned()) {
            return Some(cached);
        }
        #[cfg(target_arch = "wasm32")]
        let val = crate::wit_bridge::host_ecs::m2da_string(table_id, column, row, fallback_table);
        #[cfg(not(target_arch = "wasm32"))]
        let val: Option<String> = None;
        if let Some(ref v) = val {
            TABLE_CACHE.with(|c| c.borrow_mut().strings.insert(key, v.clone()));
        }
        val
    }

    pub fn m2da_row_ids(table_id: i32) -> Vec<i32> {
        if let Some(cached) = TABLE_CACHE.with(|c| c.borrow().row_ids.get(&table_id).cloned()) {
            return cached;
        }
        #[cfg(target_arch = "wasm32")]
        let rows = crate::wit_bridge::host_ecs::m2da_row_ids(table_id);
        #[cfg(not(target_arch = "wasm32"))]
        let rows = Vec::new();
        if !rows.is_empty() {
            TABLE_CACHE.with(|c| c.borrow_mut().row_ids.insert(table_id, rows.clone()));
        }
        rows
    }

    pub fn talk_string(strref: u32) -> Option<String> {
        if let Some(cached) = TABLE_CACHE.with(|c| c.borrow().talks.get(&strref).cloned()) {
            return Some(cached);
        }
        #[cfg(target_arch = "wasm32")]
        let val = crate::wit_bridge::host_ecs::talk_string(strref);
        #[cfg(not(target_arch = "wasm32"))]
        let val: Option<String> = None;
        if let Some(ref v) = val {
            TABLE_CACHE.with(|c| c.borrow_mut().talks.insert(strref, v.clone()));
        }
        val
    }
}

/// Composable prioritized camera director (`ModCameraDirector`).
pub mod camera {
    use crate::types::{FreeCameraPose, Vec3};

    pub fn set_free_view(priority: i32, pose: FreeCameraPose) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_camera::set_free_view(
            priority,
            crate::wit_bridge::wit_types::FreeCameraPose {
                eye: crate::wit_bridge::vec3_to_wit(pose.eye),
                heading: pose.heading,
                pitch: pose.pitch,
                fov_degrees: pose.fov_degrees,
                hold_cursor: pose.hold_cursor,
            },
        );
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (priority, pose);
    }

    pub fn focus_creature(priority: i32, creature_id: u32) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_camera::focus_creature(priority, creature_id);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (priority, creature_id);
    }

    pub fn pan_to(priority: i32, position: Vec3) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_camera::pan_to(priority, crate::wit_bridge::vec3_to_wit(position));
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (priority, position);
    }

    pub fn release() {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_camera::release();
    }
}

/// Composable HUD, pause-key interception, and speed overrides.
pub mod hud {
    pub fn set_hide_hud(hide: bool) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_hud::set_hide_hud(hide);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = hide;
    }

    pub fn set_suppress_pause_indicator(suppress: bool) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_hud::set_suppress_pause_indicator(suppress);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = suppress;
    }

    pub fn set_pause_intercept(intercept: bool) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_hud::set_pause_intercept(intercept);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = intercept;
    }

    pub fn set_speed_override(priority: i32, multiplier: Option<f32>) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_hud::set_speed_override(priority, multiplier);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (priority, multiplier);
    }
}

/// Buffered engine actions (`ModActions`) and screenshot capture.
pub mod actions {
    use crate::types::{EffectSpec, LocalValue, Vec3};

    pub fn set_paused(paused: bool, by_player: bool) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::set_paused(paused, by_player);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (paused, by_player);
    }

    pub fn take_screenshot(hide_mod_ui: bool) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::take_screenshot(hide_mod_ui);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = hide_mod_ui;
    }

    pub fn clear_commands(creature: u32, hard: bool) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::clear_commands(creature, hard);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (creature, hard);
    }

    pub fn select_controlled(creature: u32) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::select_controlled(creature);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = creature;
    }

    pub fn poke_ai(creature: u32) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::poke_ai(creature);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = creature;
    }

    pub fn queue_attack(attacker: u32, target: u32) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::queue_attack(attacker, target);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (attacker, target);
    }

    pub fn queue_use_ability(
        caster: u32,
        ability: i32,
        target: Option<u32>,
        position: Option<Vec3>,
        conjure_secs: f32,
    ) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::queue_use_ability(
            caster,
            ability,
            target,
            position.map(crate::wit_bridge::vec3_to_wit),
            conjure_secs,
        );
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (caster, ability, target, position, conjure_secs);
    }

    pub fn queue_move_to_object(creature: u32, target: u32, within_meters: f32) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::queue_move_to_object(creature, target, within_meters);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (creature, target, within_meters);
    }

    pub fn display_floaty(target: u32, text: &str, color_rgb: u32) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::display_floaty(target, text, color_rgb);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (target, text, color_rgb);
    }

    pub fn signal_module_event(event_id: i32, object_id: Option<u32>, int0: i32, int1: i32) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::signal_module_event(event_id, object_id, int0, int1);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (event_id, object_id, int0, int1);
    }

    pub fn set_cooldown(creature: u32, ability: i32, item_tag: &str, remaining_secs: f32, total_secs: f32) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::set_cooldown(creature, ability, item_tag, remaining_secs, total_secs);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (creature, ability, item_tag, remaining_secs, total_secs);
    }

    pub fn remove_effect_type(creature: u32, effect_type: i32) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::remove_effect_type(creature, effect_type);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (creature, effect_type);
    }

    pub fn set_animation_frozen(creature: u32, frozen: bool) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::set_animation_frozen(creature, frozen);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (creature, frozen);
    }

    pub fn face_target(creature: u32, target: u32) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::face_target(creature, target);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (creature, target);
    }

    pub fn spawn_vfx(target: u32, vfx_row: i32, duration_secs: Option<f32>, location: Option<Vec3>, tag: i32) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::spawn_vfx(
            target,
            vfx_row,
            duration_secs,
            location.map(crate::wit_bridge::vec3_to_wit),
            tag,
        );
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (target, vfx_row, duration_secs, location, tag);
    }

    pub fn remove_vfx(target: u32, vfx_row: i32, tag: Option<i32>) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::remove_vfx(target, vfx_row, tag);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (target, vfx_row, tag);
    }

    pub fn play_creature_animation(creature: u32, animation_id: i32, interruptible: bool) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::play_creature_animation(creature, animation_id, interruptible);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (creature, animation_id, interruptible);
    }

    pub fn set_local_var(object: u32, name: &str, value: LocalValue) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::set_local_var(object, name, &crate::wit_bridge::local_value_to_wit(value));
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (object, name, value);
    }

    pub fn set_plot_flag(plot: &str, flag: i32, value: bool, call_script: bool) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::set_plot_flag(plot, flag, value, call_script);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (plot, flag, value, call_script);
    }

    pub fn apply_effect(spec: EffectSpec) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::apply_effect(&crate::wit_bridge::effect_spec_to_wit(spec));
        #[cfg(not(target_arch = "wasm32"))]
        let _ = spec;
    }

    pub fn spawn_object(object_type: i32, template: &str, position: Vec3, facing: f32, override_script: &str) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::spawn_object(
            object_type,
            template,
            crate::wit_bridge::vec3_to_wit(position),
            facing,
            override_script,
        );
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (object_type, template, position, facing, override_script);
    }

    pub fn destroy_object(object: u32, delay_ms: i32) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::destroy_object(object, delay_ms);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (object, delay_ms);
    }

    pub fn give_item(target: u32, resref: &str, count: i32, tag: &str) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::give_item(target, resref, count, tag);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (target, resref, count, tag);
    }

    pub fn set_ability(creature: u32, ability: i32, granted: bool) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::set_ability(creature, ability, granted);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (creature, ability, granted);
    }

    pub fn run_script(script: &str, target: u32) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_actions::run_script(script, target);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (script, target);
    }
}

/// Declarative options/keybindings and per-save JSON co-save.
pub mod options {
    use crate::types::OptionSection;

    pub fn register_section(section: OptionSection) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_options::register_section(&crate::wit_bridge::option_section_to_wit(section));
        #[cfg(not(target_arch = "wasm32"))]
        let _ = section;
    }

    pub fn get_toggle(key: &str) -> Option<bool> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_options::get_toggle(key)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = key;
            None
        }
    }

    pub fn set_toggle(key: &str, value: bool) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_options::set_toggle(key, value);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (key, value);
    }

    pub fn get_choice(key: &str) -> Option<u32> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_options::get_choice(key)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = key;
            None
        }
    }

    pub fn set_keymap_active(keymap: &str, active: bool) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_options::set_keymap_active(keymap, active);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (keymap, active);
    }

    pub fn cosave_write(json: &str) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_options::cosave_write(json);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = json;
    }

    pub fn cosave_read() -> Option<String> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_options::cosave_read()
        }
        #[cfg(not(target_arch = "wasm32"))]
        None
    }
}

/// Native Scaleform movie hosting, child SWF injection, ActionScript invokes, and GUI audio.
pub mod scaleform {
    use crate::types::{MovieSpec, ScaleformScaleMode, ScaleformValue};

    /// Common vanilla GUI sound table entries (`SoundEvents` row ID, column).
    pub mod sound {
        /// `SoundEvents.ST_CLOSE_BOOK` (inventory/journal close sound).
        pub const CLOSE_BOOK: (i32, &str) = (4, "Click");
    }

    pub fn register_movie_spec(spec: MovieSpec<'_>) {
        register_movie(
            spec.name,
            spec.swf,
            spec.scale_mode,
            spec.visible,
            spec.is_hud,
            spec.hide_in_screenshots,
        );
    }

    pub fn register_movie(
        name: &str,
        swf: &[u8],
        scale_mode: ScaleformScaleMode,
        visible: bool,
        is_hud: bool,
        hide_in_screenshots: bool,
    ) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_scaleform::register_movie(
            name,
            swf,
            crate::wit_bridge::scale_mode_to_wit(scale_mode),
            visible,
            is_hud,
            hide_in_screenshots,
        );
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (name, swf, scale_mode, visible, is_hud, hide_in_screenshots);
    }

    pub fn set_movie_visible(name: &str, visible: bool) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_scaleform::set_movie_visible(name, visible);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (name, visible);
    }

    pub fn register_child_swf(filename: &str, swf: &[u8]) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_scaleform::register_child_swf(filename, swf);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (filename, swf);
    }

    pub fn load_into(parent_movie: &str, clip_name: &str, swf_name: &str) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_scaleform::load_into(parent_movie, clip_name, swf_name);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (parent_movie, clip_name, swf_name);
    }

    pub fn queue_invoke(movie: &str, target: &str, method: &str, args: Vec<ScaleformValue>) {
        #[cfg(target_arch = "wasm32")]
        {
            let converted: Vec<_> = args
                .into_iter()
                .map(crate::wit_bridge::scaleform_value_to_wit)
                .collect();
            crate::wit_bridge::host_scaleform::queue_invoke(movie, target, method, &converted);
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (movie, target, method, args);
    }

    /// Ergonomic wrapper over [`queue_invoke`] accepting any iterator of `Into<ScaleformValue>` values.
    pub fn invoke<I, V>(movie: &str, target: &str, method: &str, args: I)
    where
        I: IntoIterator<Item = V>,
        V: Into<ScaleformValue>,
    {
        queue_invoke(movie, target, method, args.into_iter().map(Into::into).collect());
    }

    /// Invokes a method on `_root` of `movie` with no arguments.
    pub fn invoke_root0(movie: &str, method: &str) {
        queue_invoke(movie, "_root", method, Vec::new());
    }

    /// Invokes a method on `_root` of `movie` with one argument.
    pub fn invoke_root1(movie: &str, method: &str, arg: impl Into<ScaleformValue>) {
        queue_invoke(movie, "_root", method, vec![arg.into()]);
    }

    pub fn play_gui_sound(row: i32, column: &str) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_scaleform::play_gui_sound(row, column);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (row, column);
    }

    /// Plays a named `(row, column)` sound from [`sound`].
    pub fn play_sound((row, column): (i32, &str)) {
        play_gui_sound(row, column);
    }

    pub fn play_sound_event(path: &str) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_scaleform::play_sound_event(path);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = path;
    }

    pub fn register_external_prefix(prefix: &str, priority: i32) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_scaleform::register_external_prefix(prefix, priority);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (prefix, priority);
    }

    pub fn register_fscommand_prefix(prefix: &str, priority: i32) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_scaleform::register_fscommand_prefix(prefix, priority);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (prefix, priority);
    }
}

/// Per-stage snapshotted typed gameplay events.
pub mod events {
    use crate::types::*;

    pub fn damage_dealt() -> Vec<DamageDealtEvent> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_events::damage_dealt()
                .into_iter()
                .map(|e| DamageDealtEvent {
                    attacker: e.attacker,
                    target: e.target,
                    amount: e.amount,
                    damage_type: e.damage_type,
                    ability_id: e.ability_id,
                })
                .collect()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Vec::new()
    }

    pub fn spell_cast() -> Vec<SpellCastEvent> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_events::spell_cast()
                .into_iter()
                .map(|e| SpellCastEvent {
                    caster: e.caster,
                    ability: e.ability,
                    target: e.target,
                    location: e.location.map(crate::wit_bridge::vec3_from_wit),
                })
                .collect()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Vec::new()
    }

    pub fn effect_applied() -> Vec<EffectAppliedEvent> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_events::effect_applied()
                .into_iter()
                .map(|e| EffectAppliedEvent {
                    holder: e.holder,
                    creator: e.creator,
                    effect_id: e.effect_id,
                    effect_type: e.effect_type,
                    duration_type: e.duration_type,
                    duration: e.duration,
                    ability_id: e.ability_id,
                })
                .collect()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Vec::new()
    }

    pub fn effect_removed() -> Vec<EffectRemovedEvent> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_events::effect_removed()
                .into_iter()
                .map(|e| EffectRemovedEvent {
                    holder: e.holder,
                    creator: e.creator,
                    effect_id: e.effect_id,
                    effect_type: e.effect_type,
                    ability_id: e.ability_id,
                })
                .collect()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Vec::new()
    }

    pub fn creature_died() -> Vec<CreatureDiedEvent> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_events::creature_died()
                .into_iter()
                .map(|e| CreatureDiedEvent {
                    creature: e.creature,
                    killer: e.killer,
                })
                .collect()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Vec::new()
    }

    pub fn command_ended() -> Vec<CommandEndedEvent> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_events::command_ended()
                .into_iter()
                .map(|e| CommandEndedEvent {
                    object_id: e.object_id,
                    kind: e.kind,
                    status: e.status,
                    ability: e.ability,
                    target: e.target,
                    player_issued: e.player_issued,
                })
                .collect()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Vec::new()
    }

    pub fn cooldown_started() -> Vec<CooldownStartedEvent> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_events::cooldown_started()
                .into_iter()
                .map(|e| CooldownStartedEvent {
                    creature: e.creature,
                    ability: e.ability,
                    item_tag: e.item_tag,
                    duration: e.duration,
                })
                .collect()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Vec::new()
    }

    pub fn area_changed() -> Vec<AreaChangedEvent> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_events::area_changed()
                .into_iter()
                .map(|e| AreaChangedEvent {
                    previous_area: e.previous_area,
                    area: e.area,
                    area_tag: e.area_tag,
                })
                .collect()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Vec::new()
    }

    pub fn combat_state_changed() -> Vec<CombatStateChangedEvent> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_events::combat_state_changed()
                .into_iter()
                .map(|e| CombatStateChangedEvent { in_combat: e.in_combat })
                .collect()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Vec::new()
    }

    pub fn dialogue_line() -> Vec<DialogueLineEvent> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_events::dialogue_line()
                .into_iter()
                .map(|e| DialogueLineEvent {
                    speaker: e.speaker,
                    text: e.text,
                })
                .collect()
        }
        #[cfg(not(target_arch = "wasm32"))]
        Vec::new()
    }

    pub fn game_loaded() -> bool {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_events::game_loaded()
        }
        #[cfg(not(target_arch = "wasm32"))]
        false
    }
}

/// Declarative 3D ground overlays in Dragon Age coordinates.
pub mod world_draw {
    use crate::types::{ColorRgba, GroundDecalKind, Vec3};

    pub fn clear() {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_world_draw::clear();
    }

    pub fn draw_path(points: &[Vec3], color: ColorRgba) {
        #[cfg(target_arch = "wasm32")]
        {
            let pts: Vec<_> = points.iter().copied().map(crate::wit_bridge::vec3_to_wit).collect();
            crate::wit_bridge::host_world_draw::draw_path(&pts, crate::wit_bridge::color_to_wit(color));
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (points, color);
    }

    pub fn draw_ring(center: Vec3, radius: f32, color: ColorRgba) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_world_draw::draw_ring(
            crate::wit_bridge::vec3_to_wit(center),
            radius,
            crate::wit_bridge::color_to_wit(color),
        );
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (center, radius, color);
    }

    pub fn draw_marker(center: Vec3, radius: f32, color: ColorRgba) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_world_draw::draw_marker(
            crate::wit_bridge::vec3_to_wit(center),
            radius,
            crate::wit_bridge::color_to_wit(color),
        );
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (center, radius, color);
    }

    pub fn draw_ground_decal(center: Vec3, radius: f32, kind: GroundDecalKind, color: ColorRgba) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_world_draw::draw_ground_decal(
            crate::wit_bridge::vec3_to_wit(center),
            radius,
            crate::wit_bridge::decal_kind_to_wit(kind),
            crate::wit_bridge::color_to_wit(color),
        );
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (center, radius, kind, color);
    }
}

/// Sandboxed access to files inside this mod's own directory and virtual overrides.
pub mod assets {
    pub fn read_mod_file(rel_path: &str) -> Result<Vec<u8>, String> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_assets::read_mod_file(rel_path)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            Err(format!("read_mod_file({rel_path:?}) requires wasm32 target"))
        }
    }

    pub fn add_virtual_override(filename: &str, data: &[u8]) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_assets::add_virtual_override(filename, data);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (filename, data);
    }

    /// Returns the active game locale tag (e.g. `"en-us"`, `"ru-ru"`, `"fr-fr"`).
    pub fn game_locale() -> String {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_assets::game_locale()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            "en-us".to_owned()
        }
    }
}

/// Optional remote / MCP tool registration (exposed via `paragon/mod_tools` and `tools/paragon_mcp.py`)
/// and reusable JSON argument parsers.
pub mod remote {
    pub use crate::remote_args::{
        LookTarget, parse_args_object, parse_bool_switch, parse_finite_f32, parse_look_target, parse_object_id,
        parse_vec3,
    };
    use crate::types::RemoteToolSpec;

    pub fn register_tool(spec: RemoteToolSpec) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_remote::register_tool(&crate::wit_bridge::host_remote::ToolSpec {
            name: spec.name,
            description: spec.description,
            input_schema_json: spec.input_schema_json,
            read_only: spec.read_only,
        });
        #[cfg(not(target_arch = "wasm32"))]
        let _ = spec;
    }

    pub fn unregister_tool(name: &str) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_remote::unregister_tool(name);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = name;
    }
}

/// Synchronous command gating, combat hooks (`ModHooks`), and effect clock control (`EffectClockControl`).
pub mod hooks {
    pub fn register_command_gate(priority: i32) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_hooks::register_command_gate(priority);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = priority;
    }

    /// Enables or disables command-gate dispatch with zero WASM overhead when disabled (e.g. out of combat).
    pub fn set_command_gate_enabled(enabled: bool) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_hooks::set_command_gate_enabled(enabled);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = enabled;
    }

    pub fn register_effect_gate(priority: i32) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_hooks::register_effect_gate(priority);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = priority;
    }

    /// Enables or disables effect-gate dispatch with zero WASM overhead when disabled.
    pub fn set_effect_gate_enabled(enabled: bool) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_hooks::set_effect_gate_enabled(enabled);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = enabled;
    }

    pub fn set_damage_scale(multiplier: f32) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_hooks::set_damage_scale(multiplier);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = multiplier;
    }

    pub fn set_suppress_script_pause(suppress: bool) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_hooks::set_suppress_script_pause(suppress);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = suppress;
    }

    pub fn set_effects_held(held: bool) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_hooks::set_effects_held(held);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = held;
    }

    pub fn set_creature_own_clock(creature: u32, own: bool) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_hooks::set_creature_own_clock(creature, own);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (creature, own);
    }

    pub fn advance_shared_effects_ms(ms: u32) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_hooks::advance_shared_effects_ms(ms);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = ms;
    }

    pub fn advance_creature_effects_ms(creature: u32, ms: u32) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_hooks::advance_creature_effects_ms(creature, ms);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (creature, ms);
    }

    pub fn release_conjure(creature: u32) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_hooks::release_conjure(creature);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = creature;
    }
}

/// Minimal spatial, faction, navmesh, visibility, animation, and portrait-studio engine services (requires `COMBAT_QUERY`).
pub mod combat {
    use crate::types::{ActiveStepTiming, AttackApproach, PathResult, Vec3};

    pub fn is_hostile(a: u32, b: u32) -> bool {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_combat::is_hostile(a, b)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = (a, b);
            false
        }
    }

    pub fn attack_approach(attacker: u32, target: u32) -> AttackApproach {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::attack_approach_from_wit(crate::wit_bridge::host_combat::query_attack_approach(
                attacker, target,
            ))
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = (attacker, target);
            AttackApproach::default()
        }
    }

    pub fn find_path(from: Vec3, to: Vec3) -> PathResult {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::path_result_from_wit(crate::wit_bridge::host_combat::find_path(
                crate::wit_bridge::vec3_to_wit(from),
                crate::wit_bridge::vec3_to_wit(to),
            ))
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = (from, to);
            PathResult::default()
        }
    }

    pub fn request_portrait(creature: u32) {
        #[cfg(target_arch = "wasm32")]
        crate::wit_bridge::host_combat::request_portrait(creature);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = creature;
    }

    pub fn room_shown(creature: u32) -> bool {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_combat::room_shown(creature)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = creature;
            true
        }
    }

    /// Timing of `object`'s front executing command sub-action (`Orders::sub_actions`), if any.
    pub fn active_step_timing(object: u32) -> Option<ActiveStepTiming> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_combat::query_active_step(object)
                .map(crate::wit_bridge::active_step_timing_from_wit)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = object;
            None
        }
    }

    /// Duration in seconds of animation row `anim_id` (`anim_base.gda`) in `creature`'s own animation tree.
    pub fn creature_anim_seconds(creature: u32, anim_id: i32) -> Option<f32> {
        #[cfg(target_arch = "wasm32")]
        {
            crate::wit_bridge::host_combat::creature_anim_seconds(creature, anim_id)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = (creature, anim_id);
            None
        }
    }
}
