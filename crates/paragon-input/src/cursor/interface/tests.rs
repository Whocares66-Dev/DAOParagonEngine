use super::*;
use crate::cursor::{Early, early};

/// `GUISystem::SetCursor` 0x00523960, a row each (the name, the interface's cursor, the platform's): a name that is
/// not empty goes to the platform's set as it was given (0x005239A6), its case and its spaces kept, whatever the
/// interface's own cursor is; the empty name (0x00ADEF14) is replaced by the interface's own cursor, +0x104
/// (0x00523988), whatever that holds, the empty cursor a movie's `SetCursor` (0x0051C420) left included, not
/// "standard". While dragging, the interface's default is "hand2" (`interface_default`), and the empty name is
/// given it; a name asked for is not.
#[test]
fn set_cursor_0x00523960_gives_the_empty_name_the_interfaces_cursor() {
    for (name, interface, want) in [
        ("Hand2", "ibeam", "Hand2"),
        ("pickup_pressed", STANDARD, "pickup_pressed"),
        (" ", "ibeam", " "),
        ("standard", "Hand", "standard"),
        ("", "Hand", "Hand"),
        ("", "ibeam", "ibeam"),
        ("", STANDARD, STANDARD),
        ("", "", ""),
    ] {
        assert_eq!(set_cursor(name, interface), want, "{name:?} {interface:?}");
    }
    // The interface's default as `ScaleformManager::Update` makes it from a topmost movie that asked for the empty
    // name.
    let interface = interface_default(true, None, Some(s("")), false, s(STANDARD));
    assert_eq!(set_cursor("", &interface), "");
    let interface = interface_default(true, None, Some(s("ibeam")), true, s(STANDARD));
    assert_eq!(set_cursor("", &interface), "hand2");
    assert_eq!(set_cursor("invalid_move", &interface), "invalid_move");
}

/// `DragonAgeGUISystem::SetDefaultCursorName` 0x0060BBC0: while `GUI.Dragging` (+0x194) is set, the name stored is
/// "hand2" whatever is given: a movie's own cursor, "standard" and the empty name alike; with no drag the name
/// given goes to `GUISystem::SetDefaultCursorName` 0x005239B0 as it is, the empty name included.
#[test]
fn set_default_cursor_name_0x0060bbc0_stores_the_closed_hand_while_dragging() {
    assert_eq!(DRAG_CURSOR, "hand2");
    for name in ["Hand", STANDARD, "", "ibeam", " Hand2 ", "hand2"] {
        assert_eq!(set_default_cursor_name(s(name), true), DRAG_CURSOR);
        assert_eq!(set_default_cursor_name(s(name), false), name);
    }
}

/// `ScaleformManager::Update` 0x00516760's default cursor, a row each (the pointer under a movie, the capture
/// movie's cursor, the front movie's, dragging, the default kept, the default after):
/// - with no movie under the pointer and no capture (`MouseOverInterface` 0x00511420 false, the jump at
///   0x0051684B), the default is set to "standard" (0x00AE0DB8, slot 0x114 at 0x005168E2), whatever was kept and
///   whatever a front movie asked for: the pointer left every movie, the movie's last request is no longer shown;
/// - 0x0051687A..0x00516898: a capture movie (+0xA0) gives its cursor over the front movie's, and with the pointer
///   over no movie, since the capture alone makes `MouseOverInterface` true (0x00511438): a press taken by a movie
///   keeps that movie's cursor wherever the pointer goes;
/// - 0x0051686D..0x005168AF: over the interface with no capture, the default is the front movie's cursor (the hit
///   list's back), its empty name included: a movie's own rollover cursor (the quickbar's hand) is what the pointer
///   shows over it;
/// - `TEST EDX, EDX / JZ` at 0x0051689C: over the interface with no capture and an empty hit list nothing is set,
///   slot 0x114 (0x0060BBC0) is not called, and the kept default stays as it is, an empty one too, even while
///   dragging;
/// - each of the three sets goes through slot 0x114 (`SetDefaultCursorName` 0x0060BBC0): while dragging every one
///   is [`DRAG_CURSOR`], "standard" included.
#[test]
fn update_0x00516760_sets_the_default_cursor() {
    let (hand, pan, ibeam, empty) = (Some("Hand"), Some("panning_h"), Some("ibeam"), Some(""));
    let rows = [
        (false, None, None, false, "Hand", STANDARD),
        (false, None, None, false, "ibeam", STANDARD),
        (false, None, None, false, "", STANDARD),
        (false, None, None, false, STANDARD, STANDARD),
        (false, None, hand, false, "Hand", STANDARD),
        (false, None, hand, false, "", STANDARD),
        (true, pan, hand, false, STANDARD, "panning_h"),
        (false, pan, None, false, STANDARD, "panning_h"),
        (true, empty, hand, false, STANDARD, ""),
        (true, None, hand, false, STANDARD, "Hand"),
        (true, None, ibeam, false, STANDARD, "ibeam"),
        (true, None, Some(STANDARD), false, "Hand", STANDARD),
        (true, None, empty, false, "Hand", ""),
        (true, None, None, false, "Hand", "Hand"),
        (true, None, None, false, "", ""),
        (true, None, None, false, "ibeam", "ibeam"),
        (true, None, None, true, "ibeam", "ibeam"),
        (true, None, None, true, STANDARD, STANDARD),
        (false, None, None, true, "Hand", DRAG_CURSOR),
        (true, None, hand, true, STANDARD, DRAG_CURSOR),
        (true, pan, None, true, STANDARD, DRAG_CURSOR),
        (true, pan, hand, true, "kept", DRAG_CURSOR),
    ];
    for (under, capture, front, dragging, kept, want) in rows {
        let got = interface_default(under, capture.map(s), front.map(s), dragging, s(kept));
        assert_eq!(got, want, "{under} {capture:?} {front:?} {dragging} {kept:?}");
    }
    assert_eq!(early(None, true, false, false), Early::Interface);
}

fn s(v: &str) -> String {
    v.to_owned()
}
