use super::*;
use crate::bindings::tests::{F1, J};
use crate::bindings::{Event, Mapper};
use crate::tables::Trigger;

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
    remap.handle(RemapMessage::parse("InputMappings.EnableKeyRemappingMessage ToggleJournal 1").unwrap());
    assert!(remap.is_on());
    assert!(remap.flag(Action::ToggleJournal, 1) && !remap.flag(Action::ToggleJournal, 0));
    assert!(!remap.raw_input(&mut keys, InputWord::mouse(mouse::LEFT).with(Modifiers::SHIFT)));
    assert!(!remap.raw_input(&mut keys, InputWord::key(DIK_LWIN)));
    assert!(
        !remap.raw_input(&mut keys, InputWord::mouse(mouse::MOVE_Y)),
        "refused by IsKeyValid"
    );
    assert!(remap.is_on(), "still waiting");
    assert!(remap.raw_input(&mut keys, f1));
    assert_eq!(keys.get(Action::ToggleJournal, 1), f1);
    assert_eq!(keys.get(Action::SelectPartyMember1, 0), InputWord::NONE);
    assert_eq!(remap.error, Some(Report::Cleared(Action::SelectPartyMember1)));
    assert!(!remap.is_on() && !remap.flag(Action::ToggleJournal, 1));
    assert!(!remap.raw_input(&mut keys, InputWord::key(J)), "nothing waits");
    assert_eq!(
        RemapMessage::parse("InputMappings.EnableKeyRemappingMessage NoSuchAction 0"),
        None
    );
}

/// `StripModifiers` 0x008805F0 through its callers: `HandleRawInput` 0x00894ED0 refuses the left and right buttons
/// and the Windows and Apps keys under every combination of modifiers, and an entry `AddEntry` 0x0087D480 keys
/// whatever is held (the left button's `GUICursorLeftButtonDownMessage`) is found by its event under any modifiers.
#[test]
fn strip_modifiers_0x008805f0_lets_callers_match_a_word_under_any_modifiers() {
    let mut keys = ActionKeys::default();
    for m in Modifiers::every() {
        for word in REFUSED_RAW_INPUTS {
            let mut remap = Remapping::default();
            remap.enable(Action::ToggleJournal, 0);
            assert!(!remap.raw_input(&mut keys, word.with(m)), "{:#x}", word.with(m).0);
            assert!(remap.is_on(), "still waiting");
        }
    }
    let mapper = Mapper::build(&ActionKeys::default());
    for m in Modifiers::every() {
        let event = Event {
            word: InputWord::mouse(mouse::LEFT).with(m),
            trigger: Trigger::Press,
        };
        assert!(
            mapper.texts(event).any(|t| t == "GUICursorLeftButtonDownMessage"),
            "{:#x}",
            event.word.0
        );
    }
}
