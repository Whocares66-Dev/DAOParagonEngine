use crate::gui::panels::openers::strip_prefix_no_case;

/// The stem of an own save's file for a slot.
pub fn stem(slot: i32) -> String {
    format!("slot_{slot}")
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

/// The name of a character's post-campaign save among Paragon's own saves: `postcampaign_<character>_1`, the engine's
/// one slot `Characters\<char>\Saves\PostCampaign_1` (kind 3 of `SaveLoadProxy::HandleMessage_SaveGameMessage`
/// 0x006D1C60 saves at slot 1).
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

/// Helper matching `<prefix>..._<n>` stems into a parsed slot and kind.
fn stem_after_underscore<T: std::str::FromStr>(stem: &str, prefixes: &[(&str, i32)]) -> Option<(T, i32)> {
    prefixes.iter().find_map(|&(prefix, kind)| {
        let (_, n) = stem.strip_prefix(prefix)?.rsplit_once('_')?;
        Some((n.parse().ok()?, kind))
    })
}

/// The slot folder of an own save by its file stem (the stems saving.rs and the save screen name them by): `slot_<n>`
/// is `Slot_<n>`, `autosave_<character>_<n>` is `AutoSave_<n>` and `quicksave_<character>_<n>` is `QuickSave_<n>`,
/// `postcampaign_<character>_<n>` is `PostCampaign_<n>`, the engine's folders (`SaveGame::SlotFolder` 0x00643DD0:
/// `<characters>\<hero>\Saves\<prefix><n>`, the prefix by kind; DAOLib dev/SAVES.md).
pub fn slot_folder_of(file: &str) -> Option<String> {
    if let Some(n) = file.strip_prefix("slot_").and_then(|n| n.parse::<u32>().ok()) {
        return Some(format!("{}{n}", slot_prefix(0)));
    }
    let (n, kind) = stem_after_underscore::<u32>(file, &[("autosave_", 1), ("quicksave_", 2), ("postcampaign_", 3)])?;
    Some(format!("{}{n}", slot_prefix(kind)))
}

/// The end, past the last, of the manual slots `SaveLoadProxy::GatherSaves` (0x006D0A50) looks for a free one in (501,
/// stored at 0x006D0AB3 for kind 0): the search starts at 1 and stops before it (`CMP ESI, [ESP + 0x18]; JL` at
/// 0x006D0FC5), so slots 1 to 500.
pub const MANUAL_SLOT_END: u32 = 0x1F5;

/// Whether a directory name carries a legacy save-transaction staging suffix (`.new` or `.old`)
/// that must never be listed as a save slot or counted as an occupied slot.
pub fn is_staging_suffix(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".new") || lower.ends_with(".old")
}

/// The next free manual slot of a character's saves folder, `names` its folders' (`SaveLoadProxy::GatherSaves`
/// 0x006D0A50 for kind 0, into the proxy's +0x6C, which a new save's slot -1 takes, `HandleMessage_SaveGameMessage`
/// 0x006D1C60): `Slot_<n>` for the lowest n from 1 that no `Slot_<n>` folder has (the set's `count` at 0x006D0FB9),
/// short of [`MANUAL_SLOT_END`]; with every one taken, `Slot_0`, the 0 the caller sets before the call (0x006D120F),
/// which the handler takes as a slot (`CMP EBP, 0x1F4; JA` at 0x006D1D02 is unsigned). A folder's n is what follows the
/// prefix as `wcstol` base 0 reads it (`ForScript_StringToInt` at 0x006D0D53): `Slot_3 - Copy` holds 3, `Slot_010` 8,
/// and a name with no number 0, which is in the set from the start (0x006D0B13). The prefix is matched without regard
/// to case (matching [`original_folder`]), so `slot_1` reserves slot 1 on case-insensitive and case-sensitive volumes
/// alike, and staging suffixes (`.new`, `.old`) are ignored.
///
/// Left: the exe counts a folder only where the first `*.das` in it is a file that is not empty (0x006D0D1B,
/// 0x006D0D25). Every folder here counts: the engine leaves no slot folder without its `.das`, and the app's
/// `write_slot` writes only to a folder that is not there, so a slot whose folder is empty must stay taken.
pub fn next_slot(names: impl IntoIterator<Item = String>) -> String {
    let free = free_manual_slot(names.into_iter().filter_map(|name| {
        let (kind, number) = original_folder(&name)?;
        (kind == FOLDER_KINDS[0].1).then_some(number)
    }));
    format!("{}{free}", slot_prefix(0))
}

/// The free manual slot `SaveLoadProxy::GatherSaves` (0x006D0A50) answers for kind 0, `taken` the slots of the manual
/// saves it listed (each put in the set as its save is listed, 0x006D0D67): the lowest from 1 that none has (the set's
/// `count` at 0x006D0FB9), short of [`MANUAL_SLOT_END`]; with every one taken the 0 `RefreshSaves` sets before the call
/// (0x006D120F) is left, and kind 0 has no oldest save to fall back on (the kinds 1 to 3 alone do, 0x006D0FD9).
pub fn free_manual_slot(taken: impl IntoIterator<Item = i32>) -> i32 {
    let mut occupied = [false; MANUAL_SLOT_END as usize];
    for slot in taken {
        if let Some(entry) = occupied.get_mut(slot as usize) {
            *entry = true;
        }
    }
    (1..MANUAL_SLOT_END).find(|&n| !occupied[n as usize]).unwrap_or(0) as i32
}

/// `SaveGame::SlotPrefix` (0x00642C70): the start of a save kind's slot folder name, as `SaveGame::SlotFolder`
/// (0x00643DD0) and the proxy's listing (0x006D0A50) use it: a manual save (0) `Slot_`, an autosave (1) `AutoSave_`, a
/// quicksave (2) `QuickSave_`, a post-campaign save (3) `PostCampaign_`; any other kind none (the empty string
/// 0x00ADEF14).
pub const fn slot_prefix(kind: i32) -> &'static str {
    match kind {
        0 => "Slot_",
        1 => "AutoSave_",
        2 => "QuickSave_",
        3 => "PostCampaign_",
        _ => "",
    }
}

/// The original's folders the proxy lists, by their name's prefix (0x006D1160 -> 0x006D0A50 for kinds 0 to 3; the
/// prefixes [`slot_prefix`] gives each kind): a profile's have a kind of 10 more than the engine's.
pub const FOLDER_KINDS: [(&str, i32); 4] = [
    (slot_prefix(0), 10),
    (slot_prefix(1), 11),
    (slot_prefix(2), 12),
    (slot_prefix(3), 13),
];

/// A folder's kind (as [`FOLDER_KINDS`]) and number by its name, none for another folder. The number is what follows
/// the prefix as `wcstol` base 0 reads it (`SaveLoadProxy::GatherSaves` 0x006D0A50: the substring at 0x006D0D3F through
/// `ForScript_StringToInt` at 0x006D0D53, handed to `AddSaveFileInfo` at 0x006D0F2C), so every folder of a kind's
/// prefix is listed: `Slot_3 - Copy` as 3, one with no number as 0. The prefix is matched without regard to case, as
/// the `<prefix>*` pattern handed `FindFiles` (0x004C97C0, `FindFirstFileW`) matches on Windows
/// (`SaveLoadProxy::FindNewestSaveOfKind` 0x006CDE50, the pattern made at 0x006CDF2C), and the number read from past
/// the prefix's length (`substr` at 0x006CE0D8).
pub fn original_folder(name: &str) -> Option<(i32, i32)> {
    if is_staging_suffix(name) {
        return None;
    }
    FOLDER_KINDS.into_iter().find_map(|(prefix, kind)| {
        let rest = strip_prefix_no_case(name, prefix)?;
        Some((kind, crate::scripting::strings::wcstol(rest)))
    })
}
