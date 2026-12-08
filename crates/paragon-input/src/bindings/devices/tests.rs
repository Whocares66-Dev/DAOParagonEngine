use super::*;
use crate::bindings::tests::{Held, J, devices};

/// `QueryMouseState` 0x0087E0E0: the code 0x14 answers the frame's x movement and 0x15 its y as an int (+0x14 at
/// 0x0087E110, +0x18 at 0x0087E122, `FUN_00897430`), whatever modifiers are held or on the word.
#[test]
fn query_mouse_state_answers_the_movement_codes_with_the_movement() {
    let held = Held::default();
    for modifiers in [Modifiers::NONE, Modifiers::ALT, Modifiers::SHIFT | Modifiers::CTRL] {
        let moving = Devices {
            motion: (3, -2),
            ..devices(&held, modifiers)
        };
        for (code, value, on_word) in [
            (mouse::MOVE_X, 3, Modifiers::CTRL),
            (mouse::MOVE_Y, -2, Modifiers::SHIFT),
        ] {
            let word = InputWord::mouse(code);
            assert_eq!(moving.state(word), Some(Answer::Int(value)));
            assert_eq!(moving.state(word.with(on_word)), Some(Answer::Int(value)));
            assert_eq!(moving.value(word), value);
        }
    }
}

/// `QueryMouseState` 0x0087E0E0: each button code 0x0C to 0x13 answers a bool (`FUN_00897420`): true with its
/// button down (bytes +0x188 to +0x18F) and the word's modifiers the held ones; an up button false, not none.
#[test]
fn query_mouse_state_answers_each_button_down_under_the_held_modifiers() {
    let shift_ctrl = Modifiers::SHIFT | Modifiers::CTRL;
    for code in 0x0C..=0x13u16 {
        let held = Held::buttons([code]);
        let word = InputWord::mouse(code);
        assert_eq!(
            devices(&held, Modifiers::NONE).state(word),
            Some(Answer::Bool(true)),
            "{code:#x}"
        );
        assert_eq!(
            devices(&held, shift_ctrl).state(word.with(shift_ctrl)),
            Some(Answer::Bool(true))
        );
        let none = Held::default();
        assert_eq!(
            devices(&none, Modifiers::NONE).state(word),
            Some(Answer::Bool(false)),
            "{code:#x} up"
        );
        assert_eq!(devices(&none, Modifiers::NONE).value(word), 0);
    }
    // Only the asked button counts: another one down leaves it false.
    let held = Held::buttons([mouse::MIDDLE]);
    assert_eq!(
        devices(&held, Modifiers::NONE).state(InputWord::mouse(mouse::LEFT)),
        Some(Answer::Bool(false))
    );
}

/// A button or key down under other modifiers than the word's (more, fewer, different or a superset) answers false,
/// not none: `QueryMouseState` 0x0087E0E0 by the compares at 0x0087E165, 0x0087E1B1 and on, and
/// `IsKeyDownWithModifiers` 0x0087E080 writing the bool whatever the compare gives (0x0087E0C8).
#[test]
fn a_button_or_key_down_under_other_modifiers_answers_false() {
    let (shift, ctrl, alt) = (Modifiers::SHIFT, Modifiers::CTRL, Modifiers::ALT);
    for (held, word) in [
        (Held::buttons([mouse::LEFT]), InputWord::mouse(mouse::LEFT)),
        (Held::keys([J]), InputWord::key(J)),
    ] {
        for (case, modifiers, on_word) in [
            ("more held", shift, Modifiers::NONE),
            ("fewer held", Modifiers::NONE, shift),
            ("others held", ctrl, shift),
            ("a superset held", shift | alt, shift),
            ("a superset held", shift | ctrl, shift),
        ] {
            assert_eq!(
                devices(&held, modifiers).state(word.with(on_word)),
                Some(Answer::Bool(false)),
                "{case} {word:?}"
            );
        }
    }
}

/// `QueryMouseState` 0x0087E0E0: a mouse code past the buttons and the movement, the wheel's among them, gets no
/// answer (the fall-through to 0x0087E2EE writes nothing), so it reads 0 and is not down.
#[test]
fn query_mouse_state_leaves_other_codes_unanswered() {
    let held = Held::buttons(0..=0x20);
    let devices = Devices {
        motion: (3, -2),
        ..devices(&held, Modifiers::NONE)
    };
    for code in [0x00, 0x0B, mouse::WHEEL_UP, mouse::WHEEL_DOWN, 0x18] {
        let word = InputWord::mouse(code);
        assert_eq!(devices.state(word), None, "{code:#x}");
        assert_eq!(devices.value(word), 0, "{code:#x}");
    }
}

/// `IsKeyDownWithModifiers` 0x0087E080: a key with a code that is up gives no answer at all (the return at
/// 0x0087E0AD skips the bool's write), whatever the modifiers; as an int it reads 0 and it is not down. A key down
/// answers true when the word's modifiers are exactly the held ones (the compare at 0x0087E0B6). `GetInputState`
/// 0x0087E350 sends a keyboard word (0x1 nibble) there with its modifiers and code whole.
#[test]
fn is_key_down_with_modifiers_0x0087e080_answers_a_down_key_under_its_modifiers_and_an_up_one_not_at_all() {
    let (up, down) = (Held::default(), Held::keys([J]));
    let j = InputWord::key(J);
    let ctrl_alt = Modifiers::CTRL | Modifiers::ALT;
    let shift_j = j.with(Modifiers::SHIFT);
    assert_eq!(devices(&up, Modifiers::NONE).state(j), None);
    assert_eq!(devices(&up, Modifiers::SHIFT).state(shift_j), None);
    assert_eq!(devices(&up, Modifiers::NONE).value(j), 0);
    assert_eq!(devices(&down, Modifiers::NONE).state(j), Some(Answer::Bool(true)));
    assert_eq!(
        devices(&down, ctrl_alt).state(j.with(ctrl_alt)),
        Some(Answer::Bool(true))
    );
    assert_eq!(
        devices(&down, Modifiers::SHIFT).state(shift_j),
        Some(Answer::Bool(true))
    );
    assert_eq!(devices(&down, Modifiers::NONE).value(j), 1);
}

/// `IsKeyDownWithModifiers` 0x0087E080: a word of code 0, modifiers alone, skips the key test (0x0087E0A1) and
/// answers whether exactly those modifiers are held; with none, true when none are held.
#[test]
fn is_key_down_with_modifiers_0x0087e080_answers_a_modifiers_word_by_the_held_ones() {
    let held = Held::default();
    let shift = InputWord::key(0).with(Modifiers::SHIFT);
    let bare = InputWord::key(0);
    for (word, modifiers, want) in [
        (shift, Modifiers::SHIFT, true),
        (shift, Modifiers::NONE, false),
        (shift, Modifiers::SHIFT | Modifiers::ALT, false),
        (bare, Modifiers::NONE, true),
        (bare, Modifiers::CTRL, false),
    ] {
        assert_eq!(
            devices(&held, modifiers).state(word),
            Some(Answer::Bool(want)),
            "{word:?} {modifiers:?}"
        );
    }
}

/// `QueryMouseState` 0x0087E0E0 #2: `SwapMouseButtons` swaps the codes 0x0C and 0x0D, and no other.
#[test]
fn query_mouse_state_swaps_the_first_two_buttons_under_the_option() {
    assert_eq!(swapped_mouse_code(mouse::LEFT, false), mouse::LEFT);
    assert_eq!(swapped_mouse_code(mouse::RIGHT, false), mouse::RIGHT);
    assert_eq!(swapped_mouse_code(mouse::LEFT, true), mouse::RIGHT);
    assert_eq!(swapped_mouse_code(mouse::RIGHT, true), mouse::LEFT);
    for code in 0x0E..=0x13u16 {
        assert_eq!(swapped_mouse_code(code, true), code);
    }
}

/// `GetInputState` 0x0087E350: only the top nibble picks the device (0x0087E356). A mouse word (0x2) goes to
/// `QueryMouseState` 0x0087E0E0: the movement ints, a button a bool. An axis word (0x3) goes to `QueryAxisState`
/// 0x0087DE70: the codes 0 and 1 the cursor's x and y, no answer past them, so `Input::AxisPair` 0x00892670 reads
/// the first binding's two keys as those ints. So code 0 is the modifiers alone to the keyboard, the cursor's x to
/// the axes and nothing to the mouse, and code 0x14 is the x movement to the mouse alone.
#[test]
fn get_input_state_picks_the_device_by_the_top_nibble_alone() {
    let held = Held::buttons([mouse::RIGHT]);
    let devices = Devices {
        motion: (7, 9),
        cursor: (12, 34),
        ..devices(&held, Modifiers::NONE)
    };
    for (word, answer) in [
        (InputWord::mouse(mouse::MOVE_X), Some(Answer::Int(7))),
        (InputWord::mouse(mouse::MOVE_Y), Some(Answer::Int(9))),
        (InputWord::mouse(mouse::RIGHT), Some(Answer::Bool(true))),
        (InputWord::mouse(mouse::LEFT), Some(Answer::Bool(false))),
        (InputWord(0x3000_0000), Some(Answer::Int(12))),
        (InputWord(0x3000_0001), Some(Answer::Int(34))),
        (InputWord(0x3000_0002), None),
        (InputWord(0x1000_0000), Some(Answer::Bool(true))),
        (InputWord(0x2000_0000), None),
        (InputWord(0x2000_0014), Some(Answer::Int(7))),
        (InputWord(0x3000_0014), None),
    ] {
        assert_eq!(devices.state(word), answer, "{:#x}", word.0);
    }
    let (x, y) = (InputWord(0x3000_0000), InputWord(0x3000_0001));
    assert_eq!((devices.value(x), devices.value(y)), (12, 34));
    assert_eq!(devices.value(InputWord(0x3000_0002)), 0);
}

/// `GetInputState` 0x0087E350: any other nibble, a numbered input's (0x4), the empty word's or one no device has,
/// returns unanswered (0x0087E38B): it reads 0.
#[test]
fn get_input_state_leaves_a_word_of_no_device_unanswered() {
    let held = Held {
        keys: vec![0, 1, J],
        buttons: (0..=0x20).collect(),
    };
    let devices = Devices {
        motion: (7, 9),
        cursor: (12, 34),
        ..devices(&held, Modifiers::NONE)
    };
    for word in [
        InputWord::NONE,
        InputWord(0x4000_0000),
        InputWord(0x4000_0001),
        InputWord(0x5000_0000),
        InputWord(0xF000_0001),
        InputWord(0x0000_0001),
    ] {
        assert_eq!(devices.state(word), None, "{:#x}", word.0);
        assert_eq!(devices.value(word), 0, "{:#x}", word.0);
    }
}

/// `OnWindowMessage` 0x00414970 writes the device's point: on WM_MOUSEMOVE with the cursor not held
/// (0x00414F3D-0x00414F58) the client point, lParam's two signed words; with it held (+0x5E, 0x00414F16-0x00414F3A)
/// -1 on both, whatever the client point (the hold over, the point is the client's again: `ReleaseCursor`
/// 0x00414700 gives back +0x94, +0x98); on WM_MOUSELEAVE (0x00414FBE-0x00414FE3) -1 on both, held or not. Every
/// caller gets the one raw input device (`Input::DeviceStates::GetRawInputDevice` 0x004145A0, its slot in the list,
/// 0x004145E1), so the point written (0x00414F58, 0x00414FE3) is what the axes answer (`QueryAxisState`
/// 0x0087DE70), always an int: -1 on both with the cursor held or gone, not 0.
#[test]
fn the_window_gives_the_device_the_client_point_or_minus_one() {
    assert_eq!(NO_CURSOR_POINT, (-1, -1));
    let held = Held::default();
    let (x, y) = (InputWord(0x3000_0000), InputWord(0x3000_0001));
    for (cursor_held, at, point) in [
        (false, Some((640, 360)), (640, 360)),
        (false, Some((0, 0)), (0, 0)),
        (false, Some((12, 34)), (12, 34)),
        (true, Some((640, 360)), NO_CURSOR_POINT),
        (false, None, NO_CURSOR_POINT),
        (true, None, NO_CURSOR_POINT),
    ] {
        assert_eq!(held_cursor_point(cursor_held, at), point);
        let devices = Devices {
            cursor: held_cursor_point(cursor_held, at),
            ..devices(&held, Modifiers::NONE)
        };
        assert_eq!(devices.state(x), Some(Answer::Int(point.0)));
        assert_eq!(devices.state(y), Some(Answer::Int(point.1)));
        assert_eq!((devices.value(x), devices.value(y)), point);
    }
}
