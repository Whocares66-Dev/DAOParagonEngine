use super::*;
use crate::bindings::tests::{J, wheel_up};
use crate::bindings::{RawInput, Record};
use crate::word::Modifiers;

/// `GroupedInputs::IsKeyValid` 0x00893840 over the game's mappings: a keyboard-pressed message (ToggleJournal)
/// takes a key, a mouse button and the wheel and not the mouse's movement (`MergeEvent` 0x008807E0); an input
/// mapping alone (RunCharacterForward, `Validated` 0x00880C40) takes a key and a button but not the wheel; ZoomIn's
/// mappings are ORed (+0x118), so the wheel (its wheel message) and a key (its input) both do; no key is always
/// taken.
#[test]
fn is_key_valid_0x00893840_asks_each_mapping() {
    let key = InputWord::key(J);
    let middle = InputWord::mouse(mouse::MIDDLE);
    let wheel = InputWord::mouse(mouse::WHEEL_UP);
    let movement = InputWord::mouse(mouse::MOVE_X);
    assert!(is_key_valid(Action::ToggleJournal, key.with(Modifiers::SHIFT)));
    assert!(is_key_valid(Action::ToggleJournal, middle));
    assert!(is_key_valid(Action::ToggleJournal, wheel));
    assert!(is_key_valid(Action::ToggleMap, wheel));
    assert!(!is_key_valid(Action::PerformPrimaryAction, wheel));
    assert!(!is_key_valid(Action::ToggleJournal, movement));
    assert!(is_key_valid(Action::RunCharacterForward, key));
    assert!(is_key_valid(Action::RunCharacterForward, middle));
    assert!(!is_key_valid(Action::RunCharacterForward, wheel));
    assert!(is_key_valid(Action::ZoomIn, wheel));
    assert!(is_key_valid(Action::ZoomIn, key));
    assert!(!is_key_valid(Action::ZoomIn, movement));
    assert!(is_key_valid(Action::RunCharacterForward, InputWord::NONE));
}

/// `InputMapper::MergeEvent` 0x008807E0: the cross-device cases make the state the key's device's.
#[test]
fn merge_event_0x008807e0_moves_the_state_to_the_keys_device() {
    let key = InputWord::key(J);
    let press = |device: u32| InputWord(device | PRESS_STATE);
    // A key with the wheel's state is the key's press (0x00880AC6).
    assert_eq!(
        merge_event(key, InputWord(MOUSE_DEVICE | SCROLL_STATE)),
        (key, press(KEYBOARD_DEVICE))
    );
    // The wheel with a keyboard press is the wheel's state (0x00880B9C).
    let wheel = InputWord::mouse(mouse::WHEEL_DOWN);
    assert_eq!(
        merge_event(wheel, press(KEYBOARD_DEVICE)),
        (wheel, InputWord(MOUSE_DEVICE | SCROLL_STATE))
    );
    // A button with the wheel's state is the button's press (0x008808D5).
    let left = InputWord::mouse(mouse::LEFT);
    assert_eq!(
        merge_event(left, InputWord(MOUSE_DEVICE | SCROLL_STATE)),
        (left, press(MOUSE_DEVICE))
    );
    // A double-click has no keyboard counterpart (0x00880BCA).
    assert_eq!(
        merge_event(key, InputWord(MOUSE_DEVICE | DOUBLE_CLICK_STATE)),
        (InputWord::NONE, InputWord::NONE)
    );
}

/// While a modifier key is held, the mouse read shall make the wheel's and the motion's events with no modifiers,
/// so that a wheel message keyed with none is still sent; and it shall make a motion event only for an axis that
/// moved. [RawInputWin32::ReadMouse 0x0087FF40: the wheel's mask 0 at 0x00880178; MakeMouse 0x00880590]
#[test]
fn the_wheel_and_the_motion_events_carry_no_modifiers() {
    let ups: Vec<_> = Event::wheel(2).collect();
    assert_eq!(
        ups,
        [wheel_up(), wheel_up()],
        "a notch an event, no modifier in the word"
    );
    let downs: Vec<_> = Event::wheel(-1).collect();
    assert_eq!(downs.len(), 1);
    assert_eq!(downs[0].word, InputWord::mouse(mouse::WHEEL_DOWN));
    assert_eq!(Event::wheel(0).count(), 0);
    let mut raw = RawInput::default();
    raw.refresh_device_states([0x2A], []);
    let polled = raw.poll(&[Record::Wheel(120)], false, (true, true), 10_000);
    assert_eq!(
        polled,
        [
            wheel_up(),
            Event {
                word: InputWord(0x2000_0014),
                trigger: Trigger::Move
            },
            Event {
                word: InputWord(0x2000_0015),
                trigger: Trigger::Move
            },
        ]
    );
    let codes = |x, y| Event::motion(x, y).map(|e| (e.word, e.trigger)).collect::<Vec<_>>();
    let (x, y) = (InputWord::mouse(mouse::MOVE_X), InputWord::mouse(mouse::MOVE_Y));
    assert_eq!(codes(true, true), [(x, Trigger::Move), (y, Trigger::Move)]);
    assert_eq!(codes(true, false), [(x, Trigger::Move)]);
    assert_eq!(codes(false, true), [(y, Trigger::Move)]);
    assert!(codes(false, false).is_empty());
}
