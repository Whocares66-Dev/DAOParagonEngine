use super::MovementController;
use crate::ai::movement::WEIGHT_RATE;
use crate::ai::movement::anim_controller::{ALL_OF_RUNF, Mode, NO_LEAN};
use crate::ai::movement::{Motion, MoveWeights};

/// Fixture: a frame, seconds.
const FRAME: f32 = 0.1;
/// Fixture: a lean to the left.
const LEAN: (f32, f32) = (0.25, 0.0);

/// A walk begun stands at its targets at once (Paragon's blend is a ratio: the exe's rise from 0 is the mode's own
/// fade-in), all of `runf` and no lean where the controller sets them not; then each weight goes toward what the
/// controller sets at 4 a second (`UpdateMotionWeights` 0x00A6B7A0), and one it does not set goes on toward the
/// target it last had.
#[test]
fn a_walk_begins_at_its_targets_and_then_fades_toward_them() {
    let mut c = MovementController::<()> {
        motion: Motion::Moving,
        ..Default::default()
    };
    c.anim.set_move_weights(true, 0.0, None, None);
    assert_eq!(
        c.anim.weights.map(|w| w.weights()),
        Some(MoveWeights {
            run: 0.0,
            straight: ALL_OF_RUNF,
            left: NO_LEAN,
            right: NO_LEAN,
        })
    );
    c.anim.set_move_weights(true, 1.0, None, Some(LEAN));
    let w = c.anim.weights.as_mut().unwrap().update(FRAME);
    assert!((w.run - WEIGHT_RATE * FRAME).abs() < 1e-6, "{w:?}");
    assert!((w.left - LEAN.0).abs() < 1e-6, "{w:?}");
    assert_eq!(w.straight, ALL_OF_RUNF);
}

/// Not walking the controller sets no weight (a stop, mode 8: they stand); idle with no transition held the tree
/// has faded and its weights are zeroed (`DeactivateWhenFaded` 0x00A69DF0), so the next walk begins at its targets
/// again.
#[test]
fn a_stop_keeps_the_weights_and_idle_zeroes_them() {
    let mut c = MovementController::<()> {
        motion: Motion::Stopping,
        ..Default::default()
    };
    c.anim.set_mode(Mode::Motion);
    c.anim.set_move_weights(true, 1.0, None, None);
    c.anim.set_move_weights(false, 0.0, None, None);
    assert!(c.anim.weights.is_some(), "a stop sets none: they stand");
    c.motion = Motion::Idle;
    c.anim.set_mode(Mode::Idle);
    c.anim.set_move_weights(false, 0.0, None, None);
    assert!(c.anim.weights.is_none());
}
