use super::super::{HeroEntry, SaveEntry, SaveView};
use super::{HERO_INFO_NAMES, listed, new_hero, open_save_load, party};

/// A save listed for loading from `load`.
fn save_at(load: &str) -> SaveEntry {
    SaveEntry {
        load: load.into(),
        ..Default::default()
    }
}

/// `ImportHeroFromSave` (0x006D1850) clears ImportItemIssues (+0x170) first (0x006D1863, notice at 0x006D186D),
/// whether the call then loads nothing, fails or imports.
#[test]
fn import_hero_from_save_0x006d1850_clears_import_item_issues_first() {
    let mut v = SaveView {
        heroes: vec![listed("Aeducan", "Aeducan")],
        ..Default::default()
    };
    v.set_flag_0x170(true);
    assert!(!v.import_hero_from_save(0, 0, false, |_| {}, |_| unreachable!("no saves listed")));
    assert!(!v.import_item_issues, "cleared with nothing loaded");

    v.files = vec![save_at("Aeducan/Slot_1")];
    v.set_flag_0x170(true);
    assert!(!v.import_hero_from_save(0, 0, false, |_| {}, |_| None));
    assert!(!v.import_item_issues, "cleared when the import fails");

    v.set_flag_0x170(true);
    assert!(v.import_hero_from_save(0, 0, false, |_| {}, |_| Some("Aeducan".into())));
    assert!(!v.import_item_issues, "cleared when the import succeeds");
}

/// `ImportHeroFromSave` (0x006D1850): the entry at the hero index becomes the current hero, CurrentHeroDir its
/// folder (+0x98, 0x006D1903) and CurrentHero its Name (+0x70, 0x006D18B4), even when the load that follows fails.
#[test]
fn import_hero_from_save_0x006d1850_makes_the_chosen_hero_current() {
    let mut v = SaveView {
        hero: "Aeducan".into(),
        heroes: vec![
            listed("Aeducan", "Aeducan"),
            listed("Lyna: the Dalish", "Lyna_ the Dalish"),
        ],
        files: vec![save_at("Lyna_ the Dalish/Slot_1")],
        ..Default::default()
    };
    assert!(!v.import_hero_from_save(1, 0, false, |_| {}, |_| None));
    assert_eq!(v.hero, "Lyna_ the Dalish", "CurrentHeroDir");
    assert_eq!(v.current_hero(), "Lyna: the Dalish", "CurrentHero");
}

/// `ImportHeroFromSave` (0x006D1850): with the refresh argument set (0x006D1905), `RefreshSaves` (0x006D1160, the
/// call at 0x006D190E) runs after the hero is chosen, so it lists the new hero's saves and the save index is read
/// from that list; unset, the list is not made again.
#[test]
fn import_hero_from_save_0x006d1850_lists_the_chosen_heros_saves_when_asked() {
    let mut v = SaveView {
        hero: "Aeducan".into(),
        heroes: vec![listed("Aeducan", "Aeducan"), listed("Surana", "Surana")],
        files: vec![save_at("Aeducan/Slot_1")],
        ..Default::default()
    };
    let mut listed_for = None;
    let mut asked = None;
    assert!(v.import_hero_from_save(
        1,
        0,
        true,
        |v| {
            listed_for = Some(v.hero.clone());
            v.files = vec![save_at(&format!("{}/Slot_2", v.hero))];
        },
        |e| {
            asked = Some(e.load.clone());
            Some("Surana".into())
        },
    ));
    assert_eq!(
        listed_for.as_deref(),
        Some("Surana"),
        "the saves listed are the chosen hero's"
    );
    assert_eq!(
        asked.as_deref(),
        Some("Surana/Slot_2"),
        "the save is read from the list made again"
    );

    let mut asked = None;
    assert!(v.import_hero_from_save(
        0,
        0,
        false,
        |_| unreachable!("not asked to list again"),
        |e| {
            asked = Some(e.load.clone());
            Some("Aeducan".into())
        },
    ));
    assert_eq!(asked.as_deref(), Some("Surana/Slot_2"), "the list is left as it was");
}

/// `ImportHeroFromSave` (0x006D1850): an empty save list (0x006D1925, 0x006D192F) or a save index at or past its
/// length (0x006D194E) answers false with nothing loaded; the chosen hero stays current.
#[test]
fn import_hero_from_save_0x006d1850_loads_nothing_past_the_saves() {
    let mut v = SaveView {
        heroes: vec![listed("Aeducan", "Aeducan"), listed("Surana", "Surana")],
        ..Default::default()
    };
    assert!(!v.import_hero_from_save(1, 0, false, |_| {}, |_| unreachable!("no saves listed")));
    assert_eq!(v.hero, "Surana");
    v.files = vec![save_at("Surana/Slot_1"), save_at("Surana/Slot_2")];
    assert!(!v.import_hero_from_save(1, 2, false, |_| {}, |_| unreachable!("the index is the length")));
    assert!(!v.import_hero_from_save(1, 7, false, |_| {}, |_| unreachable!("the index is past the length")));
    assert_eq!(v.hero, "Surana");
}

#[test]
fn preview_hero_newest_uses_cached_load_key_without_refreshing_saves() {
    let mut with_newest = listed("Lyna", "Lyna");
    with_newest.newest_load = "Lyna/Slot_112".into();
    let mut v = SaveView {
        heroes: vec![with_newest, listed("Aedan", "Aedan")],
        ..Default::default()
    };
    v.set_flag_0x170(true);
    let mut loaded = None;
    assert!(v.preview_hero_newest(
        0,
        |_| unreachable!("newest_load must skip scanning all save slots"),
        |load| {
            loaded = Some(load.to_owned());
            Some("Lyna".into())
        },
    ));
    assert!(!v.import_item_issues);
    assert_eq!(v.hero, "Lyna");
    assert_eq!(loaded.as_deref(), Some("Lyna/Slot_112"));

    // Without newest_load, falls back to refresh_saves and loads index 0.
    let mut refreshed = false;
    loaded = None;
    assert!(v.preview_hero_newest(
        1,
        |v| {
            refreshed = true;
            v.files = vec![save_at("Aedan/AutoSave_1")];
        },
        |load| {
            loaded = Some(load.to_owned());
            Some("Aedan".into())
        },
    ));
    assert!(refreshed);
    assert_eq!(v.hero, "Aedan");
    assert_eq!(loaded.as_deref(), Some("Aedan/AutoSave_1"));
}

/// `ImportHeroFromSave` (0x006D1850): the save loaded is the one at the save index (`At` at 0x006D1983 and
/// 0x006D1991); a failed load, parse or import (0x006D19C5, 0x006D19D0, 0x006D19EB) answers false and leaves
/// CurrentHeroDir the chosen hero's folder.
#[test]
fn import_hero_from_save_0x006d1850_loads_the_save_at_the_index() {
    let mut v = SaveView {
        heroes: vec![listed("Surana", "Surana")],
        files: vec![save_at("Surana/Slot_1"), save_at("Surana/Slot_2")],
        ..Default::default()
    };
    let mut asked = None;
    let found = v.import_hero_from_save(
        0,
        1,
        false,
        |_| {},
        |e| {
            asked = Some(e.load.clone());
            None
        },
    );
    assert!(!found);
    assert_eq!(asked.as_deref(), Some("Surana/Slot_2"));
    assert_eq!(v.hero, "Surana", "a failed import leaves the chosen hero's folder");
}

/// `ImportHeroFromSave` (0x006D1850): a done import makes the folder made for the imported hero
/// (`CreateCharacterFolder` 0x00645FC0) CurrentHeroDir (0x006D1A2C) and answers true (0x006D1A2E). The save's
/// folder name is emptied first (0x006D1A00), so the folder is an unused one (`MakeNewHeroFolderName` 0x00645A60,
/// the call at 0x00645FFC): not the folder of the hero imported from, which has its saves.
#[test]
fn import_hero_from_save_0x006d1850_a_done_import_makes_its_folder_current() {
    use crate::gui::panels::saves::make_new_hero_folder_name;
    let mut v = SaveView {
        heroes: vec![listed("Surana", "Surana")],
        files: vec![save_at("Surana/Slot_1")],
        ..Default::default()
    };
    let made = v.import_hero_from_save(
        0,
        0,
        false,
        |_| {},
        |_| Some(make_new_hero_folder_name("Surana", |name| name == "Surana")),
    );
    assert!(made);
    assert_eq!(v.hero, "Surana1", "CurrentHeroDir is the new folder");
}

/// `ResetForPregame` (0x006D0720) with no hero listed: CurrentHero and CurrentHeroDir are both set empty
/// (0x006D077C, 0x006D07BA) and the list's tests (0x006D07DB, 0x006D07E9) skip the rest: the hero chosen before is
/// gone.
#[test]
fn reset_for_pregame_0x006d0720_an_empty_list_leaves_both_empty() {
    let mut v = SaveView {
        hero: "Cousland".into(),
        ..Default::default()
    };
    v.reset_for_pregame();
    assert_eq!(v.hero, "", "CurrentHeroDir");
    assert_eq!(v.current_hero(), "", "CurrentHero");
}

/// `ResetForPregame` (0x006D0720): CurrentHeroDir takes the first entry's folder (+0x98, 0x006D086F) and
/// CurrentHero its Name (+0x70's string, 0x006D0824), which differ for a name a folder cannot hold.
#[test]
fn reset_for_pregame_0x006d0720_takes_the_first_heros_name_and_folder() {
    let mut v = SaveView {
        heroes: vec![
            listed("Lyna: the Dalish", "Lyna_ the Dalish"),
            listed("Surana", "Surana"),
        ],
        ..Default::default()
    };
    v.reset_for_pregame();
    assert_eq!(v.hero, "Lyna_ the Dalish");
    assert_eq!(v.current_hero(), "Lyna: the Dalish");
}

/// `ResetForPregame` (0x006D0720) reads only the list's first entry (`MOV EAX, [ESI + 0x4]` at 0x006D0808, then
/// 0x006D0854): a hero chosen before that is listed further down is not kept.
#[test]
fn reset_for_pregame_0x006d0720_takes_the_first_not_the_one_chosen_before() {
    let mut v = SaveView {
        hero: "Tabris".into(),
        heroes: vec![listed("Aeducan", "Aeducan"), listed("Tabris", "Tabris")],
        ..Default::default()
    };
    v.reset_for_pregame();
    assert_eq!(v.hero, "Aeducan");
    assert_eq!(v.current_hero(), "Aeducan");
}

/// `ResetForPregame` (0x006D0720) runs `RefreshHeroes(0)` (0x006D074B) before it chooses: the choice is the first
/// of the list as it then stands, not of the one before it was made again.
#[test]
fn reset_for_pregame_0x006d0720_chooses_from_the_list_made_again() {
    let mut v = SaveView {
        heroes: vec![listed("Aeducan", "Aeducan")],
        ..Default::default()
    };
    v.reset_for_pregame();
    v.heroes = vec![listed("Mahariel", "Mahariel_"), listed("Aeducan", "Aeducan")];
    v.reset_for_pregame();
    assert_eq!(v.hero, "Mahariel_");
    assert_eq!(v.current_hero(), "Mahariel");
}

/// `ChooseHero` 0x006CBF10 in play (0x006CBFD9, 0x006CBFF2): the party's hero is chosen over the list's first,
/// whether or not the list holds it, and an empty list does not stop it.
#[test]
fn choose_hero_0x006cbf10_the_party_hero_is_chosen_in_play() {
    let mut v = open_save_load(crate::gui::panels::saves::MODE_SAVE);
    v.choose_hero(Some(party("Tabris")));
    assert_eq!(v.hero, "Tabris");
    v.choose_hero(Some(party("Aeducan")));
    assert_eq!(v.hero, "Aeducan");
    v.heroes.clear();
    v.choose_hero(Some(party("Mahariel")));
    assert_eq!(v.hero, "Mahariel");
}

/// `HeroInfo::HeroInfo` (0x006CCF30) starts its attributes empty or zero: Level and ClassID are int attributes
/// built from a zeroed local (0x006CCFA7, 0x006CD028), both read 0; Name, LastPlayed, TimePlayed, Screenshot and
/// LastLocation are ECString attributes built from empty wstrings (0x006CCFC5, 0x006CD0BF, 0x006CD0E7, 0x006CD10F,
/// 0x006CD137); Class, Race, Gender and Background are TlkString attributes built from default LocStrings
/// (0x006CD002, 0x006CD047, 0x006CD06F, 0x006CD097): empty.
#[test]
fn hero_info_0x006ccf30_starts_its_attributes_empty_or_zero() {
    let entry = new_hero("Surana");
    for name in ["Level", "ClassID"] {
        assert_eq!(entry.field(&[name]).as_deref(), Some("0"), "{name}");
    }
    for name in [
        "Name",
        "LastPlayed",
        "TimePlayed",
        "Screenshot",
        "LastLocation",
        "Class",
        "Race",
        "Gender",
        "Background",
    ] {
        assert_eq!(entry.field(&[name]).as_deref(), Some(""), "{name}");
    }
}

/// Exactly the 11 names are registered (0x006CD187 to 0x006CD555); any other, or one in another case, finds
/// nothing.
#[test]
fn hero_info_0x006ccf30_answers_exactly_its_eleven_names() {
    let entry = new_hero("Surana");
    for name in HERO_INFO_NAMES {
        assert!(entry.field(&[name]).is_some(), "{name}");
    }
    for name in ["name", "LEVEL", "Location", "Area", "Slot", "Story", ""] {
        assert_eq!(entry.field(&[name]), None, "{name}");
    }
    assert_eq!(entry.field(&[]), None);
    assert_eq!(entry.field(&["Name", "Name"]), None, "a member has no members");
}

/// Each name reads its own member: LastLocation +0x20C (0x006CD4DA) and Screenshot +0x1E4 (0x006CD539) are not
/// swapped though stored the other way round; LastPlayed +0x194, TimePlayed +0x1BC; the ints read as decimal text.
#[test]
fn hero_info_0x006ccf30_maps_each_name_to_its_own_field() {
    let entry = HeroEntry {
        name: "n".into(),
        folder: "f".into(),
        race: "r".into(),
        gender: "g".into(),
        background: "b".into(),
        class: "c".into(),
        class_id: 3,
        level: 12,
        time_played: "tp".into(),
        last_played: "lp".into(),
        location: "loc".into(),
        screenshot: "shot".into(),
        newest_load: String::new(),
    };
    let expected = [
        ("Level", "12"),
        ("Name", "n"),
        ("Class", "c"),
        ("ClassID", "3"),
        ("Race", "r"),
        ("Gender", "g"),
        ("Background", "b"),
        ("LastPlayed", "lp"),
        ("TimePlayed", "tp"),
        ("LastLocation", "loc"),
        ("Screenshot", "shot"),
    ];
    for (name, value) in expected {
        assert_eq!(entry.field(&[name]).as_deref(), Some(value), "{name}");
    }
    let negative = HeroEntry {
        level: -1,
        ..new_hero("f")
    };
    assert_eq!(negative.field(&["Level"]).as_deref(), Some("-1"));
}

/// The folder (+0x98) is a plain wstring, not registered (0x006CCFE3): no name reads it, not even one like a
/// folder's.
#[test]
fn hero_info_0x006ccf30_registers_no_name_for_the_folder() {
    let entry = new_hero("UniqueFolder");
    for name in HERO_INFO_NAMES
        .iter()
        .copied()
        .chain(["Folder", "Dir", "CurrentHeroDir"])
    {
        assert_ne!(entry.field(&[name]).as_deref(), Some("UniqueFolder"), "{name}");
    }
}

/// `SaveLoadProxy::SetFlag_0x170` (0x006CBA90) stores its argument in ImportItemIssues (+0x170, the write at
/// 0x006CBAA2), true or false whatever the flag held, and the value stays until the next call.
#[test]
fn save_load_proxy_set_flag_0x170_0x006cba90_stores_the_value_given() {
    let mut v = SaveView::default();
    v.set_flag_0x170(true);
    assert!(v.import_item_issues);
    v.set_flag_0x170(true);
    assert!(v.import_item_issues, "setting it again keeps it set");
    v.set_flag_0x170(false);
    assert!(!v.import_item_issues, "false clears a set flag");
    v.set_flag_0x170(false);
    assert!(!v.import_item_issues);
}
