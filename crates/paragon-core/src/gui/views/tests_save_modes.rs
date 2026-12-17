use super::super::SaveView;
use super::{open_save_load, party};

/// SetMode 0x006D1A50 stores the mode before choosing a hero and refreshing in modes 1 and 2.
/// Mode 0 clears the files. The message handler 0x006D1C40 forwards the mode and always returns true.
#[test]
fn save_load_modes_apply_the_same_effects_directly_and_by_message() {
    for from in [0, 1, 2] {
        for (mode, refresh, files, slot) in [
            (0, false, 0, -1),
            (1, true, 2, 3),
            (2, true, 2, 3),
            (3, false, 2, 3),
            (-1, false, 2, 3),
            (7, false, 2, 3),
            (100, false, 2, 3),
        ] {
            for by_message in [false, true] {
                for (party_hero, chosen) in [(None, "Surana"), (Some(party("Aeducan")), "Aeducan")] {
                    let mut v = open_save_load(from);
                    v.hero = "Mahariel".into();
                    let case = format!("{from} to {mode}, message={by_message}, choice={chosen}");
                    let mut seen = Vec::new();
                    let record = |s: &mut SaveView| seen.push((s.mode, s.hero.clone()));
                    if by_message {
                        assert!(
                            v.handle_message_set_save_load_mode_message(mode, party_hero, record),
                            "{case}"
                        );
                    } else {
                        v.set_mode(mode, party_hero, record);
                    }
                    assert_eq!(v.mode, mode, "{case}");
                    if refresh {
                        assert_eq!(seen, [(mode, chosen.to_owned())], "{case}");
                        assert_eq!(v.hero, chosen, "{case}");
                    } else {
                        assert!(seen.is_empty(), "{case}");
                        assert_eq!(v.hero, "Mahariel", "{case}");
                    }
                    assert_eq!((v.files.len(), v.open_slot), (files, slot), "{case}");
                    assert_eq!(v.heroes.len(), 2, "{case}");
                    assert!(v.import_item_issues, "{case}");
                }
            }
        }
    }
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
    use crate::gui::panels::saves::{MODE_LOAD, MODE_SAVE};
    for mode in [MODE_SAVE, MODE_LOAD] {
        for open_slot in [3, 0, 500] {
            let mut v = open_save_load(mode);
            v.open_slot = open_slot;
            for close in ["once", "twice"] {
                v.gui_save_load_close();
                let case = format!("mode {mode}, slot {open_slot}, closed {close}");
                assert_eq!(v.mode, 0, "{case}");
                assert!(v.files.is_empty(), "{case}");
                assert_eq!(v.open_slot, -1, "{case}");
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
    assert_eq!(v.open_slot, -1);
    assert_eq!(v.hero, "Surana");
    assert_eq!(v.heroes.len(), 2);
}
