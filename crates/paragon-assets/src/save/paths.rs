use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Once;

/// A character's saves under the profile (`<documents>\BioWare\Dragon Age\Characters\<name>\Saves\<slot>`):
/// the slot's folder for a character and a slot name such as `Slot_4` or `AutoSave_1`.
pub fn slot_folder(characters: &Path, character: &str, slot: &str) -> PathBuf {
    characters.join(character).join("Saves").join(slot)
}

/// The `.das` of a slot's folder (its name is the save's, `savegame` for an autosave), as `SaveGame::FindSave`
/// (0x00645E00) takes it: `FindFiles` (0x00645EEC) lists the `*.das` entries sorted by `DirectoryEntry::operator<`
/// (name without regard to case, then size, then time), and the front alone is tested: none where it is a folder or
/// empty.
pub fn slot_file(folder: &Path) -> Option<std::path::PathBuf> {
    let mut entries: Vec<_> = std::fs::read_dir(folder)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("das")))
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            let key = (
                e.file_name().to_string_lossy().to_lowercase(),
                m.len(),
                m.modified().ok(),
            );
            Some((key, m, e.path()))
        })
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let (_, m, path) = entries.into_iter().next()?;
    (m.is_file() && m.len() > 0).then_some(path)
}

/// The folder the profile keeps its characters in, `Characters` of [`crate::profile_folder`]; none where it does not
/// exist.
pub fn characters_dir() -> Option<std::path::PathBuf> {
    crate::profile_folder()
        .map(|r| r.join("Characters"))
        .filter(|r| r.is_dir())
}

/// Returns `true` when `s` is a single normal path component (non-empty, no `.`, `..`, root/prefix, or separators).
pub fn is_single_normal_component(s: &str) -> bool {
    if s.is_empty() || s.contains(['/', '\\']) {
        return false;
    }
    let mut components = Path::new(s).components();
    matches!(components.next(), Some(std::path::Component::Normal(_))) && components.next().is_none()
}

/// The `.das` of a saved game named `<character>/<slot>` (`Hero/Slot_4`, `Hero/AutoSave_1`) in the profile.
///
/// A name with `own:` before it (`own:Hero/Slot_4`) is one of Paragon's own saves, in [`own_characters_dir`]; any other
/// is the profile's.
pub fn find_save(name: &str) -> Option<std::path::PathBuf> {
    let (own, name) = match name.strip_prefix("own:") {
        Some(rest) => (true, rest),
        None => (false, name),
    };
    let (character, slot) = name.split_once(['/', '\\'])?;
    if !is_single_normal_component(character) || !is_single_normal_component(slot) {
        return None;
    }
    let dir = if own {
        Some(own_characters_dir())
    } else {
        characters_dir()
    }?;
    slot_file(&slot_folder(&dir, character, slot))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Platform {
    Windows,
    MacOs,
    Unix,
}

const CURRENT_PLATFORM: Platform = if cfg!(windows) {
    Platform::Windows
} else if cfg!(target_os = "macos") {
    Platform::MacOs
} else {
    Platform::Unix
};

fn app_data_dir_for(platform: Platform, lookup: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let non_empty = |key: &str| lookup(key).filter(|value| !value.is_empty()).map(PathBuf::from);
    match platform {
        Platform::Windows => non_empty("LOCALAPPDATA").map(|dir| dir.join("Paragon")),
        Platform::MacOs => {
            non_empty("HOME").map(|home| home.join("Library").join("Application Support").join("Paragon"))
        }
        Platform::Unix => non_empty("XDG_DATA_HOME")
            .map(|dir| dir.join("paragon"))
            .or_else(|| non_empty("HOME").map(|home| home.join(".local").join("share").join("paragon"))),
    }
}

/// Paragon's persistent per-user data directory:
/// - Windows: `%LOCALAPPDATA%\Paragon`
/// - macOS: `$HOME/Library/Application Support/Paragon`
/// - Linux/other Unix: `$XDG_DATA_HOME/paragon`, else `$HOME/.local/share/paragon`
///
/// Returns `None` if no persistent per-user base directory is present in the environment.
pub fn app_data_dir() -> Option<PathBuf> {
    app_data_dir_for(CURRENT_PLATFORM, |key| std::env::var_os(key))
}

/// Copies a directory tree into `dst`, never overwriting existing files in `dst`.
fn copy_missing_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_missing_tree(&from, &to)?;
        } else if file_type.is_file() && !to.exists() {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

/// Migrates pre-fix macOS/Unix saves and `Profile.json` from `<temp_dir>/Paragon` into `target_root`
/// when `target_root` has neither a `saves` directory nor a `Profile.json` yet.
///
/// Copying is non-destructive and runs at most once per populated target directory (so deleting saves
/// later never resurrects old copies from the temporary directory).
pub fn migrate_legacy_data(legacy_root: &Path, target_root: &Path) -> bool {
    if legacy_root == target_root {
        return false;
    }
    let target_saves = target_root.join("saves");
    let target_profile = target_root.join("Profile.json");
    if target_saves.exists() || target_profile.exists() {
        return false;
    }
    let legacy_saves = legacy_root.join("saves");
    let legacy_profile = legacy_root.join("Profile.json");
    let has_legacy_saves = legacy_saves.join("Characters").is_dir() || legacy_saves.join("last_played").is_file();
    let has_legacy_profile = legacy_profile.is_file();
    if !has_legacy_saves && !has_legacy_profile {
        return false;
    }
    let mut migrated = false;
    if has_legacy_saves && copy_missing_tree(&legacy_saves, &target_saves).is_ok() {
        migrated = true;
    }
    if has_legacy_profile
        && std::fs::create_dir_all(target_root).is_ok()
        && std::fs::copy(&legacy_profile, &target_profile).is_ok()
    {
        migrated = true;
    }
    migrated
}

fn migrate_legacy_data_once(target_root: &Path) {
    static ONCE: Once = Once::new();
    if cfg!(windows) {
        return;
    }
    ONCE.call_once(|| {
        let legacy_root = std::env::temp_dir().join("Paragon");
        let _ = migrate_legacy_data(&legacy_root, target_root);
    });
}

/// Paragon's default data directory for saves and `Profile.json`: [`app_data_dir`] (migrating any legacy
/// temp-dir saves once on non-Windows), falling back to `<temp_dir>/Paragon` only if the environment
/// provides no home/data directory at all.
pub fn default_data_dir() -> PathBuf {
    if let Some(dir) = app_data_dir() {
        migrate_legacy_data_once(&dir);
        return dir;
    }
    std::env::temp_dir().join("Paragon")
}

/// The folder Paragon keeps its own saves in: `PARAGON_SAVES` (when set and non-empty), else
/// `<default_data_dir>/saves`.
pub fn own_saves_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("PARAGON_SAVES").filter(|d| !d.is_empty()) {
        return dir.into();
    }
    default_data_dir().join("saves")
}

/// Where Paragon's own saves of the original's format are kept, laid out as a profile's characters are
/// (`<character>/Saves/<Slot_n | AutoSave_n | QuickSave_1>/<name>.das`): `Characters` in [`own_saves_dir`]. Never the
/// profile's, which Paragon writes only where a test or the player asks.
pub fn own_characters_dir() -> PathBuf {
    own_saves_dir().join("Characters")
}

#[cfg(test)]
mod slot_folder_tests {
    use super::{Platform, app_data_dir_for, migrate_legacy_data, slot_folder};
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    /// `SaveGame::SlotFolder` (0x00643DD0): `<characters>\<hero>\Saves\<slot>` (the format at 0x00B0684C).
    #[test]
    fn slot_folder_0x00643dd0_is_under_the_heros_saves() {
        let folder = slot_folder(Path::new("chars"), "Hero", "Slot_4");
        assert_eq!(folder, Path::new("chars").join("Hero").join("Saves").join("Slot_4"));
    }

    /// 0x00643DD0: the hero's folder name and the slot's go in as they are (`%ls`), nothing added or changed.
    #[test]
    fn slot_folder_0x00643dd0_keeps_the_names_as_given() {
        let folder = slot_folder(Path::new("chars"), "Ana Maria2", "AutoSave_1");
        let names: Vec<String> = folder.iter().map(|c| c.to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["chars", "Ana Maria2", "Saves", "AutoSave_1"]);
    }

    fn lookup<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |key| pairs.iter().find_map(|&(k, v)| (k == key).then(|| OsString::from(v)))
    }

    #[test]
    fn app_data_dir_uses_persistent_platform_locations() {
        assert_eq!(
            app_data_dir_for(Platform::Windows, lookup(&[("LOCALAPPDATA", "/local")])),
            Some(PathBuf::from("/local").join("Paragon"))
        );
        assert_eq!(app_data_dir_for(Platform::Windows, lookup(&[])), None);

        assert_eq!(
            app_data_dir_for(Platform::MacOs, lookup(&[("HOME", "/Users/alice")])),
            Some(
                PathBuf::from("/Users/alice")
                    .join("Library")
                    .join("Application Support")
                    .join("Paragon")
            )
        );
        assert_eq!(app_data_dir_for(Platform::MacOs, lookup(&[("HOME", "")])), None);

        assert_eq!(
            app_data_dir_for(
                Platform::Unix,
                lookup(&[("XDG_DATA_HOME", "/xdg"), ("HOME", "/home/alice")])
            ),
            Some(PathBuf::from("/xdg").join("paragon"))
        );
        assert_eq!(
            app_data_dir_for(Platform::Unix, lookup(&[("HOME", "/home/alice")])),
            Some(
                PathBuf::from("/home/alice")
                    .join(".local")
                    .join("share")
                    .join("paragon")
            )
        );
        assert_eq!(app_data_dir_for(Platform::Unix, lookup(&[])), None);
    }

    #[test]
    fn legacy_temp_data_migrates_once_without_overwriting_existing_target() {
        let base = std::env::temp_dir().join(format!("paragon-migrate-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let legacy = base.join("legacy");
        let target = base.join("target");

        let slot = legacy
            .join("saves")
            .join("Characters")
            .join("Hero")
            .join("Saves")
            .join("Slot_1");
        std::fs::create_dir_all(&slot).unwrap();
        std::fs::write(slot.join("savegame.das"), b"legacy-save").unwrap();
        std::fs::write(legacy.join("saves").join("last_played"), "own:Hero/Slot_1").unwrap();
        std::fs::write(legacy.join("Profile.json"), r#"{"names":["ACH_1"]}"#).unwrap();

        assert!(migrate_legacy_data(&legacy, &target));
        assert_eq!(
            std::fs::read(target.join("saves/Characters/Hero/Saves/Slot_1/savegame.das")).unwrap(),
            b"legacy-save"
        );
        assert_eq!(
            std::fs::read_to_string(target.join("saves/last_played")).unwrap(),
            "own:Hero/Slot_1"
        );
        assert_eq!(
            std::fs::read_to_string(target.join("Profile.json")).unwrap(),
            r#"{"names":["ACH_1"]}"#
        );

        // Deleting a save in target must not be resurrected by a subsequent call.
        std::fs::remove_dir_all(target.join("saves/Characters/Hero")).unwrap();
        assert!(!migrate_legacy_data(&legacy, &target));
        assert!(!target.join("saves/Characters/Hero").exists());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn single_normal_component_and_find_save_reject_traversal() {
        use super::{find_save, is_single_normal_component};

        assert!(is_single_normal_component("Hero"));
        assert!(is_single_normal_component("Slot_4"));
        assert!(is_single_normal_component("Ana Maria2"));
        for bad in ["", ".", "..", "../Hero", "Hero/Slot_1", "Hero\\Slot_1", "/abs", "a/.."] {
            assert!(!is_single_normal_component(bad), "should reject {bad:?}");
        }
        assert!(find_save("own:../Slot_1").is_none());
        assert!(find_save("own:Hero/../../Outside").is_none());
        assert!(find_save("own:Hero/Slot_1/extra").is_none());
        assert!(find_save("own:Hero/..").is_none());
    }
}
