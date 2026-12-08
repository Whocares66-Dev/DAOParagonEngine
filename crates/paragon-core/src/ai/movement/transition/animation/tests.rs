use super::*;

/// Fixture: a looping animation's row (the pause's), its own next animation.
const FIXTURE_LOOP_ROW: i32 = 1;
/// Fixture: a one-shot animation's row.
const FIXTURE_ONE_SHOT_ROW: i32 = 103;

/// `PlayTransition` 0x00A6A300 with the next animation over 0.999999 (0x00A6A3AE, not jumping at 0x00A6A3B9): row 0
/// is made current at 0x00A6A417 and again at 0x00A6A744. The animation left, its own next one, is set to 0 by the
/// tail over the tree's blend (0x00A6A6CE) after the first call's fade.
#[test]
fn play_transition_0x00a6a300_records_row_0_twice_with_the_next_animation_wholly_in() {
    assert_eq!(
        play_transition(FIXTURE_LOOP_ROW, FIXTURE_LOOP_ROW, 1.0),
        Handover {
            records: 2,
            left: LeftFade::Tree
        }
    );
}

/// 0x00A6A3B9 (`TEST AH, 0x41; JNZ`): a weight at the double at 0x00B596E0, under it, or NaN is not wholly in. Row
/// 0 is made current once, in the tail (0x00A6A744), whose `PlayCurrentAnimation` sets the animation left to 0 at
/// 2.5 (0x00A5FBA9) after the tail's own set.
#[test]
fn play_transition_0x00a6a300_records_row_0_once_with_the_next_animation_not_wholly_in() {
    let once = Handover {
        records: 1,
        left: LeftFade::Animation,
    };
    assert_eq!(play_transition(FIXTURE_LOOP_ROW, FIXTURE_LOOP_ROW, FULL_WEIGHT), once);
    assert_eq!(play_transition(FIXTURE_LOOP_ROW, FIXTURE_LOOP_ROW, 0.5), once);
    assert_eq!(play_transition(FIXTURE_LOOP_ROW, FIXTURE_LOOP_ROW, f32::NAN), once);
    assert_eq!(play_transition(FIXTURE_ONE_SHOT_ROW, 0, 0.0), once);
}

/// `EnterIdle` (0x00A6ABF0) over the movement tree (+0x13C 0, 0x00A6AC25) plays row 1, the pause (the `PUSH 0x1` at
/// 0x00A6AC7F into `SetCurrentAnimation` at 0x00A6AC81), and stores it as the next animation (+0x140, 0x00A6ACA8).
#[test]
fn enter_idle_0x00a6abf0_plays_the_pause_over_the_movement_tree() {
    let idle = enter_idle(MOVEMENT_ANIMATION).expect("the pause is played over the movement tree");
    assert_eq!(idle.row, crate::game::performing::PAUSE_ROW);
    assert_eq!((idle.row, idle.next), (1, 1));
}

/// 0x00A6AC2C: with any current animation but row 0 (the pause itself, a scripted one-shot, a row below 0) the
/// `JNZ` skips the play and the store of the next animation.
#[test]
fn enter_idle_0x00a6abf0_leaves_another_animation_playing() {
    for current in [FIXTURE_LOOP_ROW, FIXTURE_ONE_SHOT_ROW, -1, i32::MAX] {
        assert_eq!(enter_idle(current), None, "{current}");
    }
}

/// The first `SetCurrentAnimation` (0x00A6A417) sets the animation left to 0 at 2.5 (0x00A5FBA9); the tail's set
/// over the tree's blend (0x00A6A6CE) is of the next animation, so an animation left that is not the next one keeps
/// the 2.5.
#[test]
fn play_transition_0x00a6a300_leaves_an_animation_that_is_not_the_next_one_at_its_own_rate() {
    assert_eq!(
        play_transition(FIXTURE_ONE_SHOT_ROW, FIXTURE_LOOP_ROW, 1.0),
        Handover {
            records: 2,
            left: LeftFade::Animation
        }
    );
}

/// The blend handed to `SetCurrentAnimation` is the float at 0x00B03B08, 2.5, and the weight tested the float
/// 0.999999.
#[test]
fn play_transition_0x00a6a300_constants() {
    assert_eq!(LEFT_ANIMATION_RATE, 2.5);
    assert_eq!(FULL_WEIGHT, 0.999_999);
}

/// With row 0 current no animation is left (`SetWeightById` 0x00A5C840 does nothing for row 0, 0x00A5C84F): the
/// movement tree's clip goes out with its `Motion` weight, over the tree's blend (0x00A6A795), whatever the next
/// animation weighs.
#[test]
fn play_transition_0x00a6a300_over_the_movement_tree_fades_over_the_trees_blend() {
    assert_eq!(play_transition(0, FIXTURE_LOOP_ROW, 0.0).left, LeftFade::Tree);
    assert_eq!(play_transition(0, FIXTURE_LOOP_ROW, 1.0).left, LeftFade::Tree);
    assert_eq!(play_transition(0, 0, 0.0).records, 1);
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
    // The rows bound here, so the table's borrows of them outlive it.
    let (run_rows, walk_rows, other_rows) = (RUN_LOOP_ROWS, WALK_LOOP_ROWS, [0, 84, 74, 1]);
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

/// 55 (0x37) is a walk loop: its walk-set test (0x00A6C152) comes before the 0x37 branch, so a backward walk
/// dominant does not let it name the stop.
#[test]
fn on_anim_event_0x00a6bfa0_row_55_is_tested_as_a_walk_loop() {
    assert!(WALK_LOOP_ROWS.contains(&0x37));
    assert!(!takes_set_transition(0x37, true, weights(0.2, 0.8, 0.0, 1.0)));
    assert!(takes_set_transition(0x37, true, weights(0.2, 0.8, 1.0, 0.0)));
}

use crate::ai::movement::anim_controller::Mode;
use crate::ai::movement::movement_controller::MovementController;
use crate::ai::movement::{Motion, MoveFlags};

const STATES: [Motion; 4] = [Motion::Idle, Motion::Moving, Motion::Stopping, Motion::Turning];

/// 0x00A6BCCB..0x00A6BCDC: the loops in state 3 go to the stop (`SetMode(8, 0)`), whatever the combat byte, the
/// turn bits or the start's lock.
#[test]
fn update_no_motion_0x00a6bcc0_the_loops_stop_in_state_3() {
    for (combat, turning, locked) in [(false, false, false), (true, true, true)] {
        assert_eq!(
            update_no_motion(AnimMode::Motion, Motion::Stopping, combat, turning, locked),
            NoMotion::Stop
        );
    }
}

/// 0x00A6BCD4 -> 0x00A6BD76: the loops in any other state go to the pause (`SetMode(1, 0)`).
#[test]
fn update_no_motion_0x00a6bcc0_the_loops_go_to_the_pause_in_any_other_state() {
    for state in [Motion::Idle, Motion::Moving, Motion::Turning] {
        assert_eq!(
            update_no_motion(AnimMode::Motion, state, false, true, false),
            NoMotion::Idle,
            "{state:?}"
        );
    }
}

/// 0x00A6BCE8..0x00A6BCF6: a start goes to the stop in every state unless locked (+0x6E), when nothing happens.
#[test]
fn update_no_motion_0x00a6bcc0_a_start_stops_unless_locked() {
    let start = AnimMode::Transition(Kind::Start);
    for state in STATES {
        assert_eq!(
            update_no_motion(start, state, false, false, false),
            NoMotion::Stop,
            "{state:?}"
        );
        assert_eq!(
            update_no_motion(start, state, true, true, false),
            NoMotion::Stop,
            "{state:?}"
        );
        assert_eq!(
            update_no_motion(start, state, false, false, true),
            NoMotion::Stay,
            "{state:?}"
        );
    }
}

/// 0x00A6BD02..0x00A6BD1B: the pause goes to the standing turn (`SetMode(0x10, 0)`) out of combat, with a turn bit,
/// in state 4.
#[test]
fn update_no_motion_0x00a6bcc0_the_pause_turns_out_of_combat_in_state_4() {
    assert_eq!(
        update_no_motion(AnimMode::Idle, Motion::Turning, false, true, false),
        NoMotion::Turn
    );
    // Mode 1's branch loads +0x6C, +0x40 and +0x13C alone (0x00A6BD02, 0x00A6BD08, 0x00A6BD0E): the start's lock
    // (+0x6E) set changes nothing.
    assert_eq!(
        update_no_motion(AnimMode::Idle, Motion::Turning, false, true, true),
        NoMotion::Turn
    );
}

/// 0x00A6BD06, 0x00A6BD0C, 0x00A6BD15 -> 0x00A6BD23: in combat, with no turn bit, or in another state, the pause
/// runs `DeactivateWhenFaded`.
#[test]
fn update_no_motion_0x00a6bcc0_the_pause_otherwise_fades() {
    let idle = AnimMode::Idle;
    assert_eq!(
        update_no_motion(idle, Motion::Turning, true, true, false),
        NoMotion::Fade
    );
    assert_eq!(
        update_no_motion(idle, Motion::Turning, false, false, false),
        NoMotion::Fade
    );
    for state in [Motion::Idle, Motion::Moving, Motion::Stopping] {
        assert_eq!(
            update_no_motion(idle, state, false, true, false),
            NoMotion::Fade,
            "{state:?}"
        );
    }
}

/// 0x00A6BD50..0x00A6BD5F: a stop goes to the pause in state 0 and stays in any other.
#[test]
fn update_no_motion_0x00a6bcc0_a_stop_goes_to_the_pause_in_state_0() {
    let stop = AnimMode::Transition(Kind::Stop);
    assert_eq!(update_no_motion(stop, Motion::Idle, true, true, true), NoMotion::Idle);
    for state in [Motion::Moving, Motion::Stopping, Motion::Turning] {
        assert_eq!(
            update_no_motion(stop, state, false, true, false),
            NoMotion::Stay,
            "{state:?}"
        );
    }
}

/// 0x00A6BD66..0x00A6BD78: a turn goes to the pause in state 0 and stays in any other. The branch
/// loads the state (+0x13C, 0x00A6BD6B) alone: a turn bit set in the flags changes nothing.
#[test]
fn update_no_motion_0x00a6bcc0_a_turn_goes_to_the_pause_in_state_0() {
    let turn = AnimMode::Transition(Kind::Turn);
    assert_eq!(update_no_motion(turn, Motion::Idle, false, true, false), NoMotion::Idle);
    for state in [Motion::Moving, Motion::Stopping, Motion::Turning] {
        assert_eq!(
            update_no_motion(turn, state, false, true, false),
            NoMotion::Stay,
            "{state:?}"
        );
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
    assert_eq!(holding(Kind::Turn).anim.mode().kind(), AnimMode::Transition(Kind::Turn));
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
