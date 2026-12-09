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
        if let Some(sf) = world.get_resource::<ModScaleform>() {
            sf.bump_patch_generation();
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
