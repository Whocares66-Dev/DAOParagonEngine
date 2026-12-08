use super::*;

const SHOWN: MovieInfo = MovieInfo {
    flags: 0,
    state: STATE_SHOWN,
};

fn mv(movie: usize, to: (i32, i32)) -> Call {
    Call::Move { movie, to }
}

/// A pointer with movies under it, from a frame's moves (`SendMouseMoves` 0x00515680 sets the hit list at
/// 0x005157D6).
fn pointer_over(under: Vec<usize>) -> Pointer {
    let shown = MovieInfo {
        flags: 0,
        state: STATE_SHOWN,
    };
    let mut p = Pointer::default();
    p.send_mouse_moves((10, 10), under, &[shown; 3], [false; 3]);
    p
}

/// `ScaleformManager::Update` 0x00516760: the keys and text (`SendKeysAndText` 0x00514C90 at 0x00516789) are sent
/// before the moves (`SendMouseMoves` 0x00515680 at 0x0051679A), so they go to the front movie of the last update's
/// hit list; the moves then make this frame's list.
#[test]
fn update_0x00516760_sends_keys_to_the_last_updates_front_then_moves() {
    let shown = MovieInfo {
        flags: 0,
        state: STATE_SHOWN,
    };
    let movies = [shown, shown];
    let mut p = Pointer::default();
    p.send_mouse_moves((5, 5), vec![0, 1], &movies, [false; 3]);
    // The next frame: the pointer is now over movie 0 alone.
    let keys_to = p.front();
    p.send_mouse_moves((6, 6), vec![0], &movies, [false; 3]);
    assert_eq!(keys_to, Some(1));
    assert_eq!(p.front(), Some(0));
}

/// `GuiMovie::IsShown` 0x005184D0 gates the update's step (`JZ` at 0x00516808): a hidden movie (`HideMovie`
/// 0x00511990) gets its last zero-time step and is then made inactive, so the update no longer steps it.
#[test]
fn update_0x00516760_steps_no_hidden_movie() {
    let calls = hide_movie(true);
    assert_eq!(calls.last(), Some(&HideCall::Inactive));
    let steps: Vec<_> = calls.iter().filter(|c| matches!(c, HideCall::Step(_))).collect();
    assert_eq!(steps, [&HideCall::Step(HIDE_STEP)]);
}

/// `RemoveUnshownMovies` 0x00515320 (at 0x005168FE): a destroyed movie leaves the hit list, the drag list and the
/// capture; the others stay.
#[test]
fn update_0x00516760_removes_an_unshown_movie_from_the_lists() {
    let shown = MovieInfo {
        flags: 0,
        state: STATE_SHOWN,
    };
    let movies = [shown, shown, shown];
    let mut p = Pointer::default();
    p.send_mouse_moves((5, 5), vec![0, 1], &movies, [false; 3]);
    p.mouse_down_targets(false);
    p.start_dragging(1, [true, false, false]);
    assert_eq!(p.capture, Some(1));
    p.forget(1);
    assert_eq!(p.hits(), [0]);
    assert!(p.drag.is_empty());
    assert_eq!(p.capture, None);
    assert_eq!(p.front(), Some(0));
}

/// `RemoveUnshownMovies` 0x00515320: a movie destroyed after it took a press is no longer the capture, nor in the
/// hit list, so the next press goes to the movie in front alone and the pointer over the world is not over the
/// interface (`MouseOverInterface` 0x00511420 counts the capture). Without it the capture held a movie no longer
/// there.
#[test]
fn a_destroyed_movie_is_let_go_by_the_hit_list_the_drag_list_and_the_capture() {
    let shown = MovieInfo {
        flags: 0,
        state: STATE_SHOWN,
    };
    let movies = [shown; 3];
    let mut p = Pointer::default();
    p.send_mouse_moves((10, 10), vec![0, 2], &movies, [true, false, false]);
    p.mouse_down_targets(false);
    assert_eq!(p.capture, Some(2));
    p.drag.push(2);
    p.forget(2);
    assert_eq!(p.capture, None);
    assert_eq!(p.hits(), &[0]);
    assert!(p.drag.is_empty());
    // Another movie's state is left alone.
    p.forget(1);
    assert_eq!(p.hits(), &[0]);
    let mut over_world = Pointer {
        capture: Some(2),
        ..Default::default()
    };
    over_world.forget(2);
    assert!(!over_world.over_interface(true));
}

/// `MouseOverInterface` 0x00511420: with the manager's active byte (+0x15) clear, the answer is false (0x00511427
/// to 0x0051144C), whatever the hit list and the capture hold.
#[test]
fn mouse_over_interface_0x00511420_is_false_while_the_manager_is_inactive() {
    for under in [vec![], vec![1], vec![0, 2]] {
        for capture in [None, Some(1)] {
            let mut p = pointer_over(under.clone());
            p.capture = capture;
            assert!(!p.over_interface(false));
        }
    }
}

/// `MouseOverInterface` 0x00511420: while active, a movie in the hit list (+0x80 not empty, 0x00511436) is the
/// pointer over the interface, with a capture or without.
#[test]
fn mouse_over_interface_0x00511420_is_true_with_a_movie_under_the_pointer() {
    for under in [vec![1], vec![0, 2]] {
        let mut p = pointer_over(under);
        assert!(p.over_interface(true));
        p.capture = Some(0);
        assert!(p.over_interface(true));
    }
}

/// `MouseOverInterface` 0x00511420: while active with an empty hit list, the capture (+0xA0, 0x00511438) alone
/// makes it true; with neither it is false (0x00511441).
#[test]
fn mouse_over_interface_0x00511420_counts_the_capture_alone_and_is_false_with_neither() {
    let mut p = pointer_over(vec![]);
    assert!(!p.over_interface(true));
    p.capture = Some(2);
    assert!(p.over_interface(true));
}

/// The hit list `MouseOverInterface` 0x00511420 reads is the one `SendMouseMoves` 0x00515680 last set: a frame with
/// nothing under the pointer takes the pointer off the interface, and the pointer leaving the viewport (`OUTSIDE`,
/// 0x005156CD) empties the list.
#[test]
fn mouse_over_interface_0x00511420_follows_the_last_frames_hit_list() {
    let shown = MovieInfo {
        flags: 0,
        state: STATE_SHOWN,
    };
    let movies = [shown; 3];
    let mut p = pointer_over(vec![1]);
    assert!(p.over_interface(true));
    p.send_mouse_moves((20, 20), vec![], &movies, [false; 3]);
    assert!(!p.over_interface(true));
    p.send_mouse_moves((20, 20), vec![2], &movies, [false; 3]);
    assert!(p.over_interface(true));
    p.send_mouse_moves(OUTSIDE, vec![2], &movies, [false; 3]);
    assert!(!p.over_interface(true));
}

/// `DispatchMouseDown` 0x00512340: with no front, an empty drag list and no capture, the press goes nowhere
/// (0x0051238A) and there is still no capture.
#[test]
fn dispatch_mouse_down_0x00512340_with_nothing_held_or_under_goes_nowhere() {
    let mut p = pointer_over(vec![]);
    assert!(p.mouse_down_targets(false).is_empty());
    assert_eq!(p.capture, None);
}

/// `DispatchMouseDown` 0x00512340: outside the viewport (`MouseToViewport` 0x00510850 answers `OUTSIDE`,
/// 0x005123AA) the press goes to no movie, not even the front, the drag list or the capture, and the capture is
/// left as it was.
#[test]
fn dispatch_mouse_down_0x00512340_outside_the_viewport_goes_nowhere_and_keeps_the_capture() {
    let view = Viewport {
        enabled: true,
        left: 0,
        top: 0,
        width: 100,
        height: 100,
    };
    assert_eq!(mouse_to_viewport((50, 150), Some(view)), OUTSIDE);
    let mut p = pointer_over(vec![0]);
    p.drag = vec![1];
    p.capture = Some(2);
    assert!(p.mouse_down_targets(true).is_empty());
    assert_eq!(p.capture, Some(2));
}

/// `DispatchMouseDown` 0x00512340: the front (the hit list's last) is pressed first (0x005123C6) and becomes the
/// capture (0x00512469).
#[test]
fn dispatch_mouse_down_0x00512340_presses_the_front_first_and_makes_it_the_capture() {
    let mut p = pointer_over(vec![0, 2]);
    assert_eq!(p.mouse_down_targets(false), vec![2]);
    assert_eq!(p.capture, Some(2));
}

/// `DispatchMouseDown` 0x00512340: after the front, each drag-list movie in the list's order (0x0051243C), the
/// front skipped where it is on the list (0x00512408).
#[test]
fn dispatch_mouse_down_0x00512340_presses_the_drag_list_in_order_but_the_front() {
    let mut p = pointer_over(vec![1]);
    p.drag = vec![2, 1, 0];
    assert_eq!(p.mouse_down_targets(false), vec![1, 2, 0]);
}

/// `DispatchMouseDown` 0x00512340: the capture is pressed last when it is not the front (0x0051245F), not at all
/// when it is (0x00512452), and a second time when it is on the drag list as well.
#[test]
fn dispatch_mouse_down_0x00512340_presses_the_capture_last_unless_it_is_the_front() {
    let mut p = pointer_over(vec![0]);
    p.drag = vec![1];
    p.capture = Some(2);
    assert_eq!(p.mouse_down_targets(false), vec![0, 1, 2]);
    // The front is now the capture: pressed once.
    assert_eq!(p.mouse_down_targets(false), vec![0, 1]);
    let mut p = pointer_over(vec![0]);
    p.drag = vec![1];
    p.capture = Some(1);
    assert_eq!(p.mouse_down_targets(false), vec![0, 1, 1]);
}

/// `DispatchMouseDown` 0x00512340: with no front, the drag list and then the capture are pressed and the capture is
/// kept (0x00512467 skips the store).
#[test]
fn dispatch_mouse_down_0x00512340_without_a_front_keeps_the_capture() {
    let mut p = pointer_over(vec![]);
    p.drag = vec![0];
    p.capture = Some(2);
    assert_eq!(p.mouse_down_targets(false), vec![0, 2]);
    assert_eq!(p.capture, Some(2));
    let mut p = pointer_over(vec![]);
    p.capture = Some(1);
    assert_eq!(p.mouse_down_targets(false), vec![1]);
    assert_eq!(p.capture, Some(1));
}

/// The capture a press makes is what the next events see: the release (`DispatchMouseUp` 0x00512480) reaches the
/// pressed movie after the pointer has left it, and a press on another movie goes to it, then to the old capture,
/// and takes the capture.
#[test]
fn dispatch_mouse_down_0x00512340_capture_is_seen_by_the_next_release_and_press() {
    let shown = MovieInfo {
        flags: 0,
        state: STATE_SHOWN,
    };
    let movies = [shown; 3];
    let mut p = pointer_over(vec![1]);
    assert_eq!(p.mouse_down_targets(false), vec![1]);
    // A button still down keeps the capture through the frame's moves (0x00515960).
    p.send_mouse_moves((30, 30), vec![], &movies, [true, false, false]);
    assert_eq!(p.mouse_up_targets(false), vec![1]);
    p.send_mouse_moves((30, 30), vec![2], &movies, [true, false, false]);
    assert_eq!(p.mouse_down_targets(false), vec![2, 1]);
    assert_eq!(p.capture, Some(2));
}

/// `DispatchMouseUp` 0x00512480: with no front, an empty drag list and no capture, the release goes nowhere
/// (0x005124CA).
#[test]
fn dispatch_mouse_up_0x00512480_with_nothing_held_or_under_goes_nowhere() {
    let p = pointer_over(vec![]);
    assert!(p.mouse_up_targets(false).is_empty());
}

/// `DispatchMouseUp` 0x00512480: outside the viewport (`MouseToViewport` 0x00510850 answers `OUTSIDE`, 0x005124EA)
/// the release goes to no movie, and the capture is left.
#[test]
fn dispatch_mouse_up_0x00512480_outside_the_viewport_goes_nowhere_and_keeps_the_capture() {
    let view = Viewport {
        enabled: true,
        left: 0,
        top: 0,
        width: 100,
        height: 100,
    };
    assert_eq!(mouse_to_viewport((50, -5), Some(view)), OUTSIDE);
    let mut p = pointer_over(vec![0]);
    p.drag = vec![1];
    p.capture = Some(2);
    assert!(p.mouse_up_targets(true).is_empty());
    assert_eq!(p.capture, Some(2));
}

/// `DispatchMouseUp` 0x00512480: the front (the hit list's last) is released first (0x00512501).
#[test]
fn dispatch_mouse_up_0x00512480_releases_the_front_first() {
    let p = pointer_over(vec![0, 2]);
    assert_eq!(p.mouse_up_targets(false), vec![2]);
}

/// `DispatchMouseUp` 0x00512480: after the front, each drag-list movie in the list's order (0x00512573), the front
/// skipped where it is on the list (0x00512548).
#[test]
fn dispatch_mouse_up_0x00512480_releases_the_drag_list_in_order_but_the_front() {
    let mut p = pointer_over(vec![1]);
    p.drag = vec![2, 1, 0];
    assert_eq!(p.mouse_up_targets(false), vec![1, 2, 0]);
}

/// `DispatchMouseUp` 0x00512480: the capture is released last when it is not the front (0x005125AB), not at all
/// when it is (0x005125A3), and a second time when it is on the drag list as well.
#[test]
fn dispatch_mouse_up_0x00512480_releases_the_capture_last_unless_it_is_the_front() {
    let mut p = pointer_over(vec![0]);
    p.drag = vec![1];
    p.capture = Some(2);
    assert_eq!(p.mouse_up_targets(false), vec![0, 1, 2]);
    p.capture = Some(0);
    assert_eq!(p.mouse_up_targets(false), vec![0, 1]);
    p.capture = Some(1);
    assert_eq!(p.mouse_up_targets(false), vec![0, 1, 1]);
}

/// `DispatchMouseUp` 0x00512480 leaves the capture: `MouseUp` 0x00518A50 has just cleared its whole held mask
/// (0x00518BAC), so `IsHoldingButton` 0x00518510 is false and the clear at 0x005125BF is not reached; the capture
/// is in front or not alike.
#[test]
fn dispatch_mouse_up_0x00512480_keeps_the_capture() {
    for under in [vec![], vec![2], vec![1]] {
        let mut p = pointer_over(under);
        p.capture = Some(1);
        p.mouse_up_targets(false);
        assert_eq!(p.capture, Some(1));
    }
    let (held, double) = after_mouse_up([true, true, false], [false, true, false]);
    assert_eq!(held_mask(held, double), 0);
}

/// After a release the capture is let go by the frame's moves once no button is down (`SendMouseMoves` 0x00515680,
/// 0x00515960), and kept while another is; until then a release still reaches it after the pointer has left it.
#[test]
fn dispatch_mouse_up_0x00512480_capture_is_dropped_by_the_next_moves_with_no_button_down() {
    let shown = MovieInfo {
        flags: 0,
        state: STATE_SHOWN,
    };
    let movies = [shown; 3];
    let mut p = pointer_over(vec![1]);
    p.mouse_down_targets(false);
    p.send_mouse_moves((30, 30), vec![], &movies, [true, false, true]);
    assert_eq!(p.mouse_up_targets(false), vec![1]);
    p.send_mouse_moves((30, 30), vec![], &movies, [false, false, true]);
    assert_eq!(p.capture, Some(1));
    assert_eq!(p.mouse_up_targets(false), vec![1]);
    p.send_mouse_moves((30, 30), vec![], &movies, [false; 3]);
    assert_eq!(p.capture, None);
    assert!(p.mouse_up_targets(false).is_empty());
}

/// `SendMouseMoves` 0x00515680 outside the viewport (0x005156C7, 0x005156CD): each hit-list movie is let go in the
/// list's order (0x0051570D), the list emptied (0x0051571B), and nothing more: no drag-list move, no capture move
/// or sync, the capture kept with every button up.
#[test]
fn send_mouse_moves_0x00515680_outside_lets_the_hit_list_go_and_nothing_else() {
    let movies = [SHOWN; 3];
    let mut p = pointer_over(vec![0, 1]);
    p.drag = vec![2];
    p.capture = Some(1);
    let calls = p.send_mouse_moves(OUTSIDE, vec![2], &movies, [false; 3]);
    assert_eq!(calls, vec![mv(0, OFF_SCREEN), mv(1, OFF_SCREEN)]);
    assert!(p.hits().is_empty());
    assert_eq!(p.capture, Some(1));
    assert_eq!(p.drag, vec![2]);
}

/// `SendMouseMoves` 0x00515680: a movie of the old hit list not under the pointer now is let go (0x005157C5) before
/// the moves of the new list; one still under it is not let go.
#[test]
fn send_mouse_moves_0x00515680_lets_go_the_movies_the_pointer_left_first() {
    let movies = [SHOWN; 3];
    let mut p = pointer_over(vec![0, 1]);
    let calls = p.send_mouse_moves((7, 8), vec![1, 2], &movies, [false; 3]);
    assert_eq!(calls, vec![mv(0, OFF_SCREEN), mv(2, (7, 8)), mv(1, (7, 8))]);
}

/// `SendMouseMoves` 0x00515680: the hit list is this frame's movies under the pointer, in the order given
/// (0x005157D6).
#[test]
fn send_mouse_moves_0x00515680_makes_the_hit_list_the_frames_answer() {
    let movies = [SHOWN; 3];
    let mut p = pointer_over(vec![0, 1]);
    p.send_mouse_moves((7, 8), vec![2, 0], &movies, [false; 3]);
    assert_eq!(p.hits(), &[2, 0]);
    assert_eq!(p.front(), Some(0));
}

/// `SendMouseMoves` 0x00515680: the hit list is moved front to back; the modal movie (`FLAG_MODAL`) gets the point
/// and those behind it are let go (0x00515826, the flag read after its move at 0x00515852).
#[test]
fn send_mouse_moves_0x00515680_lets_go_the_movies_behind_a_modal_one() {
    let modal = MovieInfo {
        flags: FLAG_MODAL,
        state: STATE_SHOWN,
    };
    let movies = [SHOWN, modal, SHOWN];
    let mut p = Pointer::default();
    let calls = p.send_mouse_moves((7, 8), vec![0, 1, 2], &movies, [false; 3]);
    assert_eq!(calls, vec![mv(2, (7, 8)), mv(1, (7, 8)), mv(0, OFF_SCREEN)]);
    // The modal movie in front: all behind are let go.
    let mut p = Pointer::default();
    let calls = p.send_mouse_moves((7, 8), vec![0, 2, 1], &movies, [false; 3]);
    assert_eq!(calls, vec![mv(1, (7, 8)), mv(2, OFF_SCREEN), mv(0, OFF_SCREEN)]);
}

/// `SendMouseMoves` 0x00515680: after the hit list, each drag-list movie gets the point in the list's order
/// (0x005158AF), a movie also under the pointer, and one behind a modal movie, all the same.
#[test]
fn send_mouse_moves_0x00515680_moves_the_drag_list_inside() {
    let modal = MovieInfo {
        flags: FLAG_MODAL,
        state: STATE_SHOWN,
    };
    let movies = [SHOWN, modal, SHOWN];
    let mut p = Pointer {
        drag: vec![2, 0],
        ..Default::default()
    };
    let calls = p.send_mouse_moves((7, 8), vec![0, 1], &movies, [false; 3]);
    assert_eq!(
        calls,
        vec![mv(1, (7, 8)), mv(0, OFF_SCREEN), mv(2, (7, 8)), mv(0, (7, 8))]
    );
}

/// `SendMouseMoves` 0x00515680: a shown capture is moved last with the point (0x005158E1), then synced to the
/// input's left, middle and right (0x00515959).
#[test]
fn send_mouse_moves_0x00515680_moves_then_syncs_a_shown_capture() {
    let movies = [SHOWN; 3];
    let mut p = Pointer {
        drag: vec![1],
        capture: Some(2),
        ..Default::default()
    };
    let down = [false, true, false];
    let calls = p.send_mouse_moves((7, 8), vec![0], &movies, down);
    assert_eq!(
        calls,
        vec![
            mv(0, (7, 8)),
            mv(1, (7, 8)),
            mv(2, (7, 8)),
            Call::Sync { movie: 2, down },
        ]
    );
}

/// `SendMouseMoves` 0x00515680: a shown capture is kept while any of the three buttons is down and dropped when
/// none is (0x00515960, 0x00515966, 0x0051596C).
#[test]
fn send_mouse_moves_0x00515680_drops_a_shown_capture_with_no_button_down() {
    let movies = [SHOWN; 3];
    for down in [[true, false, false], [false, true, false], [false, false, true]] {
        let mut p = Pointer {
            capture: Some(1),
            ..Default::default()
        };
        p.send_mouse_moves((7, 8), vec![], &movies, down);
        assert_eq!(p.capture, Some(1));
    }
    let mut p = Pointer {
        capture: Some(1),
        ..Default::default()
    };
    p.send_mouse_moves((7, 8), vec![], &movies, [false; 3]);
    assert_eq!(p.capture, None);
}

/// `SendMouseMoves` 0x00515680: a capture not shown (`IsShown` 0x005184D0 false at 0x005158CE) is neither moved nor
/// synced, and kept with every button up.
#[test]
fn send_mouse_moves_0x00515680_leaves_a_capture_not_shown() {
    let finished = MovieInfo {
        flags: 0,
        state: STATE_FINISHED,
    };
    let movies = [SHOWN, finished];
    let mut p = Pointer {
        capture: Some(1),
        ..Default::default()
    };
    let calls = p.send_mouse_moves((7, 8), vec![0], &movies, [false; 3]);
    assert_eq!(calls, vec![mv(0, (7, 8))]);
    assert_eq!(p.capture, Some(1));
}

/// The moves go through `SendMouseMove` 0x00518860: a finished movie (`STATE_FINISHED`) under the pointer or on the
/// drag list is sent `OFF_SCREEN` though inside (0x00518890), and a movie behind a finished modal one is still let
/// go.
#[test]
fn send_mouse_moves_0x00515680_a_finished_movie_is_moved_off_screen() {
    let finished_modal = MovieInfo {
        flags: FLAG_MODAL,
        state: STATE_FINISHED,
    };
    let movies = [SHOWN, finished_modal];
    let mut p = Pointer {
        drag: vec![1],
        ..Default::default()
    };
    let calls = p.send_mouse_moves((7, 8), vec![0, 1], &movies, [false; 3]);
    assert_eq!(calls, vec![mv(1, OFF_SCREEN), mv(0, OFF_SCREEN), mv(1, OFF_SCREEN)]);
}

/// `GuiMovie::SendMouseMove` 0x00518860: inside, not finished and with neither coordinate -1, the movie gets the
/// pointer's own point (0x005188AA to 0x005188F5), the origin and a far corner too.
#[test]
fn send_mouse_move_0x00518860_sends_the_point_inside() {
    for point in [(7, 8), (0, 0), (1919, 1079)] {
        assert_eq!(mouse_move_target(point, true, STATE_SHOWN), point);
    }
}

/// `GuiMovie::SendMouseMove` 0x00518860: with inside clear the move is to the off-screen point (-999.0f on both
/// axes, the float at 0x00AF56E4, 0x005188FD), whatever the point and the state.
#[test]
fn send_mouse_move_0x00518860_sends_off_screen_when_not_inside() {
    assert_eq!(OFF_SCREEN, (-999, -999));
    for state in [0, STATE_FINISHED, STATE_SHOWN] {
        for point in [(7, 8), (0, 0), OUTSIDE] {
            assert_eq!(mouse_move_target(point, false, state), OFF_SCREEN);
        }
    }
}

/// `GuiMovie::SendMouseMove` 0x00518860: a finished movie (state `STATE_FINISHED`, +0x38 == 1) is sent off screen
/// though inside (0x00518895); any other state gets the point, shown or not.
#[test]
fn send_mouse_move_0x00518860_a_finished_movie_goes_off_screen() {
    assert_eq!(mouse_move_target((7, 8), true, STATE_FINISHED), OFF_SCREEN);
    for state in [0, STATE_SHOWN, 3] {
        assert_eq!(mouse_move_target((7, 8), true, state), (7, 8));
    }
}

/// `GuiMovie::SendMouseMove` 0x00518860: a -1 on either axis alone sends the move off screen though inside
/// (0x005188A0, 0x005188A8); another negative coordinate is passed on.
#[test]
fn send_mouse_move_0x00518860_a_minus_one_coordinate_goes_off_screen() {
    assert_eq!(mouse_move_target((-1, 8), true, STATE_SHOWN), OFF_SCREEN);
    assert_eq!(mouse_move_target((7, -1), true, STATE_SHOWN), OFF_SCREEN);
    assert_eq!(mouse_move_target(OUTSIDE, true, STATE_SHOWN), OFF_SCREEN);
    assert_eq!(mouse_move_target((-2, 8), true, STATE_SHOWN), (-2, 8));
    assert_eq!(mouse_move_target((7, -5), true, STATE_SHOWN), (7, -5));
}

/// `GuiMovie::SendMouseMove` 0x00518860 sends one move a call (0x005188F5 or 0x0051893E): through `SendMouseMoves`
/// 0x00515680 each movie under the pointer, on the drag list or holding the capture gets one move each time it is
/// walked.
#[test]
fn send_mouse_move_0x00518860_sends_one_move_a_call() {
    let movies = [SHOWN; 3];
    let mut p = pointer_over(vec![0]);
    p.drag = vec![1];
    p.capture = Some(2);
    let calls = p.send_mouse_moves((7, 8), vec![0], &movies, [true, false, false]);
    for movie in 0..3 {
        let moves = calls
            .iter()
            .filter(|c| matches!(c, Call::Move { movie: m, .. } if *m == movie))
            .count();
        assert_eq!(moves, 1);
    }
}

/// StartDragging 0x005159A0: with a capture (+0xA0, 0x00515A17) SyncButtons is called on it with the input's left,
/// middle and right (0x00515A2C-0x00515A32), even when the movie is already on the drag list.
#[test]
fn start_dragging_0x005159a0_syncs_the_capture_with_the_buttons() {
    let mut p = Pointer {
        capture: Some(1),
        ..Default::default()
    };
    assert_eq!(
        p.start_dragging(3, [true, false, true]),
        Some(Call::Sync {
            movie: 1,
            down: [true, false, true]
        })
    );
    // Already on the list: the sync still comes.
    assert_eq!(
        p.start_dragging(3, [false, true, false]),
        Some(Call::Sync {
            movie: 1,
            down: [false, true, false]
        })
    );
    assert_eq!(p.drag, vec![3]);
}

/// StartDragging 0x005159A0: with no capture nothing is synced (0x00515A1D), and the movie still joins the drag
/// list.
#[test]
fn start_dragging_0x005159a0_without_a_capture_syncs_nothing_and_joins() {
    let mut p = Pointer::default();
    assert_eq!(p.start_dragging(2, [true, true, true]), None);
    assert_eq!(p.drag, vec![2]);
}

/// StartDragging 0x005159A0: the movie is pushed to the drag list's end only when VectorIndexOf answers -1
/// (0x00515A4A, push_back 0x00515A56); the earlier entries keep their order.
#[test]
fn start_dragging_0x005159a0_joins_the_end_of_the_drag_list_once() {
    let mut p = Pointer {
        drag: vec![5, 2],
        ..Default::default()
    };
    p.start_dragging(7, [false; 3]);
    assert_eq!(p.drag, vec![5, 2, 7]);
    p.start_dragging(2, [false; 3]);
    assert_eq!(p.drag, vec![5, 2, 7]);
}

/// StartDragging 0x005159A0 -> SyncButtons 0x00518BD0: the buttons go in as left, middle, right, so a middle button
/// down with nothing held is pressed as button 2, the engine's middle.
#[test]
fn start_dragging_0x005159a0_hands_sync_buttons_middle_second() {
    let mut p = Pointer {
        capture: Some(0),
        ..Default::default()
    };
    let Some(Call::Sync { down, .. }) = p.start_dragging(4, [false, true, false]) else {
        panic!("a capture is synced");
    };
    assert_eq!(sync_buttons(0, down), vec![ButtonCall::Down(2)]);
}
