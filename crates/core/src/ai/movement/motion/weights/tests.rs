use super::*;
use crate::ai::movement::motion::tests::flags;

/// `ComputeRunBlend` (0x00A69B50) case by case: (speed, walk speed, run speed, combat, backward) and the blend.
#[test]
fn run_blend_0x00a69b50() {
    #[rustfmt::skip]
    let cases = [
        // 0x00A69B56..0x00A69B5D: the backward bit answers 0 before combat or the speed are read.
        ("backward", (3.0, 1.5, 4.0, false, true), 0.0),
        ("backward in combat", (3.0, 1.5, 4.0, true, true), 0.0),
        ("backward in combat standing", (0.0, 1.5, 4.0, true, true), 0.0),
        // 0x00A69B5F..0x00A69B6E: combat (+0x6C) answers 1 whatever the speed.
        ("combat standing", (0.0, 1.5, 4.0, true, false), 1.0),
        ("combat under the walk speed", (1.0, 1.5, 4.0, true, false), 1.0),
        ("combat at the walk speed", (1.5, 1.5, 4.0, true, false), 1.0),
        ("combat between the walk and the run speed", (3.0, 1.5, 4.0, true, false), 1.0),
        ("combat past the run speed", (8.0, 1.5, 4.0, true, false), 1.0),
        // 0x00A69B71..0x00A69B8B: past the walk speed, the speed over the run speed, not clamped.
        ("past the walk speed", (2.0, 1.5, 4.0, false, false), 0.5),
        ("at the run speed", (4.0, 1.5, 4.0, false, false), 1.0),
        ("past the run speed", (6.0, 1.5, 4.0, false, false), 1.5),
        // 0x00A69B7C..0x00A69B7F: equal to the walk speed or below it answers 0.
        ("at the walk speed", (1.5, 1.5, 4.0, false, false), 0.0),
        ("under the walk speed", (1.0, 1.5, 4.0, false, false), 0.0),
        ("standing", (0.0, 1.5, 4.0, false, false), 0.0),
        // 0x00A69B7C..0x00A69B8E: an unordered compare (a NaN speed) answers 0.
        ("a NaN speed", (f32::NAN, 1.5, 4.0, false, false), 0.0),
        ("a NaN walk speed", (2.0, f32::NAN, 4.0, false, false), 0.0),
        // 0x00A69B81: the run speed divides as it is, with no floor.
        ("a run speed of 0", (2.0, 1.5, 0.0, false, false), f32::INFINITY),
        ("a tiny run speed", (2.0, 1.5, 0.004, false, false), 2.0 / 0.004),
    ];
    for (case, (speed, walk, run, combat, backward), blend) in cases {
        assert_eq!(run_blend(speed, walk, run, combat, backward), blend, "{case}");
    }
}

/// 0x00A6B7BC: the backward bit sets `walkb` 1 and nothing of the forward branch, the lean not asked, even with the
/// forward and turn bits set and out of combat.
#[test]
fn backward_sets_walkb_alone_and_asks_no_lean() {
    for combat in [false, true] {
        let w = update_motion_weights(&flags(true, true, true, false), combat, 3.0, 1.5, 4.0, || {
            panic!("the lean is not asked going backward")
        });
        assert_eq!(w.walk_backward, Some(1.0));
        assert_eq!((w.walk_forward, w.run_forward, w.run_lean), (None, None, None));
        assert!(!w.reset_lean);
    }
}

/// 0x00A6B8A0: forward in combat sets `runf` 1 alone; the lean is neither asked nor reset.
#[test]
fn forward_in_combat_sets_runf_alone() {
    let w = update_motion_weights(&flags(true, false, true, false), true, 3.0, 1.5, 4.0, || {
        panic!("the lean is not asked in combat")
    });
    assert_eq!(w.run_forward, Some(1.0));
    assert_eq!((w.walk_forward, w.walk_backward, w.run_lean), (None, None, None));
    assert!(!w.reset_lean);
}

/// 0x00A6B7F9..0x00A6B822: out of combat, the lean is asked only while a turn bit (4 or 8) is set.
#[test]
fn the_lean_is_asked_only_while_turning() {
    for (left, right) in [(true, false), (false, true)] {
        let mut asked = false;
        update_motion_weights(&flags(true, false, left, right), false, 3.0, 1.5, 4.0, || {
            asked = true;
            0.25
        });
        assert!(asked);
    }
    let w = update_motion_weights(&flags(true, false, false, false), false, 3.0, 1.5, 4.0, || {
        panic!("the lean is not asked without a turn bit")
    });
    assert_eq!(w.walk_forward, Some(1.0));
}

/// 0x00A6B82F..0x00A6B884: `walkf` and `runf` both take 1 - |lean|, either side.
#[test]
fn walkf_and_runf_take_one_minus_the_lean() {
    for lean in [0.25f32, -0.25] {
        let w = update_motion_weights(&flags(true, false, true, false), false, 3.0, 1.5, 4.0, || lean);
        assert_eq!(w.walk_forward, Some(0.75));
        assert_eq!(w.run_forward, Some(0.75));
    }
}

/// `SetRunLeanWeights` (0x00A69BD0) of a forward move out of combat: the sides (`runleanl`, `runleanr`) and the
/// reset.
fn set_run_lean_weights(turn_left: bool, turn_right: bool, lean: f32) -> MotionWeights {
    update_motion_weights(&flags(true, false, turn_left, turn_right), false, 3.0, 1.5, 4.0, || {
        lean
    })
}

/// `SetRunLeanWeights` (0x00A69BD0) case by case: (turn left, turn right, lean), the sides and whether the
/// controller is reset.
#[test]
fn set_run_lean_weights_0x00a69bd0() {
    #[rustfmt::skip]
    let cases = [
        // 0x00A69BDC..0x00A69C13: neither turn bit resets the lean controller and sets both sides 0.
        ("no turn bit", (false, false, 0.5), (0.0, 0.0), true),
        // 0x00A69BEE..0x00A69BF5: a positive lean is `runleanr`'s, `runleanl` 0, no reset.
        ("a positive lean", (false, true, 0.5), (0.0, 0.5), false),
        // 0x00A69BFB..0x00A69C08: a negative lean's size is `runleanl`'s, `runleanr` 0, no reset.
        ("a negative lean", (true, false, -0.5), (0.5, 0.0), false),
        // 0x00A69C04: a lean of 0 or NaN (equal or unordered) leaves both sides 0, with no reset.
        ("a lean of 0", (true, false, 0.0), (0.0, 0.0), false),
        ("a lean of -0", (true, false, -0.0), (0.0, 0.0), false),
        ("a NaN lean", (true, false, f32::NAN), (0.0, 0.0), false),
        // 0x00A69BDC (`TEST [+0x40], 0xC`): either turn bit lets the lean through; the side is the lean's sign, not
        // the bit's.
        ("a positive lean on the left bit", (true, false, 0.5), (0.0, 0.5), false),
        ("a negative lean on the right bit", (false, true, -0.5), (0.5, 0.0), false),
        ("both bits", (true, true, 0.25), (0.0, 0.25), false),
    ];
    for (case, (left, right, lean), sides, reset) in cases {
        let w = set_run_lean_weights(left, right, lean);
        assert_eq!(w.run_lean, Some(sides), "{case}");
        assert_eq!(w.reset_lean, reset, "{case}");
    }
}

/// 0x00A69C40, 0x00A69C66: each side is `SetNodeWeight(name, weight, blend, 0)` at the controller's blend
/// ([`WEIGHT_RATE`]): the tree moves toward it by at most that a second, each side to its own weight.
#[test]
fn set_run_lean_weights_sides_tween_at_the_weight_rate() {
    use crate::ai::movement::{MoveTweens, WEIGHT_RATE};
    let w = set_run_lean_weights(false, true, 1.0);
    let mut tweens = MoveTweens::default();
    tweens.set(w.run, w.run_forward, w.run_lean);
    let now = tweens.update(0.1);
    assert!((now.right - WEIGHT_RATE * 0.1).abs() < 1e-5);
    assert_eq!(now.left, 0.0);
}

/// 0x00A6B7E9: with neither bit no direction or lean weight is set, the lean neither asked nor reset; the params
/// are.
#[test]
fn neither_bit_sets_only_the_params() {
    let w = update_motion_weights(&flags(false, false, true, false), false, 0.0, 1.5, 4.0, || {
        panic!("the lean is not asked standing")
    });
    assert_eq!(
        (w.walk_backward, w.walk_forward, w.run_forward, w.run_lean),
        (None, None, None, None)
    );
    assert!(!w.reset_lean);
    assert_eq!(
        (w.run, w.walk, w.walk_forward_group, w.walk_backward_group),
        (0.0, 1.0, 1.0, 0.0)
    );
}

/// 0x00A6B8C5..0x00A6B92E: `paramRun` the run blend of the speed (0 going backward, 1 in combat, unclamped past the
/// walk speed), `paramWalk` the rest, in every branch.
#[test]
fn param_run_is_the_run_blend_and_param_walk_the_rest() {
    let w = update_motion_weights(&flags(true, false, false, false), false, 6.0, 1.5, 4.0, || 0.0);
    assert_eq!((w.run, w.walk), (1.5, -0.5));
    let w = update_motion_weights(&flags(true, false, false, false), false, 1.0, 1.5, 4.0, || 0.0);
    assert_eq!((w.run, w.walk), (0.0, 1.0));
    let w = update_motion_weights(&flags(true, false, false, false), true, 1.0, 1.5, 4.0, || 0.0);
    assert_eq!((w.run, w.walk), (1.0, 0.0));
    let w = update_motion_weights(&flags(false, true, false, false), true, 6.0, 1.5, 4.0, || 0.0);
    assert_eq!((w.run, w.walk), (0.0, 1.0));
}

/// 0x00A6B930..0x00A6B99C: `paramWalkBackward` 1 and `paramWalkForward` 0 going backward, the other way round
/// otherwise.
#[test]
fn the_walk_groups_follow_the_backward_bit() {
    let back = update_motion_weights(&flags(false, true, false, false), false, 1.0, 1.5, 4.0, || 0.0);
    assert_eq!((back.walk_forward_group, back.walk_backward_group), (0.0, 1.0));
    for combat in [false, true] {
        let ahead = update_motion_weights(&flags(true, false, false, false), combat, 1.0, 1.5, 4.0, || 0.0);
        assert_eq!((ahead.walk_forward_group, ahead.walk_backward_group), (1.0, 0.0));
    }
}
