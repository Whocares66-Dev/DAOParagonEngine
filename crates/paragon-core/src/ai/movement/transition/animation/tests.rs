use super::*;

/// PlayTransition (0x00A6A300) makes row 0 current an extra time above 0.999999. The tail's tree
/// blend then wins for a loop left for itself. Otherwise the old animation fades at the 2.5 rate
/// passed to SetCurrentAnimation. Row 0 has no old animation to fade (0x00A5C840).
#[test]
fn play_transition_records_and_fades_by_next_weight() {
    use LeftFade::{Animation, Tree};

    assert_eq!(LEFT_ANIMATION_RATE, 2.5);
    for (current, next, weight, records, left) in [
        (1, 1, 1.0, 2, Tree),
        (1, 1, 0.999_999_f32.next_up(), 2, Tree),
        (1, 1, 0.999_999, 1, Animation),
        (1, 1, 0.5, 1, Animation),
        (1, 1, f32::NAN, 1, Animation),
        (103, 0, 0.0, 1, Animation),
        (103, 1, 1.0, 2, Animation),
        (0, 1, 0.0, 1, Tree),
        (0, 1, 1.0, 2, Tree),
        (0, 0, 0.0, 1, Tree),
    ] {
        assert_eq!(
            play_transition(current, next, weight),
            Handover { records, left },
            "{current} to {next} at {weight}"
        );
    }
}

/// EnterIdle (0x00A6ABF0) sets both animation IDs to the pause only over the movement tree.
#[test]
fn enter_idle_plays_the_pause_only_over_the_movement_tree() {
    assert_eq!(enter_idle(0), Some(IdlePause { row: 1, next: 1 }));
    for current in [1, 103, -1, i32::MAX] {
        assert_eq!(enter_idle(current), None, "{current}");
    }
}

/// `EndTransition` 0x00A6BF70: mode 4 (0x00A6BF76) pushes 2 to `SetMode` (0x00A6BF8E), so a start goes on to the
/// loops; mode 8 (0x00A6BF7B) pushes 1 (0x00A6BF84), so a stop goes to the pause; mode 0x10 (0x00A6BF7D, not
/// jumping at 0x00A6BF80) takes the stop's path, so a turn goes to the pause, not to the loops.
#[test]
fn end_transition_0x00a6bf70() {
    assert_eq!(end_transition(Kind::Start), EndsIn::Motion);
    assert_eq!(end_transition(Kind::Stop), EndsIn::Idle);
    assert_eq!(end_transition(Kind::Turn), EndsIn::Idle);
}

/// The tree's weights for `OnAnimEvent`'s event 25 test.
fn weights(run: f32, walk: f32, forward: f32, backward: f32) -> LoopWeights {
    LoopWeights {
        run,
        walk,
        forward,
        backward,
    }
}

/// `OnAnimEvent` 0x00A6BFA0's event 25 case by case: the loop rows, whether the controller is in mode 2, the tree's
/// weights (run, walk, forward, backward) and whether the stop row is taken.
#[test]
fn on_anim_event_0x00a6bfa0_event_25() {
    // 0x00B59A84 and 0x00B59A98. WalkBackward (55) hits the walk list before the
    // separate backward branch, so the same forward-dominance test applies.
    let run_rows = [70, 71, 72, 66, 65];
    let walk_rows = [56, 79, 78, 57, 52, 55, 54, 53];
    let other_rows = [0, 84, 74, 1];
    #[rustfmt::skip]
    let cases = [
        // 0x00A6C108..0x00A6C13D: a run loop's is taken in mode 2 with paramWalk not above paramRun.
        ("a run loop, run dominant", &run_rows[..], true, weights(0.8, 0.2, 1.0, 0.0), true),
        // 0x00A6C10C, 0x00A6C143: dropped out of mode 2 (a transition held) or with its walk above its run.
        ("a run loop, walk dominant", &run_rows[..], true, weights(0.2, 0.8, 1.0, 0.0), false),
        ("a run loop out of mode 2", &run_rows[..], false, weights(0.8, 0.2, 1.0, 0.0), false),
        // FCOMP / TEST AH, 0x41 (0x00A6C134..0x00A6C13D): equal weights store, and so does an unordered compare.
        ("a run loop, a tie", &run_rows[..1], true, weights(0.5, 0.5, 1.0, 0.0), true),
        ("a run loop, a NaN run", &run_rows[..1], true, weights(f32::NAN, 0.5, 1.0, 0.0), true),
        ("a walk loop, ties", &walk_rows[..1], true, weights(0.5, 0.5, 0.5, 0.5), true),
        // 0x00A6C15B..0x00A6C1C1: a walk loop's is taken in mode 2 with its walk not under its run and its forward
        // walk not under its backward one.
        ("a walk loop forward", &walk_rows[..], true, weights(0.2, 0.8, 1.0, 0.0), true),
        // 0x00A6C15F, 0x00A6C190, 0x00A6C1C3: dropped out of mode 2, with the run above the walk, or with the
        // backward walk above the forward one.
        ("a walk loop out of mode 2", &walk_rows[..], false, weights(0.2, 0.8, 1.0, 0.0), false),
        ("a walk loop, run dominant", &walk_rows[..], true, weights(0.8, 0.2, 1.0, 0.0), false),
        ("a walk loop backing", &walk_rows[..], true, weights(0.2, 0.8, 0.0, 1.0), false),
        // 0x00A6C1CB: any other clip's (a start's, a stop's, a clip of no row) is taken at once, whatever the mode
        // and weights.
        ("another clip out of mode 2", &other_rows[..], false, weights(0.0, 1.0, 0.0, 1.0), true),
        ("another clip in mode 2", &other_rows[..], true, weights(1.0, 0.0, 1.0, 0.0), true),
    ];
    for (case, rows, mode_2, w, taken) in cases {
        for &row in rows {
            assert_eq!(takes_set_transition(row, mode_2, w), taken, "{case}: {row}");
        }
    }
}

use crate::ai::movement::anim_controller::Mode;
use crate::ai::movement::movement_controller::MovementController;
use crate::ai::movement::{Motion, MoveFlags};

/// UpdateNoMotion (0x00A6BCC0) by mode, combat, turn bits and start lock. The four
/// columns are the outcomes for idle, moving, stopping and turning respectively.
#[test]
fn update_no_motion_by_mode_and_state() {
    use AnimMode::{Motion as Loops, Transition};
    use NoMotion::{Fade, Idle, Stay, Stop, Turn};

    let states = [Motion::Idle, Motion::Moving, Motion::Stopping, Motion::Turning];
    #[rustfmt::skip]
    let cases = [
        (Loops, false, false, false, [Idle, Idle, Stop, Idle]),
        (Loops, false, true,  false, [Idle, Idle, Stop, Idle]),
        (Loops, true,  true,  true,  [Idle, Idle, Stop, Idle]),
        (Transition(Kind::Start), false, false, false, [Stop; 4]),
        (Transition(Kind::Start), true,  true,  false, [Stop; 4]),
        (Transition(Kind::Start), false, false, true,  [Stay; 4]),
        (AnimMode::Idle, false, true,  false, [Fade, Fade, Fade, Turn]),
        (AnimMode::Idle, false, true,  true,  [Fade, Fade, Fade, Turn]),
        (AnimMode::Idle, true,  true,  false, [Fade; 4]),
        (AnimMode::Idle, false, false, false, [Fade; 4]),
        (Transition(Kind::Stop), true,  true, true,  [Idle, Stay, Stay, Stay]),
        (Transition(Kind::Stop), false, true, false, [Idle, Stay, Stay, Stay]),
        (Transition(Kind::Turn), false, true, false, [Idle, Stay, Stay, Stay]),
    ];
    for (mode, combat, turning, locked, expected) in cases {
        for (state, outcome) in states.into_iter().zip(expected) {
            assert_eq!(
                update_no_motion(mode, state, combat, turning, locked),
                outcome,
                "{mode:?} {state:?} combat={combat} turning={turning} locked={locked}"
            );
        }
    }
}

fn holding(kind: Kind) -> MovementController {
    let mut c = MovementController::default();
    c.anim.set_mode(Mode::Transition(Held { kind, row: 1, node: () }));
    c
}

/// `CCCreature::DropWalk` (0x006A2A20) sets state 0 under a stop or turn clip: the anim controller's next frame
/// lets it go for the pause; under a start not locked it drops to a stop, under a locked one it waits.
#[test]
fn update_no_motion_0x00a6bcc0_a_dropped_walk_ends_the_clip_held() {
    for kind in [Kind::Stop, Kind::Turn] {
        let mut w = holding(kind);
        w.set_state(Motion::Stopping);
        w.drop_walk();
        assert_eq!(w.update_no_motion(&MoveFlags::NONE), NoMotion::Idle, "{kind:?}");
    }
    let mut w = holding(Kind::Start);
    w.set_state(Motion::Moving);
    w.drop_walk();
    assert_eq!(w.update_no_motion(&MoveFlags::NONE), NoMotion::Stop);
    w.anim.start_locked = true;
    assert_eq!(w.update_no_motion(&MoveFlags::NONE), NoMotion::Stay);
}

/// A stop asked of the loops (`PlayerSteering::StopMoving` 0x00763810: state 3, no clip held) is mode 2 in state 3:
/// the stop is entered; in the pause, the tree fades. The mode is the anim controller's own, whatever the state.
#[test]
fn update_no_motion_0x00a6bcc0_reads_the_controllers_mode_and_state() {
    let mut w = MovementController::<()>::default();
    assert_eq!(w.anim.mode().kind(), AnimMode::Idle);
    assert_eq!(w.update_no_motion(&MoveFlags::NONE), NoMotion::Fade);
    w.set_state(Motion::Moving);
    assert_eq!(w.anim.mode().kind(), AnimMode::Idle, "the state does not move the mode");
    w.anim.set_mode(Mode::Motion);
    w.stop_moving();
    assert_eq!(w.motion, Motion::Stopping);
    assert_eq!(w.update_no_motion(&MoveFlags::NONE), NoMotion::Stop);
}

/// 0x00A6BD08: either turn bit of the flags (`MoveFlags::turning`, 4 or 8) is the turn the pause enters in state 4;
/// the height bit alone is not.
#[test]
fn update_no_motion_0x00a6bcc0_either_turn_bit_turns_the_pause() {
    let mut w = MovementController::<()>::default();
    w.set_state(Motion::Turning);
    let mut left = MoveFlags::NONE;
    left.turn_left = true;
    let mut right = MoveFlags::NONE;
    right.turn_right = true;
    let mut height = MoveFlags::NONE;
    height.height_changed = true;
    assert_eq!(w.update_no_motion(&left), NoMotion::Turn);
    assert_eq!(w.update_no_motion(&right), NoMotion::Turn);
    assert_eq!(w.update_no_motion(&height), NoMotion::Fade);
    w.anim.combat = true;
    assert_eq!(w.update_no_motion(&left), NoMotion::Fade);
}
