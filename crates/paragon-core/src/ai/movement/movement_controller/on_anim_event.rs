//! `MovementAnimController::OnAnimEvent` (0x00A6BFA0) case 0x19 on the controller: the stop row named (+0x60) by the
//! clip raising event 25, in the anim controller's mode and with the tree's weights.

use super::MovementController;
use crate::ai::movement::MoveFlags;
use crate::ai::movement::anim_controller::Mode;
use crate::ai::movement::transition::{Held, Kind, RUN_LOOP_ROWS, WALK_LOOP_ROWS};
use crate::ai::movement::{Motion, MoveTweens, MoveWeights};

/// Event 25's kind.
const SET_TRANSITION: crate::animation::clip_events::ClipEventKind =
    crate::animation::clip_events::ClipEventKind::MovementSetTransition;

/// A controller moving (mode 2: no transition held) with its tree at `run` (paramWalk the rest), going backward or
/// not.
fn moving(run: f32, backward: bool) -> MovementController {
    let mut c = MovementController::default();
    c.set_state(Motion::Moving);
    c.anim.set_mode(Mode::Motion);
    c.anim.weights = Some(MoveTweens::at_facing(
        MoveWeights {
            run,
            straight: 1.0,
            left: 0.0,
            right: 0.0,
        },
        backward,
    ));
    c.anim.kept_flags = MoveFlags {
        backward,
        forward: !backward,
        ..MoveFlags::NONE
    };
    c
}

/// Event 25 of a loop in mode 2 case by case: the tree's run (paramWalk the rest of it, `UpdateMotionWeights`
/// 0x00A6B7A0 setting 1 - run), the backward bit, the stop row named before, the loop's row and the row named, and
/// the stop row kept.
#[test]
fn on_anim_event_0x00a6bfa0_a_loop_in_mode_2() {
    let (run, walk) = (RUN_LOOP_ROWS[0], WALK_LOOP_ROWS[0]);
    #[rustfmt::skip]
    let cases = [
        // 0x00A6C239..0x00A6C262: a run loop's event with its run dominant stores the named row.
        ("a run loop running", (0.8, false), 0, (run, 75), 75),
        // 0x00A6C143: the walk above the run keeps the row named before.
        ("a run loop walking", (0.2, false), 74, (run, 75), 74),
        // 0x00A6C256..0x00A6C262: a text naming no row stores 0, forgetting the stop named before.
        ("a name of no row", (0.8, false), 74, (run, 0), 0),
        // 0x00A6C15B..0x00A6C1C1: a walk loop's event stores walking forward, not walking backward
        // (paramWalkBackward 1 and paramWalkForward 0 by the backward bit, 0x00A6B930..0x00A6B99C), nor running.
        ("a walk loop walking forward", (0.2, false), 0, (walk, 75), 75),
        ("a walk loop walking backward", (0.2, true), 0, (walk, 75), 0),
        ("a walk loop running", (0.8, false), 0, (walk, 75), 0),
        // A run of a half ties, and stores for both loops.
        ("a run loop at a half", (0.5, false), 0, (run, 75), 75),
        ("a walk loop at a half", (0.5, false), 0, (walk, 74), 74),
    ];
    for (case, (tree_run, backward), before, (raising, named), stored) in cases {
        let mut c = moving(tree_run, backward);
        c.anim.stop_row = before;
        c.anim
            .on_anim_event(SET_TRANSITION, "", |row| row == raising, |_| named);
        assert_eq!(c.anim.stop_row, stored, "{case}");
    }
    let w = moving(0.5, false).anim.loop_weights();
    assert_eq!((w.run, w.walk, w.forward, w.backward), (0.5, 0.5, 1.0, 0.0));
}

/// 0x00A6C10C: with a transition clip held the anim controller is not in mode 2, and a loop's event stores nothing;
/// nor does it in the pause.
#[test]
fn on_anim_event_0x00a6bfa0_a_loop_out_of_mode_2_stores_nothing() {
    let mut c = moving(0.8, false);
    c.anim.set_mode(Mode::Transition(Held {
        kind: Kind::Start,
        row: 84,
        node: (),
    }));
    c.anim
        .on_anim_event(SET_TRANSITION, "", |row| row == RUN_LOOP_ROWS[0], |_| 75);
    assert_eq!(c.anim.stop_row, 0);
    let mut c = moving(0.8, false);
    c.set_state(Motion::Stopping);
    // A stop with no clip falls to the pause at once (`EndTransition` 0x00A6BF70): mode 1, out of the loops.
    c.anim.set_mode(Mode::Idle);
    c.anim
        .on_anim_event(SET_TRANSITION, "", |row| row == RUN_LOOP_ROWS[0], |_| 75);
    assert_eq!(c.anim.stop_row, 0);
}

/// 0x00A6C1CB: a transition clip's event stores at once, held or not, moving or not.
#[test]
fn on_anim_event_0x00a6bfa0_a_transition_clip_stores_at_once() {
    let mut c = MovementController::default();
    c.anim.set_mode(Mode::Transition(Held {
        kind: Kind::Start,
        row: 84,
        node: (),
    }));
    c.anim.on_anim_event(SET_TRANSITION, "", |row| row == 84, |_| 97);
    assert_eq!(c.anim.stop_row, 97);
}

/// `GetWeight` (0x00A5EFA0) of a zeroed tree is 0 for every name: the compares tie, so a loop in mode 2 still
/// stores.
#[test]
fn on_anim_event_0x00a6bfa0_a_zeroed_tree_ties_and_stores() {
    let mut c = moving(0.8, false);
    c.anim.weights = None;
    assert_eq!(
        c.anim.loop_weights(),
        crate::ai::movement::transition::LoopWeights::default()
    );
    c.anim
        .on_anim_event(SET_TRANSITION, "", |row| row == RUN_LOOP_ROWS[0], |_| 75);
    assert_eq!(c.anim.stop_row, 75);
    c.anim
        .on_anim_event(SET_TRANSITION, "", |row| row == WALK_LOOP_ROWS[0], |_| 74);
    assert_eq!(c.anim.stop_row, 74);
}

/// A controller holding a transition clip of a row.
fn holding(kind: Kind, row: i32) -> MovementController {
    let mut c = MovementController::default();
    c.anim.set_mode(Mode::Transition(Held { kind, row, node: () }));
    c
}

/// 0x00A6C03F..0x00A6C073 and 0x00A6C07C..0x00A6C0B0: event 23 raised by the clip held sets the lock (+0x6E), event
/// 24 clears it; the test is asked of the row held (+0x5C).
#[test]
fn on_anim_event_0x00a6bfa0_the_held_clip_locks_and_unlocks_its_start() {
    let mut c = holding(Kind::Start, 84);
    c.anim.on_anim_event(
        crate::animation::clip_events::ClipEventKind::MovementLock,
        "",
        |row| row == 84,
        |_| 0,
    );
    assert!(c.anim.start_locked);
    c.anim.on_anim_event(
        crate::animation::clip_events::ClipEventKind::MovementUnlock,
        "",
        |row| row == 84,
        |_| 0,
    );
    assert!(!c.anim.start_locked);
}

/// 0x00A6C05A, 0x00A6C06D, 0x00A6C097, 0x00A6C0AA: an event of a clip that is not the one held, or with none held,
/// leaves the lock as it was, set or clear.
#[test]
fn on_anim_event_0x00a6bfa0_another_clip_leaves_the_lock() {
    let mut c = holding(Kind::Start, 84);
    c.anim.on_anim_event(
        crate::animation::clip_events::ClipEventKind::MovementLock,
        "",
        |row| row == 85,
        |_| 0,
    );
    assert!(!c.anim.start_locked);
    c.anim.start_locked = true;
    c.anim.on_anim_event(
        crate::animation::clip_events::ClipEventKind::MovementUnlock,
        "",
        |row| row == 85,
        |_| 0,
    );
    assert!(c.anim.start_locked);
    let mut c = MovementController::<()>::default();
    c.anim.on_anim_event(
        crate::animation::clip_events::ClipEventKind::MovementLock,
        "",
        |_| true,
        |_| 0,
    );
    assert!(!c.anim.start_locked);
}

/// The lock cases test no mode (no load of +0x54 from 0x00A6C03F to 0x00A6C073): a held stop or turn raising event
/// 23 sets the byte as a start does.
#[test]
fn on_anim_event_0x00a6bfa0_the_lock_tests_no_mode() {
    for kind in [Kind::Stop, Kind::Turn] {
        let mut c = holding(kind, 74);
        c.anim.on_anim_event(
            crate::animation::clip_events::ClipEventKind::MovementLock,
            "",
            |row| row == 74,
            |_| 0,
        );
        assert!(c.anim.start_locked, "{kind:?}");
    }
}
