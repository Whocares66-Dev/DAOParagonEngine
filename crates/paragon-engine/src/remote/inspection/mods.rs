//! Remote API mod inspector (`paragon/mods`): lists loaded mods, registered options & keybindings,
//! Scaleform mod movies/patches/handlers, active gameplay hooks, and mounted override folders.

use bevy::prelude::*;
use bevy::remote::BrpResult;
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
    if reload && let Some(install) = world.get_resource::<Install>() {
        install.0.reload_override_folders();
        if let Some(cache) = world.get_resource::<crate::scripting::ScriptCache>() {
            cache.clear();
        }
        if let Some(sf) = world.get_resource::<ModScaleform>() {
            sf.bump_patch_generation();
        }
        if let Some(mut stats) = world.get_resource_mut::<crate::world::level::pictures::PictureStats>() {
            stats.clear();
        }
        if let Some(mut lib) = world.get_resource_mut::<crate::render::vfx::asset::EffectLibrary>() {
            lib.clear_all();
        }
        if let Some(mut cache) = world.get_resource_mut::<crate::world::level::loader::AreaRenderCache>() {
            cache.clear();
        }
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

    Ok(json!({
        "reloaded": reload,
        "mods": loaded_mods,
        "options": options,
        "active_keymaps": active_keymaps,
        "scaleform": scaleform,
        "hooks": hooks,
        "override_folders": override_folders,
    }))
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
