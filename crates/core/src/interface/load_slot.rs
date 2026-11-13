//! `CClientExoApp::LoadGameFromSlot` (0x005DA500): what the app keeps of the save it loaded, and the box a save that cannot
//! be read shows.
//!
//! The function builds a `SaveGame` and has it read the slot (`SaveGame::LoadFromSlot`). A save that read gives its
//! campaign's name (`GetCampaignResource`); an empty name, which a failed read leaves, frees the `SaveGame`
//! and shows the box (`PopupData` text 0x5B697, its button's label 0x4F76B, its callback 0x00AEB32C's string, shown by
//! `DragonAgeGUISystem::ShowPopup` 0x00606BD0). A name that is there goes to `LoadModule`: a result of 0 is a
//! success, which records the character (+0x234), the slot (+0x250) and the kind (+0x254); any other result is a failure.
//! Both failures leave the character empty and the slot and kind 0 (the app keeps a `SaveGame` of its own at +0x14C: the
//! host's loaded game).
//!
//! The app's string at +0x218 (cleared on every outcome) has no reader in the world and is not kept.

use super::mode_effects::{FAIL_POPUP_BUTTON, FAIL_POPUP_EVENT};
use super::{Interface, Notice, Popup};

/// The string `LoadGameFromSlot` gives its box (`LocString::SetStringId` at 0x005DA5E8): TLK 0x5B697, "Unable to
/// open file. Your file may have been corrupted."; also the text of a bad save's failed load (`FailLoad` 0x006C5A60).
pub const LOAD_FAILED_TEXT: i32 = 0x5B697;

/// The save the app has loaded by slot: `CClientExoApp` +0x234 (the character's folder), +0x250 (the slot) and +0x254 (the
/// kind). Empty, 0 and 0 when none has, or after a load that failed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoadedSlot {
    pub character: String,
    pub slot: i32,
    pub kind: i32,
}

/// How a `LoadGameFromSlot` ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlotLoad {
    /// The save read and its module loaded (`LoadModule` 0): the character, slot and kind asked for.
    Loaded { character: String, slot: i32, kind: i32 },
    /// The save could not be read, or it names no campaign (0x005DA5D6 taken).
    Unreadable,
    /// The save read but its module did not load (`LoadModule` not 0, 0x005DA606 taken).
    ModuleFailed,
}

/// The box of a save that cannot be read: its text, and one button, labelled 0x4F76B, that sends `GUI.DialogBoxClosed`
/// (the callback string `FailLoad` gives its box too). It has no popups.gda row, no owner and no input field.
pub fn failed_popup() -> Popup {
    Popup {
        message: LOAD_FAILED_TEXT,
        kind: 0,
        owner: crate::vm::value::OBJECT_INVALID,
        input: false,
        default_input: 0,
        notice: Some(Notice {
            label: FAIL_POPUP_BUTTON as i32,
            callback: FAIL_POPUP_EVENT.to_owned(),
        }),
    }
}

impl Interface {
    /// The end of a `LoadGameFromSlot` (0x005DA500): a success records the character, slot and kind (0x005DA655 to
    /// 0x005DA668); an unreadable save asks for the box (the GUI system, when there is one, shows it: the host's popup
    /// gate refuses it while another is up, as `ShowPopup` does) and both failures reset the record (0x005DA747 to 0x005DA761).
    pub fn load_game_from_slot(&mut self, result: SlotLoad) {
        match result {
            SlotLoad::Loaded { character, slot, kind } => self.loaded_slot = LoadedSlot { character, slot, kind },
            SlotLoad::Unreadable => {
                self.popups.push(failed_popup());
                self.loaded_slot = LoadedSlot::default();
            }
            SlotLoad::ModuleFailed => self.loaded_slot = LoadedSlot::default(),
        }
    }
}

#[cfg(test)]
// `CClientExoApp::LoadGameFromSlot` (0x005DA500): the box of a save that cannot be read and the record of the slot loaded.
mod load_game_from_slot_tests {
    use crate::World;
    use crate::{LOAD_FAILED_TEXT, LoadedSlot, SlotLoad};

    /// 0x005DA5D6 taken: an unreadable save asks for the box with TLK 0x5B697 and resets the record (0x005DA747 to 0x005DA761).
    #[test]
    fn load_game_from_slot_unreadable_shows_the_box_and_resets_the_slot() {
        let mut w = World::default();
        w.interface.load_game_from_slot(SlotLoad::Loaded {
            character: "Hero".into(),
            slot: 4,
            kind: 1,
        });
        w.interface.load_game_from_slot(SlotLoad::Unreadable);
        assert_eq!(w.interface.loaded_slot, LoadedSlot::default());
        let [popup] = w.interface.popups.as_slice() else {
            panic!("one box asked for");
        };
        assert_eq!(popup.message, LOAD_FAILED_TEXT);
        assert_eq!(LOAD_FAILED_TEXT, 0x5B697);
        let button = popup.notice.as_ref().expect("its one button");
        assert_eq!(button.label, 0x4F76B);
        assert_eq!(button.callback, "GUI.DialogBoxClosed");
    }

    /// 0x005DA606 taken: a module that fails to load resets the record and shows no box.
    #[test]
    fn load_game_from_slot_module_failure_resets_without_a_box() {
        let mut w = World::default();
        w.interface.load_game_from_slot(SlotLoad::Loaded {
            character: "Hero".into(),
            slot: 4,
            kind: 1,
        });
        w.interface.load_game_from_slot(SlotLoad::ModuleFailed);
        assert_eq!(w.interface.loaded_slot, LoadedSlot::default());
        assert!(w.interface.popups.is_empty());
    }

    /// 0x005DA655 to 0x005DA668: a success records the character, slot and kind (+0x234, +0x250, +0x254).
    #[test]
    fn load_game_from_slot_success_records_character_slot_and_kind() {
        let mut w = World::default();
        w.interface.load_game_from_slot(SlotLoad::Loaded {
            character: "Hero".into(),
            slot: 4,
            kind: 1,
        });
        assert_eq!(
            w.interface.loaded_slot,
            LoadedSlot {
                character: "Hero".into(),
                slot: 4,
                kind: 1
            }
        );
        assert!(w.interface.popups.is_empty());
    }
}
