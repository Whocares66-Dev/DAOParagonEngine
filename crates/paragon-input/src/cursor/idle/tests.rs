use super::*;

/// GameMode::Enter (0x00694AE0) seeds both the pointer and three seconds of still time.
/// UpdateIdleCursor (0x00694880) hides on every subsequent frame strictly past three seconds.
#[test]
fn each_enter_seeds_the_idle_cursor_at_the_current_position() {
    let mut idle = Idle::default();
    for at in [(7, 3), (8, 3), (1, 1)] {
        idle.enter(at);
        assert_eq!(idle.step(at, 0.0), None);
        assert_eq!(idle.step(at, 0.01), Some("hidden_cursor"));
        assert_eq!(idle.step(at, 0.01), Some("hidden_cursor"));
        for _ in 0..5 {
            assert_eq!(idle.step(at, 0.0), Some("hidden_cursor"));
        }
        let moved = (at.0 + 1, at.1);
        assert_eq!(idle.step(moved, 0.1), Some("standard"));
        assert_eq!(idle.step(moved, 0.1), None);
    }
}

/// `GameMode::UpdateIdleCursor` 0x00694880: a pointer moved in either coordinate alone (0x006948C7, 0x006948D0)
/// sets "standard" and the idle time back to 0 (0x006948E1), even when the idle time was already past the hide
/// time.
#[test]
fn update_idle_cursor_0x00694880_a_move_in_either_axis_shows_standard_and_restarts() {
    let mut idle = Idle::default();
    idle.enter((4, 4));
    assert_eq!(idle.step((5, 4), 10.0), Some(STANDARD));
    assert_eq!(idle.step((5, 5), 10.0), Some(STANDARD));
    // The idle time restarted from 0: a still pointer is not hidden until it is over the hide time again.
    assert_eq!(idle.step((5, 5), 2.0), None);
}

/// UpdateIdleCursor (0x00694880) accumulates only still frames, including a zero-length frame.
/// At three seconds exactly, the cursor stays visible.
#[test]
fn movement_restarts_the_three_second_timeout() {
    for (first, second, extra) in [(0.0, 3.0, 0.5), (1.0, 2.0, 0.25), (2.0, 1.0, 0.5)] {
        let mut idle = Idle::default();
        idle.enter((7, 3));
        assert_eq!(idle.step((7, 3), 0.1), Some("hidden_cursor"));
        assert_eq!(idle.step((8, 3), 0.25), Some("standard"));
        assert_eq!(idle.step((8, 3), first), None);
        assert_eq!(idle.step((8, 3), second), None);
        assert_eq!(idle.step((8, 3), extra), Some("hidden_cursor"));
        assert_eq!(idle.step((8, 4), 0.1), Some("standard"));
    }
}

/// `GameMode::UpdateIdleCursor` 0x00694880: the pointer is stored on both paths (0x00694973, 0x00694976), so the
/// next frame compares with this one's, not with where it was when last shown or hidden.
#[test]
fn update_idle_cursor_0x00694880_stores_the_pointer_every_frame() {
    let mut idle = Idle::default();
    assert_eq!(idle.step((0, 0), 0.1), Some(STANDARD));
    assert_eq!(idle.step((1, 0), 0.1), Some(STANDARD));
    // Compared with (1, 0), not (0, 0): still.
    assert_eq!(idle.step((1, 0), 0.1), None);
    // Back to (0, 0) is a move again.
    assert_eq!(idle.step((0, 0), 0.1), Some(STANDARD));
    // Stored on the still path too: still past the hide time, then hidden, then the same spot stays still.
    assert_eq!(idle.step((0, 0), IDLE_HIDE_TIME + 1.0), Some("hidden_cursor"));
    assert_eq!(idle.step((0, 0), 0.0), Some("hidden_cursor"));
}
