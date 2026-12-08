use crate::gui::panels::openers::strip_prefix_no_case;
use std::path::{Path, PathBuf};

/// The folder name `SaveGame::MakeNewHeroFolderName` gives a character none of whose name is left (the wide string at
/// 0x00B04D58, pushed at 0x00645B20).
pub(super) const HERO_FOLDER_FALLBACK: &str = "Hero";

/// The file stem `SaveGame::Write` gives a save none of whose name is left (the wide string at 0x00B06ADC, assigned at
/// 0x00646386).
pub const SAVE_FILE_FALLBACK: &str = "savegame";

/// The engine's folder name for a character: the name through `RemoveInvalidCharacters(false, false, false)`, `Hero`
/// where nothing of it is left (`SaveGame::MakeNewHeroFolderName` 0x00645B15, the length's test at 0x00645B1A).
pub fn hero_folder(name: &str) -> String {
    cleaned_or(name, HERO_FOLDER_FALLBACK)
}

/// The stem of a save's file: the save's name through `RemoveInvalidCharacters(false, false, false)`, `savegame` where
/// nothing of it is left (`SaveGame::Write` 0x00646377, the length's test at 0x0064637C).
pub fn save_file_stem(name: &str) -> String {
    cleaned_or(name, SAVE_FILE_FALLBACK)
}

/// `name` through `RemoveInvalidCharacters(false, false, false)`, `fallback` where nothing of it is left.
fn cleaned_or(name: &str, fallback: &str) -> String {
    let kept = crate::remove_invalid_characters(name, false, false, false);
    if kept.is_empty() { fallback.to_owned() } else { kept }
}

/// `SaveGame::MakeNewHeroFolderName` 0x00645A60: the hero's name cleaned ([`hero_folder`], 0x00645B15) is the folder's
/// name where `<characters>\<name>` is not there (the search at 0x00645BAD), or is there with neither a `Saves` folder
/// (0x00645C27) nor a `*.gff` (0x00645C8D); else the name with 1, 2, ... after it (the `%ls%d` format at 0x00645CE5,
/// the counter from 1, 0x00645B8D, added to at 0x00645CF4) is tried the same, the first that is free. `taken` is that
/// test of a name.
pub fn make_new_hero_folder_name(hero_name: &str, taken: impl Fn(&str) -> bool) -> String {
    let base = hero_folder(hero_name);
    if !taken(&base) {
        return base;
    }
    (1u32..)
        .map(|n| format!("{base}{n}"))
        .find(|name| !taken(name))
        .expect("a free name")
}

/// `SaveGame::CreateCharacterFolder` (0x00645FC0): the hero's folder named and made. `folder` is the `SaveGame`'s hero
/// folder (+0x18), none where its length (+0x2C) is 0: only then is it named, an unused name (`new_name`:
/// `MakeNewHeroFolderName` 0x00645A60 at 0x00645FFC, [`make_new_hero_folder_name`]), and a folder that has its name
/// keeps it (`JNZ` at 0x00645FF5). Then `<players><folder>` is made, its parents with it
/// (`ECFileAccess::CreateDirectory` 0x004C9010 with 1, 0x0064608F: `create_directory`, the host's), `players` the
/// `PLAYERS` alias (0x00ADFBE8 through `Aliases::Find` 0x004CA8D0). Answers what the making answered (0x006460AC,
/// 0x006460B5).
pub fn create_character_folder(
    folder: &mut Option<String>,
    players: &Path,
    new_name: impl FnOnce() -> String,
    create_directory: impl FnOnce(&Path) -> bool,
) -> bool {
    let name = folder.get_or_insert_with(new_name);
    create_directory(&players.join(name))
}

/// `SaveGame::CreateSlotFolder` (0x006460E0): a slot's folder made for the hero folder `folder` (the `SaveGame`'s
/// +0x18). Where the folder has no name (its length, +0x2C, is 0: `JNZ` at 0x00646115) it takes an unused one
/// (`new_name`: `MakeNewHeroFolderName` 0x00645A60 at 0x0064611C, [`make_new_hero_folder_name`], assigned at
/// 0x0064612D); a folder that has its name keeps it. Then `make` makes the slot's folder under that name (`SlotFolder`
/// 0x00643DD0 at 0x00646156, the slot and kind passed on, made with its parents by `ECFileAccess::CreateDirectory`
/// 0x004C9010 with 1 at 0x0064616A), and its answer is this one's (0x00646187, 0x00646190). The name given stays the
/// folder's whatever the making answers: it is assigned before.
pub fn create_slot_folder<R>(
    folder: &mut Option<String>,
    new_name: impl FnOnce() -> String,
    make: impl FnOnce(&str) -> R,
) -> R {
    make(folder.get_or_insert_with(new_name))
}

/// The first 12 bytes `Gff4::HasPcV40Header` (0x006454D0) asks of a save: `GFF ` (0x20464647, 0x006454DF), `V4.0`
/// (0x302E3456, 0x006454E7) and the platform `PC  ` (0x20204350, 0x006454F5).
pub(super) const SAVE_GFF_HEADER: [u8; 12] = *b"GFF V4.0PC  ";

/// The size a save must be larger than for `Gff4::HasPcV40Header` (`CMP [ESP + 0x8], 0x1C; JBE` at 0x006454D8): a
/// GFF4's header.
pub(super) const GFF_HEADER_SIZE: usize = 0x1C;

/// `Gff4::HasPcV40Header` (0x006454D0): the file is more than `GFF_HEADER_SIZE` bytes and begins `SAVE_GFF_HEADER`.
/// The file type and its version, at 12 and 16, are not tested.
pub fn has_pc_v40_header(data: &[u8]) -> bool {
    data.len() > GFF_HEADER_SIZE && data.starts_with(&SAVE_GFF_HEADER)
}

/// What `SaveGame::Read` keeps from the path of a save it took: the hero's folder and the picture it copies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SaveGameRead {
    /// The `SaveGame`'s hero folder (+0x18): the path's first folder after the characters' folder, empty where the path
    /// is not in it or has no folder after it.
    pub hero: String,
    /// The hero's picture copied (`ECFileAccess::CopyFile` 0x004C8FC0 at 0x0064599F, over a file already there:
    /// `failIfExists` false, `PUSH 0x0` at 0x0064598D), from and to: `<the save's folder>\<hero>.jpg` (the format at
    /// 0x00B06A84) to `<characters><hero>\<hero>.jpg` (0x00B06A64). None where the path is out of the characters'
    /// folder or has no `\` after it.
    pub picture: Option<(String, String)>,
}

/// `SaveGame::Read` (0x00645650) of the save at `path`, whose file read whole is `data`: none where the save is
/// refused, which is where it is not [`has_pc_v40_header`] (0x00645728) or, that passed, `supported`
/// (`IsSupportedVersion` at 0x0064573B, asked only then) refuses it; a refusal marks nothing and copies nothing
/// (0x00645A0B). A save taken is the last played (`SetLastPlayedGame` at 0x00645799, the caller's to mark on any answer
/// but none), whatever its path.
///
/// `players` is the `PLAYERS` alias (0x00ADFBE8 through `Aliases::Find`, 0x004CA8D0), the characters' folder with its
/// `\` after it. Where the path begins with it, its case aside (`PrefixEqualsNoCase` at 0x006457F8), the rest's part
/// before its first `\` (`find` at 0x00645845 and 0x00645858) is the hero's folder, and that folder's picture is copied
/// from the save's folder, the path up to its last `\` (0x00645891). A path out of the folder (`JZ` at 0x006457FF) or
/// with no `\` after it (`JL` at 0x0064584E) leaves the hero folder empty (0x00ADEF14, assigned at 0x006459ED) and
/// copies nothing. The copy's failure is not looked at (0x006459A4): the answer is made before it.
///
/// Left to the app's `savegame::open`: the file's reading (0x006456B1), which is `std::fs::read`, and the `SaveGame`'s
/// old buffer freed (0x0064574C), which a new `Save` each time has none of. The app gives Paragon's own characters
/// folder as `players`: the copy inside the player's original profile is not made, since Paragon never writes it.
pub fn save_game_read(
    data: &[u8],
    supported: impl FnOnce() -> bool,
    path: &str,
    players: &str,
) -> Option<SaveGameRead> {
    if !has_pc_v40_header(data) || !supported() {
        return None;
    }
    let hero = strip_prefix_no_case(path, players)
        .and_then(|rest| rest.split_once('\\'))
        .map(|(hero, _)| hero.to_owned());
    let Some(hero) = hero else {
        return Some(SaveGameRead::default());
    };
    let folder = path.rsplit_once('\\').map_or(path, |(folder, _)| folder);
    let picture = (format!("{folder}\\{hero}.jpg"), format!("{players}{hero}\\{hero}.jpg"));
    Some(SaveGameRead {
        hero,
        picture: Some(picture),
    })
}

/// The files `SaveGame::Write` (0x00646280) writes in a save's slot folder, and the picture it copies there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveGameWrite {
    /// The save's file: the save's name cleaned ([`save_file_stem`], 0x00646377, `savegame` where nothing is left,
    /// 0x00646386), then `.das` (0x00B06AD0, 0x00646404), in the slot folder (`SlotFolder` 0x00643DD0, `\` 0x00ADE368).
    pub das: String,
    /// Its metadata: the save's file then `.met` (0x00B06AC4, 0x0064647A).
    pub met: String,
    /// The hero's picture copied, from and to, over a file already there (`ECFileAccess::CopyFile` 0x004C8FC0 at
    /// 0x00646607, `failIfExists` false, `PUSH 0x0` at 0x006465F5): `<players><hero>\<hero>.jpg` (the format at
    /// 0x00B06A64, 0x0064659F) to `<slot folder>\<hero>.jpg` (0x00B06A84, 0x006465F0). Made only once both files are
    /// open (0x00646460, 0x006464BA), its failure not looked at (0x0064660C).
    pub picture: (String, String),
}

/// `SaveGame::Write` (0x00646280): where the save named `name` is written in `slot_folder` (the slot's folder with no
/// `\` after it), and the picture of the hero folder `hero` (the `SaveGame`'s +0x18) it copies from `players` (the
/// `PLAYERS` alias, 0x00ADFBE8 through `Aliases::Find` 0x004CA8D0, the characters' folder with its `\` after it).
///
/// Left to the app's `savewrite::write_slot`: the save and the metadata made into bytes (`FUN_004DBF40` at 0x00646314
/// and 0x00646329) and the slot folder made (`CreateSlotFolder` 0x006460E0 at 0x00646348), each a write refused where
/// it fails; the two files written (`FileAccess::Write` 0x004C8AF0); the save made the last played (`SetLastPlayedGame`
/// 0x006CB8D0 at 0x00646622, `capture::remember_played`); and the metadata's GFF freed (0x00646651), which a `Meta`
/// made each save has none of.
///
/// Not ported, as play does not reach them:
/// - The refusal of a `SaveGame` with no save GFF (+0x10, 0x006462D3) or no metadata GFF (+0x14, 0x006462DD): the
///   record's maker gives it the first (`NewSaveGame` 0x005D4770) and the state before this one the second
///   (`GameModeLoading::Worker` 0x006C6520 at 0x006C699E).
/// - The refusal where a GFF is not made into bytes (0x0064631B, 0x00646330): `FUN_004DBF40` answers 1 alone (`MOV AL,
///   0x1` at 0x004DBFF2, its one return).
/// - The save's file copied to the path in the last argument where that is not empty (0x0064663C): it is the loading
///   data's +0xD8 (`LEA EDX, [ESI + 0x10]` at 0x006C6ACB), the `SaveGameMessage`'s +0xC (0x006D1E03 through `BeginSave`
///   0x005D7FC0 and 0x006C578F), which the constructor leaves empty (0x005D4152) and no sender fills: those in code
///   assign it the empty string (0x005D5EF8, 0x00660B85, 0x00660BE0), and the two in text (`SaveGameMessage -1 2`,
///   `SaveLoad.SaveGame <slot>`) stop at the ints `SaveGameMessage::Read` (0x005D4210) reads before it.
///
/// Not followed: a `.met` that does not open (0x006464BA) leaves the exe's `.das` made and empty. `write_slot` builds
/// the slot beside the old one and drops it whole on a failure, so no half-written save is left.
pub fn save_game_write(players: &str, hero: &str, slot_folder: &str, name: &str) -> SaveGameWrite {
    let das = format!("{slot_folder}\\{}.das", save_file_stem(name));
    let met = format!("{das}.met");
    let picture = (
        format!("{players}{hero}\\{hero}.jpg"),
        format!("{slot_folder}\\{hero}.jpg"),
    );
    SaveGameWrite { das, met, picture }
}

/// A save's picture's file name in its slot folder (`SaveLoadProxy::ScreenshotPath`'s `L"screen.dds"`, 0x00B10BA0).
pub(super) const SCREENSHOT_FILE: &str = "screen.dds";

/// `SaveLoadProxy::ScreenshotPath` (0x006CB7A0): a save's picture, `SCREENSHOT_FILE` in its slot folder (`SlotFolder`
/// 0x00643DD0, then `\` 0x00ADE368). Where `must_open` (the save lists' callers, `GatherSaves` 0x006D0EC5 and `AddHero`
/// 0x006CEAB1, pass 1; the save's own, `GameModeLoading::Worker` 0x006C6B29, 0) and the file does not open for reading
/// (`FileAccess` with `GENERIC_READ`, `OPEN_EXISTING`, 0x006CB880: `opens` here), the path is the empty one
/// (0x00ADEF14, 0x006CB897); a file that opens is kept whatever its size.
pub fn screenshot_path(slot_folder: &Path, must_open: bool, opens: impl FnOnce(&Path) -> bool) -> PathBuf {
    let path = slot_folder.join(SCREENSHOT_FILE);
    if must_open && !opens(&path) {
        return PathBuf::new();
    }
    path
}
