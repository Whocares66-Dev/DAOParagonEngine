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
    let mut p = Pointer::default();
    p.send_mouse_moves((10, 10), under, &[SHOWN; 3], [false; 3]);
    p
}

/// `RemoveUnshownMovies` 0x00515320 removes the destroyed movie from all three lists.
/// A different movie keeps its hits and capture.
#[test]
fn destroying_a_movie_releases_only_its_own_hits_drag_and_capture() {
    let mut p = pointer_over(vec![0, 1]);
    p.mouse_down_targets(false);
    p.start_dragging(1, [true, false, false]);
    p.forget(2);
    assert_eq!(p.hits(), [0, 1]);
    assert_eq!(p.capture, Some(1));
    assert_eq!(p.drag, [1]);

    p.forget(1);
    assert_eq!(p.hits(), [0]);
    assert!(p.drag.is_empty());
    assert_eq!(p.capture, None);
    assert_eq!(p.front(), Some(0));
    assert_eq!(p.mouse_down_targets(false), [0]);

    p.send_mouse_moves((10, 10), vec![], &[SHOWN; 3], [true, false, false]);
    assert!(p.over_interface(true));
    p.forget(0);
    assert!(!p.over_interface(true));
}

/// `MouseOverInterface` 0x00511420 requires a running manager and counts either a hit or a capture.
#[test]
fn mouse_over_interface_counts_hits_and_capture_only_while_active() {
    for (under, capture, over) in [
        (vec![], None, false),
        (vec![], Some(2), true),
        (vec![1], None, true),
        (vec![1], Some(1), true),
        (vec![1], Some(0), true),
        (vec![0, 2], None, true),
        (vec![0, 2], Some(0), true),
        (vec![0, 2], Some(1), true),
    ] {
        let mut p = pointer_over(under);
        p.capture = capture;
        assert!(!p.over_interface(false), "{p:?}");
        assert_eq!(p.over_interface(true), over, "{p:?}");
    }
}

/// The hit list `MouseOverInterface` 0x00511420 reads is the one `SendMouseMoves` 0x00515680 last set: a frame with
/// nothing under the pointer takes the pointer off the interface, and the pointer leaving the viewport (`OUTSIDE`,
/// 0x005156CD) empties the list.
#[test]
fn mouse_over_interface_0x00511420_follows_the_last_frames_hit_list() {
    let movies = [SHOWN; 3];
    let mut p = pointer_over(vec![1]);
    assert!(p.over_interface(true));
    p.send_mouse_moves((20, 20), vec![], &movies, [false; 3]);
    assert!(!p.over_interface(true));
    p.send_mouse_moves((20, 20), vec![2], &movies, [false; 3]);
    assert!(p.over_interface(true));
    p.send_mouse_moves(OUTSIDE, vec![2], &movies, [false; 3]);
    assert!(!p.over_interface(true));
}

/// `DispatchMouseDown` 0x00512340 and `DispatchMouseUp` 0x00512480 visit the front, the other
/// dragged movies in order, then the capture unless it was the front. A dragged capture can be
/// visited twice. Only a press takes a new capture (`MouseUp` 0x00518A50 clears the entire held mask).
#[test]
fn mouse_dispatch_visits_front_drag_then_capture() {
    for (hits, drag, capture, targets, pressed) in [
        (vec![], vec![], None, vec![], None),
        (vec![0, 2], vec![], None, vec![2], Some(2)),
        (vec![1], vec![2, 1, 0], None, vec![1, 2, 0], Some(1)),
        (vec![0], vec![1], Some(2), vec![0, 1, 2], Some(0)),
        (vec![0], vec![1], Some(0), vec![0, 1], Some(0)),
        (vec![0], vec![1], Some(1), vec![0, 1, 1], Some(0)),
        (vec![], vec![0], Some(2), vec![0, 2], Some(2)),
        (vec![], vec![], Some(1), vec![1], Some(1)),
        (vec![1], vec![], Some(1), vec![1], Some(1)),
        (vec![2], vec![], Some(1), vec![2, 1], Some(2)),
    ] {
        let mut p = pointer_over(hits);
        p.drag = drag;
        p.capture = capture;
        assert_eq!(p.mouse_up_targets(false), targets, "release {p:?}");
        assert_eq!(p.mouse_down_targets(false), targets, "press {p:?}");
        assert_eq!(p.capture, pressed, "{p:?}");
    }
}

/// Both dispatches skip the front, drag list and capture when `MouseToViewport` 0x00510850
/// returns (-1, -1) (0x005123AA, 0x005124EA).
#[test]
fn outside_the_viewport_both_dispatches_skip_every_movie_and_keep_the_capture() {
    let view = Viewport {
        enabled: true,
        left: 0,
        top: 0,
        width: 100,
        height: 100,
    };
    for raw in [(50, 150), (50, -5)] {
        let point = mouse_to_viewport(raw, Some(view));
        assert_eq!(point, (-1, -1));
        let mut p = pointer_over(vec![0]);
        p.drag = vec![1];
        p.capture = Some(2);
        assert!(p.mouse_up_targets(point == OUTSIDE).is_empty());
        assert!(p.mouse_down_targets(point == OUTSIDE).is_empty());
        assert_eq!(p.capture, Some(2));
    }
}

/// The capture a press makes is what the next events see: the release (`DispatchMouseUp` 0x00512480) reaches the
/// pressed movie after the pointer has left it, and a press on another movie goes to it, then to the old capture,
/// and takes the capture.
#[test]
fn dispatch_mouse_down_0x00512340_capture_is_seen_by_the_next_release_and_press() {
    let movies = [SHOWN; 3];
    let mut p = pointer_over(vec![1]);
    assert_eq!(p.mouse_down_targets(false), vec![1]);
    // A button still down keeps the capture through the frame's moves (0x00515960).
    p.send_mouse_moves((30, 30), vec![], &movies, [true, false, false]);
    assert_eq!(p.mouse_up_targets(false), vec![1]);
    p.send_mouse_moves((30, 30), vec![2], &movies, [true, false, false]);
    assert_eq!(p.mouse_down_targets(false), vec![2, 1]);
    assert_eq!(p.mouse_down_targets(false), [2]);
    assert_eq!(p.capture, Some(2));
}

/// After a release the capture is let go by the frame's moves once no button is down (`SendMouseMoves` 0x00515680,
/// 0x00515960), and kept while another is; until then a release still reaches it after the pointer has left it.
#[test]
fn dispatch_mouse_up_0x00512480_capture_is_dropped_by_the_next_moves_with_no_button_down() {
    let movies = [SHOWN; 3];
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

/// `GuiMovie::SendMouseMove` 0x00518860 sends (-999, -999) for a leave, a finished
/// movie (state 1), or -1 on either axis. Other negative coordinates pass through.
#[test]
fn mouse_move_target_distinguishes_a_leave_from_an_inside_point() {
    for (point, state, expected) in [
        ((7, 8), 0, (7, 8)),
        ((7, 8), 1, (-999, -999)),
        ((7, 8), 2, (7, 8)),
        ((7, 8), 3, (7, 8)),
        ((0, 0), 2, (0, 0)),
        ((1919, 1079), 2, (1919, 1079)),
        ((-1, 8), 2, (-999, -999)),
        ((7, -1), 2, (-999, -999)),
        ((-1, -1), 2, (-999, -999)),
        ((-2, 8), 2, (-2, 8)),
        ((7, -5), 2, (7, -5)),
    ] {
        assert_eq!(
            mouse_move_target(point, true, state),
            expected,
            "{point:?} state {state}"
        );
    }
    for state in [0, 1, 2] {
        for point in [(7, 8), (0, 0), OUTSIDE] {
            assert_eq!(mouse_move_target(point, false, state), (-999, -999));
        }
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

/// `SendMouseMoves` 0x00515680 over a frame sequence: nothing under the pointer and nothing held makes no call
/// (0x005157E5, 0x005157F3); the hit list is moved front to back (0x00515868); a movie the pointer left is let go first
/// (0x0051579B); outside the viewport the list is let go and emptied (0x005156C7, 0x005156CD). A point with only one
/// coordinate -1 is not `OUTSIDE`: it takes the hit-test path and becomes the hit list, while its move goes off-screen
/// (`SendMouseMove` 0x00518860, 0x005188A0 and 0x005188A8).
#[test]
fn send_mouse_moves_0x00515680_leaves() {
    let movies = [SHOWN; 3];
    let mut p = Pointer::default();
    assert!(p.send_mouse_moves((5, 5), vec![], &movies, [false; 3]).is_empty());
    assert!(p.hits().is_empty());

    let calls = p.send_mouse_moves((5, 5), vec![0, 1], &movies, [false; 3]);
    assert_eq!(calls, vec![mv(1, (5, 5)), mv(0, (5, 5))]);
    assert_eq!(p.front(), Some(1));

    let calls = p.send_mouse_moves((6, 6), vec![1, 2], &movies, [false; 3]);
    assert_eq!(calls, vec![mv(0, OFF_SCREEN), mv(2, (6, 6)), mv(1, (6, 6))]);

    let calls = p.send_mouse_moves(OUTSIDE, vec![0], &movies, [false; 3]);
    assert_eq!(calls, vec![mv(1, OFF_SCREEN), mv(2, OFF_SCREEN)]);
    assert!(p.hits().is_empty());
    assert_eq!(p.front(), None);

    for cursor in [(-1, 4), (4, -1)] {
        let calls = p.send_mouse_moves(cursor, vec![0], &movies, [false; 3]);
        assert_eq!(calls, vec![mv(0, OFF_SCREEN)], "{cursor:?}");
        assert_eq!(p.hits(), &[0], "{cursor:?}");
    }
}
