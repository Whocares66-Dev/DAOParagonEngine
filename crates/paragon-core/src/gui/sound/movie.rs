use std::borrow::Cow;

/// The character a movie's `PlayGUISound` and `StopGUISound` argument is cut at (`PUSH 0x20` at 0x0051BBA0 and
/// 0x0051BC90, `std::wstring::find` from 0).
const GUI_SOUND_SEPARATOR: char = '\u{20}';

/// The cut both `GuiFSCommand` sound commands make of their "<row of sound_gui> <column>" argument, not trimmed: at its
/// first space; the row is the text before it as `ForScript_StringToInt` reads it (`wcstol` base 0, 0x004C0950: leading
/// blanks skipped, the base from the prefix, the rest ignored, 0 for no digits), and the column the text after it
/// (`substr(pos + 1)`). With no space the find answers npos: the row is read from the whole argument, and npos + 1
/// wraps to 0, so the column is the whole argument too.
fn split_row_and_column(args: &str) -> (i32, &str) {
    match args.split_once(GUI_SOUND_SEPARATOR) {
        Some((row, column)) => (crate::scripting::strings::wcstol(row), column),
        None => (crate::scripting::strings::wcstol(args), args),
    }
}

/// `GuiFSCommand::PlayGUISound` 0x0051BB60, a movie's "<row of sound_gui> <column>": the row and the column it hands
/// `GUI::GUIManager::PlayGUISound` (0x00522C30), which is always called. The cut is at the first space (0x0051BBAE) and
/// the column is `substr(pos + 1)` (0x0051BBE5); see [`split_row_and_column`].
pub fn gui_fs_command_play_gui_sound(args: &str) -> (i32, &str) {
    split_row_and_column(args)
}

/// The row of `sound_gui` `GUIManager::PlayGUISound` (0x00522C30) asks for where the row it was given has no sound in
/// the column (`PUSH 0x0` at 0x00522D4E).
const PLAY_GUI_SOUND_FALLBACK_ROW: i32 = 0;

/// `GUI::GUIManager::PlayGUISound` (0x00522C30): the FMOD event path an interface sound of `sound_gui` (table 0x98,
/// `GdaStore::FindTable` at 0x00522C8D) plays, by its row's ID and a column; none where nothing plays. A negative row
/// plays nothing (`JL` at 0x00522C6A). The column is trimmed of spaces and tabs at both ends (`ECString::Trim`
/// 0x004C3310 with 0x00ADEE0C, at 0x00522CB9), its A to Z lowered (`String::ToLowerAscii` 0x004C3970) and hashed
/// (0x004C1150) into the column the table's string getter (its slot +0x20, `CALL EDX` at 0x00522CF0) is asked for; a
/// column of only spaces and tabs, the empty one among them, is the empty column (`CheckedSubstring` 0x004C3250). Where the
/// cell is empty (its length 0, `CMP` at 0x00522D0E: the getter leaves the empty string for a row or cell the table
/// lacks) the same column of [`PLAY_GUI_SOUND_FALLBACK_ROW`] is asked for (0x00522D15 to 0x00522D52), and nothing plays
/// where that is empty too (0x00522D70). The text found is the path as the table holds it, not trimmed, which the
/// backend's `ForScript_PlaySound` (0x005BC7F0, on `SoundManager::Get` 0x005B9020's manager at 0x00522D89) plays with
/// no position and no settings (2-D). `cell`: the table's text at a row ID and a lowered column, none where it has no
/// such row or cell. `GUIManager::StopGUISound` (0x00522DC0) finds its path the same way and hands it to `StopByPath`
/// (0x005BA100).
///
/// Left: the table store's global and its +4 (0x00C1D090, tested at 0x00522C70 to 0x00522C82) and `FindTable` finding
/// `sound_gui` are the install's, which always has it. The SEH frame, the security cookie and the strings' constructor
/// and destructors (0x004C0D90, 0x004C0DB0) are the compiler's.
pub fn play_gui_sound(row: i32, column: &str, cell: impl Fn(i32, &str) -> Option<String>) -> Option<String> {
    if row < 0 {
        return None;
    }
    let column = crate::trim(column, &crate::SPACE_AND_TAB);
    let column = if column.as_bytes().iter().any(u8::is_ascii_uppercase) {
        Cow::Owned(column.to_ascii_lowercase())
    } else {
        Cow::Borrowed(column)
    };
    let found = |row: i32| cell(row, &column).filter(|path| !path.is_empty());
    found(row).or_else(|| found(PLAY_GUI_SOUND_FALLBACK_ROW))
}

/// `GuiFSCommand::StopGUISound` 0x0051BC50, a movie's "<row of sound_gui> <column>": the row and the column it hands
/// `GUI::GUIManager::StopGUISound` (0x00522DC0, called at 0x0051BCEC whatever the argument), read as `PlayGUISound`'s
/// are: the cut at the first space (0x0051BC9E), the column `substr(pos + 1)` (0x0051BCD5); see
/// [`split_row_and_column`].
pub fn gui_fs_command_stop_gui_sound(args: &str) -> (i32, &str) {
    split_row_and_column(args)
}

/// `GuiFSCommand::PlaySound` 0x0051D300, a movie's "<event path>": the event `GUI::GUIManager::PlaySound` (0x00522BF0)
/// plays, as the backend's `ForScript_PlaySound` (0x005BC7F0) is called with it, no position and no settings (2-D). The
/// whole argument is the path, not trimmed and not cut (0x0051D32E to 0x0051D36E); an empty one plays nothing, the
/// backend returning before it makes an instance (0x005BC819). None is that nothing.
pub fn gui_fs_command_play_sound(args: &str) -> Option<&str> {
    (!args.is_empty()).then_some(args)
}

#[cfg(test)]
mod tests;
