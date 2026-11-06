//! The save and load screens' lists (issue #19, #20): a slot's file names, a save's name in the list, the original's folders' kinds and the
//! lists' order. Moved from the app's ui/saves.rs (#392), which reads the folders and the talk table.

use crate::views::SaveEntry;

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
/// here for the save's folder or file (inferred: what 0x006D0A50 passes was not followed).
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

/// The original's folders the proxy lists, by their name's prefix (0x006D1160 -> 0x006D0A50 for kinds 0 to 3; the prefixes
/// `SaveGame::SlotPrefix` 0x00642C70 gives each kind): a profile's have a kind of 10 more than the engine's.
pub const FOLDER_KINDS: [(&str, i32); 4] = [
    ("Slot_", 10),
    ("AutoSave_", 11),
    ("QuickSave_", 12),
    ("PostCampaign_", 13),
];

/// A folder's kind (as [`FOLDER_KINDS`]) and number by its name, none for another folder.
pub fn original_folder(name: &str) -> Option<(i32, i32)> {
    FOLDER_KINDS
        .into_iter()
        .find_map(|(prefix, kind)| Some((kind, name.strip_prefix(prefix)?.parse::<i32>().ok()?)))
}

/// The lists' order: the newest first.
pub fn newest_first(entries: &mut [SaveEntry]) {
    entries.sort_by_key(|e| std::cmp::Reverse(e.at));
}

/// The character folders' names in the order the hero list takes them: by name without regard to case, one for the names alike.
pub fn hero_folders(names: &mut Vec<String>) {
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn the_originals_folders_are_told_by_their_prefix() {
        assert_eq!(original_folder("Slot_4"), Some((10, 4)));
        assert_eq!(original_folder("QuickSave_1"), Some((12, 1)));
        assert_eq!(original_folder("Slot_x"), None);
        assert_eq!(original_folder("Other_1"), None);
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
}
