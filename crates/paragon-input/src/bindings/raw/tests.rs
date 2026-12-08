use super::*;
use crate::bindings::devices::LAST_MOUSE_BUTTON;
use crate::word::{Device, mouse};

#[test]
fn poll_replays_refreshed_keys_and_buttons_in_device_order() {
    let [right_shift, left_shift, ..] = MODIFIER_SCANCODES;
    let mut raw = RawInput::default();
    raw.refresh_device_states(
        [SECOND_KEY, u16::MAX, FIRST_KEY, FIRST_KEY, left_shift],
        [u16::MAX, mouse::RIGHT, mouse::LEFT, mouse::LEFT],
    );
    let records = [
        Record::Key {
            code: FIRST_KEY,
            down: false,
        },
        Record::Key {
            code: right_shift,
            down: true,
        },
    ];

    let keyboard = [SECOND_KEY].map(InputWord::key);
    let mouse = [mouse::RIGHT, mouse::LEFT, u16::MAX].map(InputWord::mouse);
    let expected = [Event {
        word: InputWord::key(FIRST_KEY).with(Modifiers::SHIFT),
        trigger: Trigger::Release,
    }]
    .into_iter()
    .chain(modifier_change_events(&keyboard, Modifiers::SHIFT, Modifiers::SHIFT))
    .chain(modifier_change_events(&mouse, Modifiers::NONE, Modifiers::SHIFT))
    .collect::<Vec<_>>();

    assert_eq!(raw.poll(&records, true, (false, false), 0), expected);
    raw.refresh_device_states([], []);
    assert!(raw.poll(&[], true, (false, false), 0).is_empty());
}

/// When the mouse is read, each wheel record shall make its data's whole notches by itself, cut toward zero: a
/// record of less than a notch makes none, two of them make none together, and a record of two and a half makes
/// two, down as up. [RawInputWin32::ReadMouse 0x0087FF40: the record's data over WHEEL_DELTA]
#[test]
fn a_wheel_records_notches_are_its_own_whole_ones() {
    assert_eq!(wheel_record_notches(WHEEL_DELTA), 1);
    assert_eq!(wheel_record_notches(-WHEEL_DELTA), -1);
    assert_eq!(wheel_record_notches(WHEEL_DELTA / 2), 0);
    assert_eq!(
        wheel_record_notches(WHEEL_DELTA / 2) + wheel_record_notches(WHEEL_DELTA / 2),
        0,
        "two half notches are not one"
    );
    assert_eq!(wheel_record_notches(WHEEL_DELTA * 5 / 2), 2);
    assert_eq!(wheel_record_notches(-WHEEL_DELTA * 5 / 2), -2);
}

/// Fixture: a scancode.
const FIRST_KEY: u16 = 0x1E;
/// Fixture: another scancode.
const SECOND_KEY: u16 = 0x30;

/// The events with this trigger `EmitKeyReleases` 0x0087F210 and `EmitKeyPresses` 0x0087F2A0 queue for these keys
/// down, through their caller's pair, the releases under `old` and the presses under `new`.
fn emitted(down: &[u16], old: Modifiers, new: Modifiers, trigger: Trigger) -> Vec<Event> {
    modifier_change_events(&emit_key_releases(down.iter().copied()), old, new)
        .into_iter()
        .filter(|e| e.trigger == trigger)
        .collect()
}

fn codes(events: &[Event]) -> Vec<u16> {
    events.iter().map(|e| e.word.code()).collect()
}

/// `PollKeyboard` 0x0087FCF0 runs `EmitKeyReleases` 0x0087F210 (at 0x0087F242) then `EmitKeyPresses` 0x0087F2A0
/// straight after, over the same key state, both walking the scancodes up: every release under the old modifiers
/// comes before any press under the new, R(k1) R(k2) P(k1) P(k2), and the n-th press is the n-th release's key with
/// only the trigger and the modifiers changed.
#[test]
fn emit_key_releases_0x0087f210_queue_before_the_presses_key_for_key() {
    let (k1, k2) = (InputWord::key(FIRST_KEY), InputWord::key(SECOND_KEY));
    let held = emit_key_releases([SECOND_KEY, FIRST_KEY]);
    let at = |word: InputWord, trigger| Event { word, trigger };
    assert_eq!(
        modifier_change_events(&held, Modifiers::NONE, Modifiers::SHIFT),
        vec![
            at(k1.with(Modifiers::NONE), Trigger::Release),
            at(k2.with(Modifiers::NONE), Trigger::Release),
            at(k1.with(Modifiers::SHIFT), Trigger::Press),
            at(k2.with(Modifiers::SHIFT), Trigger::Press),
        ]
    );
    let held = emit_key_releases([0xC8, FIRST_KEY, 0x1D, SECOND_KEY]);
    let events = modifier_change_events(&held, Modifiers::CTRL, Modifiers::CTRL | Modifiers::SHIFT);
    assert_eq!(events.len(), 6);
    let (released, pressed) = events.split_at(3);
    assert!(released.iter().all(|e| e.trigger == Trigger::Release));
    assert!(pressed.iter().all(|e| e.trigger == Trigger::Press));
    assert_eq!(codes(released), vec![FIRST_KEY, SECOND_KEY, 0xC8]);
    for (r, p) in released.iter().zip(pressed) {
        assert_eq!(p.word, r.word.with(Modifiers::CTRL | Modifiers::SHIFT));
        assert_eq!(r.word, p.word.with(Modifiers::CTRL));
    }
}

/// A held key's release (`EmitKeyReleases` 0x0087F210, state 0x10000 at 0x0087F24F) is the keyboard word of its
/// scancode with the old modifiers ORed in, and its press (`EmitKeyPresses` 0x0087F2A0, state 0x20000 at
/// 0x0087F2DF) the word with the new ones (`MakeKeyboard` 0x00880570).
#[test]
fn emit_key_releases_0x0087f210_and_presses_take_the_old_and_new_modifiers() {
    let ctrl_alt = Modifiers::CTRL | Modifiers::ALT;
    let shift_alt = Modifiers::SHIFT | Modifiers::ALT;
    let released = emitted(&[FIRST_KEY], ctrl_alt, shift_alt, Trigger::Release);
    let word = InputWord::key(FIRST_KEY).with(ctrl_alt);
    assert_eq!(
        released,
        vec![Event {
            word,
            trigger: Trigger::Release
        }]
    );
    assert_eq!(released[0].word.0, 0x1000_0000 | 0x0060_0000 | u32::from(FIRST_KEY));
    assert_eq!(released[0].word.device(), Some(Device::Keyboard));
    let pressed = emitted(&[FIRST_KEY], ctrl_alt, shift_alt, Trigger::Press);
    let word = InputWord::key(FIRST_KEY).with(shift_alt);
    assert_eq!(
        pressed,
        vec![Event {
            word,
            trigger: Trigger::Press
        }]
    );
    assert_eq!(pressed[0].word.0, 0x1000_0000 | 0x0050_0000 | u32::from(FIRST_KEY));
}

/// Both passes walk the scancodes from 0 up (0x0087F286, 0x0087F316) and visit each once, so the releases and the
/// presses come in scancode order, a key once, whatever order and however often the keys are handed in.
#[test]
fn emit_key_releases_0x0087f210_and_presses_walk_the_scancodes_upward_once() {
    let words = emit_key_releases([0xD1, 0x02, SECOND_KEY, 0x9C, FIRST_KEY]);
    assert_eq!(
        words,
        [0x02, FIRST_KEY, SECOND_KEY, 0x9C, 0xD1].map(InputWord::key).to_vec()
    );
    let down = [0xD1, SECOND_KEY, 0x02, FIRST_KEY, SECOND_KEY, FIRST_KEY];
    for trigger in [Trigger::Release, Trigger::Press] {
        let events = emitted(&down, Modifiers::SHIFT, Modifiers::CTRL, trigger);
        assert_eq!(codes(&events), vec![0x02, FIRST_KEY, SECOND_KEY, 0xD1], "{trigger:?}");
    }
}

/// Both passes skip the six modifier keys even while down (`IsModifierScancode` 0x0087DF60, at 0x0087F230 and
/// 0x0087F2C0): Shift 0x36/0x2A, Alt 0xB8/0x38, Ctrl 0x9D/0x1D; a key up queues nothing (0x0087F240, 0x0087F2D0),
/// so none down, or modifiers alone, is no event.
#[test]
fn emit_key_releases_0x0087f210_and_presses_skip_the_modifier_keys() {
    assert_eq!(MODIFIER_SCANCODES, [0x36, 0x2A, 0xB8, 0x38, 0x9D, 0x1D]);
    assert!(emit_key_releases(MODIFIER_SCANCODES).is_empty());
    assert!(emit_key_releases([]).is_empty());
    let mut down = MODIFIER_SCANCODES.to_vec();
    down.push(FIRST_KEY);
    assert_eq!(emit_key_releases(down.iter().copied()), vec![InputWord::key(FIRST_KEY)]);
    for trigger in [Trigger::Release, Trigger::Press] {
        assert_eq!(
            codes(&emitted(&down, Modifiers::ALT, Modifiers::SHIFT, trigger)),
            vec![FIRST_KEY]
        );
        assert!(emitted(&[], Modifiers::SHIFT, Modifiers::ALT, trigger).is_empty());
    }
    // Their neighbours are plain keys.
    assert_eq!(emit_key_releases([0x1C, 0x1E, 0x29, 0x2B, 0x37, 0x39]).len(), 6);
}

/// The mouse's held buttons as `EmitMouseButtonReleases` 0x0087F330 reads them: the eight codes from 0x0C, in
/// button order, the first two swapped under `SwapMouseButtons`.
fn held_buttons(swapped: bool) -> Vec<InputWord> {
    (mouse::LEFT..=LAST_MOUSE_BUTTON)
        .map(|code| InputWord::mouse(swapped_mouse_code(code, swapped)))
        .collect()
}

/// `EmitMouseButtonReleases` 0x0087F330: a held button's release is the mouse word of its code with the old
/// modifiers (state 0x10000, `MakeMouse` 0x00880590 ORing the code with them); a button not held queues nothing.
/// Then `EmitMouseButtonPresses` 0x0087F5E0 (ReadMouse 0x0088005C, 0x00880069): every button's release under the
/// old modifiers precedes any press under the new.
#[test]
fn emit_mouse_button_releases_precede_the_presses_under_the_old_modifiers() {
    assert!(modifier_change_events(&[], Modifiers::NONE, Modifiers::SHIFT).is_empty());
    let (left, right) = (InputWord::mouse(mouse::LEFT), InputWord::mouse(mouse::RIGHT));
    let release = modifier_change_events(&[left], Modifiers::CTRL, Modifiers::NONE)[0];
    assert_eq!(release.trigger, Trigger::Release);
    assert_eq!(release.word.device(), Some(Device::Mouse));
    assert_eq!(release.word, left.with(Modifiers::CTRL));
    let at = |word: InputWord, trigger| Event { word, trigger };
    assert_eq!(
        modifier_change_events(&[left, right], Modifiers::NONE, Modifiers::ALT),
        vec![
            at(left.with(Modifiers::NONE), Trigger::Release),
            at(right.with(Modifiers::NONE), Trigger::Release),
            at(left.with(Modifiers::ALT), Trigger::Press),
            at(right.with(Modifiers::ALT), Trigger::Press),
        ]
    );
}

/// `EmitMouseButtonReleases` 0x0087F330: the releases go out in button order, codes 0x0C to 0x13; under
/// `SwapMouseButtons` button 0 releases 0x0D and button 1 0x0C (`0x0C + option`, `0x0D - option`), the other six
/// keeping their codes.
#[test]
fn emit_mouse_button_releases_go_in_button_order_the_first_two_swapped_under_the_option() {
    for (swapped, first_two) in [(false, [0x0C, 0x0D]), (true, [0x0D, 0x0C])] {
        let events = modifier_change_events(&held_buttons(swapped), Modifiers::SHIFT, Modifiers::NONE);
        let released: Vec<Event> = events.into_iter().filter(|e| e.trigger == Trigger::Release).collect();
        let mut want = first_two.to_vec();
        want.extend(0x0E..=0x13);
        assert_eq!(codes(&released), want, "swapped {swapped}");
    }
    for code in mouse::MIDDLE..=LAST_MOUSE_BUTTON {
        assert_eq!(swapped_mouse_code(code, true), code);
    }
}
