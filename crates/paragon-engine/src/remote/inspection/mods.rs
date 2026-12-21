//! Remote API mod inspector (`paragon/mods`): lists loaded mods, registered options & keybindings,
//! Scaleform mod movies/patches/handlers, active gameplay hooks, and mounted override folders.

use bevy::prelude::*;
use bevy::remote::{BrpError, BrpResult};
use paragon_core::modding::ModHooks;
use paragon_plugin::ModRegistry;
use paragon_plugin::gui::{Install, ModScaleform};
use paragon_plugin::options::{ModOptionValue, ModOptionsRegistry};
use serde_json::{Value, json};

#[expect(
    clippy::unnecessary_wraps,
    reason = "remote method handlers registered with Bevy's RemotePlugin return BrpResult"
)]
pub(in crate::remote) fn mods(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let reload = params
        .as_ref()
        .and_then(|v| v.get("reload"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if reload {
        if let Some(install) = world.get_resource::<Install>() {
            install.0.reload_override_folders();
            crate::world::level::clear_install_caches(world);
            if let Some(sf) = world.get_resource::<ModScaleform>() {
                sf.bump_patch_generation();
            }
        }
        paragon_wasm::reload_discovered_mods(world);
        if let Some(mut opt_state) = world.get_resource_mut::<crate::mods::native_options::NativeOptionsHostState>() {
            opt_state.invalidate_external_mods();
        }
        crate::ui::content::sync_paragon_mods_in_world(world);
    }

    let loaded_mods: Vec<Value> = world.get_resource::<ModRegistry>().map_or_default(|reg| {
        reg.mods()
            .iter()
            .map(|m| {
                json!({
                    "id": m.id,
                    "name": m.name,
                    "version": m.version,
                    "author": m.author,
                    "description": m.description,
                    "dependencies": m.dependencies,
                })
            })
            .collect()
    });

    let (options, active_keymaps) = world.get_resource::<ModOptionsRegistry>().map_or_default(|reg| {
        let secs: Vec<Value> = reg
            .sections()
            .iter()
            .map(|s| {
                let entries: Vec<Value> = s
                    .entries
                    .iter()
                    .map(|e| {
                        let val = match &e.value {
                            ModOptionValue::Toggle(b) => json!(b),
                            ModOptionValue::Choice { selected, labels } => json!({
                                "selected": selected,
                                "label": labels.get(*selected).cloned().unwrap_or_default(),
                            }),
                            ModOptionValue::Keybind(chord) => json!(chord.display()),
                        };
                        json!({
                            "key": e.key,
                            "label": e.label,
                            "value": val,
                            "keymap": e.keymap,
                        })
                    })
                    .collect();
                json!({
                    "mod_id": s.mod_id,
                    "title": s.title,
                    "entries": entries,
                })
            })
            .collect();
        let kms: Vec<String> = reg.active_keymaps().iter().cloned().collect();
        (secs, kms)
    });

    let scaleform = world.get_resource::<ModScaleform>().map(|sf| {
        let movies: Vec<Value> = sf
            .movies_snapshot()
            .into_iter()
            .map(|m| {
                json!({
                    "name": m.name,
                    "visible": m.visible,
                    "is_hud": m.is_hud,
                    "hide_in_screenshots": m.hide_in_screenshots,
                    "bytes": m.swf.len(),
                })
            })
            .collect();
        let patches: Vec<Value> = sf
            .patch_descriptors()
            .into_iter()
            .map(|(id, priority)| json!({ "id": id, "priority": priority }))
            .collect();
        let external_handlers: Vec<Value> = sf
            .external_handler_descriptors()
            .into_iter()
            .map(|(id, priority)| json!({ "id": id, "priority": priority }))
            .collect();
        let fscommand_handlers: Vec<Value> = sf
            .fscommand_handler_descriptors()
            .into_iter()
            .map(|(id, priority)| json!({ "id": id, "priority": priority }))
            .collect();
        json!({
            "movies": movies,
            "patches": patches,
            "external_handlers": external_handlers,
            "fscommand_handlers": fscommand_handlers,
            "screenshot_suppressed": sf.is_screenshot_suppressed(),
        })
    });

    let hooks = world.get_resource::<ModHooks>().map(|h| {
        let gates: Vec<Value> = h
            .gate_descriptors()
            .into_iter()
            .map(|(id, priority)| json!({ "id": id, "priority": priority }))
            .collect();
        let script_interceptors: Vec<Value> = h
            .script_interceptor_descriptors()
            .into_iter()
            .map(|(id, priority)| json!({ "id": id, "priority": priority }))
            .collect();
        json!({
            "command_gates": gates,
            "script_interceptors": script_interceptors,
            "suppress_script_pause": h.is_script_pause_suppressed(),
            "damage_scale": h.effective_damage_scale(),
        })
    });

    let override_folders: Vec<Value> = world.get_resource::<Install>().map_or_default(|i| {
        i.0.overlay_folders()
            .into_iter()
            .map(|(mod_id, path, files)| {
                json!({
                    "mod_id": mod_id,
                    "path": path.display().to_string(),
                    "files": files,
                })
            })
            .collect()
    });

    let wasm = world.get_resource::<paragon_wasm::WasmModManager>().map(|mgr| {
        let mods: Vec<Value> = mgr
            .mods_info()
            .into_iter()
            .map(|info| {
                let (status, fault) = match info.status {
                    paragon_wasm::WasmModStatus::Active => ("active", None),
                    paragon_wasm::WasmModStatus::AssetOnly => ("asset_only", None),
                    paragon_wasm::WasmModStatus::Disabled => ("disabled", None),
                    paragon_wasm::WasmModStatus::Faulted(reason) => ("faulted", Some(reason)),
                };
                let systems: Vec<Value> = info
                    .systems
                    .into_iter()
                    .map(|s| json!({ "name": s.name, "stage": format!("{:?}", s.stage) }))
                    .collect();
                let remote_tools: Vec<String> = info.remote_tools.into_iter().map(|t| t.name).collect();
                json!({
                    "id": info.manifest.id,
                    "name": info.manifest.name,
                    "version": info.manifest.version,
                    "author": info.manifest.author,
                    "link": info.manifest.link,
                    "image": info.manifest.image,
                    "description": info.manifest.description,
                    "root": info.root.display().to_string(),
                    "entry_point": info.entry_point.map(|p| p.display().to_string()),
                    "status": status,
                    "fault": fault,
                    "systems": systems,
                    "remote_tools": remote_tools,
                })
            })
            .collect();
        let search_dirs: Vec<String> = mgr.search_dirs().iter().map(|p| p.display().to_string()).collect();
        json!({
            "search_dirs": search_dirs,
            "mods": mods,
        })
    });

    Ok(json!({
        "reloaded": reload,
        "mods": loaded_mods,
        "wasm": wasm,
        "options": options,
        "active_keymaps": active_keymaps,
        "scaleform": scaleform,
        "hooks": hooks,
        "override_folders": override_folders,
    }))
}

/// Lists all remote / MCP tools registered by active WASM mods (`paragon/mod_tools`).
#[expect(
    clippy::unnecessary_wraps,
    reason = "remote method handlers registered with Bevy's RemotePlugin return BrpResult"
)]
pub(in crate::remote) fn mod_tools(In(_params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let tools: Vec<Value> = world
        .get_resource::<paragon_wasm::WasmModManager>()
        .map_or_default(|mgr| {
            mgr.remote_tools()
                .into_iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "mod_id": t.mod_id,
                        "description": t.description,
                        "inputSchema": t.input_schema,
                        "readOnly": t.read_only,
                    })
                })
                .collect()
        });
    Ok(json!({ "tools": tools }))
}

/// Invokes a mod-registered remote / MCP tool synchronously on the main thread (`paragon/mod_tool`).
pub(in crate::remote) fn mod_tool(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let params = params.ok_or_else(|| crate::remote::bad("paragon/mod_tool requires {\"name\", \"arguments\"}"))?;
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| crate::remote::bad("paragon/mod_tool requires non-empty string `name`"))?;
    let arguments = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
    let args_json = serde_json::to_string(&arguments).map_err(|e| crate::remote::bad(e.to_string()))?;
    paragon_wasm::call_discovered_mod_tool(world, name, &args_json).map_err(|message| BrpError {
        code: -32000,
        message,
        data: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn ncs_returning(value: i32) -> Vec<u8> {
        let mut out = Vec::with_capacity(21);
        out.extend_from_slice(b"NCS V1.0B");
        out.extend_from_slice(&21u32.to_be_bytes());
        out.extend_from_slice(&[0x04, 0x03]); // CONST INT
        out.extend_from_slice(&value.to_be_bytes());
        out.extend_from_slice(&[0x20, 0x00]); // RETN
        out
    }

    #[test]
    fn reload_invalidates_both_successful_and_failed_script_cache_entries() {
        let root = std::env::temp_dir().join(format!("paragon_mods_reload_scripts_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let overrides = root.join("mod_override");
        std::fs::create_dir_all(&overrides).unwrap();
        std::fs::write(overrides.join("existing_script.ncs"), ncs_returning(11)).unwrap();

        let index = Arc::new(paragon_assets::Index::build(&root, None, None).expect("empty index"));
        assert_eq!(index.add_override_folder("test_mod", &overrides), 1);

        let mut world = World::new();
        paragon_core::world::World::install(&mut world);
        let cache = crate::scripting::ScriptCache::default();
        world.insert_resource(Install(Arc::clone(&index)));
        world.insert_resource(cache.clone());

        let caller = paragon_core::world::World::from_ecs(&world).module();

        // Populate cache with one hit (value 11) and one miss (`added_later` absent).
        let first = crate::scripting::run_now_in(
            paragon_core::world::World::from_ecs_mut(&mut world),
            &index,
            &cache,
            None,
            "existing_script",
            caller,
        );
        assert_eq!(first, Ok(Some(11)));
        let missing = crate::scripting::run_now_in(
            paragon_core::world::World::from_ecs_mut(&mut world),
            &index,
            &cache,
            None,
            "added_later",
            caller,
        );
        assert!(missing.is_err());

        // Replace existing script and add the previously missing script on disk, then trigger reload.
        std::fs::write(overrides.join("existing_script.ncs"), ncs_returning(42)).unwrap();
        std::fs::write(overrides.join("added_later.ncs"), ncs_returning(99)).unwrap();

        let reply = mods(In(Some(json!({ "reload": true }))), &mut world).expect("reload ok");
        assert_eq!(reply["reloaded"], true);

        let updated = crate::scripting::run_now_in(
            paragon_core::world::World::from_ecs_mut(&mut world),
            &index,
            &cache,
            None,
            "existing_script",
            caller,
        );
        assert_eq!(updated, Ok(Some(42)));
        let now_present = crate::scripting::run_now_in(
            paragon_core::world::World::from_ecs_mut(&mut world),
            &index,
            &cache,
            None,
            "added_later",
            caller,
        );
        assert_eq!(now_present, Ok(Some(99)));

        let _ = std::fs::remove_dir_all(&root);
    }
}
