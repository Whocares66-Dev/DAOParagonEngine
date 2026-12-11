//! Native `optionsmenu.swf` patching, `KeyBindings.ini` registration, and INI persistence for mod options.
//!
//! Replaces hand-drawn Bevy overlays by injecting every registered [`ModOptionSection`] directly into Dragon Age's
//! `optionsmenu` movie via [`paragon_plugin::paragon_gui::options_movie`] and wiring custom keybindings directly into
//! `ActionKeys` and `InputModes`.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use bevy::prelude::*;
use paragon_core::gui::GameMode;
use paragon_core::input::InputState;
use paragon_core::input::bindings::MOD_ACTION_PREFIX;
use paragon_plugin::gui::{ModScaleform, SharedTree};
use paragon_plugin::options::ModOptionsRegistry;
use paragon_plugin::paragon_gui::options_movie::{self, KeySection, Section, Tab};

/// Tracks which mod option INI files, SWF patch snapshots, and custom actions have already been synced.
#[derive(Resource, Default)]
pub(crate) struct NativeOptionsHostState {
    loaded_mods: HashSet<String>,
    registered_actions: HashSet<String>,
    patched_signature: Option<(Vec<Section>, Vec<KeySection>)>,
    last_registry_version: u64,
}

fn mod_ini_path(mod_id: &str, options_file: Option<&std::path::Path>) -> Option<PathBuf> {
    let base = crate::ui::options::own_settings_file_at("DragonAge.ini", options_file)?
        .parent()?
        .to_path_buf();
    Some(base.join("mods").join(format!("{mod_id}.ini")))
}

/// Loads per-mod INI files once per registered mod and persists dirty changes automatically.
pub(crate) fn load_and_persist_mod_options(
    mut registry: ResMut<ModOptionsRegistry>,
    mut state: ResMut<NativeOptionsHostState>,
    settings: Option<Res<crate::settings::Settings>>,
) {
    let options_file = settings.as_ref().and_then(|s| s.options_file.as_deref());
    let mod_ids: Vec<String> = registry.sections().iter().map(|s| s.mod_id.clone()).collect();
    for mod_id in &mod_ids {
        if state.loaded_mods.insert(mod_id.clone())
            && let Some(path) = mod_ini_path(mod_id, options_file)
            && let Ok(text) = std::fs::read_to_string(&path)
        {
            registry.apply_ini(mod_id, &text);
        }
    }
    if registry.take_dirty() {
        for mod_id in &mod_ids {
            if let Some(path) = mod_ini_path(mod_id, options_file)
                && let Some(ini) = registry.serialize_ini(mod_id)
            {
                crate::ui::options::write_file(&path, &ini);
            }
        }
    }
}

/// Syncs mod options & keybindings into `ModScaleform`'s `optionsmenu` SWF patcher, `ActionKeys`, `InputModes`, and
/// `SharedTree`.
pub(crate) fn sync_native_options_and_keys(
    mut registry: ResMut<ModOptionsRegistry>,
    mut state: ResMut<NativeOptionsHostState>,
    scaleform: Res<ModScaleform>,
    tree: Option<Res<SharedTree>>,
    mode: Option<Res<State<GameMode>>>,
    mut action_keys: Option<ResMut<crate::input::ActionKeys>>,
    settings: Option<Res<crate::settings::Settings>>,
    mut input_state: Option<ResMut<InputState>>,
) {
    // 1. Register or update the `optionsmenu.swf` bytecode patcher whenever sections or key sections change.
    let sections = registry.native_option_sections();
    let key_sections = registry.native_key_sections();
    let signature = (sections.clone(), key_sections.clone());
    if state.patched_signature.as_ref() != Some(&signature) {
        state.patched_signature = Some(signature);
        let patch_sections = sections;
        let patch_keys = key_sections;
        scaleform.add_movie_patch(
            "paragon_native_optionsmenu",
            0,
            Arc::new(move |movie_name, mut swf| {
                if !movie_name.eq_ignore_ascii_case("optionsmenu") {
                    return swf;
                }
                if let Some(prepared) = options_movie::prepare_paragon_tab(&swf) {
                    swf = prepared;
                } else {
                    warn!("mods: could not prepare Paragon tab in optionsmenu.swf");
                }
                if !patch_sections.is_empty() {
                    if let Some((patched, shown)) = options_movie::add_sections(&swf, &patch_sections) {
                        let placed = shown.iter().filter(|&&ok| ok).count();
                        info!(
                            "mods: patched optionsmenu.swf with {placed}/{} mod option section(s)",
                            patch_sections.len()
                        );
                        swf = patched;
                    } else {
                        warn!("mods: could not patch mod option sections into optionsmenu.swf");
                    }
                }
                if !patch_keys.is_empty() {
                    if let Some(patched) = options_movie::list_keys(&swf, &patch_keys) {
                        let rows: usize = patch_keys.iter().map(|s| s.actions.len()).sum();
                        info!("mods: patched optionsmenu.swf Controls tab with {rows} mod keybinding(s)");
                        swf = patched;
                    } else {
                        warn!("mods: could not patch mod keybindings into optionsmenu.swf");
                    }
                }
                swf
            }),
        );
    }

    // 2. Register custom mod keybinding actions into `ActionKeys` + `InputModes` and load saved bindings.
    let specs = registry.custom_action_specs();
    let mut newly_registered = false;
    for spec in specs {
        let is_new = state.registered_actions.insert(spec.name.clone());
        if let Some(modes) = input_state.as_deref_mut() {
            let gate_text = format!("{MOD_ACTION_PREFIX}{}", spec.name);
            for &group in &spec.allowed_groups {
                modes.modes.allow_text(group.into(), &gate_text);
            }
        }
        if is_new {
            if let Some(keys) = action_keys.as_deref_mut() {
                keys.register_custom_action(spec);
                newly_registered = true;
            } else {
                state.registered_actions.remove(&spec.name);
            }
        }
    }
    if newly_registered && let Some(keys) = action_keys.as_deref_mut() {
        keys.load_key_bindings_at(settings.as_ref().and_then(|s| s.options_file.as_deref()));
    }

    // 3. Synchronize `SharedTree::mod_options` and drain live option messages from `optionsmenu.swf`.
    let Some(tree) = tree else {
        return;
    };
    let in_combat = mode.is_some_and(|m| *m.get() == GameMode::Combat);
    let (changes, restores) = {
        let mut t = tree.lock();
        (
            std::mem::take(&mut t.mod_option_changes),
            std::mem::take(&mut t.mod_option_restores),
        )
    };
    let mut snap_back = Vec::new();
    for (option, raw_value) in changes {
        if let Some(effective) = registry.handle_client_option_message(&option, &raw_value, in_combat)
            && effective != raw_value
        {
            snap_back.push((option, effective));
        }
    }
    for group in restores {
        let tab = match group {
            0 => Some(Tab::Game),
            1 => Some(Tab::Paragon),
            4 => Some(Tab::Video),
            _ => None,
        };
        if let Some(tab) = tab {
            snap_back.extend(registry.restore_tab_defaults(tab, in_combat));
        }
    }
    let current_version = registry.version();
    if state.last_registry_version != current_version || !snap_back.is_empty() {
        state.last_registry_version = current_version;
        let mut t = tree.lock();
        for (key, value) in registry.client_option_tokens() {
            t.mod_options.insert(key, value);
        }
        for (key, value) in snap_back {
            t.mod_options.insert(key, value);
        }
    }
}
