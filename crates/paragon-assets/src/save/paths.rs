use std::path::Path;

/// A character's saves under the profile (`<documents>\BioWare\Dragon Age\Characters\<name>\Saves\<slot>`):
/// the slot's folder for a character and a slot name such as `Slot_4` or `AutoSave_1`.
pub fn slot_folder(characters: &Path, character: &str, slot: &str) -> std::path::PathBuf {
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
    let dir = if own {
        Some(own_characters_dir())
    } else {
        characters_dir()
    }?;
    slot_file(&slot_folder(&dir, character, slot))
}

/// The folder Paragon keeps its own saves in: PARAGON_SAVES, else `%LOCALAPPDATA%\Paragon\saves`.
pub fn own_saves_dir() -> std::path::PathBuf {
    if let Some(dir) = std::env::var_os("PARAGON_SAVES") {
        return dir.into();
    }
    std::env::var_os("LOCALAPPDATA")
        .map_or_else(std::env::temp_dir, std::path::PathBuf::from)
        .join("Paragon")
        .join("saves")
}

/// Where Paragon's own saves of the original's format are kept, laid out as a profile's characters are
/// (`<character>/Saves/<Slot_n | AutoSave_n | QuickSave_1>/<name>.das`): `Characters` in [`own_saves_dir`]. Never the
/// profile's, which Paragon writes only where a test or the player asks.
pub fn own_characters_dir() -> std::path::PathBuf {
    own_saves_dir().join("Characters")
}

#[cfg(test)]
mod slot_folder_tests {
    use super::slot_folder;
    use std::path::Path;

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
}
