//! Mod directory discovery, the player's on/off choices, and sandboxed per-mod file reading.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use paragon_plugin::manifest::{DiscoveredMod, ManifestError, discover_mod_manifests_with_errors};
use serde::{Deserialize, Serialize};

/// Returns the default ordered list of mod search roots (lowest to highest precedence; later roots
/// override earlier entries with the same case-insensitive folder ID):
/// 1. `<exe_dir>/../Resources/mods/` (macOS `.app` bundled mods, if present)
/// 2. `<exe_dir>/mods/` (portable/Windows mods bundled alongside the binary, if any)
/// 3. [`profile_mods_dir`], where players install mods
/// 4. `PARAGON_MODS` environment variable (path-separated list for dev/testing; highest precedence)
pub fn default_mod_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        #[cfg(target_os = "macos")]
        if let Some(contents_dir) = exe_dir.parent() {
            dirs.push(contents_dir.join("Resources").join("mods"));
        }
        dirs.push(exe_dir.join("mods"));
    }
    if let Some(profile) = paragon_assets::profile_folder() {
        dirs.push(profile_mods_dir(&profile));
    }
    if let Some(env_val) = std::env::var_os("PARAGON_MODS")
        && !env_val.is_empty()
    {
        for dir in std::env::split_paths(&env_val) {
            if !dir.as_os_str().is_empty() {
                dirs.push(dir);
            }
        }
    }
    dirs
}

/// The folder players install mods in: `<profile>/Paragon/Mods/` (`~/Documents/BioWare/Dragon Age/Paragon/Mods/` on
/// macOS, `<Documents>\BioWare\Dragon Age\Paragon\Mods\` on Windows).
pub fn profile_mods_dir(profile: &Path) -> PathBuf {
    profile.join("Paragon").join("Mods")
}

/// Returns the default path for the player's on/off choices of Paragon mods: `<profile>/Settings/mods.json`.
pub fn default_mods_state_path() -> Option<PathBuf> {
    paragon_assets::profile_folder().map(|profile| profile.join("Settings").join("mods.json"))
}

#[derive(Default, Serialize, Deserialize)]
struct ModsStateFile {
    #[serde(default)]
    disabled: Vec<String>,
    /// Only mods with `disabled_default` that the player turned on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    enabled: Vec<String>,
}

/// Loads the mods the player has turned on (`true`) or off (`false`) from `path`, by lowercased ID. A mod in neither
/// list follows its manifest's `disabled_default`; one in both is off. A missing or unreadable file holds no choices.
pub fn load_mod_choices(path: &Path) -> BTreeMap<String, bool> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    let parsed: ModsStateFile = match serde_json::from_str(&text) {
        Ok(file) => file,
        Err(err) => {
            bevy_log::warn!("wasm mods: ignoring malformed {}: {err}", path.display());
            return BTreeMap::new();
        }
    };
    let enabled = parsed.enabled.into_iter().map(|id| (id, true));
    let disabled = parsed.disabled.into_iter().map(|id| (id, false));
    enabled
        .chain(disabled)
        .map(|(id, on)| (id.trim().to_ascii_lowercase(), on))
        .filter(|(id, _)| !id.is_empty())
        .collect()
}

/// Persists the player's on/off choices (lowercased IDs, sorted) to `path` as JSON.
pub fn save_mod_choices(path: &Path, choices: &BTreeMap<String, bool>) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    }
    let chosen = |on: bool| choices.iter().filter(|c| *c.1 == on).map(|c| c.0.clone()).collect();
    let payload = ModsStateFile {
        disabled: chosen(false),
        enabled: chosen(true),
    };
    let mut json =
        serde_json::to_string_pretty(&payload).map_err(|e| format!("failed to serialize mods state: {e}"))?;
    json.push('\n');
    std::fs::write(path, json).map_err(|e| format!("failed to write {}: {e}", path.display()))
}

/// Discovers `modinfo.json` manifests across `search_dirs` (later directories override earlier entries with the same
/// case-insensitive folder ID), returning them in deterministic case-insensitive alphabetical order along with any
/// skipped manifests.
pub fn discover_mods_across(
    search_dirs: &[PathBuf],
) -> Result<(Vec<DiscoveredMod>, Vec<(PathBuf, ManifestError)>), ManifestError> {
    let mut by_id: BTreeMap<String, DiscoveredMod> = BTreeMap::new();
    let mut skipped = Vec::new();

    for root in search_dirs {
        if !root.is_dir() {
            continue;
        }
        let report = discover_mod_manifests_with_errors(root)?;
        skipped.extend(report.skipped);
        for discovered in report.mods {
            let key = discovered.manifest.id.to_ascii_lowercase();
            by_id.insert(key, discovered);
        }
    }

    Ok((by_id.into_values().collect(), skipped))
}

/// Resolves a relative file path strictly inside `mod_root`, rejecting absolute paths, `..` traversal,
/// and symlinks pointing outside `mod_root`.
pub fn resolve_sandboxed_mod_file(mod_root: &Path, rel_path: &str) -> Result<PathBuf, String> {
    if rel_path.is_empty() {
        return Err("empty mod file path".to_owned());
    }
    let rel = Path::new(rel_path);
    if rel.is_absolute() {
        return Err(format!("absolute mod file path rejected: {rel_path:?}"));
    }
    for comp in rel.components() {
        match comp {
            Component::Normal(_) | Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("path traversal rejected: {rel_path:?}"));
            }
        }
    }
    let canonical_root =
        std::fs::canonicalize(mod_root).map_err(|e| format!("mod root {} unreadable: {e}", mod_root.display()))?;
    let candidate = canonical_root.join(rel);
    let canonical_file =
        std::fs::canonicalize(&candidate).map_err(|e| format!("mod file {rel_path:?} unreadable: {e}"))?;
    if !canonical_file.starts_with(&canonical_root) {
        return Err(format!("mod file {rel_path:?} escapes mod directory"));
    }
    if !canonical_file.is_file() {
        return Err(format!("mod file {rel_path:?} is not a regular file"));
    }
    Ok(canonical_file)
}
