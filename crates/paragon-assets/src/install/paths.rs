use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Resolved kind and optional followed metadata of a directory entry.
///
/// `DirEntry::file_type()` and `DirEntry::metadata()` do not follow symlinks; when the entry is a symlink,
/// `metadata` holds `fs::metadata(path)` so broken symlinks return `None` and callers can reuse the target's
/// size and modification time without a second stat.
pub(super) struct EntryInfo {
    pub(super) is_dir: bool,
    pub(super) is_file: bool,
    pub(super) is_symlink: bool,
    metadata: Option<fs::Metadata>,
}

impl EntryInfo {
    pub(super) fn of(entry: &fs::DirEntry, path: &Path) -> Option<Self> {
        let ft = entry.file_type().ok()?;
        if ft.is_symlink() {
            let meta = fs::metadata(path).ok()?;
            Some(Self {
                is_dir: meta.is_dir(),
                is_file: meta.is_file(),
                is_symlink: true,
                metadata: Some(meta),
            })
        } else {
            Some(Self {
                is_dir: ft.is_dir(),
                is_file: ft.is_file(),
                is_symlink: false,
                metadata: None,
            })
        }
    }

    pub(super) fn metadata(self, entry: &fs::DirEntry) -> Option<fs::Metadata> {
        self.metadata.or_else(|| entry.metadata().ok())
    }
}

/// Guards directory symlink traversal against ancestor loops (`dir/loop -> dir`) and mutual cycles (`a -> b`, `b -> a`).
pub(super) fn enter_symlink_dir(parent: &Path, link: &Path, visited_links: &mut HashSet<PathBuf>) -> bool {
    let Ok(canon) = fs::canonicalize(link) else {
        return false;
    };
    if let Ok(canon_parent) = fs::canonicalize(parent)
        && canon_parent.starts_with(&canon)
    {
        return false;
    }
    visited_links.insert(canon)
}

pub(super) fn campaign_file_name(campaign: &str) -> String {
    campaign
        .chars()
        .filter(|&c| c != ' ')
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

pub(super) fn extension(name: &str) -> &str {
    match name.rfind('.') {
        Some(dot) => &name[dot + 1..],
        None => "",
    }
}

pub(super) fn path_to_slash(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if std::path::MAIN_SEPARATOR == '/' {
        raw.into_owned()
    } else {
        raw.replace('\\', "/")
    }
}

pub(super) fn relative_slash(path: &Path, base: &Path) -> String {
    let rel = path.strip_prefix(base).unwrap_or(path);
    path_to_slash(rel)
}

/// Returns `parent.join(name)` if it exists; otherwise performs a case-insensitive scan of `parent`
/// so case-sensitive filesystems find `Addins`/`AddIns`, `Single Player`/`single player`, etc.
pub(super) fn find_ci(parent: &Path, name: &str) -> PathBuf {
    let direct = parent.join(name);
    if direct.exists() {
        return direct;
    }
    if let Ok(entries) = fs::read_dir(parent) {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().eq_ignore_ascii_case(name) {
                return entry.path();
            }
        }
    }
    direct
}

pub(super) fn folders_sorted(folder: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut out: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if !EntryInfo::of(&e, &path)?.is_dir {
                return None;
            }
            Some((e.file_name().to_string_lossy().into_owned(), path))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}
