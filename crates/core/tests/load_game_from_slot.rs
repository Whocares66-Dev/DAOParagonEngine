//! `CClientExoApp::LoadGameFromSlot` (0x005DA500): the box of a save that cannot be read and the record of the slot loaded.

use paragon_core::World;
use paragon_core::{LOAD_FAILED_TEXT, LoadedSlot, SlotLoad};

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
