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

/// `HoldCursor` 0x00414630 with +0x5E already set jumps to the end (0x00414636-0x0041463A): no clip, no
/// ShowCursor, nothing written; no hold is taken and the byte stays set.
#[test]
fn holding_a_held_cursor_takes_no_hold() {
    for (full_screen, clipped) in [(false, false), (false, true), (true, false), (true, true)] {
        let p = platform(full_screen, clipped);
        let mut held = true;
        assert!(!p.hold_cursor(&mut held));
        assert!(held);
        assert_eq!(p, platform(full_screen, clipped));
    }
}

/// Not held: the clip, the hidden cursor and +0x5E = 1 (0x004146C3-0x004146F4), whatever the platform's own clip
/// (+0x5D) and full screen (+0x5F), which the function reads nowhere and leaves as they are.
#[test]
fn holding_marks_the_hold_whatever_the_platforms_clip() {
    for (full_screen, clipped) in [(false, false), (false, true), (true, false), (true, true)] {
        let p = platform(full_screen, clipped);
        let mut held = false;
        assert!(p.hold_cursor(&mut held));
        assert!(held);
        assert_eq!(p, platform(full_screen, clipped));
    }
}

/// The gate reads the byte the hold wrote: a second call takes nothing, and after `ReleaseCursor` (0x00414700)
/// clears +0x5E the hold is taken again.
#[test]
fn a_hold_is_taken_once_until_its_release() {
    let p = platform(false, false);
    let mut held = false;
    assert!(p.hold_cursor(&mut held));
    assert!(!p.hold_cursor(&mut held));
    assert!(!p.hold_cursor(&mut held));
    assert_eq!(p.release_cursor(&mut held), Some(CursorClip::None));
    assert!(p.hold_cursor(&mut held));
    assert!(held);
}

/// `SetHeldCursorPoint` (0x0087DF00) given -1, -1 (0x004146C9-0x004146E7): the device's point, the client's before
/// the hold, reads -1, -1 once it is taken, whatever the window's cursor (`held_cursor_point`, which reads the
/// hold).
#[test]
fn holding_writes_the_devices_point_minus_one() {
    use crate::input::bindings::{NO_CURSOR_POINT, held_cursor_point};
    let mut held = false;
    assert_eq!(held_cursor_point(held, Some((640, 360))), (640, 360));
    platform(false, false).hold_cursor(&mut held);
    assert_eq!(held_cursor_point(held, Some((640, 360))), NO_CURSOR_POINT);
    assert_eq!(held_cursor_point(held, Some((3, 4))), NO_CURSOR_POINT);
    assert_eq!(NO_CURSOR_POINT, (-1, -1));
}

/// A clip the platform makes while the hold lasts (`ClipCursorToWindow` 0x00413900, +0x5E set at 0x0041395B) is not
/// applied over the hold's 1 x 1 clip, only marked (+0x5D) for the release.
#[test]
fn the_platforms_clip_does_not_replace_the_holds() {
    let mut p = platform(true, false);
    let mut held = false;
    assert!(p.hold_cursor(&mut held));
    assert_eq!(p.pump_cursor(held), None);
    assert!(p.clipped);
    assert!(!p.hold_cursor(&mut held));
}

/// `ReleaseCursor` 0x00414700 with +0x5E clear jumps to the end (0x00414703-0x00414707): no clip, no ShowCursor,
/// nothing written, whatever the platform's clip.
#[test]
fn releasing_a_cursor_not_held_does_nothing() {
    for clipped in [false, true] {
        let p = platform(true, clipped);
        let mut held = false;
        assert_eq!(p.release_cursor(&mut held), None);
        assert!(!held);
        assert_eq!(p, platform(true, clipped));
    }
}

/// `ReleaseCursor` 0x00414700, held, by the platform's clip (+0x5D): set, `ClipCursor(+0x34)`, the client area kept
/// for the hold (0x0041470F); clear, `ClipCursor(NULL)` (0x00414715). Either way `ShowCursor(TRUE)` (0x00414737),
/// which the rule asks for by returning a clip, whichever clip it is.
#[test]
fn releasing_gives_back_the_platforms_clip_or_frees_the_cursor_and_shows_it() {
    for full_screen in [false, true] {
        for (clipped, clip) in [(true, CursorClip::Confined), (false, CursorClip::None)] {
            let mut held = true;
            assert_eq!(platform(full_screen, clipped).release_cursor(&mut held), Some(clip));
        }
    }
}

/// Held: +0x5E cleared (0x0041473F); the platform's own clip mark (+0x5D) is not touched, and a second release does
/// nothing.
#[test]
fn releasing_clears_the_hold() {
    let p = platform(true, true);
    let mut held = true;
    p.release_cursor(&mut held);
    assert!(!held);
    assert!(p.clipped);
    assert_eq!(p.release_cursor(&mut held), None);
}

/// Held: `SetHeldCursorPoint(+0x94)` (0x0041471D-0x00414732): the device's point is the client's again, no longer
/// -1, -1 (`held_cursor_point`, which reads the hold).
#[test]
fn releasing_gives_the_device_the_client_point_again() {
    use crate::input::bindings::{NO_CURSOR_POINT, held_cursor_point};
    let mut held = true;
    assert_eq!(held_cursor_point(held, Some((640, 360))), NO_CURSOR_POINT);
    platform(false, false).release_cursor(&mut held);
    assert_eq!(held_cursor_point(held, Some((640, 360))), (640, 360));
}

/// A clip `ClipCursorToWindow` made while held (kept at +0x34, marked +0x5D) is the one the release gives back.
#[test]
fn a_clip_made_while_held_is_given_back_by_the_release() {
    let mut p = platform(true, false);
    assert_eq!(p.pump_cursor(true), None);
    let mut held = true;
    assert_eq!(p.release_cursor(&mut held), Some(CursorClip::Confined));
}

/// A clip `UnclipCursor` (0x004139A0) let go of while held (+0x5D cleared at 0x004139B7, no `ClipCursor`) is not
/// given back: the release reads the mark, not the rect kept at +0x34, and frees the cursor (0x00414715).
#[test]
fn a_clip_let_go_while_held_is_not_given_back_by_the_release() {
    let mut p = platform(false, true);
    let mut held = true;
    assert_eq!(p.pump_cursor(held), None);
    assert_eq!(p.release_cursor(&mut held), Some(CursorClip::None));
    assert!(!held);
}

/// WM_MOVE, WM_SIZE and WM_SETFOCUS on a full-screen platform: vtable +0x2C (0x00414B70-0x00414B81), the cursor
/// confined to the window and the clip marked; held, the clip marked but not applied.
#[test]
fn move_size_and_set_focus_clip_the_cursor_when_full_screen() {
    for message in [WindowMessage::Move, WindowMessage::Size, WindowMessage::SetFocus] {
        let mut p = platform(true, false);
        let mut held = false;
        assert_eq!(
            p.on_window_message(message, &mut held),
            Some(CursorClip::Confined),
            "{message:?}"
        );
        assert!(p.clipped, "{message:?}");
        let mut p = platform(true, false);
        let mut held = true;
        assert_eq!(p.on_window_message(message, &mut held), None, "{message:?}");
        assert!(p.clipped && held, "{message:?}");
    }
}

/// The same messages on a windowed platform: 0x00414B74 returns at once, nothing clipped or let go.
#[test]
fn move_size_and_set_focus_do_nothing_when_windowed() {
    for message in [WindowMessage::Move, WindowMessage::Size, WindowMessage::SetFocus] {
        for clipped in [false, true] {
            let mut p = platform(false, clipped);
            let mut held = false;
            assert_eq!(p.on_window_message(message, &mut held), None, "{message:?}");
            assert_eq!(p, platform(false, clipped), "{message:?}");
        }
    }
}

/// WM_ACTIVATE to active: full screen, vtable +0x2C (0x00414A5D); windowed, nothing (0x00414A54).
#[test]
fn activation_clips_the_cursor_only_when_full_screen() {
    let mut p = platform(true, false);
    let mut held = false;
    assert_eq!(
        p.on_window_message(WindowMessage::Activate(true), &mut held),
        Some(CursorClip::Confined)
    );
    assert!(p.clipped);
    let mut p = platform(false, false);
    assert_eq!(p.on_window_message(WindowMessage::Activate(true), &mut held), None);
    assert!(!p.clipped);
    // Activation never ends a hold.
    let mut p = platform(true, false);
    let mut held = true;
    assert_eq!(p.on_window_message(WindowMessage::Activate(true), &mut held), None);
    assert!(held && p.clipped);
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
