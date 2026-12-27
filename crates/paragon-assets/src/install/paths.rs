use std::fs;
use std::path::{Path, PathBuf};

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
            let ft = e.file_type().ok()?;
            let path = e.path();
            let is_dir = if ft.is_symlink() {
                fs::metadata(&path).ok()?.is_dir()
            } else {
                ft.is_dir()
            };
            if !is_dir {
                return None;
            }
            Some((e.file_name().to_string_lossy().into_owned(), path))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}
