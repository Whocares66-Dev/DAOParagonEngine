//! The save and load screens' lists (issue #19, #20): a slot's file names, a save's name in the list, the original's folders' kinds and the
//! lists' order. Moved from the app's ui/saves.rs (#392), which reads the folders and the talk table.

use crate::gui::views::SaveEntry;
use std::path::{Path, PathBuf};

/// The stem of an own save's file for a slot.
pub fn stem(slot: i32) -> String {
    format!("slot_{slot}")
}

/// The talk-table string of a kind's word: strref 399579 "Auto-save" for an autosave (1), 336243 "Quick Save" for the quicksave (2),
/// 395082 "Post-Campaign Save" (3), none for a manual save (0).
pub fn kind_word(kind: i32) -> Option<u32> {
    match kind {
        1 => Some(399_579),
        2 => Some(336_243),
        3 => Some(395_082),
        _ => None,
    }
}

/// A save's name in the list (the record's `Name`), as the proxy makes it (0x006CF550, its `%ls%ls%ls` at 0x006CF8BB): the
/// kind's word (strref 399579 "Auto-save" for an autosave (1), 336243 "Quick Save" for the quicksave (2), 395082
/// "Post-Campaign Save" (3), none for a manual save (0); with a word, ` (<slot>) - ` after it (0x00B10F74); then the save's
/// own name (the metadata's 16808), else the area's (16800), else `fallback`. So an autosave lists as
/// `Auto-save (2) - Redcliffe`, a manual save with no name as its area. `fallback` is the proxy's string argument, taken
/// here for the save's `.das` file name with its extension (`GatherSaves` 0x006D0A50 gives `AddSaveFileInfo` the entry its `*.das`
/// search found, and the last `%ls` is that entry's name).
pub fn list_name(word: &str, slot: i32, save_name: &str, area: &str, fallback: &str) -> String {
    let middle = if word.is_empty() {
        String::new()
    } else {
        format!(" ({slot}) - ")
    };
    let rest = [save_name, area]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or(fallback);
    format!("{word}{middle}{rest}")
}

/// The autosaves a character has: four slots (DAOLib dev/script_commands/players.md "The slot and the gates").
pub const AUTOSAVE_SLOTS: u32 = 4;

/// The name of a character's autosave slot `n` (1 to 4) among Paragon's own saves: `autosave_<character>_<n>`, the
/// engine's `Characters\<char>\Saves\AutoSave_<n>` in Paragon's flat folder (the character's name cleaned as
/// the app's `save_file` cleans it).
pub fn autosave_name(character: &str, n: u32) -> String {
    format!("autosave_{character}_{n}")
}

/// The name of a character's quicksave among Paragon's own saves: `quicksave_<character>_1`, the engine's one slot
/// `Characters\<char>\Saves\QuickSave_1` (the proxy's +0x8C must be 1, 0x006D1C60).
pub fn quicksave_name(character: &str) -> String {
    format!("quicksave_{character}_1")
}

/// The name of a character's post-campaign save among Paragon's own saves: `postcampaign_<character>_1`, the engine's one slot
/// `Characters\<char>\Saves\PostCampaign_1` (kind 3 of `SaveLoadProxy::HandleMessage_SaveGameMessage` 0x006D1C60 saves at slot 1).
pub fn post_campaign_name(character: &str) -> String {
    format!("postcampaign_{character}_1")
}

/// The slot a character's next autosave takes, as the proxy computes it (0x006D1C60 → 0x006D15D0 → 0x006D1160 →
/// 0x006D0A50, into +0x7C): the first free slot of 1 to 4, else the oldest autosave's (the list at +0x134 sorted newest
/// first by the `.das` time; here the file's). `time` gives slot `n`'s save's time, none where the slot is free.
pub fn autosave_slot_of<T: Ord>(time: impl Fn(u32) -> Option<T>) -> u32 {
    let mut oldest: Option<(T, u32)> = None;
    for n in 1..=AUTOSAVE_SLOTS {
        let Some(time) = time(n) else {
            return n;
        };
        if oldest.as_ref().is_none_or(|(t, _)| time < *t) {
            oldest = Some((time, n));
        }
    }
    oldest.map_or(1, |(_, n)| n)
}

/// The folder name `SaveGame::MakeNewHeroFolderName` gives a character none of whose name is left (the wide string at
/// 0x00B04D58, pushed at 0x00645B20).
pub const HERO_FOLDER_FALLBACK: &str = "Hero";

/// The file stem `SaveGame::Write` gives a save none of whose name is left (the wide string at 0x00B06ADC, assigned at
/// 0x00646386).
pub const SAVE_FILE_FALLBACK: &str = "savegame";

/// The engine's folder name for a character: the name through `RemoveInvalidCharacters(false, false, false)`, `Hero`
/// where nothing of it is left (`SaveGame::MakeNewHeroFolderName` 0x00645B15, the length's test at 0x00645B1A).
pub fn hero_folder(name: &str) -> String {
    let kept = crate::remove_invalid_characters(name, false, false, false);
    if kept.is_empty() {
        HERO_FOLDER_FALLBACK.to_owned()
    } else {
        kept
    }
}

/// The stem of a save's file: the save's name through `RemoveInvalidCharacters(false, false, false)`, `savegame` where
/// nothing of it is left (`SaveGame::Write` 0x00646377, the length's test at 0x0064637C).
pub fn save_file_stem(name: &str) -> String {
    let kept = crate::remove_invalid_characters(name, false, false, false);
    if kept.is_empty() {
        SAVE_FILE_FALLBACK.to_owned()
    } else {
        kept
    }
}

/// The slot folder of an own save by its file stem (the stems saving.rs and the save screen name them by): `slot_<n>` is
/// `Slot_<n>`, `autosave_<character>_<n>` is `AutoSave_<n>` and `quicksave_<character>_<n>` is `QuickSave_<n>`, `postcampaign_<character>_<n>` is `PostCampaign_<n>`, the
/// engine's folders (`SaveGame::SlotFolder` 0x00643DD0: `<characters>\<hero>\Saves\<prefix><n>`, the prefix by kind; DAOLib
/// dev/SAVES.md).
pub fn slot_folder_of(file: &str) -> Option<String> {
    if let Some(n) = file.strip_prefix("slot_").and_then(|n| n.parse::<u32>().ok()) {
        return Some(format!("{}{n}", slot_prefix(0)));
    }
    for (prefix, folder) in [
        ("autosave_", slot_prefix(1)),
        ("quicksave_", slot_prefix(2)),
        ("postcampaign_", slot_prefix(3)),
    ] {
        if let Some(n) = file
            .strip_prefix(prefix)
            .and_then(|rest| rest.rsplit_once('_'))
            .and_then(|(_, n)| n.parse::<u32>().ok())
        {
            return Some(format!("{folder}{n}"));
        }
    }
    None
}

/// The end, past the last, of the manual slots `SaveLoadProxy::GatherSaves` (0x006D0A50) looks for a free one in (501,
/// stored at 0x006D0AB3 for kind 0): the search starts at 1 and stops before it (`CMP ESI, [ESP + 0x18]; JL` at
/// 0x006D0FC5), so slots 1 to 500.
pub const MANUAL_SLOT_END: u32 = 0x1F5;

/// The next free manual slot of a character's saves folder, `names` its folders' (`SaveLoadProxy::GatherSaves` 0x006D0A50
/// for kind 0, into the proxy's +0x6C, which a new save's slot -1 takes, `HandleMessage_SaveGameMessage` 0x006D1C60):
/// `Slot_<n>` for the lowest n from 1 that no `Slot_<n>` folder has (the set's `count` at 0x006D0FB9), short of
/// [`MANUAL_SLOT_END`]; with every one taken, `Slot_0`, the 0 the caller sets before the call (0x006D120F), which the
/// handler takes as a slot (`CMP EBP, 0x1F4; JA` at 0x006D1D02 is unsigned). A folder's n is what follows the prefix as
/// `wcstol` base 0 reads it (`ForScript_StringToInt` at 0x006D0D53): `Slot_3 - Copy` holds 3, `Slot_010` 8, and a name
/// with no number 0, which is in the set from the start (0x006D0B13).
///
/// Left: the exe counts a folder only where the first `*.das` in it is a file that is not empty (0x006D0D1B, 0x006D0D25).
/// Every folder here counts: the engine leaves no slot folder without its `.das`, and the app's `write_slot` writes only
/// to a folder that is not there, so a slot whose folder is empty must stay taken.
pub fn next_slot(names: impl IntoIterator<Item = String>) -> String {
    let free = free_manual_slot(
        names
            .into_iter()
            .filter_map(|name| Some(crate::scripting::strings::wcstol(name.strip_prefix(slot_prefix(0))?))),
    );
    format!("{}{free}", slot_prefix(0))
}

/// The free manual slot `SaveLoadProxy::GatherSaves` (0x006D0A50) answers for kind 0, `taken` the slots of the manual
/// saves it listed (each put in the set as its save is listed, 0x006D0D67): the lowest from 1 that none has (the set's
/// `count` at 0x006D0FB9), short of [`MANUAL_SLOT_END`]; with every one taken the 0 `RefreshSaves` sets before the call
/// (0x006D120F) is left, and kind 0 has no oldest save to fall back on (the kinds 1 to 3 alone do, 0x006D0FD9).
pub fn free_manual_slot(taken: impl IntoIterator<Item = i32>) -> i32 {
    let taken: std::collections::HashSet<i32> = taken.into_iter().collect();
    (1..MANUAL_SLOT_END as i32).find(|n| !taken.contains(n)).unwrap_or(0)
}

/// `SaveGame::MakeNewHeroFolderName` 0x00645A60: the hero's name cleaned ([`hero_folder`], 0x00645B15) is the folder's name
/// where `<characters>\<name>` is not there (the search at 0x00645BAD), or is there with neither a `Saves` folder (0x00645C27)
/// nor a `*.gff` (0x00645C8D); else the name with 1, 2, ... after it (the `%ls%d` format at 0x00645CE5, the counter from 1,
/// 0x00645B8D, added to at 0x00645CF4) is tried the same, the first that is free. `taken` is that test of a name.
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
/// `MakeNewHeroFolderName` 0x00645A60 at 0x00645FFC, [`make_new_hero_folder_name`]), and a folder that has its name keeps
/// it (`JNZ` at 0x00645FF5). Then `<players><folder>` is made, its parents with it (`ECFileAccess::CreateDirectory`
/// 0x004C9010 with 1, 0x0064608F: `create_directory`, the host's), `players` the `PLAYERS` alias (0x00ADFBE8 through
/// `Aliases::Find` 0x004CA8D0). Answers what the making answered (0x006460AC, 0x006460B5).
pub fn create_character_folder(
    folder: &mut Option<String>,
    players: &std::path::Path,
    new_name: impl FnOnce() -> String,
    create_directory: impl FnOnce(&std::path::Path) -> bool,
) -> bool {
    let name = folder.get_or_insert_with(new_name);
    create_directory(&players.join(name))
}

/// `SaveGame::CreateSlotFolder` (0x006460E0): a slot's folder made for the hero folder `folder` (the `SaveGame`'s +0x18).
/// Where the folder has no name (its length, +0x2C, is 0: `JNZ` at 0x00646115) it takes an unused one (`new_name`:
/// `MakeNewHeroFolderName` 0x00645A60 at 0x0064611C, [`make_new_hero_folder_name`], assigned at 0x0064612D); a folder that
/// has its name keeps it. Then `make` makes the slot's folder under that name (`SlotFolder` 0x00643DD0 at 0x00646156, the
/// slot and kind passed on, made with its parents by `ECFileAccess::CreateDirectory` 0x004C9010 with 1 at 0x0064616A),
/// and its answer is this one's (0x00646187, 0x00646190). The name given stays the folder's whatever the making answers:
/// it is assigned before.
pub fn create_slot_folder<R>(
    folder: &mut Option<String>,
    new_name: impl FnOnce() -> String,
    make: impl FnOnce(&str) -> R,
) -> R {
    make(folder.get_or_insert_with(new_name))
}

/// The first 12 bytes `Gff4::HasPcV40Header` (0x006454D0) asks of a save: `GFF ` (0x20464647, 0x006454DF), `V4.0`
/// (0x302E3456, 0x006454E7) and the platform `PC  ` (0x20204350, 0x006454F5).
pub const SAVE_GFF_HEADER: [u8; 12] = *b"GFF V4.0PC  ";

/// The size a save must be larger than for `Gff4::HasPcV40Header` (`CMP [ESP + 0x8], 0x1C; JBE` at 0x006454D8): a GFF4's
/// header.
pub const GFF_HEADER_SIZE: usize = 0x1C;

/// `Gff4::HasPcV40Header` (0x006454D0): the file is more than [`GFF_HEADER_SIZE`] bytes and begins [`SAVE_GFF_HEADER`].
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
    /// 0x00B06A84) to `<characters><hero>\<hero>.jpg` (0x00B06A64). None where the path is out of the characters' folder or
    /// has no `\` after it.
    pub picture: Option<(String, String)>,
}

/// `SaveGame::Read` (0x00645650) of the save at `path`, whose file read whole is `data`: none where the save is refused,
/// which is where it is not [`has_pc_v40_header`] (0x00645728) or, that passed, `supported` (`IsSupportedVersion` at
/// 0x0064573B, asked only then) refuses it; a refusal marks nothing and copies nothing (0x00645A0B). A save taken is the
/// last played (`SetLastPlayedGame` at 0x00645799, the caller's to mark on any answer but none), whatever its path.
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
    let hero = path
        .get(..players.len())
        .filter(|prefix| prefix.eq_ignore_ascii_case(players))
        .and_then(|_| path[players.len()..].split_once('\\'))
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
    /// 0x00646607, `failIfExists` false, `PUSH 0x0` at 0x006465F5): `<players><hero>\<hero>.jpg` (the format at 0x00B06A64,
    /// 0x0064659F) to `<slot folder>\<hero>.jpg` (0x00B06A84, 0x006465F0). Made only once both files are open
    /// (0x00646460, 0x006464BA), its failure not looked at (0x0064660C).
    pub picture: (String, String),
}

/// `SaveGame::Write` (0x00646280): where the save named `name` is written in `slot_folder` (the slot's folder with no
/// `\` after it), and the picture of the hero folder `hero` (the `SaveGame`'s +0x18) it copies from `players` (the
/// `PLAYERS` alias, 0x00ADFBE8 through `Aliases::Find` 0x004CA8D0, the characters' folder with its `\` after it).
///
/// Left to the app's `savewrite::write_slot`: the save and the metadata made into bytes (`FUN_004DBF40` at 0x00646314 and
/// 0x00646329) and the slot folder made (`CreateSlotFolder` 0x006460E0 at 0x00646348), each a write refused where it
/// fails; the two files written (`FileAccess::Write` 0x004C8AF0); the save made the last played (`SetLastPlayedGame`
/// 0x006CB8D0 at 0x00646622, `capture::remember_played`); and the metadata's GFF freed (0x00646651), which a `Meta` made
/// each save has none of.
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
/// Not followed: a `.met` that does not open (0x006464BA) leaves the exe's `.das` made and empty. `write_slot` builds the
/// slot beside the old one and drops it whole on a failure, so no half-written save is left.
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
pub const SCREENSHOT_FILE: &str = "screen.dds";

/// `SaveLoadProxy::ScreenshotPath` (0x006CB7A0): a save's picture, [`SCREENSHOT_FILE`] in its slot folder (`SlotFolder`
/// 0x00643DD0, then `\` 0x00ADE368). Where `must_open` (the save lists' callers, `GatherSaves` 0x006D0EC5 and `AddHero`
/// 0x006CEAB1, pass 1; the save's own, `GameModeLoading::Worker` 0x006C6B29, 0) and the file does not open for reading (`FileAccess` with `GENERIC_READ`, `OPEN_EXISTING`,
/// 0x006CB880: `opens` here), the path is the empty one (0x00ADEF14, 0x006CB897); a file that opens is kept whatever
/// its size.
pub fn screenshot_path(slot_folder: &Path, must_open: bool, opens: impl FnOnce(&Path) -> bool) -> PathBuf {
    let path = slot_folder.join(SCREENSHOT_FILE);
    if must_open && !opens(&path) {
        return PathBuf::new();
    }
    path
}

/// An own save's slot and kind by its file's stem: `slot_<n>` a manual save (kind 0), `autosave_<character>_<n>` an
/// autosave (kind 1, capture.rs's `autosave_name`), `quicksave_<character>_<n>` the quicksave (kind 2, `quicksave_name`);
/// another a manual save past the slots.
pub fn own_slot(stem: &str) -> (i32, i32) {
    if let Some(n) = stem.strip_prefix("slot_").and_then(|n| n.parse::<i32>().ok()) {
        return (n, 0);
    }
    for (prefix, kind) in [("autosave_", 1), ("quicksave_", 2)] {
        if let Some(n) = stem
            .strip_prefix(prefix)
            .and_then(|rest| rest.rsplit_once('_'))
            .and_then(|(_, n)| n.parse::<i32>().ok())
        {
            return (n, kind);
        }
    }
    (9000, 0)
}

/// `SaveGame::SlotPrefix` (0x00642C70): the start of a save kind's slot folder name, as `SaveGame::SlotFolder` (0x00643DD0)
/// and the proxy's listing (0x006D0A50) use it: a manual save (0) `Slot_`, an autosave (1) `AutoSave_`, a quicksave (2)
/// `QuickSave_`, a post-campaign save (3) `PostCampaign_`; any other kind none (the empty string 0x00ADEF14).
pub const fn slot_prefix(kind: i32) -> &'static str {
    match kind {
        0 => "Slot_",
        1 => "AutoSave_",
        2 => "QuickSave_",
        3 => "PostCampaign_",
        _ => "",
    }
}

/// The original's folders the proxy lists, by their name's prefix (0x006D1160 -> 0x006D0A50 for kinds 0 to 3; the prefixes
/// [`slot_prefix`] gives each kind): a profile's have a kind of 10 more than the engine's.
pub const FOLDER_KINDS: [(&str, i32); 4] = [
    (slot_prefix(0), 10),
    (slot_prefix(1), 11),
    (slot_prefix(2), 12),
    (slot_prefix(3), 13),
];

/// A folder's kind (as [`FOLDER_KINDS`]) and number by its name, none for another folder. The number is what follows the
/// prefix as `wcstol` base 0 reads it (`SaveLoadProxy::GatherSaves` 0x006D0A50: the substring at 0x006D0D3F through
/// `ForScript_StringToInt` at 0x006D0D53, handed to `AddSaveFileInfo` at 0x006D0F2C), so every folder of a kind's
/// prefix is listed: `Slot_3 - Copy` as 3, one with no number as 0. The prefix is matched without regard to case, as the
/// `<prefix>*` pattern handed `FindFiles` (0x004C97C0, `FindFirstFileW`) matches on Windows (`SaveLoadProxy::FindNewestSaveOfKind`
/// 0x006CDE50, the pattern made at 0x006CDF2C), and the number read from past the prefix's length (`substr` at 0x006CE0D8).
pub fn original_folder(name: &str) -> Option<(i32, i32)> {
    FOLDER_KINDS.into_iter().find_map(|(prefix, kind)| {
        let rest = name
            .get(..prefix.len())
            .filter(|head| head.eq_ignore_ascii_case(prefix))
            .map(|_| &name[prefix.len()..])?;
        Some((kind, crate::scripting::strings::wcstol(rest)))
    })
}

/// `SaveLoadProxy::FindNewestSaveOfKind` (0x006CDE50): of a character's saves of the engine's `kind` (0 to 3, the folders
/// of [`slot_prefix`]'s prefix, listed by `FindFiles` 0x004C97C0 at 0x006CDF45 sorted by name without regard to case),
/// in that order, each whose time is strictly later than the newest's so far (none: 0, the caller's start at 0x006CF117)
/// becomes the newest (0x006CE0AE to 0x006CE0C1, then 0x006CE0F9 to 0x006CE11D): a save as old as the newest leaves it.
/// `folder_of` gives a save's engine kind and slot folder's name, none for a save of no such folder; the save's time is
/// its `.das`'s write time in seconds (`FindFiles`' entry +0x20), a slot folder whose front `*.das` is a folder or empty
/// having no save listed (daolib-sys's `save::slot_file`, 0x006CE09A, 0x006CE0A4). The caller runs it once a kind, 0 to 3
/// (`GatherCharacterFolders` 0x006CEFF0, 0x006CF1B8 to 0x006CF230), so the earlier kind keeps a tie.
pub fn find_newest_save_of_kind<'a>(
    newest: &mut Option<&'a SaveEntry>,
    kind: i32,
    saves: &'a [SaveEntry],
    folder_of: impl Fn(&SaveEntry) -> Option<(i32, &str)>,
) {
    let mut listed: Vec<(String, &SaveEntry)> = saves
        .iter()
        .filter_map(|e| {
            let (k, folder) = folder_of(e)?;
            (k == kind).then(|| (folder.to_lowercase(), e))
        })
        .collect();
    listed.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, save) in listed {
        if save.at > newest.map_or(0, |n| n.at) {
            *newest = Some(save);
        }
    }
}

/// What `SaveLoadProxy::SetMode` (0x006D1A50) does after storing the mode: modes 1 and 2 choose the hero and list the saves
/// again (0x006D1A7A, 0x006D1A86), mode 0 empties the list and sets the four selections to -1 (ClearSaves, 0x006D1AA4),
/// any other value does nothing more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeEffect {
    Refresh,
    Clear,
    Nothing,
}

/// The mode of neither screen, which the screen's close sets (`PUSH 0x0` at 0x0072DFC0 in `GUISaveLoad::Close` 0x0072DFB0;
/// `TEST EAX, EAX` at 0x006D1AA2 in SetMode).
pub const MODE_NONE: i32 = 0;
/// The save screen's mode (`CMP EAX, 1` at 0x006D1A83).
pub const MODE_SAVE: i32 = 1;
/// The load screen's mode (`CMP EAX, 2` at 0x006D1A77 in SetMode 0x006D1A50 and at 0x006CF8FC in `AddSaveFileInfo` 0x006CF550).
pub const MODE_LOAD: i32 = 2;

/// [`ModeEffect`] of a mode: the load mode is tested at 0x006D1A77 and the save mode at 0x006D1A83, both refreshing; mode 0
/// clears (0x006D1AA4).
pub fn mode_effect(mode: i32) -> ModeEffect {
    match mode {
        MODE_LOAD | MODE_SAVE => ModeEffect::Refresh,
        MODE_NONE => ModeEffect::Clear,
        _ => ModeEffect::Nothing,
    }
}

/// Whether a save's story text is read into the list: only in the load mode, the mode attribute (+0xAC) equal to
/// [`MODE_LOAD`] (`SaveLoadProxy::AddSaveFileInfo`, `CMP EAX, 2` at 0x006CF8FC).
pub fn story_listed(mode: i32) -> bool {
    mode == MODE_LOAD
}

/// The lists' order: the newest first.
pub fn newest_first(entries: &mut [SaveEntry]) {
    entries.sort_by_key(|e| std::cmp::Reverse(e.at));
}

/// `SaveLoadProxy::AddHero` (0x006CEA00): a hero, whose newest save is of time `at`, goes into the list before the first
/// hero strictly older (0x006CEF58 to 0x006CEF6A, `InsertAt` 0x006CEF86), else at its end (0x006CEFA5, 0x006CEFCC):
/// the list stays newest first, a hero as new as one listed going after it.
pub fn add_hero(heroes: &mut Vec<(u64, crate::gui::views::HeroEntry)>, at: u64, hero: crate::gui::views::HeroEntry) {
    let index = heroes
        .iter()
        .position(|(listed, _)| at > *listed)
        .unwrap_or(heroes.len());
    heroes.insert(index, (at, hero));
}

/// The character folders' names in the order the hero list takes them: by name without regard to case, one for the names alike.
pub fn hero_folders(names: &mut Vec<String>) {
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
}

/// [`crate::trim`] with its callers' set here, a space and a tab (0x00ADEE0C). A text of only those makes
/// the exe's `substr` throw; it is taken as empty here, which matches no module's name.
fn trim(s: &str) -> &str {
    crate::trim(s, &crate::SPACE_AND_TAB).unwrap_or_default()
}

/// A list as `ECString::Split` (0x004C4C20) makes one: the pieces between separators, in order, an empty piece left
/// out. The delimiter string is a set, any of its characters cutting (`find_first_of`, 0x004C1090 into 0x004C05B0), and
/// an empty set cuts nowhere. The exe compares UTF-16 units; the separators passed here are ASCII (',' 0x00AE8300,
/// ';' 0x00B055B0), which no surrogate pair or multi-byte character contains, so cutting a `str` at chars gives the
/// same pieces.
fn pieces<'a>(list: &'a str, separators: &'a [char]) -> impl Iterator<Item = &'a str> {
    list.split(separators).filter(|p| !p.is_empty())
}

/// Whether the hero import's list leaves a hero out, `SaveLoadProxy::RefreshHeroes(1)` (0x006CFB60) on the hero's newest
/// save's metadata. `modules` and `overrides` are that metadata's ModuleList (0x41A9, "single player;") and ModuleOverrides
/// (0x41AA, "SP;"); `current` the module being played (`CCModule::ForScript_GetName`), none before one is loaded; `table`
/// the rows of the ModuleOverrides table as (ModuleName 0xC9112DDA, the column 0x4612C7F7), none where the install has no
/// such table (`GdaStore::FindTableByName` 0x004E0590 answers none).
/// - A save whose metadata has no ModuleList stays (0x006CFB60's `HasField(0x41A9)`, at 0x006CFD27; a field present and
///   empty reads as absent, since core's `SaveMeta` keeps no presence; the engine writes none such).
/// - The table's rows of the module played (the name trimmed, compared as the wide strings are, with case) give the
///   overrides it allows, each row's split at ',' (0x00AE8300) added to one list; the save's own overrides, split at ';'
///   (0x00B055B0) and trimmed, must each be in it or the hero is left out (0x006D0040). A module with a row is judged by
///   its overrides alone.
/// - A module with no row (or no table) is judged by the ModuleList: the hero is left out when it holds the module's name
///   as a substring (`std::wstring::find`, after the label at 0x006D0075), where a module is loaded.
pub fn import_leaves_out(
    modules: &str,
    overrides: &str,
    current: Option<&str>,
    table: Option<&[(String, String)]>,
) -> bool {
    if modules.is_empty() {
        return false;
    }
    let name = current.unwrap_or_default();
    let mut found = false;
    let mut allowed: Vec<&str> = Vec::new();
    for (module, value) in table.unwrap_or_default() {
        if trim(module) == name {
            found = true;
            allowed.extend(pieces(value, &[',']).map(trim));
        }
    }
    if found {
        return pieces(overrides, &[';']).map(trim).any(|o| !allowed.contains(&o));
    }
    current.is_some() && modules.contains(name)
}

/// The module list's separator (the wide string at 0x00B055B0).
const MODULE_LIST_SEPARATOR: char = ';';
/// The tag a single-player module has when no ModuleOverrides row gives one (the wide string at 0x00B055B4).
const SINGLE_PLAYER_TAG: &str = "SP";
/// The module whose tag is [`SINGLE_PLAYER_TAG`] (the narrow string 0x0062A5A6 builds in 0x0062A560).
const SINGLE_PLAYER_MODULE: &str = "single player";

/// `CreatureAbilities::GetModuleListWithCurrent` (0x0062A3B0): the list a metadata's ModuleList (0x41A9) holds. `stored` is
/// the hero's list (`CreatureAbilities` +0x104) and `module` the module being played (`CCModule::ForScript_GetName`). A list
/// that holds the name anywhere (`std::wstring::find`, a substring) is answered as it is; else the name and a separator are
/// added, a separator first where the list is not empty and does not end in one. The engine stores that first separator
/// back into the hero's list (0x0062A4B7), so `stored` is changed the same way.
pub fn get_module_list_with_current(stored: &mut String, module: &str) -> String {
    if stored.contains(module) {
        return stored.clone();
    }
    if !stored.is_empty() && !stored.ends_with(MODULE_LIST_SEPARATOR) {
        stored.push(MODULE_LIST_SEPARATOR);
    }
    format!("{stored}{module}{MODULE_LIST_SEPARATOR}")
}

/// `CreatureAbilities::GetModuleOverrideListWithCurrent` (0x0062A560): the list a metadata's ModuleOverrides (0x41AA) holds.
/// `stored` is the hero's list (+0x120) and `tag` the module's ([`module_override_tag`]). A module with no tag answers the
/// stored list as it is (0x0062A733). Otherwise the tag and a separator are added on every call, with no test for a tag
/// already there, after a separator where the stored list is not empty and does not end in one (appended to the hero's list
/// itself, 0x0062A78F); an empty list gives the tag and a separator alone.
pub fn get_module_override_list_with_current(stored: &mut String, tag: &str) -> String {
    if tag.is_empty() {
        return stored.clone();
    }
    if !stored.is_empty() && !stored.ends_with(MODULE_LIST_SEPARATOR) {
        stored.push(MODULE_LIST_SEPARATOR);
    }
    format!("{stored}{tag}{MODULE_LIST_SEPARATOR}")
}

/// The module list (0x3FD3) and override list (0x3FD4) a creature with party data writes in its own struct
/// (`CreatureAbilities::SaveQuickbars` 0x0062B1E0, 0x0062B47B..0x0062B506): its stored `names` and `overrides` with the
/// module being played and its tag added ([`get_module_list_with_current`], [`get_module_override_list_with_current`]).
/// The separator the engine stores back into the creature's lists changes neither function's answer for a later call, so
/// the stored lists are taken as they are.
pub fn save_quickbars_module_lists(names: &str, overrides: &str, module: &str, tag: &str) -> (String, String) {
    (
        get_module_list_with_current(&mut names.to_owned(), module),
        get_module_override_list_with_current(&mut overrides.to_owned(), tag),
    )
}

/// The module's override tag as 0x0062A560 finds it: "SP" for the single-player module (compared without regard to case),
/// then, where the install has a ModuleOverrides table, the tag column (0x634D845D) of each row whose ModuleName (0xC9112DDA,
/// trimmed) equals the module's without regard to case, the last such row's standing; empty where nothing gave one.
/// `table`: the rows as (ModuleName, tag), none where there is no such table.
pub fn module_override_tag(module: &str, table: Option<&[(String, String)]>) -> String {
    let mut tag = String::new();
    if module.eq_ignore_ascii_case(SINGLE_PLAYER_MODULE) {
        tag = SINGLE_PLAYER_TAG.to_owned();
    }
    for (name, row_tag) in table.unwrap_or_default() {
        if trim(name).eq_ignore_ascii_case(module) {
            tag.clone_from(row_tag);
        }
    }
    tag
}

/// The creation screen's ImportEnabled after `RefreshHeroesForImportMessage` (0x006D08A0): an empty hero list sets it to 0
/// (the screen's attribute, +0xC8, through its vtable +0x54), a list with heroes leaves it as it was.
pub fn import_enabled_after_refresh(enabled: bool, heroes_left: usize) -> bool {
    enabled && heroes_left > 0
}

/// The save and load screens as their movie reads them below the root `SaveLoad` (`SaveLoadProxy`, its constructor
/// 0x006D2230 filing each attribute by name): the mode, the free slot, the current hero, whether saving is on, and the
/// lists of saves and heroes. A list's own text is empty; it tells its observers when its saves or heroes change
/// (lists.rs).
impl crate::gui::tree::Tree {
    /// A path below `SaveLoad`.
    pub(crate) fn save_load_path(&self, rest: &[&str]) -> Option<String> {
        let s = &self.saves;
        match rest {
            ["Mode"] => Some(s.mode.to_string()),
            ["OpenSlot"] => Some(s.open_slot.to_string()),
            // CurrentHero (+0xBC) and CurrentHeroDir (+0xE4), set together (`ResetForPregame` 0x006D0720,
            // `ImportHeroFromSave` 0x006D1850): the chosen hero's Name (HeroInfo +0x70, 0x006D0824) and its folder
            // (HeroInfo +0x98, 0x006D086F), which the list here is keyed by.
            ["CurrentHero"] => Some(s.current_hero().to_owned()),
            ["CurrentHeroDir"] => Some(s.hero.clone()),
            ["SavingEnabled"] => Some(u8::from(self.saving_enabled).to_string()),
            ["ImportItemIssues"] => Some(u8::from(s.import_item_issues).to_string()),
            ["SaveFileList" | "HeroList"] => Some(String::new()),
            ["SaveFileList", n, tail @ ..] => s.files.get(n.parse::<usize>().ok()?)?.field(tail),
            ["HeroList", n, tail @ ..] => s.heroes.get(n.parse::<usize>().ok()?)?.field(tail),
            _ => None,
        }
    }

    /// How many saves or heroes a list below `SaveLoad` holds, none for another path.
    pub(crate) fn save_load_count(&self, path: &str) -> Option<usize> {
        match path {
            "SaveLoad.SaveFileList" => Some(self.saves.files.len()),
            "SaveLoad.HeroList" => Some(self.saves.heroes.len()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `SaveLoadProxy::ScreenshotPath` 0x006CB7FF to 0x006CB833: the slot's folder, `\`, then `screen.dds`.
    #[test]
    fn screenshot_path_0x006cb7a0_is_screen_dds_in_the_slot_folder() {
        let folder = Path::new("chars").join("Hero").join("Saves").join("Slot_3");
        let path = screenshot_path(&folder, false, |_| false);
        assert_eq!(path, folder.join(SCREENSHOT_FILE));
        assert_eq!(path.file_name().and_then(|f| f.to_str()), Some("screen.dds"));
        assert_eq!(path.parent(), Some(folder.as_path()));
    }

    /// 0x006CB86A: with no check (the Worker's 0, 0x006C6B29) the disk is not looked at, the path given even with no file.
    #[test]
    fn screenshot_path_0x006cb7a0_unchecked_never_opens_the_file() {
        let mut asked = false;
        let path = screenshot_path(Path::new("Slot_1"), false, |_| {
            asked = true;
            false
        });
        assert!(!asked);
        assert_eq!(path, Path::new("Slot_1").join(SCREENSHOT_FILE));
    }

    /// 0x006CB885 to 0x006CB89E: checked, a picture that does not open gives the empty path (0x00ADEF14).
    #[test]
    fn screenshot_path_0x006cb7a0_checked_and_unopened_is_empty() {
        let mut opened = None;
        let path = screenshot_path(Path::new("Slot_1"), true, |p| {
            opened = Some(p.to_path_buf());
            false
        });
        assert_eq!(path, PathBuf::new());
        assert_eq!(path.as_os_str(), "");
        assert_eq!(opened, Some(Path::new("Slot_1").join(SCREENSHOT_FILE)));
    }

    /// 0x006CB885: checked, only the open is tested, so an empty `screen.dds` that opens keeps its path.
    #[test]
    fn screenshot_path_0x006cb7a0_checked_keeps_an_empty_file_that_opens() {
        let folder = std::env::temp_dir().join(format!("paragon_screenshot_path_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(SCREENSHOT_FILE), b"").unwrap();
        let path = screenshot_path(&folder, true, |p| std::fs::File::open(p).is_ok());
        let _ = std::fs::remove_dir_all(&folder);
        assert_eq!(path, folder.join(SCREENSHOT_FILE));
    }

    /// `GatherSaves` 0x006D0EC5 (check 1): a slot folder with `screen.dds` lists its path, one without lists none.
    #[test]
    fn screenshot_path_0x006cb7a0_as_the_save_list_checks_it() {
        let root = std::env::temp_dir().join(format!("paragon_screenshot_list_{}", std::process::id()));
        let with = root.join("Slot_1");
        let without = root.join("Slot_2");
        std::fs::create_dir_all(&with).unwrap();
        std::fs::create_dir_all(&without).unwrap();
        std::fs::write(with.join(SCREENSHOT_FILE), b"DDS ").unwrap();
        let opens = |p: &Path| std::fs::File::open(p).is_ok();
        let listed = screenshot_path(&with, true, opens);
        let missing = screenshot_path(&without, true, opens);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(listed, with.join(SCREENSHOT_FILE));
        assert_eq!(missing, PathBuf::new());
    }

    /// `SaveGame::Write` (0x00646280): the save's file is `<slot folder>\<name cleaned>.das` (`\` 0x00ADE368, `.das`
    /// 0x00B06AD0), the name through RemoveInvalidCharacters(false, false, false) at 0x00646377.
    #[test]
    fn save_game_write_names_the_das_by_the_cleaned_name_in_the_slot_folder() {
        let wrote = save_game_write(r"C:\Chars\", "Ana", r"C:\Chars\Ana\Saves\Slot_3", "Before: the tower!");
        assert_eq!(wrote.das, r"C:\Chars\Ana\Saves\Slot_3\Beforethetower.das");
    }

    /// 0x0064637C to 0x00646392: a name of which nothing is left once cleaned is the file `savegame` (0x00B06ADC), as is no
    /// name at all (an autosave's, a quicksave's).
    #[test]
    fn save_game_write_names_a_save_with_nothing_left_of_its_name_savegame() {
        for name in ["", "\\/:*?\"<>| "] {
            let wrote = save_game_write(r"C:\Chars\", "Ana", r"C:\Slot_1", name);
            assert_eq!(wrote.das, format!(r"C:\Slot_1\{SAVE_FILE_FALLBACK}.das"), "{name:?}");
            assert_eq!(
                wrote.met,
                format!(r"C:\Slot_1\{SAVE_FILE_FALLBACK}.das.met"),
                "{name:?}"
            );
        }
    }

    /// 0x00646466 to 0x0064647A: the metadata is the save file's whole path with `.met` (0x00B06AC4) after it.
    #[test]
    fn save_game_write_puts_the_met_beside_the_das_as_das_met() {
        let wrote = save_game_write(r"C:\Chars\", "Ana", r"C:\Slot_1", "Camp");
        assert_eq!(wrote.met, format!("{}.met", wrote.das));
        assert_eq!(wrote.met, r"C:\Slot_1\Camp.das.met");
    }

    /// 0x00646549 to 0x006465F0: the hero's picture is copied from `<players><hero>\<hero>.jpg` (0x00B06A64, `players`
    /// the PLAYERS alias with its `\`) to `<slot folder>\<hero>.jpg` (0x00B06A84), the hero folder in all three places and
    /// the save's name in none.
    #[test]
    fn save_game_write_copies_the_heros_picture_from_the_character_folder_into_the_slot() {
        let wrote = save_game_write(r"C:\Chars\", "Ana2", r"C:\Chars\Ana2\Saves\Slot_7", "Camp");
        assert_eq!(
            wrote.picture,
            (
                r"C:\Chars\Ana2\Ana2.jpg".to_owned(),
                r"C:\Chars\Ana2\Saves\Slot_7\Ana2.jpg".to_owned()
            )
        );
    }

    /// `SaveGame::Read` (0x00645650) copies the picture back the other way: what Write puts in the slot is what Read takes
    /// from it, and Read's destination is Write's source.
    #[test]
    fn save_game_write_picture_is_the_one_save_game_read_copies_back() {
        let players = r"C:\Chars\";
        let folder = r"C:\Chars\Ana\Saves\Slot_2";
        let wrote = save_game_write(players, "Ana", folder, "Camp");
        let read = save_game_read(
            &[SAVE_GFF_HEADER.as_slice(), &[0; 32]].concat(),
            || true,
            &wrote.das,
            players,
        )
        .expect("taken");
        assert_eq!(read.hero, "Ana");
        assert_eq!(read.picture, Some((wrote.picture.1.clone(), wrote.picture.0.clone())));
    }

    fn hero(folder: &str) -> crate::gui::views::HeroEntry {
        crate::gui::views::HeroEntry {
            folder: folder.into(),
            ..Default::default()
        }
    }

    fn folders(heroes: &[(u64, crate::gui::views::HeroEntry)]) -> Vec<&str> {
        heroes.iter().map(|(_, h)| h.folder.as_str()).collect()
    }

    /// `AddHero` (0x006CEA00) puts a hero before the first one strictly older (0x006CEF5F, 0x006CEF6A → InsertAt
    /// 0x006CEF86), so a list built in any order is newest first.
    #[test]
    fn add_hero_0x006cea00_goes_before_the_first_older_hero() {
        let mut heroes = Vec::new();
        add_hero(&mut heroes, 20, hero("B"));
        add_hero(&mut heroes, 10, hero("C"));
        add_hero(&mut heroes, 30, hero("A"));
        add_hero(&mut heroes, 15, hero("D"));
        assert_eq!(folders(&heroes), ["A", "B", "D", "C"]);
    }

    /// A hero older than every listed one finds none older and is appended (0x006CEF73 to 0x006CEFCC); the first
    /// goes into the empty list.
    #[test]
    fn add_hero_0x006cea00_appends_the_oldest() {
        let mut heroes = Vec::new();
        add_hero(&mut heroes, 5, hero("A"));
        assert_eq!(folders(&heroes), ["A"]);
        add_hero(&mut heroes, 1, hero("B"));
        add_hero(&mut heroes, 0, hero("C"));
        assert_eq!(folders(&heroes), ["A", "B", "C"]);
    }

    /// The test is strictly newer (`JG`/`JA`, an equal time falls through to the next record at 0x006CEF6C): a hero
    /// as new as one listed goes after it, so equal heroes keep the order the folders were added in.
    #[test]
    fn add_hero_0x006cea00_puts_an_equal_time_after_the_listed_one() {
        let mut heroes = Vec::new();
        add_hero(&mut heroes, 10, hero("A"));
        add_hero(&mut heroes, 10, hero("B"));
        add_hero(&mut heroes, 5, hero("D"));
        add_hero(&mut heroes, 10, hero("C"));
        assert_eq!(folders(&heroes), ["A", "B", "C", "D"]);
    }

    /// The record keeps the folder it is given and its time (HeroInfo's constructor at 0x006CEA6B).
    #[test]
    fn add_hero_0x006cea00_keeps_the_folder_and_time() {
        let mut heroes = Vec::new();
        add_hero(&mut heroes, 7, hero("Surana"));
        assert_eq!(heroes[0].0, 7);
        assert_eq!(heroes[0].1.folder, "Surana");
    }

    /// `SaveGame::MakeNewHeroFolderName` (0x00645B1A) and `SaveGame::Write` (0x0064637C) test the cleaned name's length:
    /// an empty one is replaced by `Hero` (0x00B04D58) or `savegame` (0x00B06ADC); anything left is used as it is.
    #[test]
    fn empty_cleaned_names_take_the_callers_fallbacks() {
        assert_eq!(hero_folder("!! ?"), HERO_FOLDER_FALLBACK);
        assert_eq!(hero_folder(""), HERO_FOLDER_FALLBACK);
        assert_eq!(save_file_stem(".."), SAVE_FILE_FALLBACK);
        assert_eq!(save_file_stem(""), SAVE_FILE_FALLBACK);
        assert_eq!(hero_folder("Ana Maria"), "AnaMaria");
        assert_eq!(save_file_stem("Lyna's save #3!"), "Lynassave3");
    }

    /// A character's autosaves fill slots 1 to 4, then the oldest is taken (players.md "The slot and the gates").
    #[test]
    fn autosaves_fill_four_slots_then_take_the_oldest() {
        fn times(saved: &'static [(u32, u32)]) -> impl Fn(u32) -> Option<u32> {
            move |n| {
                saved
                    .iter()
                    .find(|(slot, _)| *slot == n)
                    .map(|(_, age)| u32::MAX - *age)
            }
        }
        assert_eq!(autosave_slot_of(times(&[])), 1);
        assert_eq!(autosave_slot_of(times(&[(1, 400), (2, 300)])), 3);
        assert_eq!(autosave_slot_of(times(&[(1, 400), (2, 300), (3, 200), (4, 100)])), 1);
        assert_eq!(autosave_slot_of(times(&[(1, 0), (2, 300), (3, 200), (4, 100)])), 2);
        assert_eq!(autosave_name("Hero", 3), "autosave_Hero_3");
        assert_eq!(quicksave_name("Hero"), "quicksave_Hero_1");
        assert_eq!(post_campaign_name("Hero"), "postcampaign_Hero_1");
    }

    /// `SaveGame::SlotFolder` 0x00643DD0: a slot's folder is its kind's prefix ([`slot_prefix`]) and the slot's number in
    /// decimal (`%ls%d`, 0x00B0684C), for each kind.
    #[test]
    fn slot_folder_0x00643dd0_names_each_kinds_folder() {
        assert_eq!(slot_folder_of("slot_7").as_deref(), Some("Slot_7"));
        assert_eq!(slot_folder_of("autosave_A_B_2").as_deref(), Some("AutoSave_2"));
        assert_eq!(slot_folder_of("quicksave_Hero_1").as_deref(), Some("QuickSave_1"));
        assert_eq!(
            slot_folder_of("postcampaign_Hero_12").as_deref(),
            Some("PostCampaign_12")
        );
        assert_eq!(
            slot_folder_of("slot_007").as_deref(),
            Some("Slot_7"),
            "the number as %d writes it"
        );
    }

    /// 0x00643DD0: the hero's part of the stem is not in the folder's name; only the kind and the number are (an autosave's
    /// character with underscores in it is passed over to the last `_`).
    #[test]
    fn slot_folder_0x00643dd0_takes_only_kind_and_number() {
        assert_eq!(slot_folder_of("autosave_Ana_Maria_3").as_deref(), Some("AutoSave_3"));
        assert_eq!(slot_folder_of("quicksave__5").as_deref(), Some("QuickSave_5"));
    }

    /// 0x00643DD0 is called with a slot's number and kind alone: a stem naming neither has no folder.
    #[test]
    fn slot_folder_0x00643dd0_a_stem_with_no_slot_has_none() {
        assert_eq!(slot_folder_of("other"), None);
        assert_eq!(slot_folder_of("slot_x"), None);
        assert_eq!(slot_folder_of("autosave_Hero"), None);
    }

    fn slots(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    /// `SaveLoadProxy::GatherSaves` 0x006D0A50 (the set's `count` from 1, 0x006D0FB0..0x006D0FD7): a new manual save takes
    /// the lowest slot no `Slot_<n>` folder has, a gap below a higher one first, not the one after the highest.
    #[test]
    fn gather_saves_0x006d0a50_a_manual_save_takes_the_lowest_free_slot() {
        assert_eq!(next_slot(slots(&["Slot_1", "Slot_3", "Slot_10"])), "Slot_2");
        assert_eq!(next_slot(slots(&["Slot_2", "Slot_10"])), "Slot_1");
        assert_eq!(next_slot(slots(&["Slot_3", "Slot_1", "Slot_2"])), "Slot_4");
    }

    /// 0x006D0A50: only the kind's folders are searched (the mask is `SlotPrefix(0)` and `*`, 0x006D0BCC): another kind's
    /// folder or another name takes no manual slot.
    #[test]
    fn gather_saves_0x006d0a50_only_slot_folders_take_a_manual_slot() {
        let names = slots(&["AutoSave_1", "QuickSave_1", "PostCampaign_1", "Other_1", "Slot_x"]);
        assert_eq!(next_slot(names), format!("{}1", slot_prefix(0)));
    }

    /// 0x006D0A50: slot 0 is in the set from the start (0x006D0B13) and the search starts at 1, so a character with no
    /// manual save takes slot 1, and a `Slot_0` folder changes nothing.
    #[test]
    fn gather_saves_0x006d0a50_no_manual_save_takes_slot_1() {
        assert_eq!(next_slot([]), "Slot_1");
        assert_eq!(next_slot(slots(&["Slot_0"])), "Slot_1");
    }

    /// 0x006D0A50: the search stops before [`MANUAL_SLOT_END`] (0x006D0AB3): slot 500 is the last it gives, and with all
    /// 500 taken the caller's 0 stays (0x006D120F).
    #[test]
    fn gather_saves_0x006d0a50_searches_manual_slots_1_to_500() {
        let last = MANUAL_SLOT_END - 1;
        let below: Vec<String> = (1..last).map(|n| format!("Slot_{n}")).collect();
        assert_eq!(next_slot(below.clone()), format!("Slot_{last}"));
        let mut all = below;
        all.push(format!("Slot_{last}"));
        all.push(format!("Slot_{}", MANUAL_SLOT_END + 1));
        assert_eq!(next_slot(all), "Slot_0");
    }

    /// 0x006D0A50: a folder's number is what follows the prefix as `wcstol` base 0 reads it (the substring at 0x006D0D3F,
    /// `ForScript_StringToInt` at 0x006D0D53): text after the digits is ignored, a leading 0 is octal and 0x hex, no
    /// number is the 0 already in the set, and a negative one is no slot the search asks for.
    #[test]
    fn gather_saves_0x006d0a50_reads_a_folders_number_as_wcstol_does() {
        assert_eq!(next_slot(slots(&["Slot_1 - Copy", "Slot_2_old"])), "Slot_3");
        assert_eq!(next_slot(slots(&["Slot_1", "Slot_2", "Slot_010"])), "Slot_3");
        let to_7_and_octal_10 = (1..8).map(|n| format!("Slot_{n}")).chain(["Slot_010".to_owned()]);
        assert_eq!(next_slot(to_7_and_octal_10), "Slot_9");
        assert_eq!(next_slot(slots(&["Slot_0x1", "Slot_0x2"])), "Slot_3");
        assert_eq!(next_slot(slots(&["Slot_-1", "Slot_copy"])), "Slot_1");
    }

    /// 0x006D0A50 for the quicksave and post-campaign kinds (limit 2, 0x006D0AC7): the one slot is 1, whose folder the
    /// names give.
    #[test]
    fn gather_saves_0x006d0a50_quick_and_post_campaign_saves_take_slot_1() {
        assert_eq!(slot_folder_of(&quicksave_name("Hero")).as_deref(), Some("QuickSave_1"));
        assert_eq!(
            slot_folder_of(&post_campaign_name("Hero")).as_deref(),
            Some("PostCampaign_1")
        );
    }

    /// 0x006D0A50 for the autosave kind (limit 5, 0x006D0ABD): the first free of 1 to 4, else the oldest autosave's slot
    /// (the last of its kind in the newest-first list, 0x006D101E..0x006D10AB), whichever slot that is.
    #[test]
    fn gather_saves_0x006d0a50_an_autosave_takes_the_first_free_else_the_oldest() {
        let at = |saved: &'static [(u32, u64)]| move |n: u32| saved.iter().find(|(s, _)| *s == n).map(|(_, t)| *t);
        assert_eq!(autosave_slot_of(at(&[(1, 5), (3, 7)])), 2);
        assert_eq!(autosave_slot_of(at(&[(1, 5), (2, 6), (3, 7)])), 4);
        assert_eq!(autosave_slot_of(at(&[(1, 9), (2, 6), (3, 2), (4, 8)])), 3);
        assert_eq!(autosave_slot_of(at(&[(1, 9), (2, 6), (3, 8), (4, 1)])), 4);
    }

    /// `SaveGame::CreateCharacterFolder` 0x00645FC0: an unnamed folder takes the unused name `MakeNewHeroFolderName` gives
    /// (0x00645FFC), a named one keeps its own (0x00645FF5), `<players><folder>` is what is made (0x0064608F) and the
    /// answer is the making's (0x006460AC, 0x006460B5).
    #[test]
    fn create_character_folder_0x00645fc0_names_once_and_answers_the_making() {
        let players = std::path::Path::new("players");
        let mut folder = None;
        let mut made = Vec::new();
        let new_name = || make_new_hero_folder_name("Ana Maria", |n| n == "AnaMaria");
        assert!(create_character_folder(&mut folder, players, new_name, |p| {
            made.push(p.to_path_buf());
            true
        }));
        assert_eq!(folder.as_deref(), Some("AnaMaria1"));
        let again = create_character_folder(
            &mut folder,
            players,
            || panic!("a named folder is not named again"),
            |p| {
                made.push(p.to_path_buf());
                false
            },
        );
        assert!(!again, "the making's failure is the answer");
        assert_eq!(folder.as_deref(), Some("AnaMaria1"));
        assert_eq!(made, [players.join("AnaMaria1"), players.join("AnaMaria1")]);
    }

    /// `SaveGame::CreateSlotFolder` 0x006460E0: a hero folder with no name (+0x2C is 0, 0x00646111) takes the unused name
    /// `MakeNewHeroFolderName` gives (0x0064611C, assigned at 0x0064612D), and the slot folder is made under it.
    #[test]
    fn create_slot_folder_0x006460e0_names_an_unnamed_hero_folder() {
        let mut folder = None;
        let mut made = Vec::new();
        let answer = create_slot_folder(
            &mut folder,
            || make_new_hero_folder_name("Ana Maria", |n| n == "AnaMaria"),
            |hero| {
                made.push(hero.to_owned());
                true
            },
        );
        assert!(answer);
        assert_eq!(folder.as_deref(), Some("AnaMaria1"));
        assert_eq!(made, ["AnaMaria1"]);
    }

    /// 0x006460E0: a hero folder with a name keeps it (`JNZ` at 0x00646115 skips `MakeNewHeroFolderName`).
    #[test]
    fn create_slot_folder_0x006460e0_keeps_a_named_hero_folder() {
        let mut folder = Some("Surana".to_owned());
        let mut made = Vec::new();
        create_slot_folder(
            &mut folder,
            || panic!("a named folder is not named again"),
            |hero| {
                made.push(hero.to_owned());
                true
            },
        );
        assert_eq!(folder.as_deref(), Some("Surana"));
        assert_eq!(made, ["Surana"]);
    }

    /// 0x006460E0: the name is assigned (0x0064612D) before the folder is made (0x0064616A), so it stays the hero
    /// folder's where the making fails, and a second call names nothing.
    #[test]
    fn create_slot_folder_0x006460e0_keeps_the_new_name_when_the_folder_is_not_made() {
        let mut folder = None;
        assert!(!create_slot_folder(
            &mut folder,
            || make_new_hero_folder_name("!!", |_| false),
            |_| false
        ));
        assert_eq!(folder.as_deref(), Some(HERO_FOLDER_FALLBACK));
        let mut names = 0;
        create_slot_folder(
            &mut folder,
            || {
                names += 1;
                "Other".to_owned()
            },
            |_| true,
        );
        assert_eq!(names, 0);
        assert_eq!(folder.as_deref(), Some(HERO_FOLDER_FALLBACK));
    }

    /// 0x006460E0: the answer is the making's, true where the slot folder was made (0x00646190) and false where not
    /// (0x00646187).
    #[test]
    fn create_slot_folder_0x006460e0_answers_whether_the_folder_was_made() {
        let mut folder = Some("Surana".to_owned());
        assert!(create_slot_folder(&mut folder, String::new, |_| true));
        assert!(!create_slot_folder(&mut folder, String::new, |_| false));
    }

    /// `SaveGame::MakeNewHeroFolderName` 0x00645A60: a name is free where its folder is not taken; else 1, 2, ... follow the cleaned
    /// name, and a name nothing is left of is `Hero`.
    #[test]
    fn make_new_hero_folder_name_counts_up_past_a_taken_name() {
        assert_eq!(make_new_hero_folder_name("Ana Maria", |_| false), "AnaMaria");
        assert_eq!(make_new_hero_folder_name("Ana Maria", |n| n == "AnaMaria"), "AnaMaria1");
        assert_eq!(
            make_new_hero_folder_name("Ana Maria", |n| n == "AnaMaria" || n == "AnaMaria1"),
            "AnaMaria2"
        );
        assert_eq!(make_new_hero_folder_name("!!", |_| false), "Hero");
    }

    /// An own save's file names its slot and kind: a manual slot, a character's autosave (a name with `_` in it too).
    #[test]
    fn own_saves_slot_and_kind_by_file() {
        assert_eq!(own_slot("slot_7"), (7, 0));
        assert_eq!(own_slot("autosave_Tester_3"), (3, 1));
        assert_eq!(own_slot("autosave_Two_Names_2"), (2, 1));
        assert_eq!(own_slot("lot_camp1"), (9000, 0));
        assert_eq!(stem(4), "slot_4");
    }

    /// The word comes before ` (<slot>) - ` where there is one, and a manual save has none.
    #[test]
    fn a_kinds_word_comes_before_its_slot() {
        assert_eq!(
            list_name("Auto-save", 2, "", "Redcliffe", "x"),
            "Auto-save (2) - Redcliffe"
        );
        assert_eq!(list_name("", 2, "", "", "slot_2"), "slot_2");
        assert_eq!(kind_word(0), None);
        assert_eq!(kind_word(2), Some(336_243));
    }

    /// `SaveLoadProxy::AddSaveFileInfo` (0x006CF550): each kind's word, by its strref (0x618DB, 0x52173, 0x6074A); a manual
    /// save and any other kind none.
    #[test]
    fn add_save_file_info_0x006cf550_each_kind_has_its_word() {
        assert_eq!(kind_word(0), None);
        assert_eq!(kind_word(1), Some(0x618DB));
        assert_eq!(kind_word(2), Some(0x52173));
        assert_eq!(kind_word(3), Some(0x6074A));
        assert_eq!(kind_word(4), None);
    }

    /// 0x006CF550: ` (<number>) - ` (0x00B10F74) follows the word only where its text is not empty (0x006CF85D).
    #[test]
    fn add_save_file_info_0x006cf550_the_number_follows_a_word_only() {
        assert_eq!(list_name("Quick Save", 1, "Camp", "", "x.das"), "Quick Save (1) - Camp");
        assert_eq!(
            list_name("Post-Campaign Save", 12, "", "Denerim", "x.das"),
            "Post-Campaign Save (12) - Denerim"
        );
        assert_eq!(list_name("", 7, "Camp", "", "x.das"), "Camp", "no word: no number");
    }

    /// 0x006CF550: the save's own name first, else the area's, else the file name passed in (0x006CF7CD..0x006CF84D).
    #[test]
    fn add_save_file_info_0x006cf550_name_then_area_then_file() {
        assert_eq!(
            list_name("", 3, "Before the tower", "The Fade", "a.das"),
            "Before the tower"
        );
        assert_eq!(list_name("", 3, "", "The Fade", "a.das"), "The Fade");
        assert_eq!(list_name("", 3, "", "", "a.das"), "a.das");
        assert_eq!(list_name("Auto-save", 3, "", "", "a.das"), "Auto-save (3) - a.das");
    }

    /// 0x006CF550 with no metadata: the file name after the same word and number (0x006CF9F0); Paragon's empty metadata
    /// gives it.
    #[test]
    fn add_save_file_info_0x006cf550_no_metadata_lists_the_file() {
        assert_eq!(list_name("", 1, "", "", "savegame.das"), "savegame.das");
        assert_eq!(
            list_name("Auto-save", 1, "", "", "savegame.das"),
            "Auto-save (1) - savegame.das"
        );
    }

    /// 0x006CF550: the story is read in the load mode alone (0x006CF8FC).
    #[test]
    fn add_save_file_info_0x006cf550_story_in_load_mode_only() {
        assert!(story_listed(MODE_LOAD));
        assert!(!story_listed(MODE_SAVE));
        assert!(!story_listed(MODE_NONE));
    }

    /// 0x006CF550: an entry goes before the first one strictly older, so the list runs newest first.
    #[test]
    fn add_save_file_info_0x006cf550_newest_first() {
        let at = |at| SaveEntry {
            at,
            ..Default::default()
        };
        let mut saves = [at(5), at(9), at(1), at(7)];
        newest_first(&mut saves);
        assert_eq!(saves.map(|e| e.at), [9, 7, 5, 1]);
    }

    /// 0x006CF550: an entry as old as one listed goes after it (the strict tests at 0x006CFAA0 and 0x006CFAAE), so equal
    /// times keep the order they were gathered in.
    #[test]
    fn add_save_file_info_0x006cf550_equal_times_keep_their_order() {
        let at = |at, slot| SaveEntry {
            at,
            slot,
            ..Default::default()
        };
        let mut saves = [at(4, 1), at(4, 2), at(6, 3), at(4, 4)];
        newest_first(&mut saves);
        assert_eq!(saves.map(|e| e.slot), [3, 1, 2, 4]);
    }

    /// `SaveLoadProxy::GatherSaves` 0x006D0A50: a folder of a kind's prefix is listed under that kind with the number
    /// `wcstol` base 0 reads after the prefix (0x006D0D53, to `AddSaveFileInfo` at 0x006D0F2C); another name is not.
    #[test]
    fn gather_saves_0x006d0a50_lists_a_kinds_folders_by_prefix_and_number() {
        assert_eq!(original_folder("Slot_4"), Some((10, 4)));
        assert_eq!(original_folder("AutoSave_2"), Some((11, 2)));
        assert_eq!(original_folder("QuickSave_1"), Some((12, 1)));
        assert_eq!(original_folder("PostCampaign_1"), Some((13, 1)));
        assert_eq!(original_folder("Slot_3 - Copy"), Some((10, 3)));
        assert_eq!(original_folder("Slot_x"), Some((10, 0)));
        assert_eq!(original_folder("Other_1"), None);
    }

    /// 0x006D0A50: the `.das` entry the search found is `AddSaveFileInfo`'s string (ESI pushed at 0x006D0F1F), so a save
    /// with neither a name nor an area lists by its file's name, after the kind's word and the folder's number.
    #[test]
    fn gather_saves_0x006d0a50_gives_the_das_entry_as_the_list_names_last_resort() {
        let (_, number) = original_folder("AutoSave_2").unwrap();
        assert_eq!(
            list_name("Auto-save", number, "", "", "save.das"),
            "Auto-save (2) - save.das"
        );
        assert_eq!(list_name("", 7, "", "", "save.das"), "save.das");
    }

    /// A save of the slot folder `folder` of the engine's `kind`, written at `at`.
    fn slot_save(kind: i32, folder: &str, at: u64) -> SaveEntry {
        SaveEntry {
            kind,
            at,
            load: format!("Hero/{folder}"),
            ..Default::default()
        }
    }

    /// The tests' saves' kind and folder, as the app's `save_folder` gives them; a load name with no folder has none.
    fn test_folder(e: &SaveEntry) -> Option<(i32, &str)> {
        let (_, folder) = e.load.rsplit_once('/')?;
        Some((e.kind, folder))
    }

    /// The newest over the kinds 0 to 3 in order, as `GatherCharacterFolders` (0x006CF1B8 to 0x006CF230) runs it.
    fn newest_over_kinds(saves: &[SaveEntry]) -> Option<&SaveEntry> {
        let mut newest = None;
        for kind in 0..FOLDER_KINDS.len() as i32 {
            find_newest_save_of_kind(&mut newest, kind, saves, test_folder);
        }
        newest
    }

    /// 0x006CE0AE to 0x006CE0C1: a save strictly later than the newest so far becomes it; from none, the time to beat is
    /// 0 (0x006CF117), so a save dated 0 is never the newest.
    #[test]
    fn find_newest_save_of_kind_0x006cde50_takes_a_strictly_later_save() {
        let saves = [
            slot_save(0, "Slot_1", 5),
            slot_save(0, "Slot_2", 9),
            slot_save(0, "Slot_3", 7),
        ];
        let mut newest = None;
        find_newest_save_of_kind(&mut newest, 0, &saves, test_folder);
        assert_eq!(newest.map(|e| e.load.as_str()), Some("Hero/Slot_2"));

        let dated_zero = [slot_save(0, "Slot_1", 0)];
        let mut newest = None;
        find_newest_save_of_kind(&mut newest, 0, &dated_zero, test_folder);
        assert!(newest.is_none());
    }

    /// 0x006CE0C1 (`JBE`): a save as old as the newest leaves it, and the kind's folders are taken in `FindFiles`' order,
    /// by name without regard to case (0x006CDF31), so the first of them by name keeps a tie.
    #[test]
    fn find_newest_save_of_kind_0x006cde50_first_folder_by_name_keeps_a_tie() {
        let saves = [
            slot_save(0, "slot_b", 4),
            slot_save(0, "Slot_C", 4),
            slot_save(0, "SLOT_a", 4),
        ];
        let mut newest = None;
        find_newest_save_of_kind(&mut newest, 0, &saves, test_folder);
        assert_eq!(newest.map(|e| e.load.as_str()), Some("Hero/SLOT_a"));
    }

    /// 0x006CDECE, 0x006CDF2C: only the saves of the kind asked for are looked at.
    #[test]
    fn find_newest_save_of_kind_0x006cde50_looks_at_its_kind_alone() {
        let saves = [slot_save(1, "AutoSave_1", 9), slot_save(0, "Slot_1", 3)];
        let mut newest = None;
        find_newest_save_of_kind(&mut newest, 0, &saves, test_folder);
        assert_eq!(newest.map(|e| e.load.as_str()), Some("Hero/Slot_1"));
        let mut none = None;
        find_newest_save_of_kind(&mut none, 2, &saves, test_folder);
        assert!(none.is_none());
    }

    /// The `<prefix>*` pattern matches without regard to case (FindFirstFileW at 0x006CDF45), the slot number read past
    /// the prefix by `wcstol` (0x006CE0D8, 0x006CE0EC).
    #[test]
    fn find_newest_save_of_kind_0x006cde50_prefix_ignores_case_and_number_follows_it() {
        assert_eq!(original_folder("slot_4"), Some((10, 4)));
        assert_eq!(original_folder("AUTOSAVE_2"), Some((11, 2)));
        assert_eq!(original_folder("Slot_12"), Some((10, 12)));
        assert_eq!(original_folder("Slo"), None);
    }

    /// The newest is carried over the caller's four calls (0x006CF1B8 to 0x006CF230): a later kind's newer save
    /// replaces it, one only as new does not, so the earlier kind keeps a tie.
    #[test]
    fn find_newest_save_of_kind_0x006cde50_carries_the_newest_over_the_kinds() {
        let saves = [
            slot_save(3, "PostCampaign_1", 6),
            slot_save(1, "AutoSave_1", 6),
            slot_save(0, "Slot_1", 6),
        ];
        assert_eq!(newest_over_kinds(&saves).map(|e| e.kind), Some(0));
        let saves = [slot_save(2, "QuickSave_1", 8), slot_save(0, "Slot_1", 6)];
        assert_eq!(newest_over_kinds(&saves).map(|e| e.kind), Some(2));
    }

    /// 0x006CE09A, 0x006CE0A4: a slot folder whose front `*.das` is a folder or empty has no save listed (the listing's
    /// `slot_file` leaves it out); a save of no slot folder is never taken, however new.
    #[test]
    fn find_newest_save_of_kind_0x006cde50_takes_no_save_without_a_folder() {
        let saves = [
            SaveEntry {
                kind: 0,
                at: 50,
                load: "nofolder".into(),
                ..Default::default()
            },
            slot_save(0, "Slot_1", 2),
        ];
        assert_eq!(newest_over_kinds(&saves).map(|e| e.at), Some(2));
    }

    /// `GatherCharacterFolders` 0x006CF1B8 to 0x006CF230: the kinds are searched 0 to 3 with the newest carried, so of
    /// saves as new, the earlier kind's is the folder's; a newer one of any kind wins.
    #[test]
    fn gather_character_folders_0x006ceff0_searches_the_kinds_in_order() {
        let saves = [
            slot_save(2, "QuickSave_1", 7),
            slot_save(1, "AutoSave_1", 7),
            slot_save(3, "PostCampaign_1", 7),
        ];
        assert_eq!(newest_over_kinds(&saves).map(|e| e.kind), Some(1));
        let saves = [slot_save(0, "Slot_1", 7), slot_save(3, "PostCampaign_1", 8)];
        assert_eq!(newest_over_kinds(&saves).map(|e| e.kind), Some(3));
    }

    /// 0x006CF239: a folder none of whose kinds found a save (the slot still -1) adds no record.
    #[test]
    fn gather_character_folders_0x006ceff0_leaves_out_a_folder_without_a_save() {
        assert!(newest_over_kinds(&[]).is_none());
        let only_dated_zero = [slot_save(0, "Slot_1", 0), slot_save(1, "AutoSave_1", 0)];
        assert!(newest_over_kinds(&only_dated_zero).is_none());
    }

    /// 0x006CF10F to 0x006CF11F: each folder starts from no save and time 0, so a folder's newest is its own whatever
    /// another folder's was.
    #[test]
    fn gather_character_folders_0x006ceff0_starts_each_folder_afresh() {
        let first = [slot_save(0, "Slot_1", 9)];
        let second = [slot_save(0, "Slot_1", 3)];
        assert_eq!(newest_over_kinds(&first).map(|e| e.at), Some(9));
        assert_eq!(newest_over_kinds(&second).map(|e| e.at), Some(3));
    }

    /// 0x006CF08C (`FindFiles` sorting): the folders are taken by name without regard to case, and each record keyed by
    /// the folder's name, which `AddHero` (0x006CEA00) then places by its newest save's time, a tie after the one listed.
    #[test]
    fn gather_character_folders_0x006ceff0_takes_the_folders_by_name() {
        let mut names: Vec<String> = ["morrigan", "Alistair", "Zevran", "bodahn"].map(String::from).into();
        hero_folders(&mut names);
        assert_eq!(names, ["Alistair", "bodahn", "morrigan", "Zevran"]);
        let mut heroes = Vec::new();
        for (name, at) in names.iter().zip([5, 5, 8, 1]) {
            let hero = crate::gui::views::HeroEntry {
                folder: name.clone(),
                ..Default::default()
            };
            add_hero(&mut heroes, at, hero);
        }
        let folders: Vec<&str> = heroes.iter().map(|(_, h)| h.folder.as_str()).collect();
        assert_eq!(folders, ["morrigan", "Alistair", "bodahn", "Zevran"]);
    }

    #[test]
    fn the_lists_run_newest_first_and_the_heroes_by_name() {
        let at = |at| SaveEntry {
            at,
            ..Default::default()
        };
        let mut saves = [at(1), at(3), at(2)];
        newest_first(&mut saves);
        assert_eq!(saves.map(|e| e.at), [3, 2, 1]);
        let mut names: Vec<String> = ["lyna", "Leliana", "Lyna"].map(String::from).into();
        hero_folders(&mut names);
        assert_eq!(names, ["Leliana", "lyna"]);
    }

    fn split<'a>(list: &'a str, separators: &'a [char]) -> Vec<&'a str> {
        pieces(list, separators).collect()
    }

    /// `ECString::Split` 0x004C4C20 searches with find_first_of (0x004C1090, the loop at 0x004C0600): the delimiter
    /// string is a set, any of its units cutting, and a character not in it does not cut.
    #[test]
    fn split_cuts_at_any_of_the_delimiters() {
        assert_eq!(split("a,b;c", &[',', ';']), ["a", "b", "c"]);
        assert_eq!(split("a,b;c", &[';', ',']), ["a", "b", "c"]);
        assert_eq!(split("a;b", &[',']), ["a;b"]);
    }

    /// `ECString::Split` 0x004C4C20: the pieces between the delimiters, in order, the delimiters in none.
    #[test]
    fn split_gives_the_pieces_between_the_delimiters_in_order() {
        assert_eq!(split("c,ab,d", &[',']), ["c", "ab", "d"]);
    }

    /// 0x004C05B9: with no delimiter at all the search finds nothing, so a string that is not empty stays whole.
    #[test]
    fn split_with_no_delimiters_keeps_the_string_whole() {
        assert_eq!(split("a,b", &[]), ["a,b"]);
        assert!(split("", &[]).is_empty());
    }

    /// 0x004C4C61: a piece is pushed only when start < the delimiter's index, so no empty piece is kept.
    #[test]
    fn split_keeps_no_empty_piece() {
        assert_eq!(split(",a,,b,", &[',']), ["a", "b"]);
        assert_eq!(split(",a;,b;", &[',', ';']), ["a", "b"]);
    }

    /// 0x004C4CAF: the rest after the last delimiter is the last piece when not empty, and a string with no delimiter
    /// in it is one whole piece.
    #[test]
    fn split_keeps_the_rest_after_the_last_delimiter() {
        assert_eq!(split("a,bc", &[',']), ["a", "bc"]);
        assert_eq!(split("abc", &[',']), ["abc"]);
    }

    /// An empty string, or one of delimiters only, gives nothing.
    #[test]
    fn split_of_nothing_gives_nothing() {
        assert!(split("", &[',']).is_empty());
        assert!(split(",,,", &[',']).is_empty());
        assert!(split(",;,", &[',', ';']).is_empty());
    }

    /// 0x004C0600 compares the units as they are and substr (0x004C3250) copies them as they are: nothing is trimmed and
    /// no case is folded.
    #[test]
    fn split_matches_exactly_and_trims_nothing() {
        assert_eq!(split(" a ; b ", &[';']), [" a ", " b "]);
        assert_eq!(split("AxBXc", &['x']), ["A", "BXc"]);
    }

    /// `RefreshHeroes` 0x006CFB60 on Split's pieces, the table's at ',' and the save's at ';': an empty piece from a
    /// doubled, leading or trailing separator is no override, so it cannot leave the hero out; an override not allowed
    /// still does, and ';' does not cut the table's list nor ',' the save's.
    #[test]
    fn an_empty_override_between_separators_leaves_no_hero_out() {
        let table = [("m".to_string(), "SP,,X,".to_string())];
        assert!(!import_leaves_out("single player;", ";SP;;X;", Some("m"), Some(&table)));
        assert!(import_leaves_out("single player;", ";SP;;Y;", Some("m"), Some(&table)));
        assert!(import_leaves_out("single player;", "SP,X;", Some("m"), Some(&table)));
        let table = [("m".to_string(), "SP;X".to_string())];
        assert!(import_leaves_out("single player;", "SP;", Some("m"), Some(&table)));
        assert!(!import_leaves_out("single player;", "", Some("m"), Some(&table)));
    }

    /// `HandleMessage_RefreshHeroesForImportMessage` 0x006D08A0 runs `RefreshHeroes(1)` (0x006D08A6): the list for the import
    /// leaves out a hero whose newest save's modules hold the module played, which the plain list (`RefreshHeroes(0)`,
    /// no module) keeps.
    #[test]
    fn refresh_for_import_lists_the_heroes_the_module_played_allows() {
        assert!(import_leaves_out("single player;", "SP;", Some("single player"), None));
        assert!(!import_leaves_out("single player;", "SP;", None, None));
        assert!(!import_leaves_out(
            "dao_prc_ep_1;",
            "ep1_;",
            Some("single player"),
            None
        ));
    }

    /// 0x006D08B9/0x006D08C6: a list left with no hero sets the creation screen's ImportEnabled to 0 (0x006D08F2).
    #[test]
    fn refresh_for_import_turns_import_off_for_an_empty_list() {
        assert!(!import_enabled_after_refresh(true, 0));
        assert!(!import_enabled_after_refresh(false, 0));
    }

    /// 0x006D08C6 jumps past the call when the list has a hero, and the only value ever passed is 0: a list with heroes
    /// leaves ImportEnabled as it was, on or off.
    #[test]
    fn refresh_for_import_never_turns_import_on() {
        assert!(import_enabled_after_refresh(true, 1));
        assert!(import_enabled_after_refresh(true, 3));
        assert!(!import_enabled_after_refresh(false, 1));
        assert!(!import_enabled_after_refresh(false, 3));
    }

    fn rows(rows: &[(&str, &str)]) -> Vec<(String, String)> {
        rows.iter().map(|(m, o)| ((*m).into(), (*o).into())).collect()
    }

    /// `RefreshHeroes` (0x006CFB60, the module-list test after 0x006D0075): a hero whose newest save's module list holds the
    /// module being played is left out of the import, and one whose list does not stays. With no ModuleOverrides table (the
    /// install without add-ins: `GdaStore::FindTableByName` 0x004E0590 answers none) this test alone decides.
    #[test]
    fn refresh_heroes_0x006cfb60_leaves_out_a_hero_whose_modules_hold_the_current_one() {
        assert!(import_leaves_out("single player;", "SP;", Some("single player"), None));
        assert!(!import_leaves_out(
            "dao_prc_ep_1;",
            "ep1_;",
            Some("single player"),
            None
        ));
    }

    /// `RefreshHeroes` (0x006CFB60, 0x006D0075's guard): with no module loaded the list is not narrowed by the module test, and a
    /// save with no module list at all (`HasField(0x41A9)` false, 0x006CFD27) is always kept.
    #[test]
    fn refresh_heroes_0x006cfb60_keeps_a_hero_with_no_module_list_or_no_module_played() {
        assert!(!import_leaves_out("single player;", "SP;", None, None));
        assert!(!import_leaves_out("", "", Some("single player"), None));
    }

    /// `RefreshHeroes` (0x006CFB60 at 0x006D0040): a module that has a row in the ModuleOverrides table is judged by its
    /// overrides alone: the hero stays only where each of its save's overrides is one the row allows, whatever its module list
    /// says (a row's list is split at ',' and trimmed, the save's at ';', so spaces and empty pieces do not matter).
    #[test]
    fn refresh_heroes_0x006cfb60_judges_a_module_with_a_row_by_its_overrides() {
        let table = rows(&[("OTHER", "x_"), (" DAO_PRC_DRK ", "drk_, dao_")]);
        let current = Some("DAO_PRC_DRK");
        assert!(import_leaves_out("single player;", "SP;", current, Some(&table)));
        assert!(import_leaves_out("DAO_PRC_DRK;", "drk_;SP;", current, Some(&table)));
        assert!(!import_leaves_out(
            "single player;",
            "drk_;dao_;;",
            current,
            Some(&table)
        ));
        // A module with no row falls back to the module list (0x006D0075).
        assert!(import_leaves_out(
            "single player;",
            "SP;",
            Some("single player"),
            Some(&table)
        ));
    }

    /// `RefreshHeroes` (0x006CFB60, `std::wstring::find` at 0x006D00EB): the module's name anywhere in the module list leaves
    /// the hero out, even inside a longer module's name, since it is a substring search from 0 and not a list member test;
    /// the name differing in case is not found.
    #[test]
    fn refresh_heroes_0x006cfb60_finds_the_module_as_a_substring_with_case() {
        assert!(import_leaves_out("a;single player;b;", "", Some("single player"), None));
        assert!(import_leaves_out("single player2;", "", Some("single player"), None));
        assert!(import_leaves_out("xsingle player", "", Some("single player"), None));
        assert!(!import_leaves_out("Single Player;", "", Some("single player"), None));
        assert!(!import_leaves_out("single;player;", "", Some("single player"), None));
    }

    /// `RefreshHeroes` (0x006CFB60): the row's ModuleName, trimmed of space and tab (0x00ADEE0C), is compared with the
    /// module's name by `std::operator==` (0x006CFEA2), with case; a row differing in case is no row, so the module list
    /// decides. The allowed overrides are tested by `StringList::Contains` (0x004C5B30), with case too.
    #[test]
    fn refresh_heroes_0x006cfb60_matches_rows_and_overrides_with_case() {
        let table = rows(&[("\tM ", "SP")]);
        assert!(!import_leaves_out("q;", "SP;", Some("M"), Some(&table)));
        assert!(import_leaves_out("q;", "sp;", Some("M"), Some(&table)));
        // "m" has no row ("M" is not it): the module list decides, and holds "m".
        assert!(import_leaves_out("m;", "SP;", Some("m"), Some(&table)));
        assert!(!import_leaves_out("q;", "x;", Some("m"), Some(&table)));
    }

    /// `RefreshHeroes` (0x006CFB60, 0x006CFE60..0x006CFF20): every row of the module adds its pieces to the one allowed list
    /// (Split appends), so an override another row of the same module allows is allowed; a row of another module adds none.
    #[test]
    fn refresh_heroes_0x006cfb60_joins_the_allowed_overrides_of_every_row_of_the_module() {
        let table = rows(&[("m", "a"), ("n", "c"), ("m", " b ,d")]);
        assert!(!import_leaves_out("q;", "a; b;d ;", Some("m"), Some(&table)));
        assert!(import_leaves_out("q;", "a;c;", Some("m"), Some(&table)));
    }

    /// `RefreshHeroes` (0x006CFB60, 0x006D006F): a module with a row skips the module-list test, so a hero whose module list
    /// holds the module played stays where its overrides are all allowed.
    #[test]
    fn refresh_heroes_0x006cfb60_a_row_skips_the_module_list_test() {
        let table = rows(&[("m", "SP")]);
        assert!(!import_leaves_out("m;", "SP;", Some("m"), Some(&table)));
        assert!(import_leaves_out("m;", "SP;", Some("m"), None));
    }

    /// `HandleMessage_RefreshHeroesForImportMessage` (0x006D08A0): a list with no hero in it turns the creation screen's import
    /// off (its ImportEnabled, +0xC8, set to 0 through the vtable's +0x54); one with heroes leaves the screen as it was.
    #[test]
    fn refresh_heroes_for_import_0x006d08a0_turns_import_off_for_an_empty_list() {
        assert!(!import_enabled_after_refresh(true, 0));
        assert!(import_enabled_after_refresh(true, 2));
        assert!(!import_enabled_after_refresh(false, 2));
    }

    /// `SaveLoadProxy::SetMode` 0x006D1A50 (branches 0x006D1A7A, 0x006D1A86, 0x006D1AA4): the save and load modes list the saves
    /// again, mode 0 empties them, a mode that is neither does nothing; the story text is read for the load mode alone
    /// (`AddSaveFileInfo` 0x006CF8FF).
    #[test]
    fn set_mode_0x006d1a50_refreshes_for_save_and_load_clears_for_zero_and_ignores_the_rest() {
        use crate::gui::panels::saves::{ModeEffect, mode_effect, story_listed};
        assert_eq!(mode_effect(1), ModeEffect::Refresh);
        assert_eq!(mode_effect(2), ModeEffect::Refresh);
        assert_eq!(mode_effect(0), ModeEffect::Clear);
        assert_eq!(mode_effect(3), ModeEffect::Nothing);
        assert_eq!(mode_effect(-1), ModeEffect::Nothing);
        assert!(story_listed(2) && !story_listed(1) && !story_listed(0));
    }

    /// `GetModuleListWithCurrent` (0x0062A3B0): a list that already contains the name, even inside a longer name (`find` at
    /// 0x0062A427), is answered as it is and is left unchanged.
    #[test]
    fn get_module_list_with_current_0x0062a3b0_answers_a_list_holding_the_name_as_it_is() {
        let mut list = "single player;".to_owned();
        assert_eq!(
            get_module_list_with_current(&mut list, "single player"),
            "single player;"
        );
        assert_eq!(list, "single player;");
        let mut list = "abc_module".to_owned();
        assert_eq!(get_module_list_with_current(&mut list, "c_mod"), "abc_module");
        assert_eq!(list, "abc_module", "a list holding the name is not given a separator");
    }

    /// 0x0062A3B0: an empty list gives the name and a separator (0x00B055B0) and is left empty.
    #[test]
    fn get_module_list_with_current_0x0062a3b0_empty_list_gives_the_name_alone() {
        let mut list = String::new();
        assert_eq!(
            get_module_list_with_current(&mut list, "single player"),
            format!("single player{MODULE_LIST_SEPARATOR}")
        );
        assert_eq!(list, "");
    }

    /// 0x0062A3B0: a list that ends in the separator gets the name and a separator, and is left unchanged.
    #[test]
    fn get_module_list_with_current_0x0062a3b0_list_ending_in_separator_is_appended() {
        let mut list = format!("a{MODULE_LIST_SEPARATOR}");
        assert_eq!(
            get_module_list_with_current(&mut list, "b"),
            format!("a{MODULE_LIST_SEPARATOR}b{MODULE_LIST_SEPARATOR}")
        );
        assert_eq!(list, format!("a{MODULE_LIST_SEPARATOR}"));
    }

    /// 0x0062A3B0: a list that does not end in the separator gets one before the name, and that separator is written
    /// back into the stored list (0x0062A4B7).
    #[test]
    fn get_module_list_with_current_0x0062a3b0_stores_the_missing_separator_back() {
        let mut list = "a".to_owned();
        assert_eq!(
            get_module_list_with_current(&mut list, "b"),
            format!("a{MODULE_LIST_SEPARATOR}b{MODULE_LIST_SEPARATOR}")
        );
        assert_eq!(list, format!("a{MODULE_LIST_SEPARATOR}"));
    }

    /// 0x0062A3B0: an empty name is found at position 0 by `find`, so the list is answered as it is.
    #[test]
    fn get_module_list_with_current_0x0062a3b0_empty_name_is_found() {
        let mut list = "a".to_owned();
        assert_eq!(get_module_list_with_current(&mut list, ""), "a");
        assert_eq!(list, "a");
        let mut list = String::new();
        assert_eq!(get_module_list_with_current(&mut list, ""), "");
    }

    /// `GetModuleOverrideListWithCurrent` (0x0062A560): the single-player module, compared without regard to case (0x0062A645),
    /// is tagged "SP" (0x00B055B4) where no row overrides it; another module with no row has no tag.
    #[test]
    fn get_module_override_list_with_current_0x0062a560_single_player_is_tagged_sp() {
        assert_eq!(module_override_tag("Single Player", None), SINGLE_PLAYER_TAG);
        assert_eq!(
            module_override_tag(&SINGLE_PLAYER_MODULE.to_uppercase(), None),
            SINGLE_PLAYER_TAG
        );
        let table = rows(&[("other", "x")]);
        assert_eq!(
            module_override_tag(SINGLE_PLAYER_MODULE, Some(&table)),
            SINGLE_PLAYER_TAG
        );
        assert_eq!(module_override_tag("none", Some(&table)), "");
    }

    /// 0x0062A560: a row whose ModuleName, trimmed of spaces and tabs, equals the module's name without regard to case gives
    /// its tag; the last matching row wins, over "SP" too (0x0062A6A0..0x0062A710).
    #[test]
    fn get_module_override_list_with_current_0x0062a560_last_matching_row_gives_the_tag() {
        let table = rows(&[(" DAO_PRC_DRK\t", "drk"), ("dao_prc_drk", "drk2"), ("other", "x")]);
        assert_eq!(module_override_tag("dao_prc_drk", Some(&table)), "drk2");
        let table = rows(&[(" DAO_PRC_DRK\t", "drk")]);
        assert_eq!(
            module_override_tag("dao_prc_drk", Some(&table)),
            "drk",
            "the row's name is trimmed"
        );
        assert_eq!(
            module_override_tag(" dao_prc_drk", Some(&table)),
            "",
            "the module's name is not trimmed"
        );
        let table = rows(&[("Single Player", "ovr")]);
        assert_eq!(module_override_tag(SINGLE_PLAYER_MODULE, Some(&table)), "ovr");
    }

    /// 0x0062A560: with no ModuleOverrides table (0x0062A671), the single-player test alone gives the tag.
    #[test]
    fn get_module_override_list_with_current_0x0062a560_no_table_gives_only_sp() {
        assert_eq!(module_override_tag(SINGLE_PLAYER_MODULE, None), SINGLE_PLAYER_TAG);
        assert_eq!(module_override_tag("dao_prc_drk", None), "");
    }

    /// 0x0062A560: a module with no tag answers the stored list as it is, and stores nothing back (0x0062A82E).
    #[test]
    fn get_module_override_list_with_current_0x0062a560_no_tag_answers_the_list() {
        let mut list = "ep1".to_owned();
        assert_eq!(get_module_override_list_with_current(&mut list, ""), "ep1");
        assert_eq!(list, "ep1");
        let mut list = String::new();
        assert_eq!(get_module_override_list_with_current(&mut list, ""), "");
    }

    /// 0x0062A560: an empty list gives the tag and a separator alone, and stays empty.
    #[test]
    fn get_module_override_list_with_current_0x0062a560_empty_list_gives_the_tag() {
        let mut list = String::new();
        assert_eq!(
            get_module_override_list_with_current(&mut list, "SP"),
            format!("SP{MODULE_LIST_SEPARATOR}")
        );
        assert_eq!(list, "");
    }

    /// 0x0062A560: a list lacking a final separator gets one appended to itself (0x0062A7AE); one ending in it is left as is.
    #[test]
    fn get_module_override_list_with_current_0x0062a560_stores_the_missing_separator_back() {
        let mut list = "ep1".to_owned();
        assert_eq!(get_module_override_list_with_current(&mut list, "SP"), "ep1;SP;");
        assert_eq!(list, "ep1;");
        let mut list = "ep1;".to_owned();
        assert_eq!(get_module_override_list_with_current(&mut list, "SP"), "ep1;SP;");
        assert_eq!(list, "ep1;");
    }

    /// 0x0062A560: the tag is added on every call, a tag already in the list not looked for.
    #[test]
    fn get_module_override_list_with_current_0x0062a560_adds_the_tag_every_time() {
        let mut list = "SP;".to_owned();
        assert_eq!(get_module_override_list_with_current(&mut list, "SP"), "SP;SP;");
        assert_eq!(list, "SP;");
    }

    /// `SaveGame::SlotPrefix` (0x00642C70): a manual save's folders start `Slot_` (0x00B06824).
    #[test]
    fn slot_prefix_0x00642c70_manual_is_slot() {
        assert_eq!(slot_prefix(crate::save::ask::SaveKind::Manual.number()), "Slot_");
    }

    /// 0x00642C70: an autosave's folders start `AutoSave_`.
    #[test]
    fn slot_prefix_0x00642c70_autosave() {
        assert_eq!(slot_prefix(1), "AutoSave_");
    }

    /// 0x00642C70: a quicksave's folders start `QuickSave_`.
    #[test]
    fn slot_prefix_0x00642c70_quicksave() {
        assert_eq!(slot_prefix(crate::save::ask::SaveKind::Quick.number()), "QuickSave_");
    }

    /// 0x00642C70: a post-campaign save's folders start `PostCampaign_`.
    #[test]
    fn slot_prefix_0x00642c70_post_campaign() {
        assert_eq!(slot_prefix(3), "PostCampaign_");
    }

    /// 0x00642C70: a kind past 3, or negative (the unsigned test at 0x00642C75), has the empty prefix (0x00ADEF14).
    #[test]
    fn slot_prefix_0x00642c70_other_kinds_are_empty() {
        assert_eq!(slot_prefix(4), "");
        assert_eq!(slot_prefix(-1), "");
        assert_eq!(slot_prefix(i32::MAX), "");
    }

    /// 0x00642C70's callers: a slot's folder is the kind's prefix and its number (`SlotFolder` 0x00643DD0), and the
    /// original's folders are listed by kind through the same prefixes (0x006D0A50).
    #[test]
    fn slot_prefix_0x00642c70_names_the_callers_folders() {
        assert_eq!(slot_folder_of("slot_7").as_deref(), Some("Slot_7"));
        assert_eq!(slot_folder_of("autosave_Hero_2").as_deref(), Some("AutoSave_2"));
        assert_eq!(slot_folder_of("quicksave_Hero_1").as_deref(), Some("QuickSave_1"));
        assert_eq!(slot_folder_of("postcampaign_Hero_3").as_deref(), Some("PostCampaign_3"));
        assert_eq!(next_slot(["Slot_1".to_owned()]), "Slot_2");
        for kind in 0..4 {
            assert_eq!(
                original_folder(&format!("{}9", slot_prefix(kind))),
                Some((kind + 10, 9))
            );
        }
    }

    /// `SaveQuickbars` 0x0062B1E0 (0x0062B492, `GetModuleListWithCurrent` 0x0062A3B0): a creature's module list is its stored
    /// one with the module added after a separator, or as it is where it holds the module already.
    #[test]
    fn save_quickbars_0x0062b1e0_writes_the_module_list_with_the_current_module() {
        let s = MODULE_LIST_SEPARATOR;
        assert_eq!(save_quickbars_module_lists("a", "", "m", "").0, format!("a{s}m{s}"));
        assert_eq!(
            save_quickbars_module_lists(&format!("a{s}"), "", "m", "").0,
            format!("a{s}m{s}")
        );
        assert_eq!(save_quickbars_module_lists("", "", "m", "").0, format!("m{s}"));
        assert_eq!(
            save_quickbars_module_lists(&format!("m{s}a"), "", "m", "").0,
            format!("m{s}a")
        );
    }

    /// `SaveQuickbars` 0x0062B1E0 (0x0062B4DA, `GetModuleOverrideListWithCurrent` 0x0062A560): a creature's override list gains
    /// the module's tag and a separator on every write, a tag already there too; a module with no tag leaves it as it is.
    #[test]
    fn save_quickbars_0x0062b1e0_writes_the_override_list_with_the_tag_every_time() {
        let s = MODULE_LIST_SEPARATOR;
        let tag = SINGLE_PLAYER_TAG;
        let once = save_quickbars_module_lists("", "", SINGLE_PLAYER_MODULE, tag).1;
        assert_eq!(once, format!("{tag}{s}"));
        let twice = save_quickbars_module_lists("", &once, SINGLE_PLAYER_MODULE, tag).1;
        assert_eq!(twice, format!("{tag}{s}{tag}{s}"), "no test for a tag already there");
        assert_eq!(
            save_quickbars_module_lists("", "x", "m", tag).1,
            format!("x{s}{tag}{s}")
        );
        assert_eq!(save_quickbars_module_lists("", "x", "m", "").1, "x");
    }

    /// The separator `GetModuleListWithCurrent` (0x0062A4B7) and `GetModuleOverrideListWithCurrent` (0x0062A78F) store back
    /// into the creature's lists changes no later answer: the metadata's lists (0x00648225, 0x00648267), read from the
    /// stored lists, are the creature's, the tag added once.
    #[test]
    fn save_quickbars_0x0062b1e0_the_stored_separator_changes_no_later_list() {
        let s = MODULE_LIST_SEPARATOR;
        let (mut names, mut overrides) = ("a".to_owned(), "x".to_owned());
        let first = (
            get_module_list_with_current(&mut names, "m"),
            get_module_override_list_with_current(&mut overrides, "t"),
        );
        assert_eq!(
            (names.as_str(), overrides.as_str()),
            (format!("a{s}").as_str(), format!("x{s}").as_str())
        );
        assert_eq!(save_quickbars_module_lists(&names, &overrides, "m", "t"), first);
        assert_eq!(save_quickbars_module_lists("a", "x", "m", "t"), first);
        assert_eq!(first.1, format!("x{s}t{s}"));
    }

    /// The header followed by `rest` bytes of zero.
    fn headed(rest: usize) -> Vec<u8> {
        let mut data = SAVE_GFF_HEADER.to_vec();
        data.resize(SAVE_GFF_HEADER.len() + rest, 0);
        data
    }

    /// `Gff4::HasPcV40Header` (0x006454D0): more than 0x1C bytes headed `GFF V4.0PC  ` is taken; exactly 0x1C is not
    /// (`JBE` at 0x006454DD), nor a V4.1, an Xbox `X360` or a non-GFF header.
    #[test]
    fn has_pc_v40_header_0x006454d0_takes_a_pc_v4_0_file_longer_than_its_header() {
        let long = headed(GFF_HEADER_SIZE + 1 - SAVE_GFF_HEADER.len());
        assert_eq!(long.len(), GFF_HEADER_SIZE + 1);
        assert!(has_pc_v40_header(&long));
        assert!(!has_pc_v40_header(&long[..GFF_HEADER_SIZE]));
        assert!(!has_pc_v40_header(&[]));
        for (at, byte) in [(0, b'X'), (6, b'1'), (8, b'X'), (11, b'X')] {
            let mut bad = long.clone();
            bad[at] = byte;
            assert!(!has_pc_v40_header(&bad), "byte {at} changed");
        }
    }

    /// 0x006454D0: the file type and its version (bytes 12 to 19) are not looked at.
    #[test]
    fn has_pc_v40_header_0x006454d0_does_not_test_the_file_type() {
        let mut save = headed(20);
        save[12..20].copy_from_slice(b"SAVEV1.0");
        let mut other = headed(20);
        other[12..20].copy_from_slice(b"ABCDV9.9");
        assert!(has_pc_v40_header(&save));
        assert!(has_pc_v40_header(&other));
    }

    /// `SaveGame::Read` of a save that is taken: a file with the header, of a supported version.
    fn taken(path: &str, players: &str) -> SaveGameRead {
        save_game_read(&headed(GFF_HEADER_SIZE), || true, path, players).expect("a save taken")
    }

    /// 0x00645728 and 0x0064573B: a file without the header is refused and `IsSupportedVersion` is not asked; one with it
    /// is refused where the version is; either answers false, with nothing to mark or copy (0x00645A0B).
    #[test]
    fn save_game_read_0x00645650_refuses_a_bad_header_then_an_unsupported_version() {
        let (path, players) = (r"C:\Chars\Ana\Saves\Slot_1\x.das", r"C:\Chars\");
        let good = headed(GFF_HEADER_SIZE);
        let mut bad = good.clone();
        bad[8] = b'X';
        let mut asked = false;
        let supported = || {
            asked = true;
            true
        };
        assert_eq!(save_game_read(&bad, supported, path, players), None);
        assert!(!asked);
        assert_eq!(save_game_read(&[], || true, path, players), None);
        assert_eq!(save_game_read(&good, || false, path, players), None);
        assert!(save_game_read(&good, || true, path, players).is_some());
    }

    /// 0x00645799 and 0x006459A4: a save taken answers true, and so is the last played, whatever its path: in the
    /// characters' folder or out of it, a picture to copy or none, and before any copy is tried.
    #[test]
    fn save_game_read_0x00645650_a_save_taken_is_taken_whatever_its_path() {
        let good = headed(GFF_HEADER_SIZE);
        for path in [
            r"C:\Chars\Ana\Saves\Slot_1\x.das",
            r"D:\Other\x.das",
            r"C:\Chars\x.das",
            "",
        ] {
            assert!(save_game_read(&good, || true, path, r"C:\Chars\").is_some(), "{path}");
        }
    }

    /// `SaveGame::Read` (0x00645650 at 0x006457F8 to 0x00645877): the hero folder is what follows the characters' folder, up
    /// to the next `\`, the folder's case aside.
    #[test]
    fn save_game_read_0x00645650_takes_the_hero_folder_after_the_characters_folder() {
        let players = r"C:\Docs\Characters\";
        let read = taken(r"C:\Docs\Characters\Ana\Saves\Slot_4\Ana - Lothering.das", players);
        assert_eq!(read.hero, "Ana");
        let read = taken(r"c:\docs\CHARACTERS\Ana\Saves\Slot_4\x.das", players);
        assert_eq!(read.hero, "Ana");
    }

    /// 0x006457FF: a path out of the characters' folder, or shorter than it, leaves the hero folder empty and copies
    /// nothing (0x006459ED).
    #[test]
    fn save_game_read_0x00645650_outside_the_characters_folder_has_no_hero() {
        let players = r"C:\Docs\Characters\";
        let out = taken(r"D:\Elsewhere\Ana\Saves\Slot_1\x.das", players);
        assert_eq!(out.hero, "");
        assert_eq!(out.picture, None);
        assert_eq!(taken(r"C:\Docs\Char", players), SaveGameRead::default());
        assert_eq!(taken("", players), SaveGameRead::default());
    }

    /// 0x0064584E: a path in the characters' folder with no `\` after it (`find` answers -1, `JL` taken) leaves the hero
    /// folder empty and copies nothing, though the path's own last `\` is there.
    #[test]
    fn save_game_read_0x00645650_no_folder_after_the_characters_folder_has_no_hero() {
        let players = r"C:\Docs\Characters\";
        let read = taken(r"C:\Docs\Characters\x.das", players);
        assert_eq!(read.hero, "");
        assert_eq!(read.picture, None);
        assert_eq!(taken(players, players), SaveGameRead::default());
    }

    /// 0x00645891 to 0x0064599F: `<the save's folder>\<hero>.jpg` (0x00B06A84), the folder the path up to its last `\`, is
    /// copied to `<characters><hero>\<hero>.jpg` (0x00B06A64). The copy is over any file there (`PUSH 0x0` at 0x0064598D,
    /// the app's `std::fs::copy`) and its failure is not looked at (0x006459A4).
    #[test]
    fn save_game_read_0x00645650_copies_the_slots_picture_to_the_characters_folder() {
        let read = taken(
            r"C:\Docs\Characters\Ana\Saves\Slot_4\Ana - Lothering.das",
            r"C:\Docs\Characters\",
        );
        assert_eq!(
            read.picture,
            Some((
                r"C:\Docs\Characters\Ana\Saves\Slot_4\Ana.jpg".to_owned(),
                r"C:\Docs\Characters\Ana\Ana.jpg".to_owned(),
            ))
        );
    }

    /// 0x00645845: a `\` straight after the characters' folder is found at 0, which is not below 0: the hero folder is the
    /// empty string and the copy is still made.
    #[test]
    fn save_game_read_0x00645650_a_slash_at_once_is_an_empty_hero_with_a_copy() {
        let read = taken(r"C:\Chars\\Saves\x.das", r"C:\Chars\");
        assert_eq!(read.hero, "");
        assert_eq!(
            read.picture,
            Some((r"C:\Chars\\Saves\.jpg".to_owned(), r"C:\Chars\\.jpg".to_owned()))
        );
    }

    /// 0x006457F8: the prefix is the alias's text, its `\` and all, so a folder whose name only begins as the characters'
    /// (`C:\CharsOld\`) is not in it.
    #[test]
    fn save_game_read_0x00645650_tests_the_alias_as_a_text_prefix() {
        let read = taken(r"C:\Chars\Ana\Saves\Slot_1\x.das", r"C:\Chars\");
        assert_eq!(read.hero, "Ana");
        assert_eq!(taken(r"C:\CharsOld\Ana\Saves\x.das", r"C:\Chars\").hero, "");
    }
}
