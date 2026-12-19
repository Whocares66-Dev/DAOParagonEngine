use super::*;
use crate::bindings::tests::{F1, J};

/// The Controls tab's remap: `EnableKeyRemappingMessage` 0x008947F0 waits with the slot's flag set;
/// `HandleRawInput` 0x00894ED0 passes over the left button and the Windows keys, leaves a refused key waiting, and
/// sets a taken one in the flagged slot, which ends the wait (`DisableKeyRemappingMessage` 0x00894880 clears the
/// flags) and keeps the report.
#[test]
fn handle_raw_input_0x00894ed0_sets_the_waiting_slot_once() {
    let mut keys = ActionKeys::default();
    let f1 = InputWord::key(F1);
    keys.set_key(Action::SelectPartyMember1, 0, f1);
    let mut remap = Remapping::default();
    remap.handle(
        RemapMessage::parse("InputMappings.EnableKeyRemappingMessage ToggleJournal 1").unwrap(),
        &mut keys,
    );
    assert!(remap.is_on());
    assert!(remap.flag(Action::ToggleJournal, 1) && !remap.flag(Action::ToggleJournal, 0));
    assert!(!remap.raw_input(&mut keys, InputWord::mouse(mouse::LEFT).with(Modifiers::SHIFT)));
    assert!(!remap.raw_input(&mut keys, InputWord::key(DIK_LWIN)));
    assert!(
        !remap.raw_input(&mut keys, InputWord::mouse(mouse::MOVE_Y)),
        "refused by IsKeyValid"
    );
    assert_eq!(remap.error, None);
    assert!(remap.is_on(), "still waiting");
    assert!(remap.raw_input(&mut keys, f1));
    assert_eq!(keys.get(Action::ToggleJournal, 1), f1);
    assert_eq!(keys.get(Action::SelectPartyMember1, 0), InputWord::NONE);
    assert_eq!(remap.error, Some(Report::Cleared(Action::SelectPartyMember1)));
    assert!(!remap.is_on() && !remap.flag(Action::ToggleJournal, 1));
    assert!(!remap.raw_input(&mut keys, InputWord::key(J)), "nothing waits");
}

/// EnableKeyRemappingMessage (0x008947F0) calls GetAction (0x00894630), which
/// creates an uninitialized mapping for an unknown name and sets its slot flag.
/// The made action refuses no key (`GroupedInputs::IsKeyValid`, no mappings), so a key ends the remap (0x00894CC0).
#[test]
fn remapping_creates_an_unknown_action() {
    let mut remap = Remapping::default();
    let mut keys = ActionKeys::default();
    let message = RemapMessage::parse("InputMappings.EnableKeyRemappingMessage NoSuchAction 0")
        .expect("an unknown action still starts a remap");
    remap.handle(message, &mut keys);
    assert!(remap.is_on());
    assert!(remap.flag_by_name("NoSuchAction", 0));
    let label = keys
        .custom_actions()
        .find(|c| c.name == "NoSuchAction")
        .map(|c| c.label.as_str());
    assert_eq!(label, Some("<<ERROR: Uninitialized Mapping Label>>"));
    let j = InputWord::key(J);
    assert!(remap.raw_input(&mut keys, j));
    assert_eq!(keys.get_custom("NoSuchAction", 0), j);
    assert!(!remap.is_on());
}

/// HandleRawInput (0x00894ED0) rejects the left and right buttons and the Windows and Apps
/// keys after StripModifiers (0x008805F0), regardless of the modifiers held.
#[test]
fn strip_modifiers_0x008805f0_lets_callers_match_a_word_under_any_modifiers() {
    let mut keys = ActionKeys::default();
    for m in Modifiers::every() {
        for word in [0x2000_000C, 0x2000_000D, 0x1000_00DB, 0x1000_00DC, 0x1000_00DD].map(InputWord) {
            let mut remap = Remapping::default();
            remap.enable(Action::ToggleJournal, 0);
            assert!(!remap.raw_input(&mut keys, word.with(m)), "{:#x}", word.with(m).0);
            assert_eq!(remap.error, None);
            assert!(remap.is_on(), "still waiting");
        }
    }
}

/// Custom mod action remapping checks `InputWord::Validated` (0x00880C40) so mouse motion, wheel notches, and stick
/// axes leave the wait active, while keyboard keys, mouse buttons, gamepad buttons, and `InputWord::NONE` are accepted.
#[test]
fn custom_remapping_rejects_non_validated_axes_and_accepts_buttons() {
    let mut keys = ActionKeys::default();
    let mut remap = Remapping::default();
    remap.enable_custom(&mut keys, "CustomModAction".into(), 0);
    for rejected in [
        InputWord::mouse(mouse::MOVE_X),
        InputWord::mouse(mouse::MOVE_Y),
        InputWord::mouse(mouse::WHEEL_UP),
        InputWord::mouse(mouse::WHEEL_DOWN),
        InputWord::gamepad(32),
        InputWord(0x3000_0000),
    ] {
        assert!(!remap.raw_input(&mut keys, rejected), "{:#x}", rejected.0);
        assert!(remap.is_on(), "rejected word leaves custom remap waiting");
        assert_eq!(remap.error, None);
    }
    let middle = InputWord::mouse(mouse::MIDDLE);
    assert!(remap.raw_input(&mut keys, middle));
    assert_eq!(keys.get_custom("CustomModAction", 0), middle);
    assert!(!remap.is_on());

    remap.enable_custom(&mut keys, "CustomModAction".into(), 1);
    let pad_south = InputWord::gamepad(10);
    assert!(remap.raw_input(&mut keys, pad_south));
    assert_eq!(keys.get_custom("CustomModAction", 1), pad_south);

    remap.enable_custom(&mut keys, "CustomModAction".into(), 0);
    assert!(remap.raw_input(&mut keys, InputWord::NONE));
    assert_eq!(keys.get_custom("CustomModAction", 0), InputWord::NONE);
}
