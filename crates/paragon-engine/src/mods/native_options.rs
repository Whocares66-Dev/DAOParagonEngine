//! Native `optionsmenu.swf` patching, `KeyBindings.ini` registration, and INI persistence for options.
//!
//! Replaces hand-drawn Bevy overlays by injecting every registered [`ModOptionSection`] directly into Dragon Age's
//! `optionsmenu` movie via [`paragon_plugin::paragon_gui::options_movie`] and wiring custom keybindings directly into
//! `ActionKeys` and `InputModes`.
//!
//! Built-in Paragon sections (`[Gameplay]`, `[Graphics]`, `[Debug]`, `[UI]`) persist to a single `paragon.ini`
//! in the Paragon settings directory (with one-time fallback loading from legacy `mods/paragon_*.ini` files when `paragon.ini`
//! is absent or missing a section). Third-party mods continue persisting to `mods/<mod_id>.ini`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bevy::prelude::*;
use paragon_core::gui::GameMode;
use paragon_core::input::InputState;
use paragon_core::input::bindings::MOD_ACTION_PREFIX;
use paragon_plugin::gui::{ModScaleform, SharedTree};
use paragon_plugin::options::ModOptionsRegistry;
use paragon_plugin::paragon_gui::options_movie::{self, Choice, KeySection, Section, Tab};
use paragon_types::options::{FpsLimit, KEY_FPS_LIMIT, META_FPS_LIMIT};

const PARAGON_INI_FILE: &str = "paragon.ini";

/// Built-in Paragon option `mod_id`s mapped to their canonical `[Section]` headers in `paragon.ini`.
const BUILTIN_PARAGON_SECTIONS: &[(&str, &str)] = &[
    (crate::mods::gameplay_options::GAMEPLAY_MOD_ID, "Gameplay"),
    (crate::render::enhancements::GRAPHICS_MOD_ID, "Graphics"),
    (crate::ui::stats_overlay::DEBUG_MOD_ID, "Debug"),
    #[cfg(feature = "gui")]
    (crate::ui::ui_scale::UI_MOD_ID, "UI"),
];

/// Tracks which option INI files, SWF patch snapshots, and custom actions have already been synced.
#[derive(Resource, Default)]
pub(crate) struct NativeOptionsHostState {
    loaded_mods: HashSet<String>,
    loaded_registry_version: Option<u64>,
    registered_actions: HashSet<String>,
    patched_signature: Option<(Vec<Section>, Choice, Vec<KeySection>)>,
    last_registry_version: u64,
}

impl NativeOptionsHostState {
    /// Forces external mod `.ini` files to be reloaded on the next tick (e.g. after toggling or reloading mods).
    pub(crate) fn invalidate_external_mods(&mut self) {
        self.loaded_mods.retain(|id| builtin_paragon_section_name(id).is_some());
        self.loaded_registry_version = None;
    }
}

fn builtin_paragon_section_name(mod_id: &str) -> Option<&'static str> {
    BUILTIN_PARAGON_SECTIONS
        .iter()
        .find_map(|&(id, section)| (id == mod_id).then_some(section))
}

fn paragon_ini_path(options_file: Option<&Path>) -> Option<PathBuf> {
    crate::ui::options::own_settings_file_at(PARAGON_INI_FILE, options_file)
}

/// Reads `[Launcher] GameDir` from `paragon.ini` (respecting `PARAGON_OPTIONS`),
/// returning `None` when the file, section, or key is absent or empty.
pub fn read_launcher_game_dir(options_file: Option<&Path>) -> Option<PathBuf> {
    read_launcher_value(options_file, "GameDir").map(PathBuf::from)
}

pub(crate) fn read_launcher_value(options_file: Option<&Path>, name: &str) -> Option<String> {
    let ini_text = std::fs::read_to_string(paragon_ini_path(options_file)?).ok()?;
    let mut in_launcher = false;
    for raw_line in ini_text.trim_start_matches('\u{feff}').lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(header) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')).map(str::trim) {
            in_launcher = header.eq_ignore_ascii_case("Launcher");
            continue;
        }
        if in_launcher
            && let Some((key, value)) = line.split_once('=')
            && key.trim().eq_ignore_ascii_case(name)
        {
            let trimmed = value.trim();
            return (!trimmed.is_empty()).then(|| trimmed.to_owned());
        }
    }
    None
}

/// Updates or removes a single key under `[Launcher]` in `paragon.ini`, preserving all other sections,
/// keys, and comments verbatim. Removes an empty `[Launcher]` section when removing its last key.
pub(crate) fn write_launcher_value(options_file: Option<&Path>, name: &str, value: Option<&str>) {
    let Some(path) = paragon_ini_path(options_file) else {
        return;
    };
    let existing = std::fs::read_to_string(&path).ok();
    if existing.is_none() && value.is_none() {
        return;
    }
    let updated = update_launcher_ini_key(existing.as_deref().unwrap_or(""), name, value);
    if existing.as_deref() == Some(updated.as_str()) {
        return;
    }
    crate::ui::options::write_file(&path, &updated);
}

fn update_launcher_ini_key(existing: &str, name: &str, value: Option<&str>) -> String {
    let mut lines: Vec<String> = existing
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::to_owned)
        .collect();

    // Locate the [Launcher] section header and end index (next [Section] header or EOF).
    let mut launcher_start: Option<usize> = None;
    let mut launcher_end: usize = lines.len();
    for (idx, raw) in lines.iter().enumerate() {
        let trimmed = raw.trim();
        if let Some(header) = trimmed
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .map(str::trim)
        {
            if launcher_start.is_some() {
                launcher_end = idx;
                break;
            }
            if header.eq_ignore_ascii_case("Launcher") {
                launcher_start = Some(idx);
            }
        }
    }

    if let Some(start) = launcher_start {
        let mut key_idx: Option<usize> = None;
        for (idx, raw) in lines[start + 1..launcher_end].iter().enumerate() {
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
                continue;
            }
            if let Some((k, _)) = trimmed.split_once('=')
                && k.trim().eq_ignore_ascii_case(name)
            {
                key_idx = Some(start + 1 + idx);
                break;
            }
        }
        match (key_idx, value) {
            (Some(idx), Some(val)) => {
                lines[idx] = format!("{name} = {val}");
            }
            (None, Some(val)) => {
                let mut insert_at = launcher_end;
                while insert_at > start + 1 && lines[insert_at - 1].trim().is_empty() {
                    insert_at -= 1;
                }
                lines.insert(insert_at, format!("{name} = {val}"));
            }
            (Some(idx), None) => {
                lines.remove(idx);
                launcher_end -= 1;
                let has_entries = lines[start + 1..launcher_end].iter().any(|raw| {
                    let t = raw.trim();
                    !t.is_empty() && !t.starts_with('#') && !t.starts_with(';') && t.contains('=')
                });
                if !has_entries {
                    lines.drain(start..launcher_end);
                    if start > 0 && start <= lines.len() && lines[start - 1].trim().is_empty() {
                        lines.remove(start - 1);
                    }
                }
            }
            (None, None) => {}
        }
    } else if let Some(val) = value {
        while lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.pop();
        }
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push("[Launcher]".to_owned());
        lines.push(format!("{name} = {val}"));
    }

    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    if lines.is_empty() {
        String::new()
    } else {
        let mut out = lines.join("\n");
        out.push('\n');
        out
    }
}

/// Native stepped-slider descriptor for `[Launcher] FpsLimit` injected beneath `OptVSync_mc` on the Video tab.
pub(crate) fn fps_limit_choice() -> Choice {
    let catalog = paragon_core::i18n::active_catalog();
    Choice {
        option: KEY_FPS_LIMIT.to_owned(),
        label: catalog.tr(META_FPS_LIMIT.label).to_owned(),
        tooltip: catalog.tr(META_FPS_LIMIT.tooltip).to_owned(),
        values: FpsLimit::preset_labels(&catalog),
        dropdown: false,
    }
}

fn mod_ini_path(mod_id: &str, options_file: Option<&Path>) -> Option<PathBuf> {
    let base = paragon_ini_path(options_file)?.parent()?.to_path_buf();
    Some(base.join("mods").join(format!("{mod_id}.ini")))
}

fn serialize_paragon_ini(registry: &ModOptionsRegistry, existing_ini: Option<&str>) -> Option<String> {
    let mut out = registry.serialize_ini_sections(BUILTIN_PARAGON_SECTIONS)?;
    let Some(existing) = existing_ini else {
        return Some(out);
    };
    let registered_headers: Vec<&str> = BUILTIN_PARAGON_SECTIONS
        .iter()
        .filter_map(|&(mod_id, header)| registry.sections().iter().any(|s| s.mod_id == mod_id).then_some(header))
        .collect();
    for block in unregistered_ini_blocks(existing, &registered_headers) {
        out.push('\n');
        out.push_str(&block);
        out.push('\n');
    }
    Some(out)
}

fn unregistered_ini_blocks(existing: &str, registered_headers: &[&str]) -> Vec<String> {
    let mut preserved = Vec::new();
    let mut current_lines: Vec<&str> = Vec::new();
    let mut keep_current = false;

    let flush = |lines: &mut Vec<&str>, keep: bool, out: &mut Vec<String>| {
        if keep {
            while lines.last().is_some_and(|l| l.trim().is_empty()) {
                lines.pop();
            }
            if !lines.is_empty() {
                out.push(lines.join("\n"));
            }
        }
        lines.clear();
    };

    for raw_line in existing.trim_start_matches('\u{feff}').lines() {
        let trimmed = raw_line.trim();
        if let Some(header) = trimmed
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .map(str::trim)
            .filter(|h| !h.is_empty())
        {
            flush(&mut current_lines, keep_current, &mut preserved);
            keep_current = !registered_headers.iter().any(|h| h.eq_ignore_ascii_case(header));
            if keep_current {
                current_lines.push(raw_line);
            }
        } else if keep_current {
            current_lines.push(raw_line);
        }
    }
    flush(&mut current_lines, keep_current, &mut preserved);
    preserved
}

/// Loads built-in Paragon options from `paragon.ini` (migrating missing sections from legacy `mods/paragon_*.ini`
/// files on load), loads third-party mod INI files from `mods/<mod_id>.ini`, and persists dirty changes automatically.
pub(crate) fn load_and_persist_mod_options(
    mut registry: ResMut<ModOptionsRegistry>,
    mut state: ResMut<NativeOptionsHostState>,
    settings: Option<Res<crate::settings::Settings>>,
) {
    let version = registry.version();
    let needs_load = state.loaded_registry_version != Some(version);
    let needs_persist = registry.is_dirty();
    if !needs_load && !needs_persist {
        return;
    }

    let options_file = settings.as_ref().and_then(|s| s.options_file.as_deref());
    let mut paragon_text_cache: Option<Option<String>> = None;

    if needs_load {
        state
            .loaded_mods
            .retain(|id| registry.sections().iter().any(|s| s.mod_id == *id));
        let unloaded: Vec<String> = registry
            .sections()
            .iter()
            .filter(|s| !state.loaded_mods.contains(&s.mod_id))
            .map(|s| s.mod_id.clone())
            .collect();
        for mod_id in unloaded {
            if let Some(section_name) = builtin_paragon_section_name(&mod_id) {
                let paragon_text = paragon_text_cache.get_or_insert_with(|| {
                    let path = paragon_ini_path(options_file)?;
                    std::fs::read_to_string(path).ok()
                });
                let loaded_from_paragon = paragon_text
                    .as_deref()
                    .is_some_and(|text| registry.apply_ini_section(&mod_id, section_name, text));
                if !loaded_from_paragon
                    && let Some(legacy_path) = mod_ini_path(&mod_id, options_file)
                    && let Ok(legacy_text) = std::fs::read_to_string(&legacy_path)
                {
                    registry.apply_ini(&mod_id, &legacy_text);
                }
            } else if let Some(path) = mod_ini_path(&mod_id, options_file)
                && let Ok(text) = std::fs::read_to_string(&path)
            {
                registry.apply_ini(&mod_id, &text);
            }
            use crate::render::enhancements::{GRAPHICS_MOD_ID, KEY_GI, KEY_PATH_TRACING, KEY_RAY_AO};
            if mod_id == GRAPHICS_MOD_ID && registry.get_bool(&mod_id, KEY_PATH_TRACING) == Some(true) {
                if registry.get_bool(&mod_id, KEY_RAY_AO) == Some(false) {
                    registry.set_bool(&mod_id, KEY_RAY_AO, true);
                }
                if registry.get_choice(&mod_id, KEY_GI) == Some(0) {
                    registry.set_choice(&mod_id, KEY_GI, 1);
                }
            }
            state.loaded_mods.insert(mod_id);
        }
        state.loaded_registry_version = Some(registry.version());
    }

    if needs_persist {
        let dirty_mods = registry.take_dirty_mods();
        if dirty_mods.iter().any(|id| builtin_paragon_section_name(id).is_some())
            && let Some(path) = paragon_ini_path(options_file)
        {
            let existing = match paragon_text_cache {
                Some(cached) => cached,
                None => std::fs::read_to_string(&path).ok(),
            };
            if let Some(ini) = serialize_paragon_ini(&registry, existing.as_deref()) {
                crate::ui::options::write_file(&path, &ini);
            }
        }
        for mod_id in &dirty_mods {
            if builtin_paragon_section_name(mod_id).is_none()
                && let Some(path) = mod_ini_path(mod_id, options_file)
                && let Some(ini) = registry.serialize_ini(mod_id)
            {
                crate::ui::options::write_file(&path, &ini);
            }
        }
    }
}

/// Maps `ClientOptions.RestoreDefaults <group>` indices to the matching native mod-options tab.
fn restore_group_tab(group: i32) -> Option<Tab> {
    match group {
        0 => Some(Tab::Game),
        1 => Some(Tab::Paragon),
        4 => Some(Tab::Video),
        _ => None,
    }
}

/// Applies queued mod-option edits and tab-restore requests to `registry`, returning any `(key, value)` pairs
/// that must snap back in `Tree::mod_options` (e.g. out-of-combat-only refusals or clamped values).
pub(crate) fn apply_pending_mod_options(
    registry: &mut ModOptionsRegistry,
    changes: impl IntoIterator<Item = (String, String)>,
    restores: impl IntoIterator<Item = i32>,
    in_combat: bool,
) -> Vec<(String, String)> {
    let mut snap_back = Vec::new();
    for (option, raw_value) in changes {
        if let Some(effective) = registry.handle_client_option_message(&option, &raw_value, in_combat)
            && effective != raw_value
        {
            snap_back.push((option, effective));
        }
    }
    for group in restores {
        if let Some(tab) = restore_group_tab(group) {
            snap_back.extend(registry.restore_tab_defaults(tab, in_combat));
        }
    }
    snap_back
}

/// Appends built-in `DragonAge.ini`-backed client options exposed on the Paragon tab (persisted directly in
/// `DragonAge.ini` rather than duplicated into `paragon.ini`).
fn inject_builtin_client_options(sections: &mut [Section]) {
    let intro_toggle = crate::mods::gameplay_options::intro_movies_toggle();
    if let Some(interface) = sections
        .iter_mut()
        .find(|s| s.tab == Tab::Paragon && s.title == "Interface")
        && !interface.toggles.iter().any(|t| t.option == intro_toggle.option)
    {
        interface.toggles.insert(0, intro_toggle);
    }
}

/// Translates display strings on projected `optionsmenu` / `gp_optionsmenu` sections using the active locale,
/// leaving `ModOptionsRegistry` and `paragon.ini` persistence strictly English-keyed and locale-independent.
fn localize_option_sections(sections: &mut [Section]) {
    let tr = |s: &str| paragon_core::i18n::tr(s).into_owned();
    for section in sections {
        section.title = tr(&section.title);
        for toggle in &mut section.toggles {
            toggle.label = tr(&toggle.label);
            toggle.tooltip = tr(&toggle.tooltip);
        }
        for choice in &mut section.choices {
            choice.label = tr(&choice.label);
            choice.tooltip = tr(&choice.tooltip);
            for value in &mut choice.values {
                *value = tr(value);
            }
        }
        for button in &mut section.buttons {
            button.label = tr(&button.label);
            button.tooltip = tr(&button.tooltip);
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
    rules_replaced: Option<Res<crate::scripting::rules::RulesReplaced>>,
    pacer: Option<Res<crate::frame::fps_limit::FramePacer>>,
    mut last_section_version: Local<Option<u64>>,
    mut last_actions_key: Local<Option<(u64, u32, bool, bool)>>,
) {
    // 1. Register or update the `optionsmenu.swf` bytecode patcher whenever the registry version advances and the
    //    section/keybinding schema actually differs.
    let version = registry.version();
    if *last_section_version != Some(version) {
        *last_section_version = Some(version);
        let mut sections = registry.native_option_sections();
        inject_builtin_client_options(&mut sections);
        localize_option_sections(&mut sections);
        let fps_choice = fps_limit_choice();
        let key_sections = registry.native_key_sections();
        let changed = state
            .patched_signature
            .as_ref()
            .is_none_or(|(prev_s, prev_fps, prev_k)| {
                prev_s != &sections || prev_fps != &fps_choice || prev_k != &key_sections
            });
        if changed {
            let patch_sections = sections.clone();
            let patch_fps_choice = fps_choice.clone();
            let patch_keys = key_sections.clone();
            state.patched_signature = Some((sections, fps_choice, key_sections));
            scaleform.add_movie_patch(
                "paragon_native_optionsmenu",
                0,
                Arc::new(move |movie_name, mut swf| {
                    if movie_name.eq_ignore_ascii_case("gp_optionsmenu") {
                        // Console UI already uses large 18pt TV-sized fonts, so hide the PC-only Font Scale slider.
                        let console_sections: Vec<Section> = patch_sections
                            .iter()
                            .map(|s| {
                                let mut s = s.clone();
                                s.choices.retain(|c| c.option != crate::ui::ui_scale::KEY_FONT_SCALE);
                                s
                            })
                            .collect();
                        if let Some(patched) =
                            options_movie::patch_console_options(&swf, &console_sections, Some(&patch_fps_choice))
                        {
                            info!(
                                "mods: patched gp_optionsmenu.gfx with {} Paragon option section(s)",
                                console_sections.len()
                            );
                            return patched;
                        }
                        warn!("mods: could not patch Paragon tab into gp_optionsmenu.gfx");
                        return swf;
                    }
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
                    if let Some(patched) = options_movie::add_video_screen_choice(&swf, &patch_fps_choice) {
                        info!("mods: patched optionsmenu.swf Video tab with FPS Limit slider");
                        swf = patched;
                    } else {
                        warn!("mods: could not patch FPS Limit slider into optionsmenu.swf");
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
    }

    // 2. Register custom mod keybinding actions into `ActionKeys` + `InputModes` and load saved bindings.
    let rules_gen = rules_replaced.as_ref().map_or(0, |r| r.0);
    let has_keys = action_keys.is_some();
    let has_input = input_state.is_some();
    let input_reloaded = input_state.as_ref().is_some_and(DetectChanges::is_added)
        || last_actions_key.is_some_and(|(_, prev_rules, _, prev_has_input)| {
            prev_rules != rules_gen || (!prev_has_input && has_input)
        });
    let actions_key = (version, rules_gen, has_keys, has_input);
    if *last_actions_key != Some(actions_key) || input_reloaded {
        *last_actions_key = Some(actions_key);
        let mut newly_registered = false;
        for spec in registry.custom_action_specs() {
            let is_new = state.registered_actions.insert(spec.name.clone());
            if (is_new || input_reloaded)
                && let Some(modes) = input_state.as_deref_mut()
            {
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
    let snap_back = apply_pending_mod_options(&mut registry, changes, restores, in_combat);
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
    if let Some(pacer) = pacer.as_deref()
        && pacer.draft().is_none()
    {
        let token = pacer.limit().to_choice().to_string();
        let mut t = tree.lock();
        if t.mod_options.get(KEY_FPS_LIMIT) != Some(&token) {
            t.mod_options.insert(KEY_FPS_LIMIT.to_owned(), token);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::gameplay_options::{self, GAMEPLAY_MOD_ID, KEY_CONTROLLED_TACTICS};
    #[cfg(feature = "gui")]
    use crate::mods::gameplay_options::{KEY_DETAILED_STATS, KEY_TAP_TO_HIGHLIGHT};
    use crate::render::enhancements::{self, GraphicsEnhancements};
    #[cfg(feature = "gui")]
    use crate::render::enhancements::{
        AoMode, BloomMode, GRAPHICS_MOD_ID, KEY_AO, KEY_BLOOM, KEY_HDR_OUTPUT, KEY_LENS_FLARE, KEY_LOD_DISTANCE,
        KEY_REALTIME_SHADOWS, KEY_SHARPENING, KEY_SMAA, LodDistanceMode, SharpeningMode,
    };
    use crate::ui::stats_overlay::{self, DEBUG_MOD_ID, KEY_SHOW_STATS};
    #[cfg(feature = "gui")]
    use crate::ui::ui_scale::{self, KEY_UI_SCALE, UI_MOD_ID};
    use paragon_plugin::options::{KeyChord, ModOptionEntry, ModOptionSection, ModOptionsTab};
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempSettingsDir(PathBuf);

    impl TempSettingsDir {
        fn new(label: &str) -> Self {
            static SEQ: AtomicU64 = AtomicU64::new(0);
            let seq = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("paragon-ini-test-{label}-{}-{seq}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("create temp settings dir");
            Self(dir)
        }

        fn options_file(&self) -> PathBuf {
            self.0.join("options.ini")
        }

        fn paragon_ini(&self) -> PathBuf {
            self.0.join("paragon.ini")
        }

        fn mod_ini(&self, mod_id: &str) -> PathBuf {
            self.0.join("mods").join(format!("{mod_id}.ini"))
        }
    }

    impl Drop for TempSettingsDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn test_app_with_all_builtins(dir: &TempSettingsDir) -> App {
        let mut app = App::new();
        app.init_resource::<ModOptionsRegistry>()
            .init_resource::<NativeOptionsHostState>()
            .init_resource::<GraphicsEnhancements>()
            .insert_resource(crate::settings::Settings {
                options_file: Some(dir.options_file()),
                ..Default::default()
            })
            .add_systems(
                Startup,
                (
                    gameplay_options::register_options,
                    enhancements::register_graphics_options,
                    stats_overlay::register_options,
                    #[cfg(feature = "gui")]
                    ui_scale::register_options,
                )
                    .chain(),
            )
            .add_systems(Update, load_and_persist_mod_options);
        app
    }

    #[cfg(feature = "gui")]
    #[test]
    fn paragon_ini_roundtrips_all_four_builtin_sections() {
        let dir = TempSettingsDir::new("roundtrip");

        let mut app = test_app_with_all_builtins(&dir);
        app.update();
        assert!(
            !dir.paragon_ini().exists(),
            "clean defaults should not write paragon.ini"
        );

        {
            let mut reg = app.world_mut().resource_mut::<ModOptionsRegistry>();
            assert!(reg.set_bool(GAMEPLAY_MOD_ID, KEY_CONTROLLED_TACTICS, true));
            assert!(reg.set_bool(GAMEPLAY_MOD_ID, KEY_DETAILED_STATS, true));
            assert!(reg.set_bool(GAMEPLAY_MOD_ID, KEY_TAP_TO_HIGHLIGHT, true));
            assert!(reg.set_bool(GRAPHICS_MOD_ID, KEY_HDR_OUTPUT, false));
            assert!(reg.set_bool(GRAPHICS_MOD_ID, KEY_LENS_FLARE, false));
            assert!(reg.set_bool(GRAPHICS_MOD_ID, KEY_REALTIME_SHADOWS, false));
            assert!(reg.set_bool(GRAPHICS_MOD_ID, KEY_SMAA, false));
            assert!(reg.set_choice(GRAPHICS_MOD_ID, KEY_LOD_DISTANCE, LodDistanceMode::Max.to_choice()));
            assert!(reg.set_choice(GRAPHICS_MOD_ID, KEY_AO, AoMode::High.to_choice()));
            assert!(reg.set_choice(GRAPHICS_MOD_ID, KEY_BLOOM, BloomMode::Highlights.to_choice()));
            assert!(reg.set_choice(GRAPHICS_MOD_ID, KEY_SHARPENING, SharpeningMode::Crisp.to_choice()));
            let sr_backend = crate::render::super_resolution::SuperResolutionBackend::detect_available();
            if sr_backend.is_supported() {
                assert!(reg.set_choice(
                    GRAPHICS_MOD_ID,
                    crate::render::enhancements::KEY_UPSCALING,
                    crate::render::super_resolution::SuperResolutionMode::X1_5.to_choice(),
                ));
            }
            assert!(reg.set_bool(DEBUG_MOD_ID, KEY_SHOW_STATS, true));
            assert!(reg.set_bool(DEBUG_MOD_ID, crate::ui::stats_overlay::KEY_ENABLE_CONSOLE, true));
            assert!(reg.set_choice(UI_MOD_ID, KEY_UI_SCALE, 3)); // 115%
        }
        app.update();

        assert!(dir.paragon_ini().is_file(), "paragon.ini must sit beside options.ini");
        for &(mod_id, _) in BUILTIN_PARAGON_SECTIONS {
            assert!(
                !dir.mod_ini(mod_id).exists(),
                "built-in section {mod_id} must never write mods/{mod_id}.ini"
            );
        }

        let written = std::fs::read_to_string(dir.paragon_ini()).expect("read paragon.ini");
        let sr_backend = crate::render::super_resolution::SuperResolutionBackend::detect_available();
        let sr_lines = if sr_backend.is_supported() {
            let comment: String = sr_backend
                .option_description()
                .lines()
                .map(|line| format!("# {line}\n"))
                .collect();
            format!("{comment}Upscaling = 1.5x\n")
        } else {
            String::new()
        };
        let expected = format!(
            "\
[Gameplay]
# Run tactics automatically for the controlled character.
ControlledCharacterTactics = true
# Show in-depth breakdowns of attributes, talents, etc.
DetailedStats = true
# Tap the highlight key to toggle object highlights. Holding still works as before.
TapToHighlight = true

[Graphics]
# Smooths jagged edges on foliage and geometry.
EnhancedSmaa = false
# Use HDR when the current display supports it.
HdrOutput = false
# Optical sun glare, halos, and bokeh.
LensFlare = false
# Dynamic sun and point-light shadows across terrain, foliage, and buildings.
RealtimeShadows = false
# Shadowed 3D volumetric mist and subtle far softening outdoors.
DistantFog = true
# Draw distance for full-detail models and trees.
LodDistance = Max
# Contact shadows in corners and crevices.
EnhancedAo = High
# Glow around bright lights and effects.
EnhancedBloom = Highlights
# Contrast-adaptive sharpening (CAS) for crisper texture detail.
EnhancedSharpening = Crisp
{sr_lines}
[Debug]
# Show performance stats, e.g. FPS
ShowStats = true
# Open the developer console with ~ (tilde) to run console commands
EnableConsole = true

[UI]
# Keep the interface the same visual size regardless of game resolution.
ui_scale = 115%
# Multiply text size across PC menus, tooltips, journal, and dialogue independently of UI scale.
font_scale = 1.0x
"
        );
        assert_eq!(written, expected);

        let mut app2 = test_app_with_all_builtins(&dir);
        app2.update();
        let reg2 = app2.world().resource::<ModOptionsRegistry>();
        assert_eq!(reg2.get_bool(GAMEPLAY_MOD_ID, KEY_CONTROLLED_TACTICS), Some(true));
        assert_eq!(reg2.get_bool(GAMEPLAY_MOD_ID, KEY_DETAILED_STATS), Some(true));
        assert_eq!(reg2.get_bool(GAMEPLAY_MOD_ID, KEY_TAP_TO_HIGHLIGHT), Some(true));
        assert_eq!(reg2.get_bool(GRAPHICS_MOD_ID, KEY_SMAA), Some(false));
        assert_eq!(
            reg2.get_choice(GRAPHICS_MOD_ID, KEY_LOD_DISTANCE),
            Some(LodDistanceMode::Max.to_choice())
        );
        assert_eq!(reg2.get_choice(GRAPHICS_MOD_ID, KEY_AO), Some(AoMode::High.to_choice()));
        assert_eq!(
            reg2.get_choice(GRAPHICS_MOD_ID, KEY_BLOOM),
            Some(BloomMode::Highlights.to_choice())
        );
        assert_eq!(
            reg2.get_choice(GRAPHICS_MOD_ID, KEY_SHARPENING),
            Some(SharpeningMode::Crisp.to_choice())
        );
        if sr_backend.is_supported() {
            assert_eq!(
                reg2.get_choice(GRAPHICS_MOD_ID, crate::render::enhancements::KEY_UPSCALING),
                Some(crate::render::super_resolution::SuperResolutionMode::X1_5.to_choice())
            );
        }
        assert_eq!(reg2.get_bool(GRAPHICS_MOD_ID, KEY_HDR_OUTPUT), Some(false));
        assert_eq!(reg2.get_bool(GRAPHICS_MOD_ID, KEY_LENS_FLARE), Some(false));
        assert_eq!(reg2.get_bool(GRAPHICS_MOD_ID, KEY_REALTIME_SHADOWS), Some(false));
        assert_eq!(reg2.get_bool(DEBUG_MOD_ID, KEY_SHOW_STATS), Some(true));
        assert_eq!(
            reg2.get_bool(DEBUG_MOD_ID, crate::ui::stats_overlay::KEY_ENABLE_CONSOLE),
            Some(true)
        );
        assert_eq!(reg2.get_choice(UI_MOD_ID, KEY_UI_SCALE), Some(3));
    }

    #[cfg(feature = "gui")]
    #[test]
    fn legacy_mods_paragon_ini_files_migrate_on_load_and_save_into_paragon_ini() {
        let dir = TempSettingsDir::new("legacy-migration");
        std::fs::create_dir_all(dir.0.join("mods")).unwrap();
        std::fs::write(
            dir.mod_ini(GAMEPLAY_MOD_ID),
            "[paragon_gameplay]\nControlledCharacterTactics = true\n",
        )
        .unwrap();
        std::fs::write(
            dir.mod_ini(GRAPHICS_MOD_ID),
            "[paragon_graphics]\nEnhancedSmaa = false\nLodDistance = 8x\nEnhancedAo = Low\n",
        )
        .unwrap();
        std::fs::write(dir.mod_ini(DEBUG_MOD_ID), "[paragon_debug]\nShowStats = true\n").unwrap();
        std::fs::write(dir.mod_ini(UI_MOD_ID), "[paragon_ui]\nui_scale = 85%\n").unwrap();

        let mut app = test_app_with_all_builtins(&dir);
        app.update();

        {
            let reg = app.world().resource::<ModOptionsRegistry>();
            assert_eq!(reg.get_bool(GAMEPLAY_MOD_ID, KEY_CONTROLLED_TACTICS), Some(true));
            assert_eq!(reg.get_bool(GRAPHICS_MOD_ID, KEY_SMAA), Some(false));
            assert_eq!(
                reg.get_choice(GRAPHICS_MOD_ID, KEY_LOD_DISTANCE),
                Some(LodDistanceMode::X8.to_choice())
            );
            assert_eq!(reg.get_choice(GRAPHICS_MOD_ID, KEY_AO), Some(AoMode::Low.to_choice()));
            assert_eq!(reg.get_bool(DEBUG_MOD_ID, KEY_SHOW_STATS), Some(true));
            assert_eq!(reg.get_choice(UI_MOD_ID, KEY_UI_SCALE), Some(1));
        }

        // Changing any built-in option writes all migrated settings into paragon.ini.
        assert!(
            app.world_mut()
                .resource_mut::<ModOptionsRegistry>()
                .set_bool(DEBUG_MOD_ID, KEY_SHOW_STATS, false)
        );
        app.update();

        assert!(dir.paragon_ini().is_file());
        let saved = std::fs::read_to_string(dir.paragon_ini()).unwrap();
        assert!(saved.contains("[Gameplay]\n"));
        assert!(saved.contains("ControlledCharacterTactics = true\n"));
        assert!(saved.contains("[Graphics]\n"));
        assert!(saved.contains("LodDistance = 8x\n"));
        assert!(saved.contains("[Debug]\n"));
        assert!(saved.contains("ShowStats = false\n"));
        assert!(saved.contains("[UI]\n"));
        assert!(saved.contains("ui_scale = 85%\n"));

        // Legacy file still says ShowStats = true, but next load must prefer paragon.ini (ShowStats = false).
        let mut app2 = test_app_with_all_builtins(&dir);
        app2.update();
        let reg2 = app2.world().resource::<ModOptionsRegistry>();
        assert_eq!(reg2.get_bool(GAMEPLAY_MOD_ID, KEY_CONTROLLED_TACTICS), Some(true));
        assert_eq!(reg2.get_bool(DEBUG_MOD_ID, KEY_SHOW_STATS), Some(false));
        assert_eq!(reg2.get_choice(UI_MOD_ID, KEY_UI_SCALE), Some(1));
    }

    #[test]
    fn partial_paragon_ini_migrates_only_missing_sections_from_legacy() {
        let dir = TempSettingsDir::new("partial-migration");
        std::fs::create_dir_all(dir.0.join("mods")).unwrap();
        // paragon.ini already defines [Gameplay] = false, while legacy has true; [Debug] is missing from paragon.ini.
        std::fs::write(dir.paragon_ini(), "[Gameplay]\nControlledCharacterTactics = false\n").unwrap();
        std::fs::write(
            dir.mod_ini(GAMEPLAY_MOD_ID),
            "[paragon_gameplay]\nControlledCharacterTactics = true\n",
        )
        .unwrap();
        std::fs::write(dir.mod_ini(DEBUG_MOD_ID), "[paragon_debug]\nShowStats = true\n").unwrap();

        let mut app = test_app_with_all_builtins(&dir);
        app.update();
        let reg = app.world().resource::<ModOptionsRegistry>();
        assert_eq!(reg.get_bool(GAMEPLAY_MOD_ID, KEY_CONTROLLED_TACTICS), Some(false));
        assert_eq!(reg.get_bool(DEBUG_MOD_ID, KEY_SHOW_STATS), Some(true));
    }

    #[test]
    fn third_party_mods_stay_in_mods_dir_and_never_leak_into_paragon_ini() {
        let dir = TempSettingsDir::new("third-party");

        let register_third_party = |mut reg: ResMut<ModOptionsRegistry>| {
            reg.register_section(ModOptionSection {
                mod_id: "turn_based".to_owned(),
                title: "Turn-Based Combat".to_owned(),
                tab: ModOptionsTab::Game,
                column: None,
                entries: vec![ModOptionEntry::toggle(
                    "TurnBasedCombat",
                    "Turn-based combat",
                    "Enable turn-based combat.",
                    true,
                )],
            });
        };

        let mut app = test_app_with_all_builtins(&dir);
        app.add_systems(Startup, register_third_party);
        app.update();

        // Changing a third-party mod writes only mods/turn_based.ini, not paragon.ini.
        assert!(
            app.world_mut()
                .resource_mut::<ModOptionsRegistry>()
                .set_bool("turn_based", "TurnBasedCombat", false)
        );
        app.update();
        assert!(dir.mod_ini("turn_based").is_file());
        assert!(!dir.paragon_ini().exists());

        // Changing a built-in Paragon option writes paragon.ini without leaking turn_based into it.
        assert!(app.world_mut().resource_mut::<ModOptionsRegistry>().set_bool(
            GAMEPLAY_MOD_ID,
            KEY_CONTROLLED_TACTICS,
            true
        ));
        app.update();
        let paragon_text = std::fs::read_to_string(dir.paragon_ini()).unwrap();
        assert!(!paragon_text.contains("turn_based"));
        assert!(!paragon_text.contains("TurnBasedCombat"));
        assert!(paragon_text.contains("[Gameplay]"));

        // Reload in a fresh app: both sources load cleanly and independently.
        let mut app2 = test_app_with_all_builtins(&dir);
        app2.add_systems(Startup, register_third_party);
        app2.update();
        let reg2 = app2.world().resource::<ModOptionsRegistry>();
        assert_eq!(reg2.get_bool("turn_based", "TurnBasedCombat"), Some(false));
        assert_eq!(reg2.get_bool(GAMEPLAY_MOD_ID, KEY_CONTROLLED_TACTICS), Some(true));
    }

    #[test]
    fn saving_partial_builtin_sections_preserves_unregistered_paragon_ini_sections() {
        let dir = TempSettingsDir::new("preserve-unregistered");
        std::fs::write(
            dir.paragon_ini(),
            "[Gameplay]\nControlledCharacterTactics = false\n\n[UI]\nui_scale = 85%\n",
        )
        .unwrap();

        // Simulate a headless/no-GUI app where only Gameplay is registered (UI is not).
        let mut app = App::new();
        app.init_resource::<ModOptionsRegistry>()
            .init_resource::<NativeOptionsHostState>()
            .insert_resource(crate::settings::Settings {
                options_file: Some(dir.options_file()),
                ..Default::default()
            })
            .add_systems(Startup, gameplay_options::register_options)
            .add_systems(Update, load_and_persist_mod_options);
        app.update();

        assert!(app.world_mut().resource_mut::<ModOptionsRegistry>().set_bool(
            GAMEPLAY_MOD_ID,
            KEY_CONTROLLED_TACTICS,
            true
        ));
        app.update();

        let saved = std::fs::read_to_string(dir.paragon_ini()).unwrap();
        assert!(saved.contains("[Gameplay]\n"));
        assert!(saved.contains("ControlledCharacterTactics = true\n"));
        assert!(saved.contains("[UI]\nui_scale = 85%\n"));
    }

    #[test]
    fn saving_paragon_options_preserves_launcher_section_untouched() {
        let dir = TempSettingsDir::new("preserve-launcher");
        std::fs::write(
            dir.paragon_ini(),
            "[Launcher]\n# Dragon Age: Origins install directory\nGameDir = /Games/Dragon Age Origins\nBindless = Enabled\n\n[Gameplay]\nControlledCharacterTactics = false\n",
        )
        .unwrap();

        let mut app = test_app_with_all_builtins(&dir);
        app.update();

        {
            let mut reg = app.world_mut().resource_mut::<ModOptionsRegistry>();
            assert!(reg.set_bool(GAMEPLAY_MOD_ID, KEY_CONTROLLED_TACTICS, true));
            assert!(reg.set_bool(DEBUG_MOD_ID, KEY_SHOW_STATS, true));
        }
        app.update();

        let saved = std::fs::read_to_string(dir.paragon_ini()).unwrap();
        assert!(saved.contains("[Gameplay]\n"));
        assert!(saved.contains("ControlledCharacterTactics = true\n"));
        assert!(saved.contains("[Debug]\n"));
        assert!(saved.contains("ShowStats = true\n"));
        assert!(
            saved
                .contains("[Launcher]\n# Dragon Age: Origins install directory\nGameDir = /Games/Dragon Age Origins\nBindless = Enabled\n"),
            "saved paragon.ini must preserve [Launcher] untouched, got:\n{saved}"
        );
        assert_eq!(
            read_launcher_game_dir(Some(&dir.options_file())),
            Some(PathBuf::from("/Games/Dragon Age Origins"))
        );
        assert_eq!(
            read_launcher_value(Some(&dir.options_file()), "Bindless").as_deref(),
            Some("Enabled")
        );
    }

    #[test]
    fn read_launcher_game_dir_handles_missing_empty_and_case_insensitive_entries() {
        let dir = TempSettingsDir::new("read-launcher-dir");
        assert_eq!(read_launcher_game_dir(Some(&dir.options_file())), None);

        std::fs::write(dir.paragon_ini(), "[Graphics]\nLodDistance = 4x\n").unwrap();
        assert_eq!(read_launcher_game_dir(Some(&dir.options_file())), None);

        std::fs::write(dir.paragon_ini(), "[Launcher]\nGameDir =   \n").unwrap();
        assert_eq!(read_launcher_game_dir(Some(&dir.options_file())), None);

        std::fs::write(
            dir.paragon_ini(),
            "\u{feff}[launcher]\n# comment\ngamedir = C:\\GOG Games\\Dragon Age Origins\n[Graphics]\nEnhancedSmaa = true\n",
        )
        .unwrap();
        assert_eq!(
            read_launcher_game_dir(Some(&dir.options_file())),
            Some(PathBuf::from(r"C:\GOG Games\Dragon Age Origins"))
        );
    }

    #[test]
    fn idle_frames_do_not_dirty_input_state_or_repatch_movie() {
        #[derive(Resource, Default)]
        struct InputDirtyCount(u32);

        let dir = TempSettingsDir::new("idle_sync");
        let mut app = App::new();
        app.init_resource::<ModOptionsRegistry>()
            .init_resource::<NativeOptionsHostState>()
            .init_resource::<ModScaleform>()
            .init_resource::<InputState>()
            .init_resource::<crate::input::ActionKeys>()
            .init_resource::<crate::scripting::rules::RulesReplaced>()
            .init_resource::<InputDirtyCount>()
            .insert_resource(crate::settings::Settings {
                options_file: Some(dir.options_file()),
                ..Default::default()
            })
            .add_systems(
                Update,
                (
                    sync_native_options_and_keys,
                    |input: Res<InputState>, mut dirty: ResMut<InputDirtyCount>| {
                        if input.is_changed() {
                            dirty.0 += 1;
                        }
                    },
                )
                    .chain(),
            );

        app.world_mut()
            .resource_mut::<ModOptionsRegistry>()
            .register_section(ModOptionSection {
                mod_id: "test_mod".to_owned(),
                title: "Test Mod".to_owned(),
                tab: ModOptionsTab::Paragon,
                column: None,
                entries: vec![
                    ModOptionEntry::toggle("TestToggle", "Test toggle", "", false),
                    ModOptionEntry::keybind("TestAction", "Test action", "", KeyChord::key(KeyCode::KeyT)),
                ],
            });

        // Frame 1: initial patch registration and custom action allow_text.
        app.update();
        let gen_after_init = app.world().resource::<ModScaleform>().patch_generation();
        let dirty_after_init = app.world().resource::<InputDirtyCount>().0;
        let gate_text = format!("{MOD_ACTION_PREFIX}TestAction");
        assert!(app.world().resource::<InputState>().modes.allows_text(&gate_text));

        // Frame 2 (idle): no repatch, no InputState dirtying.
        app.update();
        assert_eq!(
            app.world().resource::<ModScaleform>().patch_generation(),
            gen_after_init
        );
        assert_eq!(app.world().resource::<InputDirtyCount>().0, dirty_after_init);

        // Value-only toggle: schema unchanged so movie patch generation stays constant and InputState stays clean.
        app.world_mut()
            .resource_mut::<ModOptionsRegistry>()
            .set_bool("test_mod", "TestToggle", true);
        app.update();
        assert_eq!(
            app.world().resource::<ModScaleform>().patch_generation(),
            gen_after_init
        );
        assert_eq!(app.world().resource::<InputDirtyCount>().0, dirty_after_init);

        // World replacement (save load / new game) replaces InputState and bumps RulesReplaced: allow_text is restored.
        app.world_mut().insert_resource(InputState::default());
        app.world_mut()
            .resource_mut::<crate::scripting::rules::RulesReplaced>()
            .0 += 1;
        assert!(!app.world().resource::<InputState>().modes.allows_text(&gate_text));
        app.update();
        assert!(app.world().resource::<InputState>().modes.allows_text(&gate_text));
    }

    #[test]
    fn load_and_persist_writes_only_dirty_mods_and_waits_for_menu_commit() {
        let dir = TempSettingsDir::new("persist_dirty");
        let mut app = App::new();
        app.init_resource::<ModOptionsRegistry>()
            .init_resource::<NativeOptionsHostState>()
            .insert_resource(crate::settings::Settings {
                options_file: Some(dir.options_file()),
                ..Default::default()
            })
            .add_systems(Update, load_and_persist_mod_options);

        {
            let mut reg = app.world_mut().resource_mut::<ModOptionsRegistry>();
            reg.register_section(ModOptionSection {
                mod_id: "mod_a".to_owned(),
                title: "Mod A".to_owned(),
                tab: ModOptionsTab::Paragon,
                column: None,
                entries: vec![ModOptionEntry::toggle("OptA", "Opt A", "", false)],
            });
            reg.register_section(ModOptionSection {
                mod_id: "mod_b".to_owned(),
                title: "Mod B".to_owned(),
                tab: ModOptionsTab::Paragon,
                column: None,
                entries: vec![ModOptionEntry::toggle("OptB", "Opt B", "", false)],
            });
        }

        let ini_a = dir.mod_ini("mod_a");
        let ini_b = dir.mod_ini("mod_b");

        // Initial load writes nothing when no mod is dirty.
        app.update();
        assert!(!ini_a.exists());
        assert!(!ini_b.exists());

        // Menu-session edits are deferred until commit().
        {
            let mut reg = app.world_mut().resource_mut::<ModOptionsRegistry>();
            reg.backup();
            assert_eq!(
                reg.handle_client_option_message("OptA", "1", false).as_deref(),
                Some("1")
            );
        }
        app.update();
        assert!(!ini_a.exists(), "uncommitted menu edit must not write to disk");
        assert!(!ini_b.exists());

        // Cancel (revert) restores value without writing to disk.
        assert_eq!(app.world_mut().resource_mut::<ModOptionsRegistry>().revert(), 1);
        app.update();
        assert!(!ini_a.exists());
        assert!(!ini_b.exists());

        // Committing a menu edit writes ONLY the modified mod's INI.
        {
            let mut reg = app.world_mut().resource_mut::<ModOptionsRegistry>();
            reg.backup();
            assert_eq!(
                reg.handle_client_option_message("OptA", "1", false).as_deref(),
                Some("1")
            );
            assert_eq!(reg.commit(), 1);
        }
        app.update();
        assert!(ini_a.exists(), "committed dirty mod must be persisted");
        assert!(!ini_b.exists(), "untouched sibling mod must not be rewritten");
    }

    #[test]
    fn update_launcher_ini_key_preserves_other_sections_and_cleans_empty_launcher() {
        let initial = "[Graphics]\nEnhancedSmaa = true\n\n[Launcher]\nGameDir = /games/dao\n";
        let with_fps = update_launcher_ini_key(initial, KEY_FPS_LIMIT, Some("60"));
        assert_eq!(
            with_fps,
            "[Graphics]\nEnhancedSmaa = true\n\n[Launcher]\nGameDir = /games/dao\nFpsLimit = 60\n"
        );
        let updated = update_launcher_ini_key(&with_fps, KEY_FPS_LIMIT, Some("72"));
        assert_eq!(
            updated,
            "[Graphics]\nEnhancedSmaa = true\n\n[Launcher]\nGameDir = /games/dao\nFpsLimit = 72\n"
        );
        let removed_keep_dir = update_launcher_ini_key(&updated, KEY_FPS_LIMIT, None);
        assert_eq!(removed_keep_dir, initial);

        // Creating [Launcher] from scratch and removing its sole key removes the empty header.
        let created = update_launcher_ini_key("[Graphics]\nEnhancedSmaa = true\n", KEY_FPS_LIMIT, Some("90"));
        assert_eq!(
            created,
            "[Graphics]\nEnhancedSmaa = true\n\n[Launcher]\nFpsLimit = 90\n"
        );
        let cleaned = update_launcher_ini_key(&created, KEY_FPS_LIMIT, None);
        assert_eq!(cleaned, "[Graphics]\nEnhancedSmaa = true\n");
    }
}
