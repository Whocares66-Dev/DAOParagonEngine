use super::*;
use crate::bindings::Remapping;
use crate::bindings::tests::{F1, J};

/// `AddAction` (0x00894530): an action just added holds no key in either slot until one is set (`GetAction`
/// 0x00894630 adds an unknown name through it with no keys).
#[test]
fn add_action_0x00894530_starts_an_action_with_no_keys() {
    let keys = ActionKeys::default();
    for action in Action::ALL {
        for slot in 0..2 {
            assert_eq!(keys.get(action, slot), InputWord::NONE, "{} {slot}", action.name());
        }
    }
}

/// Fixture: one keymap.gda row, its label and its key's text as the table writes it.
fn keymap_row(label: &str, key: InputWord) -> (String, String) {
    (label.to_owned(), ini_text(key))
}

/// `ResetKeys` 0x006EA9F0 clears every key (0x006EAA36) and sets the defaults (0x006EAA3B): with no keymap rows
/// each slot holds its default, and a key set before is gone.
#[test]
fn reset_keys_0x006ea9f0_starts_from_the_defaults() {
    let mut keys = ActionKeys::default();
    keys.set_key(Action::ToggleJournal, 1, InputWord::key(0x2C));
    keys.reset(Vec::new());
    let mut defaults = ActionKeys::default();
    defaults.set_default_key_bindings();
    for action in Action::ALL {
        for slot in 0..2 {
            assert_eq!(keys.get(action, slot), defaults.get(action, slot), "{action:?} {slot}");
        }
    }
    assert_eq!(keys.get(Action::ToggleJournal, 1), InputWord::NONE);
}

/// `ResetKeys` 0x006EA9F0: a row's action is its label less the last two characters (0x006EABC4), its key the row's
/// text as `Parse` 0x008823C0 reads it (0x006EABF5), modifiers and all.
#[test]
fn reset_keys_0x006ea9f0_reads_the_action_from_the_label_and_the_key_from_the_text() {
    let mut keys = ActionKeys::default();
    keys.reset(vec![
        ("ToggleMap_0".to_owned(), "Keyboard::Button_F9".to_owned()),
        keymap_row("ToggleJournal_0", InputWord::key(0x57).with(Modifiers::SHIFT)),
    ]);
    let f9 = parse("Keyboard::Button_F9");
    assert!(!f9.is_none(), "the fixture's text names a key");
    assert_eq!(keys.get(Action::ToggleMap, 0), f9);
    assert_eq!(
        keys.get(Action::ToggleJournal, 0),
        InputWord::key(0x57).with(Modifiers::SHIFT)
    );
}

/// `ResetKeys` 0x006EA9F0: a row's slot is 0 for a `_0` suffix and 1 for any other (0x006EABDC, 0x006EABE1).
#[test]
fn reset_keys_0x006ea9f0_takes_slot_0_for_a_0_suffix_and_slot_1_for_any_other() {
    let f9 = InputWord::key(0x43);
    let f10 = InputWord::key(0x44);
    let f11 = InputWord::key(0x57);
    let mut keys = ActionKeys::default();
    keys.reset(vec![
        keymap_row("ToggleMap_0", f9),
        keymap_row("ToggleMap_1", f10),
        keymap_row("ToggleJournal_x", f11),
    ]);
    assert_eq!(keys.get(Action::ToggleMap, 0), f9);
    assert_eq!(keys.get(Action::ToggleMap, 1), f10);
    assert_eq!(keys.get(Action::ToggleJournal, 1), f11);
    assert_eq!(
        keys.get(Action::ToggleJournal, 0),
        InputWord::key(J),
        "slot 0 keeps its default"
    );
}

/// `ResetKeys` 0x006EA9F0 sets the rows in table order through `SetKey` 0x00894CC0 with no report (0x006EABCB,
/// 0x006EAC00): a row's key is taken from the default's holder and from an earlier row's, and a key the action's
/// mappings refuse (`IsKeyValid` 0x00893840) leaves the slot as it was.
#[test]
fn reset_keys_0x006ea9f0_sets_the_rows_in_order_through_set_key() {
    let f9 = InputWord::key(0x43);
    let movement = InputWord::mouse(mouse::MOVE_X);
    assert!(
        !parse(&ini_text(movement)).is_none(),
        "the fixture's movement has a name"
    );
    let mut keys = ActionKeys::default();
    keys.reset(vec![
        keymap_row("ToggleMap_0", InputWord::key(J)),
        keymap_row("ToggleMap_1", f9),
        keymap_row("ToggleJournal_1", f9),
        keymap_row("ToggleJournal_0", movement),
    ]);
    assert_eq!(keys.get(Action::ToggleMap, 0), InputWord::key(J));
    assert_eq!(
        keys.get(Action::ToggleJournal, 0),
        InputWord::NONE,
        "its default went to the map's row, and the movement is refused"
    );
    assert_eq!(
        keys.get(Action::ToggleMap, 1),
        InputWord::NONE,
        "taken by the later row"
    );
    assert_eq!(keys.get(Action::ToggleJournal, 1), f9);
    let mut refused = ActionKeys::default();
    refused.reset(vec![keymap_row("ToggleJournal_0", movement)]);
    assert_eq!(
        refused.get(Action::ToggleJournal, 0),
        InputWord::key(J),
        "a refused key leaves the default"
    );
}

/// `ResetKeys` 0x006EA9F0 passes over a row whose name, the label less its last two characters, is
/// `TeleportPlayer--DEBUG` (0x006EAB70): its key is not taken from the action holding it.
#[test]
fn reset_keys_0x006ea9f0_passes_over_the_debug_teleport_rows() {
    let mut keys = ActionKeys::default();
    keys.reset(vec![
        keymap_row(&format!("{DEBUG_TELEPORT_LABEL}_0"), InputWord::key(J)),
        keymap_row(&format!("{DEBUG_TELEPORT_LABEL}_1"), InputWord::key(F1)),
    ]);
    assert_eq!(keys.get(Action::ToggleJournal, 0), InputWord::key(J));
    assert_eq!(keys.get(Action::SelectPartyMember1, 0), InputWord::key(F1));
}

/// `ResetKeys` 0x006EA9F0: a row whose text names no key sets no key in its slot (`Parse` gives none, which
/// `SetKey` 0x00894CC0 takes), clearing the default there.
#[test]
fn reset_keys_0x006ea9f0_clears_a_slot_for_a_row_with_no_key() {
    let mut keys = ActionKeys::default();
    keys.reset(vec![("ToggleJournal_0".to_owned(), String::new())]);
    assert_eq!(keys.get(Action::ToggleJournal, 0), InputWord::NONE);
    assert_eq!(
        keys.get(Action::ToggleMap, 0),
        InputWord::key(0x32),
        "the other defaults stay"
    );
}

/// `ResetKeys` 0x006EA9F0 runs `SetPerformActionKeys` after the rows (0x006EAC6A): a row giving right-click or
/// Shift+right-click to another action loses it to the perform actions.
#[test]
fn reset_keys_0x006ea9f0_gives_the_perform_keys_back_after_the_rows() {
    let right = InputWord::mouse(mouse::RIGHT);
    let mut keys = ActionKeys::default();
    keys.reset(vec![
        keymap_row("ToggleJournal_1", right),
        keymap_row("ToggleMap_1", right.with(Modifiers::SHIFT)),
    ]);
    assert_eq!(keys.get(Action::ToggleJournal, 1), InputWord::NONE);
    assert_eq!(keys.get(Action::ToggleMap, 1), InputWord::NONE);
    assert_eq!(keys.get(Action::PerformPrimaryAction, 0), right);
    assert_eq!(
        keys.get(Action::PerformSecondaryAction, 0),
        right.with(Modifiers::SHIFT)
    );
}

/// `Input::SetDefaultKeyBindings` 0x006E9510, which `ResetKeys` runs with no keymap rows too. A keyboard default is
/// `MakeKeyboard`'s word (0x00880570, 0x10000000 | modifiers | scancode), a mouse default `MakeMouse`'s
/// (0x00880590, 0x20000000 | code). The second-slot defaults (the `PUSH 1` at 0x006E987F, 0x006EA654, 0x006EA6B2,
/// 0x006EA828, 0x006EA889) sit beside their action's first; an action given no second default has none. It ends
/// with `Input::SetPerformActionKeys` 0x006E2FD0 (the CALL at 0x006EA8CC): `PerformPrimaryAction`'s first key is
/// the right button with no modifier (`SetKey` at 0x006E304D, slot 0), `PerformSecondaryAction`'s Shift with it
/// (`SetKey` at 0x006E30A8, slot 0). Each default goes through `SetKey` (0x00894CC0), which takes its key from any
/// holder: no key is held by two slots afterward.
#[test]
fn set_default_key_bindings_0x006e9510_sets_each_default_once() {
    use Action::*;

    let mut defaults = ActionKeys::default();
    defaults.set_default_key_bindings();
    let mut reset = ActionKeys::default();
    reset.reset(Vec::new());
    let shift = |word: InputWord| word.with(Modifiers::SHIFT);
    let right = InputWord::mouse(mouse::RIGHT);
    let rows = [
        (SelectPartyMember1, 0, InputWord::key(F1)),
        (SelectPartyMember1Inclusive, 0, shift(InputWord::key(F1))),
        (ToggleJournal, 0, InputWord::key(J)),
        (ToggleFullPartySelect, 1, InputWord(0x1020_001E)),
        (ToggleFullPartySelect, 0, InputWord(0x1000_000D)),
        (MoveCameraLeft, 1, InputWord(0x1010_001E)),
        (MoveCameraLeft, 0, InputWord(0x1000_001E)),
        (MoveCameraRight, 1, InputWord(0x1010_0020)),
        (MoveCameraRight, 0, InputWord(0x1000_0020)),
        (ZoomIn, 1, InputWord(0x1000_00D1)),
        (ZoomOut, 1, InputWord(0x1000_00C9)),
        (ToggleJournal, 1, InputWord::NONE),
        (PanCamera, 0, InputWord::mouse(mouse::MIDDLE)),
        (ZoomIn, 0, InputWord::mouse(mouse::WHEEL_UP)),
        (ZoomOut, 0, InputWord::mouse(mouse::WHEEL_DOWN)),
        (PerformPrimaryAction, 0, right),
        (PerformSecondaryAction, 0, shift(right)),
    ];
    for (action, slot, word) in rows {
        assert_eq!(defaults.get(action, slot), word, "{action:?} {slot}");
        assert_eq!(reset.get(action, slot), word, "{action:?} {slot}, reset");
    }
    let words = [
        InputWord::key(F1),
        shift(InputWord::key(F1)),
        InputWord::mouse(mouse::MIDDLE),
        right,
        shift(right),
    ];
    assert_eq!(
        words.map(|w| w.0),
        [0x1000_003B, 0x1010_003B, 0x2000_000E, 0x2000_000D, 0x2010_000D]
    );
    // Every keyboard and mouse default as the table has it, in its slot.
    for (action, key, slot) in DEFAULT_KEYS {
        assert_eq!(defaults.get(*action, *slot), *key, "{action:?} {slot}");
    }
    let mut seen = HashMap::new();
    for action in Action::ALL {
        for slot in 0..2 {
            let key = defaults.get(action, slot);
            if !key.is_none()
                && let Some(other) = seen.insert(key, (action, slot))
            {
                panic!("{key:?} held by {other:?} and {:?}", (action, slot));
            }
        }
    }
}

/// `Input::SetPerformActionKeys` 0x006E2FD0 after the keymap's rows (0x006EAC6A): each key is taken from whatever
/// slot the keymap gave it to (`SetKey`'s `TakeKey`, 0x00894D3E), even the other perform action's; it sets only
/// slot 0 (the `PUSH 0` at 0x006E3028 and 0x006E3083), so a second key the keymap gave either perform action stays.
#[test]
fn set_perform_action_keys_0x006e2fd0_takes_its_keys_from_the_keymaps_slots() {
    let right = InputWord::mouse(mouse::RIGHT);
    let shift_right = right.with(Modifiers::SHIFT);
    let mut keys = ActionKeys::default();
    keys.reset(vec![
        keymap_row("PerformSecondaryAction_1", right),
        keymap_row("PerformPrimaryAction_1", shift_right),
    ]);
    assert_eq!(keys.get(Action::PerformSecondaryAction, 1), InputWord::NONE);
    assert_eq!(keys.get(Action::PerformPrimaryAction, 1), InputWord::NONE);
    assert_eq!(keys.get(Action::PerformPrimaryAction, 0), right);
    assert_eq!(keys.get(Action::PerformSecondaryAction, 0), shift_right);
    // Each held once: no other action keeps a copy.
    for action in Action::ALL {
        for slot in 0..2 {
            let key = keys.get(action, slot);
            if key == right {
                assert_eq!((action, slot), (Action::PerformPrimaryAction, 0));
            }
            if key == shift_right {
                assert_eq!((action, slot), (Action::PerformSecondaryAction, 0));
            }
        }
    }
    let middle = InputWord::mouse(mouse::MIDDLE);
    let shift_middle = middle.with(Modifiers::SHIFT);
    let mut keys = ActionKeys::default();
    keys.reset(vec![
        keymap_row("PerformPrimaryAction_1", middle),
        keymap_row("PerformSecondaryAction_1", shift_middle),
    ]);
    assert_eq!(keys.get(Action::PerformPrimaryAction, 1), middle);
    assert_eq!(keys.get(Action::PerformSecondaryAction, 1), shift_middle);
}

/// `Input::SetDefaultKeyBindings` 0x006E9510 clears every key first (`ClearKeys`, the CALL at 0x006E9546): a key no
/// default gives back is gone.
#[test]
fn set_default_key_bindings_0x006e9510_clears_the_keys_first() {
    let mut keys = ActionKeys::default();
    let z = InputWord::key(0x2C);
    keys.set_key(Action::ToggleJournal, 1, z);
    keys.set_key(Action::QuickSave, 1, InputWord::key(0x58));
    keys.set_default_key_bindings();
    assert_eq!(keys.get(Action::ToggleJournal, 1), InputWord::NONE);
    assert_eq!(keys.get(Action::QuickSave, 1), InputWord::NONE);
    for action in Action::ALL {
        for slot in 0..2 {
            assert_ne!(keys.get(action, slot), z, "{action:?} {slot}");
        }
    }
}

/// `ResetKeys` 0x006EA9F0 runs the defaults (the CALL at 0x006EAA3B) before keymap.gda's rows: a row's key goes
/// over the default and takes it from the default's holder.
#[test]
fn reset_keys_puts_the_keymap_over_set_default_key_bindings() {
    let mut keys = ActionKeys::default();
    keys.reset(vec![keymap_row("ToggleMap_0", InputWord::key(J))]);
    assert_eq!(keys.get(Action::ToggleMap, 0), InputWord::key(J));
    assert_eq!(keys.get(Action::ToggleJournal, 0), InputWord::NONE);
    assert_eq!(keys.get(Action::SelectPartyMember1, 0), InputWord::key(F1));
}

/// `GroupedInputMappings::SetKey` 0x00894CC0: a key no action held reports "Key remapped" (0x00894E44); one another
/// action held is taken from it (`TakeKey` 0x00893BA0) and the report names that action (0x00894D98); one the same
/// action held in its other slot moves and reports "Key remapped" (the name compared with its own, 0x00894D8B).
#[test]
fn set_key_0x00894cc0_reports_the_action_that_lost_the_key() {
    let mut keys = ActionKeys::default();
    let f1 = InputWord::key(F1);
    assert_eq!(keys.set_key(Action::SelectPartyMember1, 0, f1), Some(Report::Remapped));
    assert_eq!(
        keys.set_key(Action::ToggleJournal, 0, f1),
        Some(Report::Cleared(Action::SelectPartyMember1))
    );
    assert_eq!(keys.get(Action::SelectPartyMember1, 0), InputWord::NONE);
    assert_eq!(keys.set_key(Action::ToggleJournal, 1, f1), Some(Report::Remapped));
    assert_eq!(
        keys.get(Action::ToggleJournal, 0),
        InputWord::NONE,
        "taken from its own first slot"
    );
    assert_eq!(keys.get(Action::ToggleJournal, 1), f1);
}

/// `SetKey` 0x00894CC0 refuses, changing nothing, a key `IsKeyValid` 0x00893840 refuses (the jump at 0x00894D30).
#[test]
fn set_key_0x00894cc0_refuses_a_key_the_action_does_not_take() {
    let mut keys = ActionKeys::default();
    let j = InputWord::key(J);
    assert_eq!(keys.set_key(Action::ToggleJournal, 0, j), Some(Report::Remapped));
    let movement = InputWord::mouse(mouse::MOVE_X);
    assert_eq!(keys.set_key(Action::ToggleJournal, 0, movement), None);
    assert_eq!(keys.get(Action::ToggleJournal, 0), j);
}

/// A refused key (0x00894D30) marks no slot changed: `SaveToConfig` 0x00895980 after it writes nothing.
#[test]
fn set_key_0x00894cc0_refusal_marks_nothing_changed() {
    let mut keys = ActionKeys::default();
    assert!(keys.set_key(Action::ToggleJournal, 0, InputWord::key(J)).is_some());
    let saved = keys.save_to_config("");
    assert_eq!(
        keys.set_key(Action::ToggleJournal, 1, InputWord::mouse(mouse::MOVE_X)),
        None
    );
    assert_eq!(keys.get(Action::ToggleJournal, 1), InputWord::NONE);
    assert_eq!(keys.save_to_config(&saved), saved, "nothing changed");
}

/// A key taken (0x00894D59): the given slot holds it and is marked changed (`GroupedInputs::SetKey` 0x00893A40),
/// the other slot is left; SetKey answers true (0x00894E9A).
#[test]
fn set_key_0x00894cc0_sets_the_slot_and_marks_it_changed() {
    let mut keys = ActionKeys::default();
    let (j, f1) = (InputWord::key(J), InputWord::key(F1));
    assert!(keys.set_key(Action::ToggleJournal, 0, f1).is_some());
    let saved = keys.save_to_config("");
    assert!(keys.set_key(Action::ToggleJournal, 1, j).is_some());
    assert_eq!(keys.get(Action::ToggleJournal, 1), j);
    assert_eq!(keys.get(Action::ToggleJournal, 0), f1);
    assert_eq!(
        keys.save_to_config(&saved),
        write_ini_value(&saved, INI_SECTION, "ToggleJournal_1", &ini_text(j)),
        "only the slot set is written"
    );
}

/// The report reaches `RemappingError` only through `HandleRawInput` 0x00894ED0, which asks for it (0x00894D5E): a
/// set key records it and ends the remapping; a refused key records nothing and leaves it waiting.
#[test]
fn set_key_0x00894cc0_report_goes_to_remapping_error_only_when_set() {
    let mut keys = ActionKeys::default();
    let f1 = InputWord::key(F1);
    assert!(keys.set_key(Action::SelectPartyMember1, 0, f1).is_some());
    let mut remap = Remapping::default();
    remap.enable(Action::ToggleJournal, 0);
    assert!(!remap.raw_input(&mut keys, InputWord::mouse(mouse::MOVE_X)));
    assert_eq!(remap.error, None);
    assert!(remap.is_on());
    assert!(remap.raw_input(&mut keys, f1));
    assert_eq!(remap.error, Some(Report::Cleared(Action::SelectPartyMember1)));
    assert!(!remap.is_on());
    assert_eq!(keys.get(Action::ToggleJournal, 0), f1);
    assert_eq!(keys.get(Action::SelectPartyMember1, 0), InputWord::NONE);
}

/// The report's text (0x00894E1E): the losing action's description, a space (0x00AF0CA4) and "cleared" (0x5EAB5);
/// else "Key remapped" (0x5EAB4).
#[test]
fn set_key_0x00894cc0_report_text() {
    let string = |id: u32| match id {
        KEY_REMAPPED_TEXT => "Key remapped".to_owned(),
        KEY_CLEARED_TEXT => "cleared".to_owned(),
        id if Some(id) == Action::ToggleJournal.description() => "Toggle Journal".to_owned(),
        _ => String::new(),
    };
    assert_eq!(Report::Remapped.text(string), "Key remapped");
    assert_eq!(
        Report::Cleared(Action::ToggleJournal).text(string),
        "Toggle Journal cleared"
    );
}

/// `SaveToConfig` 0x00895980 writes only the slots changed since `LoadFromConfig` 0x00895580 (which leaves set the
/// slots its file lacks), `(UNASSIGNED)` for no key, and clears the bits; what it writes reads back.
#[test]
fn save_to_config_0x00895980_writes_the_changed_slots() {
    // A file that lacks a slot leaves its bit set, so the save into it writes every other shown slot, none of them
    // bound; the slot the file had is left as the file has it.
    let file = "[Key Bindings]\nToggleJournal_0=Keyboard::Button_J\n";
    let mut keys = ActionKeys::default();
    keys.load_from_config(file);
    let alone = keys.save_to_config("");
    assert_eq!(
        ini_value(&alone, INI_SECTION, "ToggleJournal_0"),
        None,
        "the file had it"
    );
    assert_eq!(ini_value(&alone, INI_SECTION, "ToggleJournal_1"), Some(UNASSIGNED));
    let mut keys = ActionKeys::default();
    keys.load_from_config(file);
    let ini = keys.save_to_config(file);
    assert_eq!(
        ini_value(&ini, INI_SECTION, "ToggleJournal_0"),
        Some("Keyboard::Button_J"),
        "not written: the file had it"
    );
    assert_eq!(ini_value(&ini, INI_SECTION, "ToggleJournal_1"), Some(UNASSIGNED));
    assert_eq!(
        ini_value(&ini, INI_SECTION, "PerformPrimaryAction_0"),
        None,
        "given in code"
    );
    assert_eq!(keys.save_to_config(&ini), ini, "the bits were cleared");
    let f1 = InputWord::key(F1);
    keys.set_key(Action::ToggleJournal, 1, f1);
    let written = keys.save_to_config(&ini);
    assert_eq!(
        ini_value(&written, INI_SECTION, "ToggleJournal_1"),
        Some("Keyboard::Button_F1")
    );
    assert_eq!(
        ini_value(&written, INI_SECTION, "SwapWeaponSets_0"),
        Some(UNASSIGNED),
        "left as it was"
    );
    let mut read = ActionKeys::default();
    read.load_from_config(&written);
    assert_eq!(read.get(Action::ToggleJournal, 1), f1);
    assert_eq!(
        read.save_to_config(&written),
        written,
        "nothing the file lacks, nothing changed"
    );
}

/// `TakeKey` 0x00893BA0: no key (the word 0, the test at 0x00893BF4) takes nothing: setting a slot to none leaves
/// every other action's key, and marks only that slot changed; the report names no action.
#[test]
fn take_key_0x00893ba0_no_key_takes_nothing() {
    let mut keys = ActionKeys::default();
    let j = InputWord::key(J);
    assert!(keys.set_key(Action::SwapWeaponSets, 0, j).is_some());
    let cleared = keys.save_to_config("");
    assert_eq!(
        keys.set_key(Action::ToggleJournal, 0, InputWord::NONE),
        Some(Report::Remapped)
    );
    assert_eq!(keys.get(Action::SwapWeaponSets, 0), j);
    let written = keys.save_to_config(&cleared);
    assert_eq!(ini_value(&written, INI_SECTION, "ToggleJournal_0"), Some(UNASSIGNED));
    assert_eq!(
        written,
        write_ini_value(&cleared, INI_SECTION, "ToggleJournal_0", UNASSIGNED),
        "nothing else written"
    );
}

/// `TakeKey` 0x00893BA0: the key is set to none in whichever action's slot held it (0x00893CB2), the second slot as
/// well as the first, and the action that lost it is answered (0x00893CF2).
#[test]
fn take_key_0x00893ba0_takes_the_key_from_the_slot_that_held_it() {
    let j = InputWord::key(J);
    for slot in 0..2 {
        let mut keys = ActionKeys::default();
        assert!(keys.set_key(Action::SwapWeaponSets, slot, j).is_some());
        assert_eq!(
            keys.set_key(Action::ToggleJournal, 0, j),
            Some(Report::Cleared(Action::SwapWeaponSets)),
            "slot {slot}"
        );
        assert_eq!(keys.get(Action::SwapWeaponSets, slot), InputWord::NONE, "slot {slot}");
        assert_eq!(keys.get(Action::ToggleJournal, 0), j);
    }
}

/// `TakeKey` 0x00893BA0: only a slot holding the very word is taken (the whole word compared at 0x00893C7B): the
/// same key with other modifiers, and another key, stay.
#[test]
fn take_key_0x00893ba0_leaves_other_words() {
    let mut keys = ActionKeys::default();
    let j = InputWord::key(J);
    let shift_j = j.with(Modifiers::SHIFT);
    let f1 = InputWord::key(F1);
    assert!(keys.set_key(Action::SwapWeaponSets, 0, shift_j).is_some());
    assert!(keys.set_key(Action::SwapWeaponSets, 1, f1).is_some());
    assert_eq!(keys.set_key(Action::ToggleJournal, 0, j), Some(Report::Remapped));
    assert_eq!(keys.get(Action::SwapWeaponSets, 0), shift_j);
    assert_eq!(keys.get(Action::SwapWeaponSets, 1), f1);
}

/// `TakeKey` 0x00893BA0: a slot the key is taken from is marked changed (`GroupedInputs::SetKey` 0x00893A40, +0x138
/// `|= 1 << slot`), so `SaveToConfig` 0x00895980 writes it unassigned; the slot it was not taken from is not
/// written.
#[test]
fn take_key_0x00893ba0_marks_the_taken_slot_changed() {
    let mut keys = ActionKeys::default();
    let j = InputWord::key(J);
    let f1 = InputWord::key(F1);
    assert!(keys.set_key(Action::SwapWeaponSets, 0, f1).is_some());
    assert!(keys.set_key(Action::SwapWeaponSets, 1, j).is_some());
    let cleared = keys.save_to_config("");
    assert!(keys.set_key(Action::ToggleJournal, 0, j).is_some());
    let written = keys.save_to_config(&cleared);
    assert_eq!(ini_value(&written, INI_SECTION, "SwapWeaponSets_1"), Some(UNASSIGNED));
    assert_eq!(
        ini_value(&written, INI_SECTION, "SwapWeaponSets_0"),
        ini_value(&cleared, INI_SECTION, "SwapWeaponSets_0"),
        "not taken, not written again"
    );
    assert_eq!(
        ini_value(&written, INI_SECTION, "ToggleJournal_0"),
        Some("Keyboard::Button_J")
    );
}

/// `TakeKey` 0x00893BA0: the answer is the action that held the key (`GetName`, 0x00893CF2), or the empty name when
/// none did; `LoadFromConfig` 0x00895580 takes the file's key from its holder the same way.
#[test]
fn take_key_0x00893ba0_answers_the_action_that_held_it() {
    let mut keys = ActionKeys::default();
    let j = InputWord::key(J);
    assert_eq!(
        keys.set_key(Action::SwapWeaponSets, 0, j),
        Some(Report::Remapped),
        "no holder"
    );
    assert_eq!(
        keys.set_key(Action::ToggleJournal, 1, j),
        Some(Report::Cleared(Action::SwapWeaponSets))
    );
    keys.load_from_config("[Key Bindings]\nSwapWeaponSets_1=Keyboard::Button_J\n");
    assert_eq!(keys.get(Action::ToggleJournal, 1), InputWord::NONE);
    assert_eq!(keys.get(Action::SwapWeaponSets, 1), j);
}

/// `SaveToConfig` 0x00895980: a set bit 0 (0x00895AD0) writes `<Action>_0` and bit 1 (0x00895BB8) `<Action>_1`, in
/// "Key Bindings" (`WriteIniString` at 0x00895B6A and 0x00895C54).
#[test]
fn save_to_config_0x00895980_writes_each_changed_slot_under_its_label() {
    let mut keys = ActionKeys::default();
    assert!(keys.set_key(Action::ToggleJournal, 0, InputWord::key(F1)).is_some());
    assert!(keys.set_key(Action::SwapWeaponSets, 1, InputWord::key(J)).is_some());
    let saved = keys.save_to_config("");
    assert_eq!(
        ini_value(&saved, INI_SECTION, "ToggleJournal_0"),
        Some("Keyboard::Button_F1")
    );
    assert_eq!(
        ini_value(&saved, INI_SECTION, "SwapWeaponSets_1"),
        Some("Keyboard::Button_J")
    );
    assert_eq!(ini_value(&saved, INI_SECTION, "ToggleJournal_1"), None, "not changed");
    assert_eq!(ini_value(&saved, INI_SECTION, "SwapWeaponSets_0"), None, "not changed");
}

/// `SaveToConfig` 0x00895980: a slot whose bit is clear is not written; the file's value stays as it was.
#[test]
fn save_to_config_0x00895980_leaves_an_unchanged_slot_as_the_file_has_it() {
    let mut keys = ActionKeys::default();
    assert!(keys.set_key(Action::ToggleJournal, 0, InputWord::key(F1)).is_some());
    let file = "[Key Bindings]\nToggleJournal_1=Keyboard::Button_J\n";
    let saved = keys.save_to_config(file);
    assert_eq!(
        ini_value(&saved, INI_SECTION, "ToggleJournal_1"),
        Some("Keyboard::Button_J")
    );
    assert_eq!(
        ini_value(&saved, INI_SECTION, "ToggleJournal_0"),
        Some("Keyboard::Button_F1")
    );
}

/// `SaveToConfig` 0x00895980: the text written is `InputWord::ToIniText` 0x0088E560's: the modifiers as `Shift + `,
/// `Alt + `, `Control + ` in that order, then the key's name; it reads back as the key.
#[test]
fn save_to_config_0x00895980_writes_the_keys_ini_text() {
    let key = InputWord::key(F1).with(Modifiers::CTRL | Modifiers::ALT | Modifiers::SHIFT);
    let mut keys = ActionKeys::default();
    assert!(keys.set_key(Action::ToggleJournal, 0, key).is_some());
    let saved = keys.save_to_config("");
    assert_eq!(
        ini_value(&saved, INI_SECTION, "ToggleJournal_0"),
        Some("Shift + Alt + Control + Keyboard::Button_F1")
    );
    let mut read = ActionKeys::default();
    read.load_from_config(&saved);
    assert_eq!(read.get(Action::ToggleJournal, 0), key);
}

/// `SaveToConfig` 0x00895980: a slot with no key is written as [`UNASSIGNED`] (`ToIniText` empty, `WriteIniString`
/// 0x004E1CD0 writing the literal at 0x00BF4890 for it), over the file's key.
#[test]
fn save_to_config_0x00895980_writes_no_key_as_unassigned() {
    let mut keys = ActionKeys::default();
    assert!(keys.set_key(Action::ToggleJournal, 0, InputWord::NONE).is_some());
    let file = "[Key Bindings]\nToggleJournal_0=Keyboard::Button_J\n";
    let saved = keys.save_to_config(file);
    assert_eq!(ini_value(&saved, INI_SECTION, "ToggleJournal_0"), Some(UNASSIGNED));
}

/// `SaveToConfig` 0x00895980: each shown action's bits are cleared after its write (0x00895CC3), so a second save
/// with nothing changed writes nothing.
#[test]
fn save_to_config_0x00895980_clears_the_bits_it_wrote() {
    let mut keys = ActionKeys::default();
    assert!(keys.set_key(Action::ToggleJournal, 0, InputWord::key(F1)).is_some());
    let saved = keys.save_to_config("");
    assert_eq!(keys.save_to_config(""), "", "nothing changed since");
    assert_eq!(keys.save_to_config(&saved), saved);
}

/// `SaveToConfig` 0x00895980: the actions given in code (+0x119, the test at 0x00895A30) are never written,
/// whatever their keys.
#[test]
fn save_to_config_0x00895980_never_writes_the_actions_given_in_code() {
    let mut keys = ActionKeys::default();
    keys.set_default_key_bindings();
    assert_ne!(
        keys.get(Action::PerformPrimaryAction, 0),
        InputWord::NONE,
        "set in code"
    );
    let saved = keys.save_to_config("");
    for action in [Action::PerformPrimaryAction, Action::PerformSecondaryAction] {
        for slot in 0..2 {
            let label = format!("{}_{slot}", action.name());
            assert_eq!(ini_value(&saved, INI_SECTION, &label), None, "{label}");
        }
    }
    assert!(
        ini_value(&saved, INI_SECTION, "ToggleJournal_1").is_some(),
        "a shown slot is"
    );
}

/// `SaveToConfig` 0x00895980 through `WritePrivateProfileStringW`: a written key replaces its line, and the file's
/// other keys and sections stay as they were.
#[test]
fn save_to_config_0x00895980_keeps_the_rest_of_the_file() {
    let mut keys = ActionKeys::default();
    assert!(keys.set_key(Action::ToggleJournal, 0, InputWord::key(F1)).is_some());
    let file = "[Other]\nToggleJournal_0=x\n[Key Bindings]\nToggleJournal_0=Keyboard::Button_J\nSomething=y\n";
    let saved = keys.save_to_config(file);
    assert_eq!(
        ini_value(&saved, INI_SECTION, "ToggleJournal_0"),
        Some("Keyboard::Button_F1")
    );
    assert_eq!(ini_value(&saved, INI_SECTION, "Something"), Some("y"));
    assert_eq!(ini_value(&saved, "Other", "ToggleJournal_0"), Some("x"));
    assert_eq!(saved.matches("ToggleJournal_0=").count(), 2, "replaced, not added");
}

/// The fixtures' keys, each a name the tables know.
fn ini_keys() -> [InputWord; 3] {
    let keys = ["Keyboard::Button_F1", "Keyboard::Button_F2", "Keyboard::Button_F3"].map(parse);
    assert!(keys.iter().all(|k| !k.is_none()), "the fixture's keys parse");
    keys
}

/// `LoadFromConfig` 0x00895580: `<Action>_0` is slot 0's key and `<Action>_1` slot 1's, in "Key Bindings"
/// (`GroupedInputs::SetKey` at 0x00895783 and 0x008958AA).
#[test]
fn load_from_config_0x00895580_reads_each_slot_under_its_label() {
    let [f1, f2, _] = ini_keys();
    let mut keys = ActionKeys::default();
    keys.load_from_config("[Key Bindings]\nToggleJournal_0=Keyboard::Button_F1\nToggleJournal_1=Keyboard::Button_F2\n");
    assert_eq!(keys.get(Action::ToggleJournal, 0), f1);
    assert_eq!(keys.get(Action::ToggleJournal, 1), f2);
    let mut other = ActionKeys::default();
    other.load_from_config("[Other]\nToggleJournal_0=Keyboard::Button_F1\n");
    assert_eq!(other.get(Action::ToggleJournal, 0), InputWord::NONE, "another section");
}

/// `LoadFromConfig` 0x00895580: the actions given in code (+0x119, the test at 0x00895620) are passed over, their
/// keys left and the file's key not taken from its holder.
#[test]
fn load_from_config_0x00895580_passes_over_the_actions_given_in_code() {
    let [f1, _, _] = ini_keys();
    let mut keys = ActionKeys::default();
    assert!(keys.set_key(Action::SwapWeaponSets, 0, f1).is_some());
    keys.load_from_config("[Key Bindings]\nPerformPrimaryAction_0=Keyboard::Button_F1\n");
    assert_eq!(keys.get(Action::PerformPrimaryAction, 0), InputWord::NONE);
    assert_eq!(keys.get(Action::SwapWeaponSets, 0), f1, "not taken");
}

/// `LoadFromConfig` 0x00895580: a slot whose entry is absent or empty (`ReadIniString` 0x004E1BF0 false for a zero
/// length) keeps its key, and stays marked changed.
#[test]
fn load_from_config_0x00895580_keeps_a_slot_the_file_lacks() {
    let [f1, f2, _] = ini_keys();
    let mut keys = ActionKeys::default();
    assert!(keys.set_key(Action::ToggleJournal, 0, f1).is_some());
    assert!(keys.set_key(Action::ToggleJournal, 1, f2).is_some());
    keys.load_from_config("[Key Bindings]\nToggleJournal_0=\n");
    assert_eq!(keys.get(Action::ToggleJournal, 0), f1, "empty");
    assert_eq!(keys.get(Action::ToggleJournal, 1), f2, "absent");
    let saved = keys.save_to_config("");
    assert_eq!(
        ini_value(&saved, INI_SECTION, "ToggleJournal_0"),
        Some("Keyboard::Button_F1")
    );
    assert_eq!(
        ini_value(&saved, INI_SECTION, "ToggleJournal_1"),
        Some("Keyboard::Button_F2")
    );
}

/// `LoadFromConfig` 0x00895580: `(UNASSIGNED)` reads as the empty text (`ReadIniString` 0x004E1C8B) but is present:
/// the slot gets no key, and its changed bit is clear.
#[test]
fn load_from_config_0x00895580_reads_unassigned_as_no_key() {
    let [f1, _, _] = ini_keys();
    let mut keys = ActionKeys::default();
    assert!(keys.set_key(Action::ToggleJournal, 0, f1).is_some());
    keys.load_from_config(&format!("[Key Bindings]\nToggleJournal_0={UNASSIGNED}\n"));
    assert_eq!(keys.get(Action::ToggleJournal, 0), InputWord::NONE);
    let saved = keys.save_to_config("");
    assert_eq!(
        ini_value(&saved, INI_SECTION, "ToggleJournal_0"),
        None,
        "the file had it"
    );
    assert_eq!(ini_value(&saved, INI_SECTION, "ToggleJournal_1"), Some(UNASSIGNED));
}

/// `LoadFromConfig` 0x00895580: the file's key is taken from every action that held it (`TakeKey` at 0x0089573A and
/// 0x00895863) before it is set.
#[test]
fn load_from_config_0x00895580_takes_the_key_from_its_holder() {
    let [f1, f2, _] = ini_keys();
    let mut keys = ActionKeys::default();
    assert!(keys.set_key(Action::ToggleMap, 1, f1).is_some());
    assert!(keys.set_key(Action::SwapWeaponSets, 0, f2).is_some());
    keys.load_from_config("[Key Bindings]\nToggleJournal_0=Keyboard::Button_F1\nToggleJournal_1=Keyboard::Button_F2\n");
    assert_eq!(keys.get(Action::ToggleMap, 1), InputWord::NONE);
    assert_eq!(keys.get(Action::SwapWeaponSets, 0), InputWord::NONE);
    assert_eq!(keys.get(Action::ToggleJournal, 0), f1);
    assert_eq!(keys.get(Action::ToggleJournal, 1), f2);
}

/// `LoadFromConfig` 0x00895580: each shown action's changed bits are set to the slots the file lacks (0x0089578A,
/// 0x008958B1, stored at 0x008958DF), not ORed: a slot changed before and read from the file is no longer changed.
#[test]
fn load_from_config_0x00895580_marks_changed_only_the_slots_the_file_lacks() {
    let [f1, f2, _] = ini_keys();
    let mut keys = ActionKeys::default();
    assert!(keys.set_key(Action::ToggleJournal, 0, f1).is_some());
    assert!(keys.set_key(Action::ToggleJournal, 1, f2).is_some());
    keys.load_from_config("[Key Bindings]\nToggleJournal_1=Keyboard::Button_F3\n");
    let saved = keys.save_to_config("");
    assert_eq!(
        ini_value(&saved, INI_SECTION, "ToggleJournal_0"),
        Some("Keyboard::Button_F1")
    );
    assert_eq!(
        ini_value(&saved, INI_SECTION, "ToggleJournal_1"),
        None,
        "the file had it"
    );
}

/// `LoadFromConfig` 0x00895580: the bits are stored once per action, as the loop reaches it (0x008958DF), so a key
/// a later action's slot takes from an earlier action leaves the earlier one's slot marked changed.
#[test]
fn load_from_config_0x00895580_leaves_changed_a_slot_taken_by_a_later_action() {
    let [f1, f2, f3] = ini_keys();
    let mut keys = ActionKeys::default();
    let swap = Action::ALL.iter().position(|a| *a == Action::SwapWeaponSets);
    let journal = Action::ALL.iter().position(|a| *a == Action::ToggleJournal);
    assert!(swap < journal, "the fixture's earlier action");
    keys.load_from_config(
        "[Key Bindings]\nSwapWeaponSets_0=Keyboard::Button_F1\nSwapWeaponSets_1=Keyboard::Button_F2\n\
         ToggleJournal_0=Keyboard::Button_F1\nToggleJournal_1=Keyboard::Button_F3\n",
    );
    assert_eq!(keys.get(Action::SwapWeaponSets, 0), InputWord::NONE);
    assert_eq!(keys.get(Action::SwapWeaponSets, 1), f2);
    assert_eq!(keys.get(Action::ToggleJournal, 0), f1);
    assert_eq!(keys.get(Action::ToggleJournal, 1), f3);
    let saved = keys.save_to_config("");
    assert_eq!(
        ini_value(&saved, INI_SECTION, "SwapWeaponSets_0"),
        Some(UNASSIGNED),
        "taken after its store"
    );
    assert_eq!(ini_value(&saved, INI_SECTION, "SwapWeaponSets_1"), None);
    assert_eq!(ini_value(&saved, INI_SECTION, "ToggleJournal_0"), None);
    assert_eq!(ini_value(&saved, INI_SECTION, "ToggleJournal_1"), None);
}

/// `ClearKeys` 0x00893D70 (the CALL at 0x006E9546 of `SetDefaultKeyBindings` 0x006E9510): every action's two slots
/// set to no key first, so a key the defaults do not give is held by no action after, and a slot the defaults do
/// not set is none.
#[test]
fn clear_keys_0x00893d70_leaves_no_key_the_defaults_do_not_give() {
    let odd = InputWord::key(F1).with(Modifiers::SHIFT | Modifiers::CTRL | Modifiers::ALT);
    assert!(
        DEFAULT_KEYS.iter().all(|(_, key, _)| *key != odd),
        "the fixture's key is no default"
    );
    let defaulted = |action: Action, slot: usize| {
        DEFAULT_KEYS.iter().any(|(a, _, s)| *a == action && *s == slot)
            || matches!(
                (action, slot),
                (Action::PerformPrimaryAction | Action::PerformSecondaryAction, 0)
            )
    };
    let mut keys = ActionKeys::default();
    assert!(keys.set_key(Action::ToggleJournal, 1, odd).is_some());
    assert!(keys.set_key(Action::SwapWeaponSets, 1, InputWord::key(J)).is_some());
    keys.set_default_key_bindings();
    let mut bare = 0;
    for action in Action::ALL {
        for slot in 0..2 {
            assert_ne!(keys.get(action, slot), odd, "{action:?} {slot}");
            if !defaulted(action, slot) {
                assert_eq!(keys.get(action, slot), InputWord::NONE, "{action:?} {slot}");
                bare += 1;
            }
        }
    }
    assert!(bare > 0, "some slot has no default");
}

/// `ClearKeys` 0x00893D70: every action's two slots are marked changed (`GroupedInputs::SetKey` 0x00893A40, +0x138
/// `|= 1 << slot`), so the save after the defaults writes every shown action's both slots, those without a default
/// `(UNASSIGNED)`.
#[test]
fn clear_keys_0x00893d70_marks_every_slot_changed() {
    let mut keys = ActionKeys::default();
    let cleared = keys.save_to_config("");
    assert!(
        ini_value(&cleared, INI_SECTION, "ToggleJournal_1").is_none(),
        "nothing changed yet"
    );
    keys.set_default_key_bindings();
    let written = keys.save_to_config("");
    let defaulted = |action: Action, slot: usize| DEFAULT_KEYS.iter().any(|(a, _, s)| *a == action && *s == slot);
    for action in Action::ALL.iter().copied().filter(|a| !a.flags().1) {
        for slot in 0..2 {
            let label = format!("{}_{slot}", action.name());
            let value = ini_value(&written, INI_SECTION, &label);
            assert!(value.is_some(), "{label} written");
            if !defaulted(action, slot) {
                assert_eq!(value, Some(UNASSIGNED), "{label}");
            }
        }
    }
}

/// `ResetKeys` 0x006EA9F0 then `LoadFromConfig` 0x00895580: a keymap row's key goes over the default's, the debug
/// teleport's row is passed over, and the ini's key is taken from the action that held it; an empty ini value
/// leaves the key as it was (0x0089571F) and `(UNASSIGNED)` clears it.
#[test]
fn load_takes_the_keymap_over_the_defaults_and_the_ini_over_both() {
    let row = |label: &str, text: &str| (label.to_owned(), text.to_owned());
    let keymap = [
        row("ToggleMap_0", "Keyboard::Button_F9"),
        row("TeleportPlayer--DEBUG_0", "Keyboard::Button_F10"),
    ];
    let f9 = parse("Keyboard::Button_F9");
    assert!(!f9.is_none(), "the fixture's key has a name the tables know");
    let keys = ActionKeys::load(keymap.clone(), None);
    assert_eq!(keys.get(Action::ToggleMap, 0), f9);
    let ini = "[Key Bindings]\nToggleJournal_0=Keyboard::Button_F9\nToggleMap_1=\nToggleJournal_1=(UNASSIGNED)\n";
    let with_ini = ActionKeys::load(keymap, Some(ini));
    assert_eq!(with_ini.get(Action::ToggleJournal, 0), f9);
    assert_eq!(
        with_ini.get(Action::ToggleMap, 0),
        InputWord::NONE,
        "taken from the map's action"
    );
    assert_eq!(
        with_ini.get(Action::ToggleMap, 1),
        keys.get(Action::ToggleMap, 1),
        "an empty value"
    );
    assert_eq!(with_ini.get(Action::ToggleJournal, 1), InputWord::NONE);
}

#[test]
fn load_from_config_separates_global_and_modal_conflicts() {
    let [f1, f2, f3] = ini_keys();
    let mut keys = ActionKeys::default();
    for (name, map) in [
        ("Global", None),
        ("Pan", Some("camera")),
        ("Zoom", Some("camera")),
        ("Other", Some("menu")),
    ] {
        keys.register_custom_action(CustomActionSpec {
            name: name.into(),
            label: name.into(),
            section: String::new(),
            defaults: [InputWord::NONE, f3],
            allowed_groups: vec![],
            keymap: map.map(str::to_owned),
        });
    }
    keys.load_from_config(
        "[Key Bindings]\nToggleJournal_0=Keyboard::Button_F1\nToggleJournal_1=Keyboard::Button_F2\n\
        Global_0=Keyboard::Button_F1\nGlobal_1=\nPan_0=Keyboard::Button_F1\nPan_1=(UNASSIGNED)\n\
        Zoom_0=Keyboard::Button_F1\nZoom_1=Keyboard::Button_F2\nOther_0=Keyboard::Button_F1\n",
    );
    assert_eq!(keys.get(Action::ToggleJournal, 0), InputWord::NONE);
    assert_eq!(keys.get(Action::ToggleJournal, 1), f2);
    for name in ["Global", "Zoom", "Other"] {
        assert_eq!(keys.get_custom(name, 0), f1);
    }
    assert_eq!(keys.get_custom("Global", 1), f3);
    assert_eq!(keys.get_custom("Pan", 0), InputWord::NONE);
    assert_eq!(keys.get_custom("Pan", 1), InputWord::NONE);
    assert_eq!(keys.get_custom("Zoom", 1), f2);
    let saved = keys.format_for_config("");
    assert_eq!(ini_value(&saved, INI_SECTION, "Pan_0"), Some(UNASSIGNED));
    assert_eq!(ini_value(&saved, INI_SECTION, "Pan_1"), None);
    assert_eq!(keys.format_for_config(""), saved);
}
