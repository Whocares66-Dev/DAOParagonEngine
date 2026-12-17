use super::*;

/// `GetCursorEdge` (0x004139C0), a row each (the client point, the back buffer, the edge): no client point
/// (GetCursorPos or ScreenToClient failed) is false, no edge. x under 1 (0 or off the left) is -1; x from the back
/// buffer's width less 1 (slot 0x40), on or past it, is 1; under it 0. y under 1 is -1 (the top: y counts down); y
/// from the back buffer's height less 1 (slot 0x3C) is 1 (the bottom); under it 0. Each axis on its own, x against
/// the width and y against the height (a corner is both; a point past the height but inside the width is not a
/// right edge).
#[test]
fn get_cursor_edge_0x004139c0_reads_each_axis_against_the_back_buffer() {
    const HD: [i32; 2] = [1920, 1080];
    const SVGA: [i32; 2] = [800, 600];
    let rows = [
        (None, HD, None),
        (Some([0, 500]), HD, Some([-1, 0])),
        (Some([-40, 500]), HD, Some([-1, 0])),
        (Some([1, 500]), HD, Some([0, 0])),
        (Some([1919, 500]), HD, Some([1, 0])),
        (Some([2500, 500]), HD, Some([1, 0])),
        (Some([1918, 500]), HD, Some([0, 0])),
        (Some([900, 0]), HD, Some([0, -1])),
        (Some([900, -3]), HD, Some([0, -1])),
        (Some([900, 1]), HD, Some([0, 0])),
        (Some([900, 1079]), HD, Some([0, 1])),
        (Some([900, 1300]), HD, Some([0, 1])),
        (Some([900, 1078]), HD, Some([0, 0])),
        (Some([0, 0]), SVGA, Some([-1, -1])),
        (Some([799, 599]), SVGA, Some([1, 1])),
        (Some([0, 599]), SVGA, Some([-1, 1])),
        (Some([700, 300]), SVGA, Some([0, 0])),
        (Some([300, 700]), SVGA, Some([0, 1])),
    ];
    for (point, back_buffer, edge) in rows {
        assert_eq!(
            get_cursor_edge(point, back_buffer),
            edge,
            "{point:?} on {back_buffer:?}"
        );
    }
}

fn platform(full_screen: bool, clipped: bool) -> Platform {
    Platform { full_screen, clipped }
}

/// `PumpMessages` (0x004147D5) each frame, a row each (full screen, clipped, held; the clip asked; clipped after):
/// - Full screen (+0x5F set): vtable +0x2C, `ClipCursorToWindow` 0x00413900, clips the cursor to the window's
///   client area (0x0041398E) and marks the clip (+0x5D, 0x00413995), every frame again, not only the first.
/// - With the cursor held (+0x5E), `ClipCursorToWindow` keeps the rect for the hold's release (0x00413971) and
///   applies no clip, but still marks it (+0x5D, 0x0041397E).
/// - Not full screen: vtable +0x30, `UnclipCursor` 0x004139A0, lets go of the platform's own clip
///   (`ClipCursor(NULL)`) and clears the mark; the cursor held, it releases nothing (the `CMP [+0x5E]` skips
///   `ClipCursor`), so the orbit's lock stays, but the mark is cleared.
/// - Not full screen and nothing clipped by the platform: `UnclipCursor` does nothing, so a frame does not touch
///   the cursor's grab (a grab made elsewhere is not released).
#[test]
fn pump_messages_0x004147b0_clips_full_screen_and_lets_go_windowed() {
    use CursorClip::{Confined, None as Free};
    let rows = [
        (true, false, false, Some(Confined), true),
        (true, true, false, Some(Confined), true),
        (true, false, true, None, true),
        (false, true, false, Some(Free), false),
        (false, true, true, None, false),
        (false, false, false, None, false),
        (false, false, true, None, false),
    ];
    for (full_screen, clipped, held, clip, after) in rows {
        let mut p = platform(full_screen, clipped);
        assert_eq!(p.pump_cursor(held), clip, "{p:?} held {held}");
        assert_eq!(p.clipped, after, "{p:?} held {held}");
    }
}

/// The hold and the clip together: a clip marked during a hold is applied on the first frame after the hold ends,
/// and a windowed frame after a full-screen clip lets it go once only.
#[test]
fn a_clip_marked_while_held_is_applied_once_the_hold_ends() {
    let mut p = platform(true, false);
    assert_eq!(p.pump_cursor(true), None);
    assert_eq!(p.pump_cursor(false), Some(CursorClip::Confined));
    p.full_screen = false;
    assert_eq!(p.pump_cursor(false), Some(CursorClip::None));
    assert_eq!(p.pump_cursor(false), None);
}

/// HoldCursor (0x00414630) hides the device point once per hold. ReleaseCursor
/// (0x00414700) restores the client point and the platform's clip, if any.
#[test]
fn cursor_hold_and_release_0x00414630_are_idempotent() {
    use crate::input::bindings::held_cursor_point;
    for (full_screen, clipped, release) in [
        (false, false, CursorClip::None),
        (false, true, CursorClip::Confined),
        (true, false, CursorClip::None),
        (true, true, CursorClip::Confined),
    ] {
        let p = platform(full_screen, clipped);
        let mut held = false;
        let at = Some((640, 360));
        assert_eq!(p.release_cursor(&mut held), None);
        assert!(!held);
        assert_eq!(held_cursor_point(held, at), (640, 360));
        assert!(p.hold_cursor(&mut held));
        assert!(held);
        assert_eq!(held_cursor_point(held, at), (-1, -1));
        assert!(!p.hold_cursor(&mut held));
        assert!(!p.hold_cursor(&mut held));
        assert!(held);
        assert_eq!(held_cursor_point(held, Some((3, 4))), (-1, -1));
        assert_eq!(p.release_cursor(&mut held), Some(release));
        assert!(!held);
        assert_eq!(held_cursor_point(held, at), (640, 360));
        assert_eq!(p.release_cursor(&mut held), None);
        assert!(p.hold_cursor(&mut held));
        assert!(held);
    }
}

/// PumpMessages (0x004147B0) can change the clip during a hold. ReleaseCursor
/// (0x00414700) reads the new clip even though the hold prevented applying it.
#[test]
fn release_cursor_restores_the_latest_clip() {
    for (full_screen, clipped, release) in [(true, false, CursorClip::Confined), (false, true, CursorClip::None)] {
        let mut p = platform(full_screen, clipped);
        let mut held = false;
        assert!(p.hold_cursor(&mut held));
        assert_eq!(p.pump_cursor(held), None);
        assert_eq!(p.clipped, full_screen);
        assert!(!p.hold_cursor(&mut held));
        assert_eq!(p.release_cursor(&mut held), Some(release));
        assert!(!held);
    }
}

/// OnWindowMessage (0x00414970) clips only in full screen on these messages.
/// A hold defers the clip but still records it (0x00413900).
#[test]
fn move_size_focus_and_activation_confine_the_full_screen_cursor() {
    for message in [
        WindowMessage::Move,
        WindowMessage::Size,
        WindowMessage::SetFocus,
        WindowMessage::Activate(true),
    ] {
        for (full_screen, clipped, mut held, clip, after) in [
            (true, false, false, Some(CursorClip::Confined), true),
            (true, false, true, None, true),
            (false, false, false, None, false),
            (false, true, false, None, true),
        ] {
            let mut p = platform(full_screen, clipped);
            let before = held;
            assert_eq!(p.on_window_message(message, &mut held), clip, "{message:?}");
            assert_eq!(p, platform(full_screen, after), "{message:?}");
            assert_eq!(held, before, "{message:?}");
        }
    }
}

/// WM_ACTIVATE to inactive (`OnWindowMessage` 0x00414970): ReleaseCursor (+0x38, 0x00414A1D) ends the hold, then
/// UnclipCursor (+0x30, 0x00414A26), the hold gone, lets go of the platform's clip: the cursor free and both marks
/// cleared, the full-screen option untouched. Clipped and not held, the clip alone is let go.
#[test]
fn deactivation_ends_the_hold_then_lets_go_of_the_clip() {
    for (full_screen, clipped) in [(true, true), (false, true), (true, false), (false, false)] {
        let mut p = platform(full_screen, clipped);
        let mut held = true;
        assert_eq!(
            p.on_window_message(WindowMessage::Activate(false), &mut held),
            Some(CursorClip::None),
            "full screen {full_screen}, clipped {clipped}"
        );
        assert!(!held && !p.clipped, "full screen {full_screen}, clipped {clipped}");
        assert_eq!(p.full_screen, full_screen, "the option is not touched");
    }
    let mut p = platform(true, true);
    let mut held = false;
    assert_eq!(
        p.on_window_message(WindowMessage::Activate(false), &mut held),
        Some(CursorClip::None)
    );
    assert!(!p.clipped);
}

/// WM_KILLFOCUS (`OnWindowMessage` 0x00414970): UnclipCursor (+0x30) alone (0x00414B8A): the clip mark cleared, the
/// clip let go unless the cursor is held, the hold kept; with no clip, nothing.
#[test]
fn kill_focus_lets_go_of_the_clip_but_not_the_hold() {
    let mut p = platform(true, true);
    let mut held = false;
    assert_eq!(
        p.on_window_message(WindowMessage::KillFocus, &mut held),
        Some(CursorClip::None)
    );
    assert!(!p.clipped);
    let mut p = platform(true, true);
    let mut held = true;
    assert_eq!(p.on_window_message(WindowMessage::KillFocus, &mut held), None);
    assert!(held && !p.clipped);
    let mut p = platform(true, false);
    let mut held = false;
    assert_eq!(p.on_window_message(WindowMessage::KillFocus, &mut held), None);
}

/// WM_ACTIVATE to inactive with nothing held and nothing clipped: ReleaseCursor's +0x5E test (0x00414703) and
/// UnclipCursor's +0x5D test both do nothing, so the grab is left as it is.
#[test]
fn deactivation_with_nothing_held_or_clipped_leaves_the_cursor_alone() {
    for full_screen in [false, true] {
        let mut p = platform(full_screen, false);
        let mut held = false;
        assert_eq!(p.on_window_message(WindowMessage::Activate(false), &mut held), None);
        assert_eq!(p, platform(full_screen, false));
    }
}

/// A deactivation does not stop the frame's clip: on full screen, the next `PumpMessages` (0x004147B0) clips again.
#[test]
fn the_next_full_screen_frame_clips_again_after_a_deactivation() {
    let mut p = platform(true, true);
    let mut held = true;
    p.on_window_message(WindowMessage::Activate(false), &mut held);
    p.on_window_message(WindowMessage::KillFocus, &mut held);
    assert!(!p.clipped);
    assert_eq!(p.pump_cursor(held), Some(CursorClip::Confined));
    assert!(p.clipped);
}
