use super::files::{GFF_HEADER_SIZE, HERO_FOLDER_FALLBACK, SAVE_GFF_HEADER, SCREENSHOT_FILE};
use super::modules::{
    MODULE_LIST_SEPARATOR, SINGLE_PLAYER_MODULE, SINGLE_PLAYER_TAG, get_module_override_list_with_current, pieces,
};
use super::*;
use crate::gui::views::SaveEntry;
use std::path::{Path, PathBuf};

/// `SaveLoadProxy::ScreenshotPath` 0x006CB7FF to 0x006CB833: the slot's folder, `\`, then `screen.dds`.
#[test]
fn screenshot_path_0x006cb7a0_is_screen_dds_in_the_slot_folder() {
    let folder = Path::new("chars").join("Hero").join("Saves").join("Slot_3");
    let path = screenshot_path(&folder, false, |_| false);
    assert_eq!(path, folder.join(SCREENSHOT_FILE));
    assert_eq!(path.file_name().and_then(|f| f.to_str()), Some("screen.dds"));
    assert_eq!(path.parent(), Some(folder.as_path()));
}

/// 0x006CB86A: with no check (the Worker's 0, 0x006C6B29) the disk is not looked at, the path given even with no
/// file. 0x006CB885 to 0x006CB89E: checked, a picture that does not open gives the empty path (0x00ADEF14), one
/// that opens keeps its path.
#[test]
fn screenshot_path_0x006cb7a0_opens_the_file_only_where_checked() {
    let slot = Path::new("Slot_1");
    let file = slot.join(SCREENSHOT_FILE);
    // (must_open, whether the file opens, whether it was asked to, the path given)
    let cases = [
        (false, false, false, file.clone()),
        (true, false, true, PathBuf::new()),
        (true, true, true, file.clone()),
    ];
    for (must_open, opens, asked, expected) in cases {
        let mut opened = None;
        let path = screenshot_path(slot, must_open, |p| {
            opened = Some(p.to_path_buf());
            opens
        });
        assert_eq!(path, expected, "must_open {must_open}, opens {opens}");
        assert_eq!(
            opened,
            asked.then(|| file.clone()),
            "must_open {must_open}, opens {opens}"
        );
    }
}

/// 0x006CB885: checked, only the open is tested, so an empty `screen.dds` that opens keeps its path; `GatherSaves`
/// 0x006D0EC5 (check 1): a slot folder with `screen.dds` lists its path, one without lists none.
#[test]
fn screenshot_path_0x006cb7a0_as_the_save_list_checks_it() {
    let root = std::env::temp_dir().join(format!("paragon_screenshot_path_{}", std::process::id()));
    let (empty, with, without) = (root.join("Slot_1"), root.join("Slot_2"), root.join("Slot_3"));
    for folder in [&empty, &with, &without] {
        std::fs::create_dir_all(folder).unwrap();
    }
    std::fs::write(empty.join(SCREENSHOT_FILE), b"").unwrap();
    std::fs::write(with.join(SCREENSHOT_FILE), b"DDS ").unwrap();
    let opens = |p: &Path| std::fs::File::open(p).is_ok();
    let [listed_empty, listed, missing] = [&empty, &with, &without].map(|f| screenshot_path(f, true, opens));
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(listed_empty, empty.join(SCREENSHOT_FILE));
    assert_eq!(listed, with.join(SCREENSHOT_FILE));
    assert_eq!(missing, PathBuf::new());
}

/// `SaveGame::Write` (0x00646280): the save's file is `<slot folder>\<name cleaned>.das` (`\` 0x00ADE368, `.das`
/// 0x00B06AD0), the name through RemoveInvalidCharacters(false, false, false) at 0x00646377; 0x0064637C to
/// 0x00646392: a name of which nothing is left once cleaned is the file `savegame` (0x00B06ADC), as is no name at
/// all (an autosave's, a quicksave's); 0x00646466 to 0x0064647A: the metadata is the save file's whole path with
/// `.met` (0x00B06AC4) after it.
#[test]
fn save_game_write_names_the_das_by_the_cleaned_name_and_the_met_beside_it() {
    let wrote = save_game_write(r"C:\Chars\", "Ana", r"C:\Chars\Ana\Saves\Slot_3", "Before: the tower!");
    assert_eq!(wrote.das, r"C:\Chars\Ana\Saves\Slot_3\Beforethetower.das");
    assert_eq!(wrote.met, r"C:\Chars\Ana\Saves\Slot_3\Beforethetower.das.met");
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

/// 0x00646549 to 0x006465F0: the hero's picture is copied from `<players><hero>\<hero>.jpg` (0x00B06A64, `players`
/// the PLAYERS alias with its `\`) to `<slot folder>\<hero>.jpg` (0x00B06A84), the hero folder in all three places
/// and the save's name in none.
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

/// `SaveGame::Read` (0x00645650) copies the picture back the other way: what Write puts in the slot is what Read
/// takes from it, and Read's destination is Write's source.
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
    assert_eq!(read.picture, Some((wrote.picture.1.clone(), wrote.picture.0)));
}

fn hero(folder: &str) -> crate::gui::views::HeroEntry {
    crate::gui::views::HeroEntry {
        folder: folder.into(),
        ..Default::default()
    }
}

/// `AddHero` (0x006CEA00) puts a hero before the first one strictly older (0x006CEF5F, 0x006CEF6A → InsertAt
/// 0x006CEF86), so a list built in any order is newest first; a hero older than every listed one finds none older
/// and is appended (0x006CEF73 to 0x006CEFCC), the first going into the empty list; the test is strictly newer
/// (`JG`/`JA`, an equal time falls through to the next record at 0x006CEF6C), so a hero as new as one listed goes
/// after it and equal heroes keep the order the folders were added in.
#[test]
fn add_hero_0x006cea00_goes_before_the_first_older_hero() {
    let cases: [(&str, &[(u64, &str)], &[&str]); 4] = [
        (
            "any order",
            &[(20, "B"), (10, "C"), (30, "A"), (15, "D")],
            &["A", "B", "D", "C"],
        ),
        ("the oldest appended", &[(5, "A")], &["A"]),
        ("older than all", &[(5, "A"), (1, "B"), (0, "C")], &["A", "B", "C"]),
        (
            "equal times",
            &[(10, "A"), (10, "B"), (5, "D"), (10, "C")],
            &["A", "B", "C", "D"],
        ),
    ];
    for (name, added, expected) in cases {
        let mut heroes = Vec::new();
        for (at, folder) in added {
            add_hero(&mut heroes, *at, hero(folder));
        }
        let folders: Vec<&str> = heroes.iter().map(|(_, h)| h.folder.as_str()).collect();
        assert_eq!(folders, expected, "{name}");
    }
}

/// The record keeps the folder it is given and its time (HeroInfo's constructor at 0x006CEA6B).
#[test]
fn add_hero_0x006cea00_keeps_the_folder_and_time() {
    let mut heroes = Vec::new();
    add_hero(&mut heroes, 7, hero("Surana"));
    assert_eq!(heroes[0].0, 7);
    assert_eq!(heroes[0].1.folder, "Surana");
}

/// `SaveGame::MakeNewHeroFolderName` (0x00645B1A) and `SaveGame::Write` (0x0064637C) test the cleaned name's
/// length: an empty one is replaced by `Hero` (0x00B04D58) or `savegame` (0x00B06ADC); anything left is used as it
/// is.
#[test]
fn empty_cleaned_names_take_the_callers_fallbacks() {
    assert_eq!(hero_folder("!! ?"), HERO_FOLDER_FALLBACK);
    assert_eq!(hero_folder(""), HERO_FOLDER_FALLBACK);
    assert_eq!(save_file_stem(".."), SAVE_FILE_FALLBACK);
    assert_eq!(save_file_stem(""), SAVE_FILE_FALLBACK);
    assert_eq!(hero_folder("Ana Maria"), "AnaMaria");
    assert_eq!(save_file_stem("Lyna's save #3!"), "Lynassave3");
}

/// A character's autosaves fill slots 1 to 4, then the oldest is taken (players.md "The slot and the gates");
/// `GatherSaves` 0x006D0A50 for the autosave kind (limit 5, 0x006D0ABD): the first free of 1 to 4, else the oldest
/// autosave's slot (the last of its kind in the newest-first list, 0x006D101E..0x006D10AB), whichever slot that is.
#[test]
fn autosaves_fill_four_slots_then_take_the_oldest() {
    // Each case: the saved slots with their times (a larger time is newer), and the slot taken.
    let cases: [(&[(u32, u64)], u32); 8] = [
        (&[], 1),
        (&[(1, 5), (3, 7)], 2),
        (&[(1, 2), (2, 3)], 3),
        (&[(1, 5), (2, 6), (3, 7)], 4),
        (&[(1, 1), (2, 2), (3, 3), (4, 4)], 1),
        (&[(1, 4), (2, 1), (3, 2), (4, 3)], 2),
        (&[(1, 9), (2, 6), (3, 2), (4, 8)], 3),
        (&[(1, 9), (2, 6), (3, 8), (4, 1)], 4),
    ];
    for (saved, slot) in cases {
        let time = |n: u32| saved.iter().find(|(s, _)| *s == n).map(|(_, t)| *t);
        assert_eq!(autosave_slot_of(time), slot, "{saved:?}");
    }
}

/// The names the save kinds are saved under before [`slot_folder_of`] maps them to slot folders.
#[test]
fn own_saves_slot_and_kind_by_file() {
    assert_eq!(stem(4), "slot_4");
    assert_eq!(autosave_name("Hero", 3), "autosave_Hero_3");
    assert_eq!(quicksave_name("Hero"), "quicksave_Hero_1");
    assert_eq!(post_campaign_name("Hero"), "postcampaign_Hero_1");
}

/// `SaveGame::SlotFolder` 0x00643DD0: a slot's folder is its kind's prefix ([`slot_prefix`]) and the slot's number
/// in decimal (`%ls%d`, 0x00B0684C), for each kind; the hero's part of the stem is not in the folder's name, only
/// the kind and the number are (an autosave's character with underscores in it is passed over to the last `_`); it
/// is called with a slot's number and kind alone, so a stem naming neither has no folder; `GatherSaves` 0x006D0A50
/// for the quicksave and post-campaign kinds (limit 2, 0x006D0AC7): the one slot is 1, whose folder the names give.
#[test]
fn slot_folder_0x00643dd0_names_each_kinds_folder() {
    let (quick, post) = (quicksave_name("Hero"), post_campaign_name("Hero"));
    let cases = [
        ("slot_7", Some("Slot_7")),
        ("autosave_A_B_2", Some("AutoSave_2")),
        ("quicksave_Hero_1", Some("QuickSave_1")),
        ("postcampaign_Hero_12", Some("PostCampaign_12")),
        ("slot_007", Some("Slot_7")),
        ("autosave_Ana_Maria_3", Some("AutoSave_3")),
        ("quicksave__5", Some("QuickSave_5")),
        (quick.as_str(), Some("QuickSave_1")),
        (post.as_str(), Some("PostCampaign_1")),
        ("other", None),
        ("slot_x", None),
        ("autosave_Hero", None),
    ];
    for (file, folder) in cases {
        assert_eq!(slot_folder_of(file).as_deref(), folder, "{file}");
    }
}

fn slots(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

/// `SaveLoadProxy::GatherSaves` 0x006D0A50, a new manual save's slot: the set's `count` from 1
/// (0x006D0FB0..0x006D0FD7), so the lowest slot no `Slot_<n>` folder has, a gap below a higher one first, not the
/// one after the highest; only the kind's folders are searched (the mask is `SlotPrefix(0)` and `*`, 0x006D0BCC),
/// another kind's folder or another name taking no slot; slot 0 is in the set from the start (0x006D0B13) and the
/// search starts at 1, so a character with no manual save takes slot 1, and a `Slot_0` folder changes nothing; a
/// folder's number is what follows the prefix as `wcstol` base 0 reads it (the substring at 0x006D0D3F,
/// `ForScript_StringToInt` at 0x006D0D53): text after the digits is ignored, a leading 0 is octal and 0x hex, no
/// number is the 0 already in the set, and a negative one is no slot the search asks for.
#[test]
fn gather_saves_0x006d0a50_a_manual_save_takes_the_lowest_free_slot() {
    let to_7_and_octal_10: Vec<String> = (1..8)
        .map(|n| format!("Slot_{n}"))
        .chain(["Slot_010".to_owned()])
        .collect();
    let cases = [
        (slots(&["Slot_1", "Slot_3", "Slot_10"]), "Slot_2"),
        (slots(&["Slot_2", "Slot_10"]), "Slot_1"),
        (slots(&["Slot_3", "Slot_1", "Slot_2"]), "Slot_4"),
        (
            slots(&["AutoSave_1", "QuickSave_1", "PostCampaign_1", "Other_1", "Slot_x"]),
            "Slot_1",
        ),
        (slots(&[]), "Slot_1"),
        (slots(&["Slot_0"]), "Slot_1"),
        (slots(&["Slot_1 - Copy", "Slot_2_old"]), "Slot_3"),
        (slots(&["Slot_1", "Slot_2", "Slot_010"]), "Slot_3"),
        (to_7_and_octal_10, "Slot_9"),
        (slots(&["Slot_0x1", "Slot_0x2"]), "Slot_3"),
        (slots(&["Slot_-1", "Slot_copy"]), "Slot_1"),
        // Case-insensitive matching prevents overwriting `slot_1` with `Slot_1` on case-insensitive volumes.
        (slots(&["slot_1"]), "Slot_2"),
        (slots(&["SLOT_1", "sLoT_2"]), "Slot_3"),
        // Legacy staging suffixes `.new` / `.old` are ignored by slot allocation.
        (slots(&["Slot_1.old", "Slot_1.new"]), "Slot_1"),
    ];
    for (names, expected) in cases {
        assert_eq!(next_slot(names.clone()), expected, "{names:?}");
    }
}

/// Paragon lifts vanilla's 500-slot manual save cap: slots 501+ are allocated continuously and still skip occupied
/// high-numbered folders.
#[test]
fn next_slot_allocates_past_vanilla_500_cap() {
    let mut occupied: Vec<String> = (1..=500).map(|n| format!("Slot_{n}")).collect();
    assert_eq!(next_slot(occupied.clone()), "Slot_501");
    occupied.push("Slot_501".into());
    occupied.push("Slot_503".into());
    assert_eq!(next_slot(occupied), "Slot_502");
}

/// `SaveGame::CreateCharacterFolder` 0x00645FC0: an unnamed folder takes the unused name `MakeNewHeroFolderName`
/// gives (0x00645FFC), a named one keeps its own (0x00645FF5), `<players><folder>` is what is made (0x0064608F) and
/// the answer is the making's (0x006460AC, 0x006460B5).
#[test]
fn create_character_folder_0x00645fc0_names_once_and_answers_the_making() {
    let players = Path::new("players");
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

/// `SaveGame::CreateSlotFolder` 0x006460E0: a hero folder with no name (+0x2C is 0, 0x00646111) takes the unused
/// name `MakeNewHeroFolderName` gives (0x0064611C, assigned at 0x0064612D), and the slot folder is made under it.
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

/// 0x006460E0: a hero folder with a name keeps it (`JNZ` at 0x00646115 skips `MakeNewHeroFolderName`); the answer
/// is the making's, true where the slot folder was made (0x00646190) and false where not (0x00646187).
#[test]
fn create_slot_folder_0x006460e0_keeps_a_named_hero_folder_and_answers_the_making() {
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
    assert!(create_slot_folder(&mut folder, String::new, |_| true));
    assert!(!create_slot_folder(&mut folder, String::new, |_| false));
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

/// `SaveGame::MakeNewHeroFolderName` 0x00645A60: a name is free where its folder is not taken; else 1, 2, ...
/// follow the cleaned name, and a name nothing is left of is `Hero`.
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

/// `SaveLoadProxy::AddSaveFileInfo` (0x006CF550): each kind's word, by its strref (0x618DB, 0x52173, 0x6074A); a
/// manual save and any other kind none.
#[test]
fn add_save_file_info_0x006cf550_each_kind_has_its_word() {
    assert_eq!(kind_word(0), None);
    assert_eq!(kind_word(1), Some(0x618DB));
    assert_eq!(kind_word(2), Some(0x52173));
    assert_eq!(kind_word(3), Some(0x6074A));
    assert_eq!(kind_word(4), None);
}

/// 0x006CF550: ` (<number>) - ` (0x00B10F74) follows the word only where its text is not empty (0x006CF85D); the
/// save's own name first, else the area's, else the file name passed in (0x006CF7CD..0x006CF84D); with no metadata
/// the file name after the same word and number (0x006CF9F0), Paragon's empty metadata giving it; `GatherSaves`
/// 0x006D0A50: the `.das` entry the search found is `AddSaveFileInfo`'s string (ESI pushed at 0x006D0F1F), so a
/// save with neither a name nor an area lists by its file's name, after the kind's word and the folder's number.
#[test]
fn add_save_file_info_0x006cf550_lists_the_word_number_then_name_area_or_file() {
    // (word, slot, save name, area, file name, the list's name)
    let cases = [
        ("Auto-save", 2, "", "Redcliffe", "x", "Auto-save (2) - Redcliffe"),
        ("", 2, "", "", "slot_2", "slot_2"),
        ("Quick Save", 1, "Camp", "", "x.das", "Quick Save (1) - Camp"),
        (
            "Post-Campaign Save",
            12,
            "",
            "Denerim",
            "x.das",
            "Post-Campaign Save (12) - Denerim",
        ),
        ("", 7, "Camp", "", "x.das", "Camp"),
        ("", 3, "Before the tower", "The Fade", "a.das", "Before the tower"),
        ("", 3, "", "The Fade", "a.das", "The Fade"),
        ("", 3, "", "", "a.das", "a.das"),
        ("Auto-save", 3, "", "", "a.das", "Auto-save (3) - a.das"),
        ("", 1, "", "", "savegame.das", "savegame.das"),
        ("Auto-save", 1, "", "", "savegame.das", "Auto-save (1) - savegame.das"),
        ("Auto-save", 2, "", "", "save.das", "Auto-save (2) - save.das"),
    ];
    for (word, slot, name, area, file, expected) in cases {
        assert_eq!(
            list_name(word, slot, name, area, file),
            expected,
            "{word:?} {slot} {name:?} {area:?}"
        );
    }
}

/// 0x006CF550: an entry goes before the first one strictly older, so the list runs newest first; an entry as old as
/// one listed goes after it (the strict tests at 0x006CFAA0 and 0x006CFAAE), so equal times keep the order they
/// were gathered in.
#[test]
fn add_save_file_info_0x006cf550_lists_newest_first_and_equal_times_in_order() {
    let at = |at, slot| SaveEntry {
        at,
        slot,
        ..Default::default()
    };
    let mut saves = [at(5, 0), at(9, 0), at(1, 0), at(7, 0)];
    newest_first(&mut saves);
    assert_eq!(saves.map(|e| e.at), [9, 7, 5, 1]);
    let mut saves = [at(4, 1), at(4, 2), at(6, 3), at(4, 4)];
    newest_first(&mut saves);
    assert_eq!(saves.map(|e| e.slot), [3, 1, 2, 4]);
}

/// `SaveLoadProxy::GatherSaves` 0x006D0A50: a folder of a kind's prefix is listed under that kind with the number
/// `wcstol` base 0 reads after the prefix (0x006D0D53, to `AddSaveFileInfo` at 0x006D0F2C); another name is not;
/// the `<prefix>*` pattern matches without regard to case (FindFirstFileW at 0x006CDF45), the slot number read past
/// the prefix by `wcstol` (0x006CE0D8, 0x006CE0EC); each kind's prefix ([`slot_prefix`]) lists as the kind 10 more.
#[test]
fn gather_saves_0x006d0a50_lists_a_kinds_folders_by_prefix_and_number() {
    let cases = [
        ("Slot_4", Some((10, 4))),
        ("AutoSave_2", Some((11, 2))),
        ("QuickSave_1", Some((12, 1))),
        ("PostCampaign_1", Some((13, 1))),
        ("Slot_3 - Copy", Some((10, 3))),
        ("Slot_x", Some((10, 0))),
        ("slot_4", Some((10, 4))),
        ("AUTOSAVE_2", Some((11, 2))),
        ("Slot_12", Some((10, 12))),
        ("Other_1", None),
        ("Slo", None),
        ("Slot_1.old", None),
        ("Slot_1.new", None),
        ("AutoSave_2.OLD", None),
        ("QuickSave_1.New", None),
    ];
    for (name, expected) in cases {
        assert_eq!(original_folder(name), expected, "{name}");
    }
    for kind in 0..4 {
        assert_eq!(
            original_folder(&format!("{}9", slot_prefix(kind))),
            Some((kind + 10, 9))
        );
    }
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

/// `SaveLoadProxy::FindNewestSaveOfKind` 0x006CDE50 over one kind. 0x006CE0AE to 0x006CE0C1: a save strictly later
/// than the newest so far becomes it; from none, the time to beat is 0 (0x006CF117), so a save dated 0 is never the
/// newest. 0x006CE0C1 (`JBE`): a save as old as the newest leaves it, and the kind's folders are taken in
/// `FindFiles`' order, by name without regard to case (0x006CDF31), so the first of them by name keeps a tie.
/// 0x006CDECE, 0x006CDF2C: only the saves of the kind asked for are looked at.
#[test]
fn find_newest_save_of_kind_0x006cde50_takes_the_newest_of_its_kind() {
    let mixed = || vec![slot_save(1, "AutoSave_1", 9), slot_save(0, "Slot_1", 3)];
    let cases = [
        (
            "a strictly later save",
            vec![
                slot_save(0, "Slot_1", 5),
                slot_save(0, "Slot_2", 9),
                slot_save(0, "Slot_3", 7),
            ],
            0,
            Some("Hero/Slot_2"),
        ),
        ("dated 0", vec![slot_save(0, "Slot_1", 0)], 0, None),
        (
            "the first folder by name keeps a tie",
            vec![
                slot_save(0, "slot_b", 4),
                slot_save(0, "Slot_C", 4),
                slot_save(0, "SLOT_a", 4),
            ],
            0,
            Some("Hero/SLOT_a"),
        ),
        ("its kind alone", mixed(), 0, Some("Hero/Slot_1")),
        ("a kind with no save", mixed(), 2, None),
    ];
    for (name, saves, kind, expected) in cases {
        let mut newest = None;
        find_newest_save_of_kind(&mut newest, kind, &saves, test_folder);
        assert_eq!(newest.map(|e| e.load.as_str()), expected, "{name}");
    }
}

/// The newest over the kinds 0 to 3 in order, as `GatherCharacterFolders` (0x006CF1B8 to 0x006CF230) runs it.
fn newest_over_kinds(saves: &[SaveEntry]) -> Option<&SaveEntry> {
    let mut newest = None;
    for kind in 0..FOLDER_KINDS.len() as i32 {
        find_newest_save_of_kind(&mut newest, kind, saves, test_folder);
    }
    newest
}

/// `GatherCharacterFolders` 0x006CF1B8 to 0x006CF230: the newest is carried over the four kinds' calls, 0 to 3, so
/// a later kind's newer save replaces it, one only as new does not, and of saves as new the earlier kind's is the
/// folder's; 0x006CE09A, 0x006CE0A4: a slot folder whose front `*.das` is a folder or empty has no save listed (the
/// listing's `slot_file` leaves it out), and a save of no slot folder is never taken, however new; 0x006CF239: a
/// folder none of whose kinds found a save (the slot still -1) adds no record.
#[test]
fn gather_character_folders_0x006ceff0_carries_the_newest_over_the_kinds() {
    let no_folder = SaveEntry {
        kind: 0,
        at: 50,
        load: "nofolder".into(),
        ..Default::default()
    };
    let cases = [
        (
            "a tie goes to the earlier kind",
            vec![
                slot_save(3, "PostCampaign_1", 6),
                slot_save(1, "AutoSave_1", 6),
                slot_save(0, "Slot_1", 6),
            ],
            Some((0, 6)),
        ),
        (
            "a later kind's newer save replaces it",
            vec![slot_save(2, "QuickSave_1", 8), slot_save(0, "Slot_1", 6)],
            Some((2, 8)),
        ),
        (
            "the kinds are searched in order",
            vec![
                slot_save(2, "QuickSave_1", 7),
                slot_save(1, "AutoSave_1", 7),
                slot_save(3, "PostCampaign_1", 7),
            ],
            Some((1, 7)),
        ),
        (
            "a newer one of any kind wins",
            vec![slot_save(0, "Slot_1", 7), slot_save(3, "PostCampaign_1", 8)],
            Some((3, 8)),
        ),
        (
            "a save of no slot folder is never taken",
            vec![no_folder, slot_save(0, "Slot_1", 2)],
            Some((0, 2)),
        ),
        ("no save", vec![], None),
        (
            "only saves dated 0",
            vec![slot_save(0, "Slot_1", 0), slot_save(1, "AutoSave_1", 0)],
            None,
        ),
    ];
    for (name, saves, expected) in cases {
        assert_eq!(newest_over_kinds(&saves).map(|e| (e.kind, e.at)), expected, "{name}");
    }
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
/// the folder's name, which `AddHero` (0x006CEA00) then places by its newest save's time, a tie after the one
/// listed.
#[test]
fn gather_character_folders_0x006ceff0_takes_the_folders_by_name() {
    let mut names: Vec<String> = ["morrigan", "Alistair", "Zevran", "bodahn"].map(String::from).into();
    hero_folders(&mut names);
    assert_eq!(names, ["Alistair", "bodahn", "morrigan", "Zevran"]);
    let mut heroes = Vec::new();
    for (name, at) in names.iter().zip([5, 5, 8, 1]) {
        add_hero(&mut heroes, at, hero(name));
    }
    let folders: Vec<&str> = heroes.iter().map(|(_, h)| h.folder.as_str()).collect();
    assert_eq!(folders, ["morrigan", "Alistair", "bodahn", "Zevran"]);
    let mut names: Vec<String> = ["lyna", "Leliana", "Lyna"].map(String::from).into();
    hero_folders(&mut names);
    assert_eq!(names, ["Leliana", "lyna"], "one for the names alike");
}

/// `ECString::Split` 0x004C4C20, each row's doc its reading.
#[test]
fn split_0x004c4c20_cuts_the_list_into_its_pieces() {
    let cases: [(&str, &str, &[char], &[&str]); 16] = [
        // find_first_of (0x004C1090, the loop at 0x004C0600): the delimiter string is a set, any of its units
        // cutting, and a character not in it does not cut.
        ("any of the delimiters", "a,b;c", &[',', ';'], &["a", "b", "c"]),
        ("in either order", "a,b;c", &[';', ','], &["a", "b", "c"]),
        ("not another character", "a;b", &[','], &["a;b"]),
        // The pieces between the delimiters, in order, the delimiters in none.
        ("in order", "c,ab,d", &[','], &["c", "ab", "d"]),
        // 0x004C05B9: with no delimiter at all the search finds nothing, so a string that is not empty stays whole.
        ("no delimiters", "a,b", &[], &["a,b"]),
        ("no delimiters, no string", "", &[], &[]),
        // 0x004C4C61: a piece is pushed only when start < the delimiter's index, so no empty piece is kept.
        ("no empty piece", ",a,,b,", &[','], &["a", "b"]),
        ("no empty piece, two delimiters", ",a;,b;", &[',', ';'], &["a", "b"]),
        // 0x004C4CAF: the rest after the last delimiter is the last piece when not empty.
        ("the rest", "a,bc", &[','], &["a", "bc"]),
        ("a string with no delimiter in it", "abc", &[','], &["abc"]),
        // An empty string, or one of delimiters only, gives nothing.
        ("nothing", "", &[','], &[]),
        ("delimiters only", ",,,", &[','], &[]),
        ("delimiters only, two", ",;,", &[',', ';'], &[]),
        // 0x004C0600 compares the units as they are and substr (0x004C3250) copies them as they are: nothing is
        // trimmed and no case is folded.
        ("nothing trimmed", " a ; b ", &[';'], &[" a ", " b "]),
        ("no case folded", "AxBXc", &['x'], &["A", "BXc"]),
        ("no case folded, the delimiter first", "xAxb", &['x'], &["A", "b"]),
    ];
    for (name, list, separators, expected) in cases {
        assert_eq!(pieces(list, separators).collect::<Vec<_>>(), expected, "{name}");
    }
}

fn rows(rows: &[(&str, &str)]) -> Vec<(String, String)> {
    rows.iter().map(|(m, o)| ((*m).into(), (*o).into())).collect()
}

/// `RefreshHeroes(1)` (0x006CFB60, run by `HandleMessage_RefreshHeroesForImportMessage` 0x006D08A0 at 0x006D08A6;
/// the plain list, `RefreshHeroes(0)`, has no module and keeps every hero), each row's doc its reading.
#[test]
fn refresh_heroes_0x006cfb60_leaves_out_the_heroes_the_module_played_forbids() {
    let drk = Some(rows(&[("OTHER", "x_"), (" DAO_PRC_DRK ", "drk_, dao_")]));
    // (what the row shows, modules, overrides, the module played, the table, left out)
    let cases = [
        // The module-list test after 0x006D0075: a hero whose newest save's module list holds the module being
        // played is left out of the import, and one whose list does not stays. With no ModuleOverrides table (the
        // install without add-ins: `GdaStore::FindTableByName` 0x004E0590 answers none) this test alone decides.
        (
            "the list holds the module",
            "single player;",
            "SP;",
            Some("single player"),
            None,
            true,
        ),
        (
            "the list does not",
            "dao_prc_ep_1;",
            "ep1_;",
            Some("single player"),
            None,
            false,
        ),
        // 0x006D0075's guard: with no module loaded the list is not narrowed by the module test, and a save with no
        // module list at all (`HasField(0x41A9)` false, 0x006CFD27) is always kept.
        ("no module loaded", "single player;", "SP;", None, None, false),
        ("no module list", "", "", Some("single player"), None, false),
        // 0x006D0040: a module that has a row in the ModuleOverrides table is judged by its overrides alone: the
        // hero stays only where each of its save's overrides is one the row allows, whatever its module list says
        // (a row's list is split at ',' and trimmed, the save's at ';', so spaces and empty pieces do not matter).
        (
            "a row: an override not allowed",
            "single player;",
            "SP;",
            Some("DAO_PRC_DRK"),
            drk.clone(),
            true,
        ),
        (
            "a row: the list is not asked",
            "DAO_PRC_DRK;",
            "drk_;SP;",
            Some("DAO_PRC_DRK"),
            drk.clone(),
            true,
        ),
        (
            "a row: all allowed",
            "single player;",
            "drk_;dao_;;",
            Some("DAO_PRC_DRK"),
            drk.clone(),
            false,
        ),
        // A module with no row falls back to the module list (0x006D0075).
        (
            "no row: the list decides",
            "single player;",
            "SP;",
            Some("single player"),
            drk,
            true,
        ),
        // `std::wstring::find` at 0x006D00EB: the module's name anywhere in the module list leaves the hero out,
        // even inside a longer module's name, since it is a substring search from 0 and not a list member test; the
        // name differing in case is not found.
        (
            "substring in the middle",
            "a;single player;b;",
            "",
            Some("single player"),
            None,
            true,
        ),
        (
            "substring of a longer name",
            "single player2;",
            "",
            Some("single player"),
            None,
            true,
        ),
        (
            "substring after text",
            "xsingle player",
            "",
            Some("single player"),
            None,
            true,
        ),
        ("case differs", "Single Player;", "", Some("single player"), None, false),
        (
            "not as one piece",
            "single;player;",
            "",
            Some("single player"),
            None,
            false,
        ),
        // The row's ModuleName, trimmed of space and tab (0x00ADEE0C), is compared with the module's name by
        // `std::operator==` (0x006CFEA2), with case; a row differing in case is no row, so the module list decides.
        // The allowed overrides are tested by `StringList::Contains` (0x004C5B30), with case too.
        (
            "trimmed row, override allowed",
            "q;",
            "SP;",
            Some("M"),
            Some(rows(&[("\tM ", "SP")])),
            false,
        ),
        (
            "override differs in case",
            "q;",
            "sp;",
            Some("M"),
            Some(rows(&[("\tM ", "SP")])),
            true,
        ),
        (
            "row differs in case: the list",
            "m;",
            "SP;",
            Some("m"),
            Some(rows(&[("\tM ", "SP")])),
            true,
        ),
        (
            "row differs in case: no list hit",
            "q;",
            "x;",
            Some("m"),
            Some(rows(&[("\tM ", "SP")])),
            false,
        ),
        // 0x006CFE60..0x006CFF20: every row of the module adds its pieces to the one allowed list (Split appends),
        // so an override another row of the same module allows is allowed; a row of another module adds none.
        (
            "rows join: allowed by the other",
            "q;",
            "a; b;d ;",
            Some("m"),
            Some(rows(&[("m", "a"), ("n", "c"), ("m", " b ,d")])),
            false,
        ),
        (
            "rows join: another module's",
            "q;",
            "a;c;",
            Some("m"),
            Some(rows(&[("m", "a"), ("n", "c"), ("m", " b ,d")])),
            true,
        ),
        // 0x006D006F: a module with a row skips the module-list test, so a hero whose module list holds the module
        // played stays where its overrides are all allowed.
        (
            "a row skips the list test",
            "m;",
            "SP;",
            Some("m"),
            Some(rows(&[("m", "SP")])),
            false,
        ),
        ("no table: the list test", "m;", "SP;", Some("m"), None, true),
        // Split's pieces, the table's at ',' and the save's at ';': an empty piece from a doubled, leading or
        // trailing separator is no override, so it cannot leave the hero out; an override not allowed still does,
        // and ';' does not cut the table's list nor ',' the save's.
        (
            "empty pieces: none left out",
            "single player;",
            ";SP;;X;",
            Some("m"),
            Some(rows(&[("m", "SP,,X,")])),
            false,
        ),
        (
            "empty pieces: Y not allowed",
            "single player;",
            ";SP;;Y;",
            Some("m"),
            Some(rows(&[("m", "SP,,X,")])),
            true,
        ),
        (
            "',' does not cut the save's",
            "single player;",
            "SP,X;",
            Some("m"),
            Some(rows(&[("m", "SP,,X,")])),
            true,
        ),
        (
            "';' does not cut the table's",
            "single player;",
            "SP;",
            Some("m"),
            Some(rows(&[("m", "SP;X")])),
            true,
        ),
        (
            "no overrides",
            "single player;",
            "",
            Some("m"),
            Some(rows(&[("m", "SP;X")])),
            false,
        ),
    ];
    for (name, modules, overrides, current, table, left_out) in cases {
        assert_eq!(
            import_leaves_out(modules, overrides, current, table.as_deref()),
            left_out,
            "{name}"
        );
    }
}

/// `HandleMessage_RefreshHeroesForImportMessage` (0x006D08A0): a list with no hero in it turns the creation
/// screen's import off (its ImportEnabled, +0xC8, set to 0 through the vtable's +0x54, 0x006D08B9/0x006D08C6,
/// 0x006D08F2); one with heroes leaves the screen as it was (0x006D08C6 jumps past the call, and the only value
/// ever passed is 0), on or off, so it never turns import on.
#[test]
fn refresh_heroes_for_import_0x006d08a0_turns_import_off_for_an_empty_list() {
    for (enabled, heroes_left, expected) in [
        (true, 0, false),
        (false, 0, false),
        (true, 1, true),
        (true, 3, true),
        (false, 1, false),
        (false, 3, false),
    ] {
        assert_eq!(
            import_enabled_after_refresh(enabled, heroes_left),
            expected,
            "{enabled} {heroes_left}"
        );
    }
}

/// `SaveLoadProxy::SetMode` 0x006D1A50 (branches 0x006D1A7A, 0x006D1A86, 0x006D1AA4): the save and load modes list
/// the saves again, mode 0 empties them, a mode that is neither does nothing; the story text is read for the load
/// mode alone (`AddSaveFileInfo` 0x006CF8FF, `CMP EAX, 2` at 0x006CF8FC).
#[test]
fn set_mode_0x006d1a50_refreshes_for_save_and_load_clears_for_zero_and_ignores_the_rest() {
    assert_eq!(mode_effect(MODE_SAVE), ModeEffect::Refresh);
    assert_eq!(mode_effect(MODE_LOAD), ModeEffect::Refresh);
    assert_eq!(mode_effect(MODE_NONE), ModeEffect::Clear);
    assert_eq!(mode_effect(3), ModeEffect::Nothing);
    assert_eq!(mode_effect(-1), ModeEffect::Nothing);
    assert!(story_listed(MODE_LOAD) && !story_listed(MODE_SAVE) && !story_listed(MODE_NONE));
}

/// `GetModuleListWithCurrent` (0x0062A3B0), each row's doc its reading: (the stored list, the module) gives the
/// answer and leaves the stored list as the last column says.
#[test]
fn get_module_list_with_current_0x0062a3b0_adds_the_module_after_a_separator() {
    let s = MODULE_LIST_SEPARATOR;
    let cases = [
        // A list that already contains the name, even inside a longer name (`find` at 0x0062A427), is answered as
        // it is and is left unchanged, a separator not given.
        (
            "holds the name",
            "single player;".to_owned(),
            "single player",
            "single player;".to_owned(),
            "single player;".to_owned(),
        ),
        (
            "holds it inside a longer name",
            "abc_module".to_owned(),
            "c_mod",
            "abc_module".to_owned(),
            "abc_module".to_owned(),
        ),
        // An empty list gives the name and a separator (0x00B055B0) and is left empty.
        (
            "empty",
            String::new(),
            "single player",
            format!("single player{s}"),
            String::new(),
        ),
        // A list that ends in the separator gets the name and a separator, and is left unchanged.
        (
            "ends in the separator",
            format!("a{s}"),
            "b",
            format!("a{s}b{s}"),
            format!("a{s}"),
        ),
        // A list that does not end in the separator gets one before the name, and that separator is written back
        // into the stored list (0x0062A4B7).
        (
            "no final separator",
            "a".to_owned(),
            "b",
            format!("a{s}b{s}"),
            format!("a{s}"),
        ),
        // An empty name is found at position 0 by `find`, so the list is answered as it is.
        ("an empty name", "a".to_owned(), "", "a".to_owned(), "a".to_owned()),
        (
            "an empty name, an empty list",
            String::new(),
            "",
            String::new(),
            String::new(),
        ),
    ];
    for (name, stored, module, answer, after) in cases {
        let mut list = stored;
        assert_eq!(get_module_list_with_current(&mut list, module), answer, "{name}");
        assert_eq!(list, after, "{name}");
    }
}

/// `GetModuleOverrideListWithCurrent` (0x0062A560), each row's doc its reading: (the stored list, the tag) gives
/// the answer and leaves the stored list as the last column says.
#[test]
fn get_module_override_list_with_current_0x0062a560_adds_the_tag_every_time() {
    let cases = [
        // A module with no tag answers the stored list as it is, and stores nothing back (0x0062A82E).
        ("no tag", "ep1", "", "ep1", "ep1"),
        ("no tag, an empty list", "", "", "", ""),
        // An empty list gives the tag and a separator alone, and stays empty.
        ("an empty list", "", "SP", "SP;", ""),
        // A list lacking a final separator gets one appended to itself (0x0062A7AE); one ending in it is left as
        // is.
        ("no final separator", "ep1", "SP", "ep1;SP;", "ep1;"),
        ("a final separator", "ep1;", "SP", "ep1;SP;", "ep1;"),
        // The tag is added on every call, a tag already in the list not looked for.
        ("the tag already there", "SP;", "SP", "SP;SP;", "SP;"),
    ];
    for (name, stored, tag, answer, after) in cases {
        let mut list = stored.to_owned();
        assert_eq!(get_module_override_list_with_current(&mut list, tag), answer, "{name}");
        assert_eq!(list, after, "{name}");
    }
}

/// `GetModuleOverrideListWithCurrent` (0x0062A560): the single-player module, compared without regard to case
/// (0x0062A645), is tagged "SP" (0x00B055B4) where no row overrides it; another module with no row has no tag; with
/// no ModuleOverrides table (0x0062A671) the single-player test alone gives the tag; a row whose ModuleName,
/// trimmed of spaces and tabs, equals the module's name without regard to case gives its tag, the last matching row
/// winning, over "SP" too (0x0062A6A0..0x0062A710).
#[test]
fn get_module_override_list_with_current_0x0062a560_tags_the_module() {
    assert_eq!(module_override_tag("Single Player", None), SINGLE_PLAYER_TAG);
    assert_eq!(
        module_override_tag(&SINGLE_PLAYER_MODULE.to_uppercase(), None),
        SINGLE_PLAYER_TAG
    );
    assert_eq!(module_override_tag("dao_prc_drk", None), "");
    let other = Some(rows(&[("other", "x")]));
    assert_eq!(
        module_override_tag(SINGLE_PLAYER_MODULE, other.as_deref()),
        SINGLE_PLAYER_TAG
    );
    assert_eq!(module_override_tag("none", other.as_deref()), "");
    let table = Some(rows(&[
        (" DAO_PRC_DRK\t", "drk"),
        ("dao_prc_drk", "drk2"),
        ("other", "x"),
    ]));
    assert_eq!(module_override_tag("dao_prc_drk", table.as_deref()), "drk2");
    let table = Some(rows(&[(" DAO_PRC_DRK\t", "drk")]));
    assert_eq!(
        module_override_tag("dao_prc_drk", table.as_deref()),
        "drk",
        "the row's name is trimmed"
    );
    assert_eq!(
        module_override_tag(" dao_prc_drk", table.as_deref()),
        "",
        "the module's name is not trimmed"
    );
    let table = Some(rows(&[("Single Player", "ovr")]));
    assert_eq!(module_override_tag(SINGLE_PLAYER_MODULE, table.as_deref()), "ovr");
}

/// `SaveGame::SlotPrefix` (0x00642C70): a manual save's folders start `Slot_` (0x00B06824), an autosave's
/// `AutoSave_`, a quicksave's `QuickSave_`, a post-campaign save's `PostCampaign_`; a kind past 3, or negative (the
/// unsigned test at 0x00642C75), has the empty prefix (0x00ADEF14).
#[test]
fn slot_prefix_0x00642c70_is_the_kinds_folder_start() {
    use crate::save::ask::SaveKind;
    let cases = [
        (SaveKind::Manual.number(), "Slot_"),
        (1, "AutoSave_"),
        (SaveKind::Quick.number(), "QuickSave_"),
        (3, "PostCampaign_"),
        (4, ""),
        (-1, ""),
        (i32::MAX, ""),
    ];
    for (kind, prefix) in cases {
        assert_eq!(slot_prefix(kind), prefix, "kind {kind}");
    }
}

/// `SaveQuickbars` 0x0062B1E0 (0x0062B492, `GetModuleListWithCurrent` 0x0062A3B0): a creature's module list is its
/// stored one with the module added after a separator, or as it is where it holds the module already.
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

/// `SaveQuickbars` 0x0062B1E0 (0x0062B4DA, `GetModuleOverrideListWithCurrent` 0x0062A560): a creature's override
/// list gains the module's tag and a separator on every write, a tag already there too; a module with no tag leaves
/// it as it is.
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

/// The separator `GetModuleListWithCurrent` (0x0062A4B7) and `GetModuleOverrideListWithCurrent` (0x0062A78F) store
/// back into the creature's lists changes no later answer: the metadata's lists (0x00648225, 0x00648267), read from
/// the stored lists, are the creature's, the tag added once.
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
/// (`JBE` at 0x006454DD), nor a V4.1, an Xbox `X360` or a non-GFF header; the file type and its version (bytes 12
/// to 19) are not looked at.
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
    for file_type in [b"SAVEV1.0", b"ABCDV9.9"] {
        let mut save = headed(20);
        save[12..20].copy_from_slice(file_type);
        assert!(has_pc_v40_header(&save));
    }
}

/// `SaveGame::Read` of a save that is taken: a file with the header, of a supported version.
fn taken(path: &str, players: &str) -> SaveGameRead {
    save_game_read(&headed(GFF_HEADER_SIZE), || true, path, players).expect("a save taken")
}

/// 0x00645728 and 0x0064573B: a file without the header is refused and `IsSupportedVersion` is not asked; one with
/// it is refused where the version is; either answers false, with nothing to mark or copy (0x00645A0B).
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

/// `SaveGame::Read` (0x00645650), each row's doc its reading: the path read against the PLAYERS alias gives the
/// hero folder and the picture copied, (from, to).
#[test]
fn save_game_read_0x00645650_takes_the_hero_folder_and_the_picture_after_the_characters_folder() {
    let docs = r"C:\Docs\Characters\";
    let chars = r"C:\Chars\";
    let ana = r"C:\Docs\Characters\Ana\Saves\Slot_4\Ana - Lothering.das";
    let copy = |from: &str, to: &str| Some((from.to_owned(), to.to_owned()));
    let cases = [
        // 0x006457F8 to 0x00645877: the hero folder is what follows the characters' folder, up to the next `\`, the
        // folder's case aside.
        ("after the characters' folder", ana, docs, "Ana"),
        (
            "the folder's case aside",
            r"c:\docs\CHARACTERS\Ana\Saves\Slot_4\x.das",
            docs,
            "Ana",
        ),
        // 0x006457F8: the prefix is the alias's text, its `\` and all, so a folder whose name only begins as the
        // characters' (`C:\CharsOld\`) is not in it.
        (
            "the alias as a text prefix",
            r"C:\Chars\Ana\Saves\Slot_1\x.das",
            chars,
            "Ana",
        ),
        (
            "a folder that only begins as it",
            r"C:\CharsOld\Ana\Saves\x.das",
            chars,
            "",
        ),
        // 0x006457FF: a path out of the characters' folder, or shorter than it, leaves the hero folder empty and
        // copies nothing (0x006459ED).
        ("out of the folder", r"D:\Elsewhere\Ana\Saves\Slot_1\x.das", docs, ""),
        ("shorter than it", r"C:\Docs\Char", docs, ""),
        ("empty", "", docs, ""),
        // 0x0064584E: a path in the characters' folder with no `\` after it (`find` answers -1, `JL` taken) leaves
        // the hero folder empty and copies nothing, though the path's own last `\` is there.
        ("no folder after it", r"C:\Docs\Characters\x.das", docs, ""),
        ("the folder alone", docs, docs, ""),
    ];
    for (name, path, players, hero) in cases {
        let read = taken(path, players);
        assert_eq!(read.hero, hero, "{name}");
        if hero.is_empty() {
            assert_eq!(read, SaveGameRead::default(), "{name}");
        }
    }
    // 0x00645891 to 0x0064599F: `<the save's folder>\<hero>.jpg` (0x00B06A84), the folder the path up to its last
    // `\`, is copied to `<characters><hero>\<hero>.jpg` (0x00B06A64). The copy is over any file there (`PUSH 0x0`
    // at 0x0064598D, the app's `std::fs::copy`) and its failure is not looked at (0x006459A4).
    assert_eq!(
        taken(ana, docs).picture,
        copy(
            r"C:\Docs\Characters\Ana\Saves\Slot_4\Ana.jpg",
            r"C:\Docs\Characters\Ana\Ana.jpg"
        )
    );
    // 0x00645845: a `\` straight after the characters' folder is found at 0, which is not below 0: the hero folder
    // is the empty string and the copy is still made.
    let read = taken(r"C:\Chars\\Saves\x.das", chars);
    assert_eq!(read.hero, "");
    assert_eq!(read.picture, copy(r"C:\Chars\\Saves\.jpg", r"C:\Chars\\.jpg"));
}

/// When every manual slot up to 500 is taken, the next manual save shall take slot 501, which a save and a load accept.
/// Improvement over the exe (A33), whose `SaveLoadProxy::GatherSaves` 0x006D0A50 stops at 0x1F5 (0x006D0AB3) and whose
/// save and load handlers (0x006D1C60, 0x006D1E60) refuse slot 501.
#[test]
fn manual_slots_go_past_500() {
    use crate::save::ask::{LoadGameAsk, SaveKind, load_game_message};
    let world = crate::world::World::default();
    let load = load_game_message(&world, 0, 501, SaveKind::Manual.number());
    assert_eq!(
        (free_manual_slot(1..=500), SaveKind::Manual.slot(501, 1), load.ask),
        (
            501,
            Some(501),
            LoadGameAsk::Slot {
                slot: 501,
                kind: SaveKind::Manual
            }
        )
    );
}
