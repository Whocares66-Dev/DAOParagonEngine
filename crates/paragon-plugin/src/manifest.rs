//! Standard `mod.toml` manifest format, out-of-tree mod directory discovery, and load-order resolution.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::{ModError, ModMetadata};

/// Declarative manifest parsed from `<mod_dir>/mod.toml`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub dependencies: Vec<String>,
    /// Soft ordering hints: load after these mod IDs if they are present (not an error if absent).
    pub load_after: Vec<String>,
    /// Optional relative path to an `override/` asset directory mounted automatically (defaults to `"override"` if present).
    pub override_dir: Option<String>,
    /// Optional entry point hint (e.g., `"builtin"`, dynamic library filename, or script path).
    pub entry_point: Option<String>,
}

#[derive(Default, Deserialize)]
struct RawManifestFields {
    id: Option<String>,
    name: Option<String>,
    version: Option<String>,
    author: Option<String>,
    description: Option<String>,
    dependencies: Option<Vec<String>>,
    load_after: Option<Vec<String>>,
    override_dir: Option<String>,
    entry_point: Option<String>,
}

impl RawManifestFields {
    fn overlay(mut self, higher: Self) -> Self {
        if higher.id.is_some() {
            self.id = higher.id;
        }
        if higher.name.is_some() {
            self.name = higher.name;
        }
        if higher.version.is_some() {
            self.version = higher.version;
        }
        if higher.author.is_some() {
            self.author = higher.author;
        }
        if higher.description.is_some() {
            self.description = higher.description;
        }
        if higher.dependencies.is_some() {
            self.dependencies = higher.dependencies;
        }
        if higher.load_after.is_some() {
            self.load_after = higher.load_after;
        }
        if higher.override_dir.is_some() {
            self.override_dir = higher.override_dir;
        }
        if higher.entry_point.is_some() {
            self.entry_point = higher.entry_point;
        }
        self
    }
}

#[derive(Deserialize)]
struct RawManifestDoc {
    #[serde(rename = "mod")]
    mod_section: Option<RawManifestFields>,
    package: Option<RawManifestFields>,
    #[serde(flatten)]
    root: RawManifestFields,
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
            dependencies: self.dependencies.clone(),
        }
    }

    /// Parses a standard TOML `mod.toml` file (supporting `[mod]`, `[package]`, and root-level fields).
    pub fn parse(source: &str) -> Result<Self, ManifestError> {
        let doc: RawManifestDoc = toml::from_str(source).map_err(|err| {
            let line = err.span().map_or(1, |span| {
                source[..span.start.min(source.len())]
                    .bytes()
                    .filter(|&b| b == b'\n')
                    .count()
                    + 1
            });
            ManifestError::Parse {
                line,
                message: err.message().to_owned(),
            }
        })?;

        let mut fields = doc.root;
        if let Some(pkg) = doc.package {
            fields = fields.overlay(pkg);
        }
        if let Some(mod_sec) = doc.mod_section {
            fields = fields.overlay(mod_sec);
        }

        let manifest = Self {
            id: fields.id.unwrap_or_default(),
            name: fields.name.unwrap_or_default(),
            version: fields.version.unwrap_or_default(),
            author: fields.author.unwrap_or_default(),
            description: fields.description.unwrap_or_default(),
            dependencies: fields.dependencies.unwrap_or_default(),
            load_after: fields.load_after.unwrap_or_default(),
            override_dir: fields.override_dir,
            entry_point: fields.entry_point,
        };

        if manifest.id.trim().is_empty() {
            return Err(ManifestError::MissingField("id"));
        }
        if manifest.version.trim().is_empty() {
            return Err(ManifestError::MissingField("version"));
        }
        Ok(manifest)
    }
}

/// One discovered mod directory containing a valid `mod.toml`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredMod {
    pub manifest: ModManifest,
    pub root: PathBuf,
    pub override_path: Option<PathBuf>,
}

/// Outcome of scanning a mods directory, including any individual manifests skipped due to read or parse failures.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ManifestDiscovery {
    pub mods: Vec<DiscoveredMod>,
    pub skipped: Vec<(PathBuf, ManifestError)>,
}

/// Failure while parsing or resolving discovered `mod.toml` manifests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManifestError {
    Io { path: PathBuf, message: String },
    Parse { line: usize, message: String },
    MissingField(&'static str),
    Resolve(ModError),
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, message } => write!(f, "{}: {message}", path.display()),
            Self::Parse { line, message } => write!(f, "mod.toml line {line}: {message}"),
            Self::MissingField(field) => write!(f, "mod.toml missing required field {field:?}"),
            Self::Resolve(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for ManifestError {}

/// Scans immediate subdirectories of `mods_root` for `mod.toml` files, skipping individual unreadable or
/// malformed manifests (logged as warnings) so one broken mod does not prevent valid mods from loading.
pub fn discover_mod_manifests(mods_root: &Path) -> Result<Vec<DiscoveredMod>, ManifestError> {
    let report = discover_mod_manifests_with_errors(mods_root)?;
    for (path, err) in &report.skipped {
        bevy_log::warn!("skipping invalid mod manifest {}: {err}", path.display());
    }
    Ok(report.mods)
}

/// Scans immediate subdirectories of `mods_root` for `mod.toml` files, returning both the resolved valid mods
/// and any individual manifests skipped due to I/O or parse errors.
pub fn discover_mod_manifests_with_errors(mods_root: &Path) -> Result<ManifestDiscovery, ManifestError> {
    if !mods_root.is_dir() {
        return Ok(ManifestDiscovery::default());
    }
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(mods_root)
        .map_err(|e| ManifestError::Io {
            path: mods_root.to_path_buf(),
            message: e.to_string(),
        })?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();

    let mut discovered = Vec::new();
    let mut skipped = Vec::new();
    for dir in dirs {
        let toml_path = dir.join("mod.toml");
        if !toml_path.is_file() {
            continue;
        }
        let text = match std::fs::read_to_string(&toml_path) {
            Ok(text) => text,
            Err(e) => {
                skipped.push((
                    toml_path.clone(),
                    ManifestError::Io {
                        path: toml_path,
                        message: e.to_string(),
                    },
                ));
                continue;
            }
        };
        let manifest = match ModManifest::parse(&text) {
            Ok(manifest) => manifest,
            Err(err) => {
                skipped.push((toml_path, err));
                continue;
            }
        };
        let override_rel = manifest.override_dir.as_deref().unwrap_or("override");
        let candidate = dir.join(override_rel);
        let override_path = candidate.is_dir().then_some(candidate);
        discovered.push(DiscoveredMod {
            manifest,
            root: dir,
            override_path,
        });
    }
    let mods = resolve_discovered_order(discovered)?;
    Ok(ManifestDiscovery { mods, skipped })
}

/// Topologically orders discovered mods by hard `dependencies` and soft `load_after` hints (lexicographic tie-break).
pub fn resolve_discovered_order(mods: Vec<DiscoveredMod>) -> Result<Vec<DiscoveredMod>, ManifestError> {
    let mut pending: BTreeMap<String, usize> = BTreeMap::new();
    for (idx, m) in mods.iter().enumerate() {
        if pending.insert(m.manifest.id.clone(), idx).is_some() {
            return Err(ManifestError::Resolve(ModError::DuplicateId {
                id: m.manifest.id.clone(),
            }));
        }
    }
    for (id, &idx) in &pending {
        for dep in &mods[idx].manifest.dependencies {
            if !pending.contains_key(dep) {
                return Err(ManifestError::Resolve(ModError::MissingDependency {
                    mod_id: id.clone(),
                    dependency: dep.clone(),
                }));
            }
        }
    }

    let present: BTreeSet<String> = pending.keys().cloned().collect();
    let mut loaded: BTreeSet<String> = BTreeSet::new();
    let mut order = Vec::with_capacity(mods.len());

    while !pending.is_empty() {
        let next = pending
            .iter()
            .find(|(_, idx)| {
                let m = &mods[**idx].manifest;
                let deps_ok = m.dependencies.iter().all(|d| loaded.contains(d));
                let after_ok = m.load_after.iter().all(|d| !present.contains(d) || loaded.contains(d));
                deps_ok && after_ok
            })
            .map(|(id, &idx)| (id.clone(), idx));

        let Some((id, idx)) = next else {
            return Err(ManifestError::Resolve(ModError::DependencyCycle {
                ids: pending.keys().cloned().collect(),
            }));
        };
        pending.remove(&id);
        loaded.insert(id);
        order.push(idx);
    }

    let mut slots: Vec<Option<DiscoveredMod>> = mods.into_iter().map(Some).collect();
    Ok(order.into_iter().filter_map(|idx| slots[idx].take()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mod_toml_and_resolves_dependencies_and_load_after() {
        let a = ModManifest::parse(
            r#"
            [mod]
            id = "mod_a"
            name = "Mod A"
            version = "1.0.0"
            author = "Tester"
            dependencies = ["mod_b"]
            load_after = ["optional_missing"]
            "#,
        )
        .unwrap();
        let b = ModManifest::parse(
            r#"
            [mod]
            id = "mod_b"
            name = "Mod B"
            version = "0.2.0"
            "#,
        )
        .unwrap();
        let ordered = resolve_discovered_order(vec![
            DiscoveredMod {
                manifest: a,
                root: PathBuf::from("a"),
                override_path: None,
            },
            DiscoveredMod {
                manifest: b,
                root: PathBuf::from("b"),
                override_path: None,
            },
        ])
        .unwrap();
        let ids: Vec<&str> = ordered.iter().map(|m| m.manifest.id.as_str()).collect();
        assert_eq!(ids, vec!["mod_b", "mod_a"]);
    }

    #[test]
    fn parses_multiline_arrays_unicode_escapes_and_commas_in_strings() {
        let manifest = ModManifest::parse(
            r#"
            [mod]
            id = "turn_based"
            name = "Caf\u00E9 & Tactics"
            version = "1.0.0"
            description = 'Literal \path, with comma'
            dependencies = [
                "dep_a",
                "dep,with,comma",
            ]
            load_after = [
                "opt_1", # inline comment
                "opt_2",
            ]
            "#,
        )
        .unwrap();
        assert_eq!(manifest.name, "Café & Tactics");
        assert_eq!(manifest.description, r"Literal \path, with comma");
        assert_eq!(manifest.dependencies, vec!["dep_a", "dep,with,comma"]);
        assert_eq!(manifest.load_after, vec!["opt_1", "opt_2"]);
    }

    #[test]
    fn rejects_invalid_toml_escape_sequence() {
        let err = ModManifest::parse(
            r#"
            [mod]
            id = "bad"
            name = "Bad \q escape"
            version = "1.0.0"
            "#,
        )
        .unwrap_err();
        assert!(matches!(err, ManifestError::Parse { line: 4, .. }), "got {err:?}");
    }

    #[test]
    fn discovers_override_folders_from_disk() {
        let dir = std::env::temp_dir().join(format!("paragon_manifest_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let m1 = dir.join("alpha");
        std::fs::create_dir_all(m1.join("override")).unwrap();
        std::fs::write(
            m1.join("mod.toml"),
            "[mod]\nid = \"alpha\"\nname = \"Alpha\"\nversion = \"1.0.0\"\n",
        )
        .unwrap();

        let found = discover_mod_manifests(&dir).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].manifest.id, "alpha");
        assert_eq!(found[0].override_path, Some(m1.join("override")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn discovery_skips_broken_manifest_without_aborting_valid_mods() {
        let dir = std::env::temp_dir().join(format!("paragon_manifest_partial_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let broken = dir.join("aaa_broken");
        let valid = dir.join("bbb_valid");
        std::fs::create_dir_all(&broken).unwrap();
        std::fs::create_dir_all(&valid).unwrap();
        std::fs::write(broken.join("mod.toml"), "[mod]\nid = [unclosed\n").unwrap();
        std::fs::write(
            valid.join("mod.toml"),
            "[mod]\nid = \"valid\"\nname = \"Valid\"\nversion = \"1.0.0\"\n",
        )
        .unwrap();

        let report = discover_mod_manifests_with_errors(&dir).unwrap();
        assert_eq!(report.mods.len(), 1);
        assert_eq!(report.mods[0].manifest.id, "valid");
        assert_eq!(report.skipped.len(), 1);
        assert_eq!(report.skipped[0].0, broken.join("mod.toml"));
        assert!(matches!(report.skipped[0].1, ManifestError::Parse { .. }));

        let discovered = discover_mod_manifests(&dir).unwrap();
        assert_eq!(discovered.len(), 1);
        assert_eq!(discovered[0].manifest.id, "valid");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
