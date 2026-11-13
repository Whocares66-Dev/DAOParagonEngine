//! The movement controller's run blend and motion class (`MovementAnimController`, #368; read for #351 as DAOLib dev/ANIMATION.md's
//! "movement tree" and the reconciled readings of the animation controllers).
//!
//! The tree's `Run` weight is the controller's run blend, and `Walk` the rest; the motion class is what the transitions,
//! the start and stop clips and the animation events ask for.

/// The run blend (`ComputeRunBlend`, 0x00A69B50): 0 going backward, 1 in combat, else the speed over Game_RunSpeed once
/// it is past Game_WalkSpeed and 0 below, not clamped.
pub fn run_blend(speed: f32, walk_speed: f32, run_speed: f32, combat: bool, backward: bool) -> f32 {
    if backward {
        0.0
    } else if combat {
        1.0
    } else if speed > walk_speed {
        speed / run_speed.max(0.01)
    } else {
        0.0
    }
}

/// The weights `MovementAnimController::UpdateMotionWeights` (0x00A6B7A0) sets on the movement tree for one frame. A name it
/// does not set this frame is `None`: the tree keeps the weight it had.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionWeights {
    /// `walkb`: 1 while moving backward (the move flags' bit 2). Paragon loads no `walkb` for the exploring tree.
    #[cfg_attr(not(test), allow(dead_code))]
    pub walk_backward: Option<f32>,
    /// `walkf`: 1 - |lean| for a forward move out of combat.
    #[cfg_attr(not(test), allow(dead_code))]
    pub walk_forward: Option<f32>,
    /// `runf`: 1 - |lean| for a forward move out of combat, 1 in combat.
    pub run_forward: Option<f32>,
    /// `runleanl` and `runleanr` (`SetRunLeanWeights` 0x00A69BD0): for a forward move out of combat, the lean's negative and
    /// positive parts, both 0 while neither turn bit is set.
    pub run_lean: Option<(f32, f32)>,
    /// `SetRunLeanWeights` reset the lean controller (0x00A6E200): a forward move out of combat with neither turn bit.
    pub reset_lean: bool,
    /// `paramRun`: `ComputeRunBlend` (0x00A69B50) of the speed and the flags.
    pub run: f32,
    /// `paramWalk`: 1 - `paramRun`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub walk: f32,
    /// `paramWalkForward`: 0 while moving backward, else 1.
    #[cfg_attr(not(test), allow(dead_code))]
    pub walk_forward_group: f32,
    /// `paramWalkBackward`: 1 while moving backward, else 0.
    #[cfg_attr(not(test), allow(dead_code))]
    pub walk_backward_group: f32,
}

/// `MovementAnimController::UpdateMotionWeights` (0x00A6B7A0), the weights it sets from the move flags (`ComputeMoveFlags`
/// 0x00A6A0B0), the combat flag (+0x6C) and the animation's speed (+0x134):
/// - backward (bit 2): `walkb` 1; else forward (bit 1): in combat `runf` 1, out of it `walkf` and `runf` 1 - |lean| and the
///   lean's sides (`SetRunLeanWeights` 0x00A69BD0), the lean `lean()` (`ComputeRunLean` 0x00A6A9A0) asked only while a turn
///   bit (4 or 8) is set, else 0 and the lean controller reset; neither bit sets none of these;
/// - always `paramRun` the run blend ([`run_blend`], 0 while backward), `paramWalk` the rest, and `paramWalkForward` /
///   `paramWalkBackward` 1 and 0 by the backward bit.
pub fn update_motion_weights(
    flags: &paragon_core::movement::MoveFlags,
    combat: bool,
    speed: f32,
    walk_speed: f32,
    run_speed: f32,
    lean: impl FnOnce() -> f32,
) -> MotionWeights {
    let mut weights = MotionWeights {
        walk_backward: None,
        walk_forward: None,
        run_forward: None,
        run_lean: None,
        reset_lean: false,
        run: 0.0,
        walk: 0.0,
        walk_forward_group: 0.0,
        walk_backward_group: 0.0,
    };
    if flags.backward {
        weights.walk_backward = Some(1.0);
    } else if flags.forward {
        if combat {
            weights.run_forward = Some(1.0);
        } else {
            let lean = if flags.turning() { lean() } else { 0.0 };
            let straight = 1.0 - lean.abs();
            weights.walk_forward = Some(straight);
            weights.run_forward = Some(straight);
            // `SetRunLeanWeights`: reset with no turn bit; the sides 0 then (0x00A69BD8..0x00A69C13).
            weights.reset_lean = !flags.turning();
            weights.run_lean = Some(if flags.turning() {
                ((-lean).max(0.0), lean.max(0.0))
            } else {
                (0.0, 0.0)
            });
        }
    }
    let run = run_blend(speed, walk_speed, run_speed, combat, flags.backward);
    weights.run = run;
    weights.walk = 1.0 - run;
    (weights.walk_forward_group, weights.walk_backward_group) = if flags.backward { (0.0, 1.0) } else { (1.0, 0.0) };
    weights
}

/// The motion class (`ComputeMotionClass`, 0x00A6A7E0), what the controller's moving is called: backward 3; forward
/// running (the blend above 0.5, 0x00AE7104) 1, else walking 2; neither, 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionClass {
    None = 0,
    Run = 1,
    Walk = 2,
    Backward = 3,
}

pub fn motion_class(forward: bool, backward: bool, blend: f32) -> MotionClass {
    if backward {
        MotionClass::Backward
    } else if forward {
        if blend > 0.5 {
            MotionClass::Run
        } else {
            MotionClass::Walk
        }
    } else {
        MotionClass::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blend_is_the_speed_over_the_run_speed_past_the_walk_speed() {
        assert_eq!(run_blend(1.0, 1.5, 4.0, false, false), 0.0);
        assert_eq!(run_blend(1.5, 1.5, 4.0, false, false), 0.0);
        assert!((run_blend(2.0, 1.5, 4.0, false, false) - 0.5).abs() < 1e-6);
        // Not clamped.
        assert!((run_blend(6.0, 1.5, 4.0, false, false) - 1.5).abs() < 1e-6);
        // Combat is the run; backward is the walk's, whatever the rest.
        assert_eq!(run_blend(0.0, 1.5, 4.0, true, false), 1.0);
        assert_eq!(run_blend(4.0, 1.5, 4.0, true, true), 0.0);
    }

    use paragon_core::movement::MoveFlags;

    fn flags(forward: bool, backward: bool, turn_left: bool, turn_right: bool) -> MoveFlags {
        MoveFlags {
            forward,
            backward,
            turn_left,
            turn_right,
            strafe_left: false,
            strafe_right: false,
            height_changed: false,
            strafe_weight: 1.0,
        }
    }

    /// 0x00A6B7BC: the backward bit sets `walkb` 1 and nothing of the forward branch, the lean not asked, even with the forward
    /// and turn bits set and out of combat.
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

    /// 0x00A69BD0: `runleanr` the positive lean, `runleanl` the negative's size; no turn bit: both 0 and the controller reset.
    #[test]
    fn the_lean_sides_and_the_reset() {
        let right = update_motion_weights(&flags(true, false, false, true), false, 3.0, 1.5, 4.0, || 0.5);
        assert_eq!(right.run_lean, Some((0.0, 0.5)));
        assert!(!right.reset_lean);
        let left = update_motion_weights(&flags(true, false, true, false), false, 3.0, 1.5, 4.0, || -0.5);
        assert_eq!(left.run_lean, Some((0.5, 0.0)));
        assert!(!left.reset_lean);
        let straight = update_motion_weights(&flags(true, false, false, false), false, 3.0, 1.5, 4.0, || 0.5);
        assert_eq!(straight.run_lean, Some((0.0, 0.0)));
        assert!(straight.reset_lean);
    }

    /// 0x00A6B7E9: with neither bit no direction or lean weight is set, the lean neither asked nor reset; the params are.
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

    /// 0x00A6B8C5..0x00A6B92E: `paramRun` the run blend of the speed (0 going backward, 1 in combat, unclamped past the walk
    /// speed), `paramWalk` the rest, in every branch.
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

    /// 0x00A6B930..0x00A6B99C: `paramWalkBackward` 1 and `paramWalkForward` 0 going backward, the other way round otherwise.
    #[test]
    fn the_walk_groups_follow_the_backward_bit() {
        let back = update_motion_weights(&flags(false, true, false, false), false, 1.0, 1.5, 4.0, || 0.0);
        assert_eq!((back.walk_forward_group, back.walk_backward_group), (0.0, 1.0));
        for combat in [false, true] {
            let ahead = update_motion_weights(&flags(true, false, false, false), combat, 1.0, 1.5, 4.0, || 0.0);
            assert_eq!((ahead.walk_forward_group, ahead.walk_backward_group), (1.0, 0.0));
        }
    }

    #[test]
    fn the_class_runs_above_half_a_blend() {
        assert_eq!(motion_class(true, false, 0.5), MotionClass::Walk);
        assert_eq!(motion_class(true, false, 0.51), MotionClass::Run);
        assert_eq!(motion_class(false, true, 1.0), MotionClass::Backward);
        assert_eq!(motion_class(false, false, 1.0), MotionClass::None);
    }
}
