//! Save slot selection and the last played game.
use super::saves_dir;
use paragon_core::gui::panels::saves::autosave_name;
use std::path::PathBuf;

/// The slot a character's next autosave takes, as the proxy computes it (0x006D1C60 → 0x006D15D0 → 0x006D1160 →
/// 0x006D0A50, into +0x7C): the first free slot of 1 to 4, else the oldest autosave's (the list at +0x134 sorted newest
/// first by the `.das` time; here the file's). `file` names a save's file ([`save_file`]).
pub fn autosave_slot(character: &str, file: impl Fn(&str) -> PathBuf) -> u32 {
    paragon_core::gui::panels::saves::autosave_slot_of(|n| {
        std::fs::metadata(file(&autosave_name(character, n)))
            .and_then(|m| m.modified())
            .ok()
    })
}

/// Where the last game saved or loaded is kept: the engine's client option LastPlayedGame (DragonAge.ini's GameOptions,
/// set on every save and every load, 0x00646622, 0x00645799, through `SetLastPlayedGame` 0x006CB8D0; DAOLib
/// SAVES.md:247), whatever asked for it (a screen, a script, the remote control). The game's ini is never written, so
/// Paragon's is a file of its own beside its saves (a test's PARAGON_SAVES keeps its own), holding a load name
/// (`<character>/<slot>`, or `paragon:<name>`).
pub fn last_played_file() -> PathBuf {
    saves_dir().join("last_played")
}

/// `CClientOptions::SetLastPlayedGame` (0x006CB8D0): `load` becomes the last played game kept in `file`
/// ([`last_played_file`]), whole and in place of the one before it (the option's own setter, slot +0x54 of the
/// `ClientOptions`' +0x1A0, the CALL at 0x006CB8EF), and is on disk as the call returns (`SaveToDragonAgeIni`
/// 0x005E6280 at 0x006CB8F3): the file's folder is made where it is not there yet. An error where the file is not
/// written.
///
/// Not followed: the value is Paragon's load name (`<character>/<slot>`, `own:` or `paragon:`), not the exe's
/// savegame.das path: its one reader, the resume lookup (`ui::saves::last_played`), takes the load name first and the
/// game's LastPlayedGame path after it.
///
/// Not ported:
/// - The skip where there are no client options (`g_ClientOptions` 0x00C32938 null, 0x006CB8D7): the callers are
///   `SaveGame::Read` (0x00645799) and `SaveGame::Write` (0x00646622), which run in play, after start-up has made them.
/// - The rest of `SaveToDragonAgeIni`: the whole DragonAge.ini rewritten, pending video choices applied first
///   (0x005E62B2). Paragon never writes the game's ini, and the video choices are pending only while the options screen
///   is open, where no save or load runs.
/// - `CopyToSaved(true)` (0x005E4880 at 0x006CB8FC), the live options copied into the saved set: outside the options
///   screen the two are already equal (`paragon_core::gui::panels::options::Options::commit`, `revert`), and the last
///   played is read from the file, not from the saved set.
pub fn set_last_played_game(file: &std::path::Path, load: &str) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(file, load)
}

#[cfg(test)]
mod tests {

    use super::*;

    /// A folder of the test's own for a last-played file, not made yet.
    fn last_played_test_dir(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("paragon-last-played-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// `CClientOptions::SetLastPlayedGame` (0x006CB8D0) hands the value to the option's setter as it is (0x006CB8EF):
    /// what is kept is the string given, whole.
    #[test]
    fn set_last_played_game_0x006cb8d0_keeps_the_value_given_whole() {
        let dir = last_played_test_dir("whole");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("last_played");
        let set = set_last_played_game(&file, "own:Hero Of Ferelden/Slot_4");
        let kept = std::fs::read_to_string(&file);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(set.is_ok());
        assert_eq!(kept.unwrap(), "own:Hero Of Ferelden/Slot_4");
    }

    /// The setter assigns (0x006CB8EF): a later game saved or loaded takes the place of the one before it, none of the
    /// earlier value left, a shorter one after a longer one too.
    #[test]
    fn set_last_played_game_0x006cb8d0_a_later_value_replaces_the_earlier() {
        let dir = last_played_test_dir("replace");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("last_played");
        set_last_played_game(&file, "own:Hero Of Ferelden/AutoSave_2").unwrap();
        set_last_played_game(&file, "paragon:a").unwrap();
        let kept = std::fs::read_to_string(&file);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(kept.unwrap(), "paragon:a");
    }

    /// The value is on disk as the call returns (`SaveToDragonAgeIni` at 0x006CB8F3): the store is made where it is not
    /// there yet, and a write that cannot be made is answered as an error.
    #[test]
    fn set_last_played_game_0x006cb8d0_is_on_disk_as_it_returns() {
        let dir = last_played_test_dir("disk");
        // The folder is not there yet: it is made with the file.
        let file = dir.join("saves").join("last_played");
        let set = set_last_played_game(&file, "Hero/Slot_1");
        let kept = std::fs::read_to_string(&file);
        // A file stands where the folder would be: nothing can be written under it.
        let blocked = set_last_played_game(&file.join("last_played"), "Hero/Slot_1");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(set.is_ok());
        assert_eq!(kept.unwrap(), "Hero/Slot_1");
        assert!(blocked.is_err());
    }

    #[test]
    fn autosaves_fill_four_slots_then_take_the_oldest() {
        let dir = std::env::temp_dir().join(format!("paragon-autosave-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str| dir.join(format!("{name}.json"));
        let write = |n: u32, age: u64| {
            let f = std::fs::File::create(file(&autosave_name("Hero", n))).unwrap();
            f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age))
                .unwrap();
        };
        assert_eq!(autosave_slot("Hero", file), 1);
        write(1, 400);
        write(2, 300);
        assert_eq!(autosave_slot("Hero", file), 3);
        write(3, 200);
        write(4, 100);
        assert_eq!(autosave_slot("Hero", file), 1);
        write(1, 0);
        assert_eq!(autosave_slot("Hero", file), 2);
        assert_eq!(autosave_slot("Other", file), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
