use super::*;

/// A conversation hides the cursor when it has not moved for three seconds, and shows it on the next move
/// (`GameMode::UpdateIdleCursor` 0x00694880).
#[test]
fn a_still_pointer_in_a_conversation_is_hidden_after_three_seconds() {
    let mut idle = Idle::default();
    assert_eq!(idle.step((5, 5), 0.1), Some("standard"));
    assert_eq!(idle.step((5, 5), 1.0), None);
    assert_eq!(idle.step((5, 5), 1.0), None);
    assert_eq!(idle.step((5, 5), 1.5), Some("hidden_cursor"));
    assert_eq!(idle.step((6, 5), 0.1), Some("standard"));
    assert_eq!(idle.step((6, 5), 0.1), None);
    // A mode entered with the pointer still hides it on its first frame (0x0069490E).
    idle.enter((6, 5));
    assert_eq!(idle.step((6, 5), 1.0), Some("hidden_cursor"));
}

/// The host's frame of the idle cursor: seeded where a mode has been entered since the last frame (`entered`, the
/// switch published), the pointer `at` then, then this frame's step.
fn frame(idle: &mut Idle, entered: bool, at: (i32, i32), dt: f32) -> Option<&'static str> {
    if entered {
        idle.enter(at);
    }
    idle.step(at, dt)
}

/// `GameMode::Enter` (0x00694AE0) seeds the idle time with `IDLE_HIDE_TIME` (0x00694BE0) and the pointer's place
/// (0x00694C02): a pointer still since the enter is hidden on the mode's first frame, however short.
#[test]
fn game_mode_enter_0x00694ae0_hides_a_still_pointer_on_the_first_frame() {
    let mut idle = Idle::default();
    assert_eq!(frame(&mut idle, true, (7, 3), 0.01), Some("hidden_cursor"));
    assert_eq!(frame(&mut idle, false, (7, 3), 0.01), Some("hidden_cursor"));
}

/// After the seed, a moved pointer shows "standard" and the idle time starts again from 0 (`UpdateIdleCursor`
/// 0x00694880, 0x006948D6), so it is hidden only past another `IDLE_HIDE_TIME` seconds still.
#[test]
fn game_mode_enter_0x00694ae0_a_moved_pointer_restarts_the_idle_time() {
    let mut idle = Idle::default();
    assert_eq!(frame(&mut idle, true, (7, 3), 0.1), Some("hidden_cursor"));
    assert_eq!(frame(&mut idle, false, (8, 3), 0.1), Some(STANDARD));
    // Still for the hide time exactly is not over it (the compare at 0x00694920 hides above it only).
    assert_eq!(frame(&mut idle, false, (8, 3), IDLE_HIDE_TIME), None);
    assert_eq!(frame(&mut idle, false, (8, 3), 0.5), Some("hidden_cursor"));
}

/// Each enter seeds again (0x00694BE0), the same mode entered again included: a new enter reseeds the idle time and
/// the pointer's place, and a frame with no enter keeps the state.
#[test]
fn game_mode_enter_0x00694ae0_each_enter_reseeds_the_idle_cursor() {
    let mut idle = Idle::default();
    assert_eq!(frame(&mut idle, true, (7, 3), 0.1), Some("hidden_cursor"));
    assert_eq!(frame(&mut idle, false, (8, 3), 0.1), Some(STANDARD));
    // Not reseeded: still for 0.1 s only.
    assert_eq!(frame(&mut idle, false, (8, 3), 0.1), None);
    // A new enter with the pointer where it is: hidden at once, and not "standard" for the place it had.
    assert_eq!(frame(&mut idle, true, (8, 3), 0.1), Some("hidden_cursor"));
    // A new enter with the pointer elsewhere seeds that place: still there, hidden.
    assert_eq!(frame(&mut idle, true, (1, 1), 0.1), Some("hidden_cursor"));
}

/// `GameModeDialog::UpdateCursorShape` (0x0068CD50), a conversation's, a cutscene's and a movie's cursor, is the
/// idle cursor (0x00694880): "standard" on a frame the pointer moved, nothing while it is still up to the hide
/// time, "hidden_cursor" once it is still past it.
#[test]
fn update_cursor_shape_0x0068cd50_is_the_idle_cursor() {
    let mut idle = Idle::default();
    assert_eq!(frame(&mut idle, true, (2, 2), 0.1), Some("hidden_cursor"));
    assert_eq!(frame(&mut idle, false, (3, 2), 0.1), Some(STANDARD));
    assert_eq!(frame(&mut idle, false, (3, 2), 1.0), None);
    assert_eq!(frame(&mut idle, false, (3, 2), 2.5), Some("hidden_cursor"));
    assert_eq!(frame(&mut idle, false, (3, 3), 0.1), Some(STANDARD));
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

/// `GameMode::UpdateIdleCursor` 0x00694880: a still pointer adds dt to the idle time and is hidden only once the
/// sum is strictly over `IDLE_HIDE_TIME` (0x00694920, TEST AH,0x41 at 0x00694928).
#[test]
fn update_idle_cursor_0x00694880_hides_only_over_the_hide_time() {
    let mut idle = Idle::default();
    assert_eq!(idle.step((1, 1), 0.0), Some(STANDARD));
    assert_eq!(idle.step((1, 1), 1.0), None);
    assert_eq!(idle.step((1, 1), 2.0), None);
    assert_eq!(idle.step((1, 1), 0.25), Some("hidden_cursor"));
}

/// `GameMode::UpdateIdleCursor` 0x00694880: still at or under the hide time, nothing is set that frame (the jump to
/// 0x0069496B), a frame of no time included.
#[test]
fn update_idle_cursor_0x00694880_sets_nothing_while_still_under_the_hide_time() {
    let mut idle = Idle::default();
    assert_eq!(idle.step((2, 3), 0.5), Some(STANDARD));
    assert_eq!(idle.step((2, 3), 0.0), None);
    assert_eq!(idle.step((2, 3), IDLE_HIDE_TIME), None);
}

/// `GameMode::UpdateIdleCursor` 0x00694880: once over the hide time, every still frame sets "hidden_cursor" again;
/// the still path never resets the idle time.
#[test]
fn update_idle_cursor_0x00694880_keeps_hiding_every_still_frame() {
    let mut idle = Idle::default();
    idle.enter((9, 9));
    // The enter seeds the idle time with exactly the hide time (0x00694BE0): one frame takes it over.
    assert_eq!(idle.step((9, 9), 0.1), Some("hidden_cursor"));
    for _ in 0..5 {
        assert_eq!(idle.step((9, 9), 0.0), Some("hidden_cursor"));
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

/// `GameModeDialog::UpdateCursorShape` (0x0068CD50) hands its dt to the idle cursor unchanged (0x0068CD55): the
/// still time grows by exactly each frame's dt, so still frames summing to the hide time show nothing and one more
/// hides.
#[test]
fn update_cursor_shape_0x0068cd50_passes_dt_unchanged() {
    let mut idle = Idle::default();
    frame(&mut idle, true, (0, 0), 0.0);
    assert_eq!(frame(&mut idle, false, (1, 0), 0.25), Some(STANDARD));
    assert_eq!(frame(&mut idle, false, (1, 0), 1.0), None);
    assert_eq!(frame(&mut idle, false, (1, 0), 2.0), None);
    assert_eq!(frame(&mut idle, false, (1, 0), 0.5), Some("hidden_cursor"));
}
