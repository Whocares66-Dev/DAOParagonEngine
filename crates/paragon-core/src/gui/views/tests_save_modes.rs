use super::super::SaveView;
use super::{new_hero, open_save_load, party};

/// `HeroInfo::HeroInfo` (0x006CCF30) copies the folder it is given into +0x98 (0x006CCFE3), the key choosing the
/// hero makes current (`ResetForPregame` 0x006D086F), and leaves Name empty: only AddHero fills it afterwards.
#[test]
fn hero_info_0x006ccf30_keeps_the_folder_given() {
    let entry = new_hero("Surana");
    assert_eq!(entry.folder, "Surana");
    assert_eq!(
        entry.field(&["Name"]).as_deref(),
        Some(""),
        "the folder is not the name"
    );
    let mut v = SaveView {
        heroes: vec![entry],
        ..Default::default()
    };
    v.reset_for_pregame();
    assert_eq!(v.hero, "Surana");
}

/// `SaveLoadProxy::SetMode` 0x006D1A50 on `v` with no party, counting the runs of the refresh it is handed
/// (0x006D1A91) and the mode that sees.
fn set_mode_counting(v: &mut SaveView, mode: i32) -> (u32, Option<i32>) {
    let mut runs = 0;
    let mut seen = None;
    v.set_mode(mode, None, |s| {
        runs += 1;
        seen = Some(s.mode);
    });
    (runs, seen)
}

/// The mode given is stored (0x006D1A65), whatever its value, from either screen's mode.
#[test]
fn set_mode_0x006d1a50_stores_any_mode_given() {
    use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE, MODE_SAVE};
    for from in [MODE_SAVE, MODE_LOAD] {
        for mode in [MODE_NONE, MODE_SAVE, MODE_LOAD, 3, -1, 7] {
            let mut v = open_save_load(from);
            set_mode_counting(&mut v, mode);
            assert_eq!(v.mode, mode);
        }
    }
}

/// The load mode (`CMP EAX, 2` at 0x006D1A77) and the save mode (`CMP EAX, 1` at 0x006D1A83) run ChooseHero then
/// RefreshSaves once and do not clear: the list and open slot are what the refresh leaves.
#[test]
fn set_mode_0x006d1a50_load_and_save_modes_choose_the_hero_and_refresh() {
    use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE, MODE_SAVE};
    for (from, mode) in [(MODE_NONE, MODE_LOAD), (MODE_LOAD, MODE_SAVE)] {
        let mut v = open_save_load(from);
        assert_eq!(set_mode_counting(&mut v, mode).0, 1, "mode {mode}");
        assert_eq!(v.files.len(), 2, "mode {mode}");
        assert_eq!(v.open_slot, 3, "mode {mode}");
    }
}

/// ChooseHero runs before RefreshSaves (0x006D1A8A before 0x006D1A91), in the save and the load mode: the refresh
/// sees the hero just chosen, the party's hero where there is one (0x006CBFF2), else the hero list's first
/// (0x006CBF35), not the one chosen before.
#[test]
fn set_mode_0x006d1a50_chooses_the_hero_before_the_refresh() {
    use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE, MODE_SAVE};
    for mode in [MODE_SAVE, MODE_LOAD] {
        let mut v = open_save_load(MODE_NONE);
        let mut seen = Vec::new();
        v.set_mode(mode, Some(party("Aeducan")), |s| seen.push(s.hero.clone()));
        assert_eq!(seen, ["Aeducan"]);
        assert_eq!(v.hero, "Aeducan");

        let mut v = open_save_load(MODE_NONE);
        v.hero = "Mahariel".into();
        let mut seen = Vec::new();
        v.set_mode(mode, None, |s| seen.push(s.hero.clone()));
        assert_eq!(seen, ["Surana"]);
        assert_eq!(v.hero, "Surana");
        assert_eq!(v.heroes.len(), 2);
    }
}

/// Modes that do not refresh choose no hero either (0x006D1A86 taken past the call at 0x006D1A8A): the party's hero
/// given is not taken, for mode 0 and for a mode that is none of the three.
#[test]
fn set_mode_0x006d1a50_chooses_no_hero_outside_the_save_and_load_modes() {
    use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE};
    for mode in [MODE_NONE, 3, -1] {
        let mut v = open_save_load(MODE_LOAD);
        v.hero = "Mahariel".into();
        let mut runs = 0;
        v.set_mode(mode, Some(party("Aeducan")), |_| runs += 1);
        assert_eq!(runs, 0);
        assert_eq!(v.hero, "Mahariel");
    }
}

/// Mode 0 (`TEST EAX, EAX` at 0x006D1AA2) clears the saves (ClearSaves 0x006D1AA8: open slot -1, list empty), runs
/// no hero choice or refresh, and keeps the hero and the hero list.
#[test]
fn set_mode_0x006d1a50_mode_0_clears_without_refreshing() {
    use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE};
    let mut v = open_save_load(MODE_LOAD);
    assert_eq!(set_mode_counting(&mut v, MODE_NONE).0, 0);
    assert!(v.files.is_empty());
    assert_eq!(v.open_slot, SaveView::CLEARED_SLOT);
    assert_eq!(v.hero, "Surana");
    assert_eq!(v.heroes.len(), 2);
    assert!(v.import_item_issues);
}

/// A mode neither 0, 1 nor 2 (0x006D1AA4 taken) only stores itself: no refresh, no clear, the list, open slot and
/// hero kept.
#[test]
fn set_mode_0x006d1a50_another_mode_only_stores_itself() {
    use crate::gui::panels::saves::MODE_SAVE;
    for mode in [3, -1, 100] {
        let mut v = open_save_load(MODE_SAVE);
        assert_eq!(set_mode_counting(&mut v, mode).0, 0);
        assert_eq!(v.mode, mode);
        assert_eq!(v.files.len(), 2);
        assert_eq!(v.open_slot, 3);
        assert_eq!(v.hero, "Surana");
    }
}

/// The mode is stored (0x006D1A65) before the refresh runs (0x006D1A91): RefreshSaves sees the new mode, not the
/// old.
#[test]
fn set_mode_0x006d1a50_the_refresh_sees_the_new_mode() {
    use crate::gui::panels::saves::{MODE_LOAD, MODE_SAVE};
    let mut v = open_save_load(MODE_SAVE);
    assert_eq!(set_mode_counting(&mut v, MODE_LOAD), (1, Some(MODE_LOAD)));
    let mut v = open_save_load(MODE_LOAD);
    assert_eq!(set_mode_counting(&mut v, MODE_SAVE), (1, Some(MODE_SAVE)));
}

/// `GUISaveLoad::Close` 0x0072DFB0 calls `SaveLoadProxy::SetMode` with 0 (`PUSH 0x0` at 0x0072DFC0, stored at
/// 0x006D1A65): the mode is 0 after, from the save mode and from the load mode. Mode 0 is SetMode's clear
/// (0x006D1AA4 not taken, `ClearSaves` 0x006CF4E0, `DestroyAll` at 0x006CF534), not its refresh: the save list is
/// empty after and none is made again. ClearSaves sets OpenSlot (+0x6C) to -1 (`PUSH -0x1` at 0x006CF4EC), whatever
/// free slot it named, and none where it named none (0). SetMode(0) runs neither ChooseHero nor RefreshSaves
/// (0x006D1A88-0x006D1A91 skipped) and ClearSaves writes the slot attributes and the list alone: the hero chosen,
/// the hero list and ImportItemIssues stay as they were. A close of a screen already closed changes nothing more.
#[test]
fn gui_save_load_close_0x0072dfb0_clears_the_saves_and_sets_the_mode_to_0() {
    use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE, MODE_SAVE, ModeEffect, mode_effect};
    assert_eq!(MODE_NONE, 0);
    assert_eq!(SaveView::CLEARED_SLOT, -1);
    assert_eq!(mode_effect(MODE_NONE), ModeEffect::Clear);
    for mode in [MODE_SAVE, MODE_LOAD] {
        for open_slot in [3, 0, 500] {
            let mut v = open_save_load(mode);
            v.open_slot = open_slot;
            for close in ["once", "twice"] {
                v.gui_save_load_close();
                let case = format!("mode {mode}, slot {open_slot}, closed {close}");
                assert_eq!(v.mode, MODE_NONE, "{case}");
                assert!(v.files.is_empty(), "{case}");
                assert_eq!(v.open_slot, SaveView::CLEARED_SLOT, "{case}");
                assert_eq!(v.hero, "Surana", "{case}");
                assert_eq!(
                    v.heroes.iter().map(|h| h.folder.as_str()).collect::<Vec<_>>(),
                    ["Surana", "Tabris"],
                    "{case}"
                );
                assert!(v.import_item_issues, "{case}");
            }
        }
    }
}

/// `SaveLoadProxy::ClearSaves` 0x006CF4E0 on its own, as SetMode calls it once the mode is stored (0x006D1AA8): it
/// does not write the mode (+0xAC), only the open slot and the list.
#[test]
fn clear_saves_0x006cf4e0_leaves_the_mode_to_its_caller() {
    let mut v = open_save_load(crate::gui::panels::saves::MODE_LOAD);
    v.clear_saves();
    assert_eq!(v.mode, crate::gui::panels::saves::MODE_LOAD);
    assert!(v.files.is_empty());
    assert_eq!(v.open_slot, SaveView::CLEARED_SLOT);
    assert_eq!(v.hero, "Surana");
    assert_eq!(v.heroes.len(), 2);
}

/// The mode message's handler 0x006D1C40 on `v` with no party, counting the refresh's runs and the mode that sees.
fn mode_message_counting(v: &mut SaveView, mode: i32) -> (bool, u32, Option<i32>) {
    let mut runs = 0;
    let mut seen = None;
    let handled = v.handle_message_set_save_load_mode_message(mode, None, |s| {
        runs += 1;
        seen = Some(s.mode);
    });
    (handled, runs, seen)
}

/// The message's mode (+4, 0x006D1C44) is what SetMode stores (0x006D1C48, 0x006D1A65), whatever its value.
#[test]
fn handle_message_set_save_load_mode_message_0x006d1c40_stores_the_messages_mode() {
    use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE, MODE_SAVE};
    for from in [MODE_NONE, MODE_SAVE, MODE_LOAD] {
        for mode in [MODE_NONE, MODE_SAVE, MODE_LOAD, 3, -1] {
            let mut v = open_save_load(from);
            mode_message_counting(&mut v, mode);
            assert_eq!(v.mode, mode);
        }
    }
}

/// The save and load modes choose the hero (the party's, 0x006D1A8A) and then list the saves once (0x006D1A91), the
/// refresh seeing the new mode and the hero just chosen.
#[test]
fn handle_message_set_save_load_mode_message_0x006d1c40_save_and_load_choose_the_hero_and_refresh() {
    use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE, MODE_SAVE};
    for mode in [MODE_SAVE, MODE_LOAD] {
        let mut v = open_save_load(MODE_NONE);
        assert_eq!(mode_message_counting(&mut v, mode), (true, 1, Some(mode)));
        assert_eq!(v.hero, "Surana", "no party: the hero list's first");

        let mut v = open_save_load(MODE_NONE);
        let mut seen = Vec::new();
        v.handle_message_set_save_load_mode_message(mode, Some(party("Aeducan")), |s| {
            seen.push((s.mode, s.hero.clone()));
        });
        assert_eq!(seen, [(mode, "Aeducan".to_owned())]);
        assert_eq!(v.hero, "Aeducan");
    }
}

/// Mode 0 clears the saves (ClearSaves 0x006D1AA8): open slot -1, list empty, no refresh, the hero and hero list
/// kept.
#[test]
fn handle_message_set_save_load_mode_message_0x006d1c40_mode_0_clears_the_saves() {
    use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE};
    let mut v = open_save_load(MODE_LOAD);
    v.hero = "Mahariel".into();
    let mut runs = 0;
    v.handle_message_set_save_load_mode_message(MODE_NONE, Some(party("Aeducan")), |_| runs += 1);
    assert_eq!(runs, 0);
    assert!(v.files.is_empty());
    assert_eq!(v.open_slot, SaveView::CLEARED_SLOT);
    assert_eq!(v.hero, "Mahariel");
    assert_eq!(v.heroes.len(), 2);
}

/// Another mode is only stored: no hero chosen, no refresh, no clear.
#[test]
fn handle_message_set_save_load_mode_message_0x006d1c40_another_mode_changes_nothing_else() {
    use crate::gui::panels::saves::MODE_SAVE;
    for mode in [3, -1, 100] {
        let mut v = open_save_load(MODE_SAVE);
        v.hero = "Mahariel".into();
        let mut runs = 0;
        v.handle_message_set_save_load_mode_message(mode, Some(party("Aeducan")), |_| runs += 1);
        assert_eq!(runs, 0);
        assert_eq!(v.mode, mode);
        assert_eq!(v.files.len(), 2);
        assert_eq!(v.open_slot, 3);
        assert_eq!(v.hero, "Mahariel");
    }
}

/// The handler answers true (`MOV AL, 0x1` at 0x006D1C4D) whatever the mode, refreshed, cleared or only stored.
#[test]
fn handle_message_set_save_load_mode_message_0x006d1c40_is_always_handled() {
    use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE, MODE_SAVE};
    for mode in [MODE_NONE, MODE_SAVE, MODE_LOAD, 3, -1] {
        let mut v = open_save_load(MODE_LOAD);
        assert!(mode_message_counting(&mut v, mode).0);
    }
}
