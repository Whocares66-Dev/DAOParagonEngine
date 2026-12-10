//! `MovementController::HardStop` (0x00A63AF0) and the animation controller's `HardStop` it ends in (0x00A6BE10).

use super::MovementController;
use crate::ai::movement::anim_controller::Mode;
use crate::ai::movement::motion::Lean;
use crate::ai::movement::transition::Held;
use crate::ai::movement::transition::Kind;
use crate::ai::movement::{LeafPhase, Motion, MoveTweens, MoveWeights};
use crate::math::Vec3;

/// Fixture: an object id a move target names.
const TARGET: u32 = 7;

/// A controller running a path toward a move target, the keys driving it, a start clip held and its tree weighed.
fn running() -> MovementController {
    let mut c = MovementController {
        path: vec![Vec3::ZERO, Vec3::X],
        next: 1,
        motion: Motion::Moving,
        running: true,
        speed: 5.0,
        target_speed: 5.0,
        driven: true,
        move_target: Some(TARGET),
        ..Default::default()
    };
    c.anim.set_mode(Mode::Transition(Held {
        kind: Kind::Start,
        row: 3,
        node: (),
    }));
    c.anim.weights = Some(MoveTweens::at(MoveWeights {
        run: 1.0,
        straight: 1.0,
        left: 0.0,
        right: 0.0,
    }));
    c
}

/// Neither `SetState`, `EnterIdle`, `ClearTransition`, `ZeroTreeWeights` nor `StopLeafClips` writes the stop row
/// named (+0x60), the start's lock (+0x6E) or the desired facing (+0x8C).
#[test]
fn hard_stop_0x00a63af0_keeps_the_stop_row_the_lock_and_the_desired_facing() {
    let mut c = running();
    c.anim.stop_row = 74;
    c.anim.start_locked = true;
    c.desired_facing = Vec3::X;
    c.hard_stop();
    assert_eq!(c.anim.stop_row, 74);
    assert!(c.anim.start_locked);
    assert_eq!(c.desired_facing, Vec3::X);
}

/// 0x00A6BE13..0x00A6BE1D: from any mode the animation controller ends idle (mode 1) with no transition clip held:
/// from the loops, a start, a stop or a turn, `SetMode(1, 0)` -> `OnEnterIdleMode` (0x00A6B6C0) ->
/// `ClearTransition` (0x00A6A2B0, at 0x00A6B6ED, whatever mode is left; from the loops nothing is held, 0x00A6A2B8)
/// zeroes +0x5C (0x00A6A2F4). From the loops, with nothing held, nothing more is cleared: the stop row named
/// (+0x60), which `ClearTransition` does not write, is kept.
#[test]
fn hard_stop_0x00a6be10_ends_idle_with_no_clip_from_any_mode() {
    let held = |kind| Mode::Transition(Held { kind, row: 3, node: () });
    for (motion, mode) in [
        (Motion::Moving, Mode::Motion),
        (Motion::Moving, held(Kind::Start)),
        (Motion::Stopping, held(Kind::Stop)),
        (Motion::Turning, held(Kind::Turn)),
        (Motion::Idle, held(Kind::Turn)),
    ] {
        let mut c = MovementController::<()> {
            motion,
            ..Default::default()
        };
        c.anim.set_mode(mode);
        c.anim.stop_row = 74;
        c.hard_stop();
        assert_eq!(c.motion, Motion::Idle, "{motion:?}");
        assert_eq!(c.anim.held(), None, "{motion:?} {mode:?}");
        if matches!(mode, Mode::Motion) {
            assert_eq!(c.anim.stop_row, 74, "the stop row kept from the loops");
        }
    }
}

/// 0x00A6BE17: already idle (mode 1), `SetMode` is skipped and idle is not entered again: nothing of `EnterIdle`
/// (0x00A6ABF0) runs, so its `DeactivateWhenFaded` does not clear the active byte (+0x70), which `HardStop` itself
/// never writes; no clip is held and the lean stays at rest.
#[test]
fn hard_stop_0x00a6be10_does_not_reenter_idle_when_already_idle() {
    let mut c = MovementController::<()>::default();
    c.anim.active = true;
    c.hard_stop();
    assert!(c.anim.active, "+0x70 is not written");
    assert_eq!(c.motion, Motion::Idle);
    assert_eq!(c.anim.held(), None);
    assert_eq!(c.anim.lean, Lean::default());
}

/// 0x00A6BE24: `ZeroTreeWeights` (0x00A69CF0) zeroes the movement tree's weights whatever the mode, after the `JZ`
/// at 0x00A6BE17 joins: an idle controller whose tree still stands has its weights zeroed too.
#[test]
fn hard_stop_0x00a6be10_zeroes_the_weights_from_any_mode() {
    let mut idle = MovementController::<()>::default();
    idle.anim.weights = running().anim.weights;
    for mut c in [running(), idle] {
        assert!(c.anim.weights.is_some());
        c.hard_stop();
        assert!(c.anim.weights.is_none());
    }
}

/// 0x00A6BE2C: `StopLeafClips` (0x00A69AA0) stops the walk and run loops whatever the mode. The app plays them only
/// while the controller's speed is past a walk's (walk.rs, `walking`), so a hard stop from any moving state leaves
/// it 0 and the loops are stopped as a group.
#[test]
fn hard_stop_0x00a6be10_leaves_no_speed_for_the_leaf_loops() {
    for motion in [Motion::Moving, Motion::Stopping, Motion::Turning] {
        let mut c = MovementController::<()> {
            motion,
            speed: 5.0,
            target_speed: 5.0,
            ..Default::default()
        };
        c.hard_stop();
        assert_eq!((c.speed, c.target_speed), (0.0, 0.0), "{motion:?}");
    }
}

/// `StopLeafClips` writes only +0x6D and +0x68 (0x00A69AAD, 0x00A69ACA); the phase an event 26 left
/// (`leafStartOffset`, which `StartLeafClips` 0x00A69AD0 consumes) is kept for the loops' next start.
#[test]
fn hard_stop_0x00a6be10_keeps_the_leaf_phase() {
    let mut c = running();
    c.anim.leaf_phase.set_from_text("21");
    let kept = c.anim.leaf_phase;
    c.hard_stop();
    assert_eq!(c.anim.leaf_phase, kept);
    assert_ne!(c.anim.leaf_phase, LeafPhase::default());
}

/// Hard-stopping a creature (e.g. on death) drops any pending script-asked standing turn (`facing_asked`) so a later
/// update cannot turn a corpse over its death animation.
#[test]
fn hard_stop_clears_pending_facing_asked() {
    let mut c = running();
    c.facing_asked = Some(Vec3::X);
    c.hard_stop();
    assert_eq!(c.facing_asked, None);
}
