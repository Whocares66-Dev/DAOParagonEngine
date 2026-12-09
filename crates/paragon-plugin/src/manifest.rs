//! Standard `mod.toml` manifest format, out-of-tree mod directory discovery, and load-order resolution.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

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

    /// Parses a `mod.toml` file (supports `[mod]` table header, string fields, and string array fields).
    pub fn parse(source: &str) -> Result<Self, ManifestError> {
        let mut manifest = Self::default();
        let mut in_mod_section = true;

        for (line_idx, raw_line) in source.lines().enumerate() {
            let line = strip_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                let section = line[1..line.len() - 1].trim();
                in_mod_section = section == "mod" || section == "package";
                continue;
            }
            if !in_mod_section {
                continue;
            }
            let Some((key, raw_val)) = line.split_once('=') else {
                return Err(ManifestError::Parse {
                    line: line_idx + 1,
                    message: format!("expected key = value, got {line:?}"),
                });
            };
            let key = key.trim();
            let val = raw_val.trim();
            match key {
                "id" => manifest.id = parse_toml_string(val, line_idx + 1)?,
                "name" => manifest.name = parse_toml_string(val, line_idx + 1)?,
                "version" => manifest.version = parse_toml_string(val, line_idx + 1)?,
                "author" => manifest.author = parse_toml_string(val, line_idx + 1)?,
                "description" => manifest.description = parse_toml_string(val, line_idx + 1)?,
                "dependencies" => manifest.dependencies = parse_toml_string_array(val, line_idx + 1)?,
                "load_after" => manifest.load_after = parse_toml_string_array(val, line_idx + 1)?,
                "override_dir" => manifest.override_dir = Some(parse_toml_string(val, line_idx + 1)?),
                "entry_point" => manifest.entry_point = Some(parse_toml_string(val, line_idx + 1)?),
                _ => {}
            }
        }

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

/// Scans immediate subdirectories of `mods_root` for `mod.toml` files and returns them sorted in deterministic
/// dependency + `load_after` order.
pub fn discover_mod_manifests(mods_root: &Path) -> Result<Vec<DiscoveredMod>, ManifestError> {
    if !mods_root.is_dir() {
        return Ok(Vec::new());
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
    for dir in dirs {
        let toml_path = dir.join("mod.toml");
        if !toml_path.is_file() {
            continue;
        }
        let text = std::fs::read_to_string(&toml_path).map_err(|e| ManifestError::Io {
            path: toml_path.clone(),
            message: e.to_string(),
        })?;
        let manifest = ModManifest::parse(&text)?;
        let override_rel = manifest.override_dir.as_deref().unwrap_or("override");
        let candidate = dir.join(override_rel);
        let override_path = candidate.is_dir().then_some(candidate);
        discovered.push(DiscoveredMod {
            manifest,
            root: dir,
            override_path,
        });
    }
    resolve_discovered_order(discovered)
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

fn strip_comment(line: &str) -> &str {
    let mut in_quotes = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_quotes => escaped = true,
            '"' => in_quotes = !in_quotes,
            '#' if !in_quotes => return &line[..idx],
            _ => {}
        }
    }
    line
}

fn parse_toml_string(raw: &str, line: usize) -> Result<String, ManifestError> {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        let inner = &trimmed[1..trimmed.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some(other) => out.push(other),
                    None => break,
                }
            } else {
                out.push(c);
            }
        }
        Ok(out)
    } else {
        Err(ManifestError::Parse {
            line,
            message: format!("expected quoted string, got {trimmed:?}"),
        })
    }
}

fn parse_toml_string_array(raw: &str, line: usize) -> Result<Vec<String>, ManifestError> {
    let trimmed = raw.trim();
    if !(trimmed.starts_with('[') && trimmed.ends_with(']')) {
        return Err(ManifestError::Parse {
            line,
            message: format!("expected array [...], got {trimmed:?}"),
        });
    }
    let inner = trimmed[1..trimmed.len() - 1].trim();
    if inner.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for item in inner.split(',') {
        let item = item.trim();
        if !item.is_empty() {
            out.push(parse_toml_string(item, line)?);
        }
    }
    Ok(out)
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
}
