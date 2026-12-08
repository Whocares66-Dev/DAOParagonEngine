use super::*;
use crate::bindings::tests::{Held, devices};
use crate::tables::Action;
use crate::word::mouse;

/// Whether `input` is down for the keys and buttons held under `modifiers`.
fn down_with(bindings: &Bindings, held: &Held, modifiers: Modifiers, input: NumberedInput) -> bool {
    bindings.read(&devices(held, modifiers), |_| true).down.contains(&input)
}

/// `AddBinding` 0x008937D0: `InputBinding(int)` 0x008910A0 builds the binding from the word unchanged, with no
/// modifier variants, so the input is down by that word with its own modifiers held, and with no others.
#[test]
fn add_binding_0x008937d0_binds_the_word_exactly_as_given() {
    let mut bindings = Bindings::default();
    bindings.add_binding(NumberedInput::FlyCamYaw, InputWord::key(0x11).with(Modifiers::SHIFT));
    let held = Held::keys([0x11]);
    assert!(down_with(&bindings, &held, Modifiers::SHIFT, NumberedInput::FlyCamYaw));
    for m in [Modifiers::NONE, Modifiers::ALT, Modifiers::SHIFT | Modifiers::CTRL] {
        assert!(!down_with(&bindings, &held, m, NumberedInput::FlyCamYaw));
    }
    assert!(!down_with(
        &bindings,
        &Held::default(),
        Modifiers::SHIFT,
        NumberedInput::FlyCamYaw
    ));
}

/// `AddBinding` 0x008937D0: the binding has no second key (`InputBinding(int)` 0x008910A0 stores 0 at +4), so the
/// one word alone makes the input down, and the input gives no axis pair (`AxisPair` 0x00892670).
#[test]
fn add_binding_0x008937d0_binds_a_single_key() {
    let mut bindings = Bindings::default();
    bindings.add_binding(NumberedInput::FlyCamPitch, InputWord::mouse(mouse::LEFT));
    let held = Held::buttons([mouse::LEFT]);
    let frame = bindings.read(&devices(&held, Modifiers::NONE), |_| true);
    assert_eq!(frame.down, vec![NumberedInput::FlyCamPitch]);
    assert!(frame.pairs.is_empty());
}

/// `AddBinding` 0x008937D0: `AppendBinding` 0x00892210 pushes onto the input's list (0x00698C30), so each word
/// added to an input keeps making it down, and one word added to two inputs makes both down.
#[test]
fn add_binding_0x008937d0_appends_beside_the_inputs_other_bindings() {
    let mut bindings = Bindings::default();
    bindings.add_binding(NumberedInput::FlyCamYaw, InputWord::key(0x11));
    bindings.add_binding(NumberedInput::FlyCamYaw, InputWord::key(0x12));
    bindings.add_binding(NumberedInput::FlyCamPitch, InputWord::key(0x12));
    for key in [0x11, 0x12] {
        let held = Held::keys([key]);
        assert!(down_with(&bindings, &held, Modifiers::NONE, NumberedInput::FlyCamYaw));
    }
    let held = Held::keys([0x12]);
    assert!(down_with(&bindings, &held, Modifiers::NONE, NumberedInput::FlyCamPitch));
}

/// `AddBindingPair` 0x008937F0: `InputBinding(int,int)` 0x008910C0 stores both words unchanged, with no modifier
/// variants, so the chord is down with the words' own modifiers held, and with no others.
#[test]
fn add_binding_pair_0x008937f0_binds_the_words_exactly_as_given() {
    let mut bindings = Bindings::default();
    bindings.add_binding_pair(
        NumberedInput::FlyCamYaw,
        InputWord::key(0x11).with(Modifiers::CTRL),
        InputWord::key(0x12).with(Modifiers::CTRL),
    );
    let held = Held::keys([0x11, 0x12]);
    assert!(down_with(&bindings, &held, Modifiers::CTRL, NumberedInput::FlyCamYaw));
    for m in [Modifiers::NONE, Modifiers::SHIFT, Modifiers::CTRL | Modifiers::ALT] {
        assert!(!down_with(&bindings, &held, m, NumberedInput::FlyCamYaw), "{m:?}");
    }
}

/// `AddBindingPair` 0x008937F0: the binding is a chord (the second word at +4, byte +9 set, 0x008910C0), so the
/// input is down while both words are and not by either alone.
#[test]
fn add_binding_pair_0x008937f0_is_down_only_while_both_words_are() {
    let mut bindings = Bindings::default();
    bindings.add_binding_pair(
        NumberedInput::FlyCamPitch,
        InputWord::mouse(mouse::LEFT),
        InputWord::mouse(mouse::RIGHT),
    );
    for (buttons, want) in [
        (vec![mouse::LEFT, mouse::RIGHT], true),
        (vec![mouse::LEFT], false),
        (vec![mouse::RIGHT], false),
        (vec![], false),
    ] {
        let held = Held::buttons(buttons.clone());
        assert_eq!(
            down_with(&bindings, &held, Modifiers::NONE, NumberedInput::FlyCamPitch),
            want,
            "{buttons:?}"
        );
    }
}

/// `AddBindingPair` 0x008937F0: `AppendBindingPair` 0x008922A0 pushes onto the input's list (0x00698C30), so the
/// input's earlier bindings still make it down, and the chord added after them does too.
#[test]
fn add_binding_pair_0x008937f0_appends_beside_the_inputs_other_bindings() {
    let mut bindings = Bindings::default();
    bindings.add_binding(NumberedInput::FlyCamYaw, InputWord::key(0x11));
    bindings.add_binding_pair(
        NumberedInput::FlyCamYaw,
        InputWord::mouse(mouse::LEFT),
        InputWord::mouse(mouse::RIGHT),
    );
    let key = Held::keys([0x11]);
    let chord = Held::buttons([mouse::LEFT, mouse::RIGHT]);
    assert!(down_with(&bindings, &key, Modifiers::NONE, NumberedInput::FlyCamYaw));
    assert!(down_with(&bindings, &chord, Modifiers::NONE, NumberedInput::FlyCamYaw));
}

/// `AddBindingPair` 0x008937F0 then `AxisPair` 0x00892670: as the input's first binding, the pair answers the two
/// words' values, first then second; added after a single key, the input has no pair.
#[test]
fn add_binding_pair_0x008937f0_first_binding_is_the_axis_pair() {
    let mut bindings = Bindings::default();
    bindings.add_binding_pair(
        NumberedInput::FlyCamYaw,
        InputWord::mouse(mouse::MOVE_X),
        InputWord::mouse(mouse::MOVE_Y),
    );
    bindings.add_binding(NumberedInput::FlyCamPitch, InputWord::key(0x11));
    bindings.add_binding_pair(
        NumberedInput::FlyCamPitch,
        InputWord::mouse(mouse::MOVE_X),
        InputWord::mouse(mouse::MOVE_Y),
    );
    let held = Held::default();
    let devices = Devices {
        motion: (3, -2),
        ..devices(&held, Modifiers::NONE)
    };
    let frame = bindings.read(&devices, |_| true);
    assert_eq!(frame.pairs, vec![(NumberedInput::FlyCamYaw, (3, -2))]);
}

/// `RegisterActions` 0x006E30D0 adds the pair 0x30000000, 0x30000001 to `CursorPosition` (0x2B) through
/// `AddBindingPair` 0x008937F0, so the built bindings answer the cursor as that input's axis pair.
#[test]
fn add_binding_pair_0x008937f0_gives_the_cursor_position_its_pair() {
    let bindings = Bindings::build(&ActionKeys::default());
    let held = Held::default();
    let devices = Devices {
        cursor: (12, 34),
        ..devices(&held, Modifiers::NONE)
    };
    let frame = bindings.read(&devices, |_| true);
    assert!(
        frame.pairs.contains(&(NumberedInput::CursorPosition, (12, 34))),
        "{:?}",
        frame.pairs
    );
}

/// `IsDown` 0x00892340 through the gate: an input the groups bar is neither down nor answers its pair.
#[test]
fn a_barred_input_is_not_down_and_has_no_pair() {
    let bindings = Bindings::build(&ActionKeys::default());
    let held = Held::default();
    let devices = Devices {
        cursor: (640, 360),
        ..devices(&held, Modifiers::NONE)
    };
    let open = bindings.read(&devices, |_| true);
    assert!(
        open.pairs.contains(&(NumberedInput::CursorPosition, (640, 360))),
        "{:?}",
        open.pairs
    );
    let barred = bindings.read(&devices, |input| input != NumberedInput::CursorPosition);
    assert!(
        barred
            .pairs
            .iter()
            .all(|(input, _)| *input != NumberedInput::CursorPosition)
    );
    assert!(open.down.is_empty() && barred.down.is_empty(), "nothing is held");
}

/// Fixture: `MoveCameraRight`'s bindings with the scancode 0x20 in slot 0 and, if given, a second key in slot 1.
fn camera_right(second: Option<InputWord>) -> Bindings {
    let mut keys = ActionKeys::default();
    assert!(keys.set_key(Action::MoveCameraRight, 0, InputWord::key(0x20)).is_some());
    if let Some(second) = second {
        assert!(keys.set_key(Action::MoveCameraRight, 1, second).is_some());
    }
    Bindings::build(&keys)
}

/// Fixture: whether `input` is down with `keys` held and no modifiers.
fn input_down(bindings: &Bindings, keys: Vec<u16>, input: NumberedInput) -> bool {
    let held = Held::keys(keys);
    down_with(bindings, &held, Modifiers::NONE, input)
}

/// `AddInputMapping` (0x00894C40): two bindings are appended to the input (`AppendBinding` 0x00892210, CALLs at
/// 0x00894C60 and 0x00894C7E) and tied to the action's slot 0 and slot 1 (`AddInputBindingEntries` 0x008944E0), so
/// the input is down while either slot's key is, and not with neither.
#[test]
fn add_input_mapping_0x00894c40_drives_the_input_by_both_of_the_actions_keys() {
    let bindings = camera_right(Some(InputWord::key(0x21)));
    assert!(
        input_down(&bindings, vec![0x20], NumberedInput::MoveCameraRight),
        "slot 0"
    );
    assert!(
        input_down(&bindings, vec![0x21], NumberedInput::MoveCameraRight),
        "slot 1"
    );
    assert!(
        !input_down(&bindings, vec![0x22], NumberedInput::MoveCameraRight),
        "no slot's key"
    );
}

/// `AddInputMapping` (0x00894C40): the bindings start with no key (the 0 stored at 0x00894C51 and 0x00894C6F), and
/// a slot left empty is never down, whatever is held.
#[test]
fn add_input_mapping_0x00894c40_an_empty_slot_is_never_down() {
    let bindings = Bindings::build(&ActionKeys::default());
    let held = Held {
        keys: vec![0x20, 0x21, 0x2A],
        buttons: vec![mouse::LEFT],
    };
    for m in Modifiers::every() {
        assert!(!down_with(&bindings, &held, m, NumberedInput::MoveCameraRight), "{m:?}");
    }
    let one = camera_right(None);
    assert!(
        !input_down(&one, vec![0x21], NumberedInput::MoveCameraRight),
        "slot 1 empty"
    );
}

/// `AddInputMapping` (0x00894C40): each call appends the action's bindings to its input after those it has, so an
/// action mapped to two inputs (`HighlightObjects`, `ObjectGlowEnabled` then `DisplayHealthBarFloaties`) drives
/// both, and neither mapping takes the other's place.
#[test]
fn add_input_mapping_0x00894c40_appends_to_each_input_mapped() {
    let mut keys = ActionKeys::default();
    assert!(
        keys.set_key(Action::HighlightObjects, 0, InputWord::key(0x20))
            .is_some()
    );
    let bindings = Bindings::build(&keys);
    assert!(input_down(&bindings, vec![0x20], NumberedInput::ObjectGlowEnabled));
    assert!(input_down(
        &bindings,
        vec![0x20],
        NumberedInput::DisplayHealthBarFloaties
    ));
}

/// `AddInputMapping` (0x00894C40): the action holds the bindings' indices (`AddInputBindingEntries` 0x008944E0), so
/// the input follows the action's keys: a key changed in a slot drives the input in the old one's place, and a key
/// taken by another action (`TakeKey` 0x00893BA0) leaves the binding empty.
#[test]
fn add_input_mapping_0x00894c40_follows_the_actions_keys() {
    let mut keys = ActionKeys::default();
    assert!(keys.set_key(Action::MoveCameraRight, 0, InputWord::key(0x20)).is_some());
    assert!(keys.set_key(Action::MoveCameraRight, 0, InputWord::key(0x21)).is_some());
    let changed = Bindings::build(&keys);
    assert!(input_down(&changed, vec![0x21], NumberedInput::MoveCameraRight));
    assert!(!input_down(&changed, vec![0x20], NumberedInput::MoveCameraRight));

    assert!(keys.set_key(Action::MoveCameraLeft, 0, InputWord::key(0x21)).is_some());
    let taken = Bindings::build(&keys);
    assert!(!input_down(&taken, vec![0x21], NumberedInput::MoveCameraRight));
    assert!(input_down(&taken, vec![0x21], NumberedInput::MoveCameraLeft));
}

/// `IsDown` 0x00892340: an input the groups bar (`AllowsInput` 0x0088EDE0 false, the return at 0x00892360) is not
/// down even with its key held.
#[test]
fn is_down_0x00892340_a_barred_input_is_not_down_though_held() {
    let bindings = camera_right(None);
    let held = Held::keys([0x20]);
    let devices = devices(&held, Modifiers::NONE);
    assert!(
        bindings
            .read(&devices, |_| true)
            .down
            .contains(&NumberedInput::MoveCameraRight)
    );
    let barred = bindings.read(&devices, |input| input != NumberedInput::MoveCameraRight);
    assert!(!barred.down.contains(&NumberedInput::MoveCameraRight));
}

/// `IsDown` 0x00892340: any one binding down makes the input down, whichever it is (0x008924C0); one that is up
/// does not clear it.
#[test]
fn is_down_0x00892340_any_binding_down_is_enough() {
    let bindings = camera_right(Some(InputWord::key(0x21)));
    for key in [0x20, 0x21] {
        let held = Held::keys([key]);
        let frame = bindings.read(&devices(&held, Modifiers::NONE), |_| true);
        assert!(frame.down.contains(&NumberedInput::MoveCameraRight), "key {key:#x}");
    }
}

/// `IsDown` 0x00892340: a single-key binding is down when its key's state answers true, the key held with exactly
/// the word's modifiers (`GetInputState` 0x0087DA50, `FUN_008973f0` at 0x008924B0).
#[test]
fn is_down_0x00892340_a_single_key_needs_its_key_with_exactly_its_modifiers() {
    let bindings = camera_right(Some(InputWord::key(0x20).with(Modifiers::SHIFT)));
    let held = Held::keys([0x20]);
    let down = |modifiers| {
        bindings
            .read(&devices(&held, modifiers), |_| true)
            .down
            .contains(&NumberedInput::MoveCameraRight)
    };
    assert!(down(Modifiers::NONE), "slot 0's plain key");
    assert!(down(Modifiers::SHIFT), "slot 1's Shift with it");
    assert!(!down(Modifiers::CTRL), "no binding names Ctrl");
}

/// `IsDown` 0x00892340: a binding with no key (0, the compare at 0x00892482) is skipped, even where a word of no
/// code would answer the modifiers held.
#[test]
fn is_down_0x00892340_a_binding_with_no_key_is_not_down() {
    let bindings = Bindings::build(&ActionKeys::default());
    let held = Held::keys([0x20]);
    let frame = bindings.read(&devices(&held, Modifiers::NONE), |_| true);
    assert!(
        !frame.down.contains(&NumberedInput::MoveCameraRight),
        "{:?}",
        frame.down
    );
}

/// `IsDown` 0x00892340: a chord (the flag at binding +9) is down only with both its keys answering true
/// (0x0089245E and 0x008924B0): `LookAndRunForward`'s two mouse buttons, under any modifiers.
#[test]
fn is_down_0x00892340_a_chord_needs_both_keys() {
    let bindings = Bindings::build(&ActionKeys::default());
    let down = |buttons: Vec<u16>, modifiers| {
        let held = Held::buttons(buttons);
        bindings
            .read(&devices(&held, modifiers), |_| true)
            .down
            .contains(&NumberedInput::LookAndRunForward)
    };
    assert!(!down(vec![mouse::LEFT], Modifiers::NONE));
    assert!(!down(vec![mouse::RIGHT], Modifiers::NONE));
    assert!(down(vec![mouse::LEFT, mouse::RIGHT], Modifiers::NONE));
    assert!(down(vec![mouse::LEFT, mouse::RIGHT], Modifiers::SHIFT));
}

/// `IsDown` 0x00892340: an input with no bindings is not down (false at 0x0089238A, the loop over at once).
#[test]
fn is_down_0x00892340_an_input_with_no_bindings_is_not_down() {
    let held = Held {
        keys: vec![0x20],
        buttons: vec![mouse::LEFT, mouse::RIGHT],
    };
    let frame = Bindings::default().read(&devices(&held, Modifiers::NONE), |_| true);
    assert!(frame.down.is_empty());
}

/// `IsDown` 0x00892340: a key the devices leave unanswered (a keyboard key up, the state's tag left at 3 by
/// `FUN_008973e0`) is not down (`FUN_008973f0` false for tag 3), though the modifiers held match the word's.
#[test]
fn is_down_0x00892340_an_unanswered_key_is_not_down() {
    let bindings = camera_right(None);
    let held = Held::default();
    let frame = bindings.read(&devices(&held, Modifiers::NONE), |_| true);
    assert!(!frame.down.contains(&NumberedInput::MoveCameraRight));
}

/// The eight modifier combinations, each by its bits (`MakeKeyboard` / `MakeMouse` ORs 0, 0x100000, 0x400000,
/// 0x200000, 0x500000, 0x600000, 0x300000, 0x700000 into the code).
const VARIANT_BITS: [u32; 8] = [
    0, 0x10_0000, 0x40_0000, 0x20_0000, 0x50_0000, 0x60_0000, 0x30_0000, 0x70_0000,
];

fn sorted(words: Vec<InputWord>) -> Vec<u32> {
    let mut bits: Vec<u32> = words.into_iter().map(|w| w.0).collect();
    bits.sort_unstable();
    bits
}

/// 0x00892858: without the flag the key is bound once, as given, its modifiers kept.
#[test]
fn bind_with_modifier_variants_0x00892850_without_the_flag_binds_the_key_as_given() {
    for key in [
        InputWord(0x1000_00C7),
        InputWord(0x1010_0000),
        InputWord(0x2040_000D),
        InputWord(0x4000_0003),
    ] {
        assert_eq!(bind_with_modifier_variants(key, false), vec![key]);
    }
}

/// 0x00892B1A: with the flag a keyboard key is bound under all eight modifier combinations of its code.
#[test]
fn bind_with_modifier_variants_0x00892850_binds_a_key_under_every_modifier() {
    let mut want: Vec<u32> = VARIANT_BITS.iter().map(|m| 0x1000_001E | m).collect();
    want.sort_unstable();
    assert_eq!(sorted(bind_with_modifier_variants(InputWord(0x1000_001E), true)), want);
}

/// 0x0089289C: with the flag a mouse word is bound under the same eight combinations.
#[test]
fn bind_with_modifier_variants_0x00892850_binds_a_mouse_button_under_every_modifier() {
    let mut want: Vec<u32> = VARIANT_BITS.iter().map(|m| 0x2000_000E | m).collect();
    want.sort_unstable();
    assert_eq!(sorted(bind_with_modifier_variants(InputWord(0x2000_000E), true)), want);
}

/// 0x0089287F, 0x00892D64: with the flag an axis or a numbered-input word is still bound once, as given.
#[test]
fn bind_with_modifier_variants_0x00892850_binds_an_axis_or_numbered_word_once() {
    for key in [InputWord(0x3000_0001), InputWord(0x4000_0003)] {
        assert_eq!(bind_with_modifier_variants(key, true), vec![key]);
    }
}

/// Through `Bindings::build` and `IsDown`: the any-modifier Bind of FlyCamMoveLeft (0x1000001E) and of
/// FlyCamDollyMode (the middle button) is down under every modifier held; up when the key is not.
#[test]
fn bind_with_modifier_variants_0x00892850_any_modifier_binds_are_down_whatever_is_held() {
    let bindings = Bindings::build(&ActionKeys::default());
    let key = Held::keys([0x1E]);
    let button = Held::buttons([mouse::MIDDLE]);
    for m in Modifiers::every() {
        let down = bindings.read(&devices(&key, m), |_| true).down;
        assert!(down.contains(&NumberedInput::FlyCamMoveLeft), "{m:?}");
        let down = bindings.read(&devices(&button, m), |_| true).down;
        assert!(down.contains(&NumberedInput::FlyCamDollyMode), "{m:?}");
        let none = Held::default();
        let down = bindings.read(&devices(&none, m), |_| true).down;
        assert!(!down.contains(&NumberedInput::FlyCamMoveLeft) && !down.contains(&NumberedInput::FlyCamDollyMode));
    }
}

/// Through `Bindings::build`: a Bind without the flag (ControlCameraIncreasePitch, 0x100000C7) is down only with
/// no modifier held, the key's own.
#[test]
fn bind_with_modifier_variants_0x00892850_an_exact_bind_needs_its_own_modifiers() {
    let bindings = Bindings::build(&ActionKeys::default());
    let key = Held::keys([0xC7]);
    for m in Modifiers::every() {
        let down = bindings.read(&devices(&key, m), |_| true).down;
        assert_eq!(
            down.contains(&NumberedInput::ControlCameraIncreasePitch),
            m == Modifiers::NONE,
            "{m:?}"
        );
    }
}

/// 0x00893796: without the flag the pair is bound once, as given, each word with its own modifiers, first first.
#[test]
fn bind_pair_with_modifier_variants_0x00892dc0_without_the_flag_binds_the_pair_as_given() {
    let (first, second) = (InputWord(0x2010_000C), InputWord(0x2040_000D));
    assert_eq!(
        bind_pair_with_modifier_variants(first, second, false),
        vec![(first, second)]
    );
    let (x, y) = (InputWord(0x1000_001E), InputWord(0x2000_000D));
    assert_eq!(bind_pair_with_modifier_variants(x, y, false), vec![(x, y)]);
}

/// 0x00892E0E, 0x008932C6: with the flag a mouse or keyboard pair is bound under all eight combinations, the same
/// modifiers on both words.
#[test]
fn bind_pair_with_modifier_variants_0x00892dc0_binds_the_pair_under_every_modifier() {
    for (first, second) in [
        (InputWord(0x2000_000C), InputWord(0x2000_000D)),
        (InputWord(0x1000_001E), InputWord(0x1000_0020)),
    ] {
        let mut got: Vec<(u32, u32)> = bind_pair_with_modifier_variants(first, second, true)
            .into_iter()
            .map(|(a, b)| (a.0, b.0))
            .collect();
        got.sort_unstable();
        let mut want: Vec<(u32, u32)> = VARIANT_BITS.iter().map(|m| (first.0 | m, second.0 | m)).collect();
        want.sort_unstable();
        assert_eq!(got, want);
    }
}

/// 0x00892DF0, 0x00893763: with the flag an axis or numbered-input first word binds the pair once, as given.
#[test]
fn bind_pair_with_modifier_variants_0x00892dc0_binds_an_axis_or_numbered_pair_once() {
    for (first, second) in [
        (InputWord(0x3000_0000), InputWord(0x3000_0001)),
        (InputWord(0x4000_0000), InputWord(0x4000_0001)),
    ] {
        assert_eq!(
            bind_pair_with_modifier_variants(first, second, true),
            vec![(first, second)]
        );
    }
}

/// `IsDown` 0x00892340 over the chord: LookAndRunForward (left and right button) is down only with both held,
/// under any modifiers; one button alone is not enough.
#[test]
fn bind_pair_with_modifier_variants_0x00892dc0_the_chord_needs_both_words_down() {
    let bindings = Bindings::build(&ActionKeys::default());
    for m in Modifiers::every() {
        for (buttons, want) in [
            (vec![mouse::LEFT, mouse::RIGHT], true),
            (vec![mouse::LEFT], false),
            (vec![mouse::RIGHT], false),
            (vec![], false),
        ] {
            let held = Held::buttons(buttons.clone());
            let down = bindings.read(&devices(&held, m), |_| true).down;
            assert_eq!(
                down.contains(&NumberedInput::LookAndRunForward),
                want,
                "{m:?} {buttons:?}"
            );
        }
    }
}

/// `AxisPair` 0x00892670 reads the input's first binding: the chord's modifier-free variant, first word then
/// second. With no modifier held, the left and right buttons answer in that order; under Shift that variant is up.
#[test]
fn bind_pair_with_modifier_variants_0x00892dc0_the_first_binding_is_the_modifier_free_pair() {
    let first = bind_pair_with_modifier_variants(InputWord(0x2000_000C), InputWord(0x2000_000D), true)[0];
    assert_eq!(first, (InputWord(0x2000_000C), InputWord(0x2000_000D)));
    let bindings = Bindings::build(&ActionKeys::default());
    let pair = |buttons: Vec<u16>, m| {
        let held = Held::buttons(buttons);
        bindings
            .read(&devices(&held, m), |_| true)
            .pairs
            .into_iter()
            .find(|(input, _)| *input == NumberedInput::LookAndRunForward)
            .map(|(_, v)| v)
    };
    assert_eq!(pair(vec![mouse::LEFT], Modifiers::NONE), Some((1, 0)));
    assert_eq!(pair(vec![mouse::RIGHT], Modifiers::NONE), Some((0, 1)));
    assert_eq!(pair(vec![mouse::LEFT, mouse::RIGHT], Modifiers::SHIFT), Some((0, 0)));
}

/// `AppendBinding` 0x00892210 and `AppendBindingPair` 0x008922A0 (0x00892DC0): the variants and the chord join the
/// input's other bindings. FlyCamMoveForward is down by its
/// key 0x11 under any modifier and, apart, by its left-and-right-button chord.
#[test]
fn bind_with_modifier_variants_0x00892850_appends_beside_the_inputs_other_bindings() {
    let bindings = Bindings::build(&ActionKeys::default());
    let key = Held::keys([0x11]);
    let chord = Held::buttons([mouse::LEFT, mouse::RIGHT]);
    for m in [Modifiers::NONE, Modifiers::SHIFT | Modifiers::ALT] {
        assert!(
            bindings
                .read(&devices(&key, m), |_| true)
                .down
                .contains(&NumberedInput::FlyCamMoveForward)
        );
        assert!(
            bindings
                .read(&devices(&chord, m), |_| true)
                .down
                .contains(&NumberedInput::FlyCamMoveForward)
        );
    }
}
