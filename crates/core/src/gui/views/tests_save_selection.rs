use super::super::{HeroEntry, SaveView};
use super::{listed, new_hero, open_save_load, party, party_named};

/// A save of `kind` at `slot` as the gather answers it.
fn listed_save(slot: i32, kind: i32) -> crate::gui::views::SaveEntry {
    crate::gui::views::SaveEntry {
        name: format!("{kind}/{slot}"),
        slot,
        kind,
        ..Default::default()
    }
}

/// A view in `mode` with the hero `folder` chosen (none where empty) and an old list and open slot.
fn refreshing(mode: i32, folder: &str) -> SaveView {
    SaveView {
        mode,
        hero: folder.into(),
        files: vec![listed_save(7, 0), listed_save(8, 0)],
        open_slot: 9,
        ..Default::default()
    }
}

/// "New Save" as the caller makes it (slot -1, 0x006D12F2).
fn new_save(folder: &str) -> crate::gui::views::SaveEntry {
    crate::gui::views::SaveEntry {
        name: "New Save".into(),
        slot: -1,
        hero: folder.into(),
        ..Default::default()
    }
}

fn names(v: &SaveView) -> Vec<&str> {
    v.files.iter().map(|e| e.name.as_str()).collect()
}

/// `RefreshSaves` 0x006D1160 calls `ClearSaves` (0x006D1191) first: nothing listed before survives, only what the
/// gather answers is listed.
#[test]
fn refresh_saves_0x006d1160_drops_the_old_list_first() {
    let mut v = refreshing(crate::gui::panels::saves::MODE_LOAD, "Surana");
    v.refresh_saves(|_, _| vec![listed_save(1, 1)], new_save);
    assert_eq!(names(&v), ["1/1"]);
    let mut v = refreshing(crate::gui::panels::saves::MODE_LOAD, "Surana");
    v.refresh_saves(|_, _| Vec::new(), new_save);
    assert!(v.files.is_empty());
}

/// 0x006D11A5: with no current hero (CurrentHero +0xBC empty) the refresh ends after the clear: nothing gathered,
/// the list empty and OpenSlot -1, and the save mode gets no New Save entry.
#[test]
fn refresh_saves_0x006d1160_with_no_hero_leaves_the_list_cleared() {
    for mode in [
        crate::gui::panels::saves::MODE_SAVE,
        crate::gui::panels::saves::MODE_LOAD,
    ] {
        let mut v = refreshing(mode, "");
        let mut gathered = false;
        v.refresh_saves(
            |_, _| {
                gathered = true;
                vec![listed_save(1, 0)]
            },
            new_save,
        );
        assert!(!gathered, "mode {mode}");
        assert!(v.files.is_empty(), "mode {mode}");
        assert_eq!(v.open_slot, SaveView::CLEARED_SLOT, "mode {mode}");
    }
}

/// 0x006D11B4: a hero chosen sets OpenSlot to 1; with its folder (CurrentHeroDir +0xE4) empty nothing is gathered
/// (0x006D1200) and OpenSlot stays 1.
#[test]
fn refresh_saves_0x006d1160_with_no_folder_keeps_open_slot_1() {
    let mut v = refreshing(crate::gui::panels::saves::MODE_LOAD, "");
    v.hero_name = Some("Lyna".into());
    let mut gathered = false;
    v.refresh_saves(
        |_, _| {
            gathered = true;
            vec![listed_save(1, 0)]
        },
        new_save,
    );
    assert!(!gathered);
    assert!(v.files.is_empty());
    assert_eq!(v.open_slot, SaveView::REFRESHED_SLOT);
}

/// 0x006D1217 and 0x006D122A: the hero's folder is gathered and OpenSlot takes kind 0's free manual slot, in the
/// load mode as in the save mode: the lowest from 1 no listed manual save has (`GatherSaves` 0x006D0FB9), a gap
/// first, and the saves of the kinds 1 to 3 take none of them.
#[test]
fn refresh_saves_0x006d1160_open_slot_is_the_free_manual_slot_in_every_mode() {
    for mode in [
        crate::gui::panels::saves::MODE_SAVE,
        crate::gui::panels::saves::MODE_LOAD,
    ] {
        let mut v = refreshing(mode, "Surana");
        let mut folder = String::new();
        v.refresh_saves(
            |hero, _| {
                folder = hero.to_owned();
                vec![
                    listed_save(4, 0),
                    listed_save(1, 0),
                    listed_save(2, 0),
                    listed_save(3, 1),
                    listed_save(3, 2),
                    listed_save(3, 3),
                ]
            },
            new_save,
        );
        assert_eq!(folder, "Surana");
        assert_eq!(v.open_slot, 3, "mode {mode}");

        let mut v = refreshing(mode, "Surana");
        v.refresh_saves(|_, _| vec![listed_save(1, 1), listed_save(1, 2)], new_save);
        assert_eq!(v.open_slot, 1, "mode {mode}");
    }
}

/// 0x006D120F: the 0 stored before kind 0's gather stays where every slot short of `MANUAL_SLOT_END` (0x1F5,
/// 0x006D0AB3) is taken, and OpenSlot takes it; with slot 500 alone free, that.
#[test]
fn refresh_saves_0x006d1160_open_slot_is_0_with_every_manual_slot_taken() {
    let end = crate::gui::panels::saves::MANUAL_SLOT_END as i32;
    let mut v = refreshing(crate::gui::panels::saves::MODE_SAVE, "Surana");
    v.refresh_saves(|_, _| (1..end - 1).map(|n| listed_save(n, 0)).collect(), new_save);
    assert_eq!(v.open_slot, end - 1);
    let mut v = refreshing(crate::gui::panels::saves::MODE_SAVE, "Surana");
    v.refresh_saves(|_, _| (1..end).map(|n| listed_save(n, 0)).collect(), new_save);
    assert_eq!(v.open_slot, 0);
}

/// 0x006D123A: the save mode gathers the manual saves alone (kind 0), any other mode the kinds 1 to 3 too.
#[test]
fn refresh_saves_0x006d1160_gathers_every_kind_but_in_the_save_mode() {
    for (mode, every_kind) in [
        (crate::gui::panels::saves::MODE_SAVE, false),
        (crate::gui::panels::saves::MODE_LOAD, true),
        (crate::gui::panels::saves::MODE_NONE, true),
    ] {
        let mut v = refreshing(mode, "Surana");
        let mut asked = None;
        v.refresh_saves(
            |_, all| {
                asked = Some(all);
                Vec::new()
            },
            new_save,
        );
        assert_eq!(asked, Some(every_kind), "mode {mode}");
    }
}

/// 0x006D12B1 and 0x006D13FE: the save mode puts New Save (slot -1, kind 0) first, before the gathered saves, and
/// with an empty folder too; the load mode adds none. New Save's -1 takes no manual slot: OpenSlot is the gathered
/// saves'.
#[test]
fn refresh_saves_0x006d1160_new_save_goes_first_in_the_save_mode_alone() {
    let mut v = refreshing(crate::gui::panels::saves::MODE_SAVE, "Surana");
    v.refresh_saves(|_, _| vec![listed_save(2, 0), listed_save(1, 0)], new_save);
    assert_eq!(names(&v), ["New Save", "0/2", "0/1"]);
    assert_eq!((v.files[0].slot, v.files[0].kind), (-1, 0));
    assert_eq!(v.files[0].hero, "Surana");
    assert_eq!(v.open_slot, 3);

    let mut v = refreshing(crate::gui::panels::saves::MODE_SAVE, "");
    v.hero_name = Some("Lyna".into());
    v.refresh_saves(|_, _| vec![listed_save(2, 0)], new_save);
    assert_eq!(names(&v), ["New Save"]);
    assert_eq!(v.open_slot, SaveView::REFRESHED_SLOT);

    let mut v = refreshing(crate::gui::panels::saves::MODE_LOAD, "Surana");
    v.refresh_saves(|_, _| vec![listed_save(2, 0)], new_save);
    assert_eq!(names(&v), ["0/2"]);
}

/// The callers choose the hero before the refresh (`ChooseHeroAndRefreshSaves` 0x006D15D0): the folder gathered is
/// the one just chosen, and the hero list itself is left as it is.
#[test]
fn refresh_saves_0x006d1160_after_choose_hero_gathers_the_chosen_folder() {
    let mut v = refreshing(crate::gui::panels::saves::MODE_LOAD, "Cousland");
    v.heroes = ["Tabris", "Surana"]
        .map(|f| HeroEntry {
            name: f.into(),
            ..new_hero(f)
        })
        .into();
    let mut folder = String::new();
    v.choose_hero_and_refresh_saves(None, |s| {
        s.refresh_saves(
            |hero, _| {
                folder = hero.to_owned();
                Vec::new()
            },
            new_save,
        );
    });
    assert_eq!(folder, "Tabris");
    assert_eq!(v.heroes.len(), 2);
}

/// `ChooseHeroAndRefreshSaves` 0x006D15D0 calls `ChooseHero` (0x006D15D3) and `RefreshSaves` (0x006D15DB), never
/// `RefreshHeroes` 0x006CFB60: the hero list is not made again nor changed, and its first hero as it stands is
/// chosen.
#[test]
fn choose_hero_and_refresh_saves_0x006d15d0_keeps_the_hero_list_as_it_is() {
    let mut v = open_save_load(crate::gui::panels::saves::MODE_LOAD);
    v.hero = "Cousland".into();
    v.heroes = vec![new_hero("Tabris"), new_hero("Surana")];
    v.choose_hero_and_refresh_saves(None, |_| {});
    assert_eq!(v.hero, "Tabris");
    let folders: Vec<&str> = v.heroes.iter().map(|h| h.folder.as_str()).collect();
    assert_eq!(folders, ["Tabris", "Surana"]);
    assert_eq!(v.mode, crate::gui::panels::saves::MODE_LOAD, "the mode is not touched");
    // The function itself clears nothing: the saves and the open slot change only by what RefreshSaves does.
    assert_eq!((v.files.len(), v.open_slot), (2, 3));
}

/// 0x006D15D0's first call is `ChooseHero` (0x006D15D3): the list's first hero is chosen, the party's hero over it
/// where there is one, and an empty list with no party hero keeps the one chosen before.
#[test]
fn choose_hero_and_refresh_saves_0x006d15d0_chooses_the_hero_as_choose_hero_does() {
    let mut v = open_save_load(crate::gui::panels::saves::MODE_LOAD);
    v.hero = "Tabris".into();
    v.choose_hero_and_refresh_saves(None, |_| {});
    assert_eq!(v.hero, "Surana", "the list's first");
    v.choose_hero_and_refresh_saves(Some(party("Aeducan")), |_| {});
    assert_eq!(v.hero, "Aeducan", "the party's hero over the list's first");
    v.heroes.clear();
    v.choose_hero_and_refresh_saves(None, |_| {});
    assert_eq!(v.hero, "Aeducan", "an empty list keeps the choice");
}

/// No branch lies between the two calls (0x006D15D3 to 0x006D15DB): `RefreshSaves` runs exactly once each time,
/// also where the choice did not change the hero or had nothing to choose from.
#[test]
fn choose_hero_and_refresh_saves_0x006d15d0_refreshes_the_saves_once_whatever_was_chosen() {
    let mut runs = 0;
    let mut v = open_save_load(crate::gui::panels::saves::MODE_SAVE);
    v.choose_hero_and_refresh_saves(None, |_| runs += 1);
    assert_eq!(runs, 1, "the hero chosen is the one already current");
    v.choose_hero_and_refresh_saves(Some(party("Tabris")), |_| runs += 1);
    assert_eq!(runs, 2);
    v.heroes.clear();
    v.choose_hero_and_refresh_saves(None, |_| runs += 1);
    assert_eq!(runs, 3, "an empty list and no party hero");
}

/// `RefreshSaves` (the jump at 0x006D15DB) comes after `ChooseHero` (0x006D15D3) on the same proxy: the hero it
/// lists the saves of is the one just chosen, not the one before, and what it writes stays on the view.
#[test]
fn choose_hero_and_refresh_saves_0x006d15d0_refreshes_after_the_choice_on_the_same_proxy() {
    let mut v = open_save_load(crate::gui::panels::saves::MODE_LOAD);
    v.hero = "Cousland".into();
    let mut seen = Vec::new();
    v.choose_hero_and_refresh_saves(None, |s| {
        seen.push(s.hero.clone());
        s.files.clear();
    });
    v.choose_hero_and_refresh_saves(Some(party("Mahariel")), |s| seen.push(s.hero.clone()));
    assert_eq!(seen, ["Surana", "Mahariel"]);
    assert!(v.files.is_empty(), "the refresh acts on the view itself");
}

/// `ChooseHero` 0x006CBF10 out of play: the list's first hero becomes the current one (0x006CBF35), its Name into
/// CurrentHero (0x006CBF74) and its folder into CurrentHeroDir (0x006CBFCA).
#[test]
fn choose_hero_0x006cbf10_takes_the_lists_first_out_of_play() {
    let mut v = SaveView {
        hero: "Tabris".into(),
        heroes: vec![
            listed("Lyna: the Dalish", "Lyna_ the Dalish"),
            listed("Tabris", "Tabris"),
        ],
        ..Default::default()
    };
    v.choose_hero(None);
    assert_eq!(v.hero, "Lyna_ the Dalish", "CurrentHeroDir");
    assert_eq!(v.current_hero(), "Lyna: the Dalish", "CurrentHero");
}

/// `ChooseHero` 0x006CBF10 with an empty list and no game: both CurrentHero and CurrentHeroDir stay as chosen
/// before (0x006CBF27 and 0x006CBF35 jump to 0x006CBFCC, 0x006CBFD9 leaves), unlike `ResetForPregame`, which
/// empties them.
#[test]
fn choose_hero_0x006cbf10_an_empty_list_keeps_the_hero_chosen_before() {
    let mut v = open_save_load(crate::gui::panels::saves::MODE_LOAD);
    v.heroes.clear();
    v.choose_hero(None);
    assert_eq!(v.hero, "Surana");
    assert_eq!(v.current_hero(), "Surana");
    // A name the party's hero gave CurrentHero stays too.
    v.choose_hero(Some(party_named("Lyna_ the Dalish", "Lyna: the Dalish")));
    v.choose_hero(None);
    assert_eq!(v.hero, "Lyna_ the Dalish");
    assert_eq!(v.current_hero(), "Lyna: the Dalish");
    v.reset_for_pregame();
    assert_eq!(v.hero, "");
    assert_eq!(v.current_hero(), "");
}

/// In play (0x006CBFD9, 0x006CBFF2) CurrentHero is the hero object's own name (0x006CC016), not the folder and not
/// the Name a listed hero of that folder has.
#[test]
fn choose_hero_0x006cbf10_current_hero_is_the_party_heros_own_name() {
    let mut v = SaveView {
        heroes: vec![listed("Surana", "Surana")],
        ..Default::default()
    };
    v.choose_hero(Some(party_named("Lyna_ the Dalish", "Lyna: the Dalish")));
    assert_eq!(v.hero, "Lyna_ the Dalish");
    assert_eq!(
        v.current_hero(),
        "Lyna: the Dalish",
        "unlisted: its own name, not the folder"
    );
    v.heroes.push(listed("Old name", "Lyna_ the Dalish"));
    v.choose_hero(Some(party_named("Lyna_ the Dalish", "Lyna: the Dalish")));
    assert_eq!(
        v.current_hero(),
        "Lyna: the Dalish",
        "listed: its own name, not the list's"
    );
}

/// In play the party's hero is written after the list's first (0x006CBF74 and 0x006CBFCA, then 0x006CC016 and
/// 0x006CC036), so it is the one left, with heroes listed or none.
#[test]
fn choose_hero_0x006cbf10_the_party_hero_wins_over_the_lists_first() {
    for heroes in [
        vec![listed("Surana: mage", "Surana_ mage"), listed("Tabris", "Tabris")],
        vec![],
    ] {
        let mut v = SaveView {
            hero: "Mahariel".into(),
            heroes,
            ..Default::default()
        };
        v.choose_hero(Some(party_named("Aedan_ Cousland", "Aedan: Cousland")));
        assert_eq!(v.hero, "Aedan_ Cousland", "CurrentHeroDir");
        assert_eq!(v.current_hero(), "Aedan: Cousland", "CurrentHero");
    }
}

/// `SetMode` (0x006D1A8A) and `ChooseHeroAndRefreshSaves` (0x006D15D3) list the saves after the choice: the refresh
/// sees the party's hero's folder and name in play, the list's first out of play.
#[test]
fn choose_hero_0x006cbf10_the_callers_refresh_sees_the_hero_chosen() {
    let mut v = SaveView {
        heroes: vec![listed("Surana: mage", "Surana_ mage")],
        ..Default::default()
    };
    let mut seen = Vec::new();
    let mut see = |s: &mut SaveView| seen.push((s.hero.clone(), s.current_hero().to_owned()));
    v.set_mode(
        crate::gui::panels::saves::MODE_LOAD,
        Some(party_named("Aedan_ Cousland", "Aedan: Cousland")),
        &mut see,
    );
    v.choose_hero_and_refresh_saves(None, &mut see);
    assert_eq!(
        seen,
        [
            ("Aedan_ Cousland".to_owned(), "Aedan: Cousland".to_owned()),
            ("Surana_ mage".to_owned(), "Surana: mage".to_owned()),
        ]
    );
}

/// The list's first, taken again out of play (0x006CBF74), puts its Name over a name the party's hero gave
/// CurrentHero.
#[test]
fn choose_hero_0x006cbf10_out_of_play_the_lists_name_replaces_the_party_heros() {
    let mut v = SaveView {
        heroes: vec![listed("Surana", "Surana")],
        ..Default::default()
    };
    v.choose_hero(Some(party_named("Tabris_", "Tabris!")));
    assert_eq!(v.current_hero(), "Tabris!");
    v.choose_hero(None);
    assert_eq!(v.hero, "Surana");
    assert_eq!(v.current_hero(), "Surana");
}

/// `ImportHeroFromSave` (0x006D1850) writes the listed entry's Name into CurrentHero (0x006D18B4) over a name
/// `ChooseHero`'s party step gave it.
#[test]
fn choose_hero_0x006cbf10_then_an_import_takes_the_listed_name() {
    let mut v = SaveView {
        heroes: vec![
            listed("Surana", "Surana"),
            listed("Lyna: the Dalish", "Lyna_ the Dalish"),
        ],
        ..Default::default()
    };
    v.choose_hero(Some(party_named("Tabris_", "Tabris!")));
    assert!(!v.import_hero_from_save(1, 0, false, |_| {}, |_| None));
    assert_eq!(v.hero, "Lyna_ the Dalish");
    assert_eq!(v.current_hero(), "Lyna: the Dalish");
}

/// ChooseHero only reads the hero list (no `RefreshHeroes`, no write to +0x150's entries): in and out of play the
/// list is the same after, in the same order.
#[test]
fn choose_hero_0x006cbf10_leaves_the_hero_list() {
    let mut v = SaveView {
        heroes: vec![listed("Tabris", "Tabris"), listed("Surana", "Surana")],
        ..Default::default()
    };
    v.choose_hero(None);
    v.choose_hero(Some(party_named("Aeducan", "Aeducan")));
    let list: Vec<(&str, &str)> = v.heroes.iter().map(|h| (h.name.as_str(), h.folder.as_str())).collect();
    assert_eq!(list, [("Tabris", "Tabris"), ("Surana", "Surana")]);
}
