//! Standard `modinfo.json` manifest format, out-of-tree mod directory discovery, and alphabetical load ordering.

use std::fmt;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::ModMetadata;

/// Standard manifest filename inside each mod directory (`<Mods>/<mod_folder>/modinfo.json`).
pub const MOD_MANIFEST_FILENAME: &str = "modinfo.json";

/// Declarative manifest parsed from `<mod_dir>/modinfo.json`.
///
/// The mod's internal `id` is derived from its folder name (e.g., `Mods/photocam/` -> `"photocam"`),
/// load order is deterministic case-insensitive alphabetical by `id` (later overrides earlier),
/// and single `*.wasm` entry points and `override/` asset folders are auto-detected by convention.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModManifest {
    /// Internal identifier derived from the mod's directory name.
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub link: String,
    /// Optional relative path to a preview image inside the mod folder (e.g., `"icon.png"`).
    pub image: Option<String>,
    pub description: String,
    /// Whether the mod stays off until the player turns it on (`false` when the file does not say).
    pub disabled_default: bool,
}

#[derive(Default, Deserialize)]
struct RawModInfo {
    name: Option<String>,
    version: Option<String>,
    author: Option<String>,
    link: Option<String>,
    image: Option<String>,
    description: Option<String>,
    disabled_default: Option<bool>,
}

impl ModManifest {
    /// Converts this manifest into [`ModMetadata`] for [`crate::ModRegistry`].
    pub fn to_metadata(&self) -> ModMetadata {
        ModMetadata {
            id: self.id.clone(),
            name: self.name.clone(),
            version: self.version.clone(),
            author: self.author.clone(),
            description: self.description.clone(),
            dependencies: Vec::new(),
        }
    }

    /// Parses a JSON `modinfo.json` file for the mod folder identified by `id`.
    pub fn parse(id: &str, source: &str) -> Result<Self, ManifestError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(ManifestError::MissingField("id"));
        }
        let raw: RawModInfo = serde_json::from_str(source).map_err(|err| ManifestError::Parse {
            line: err.line(),
            message: err.to_string(),
        })?;

        let name = raw.name.unwrap_or_default().trim().to_owned();
        if name.is_empty() {
            return Err(ManifestError::MissingField("name"));
        }
        let image = raw.image.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());

        Ok(Self {
            id: id.to_owned(),
            name,
            version: raw.version.unwrap_or_default().trim().to_owned(),
            author: raw.author.unwrap_or_default().trim().to_owned(),
            link: raw.link.unwrap_or_default().trim().to_owned(),
            image,
            description: raw.description.unwrap_or_default(),
            disabled_default: raw.disabled_default.unwrap_or_default(),
        })
    }
}

/// One discovered mod directory containing a valid `modinfo.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredMod {
    pub manifest: ModManifest,
    pub root: PathBuf,
    /// Auto-detected single `*.wasm` entry point in `root`, or `None` for asset-only mods.
    pub wasm_path: Option<PathBuf>,
    /// Auto-detected `override/` asset directory inside `root`, if present.
    pub override_path: Option<PathBuf>,
}

/// Outcome of scanning a mods directory, including any individual manifests skipped due to read or parse failures.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ManifestDiscovery {
    pub mods: Vec<DiscoveredMod>,
    pub skipped: Vec<(PathBuf, ManifestError)>,
}

/// Failure while parsing or discovering `modinfo.json` manifests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManifestError {
    Io { path: PathBuf, message: String },
    Parse { line: usize, message: String },
    MissingField(&'static str),
    MultipleWasmFiles { dir: PathBuf, files: Vec<String> },
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, message } => write!(f, "{}: {message}", path.display()),
            Self::Parse { line, message } => write!(f, "{MOD_MANIFEST_FILENAME} line {line}: {message}"),
            Self::MissingField(field) => write!(f, "{MOD_MANIFEST_FILENAME} missing required field {field:?}"),
            Self::MultipleWasmFiles { dir, files } => write!(
                f,
                "{}: found multiple .wasm files ({}); each mod folder may contain at most one",
                dir.display(),
                files.join(", ")
            ),
        }
    }
}

impl std::error::Error for ManifestError {}

fn detect_wasm_entry_point(dir: &Path) -> Result<Option<PathBuf>, ManifestError> {
    let entries = std::fs::read_dir(dir).map_err(|e| ManifestError::Io {
        path: dir.to_path_buf(),
        message: e.to_string(),
    })?;
    let mut wasm_files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("wasm"))
        })
        .collect();
    wasm_files.sort();
    match wasm_files.len() {
        0 => Ok(None),
        1 => Ok(wasm_files.into_iter().next()),
        _ => {
            let files = wasm_files
                .iter()
                .filter_map(|p| p.file_name().and_then(|n| n.to_str()).map(str::to_owned))
                .collect();
            Err(ManifestError::MultipleWasmFiles {
                dir: dir.to_path_buf(),
                files,
            })
        }
    }
}

/// Scans immediate subdirectories of `mods_root` for `modinfo.json` files, skipping individual unreadable or
/// malformed manifests (logged as warnings) so one broken mod does not prevent valid mods from loading.
pub fn discover_mod_manifests(mods_root: &Path) -> Result<Vec<DiscoveredMod>, ManifestError> {
    let report = discover_mod_manifests_with_errors(mods_root)?;
    for (path, err) in &report.skipped {
        bevy_log::warn!("skipping invalid mod manifest {}: {err}", path.display());
    }
    Ok(report.mods)
}

/// Scans immediate subdirectories and single-file `.pak` archives of `mods_root` for `modinfo.json` files, returning
/// both the alphabetically ordered valid mods and any individual manifests skipped due to I/O, parse, or entry-point
/// errors. Where an unpacked folder and a `.pak` share the same case-insensitive ID in `mods_root`, the unpacked
/// folder takes precedence.
pub fn discover_mod_manifests_with_errors(mods_root: &Path) -> Result<ManifestDiscovery, ManifestError> {
    if !mods_root.is_dir() {
        return Ok(ManifestDiscovery::default());
    }
    let mut dirs = Vec::new();
    let mut paks = Vec::new();
    for entry in std::fs::read_dir(mods_root)
        .map_err(|e| ManifestError::Io {
            path: mods_root.to_path_buf(),
            message: e.to_string(),
        })?
        .flatten()
    {
        let path = entry.path();
        if path.is_dir() {
            dirs.push(path);
        } else if path.is_file()
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pak"))
        {
            paks.push(path);
        }
    }
    dirs.sort();
    paks.sort();

    let mut discovered = Vec::new();
    let mut dir_ids = std::collections::HashSet::new();
    let mut skipped = Vec::new();
    for dir in dirs {
        let json_path = dir.join(MOD_MANIFEST_FILENAME);
        if !json_path.is_file() {
            continue;
        }
        let Some(folder_id) = dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let text = match std::fs::read_to_string(&json_path) {
            Ok(text) => text,
            Err(e) => {
                skipped.push((
                    json_path.clone(),
                    ManifestError::Io {
                        path: json_path,
                        message: e.to_string(),
                    },
                ));
                continue;
            }
        };
        let manifest = match ModManifest::parse(folder_id, &text) {
            Ok(manifest) => manifest,
            Err(err) => {
                skipped.push((json_path, err));
                continue;
            }
        };
        let wasm_path = match detect_wasm_entry_point(&dir) {
            Ok(path) => path,
            Err(err) => {
                skipped.push((json_path, err));
                continue;
            }
        };
        let override_candidate = dir.join("override");
        let override_path = override_candidate.is_dir().then_some(override_candidate);
        dir_ids.insert(manifest.id.to_ascii_lowercase());
        discovered.push(DiscoveredMod {
            manifest,
            root: dir,
            wasm_path,
            override_path,
        });
    }
    for pak_path in paks {
        let Some(stem) = pak_path.file_stem().and_then(|n| n.to_str()) else {
            continue;
        };
        if dir_ids.contains(&stem.to_ascii_lowercase()) {
            continue;
        }
        let dir = match paragon_assets::pak::read_directory(&pak_path) {
            Ok(dir) => dir,
            Err(e) => {
                skipped.push((
                    pak_path.clone(),
                    ManifestError::Io {
                        path: pak_path,
                        message: e.to_string(),
                    },
                ));
                continue;
            }
        };
        let Some(manifest_entry) = dir
            .entries
            .iter()
            .find(|entry| entry.path.eq_ignore_ascii_case(MOD_MANIFEST_FILENAME))
        else {
            continue;
        };
        let raw_bytes = match std::fs::File::open(&pak_path).and_then(|file| {
            let len = file.metadata()?.len();
            paragon_assets::pak::read_entry_meta_from_file(&file, len, &manifest_entry.meta)
        }) {
            Ok(bytes) => bytes,
            Err(e) => {
                skipped.push((
                    pak_path.clone(),
                    ManifestError::Io {
                        path: pak_path,
                        message: e.to_string(),
                    },
                ));
                continue;
            }
        };
        let text = match String::from_utf8(raw_bytes) {
            Ok(text) => text,
            Err(e) => {
                skipped.push((
                    pak_path.clone(),
                    ManifestError::Io {
                        path: pak_path,
                        message: e.to_string(),
                    },
                ));
                continue;
            }
        };
        let manifest = match ModManifest::parse(stem, &text) {
            Ok(manifest) => manifest,
            Err(err) => {
                skipped.push((pak_path, err));
                continue;
            }
        };
        let has_override = dir.entries.iter().any(|entry| {
            entry
                .path
                .get(..9)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("override/"))
        });
        discovered.push(DiscoveredMod {
            manifest,
            override_path: has_override.then(|| pak_path.clone()),
            root: pak_path,
            wasm_path: None,
        });
    }
    let mods = sort_discovered_mods(discovered);
    Ok(ManifestDiscovery { mods, skipped })
}

/// Orders discovered mods deterministically in case-insensitive alphabetical order by folder ID
/// (later mods override earlier ones).
pub fn sort_discovered_mods(mut mods: Vec<DiscoveredMod>) -> Vec<DiscoveredMod> {
    mods.sort_by(|a, b| {
        a.manifest
            .id
            .to_ascii_lowercase()
            .cmp(&b.manifest.id.to_ascii_lowercase())
            .then_with(|| a.manifest.id.cmp(&b.manifest.id))
    });
    mods
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modinfo_json_with_all_six_fields_and_defaults() {
        let full = ModManifest::parse(
            "photocam",
            r#"{
                "name": "Photo Cam",
                "version": "0.1.0",
                "author": "Whocares66-Dev",
                "link": "https://github.com/example/photocam",
                "image": "icon.png",
                "description": "Free-fly photo camera."
            }"#,
        )
        .unwrap();
        assert_eq!(full.id, "photocam");
        assert_eq!(full.name, "Photo Cam");
        assert_eq!(full.version, "0.1.0");
        assert_eq!(full.author, "Whocares66-Dev");
        assert_eq!(full.link, "https://github.com/example/photocam");
        assert_eq!(full.image.as_deref(), Some("icon.png"));
        assert_eq!(full.description, "Free-fly photo camera.");

        let minimal = ModManifest::parse("minimal_mod", r#"{ "name": "Minimal Mod" }"#).unwrap();
        assert_eq!(minimal.id, "minimal_mod");
        assert_eq!(minimal.name, "Minimal Mod");
        assert_eq!(minimal.version, "");
        assert_eq!(minimal.author, "");
        assert_eq!(minimal.link, "");
        assert_eq!(minimal.image, None);
        assert_eq!(minimal.description, "");
    }

    #[test]
    fn rejects_missing_name_or_invalid_json() {
        assert_eq!(
            ModManifest::parse("no_name", r#"{ "version": "1.0.0" }"#),
            Err(ManifestError::MissingField("name"))
        );
        assert_eq!(
            ModManifest::parse("", r#"{ "name": "Empty ID" }"#),
            Err(ManifestError::MissingField("id"))
        );
        let err = ModManifest::parse("bad", "{\n  \"name\": broken\n}").unwrap_err();
        assert!(matches!(err, ManifestError::Parse { line: 2, .. }), "got {err:?}");
    }

    #[test]
    fn sorts_discovered_mods_alphabetically_case_insensitive() {
        let make = |id: &str| DiscoveredMod {
            manifest: ModManifest::parse(id, r#"{ "name": "Test" }"#).unwrap(),
            root: PathBuf::from(id),
            wasm_path: None,
            override_path: None,
        };
        let ordered = sort_discovered_mods(vec![make("zeta"), make("Beta"), make("alpha")]);
        let ids: Vec<&str> = ordered.iter().map(|m| m.manifest.id.as_str()).collect();
        assert_eq!(ids, ["alpha", "Beta", "zeta"]);
    }

    #[test]
    fn discovery_detects_single_wasm_override_and_skips_broken_or_ambiguous_mods() {
        let dir = std::env::temp_dir().join(format!("paragon_manifest_json_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let broken = dir.join("aaa_broken");
        let multi = dir.join("bbb_multi");
        let valid = dir.join("ccc_valid");
        let asset_only = dir.join("ddd_assets");
        for d in [&broken, &multi, &valid, &asset_only] {
            std::fs::create_dir_all(d).unwrap();
        }

        std::fs::write(broken.join("modinfo.json"), "{ invalid json").unwrap();

        std::fs::write(multi.join("modinfo.json"), r#"{ "name": "Ambiguous" }"#).unwrap();
        std::fs::write(multi.join("a.wasm"), b"wasm").unwrap();
        std::fs::write(multi.join("b.wasm"), b"wasm").unwrap();

        std::fs::write(
            valid.join("modinfo.json"),
            r#"{ "name": "Valid Mod", "version": "1.2.0" }"#,
        )
        .unwrap();
        std::fs::write(valid.join("entry.wasm"), b"wasm").unwrap();
        std::fs::create_dir(valid.join("override")).unwrap();

        std::fs::write(asset_only.join("modinfo.json"), r#"{ "name": "Assets Only" }"#).unwrap();

        let report = discover_mod_manifests_with_errors(&dir).unwrap();
        assert_eq!(report.skipped.len(), 2);
        assert!(matches!(report.skipped[0].1, ManifestError::Parse { .. }));
        assert!(matches!(report.skipped[1].1, ManifestError::MultipleWasmFiles { .. }));

        assert_eq!(report.mods.len(), 2);
        assert_eq!(report.mods[0].manifest.id, "ccc_valid");
        assert_eq!(report.mods[0].wasm_path, Some(valid.join("entry.wasm")));
        assert_eq!(report.mods[0].override_path, Some(valid.join("override")));
        assert_eq!(report.mods[1].manifest.id, "ddd_assets");
        assert_eq!(report.mods[1].wasm_path, None);
        assert_eq!(report.mods[1].override_path, None);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn discovery_finds_single_file_pak_mods_and_prefers_unpacked_folder_on_id_collision() {
        let dir = std::env::temp_dir().join(format!("paragon_manifest_pak_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Single-file .pak asset mod with modinfo.json + override/.
        let pak_path = dir.join("aaa_pbr_pack.pak");
        let pak_bytes = paragon_assets::pak::build_test_pak(
            &[
                (
                    "modinfo.json",
                    br#"{ "name": "PBR Pack", "version": "1.0.0", "image": "icon.png" }"#,
                    paragon_assets::pak::METHOD_DEFLATE,
                ),
                ("icon.png", b"png", paragon_assets::pak::METHOD_STORE),
                ("override/test_pbr_base.dds", b"dds", paragon_assets::pak::METHOD_ZSTD),
            ],
            true,
        );
        std::fs::write(&pak_path, pak_bytes).unwrap();

        // Both a folder and a .pak with the same ID: unpacked folder must win.
        let dup_dir = dir.join("bbb_shared");
        std::fs::create_dir_all(dup_dir.join("override")).unwrap();
        std::fs::write(dup_dir.join("modinfo.json"), r#"{ "name": "From Folder" }"#).unwrap();
        let dup_pak = dir.join("BBB_SHARED.pak");
        std::fs::write(
            &dup_pak,
            paragon_assets::pak::build_test_pak(
                &[(
                    "modinfo.json",
                    br#"{ "name": "From Pak" }"#,
                    paragon_assets::pak::METHOD_STORE,
                )],
                false,
            ),
        )
        .unwrap();

        // A .pak without modinfo.json is silently ignored (not flagged as broken).
        let bare_pak = dir.join("ccc_not_a_mod.pak");
        std::fs::write(
            &bare_pak,
            paragon_assets::pak::build_test_pak(
                &[("override/orphan.dds", b"x", paragon_assets::pak::METHOD_STORE)],
                false,
            ),
        )
        .unwrap();

        let report = discover_mod_manifests_with_errors(&dir).unwrap();
        assert!(report.skipped.is_empty(), "unexpected skipped: {:?}", report.skipped);
        assert_eq!(report.mods.len(), 2);

        assert_eq!(report.mods[0].manifest.id, "aaa_pbr_pack");
        assert_eq!(report.mods[0].manifest.name, "PBR Pack");
        assert_eq!(report.mods[0].manifest.image.as_deref(), Some("icon.png"));
        assert_eq!(report.mods[0].root, pak_path);
        assert_eq!(report.mods[0].override_path, Some(pak_path));
        assert_eq!(report.mods[0].wasm_path, None);

        assert_eq!(report.mods[1].manifest.id, "bbb_shared");
        assert_eq!(report.mods[1].manifest.name, "From Folder");
        assert_eq!(report.mods[1].root, dup_dir);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
