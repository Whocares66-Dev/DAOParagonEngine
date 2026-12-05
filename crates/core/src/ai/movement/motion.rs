//! The movement controller's run blend and motion class (`MovementAnimController`, #368; read for #351 as DAOLib dev/ANIMATION.md's
//! "movement tree" and the reconciled readings of the animation controllers).
//!
//! The tree's `Run` weight is the controller's run blend, and `Walk` the rest; the motion class is what the transitions,
//! the start and stop clips and the animation events ask for.
//!
//! The run's lean into a turn (#353; `LeanController`, read for #351: its update 0x00A6DEE0, its decay 0x00A6DDC0,
//! and the movement controller's weights 0x00A6B7A0 → 0x00A69BD0).
//!
//! Each frame of a run forward out of combat with no strafe (the movement controller, 0x00A6A9A0), the lean follows the
//! turn: the angle between last frame's heading and this one's over the frame's time, a full lean at 90 degrees a
//! second, signed by the turn's side (a left turn negative). It moves toward that at a rate that grows by half each
//! frame, up to 0.002 a millisecond, or up to 0.05 when the turn reverses; when the heading holds it decays to 0 the
//! same way. The run's `runleanl` takes the negative lean, `runleanr` the positive, and `runf` (and `walkf`) the rest,
//! 1 - |lean|. The controller is asked only while those hold (0x00A6A9A0: no combat, both lean clips present, the run
//! speed, and the move flags' strafe bits 0x10 and 0x20 clear, which 0x00A6A0B0 sets only while strafing, i.e. in
//! combat, so out of combat they are always clear); a frame it is not asked gives lean 0 and leaves the controller's
//! heading and lean as they were, so a run resumed after a slower stretch starts from the old heading. It is reset only
//! on entering idle (EnterIdle 0x00A6ABF0) and stop (0x00A6AD50) (0x00A6E200).

use crate::math::Vec2;
// The run blend and motion class were the app's creature/motion.rs, the lean its creature/lean.rs (#392).

/// The run blend (`ComputeRunBlend`, 0x00A69B50): 0 going backward, 1 in combat, else the speed over Game_RunSpeed once
/// it is past Game_WalkSpeed and 0 below (a NaN speed too: the unordered compare, 0x00A69B7C), not clamped. The divisor is
/// the run speed as it is (`FDIV [ECX + 0x34]`, 0x00A69B81), with no floor (the app loads no run speed of 0: it falls to
/// the walk speed). The x87 stack slot the answer passes through (0x00A69B54..0x00A69B90) is the compiler's, not a rule.
pub fn run_blend(speed: f32, walk_speed: f32, run_speed: f32, combat: bool, backward: bool) -> f32 {
    if backward {
        0.0
    } else if combat {
        1.0
    } else if speed > walk_speed {
        speed / run_speed
    } else {
        0.0
    }
}

/// The weights `MovementAnimController::UpdateMotionWeights` (0x00A6B7A0) sets on the movement tree for one frame. A name it
/// does not set this frame is `None`: the tree keeps the weight it had.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionWeights {
    /// `walkb`: 1 while moving backward (the move flags' bit 2). Paragon loads no `walkb` for the exploring tree.
    pub walk_backward: Option<f32>,
    /// `walkf`: 1 - |lean| for a forward move out of combat.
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
    pub walk: f32,
    /// `paramWalkForward`: 0 while moving backward, else 1.
    pub walk_forward_group: f32,
    /// `paramWalkBackward`: 1 while moving backward, else 0.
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
    flags: &crate::ai::movement::MoveFlags,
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

/// `MovementAnimController::ComputeRunLean` (0x00A6A9A0): the lean of the run's turn, asked of the lean controller
/// ([`Lean::update`], `LeanController::Update` 0x00A6DEE0, which decays it, `Decay` 0x00A6DDC0, where it answers 0 with a
/// lean left: 0x00A6AA2A..0x00A6AA45) only out of combat (+0x6C), with both run lean clips in the current tree
/// (`HasAnimationById` of rows 0x42 and 0x41; `lean_clips`), at the run speed (`IsRunSpeed` 0x00A69C70 of the speed the
/// animation is given, `speeds` holding it and the run speed) and with neither strafe bit (0x10, 0x20). Else 0, the controller
/// left as it was: its heading and lean are not touched.
/// The exe's null check on the controller (+0x14, 0x00A6A9AA) is not ported: the caller's controller always holds a
/// [`Lean`] (`MovementController`, movement_controller.rs).
pub fn compute_run_lean(
    lean: &mut Lean,
    lean_clips: bool,
    combat: bool,
    flags: &crate::ai::movement::MoveFlags,
    (speed, run_speed): (f32, f32),
    ms: i32,
    heading: Vec2,
) -> f32 {
    if combat
        || !lean_clips
        || !crate::ai::movement::is_run_speed(speed, run_speed)
        || flags.strafe_left
        || flags.strafe_right
    {
        return 0.0;
    }
    lean.update(ms, heading)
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

/// A full lean at a turn of about 90 degrees a second: the double at 0x00B59BF0 (bytes 0x3FF921FA20000000), which is
/// pi / 2 cut to a float's 24 bits, 1.5707952, not `FRAC_PI_2` (1.5707964; `LeanController::Update` 0x00A6DEE0 divides the
/// angle by this times the frame's seconds).
const FULL_TURN: f32 = f64::from_bits(0x3FF9_21FA_2000_0000) as f32;
/// The rate's caps, per millisecond: toward the turn (the double at 0x00B0FC00, `Update` 0x00A6E162) and on a reversal
/// or a decay (the double at 0x00AF70B0, which `Update` 0x00A6E144 and `Decay` 0x00A6DE05 multiply the milliseconds by
/// as doubles). Each double holds a float widened, not the decimal: 0x3F60624DE0000000 is 0.002f (0.0020000000949949026)
/// and 0x3FA99999A0000000 is 0.05f (0.05000000074505806).
const RATE_CAP: f64 = 0.002_f32 as f64;
const RATE_CAP_REVERSE: f64 = 0.05_f32 as f64;
/// The rate's growth a frame (0x00B03BE8).
const GROWTH: f32 = 1.5;

/// The frame's seconds as the lean controller takes them: its whole milliseconds over 1000 (`FILD`, `FDIV double
/// [0x00AEBC00]`, stored as a float: `Decay` 0x00A6DDD3..0x00A6DDF2, `Update` 0x00A6DFFB..0x00A6E018).
fn frame_seconds(ms: i32) -> f32 {
    (f64::from(ms) / 1000.0) as f32
}

/// The lean of one creature: its last heading, the lean and the rate it moves at.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lean {
    heading: Option<Vec2>,
    value: f32,
    rate: f32,
}

impl Lean {
    /// `LeanController::Update` (0x00A6DEE0) with the frame's whole milliseconds and the creature's heading (a unit vector
    /// in the ground's plane), with its caller's decay folded in (`ComputeRunLean` 0x00A6AA2A..0x00A6AA45: an answer of 0
    /// with a lean left decays it, [`Self::decay`]). Returns the lean.
    /// - No heading yet (the stored one all 0, 0x00A6DEEE..0x00A6DF0B): the heading kept, the lean (0: only a reset or a
    ///   new controller has none) answered.
    /// - The angle from the old heading (`acos` of their dot, taken wide and clamped to [-1, 1], 0x00A6DF2B..0x00A6DFA3,
    ///   kept as a float) in thousandths flooring to 0 (0x00A6DFCC..0x00A6DFE7): the heading kept, the decay.
    /// - Else the target is the angle over [`FULL_TURN`] times the frame's seconds (the product not rounded, 0x00A6E02A;
    ///   0 ms divides to infinity), clamped to [0, 1], negated where the z of old x new is above 0 (a left turn,
    ///   0x00A6E0CF); the heading kept. A target equal to the lean zeroes the step (+0x24, 0x00A6E1D9) and answers it.
    ///   Else the step is the frame's seconds where it was 0, else half as much again (as a double), on a reversal (the
    ///   lean and target of opposite signs, 0x00A6E11A..0x00A6E13E) no less than [`RATE_CAP_REVERSE`] a millisecond, else
    ///   no more than [`RATE_CAP`] (0x00A6E144..0x00A6E180); the lean moves toward the target by it, stored as the target
    ///   where it would reach or pass it (0x00A6E183..0x00A6E1CB).
    ///
    /// The exe's +2^32 on a millisecond count below 0 (0x00A6E000) is not ported, as in [`Self::decay`].
    pub fn update(&mut self, ms: i32, heading: Vec2) -> f32 {
        let Some(prev) = self.heading.replace(heading) else {
            return self.value;
        };
        let dot = (f64::from(prev.x) * f64::from(heading.x) + f64::from(prev.y) * f64::from(heading.y)) as f32;
        let angle = f64::from(dot.clamp(-1.0, 1.0)).acos() as f32;
        if (angle * 1000.0).floor() == 0.0 {
            return self.decay(ms);
        }
        let dt = frame_seconds(ms);
        let mut target = ((f64::from(angle) / (f64::from(FULL_TURN) * f64::from(dt))) as f32).clamp(0.0, 1.0);
        // The cross's z, taken wide as the dot is (0x00A6E0B2..0x00A6E0BF): a float's products could round it to 0.
        let cross = (f64::from(prev.x) * f64::from(heading.y) - f64::from(prev.y) * f64::from(heading.x)) as f32;
        if cross > 0.0 {
            target = -target;
        }
        if target == self.value {
            self.rate = 0.0;
            return self.value;
        }
        self.rate = if self.rate == 0.0 {
            dt
        } else {
            let grown = f64::from(self.rate) * f64::from(GROWTH);
            let reversal = (self.value > 0.0 && target < 0.0) || (self.value < 0.0 && target > 0.0);
            (if reversal {
                grown.max(f64::from(ms) * RATE_CAP_REVERSE)
            } else {
                grown.min(f64::from(ms) * RATE_CAP)
            }) as f32
        };
        self.value = if self.value < target {
            (self.value + self.rate).min(target)
        } else {
            (self.value - self.rate).max(target)
        };
        self.value
    }

    /// `LeanController::Decay` (0x00A6DDC0), the frame's whole milliseconds `ms`: a lean of 0 is answered as it is, the step
    /// (+0x24) kept (0x00A6DDCA). Else the step is the frame's seconds where it was 0 (0x00A6DDEC), else half as much again,
    /// capped at [`RATE_CAP_REVERSE`] a millisecond (0x00A6DE05..0x00A6DE23: both products are doubles', compared before
    /// the store rounds the one kept to a float, the grown step kept where it is not over the cap); and the lean (+0x20)
    /// moves toward 0 by the step, stopping at 0 (0x00A6DE26..0x00A6DE6B). Answers the lean.
    /// The exe's +2^32 on a millisecond count below 0 (0x00A6DDE6, 0x00A6DDFF) is not ported: the count is `ftol` of the
    /// frame's time, never below 0 (`CCCreature::UpdateMovement` 0x006BB8B0, [`crate::ai::movement::controller_ms`]).
    pub fn decay(&mut self, ms: i32) -> f32 {
        if self.value == 0.0 {
            return self.value;
        }
        self.rate = if self.rate == 0.0 {
            frame_seconds(ms)
        } else {
            let grown = f64::from(self.rate) * f64::from(GROWTH);
            let cap = f64::from(ms) * RATE_CAP_REVERSE;
            (if grown > cap { cap } else { grown }) as f32
        };
        self.value -= self.value.clamp(-self.rate, self.rate);
        self.value
    }

    /// Turning stopped: the controller reset (0x00A6E200).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// The run's three weights from the lean the controller gave this frame: `runf`, `runleanl`, `runleanr`
    /// (0x00A69BD0). The lean is the update's result, or 0 on a frame the controller was not asked (below).
    pub fn weights(lean: f32) -> (f32, f32, f32) {
        (1.0 - lean.abs(), (-lean).max(0.0), lean.max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x00A69B56..0x00A69B5D: the backward bit answers 0 before combat or the speed are read.
    #[test]
    fn run_blend_backward_is_zero_even_in_combat_and_past_the_walk_speed() {
        assert_eq!(run_blend(3.0, 1.5, 4.0, false, true), 0.0);
        assert_eq!(run_blend(3.0, 1.5, 4.0, true, true), 0.0);
        assert_eq!(run_blend(0.0, 1.5, 4.0, true, true), 0.0);
    }

    /// 0x00A69B5F..0x00A69B6E: combat (+0x6C) answers 1 whatever the speed.
    #[test]
    fn run_blend_in_combat_is_one_whatever_the_speed() {
        for speed in [0.0, 1.0, 1.5, 3.0, 8.0] {
            assert_eq!(run_blend(speed, 1.5, 4.0, true, false), 1.0);
        }
    }

    /// 0x00A69B71..0x00A69B8B: past the walk speed, the speed over the run speed, not clamped.
    #[test]
    fn run_blend_past_the_walk_speed_is_the_speed_over_the_run_speed_unclamped() {
        assert_eq!(run_blend(2.0, 1.5, 4.0, false, false), 0.5);
        assert_eq!(run_blend(4.0, 1.5, 4.0, false, false), 1.0);
        assert_eq!(run_blend(6.0, 1.5, 4.0, false, false), 1.5);
    }

    /// 0x00A69B7C..0x00A69B7F: equal to the walk speed or below it answers 0.
    #[test]
    fn run_blend_at_or_below_the_walk_speed_is_zero() {
        assert_eq!(run_blend(1.5, 1.5, 4.0, false, false), 0.0);
        assert_eq!(run_blend(1.0, 1.5, 4.0, false, false), 0.0);
        assert_eq!(run_blend(0.0, 1.5, 4.0, false, false), 0.0);
    }

    /// 0x00A69B7C..0x00A69B8E: an unordered compare (a NaN speed) answers 0.
    #[test]
    fn run_blend_of_a_nan_speed_is_zero() {
        assert_eq!(run_blend(f32::NAN, 1.5, 4.0, false, false), 0.0);
        assert_eq!(run_blend(2.0, f32::NAN, 4.0, false, false), 0.0);
    }

    /// 0x00A69B81: the run speed divides as it is, with no floor.
    #[test]
    fn run_blend_divides_by_the_run_speed_with_no_floor() {
        assert_eq!(run_blend(2.0, 1.5, 0.0, false, false), f32::INFINITY);
        assert_eq!(run_blend(2.0, 1.5, 0.004, false, false), 2.0 / 0.004);
    }

    use crate::ai::movement::MoveFlags;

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

    /// `SetRunLeanWeights` (0x00A69BD0) of a forward move out of combat: the sides (`runleanl`, `runleanr`) and the reset.
    fn set_run_lean_weights(turn_left: bool, turn_right: bool, lean: f32) -> MotionWeights {
        update_motion_weights(&flags(true, false, turn_left, turn_right), false, 3.0, 1.5, 4.0, || {
            lean
        })
    }

    /// 0x00A69BDC..0x00A69C13: neither turn bit resets the lean controller and sets both sides 0.
    #[test]
    fn set_run_lean_weights_without_a_turn_bit_resets_and_zeroes_both_sides() {
        let w = set_run_lean_weights(false, false, 0.5);
        assert_eq!(w.run_lean, Some((0.0, 0.0)));
        assert!(w.reset_lean);
    }

    /// 0x00A69BEE..0x00A69BF5: a positive lean is `runleanr`'s, `runleanl` 0, no reset.
    #[test]
    fn set_run_lean_weights_positive_lean_is_the_right_side() {
        let w = set_run_lean_weights(false, true, 0.5);
        assert_eq!(w.run_lean, Some((0.0, 0.5)));
        assert!(!w.reset_lean);
    }

    /// 0x00A69BFB..0x00A69C08: a negative lean's size is `runleanl`'s, `runleanr` 0, no reset.
    #[test]
    fn set_run_lean_weights_negative_lean_is_the_left_side() {
        let w = set_run_lean_weights(true, false, -0.5);
        assert_eq!(w.run_lean, Some((0.5, 0.0)));
        assert!(!w.reset_lean);
    }

    /// 0x00A69C04: a lean of 0 or NaN (equal or unordered) leaves both sides 0, with no reset.
    #[test]
    fn set_run_lean_weights_zero_or_nan_lean_is_neither_side() {
        for lean in [0.0, -0.0, f32::NAN] {
            let w = set_run_lean_weights(true, false, lean);
            assert_eq!(w.run_lean, Some((0.0, 0.0)));
            assert!(!w.reset_lean);
        }
    }

    /// 0x00A69BDC (`TEST [+0x40], 0xC`): either turn bit lets the lean through; the side is the lean's sign, not the bit's.
    #[test]
    fn set_run_lean_weights_side_follows_the_sign_not_the_bit() {
        assert_eq!(set_run_lean_weights(true, false, 0.5).run_lean, Some((0.0, 0.5)));
        assert_eq!(set_run_lean_weights(false, true, -0.5).run_lean, Some((0.5, 0.0)));
        assert_eq!(set_run_lean_weights(true, true, 0.25).run_lean, Some((0.0, 0.25)));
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

    /// The frame's whole milliseconds for the run lean tests, the same in seconds, and the run speed.
    const LEAN_MS: i32 = 20;
    const LEAN_DT: f32 = 0.02;
    const LEAN_RUN: f32 = 4.0;

    /// The heading turned by `angle` radians counter-clockwise (a left turn) from +y.
    fn heading_at(angle: f32) -> Vec2 {
        Vec2::new(-angle.sin(), angle.cos())
    }

    /// `ComputeRunLean` (0x00A6A9A0) for a forward run with `turn` flags, out of combat with both clips at the run speed
    /// unless said.
    fn run_lean(lean: &mut Lean, flags: &MoveFlags, combat: bool, clips: bool, speed: f32, heading: Vec2) -> f32 {
        compute_run_lean(lean, clips, combat, flags, (speed, LEAN_RUN), LEAN_MS, heading)
    }

    /// A lean controller that has seen +y and then a left turn of 0.01 radian: a lean under way.
    fn leaning() -> Lean {
        let mut lean = Lean::default();
        let f = flags(true, false, true, false);
        run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(0.0));
        assert!(run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(0.01)) < 0.0);
        lean
    }

    /// `EnterStop` 0x00A6AD50 calls `LeanController::Reset` (0x00A6AD65 -> 0x00A6E200): the lean, its rate and its heading are
    /// forgotten, so the first heading after it only records and leans nothing.
    #[test]
    fn enter_stop_0x00a6ad50_resets_the_lean_controller() {
        let mut lean = leaning();
        lean.reset();
        assert_eq!(lean, Lean::default());
        let f = flags(true, false, true, false);
        assert_eq!(run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(0.5)), 0.0);
    }

    /// 0x00A6A9B4: in combat 0, the controller untouched.
    #[test]
    fn compute_run_lean_in_combat_is_zero_and_leaves_the_controller() {
        let mut lean = leaning();
        let before = lean;
        let f = flags(true, false, true, false);
        assert_eq!(run_lean(&mut lean, &f, true, true, LEAN_RUN, heading_at(0.03)), 0.0);
        assert_eq!(lean, before);
    }

    /// 0x00A6A9CA, 0x00A6A9E3: without both lean clips 0, the controller untouched.
    #[test]
    fn compute_run_lean_without_the_lean_clips_is_zero_and_leaves_the_controller() {
        let mut lean = leaning();
        let before = lean;
        let f = flags(true, false, true, false);
        assert_eq!(run_lean(&mut lean, &f, false, false, LEAN_RUN, heading_at(0.03)), 0.0);
        assert_eq!(lean, before);
    }

    /// 0x00A6A9F6: below the run speed (and a NaN speed) 0, the controller untouched.
    #[test]
    fn compute_run_lean_below_the_run_speed_is_zero_and_leaves_the_controller() {
        let f = flags(true, false, true, false);
        for speed in [2.0, f32::NAN] {
            let mut lean = leaning();
            let before = lean;
            assert_eq!(run_lean(&mut lean, &f, false, true, speed, heading_at(0.03)), 0.0);
            assert_eq!(lean, before);
        }
    }

    /// 0x00A6AA04, 0x00A6AA0C: either strafe bit 0, the controller untouched.
    #[test]
    fn compute_run_lean_with_a_strafe_bit_is_zero_and_leaves_the_controller() {
        for (left, right) in [(true, false), (false, true)] {
            let mut f = flags(true, false, true, false);
            f.strafe_left = left;
            f.strafe_right = right;
            let mut lean = leaning();
            let before = lean;
            assert_eq!(run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(0.03)), 0.0);
            assert_eq!(lean, before);
        }
    }

    /// 0x00A6AA21: past the gates, the controller's Update: a left turn leans negative, a right one positive, the first
    /// step the frame's seconds.
    #[test]
    fn compute_run_lean_answers_the_update_signed_by_the_turn() {
        let f = flags(true, false, true, false);
        for (turn, sign) in [(0.01f32, -1.0f32), (-0.01, 1.0)] {
            let mut lean = Lean::default();
            run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(0.0));
            let got = run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(turn));
            assert!((got - sign * LEAN_DT).abs() < 1e-6, "{got}");
        }
    }

    /// 0x00A6AA2A..0x00A6AA4E: Update's 0 with a lean left is the decay's answer, toward 0.
    #[test]
    fn compute_run_lean_decays_a_lean_on_a_frame_with_no_turn() {
        let f = flags(true, false, true, false);
        let mut lean = Lean::default();
        let mut heading = 0.0;
        run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(heading));
        // Four left turns of 0.01 radian: steps 0.02, 0.03, 0.04 (the cap, 0.002 a ms), 0.04: lean -0.13, step 0.04.
        let mut last = 0.0;
        for _ in 0..4 {
            heading += 0.01;
            last = run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(heading));
        }
        assert!((last + 0.13).abs() < 1e-5, "{last}");
        // Held: the decay's step 0.04 x 1.5 toward 0.
        let decayed = run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(heading));
        assert!((decayed + 0.07).abs() < 1e-5, "{decayed}");
    }

    /// 0x00A6AA3F: Update's 0 with no lean is 0, no decay: a first heading only records it.
    #[test]
    fn compute_run_lean_first_heading_is_zero_and_recorded() {
        let f = flags(true, false, true, false);
        let mut lean = Lean::default();
        assert_eq!(run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(0.0)), 0.0);
        assert_eq!(run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(0.0)), 0.0);
        // Recorded, and no decay's step begun: a turn from it leans by the first step, the frame's seconds.
        let got = run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(0.01));
        assert!((got + LEAN_DT).abs() < 1e-6, "{got}");
    }

    /// 0x00A6A9EC, 0x00A6AA13..0x00A6AA20: the gate is of the speed given against the run speed, and the milliseconds and
    /// the heading go to the controller as given: a 50 ms frame's first step is 0.05.
    #[test]
    fn compute_run_lean_passes_its_speed_milliseconds_and_heading() {
        let f = flags(true, false, true, false);
        let mut lean = Lean::default();
        compute_run_lean(&mut lean, true, false, &f, (6.0, 6.0), 50, heading_at(0.0));
        // The same speed under a faster run: not asked.
        assert_eq!(
            compute_run_lean(&mut lean, true, false, &f, (6.0, 8.0), 50, heading_at(0.01)),
            0.0
        );
        let got = compute_run_lean(&mut lean, true, false, &f, (6.0, 6.0), 50, heading_at(0.01));
        assert!((got + 0.05).abs() < 1e-6, "{got}");
    }

    /// A frame the gates fail keeps the old heading: the next asked frame's turn is from it.
    #[test]
    fn compute_run_lean_unasked_frames_keep_the_old_heading() {
        let f = flags(true, false, true, false);
        let mut lean = Lean::default();
        run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(0.0));
        // Turned while walking: not asked.
        assert_eq!(run_lean(&mut lean, &f, false, true, 2.0, heading_at(0.01)), 0.0);
        // Back at the run, the heading held since: a turn from +y.
        assert!(run_lean(&mut lean, &f, false, true, LEAN_RUN, heading_at(0.01)) < 0.0);
    }

    /// `ComputeMotionClass` (0x00A6A7E0) as the exe runs it: the move flags, then `ComputeRunBlend` of the anim speed
    /// (walk 1.5, run 4.0) with the same flags and the combat byte.
    fn compute_motion_class(f: &MoveFlags, combat: bool, speed: f32) -> MotionClass {
        motion_class(f.forward, f.backward, run_blend(speed, 1.5, 4.0, combat, f.backward))
    }

    /// 0x00A6A7E5..0x00A6A7F2: the backward bit is class 3, whatever the forward bit, the speed or combat.
    #[test]
    fn motion_class_backward_is_backward_whatever_else() {
        for forward in [false, true] {
            for combat in [false, true] {
                for speed in [0.0, 3.0, 8.0] {
                    assert_eq!(
                        compute_motion_class(&flags(forward, true, false, false), combat, speed),
                        MotionClass::Backward
                    );
                }
            }
        }
        assert_eq!(motion_class(true, true, 1.0), MotionClass::Backward);
    }

    /// 0x00A6A815: forward with a blend strictly above 0.5 is class 1.
    #[test]
    fn motion_class_forward_above_half_a_blend_runs() {
        assert_eq!(motion_class(true, false, 0.51), MotionClass::Run);
        assert_eq!(motion_class(true, false, 1.5), MotionClass::Run);
    }

    /// 0x00A6A810: a blend of 0.5 or under is class 2.
    #[test]
    fn motion_class_forward_at_or_below_half_a_blend_walks() {
        assert_eq!(motion_class(true, false, 0.5), MotionClass::Walk);
        assert_eq!(motion_class(true, false, 0.25), MotionClass::Walk);
        assert_eq!(motion_class(true, false, 0.0), MotionClass::Walk);
    }

    /// 0x00A6A810: an unordered compare (a NaN blend) is class 2.
    #[test]
    fn motion_class_of_a_nan_blend_walks() {
        assert_eq!(motion_class(true, false, f32::NAN), MotionClass::Walk);
    }

    /// 0x00A69B65: in combat the blend is 1, so forward is class 1 at any speed, even 0.
    #[test]
    fn motion_class_forward_in_combat_runs_at_any_speed() {
        for speed in [0.0, 1.0, 3.0] {
            assert_eq!(
                compute_motion_class(&flags(true, false, false, false), true, speed),
                MotionClass::Run
            );
        }
    }

    /// Out of combat the blend is speed / run only past the walk speed: Run past both the walk speed and half the run speed.
    #[test]
    fn motion_class_forward_out_of_combat_runs_past_half_the_run_speed() {
        let forward = flags(true, false, false, false);
        assert_eq!(compute_motion_class(&forward, false, 1.0), MotionClass::Walk);
        assert_eq!(compute_motion_class(&forward, false, 1.5), MotionClass::Walk);
        // Past the walk speed, the blend 0.5 at half the run speed: still a walk.
        assert_eq!(compute_motion_class(&forward, false, 2.0), MotionClass::Walk);
        assert_eq!(compute_motion_class(&forward, false, 2.5), MotionClass::Run);
        // A walk speed past half the run speed: a walk until past the walk speed, then a run at once.
        let past_walk = |speed| motion_class(true, false, run_blend(speed, 3.0, 4.0, false, false));
        assert_eq!(past_walk(3.0), MotionClass::Walk);
        assert_eq!(past_walk(3.1), MotionClass::Run);
    }

    /// 0x00A6A825: neither forward nor backward (a strafe or turn bit alone) is class 0.
    #[test]
    fn motion_class_without_forward_or_backward_is_none() {
        let mut strafe = flags(false, false, true, true);
        strafe.strafe_left = true;
        strafe.strafe_right = true;
        for combat in [false, true] {
            assert_eq!(compute_motion_class(&strafe, combat, 3.0), MotionClass::None);
            assert_eq!(compute_motion_class(&MoveFlags::NONE, combat, 3.0), MotionClass::None);
        }
    }

    /// A lean controller holding `value` with the step `rate`, no heading yet.
    fn lean_of(value: f32, rate: f32) -> Lean {
        Lean {
            heading: None,
            value,
            rate,
        }
    }

    /// 0x00A6DDCA: a lean of 0 (either sign) is answered as it is, the step untouched.
    #[test]
    fn decay_of_no_lean_answers_it_and_keeps_the_step() {
        for zero in [0.0f32, -0.0] {
            let mut lean = lean_of(zero, 0.3);
            assert_eq!(lean.decay(20).to_bits(), zero.to_bits());
            assert_eq!(lean, lean_of(zero, 0.3));
        }
    }

    /// 0x00A6DDD3..0x00A6DDF2: a step of 0 becomes the whole milliseconds over 1000 as a double, stored as a float.
    #[test]
    fn decay_first_step_is_the_milliseconds_over_1000() {
        let mut lean = lean_of(0.5, 0.0);
        assert_eq!(lean.decay(20), 0.5 - 0.02);
        assert_eq!(lean.rate.to_bits(), 0.02f32.to_bits());
        // Not the step length's 20 x 0.001f, an ulp above.
        assert_ne!(lean.rate, crate::ai::movement::ms_seconds(20));
    }

    /// 0x00A6DE0B..0x00A6DE23: a step grows by half where that is not over the cap, the cap itself included.
    #[test]
    fn decay_step_grows_by_half_up_to_the_cap() {
        let mut lean = lean_of(0.5, 0.04);
        lean.decay(20);
        assert_eq!(lean.rate, 0.04 * GROWTH);
        // At the cap exactly (30 ms: 1.5): kept.
        let mut at = lean_of(0.9, 1.0);
        at.decay(30);
        assert_eq!(at.rate, 1.5);
        // A frame of no time: the cap is 0, and so is the step.
        let mut still = lean_of(0.9, 0.5);
        assert_eq!(still.decay(0), 0.9);
        assert_eq!(still.rate, 0.0);
    }

    /// While a lean decays, a grown step over the cap shall become the cap: the milliseconds times the double at
    /// 0x00AF70B0, which holds the float 0.05 widened, rounded to a float at the store. At 9 ms that is 0.45000002, an
    /// ulp above the float 0.45 the decimal 0.05 would give. [Decay 0x00A6DDC0: 0x00A6DE05..0x00A6DE23]
    #[test]
    fn decay_step_over_the_cap_is_the_double_cap() {
        let mut capped = lean_of(-0.9, 0.8);
        capped.decay(20);
        assert_eq!(capped.rate, (20.0 * RATE_CAP_REVERSE) as f32);
        assert_eq!(capped.rate, 1.0);
        let mut nine = lean_of(0.9, 1.0);
        nine.decay(9);
        assert_eq!(nine.rate, (9.0 * f64::from(0.05_f32)) as f32);
        assert_eq!(nine.rate.to_bits(), 0.45f32.to_bits() + 1, "an ulp above 0.45");
    }

    /// 0x00A6DE58..0x00A6DE6B: a positive lean drops by the step and stops at 0.
    #[test]
    fn decay_of_a_positive_lean_drops_and_stops_at_zero() {
        let mut lean = lean_of(0.5, 0.04);
        assert_eq!(lean.decay(20), 0.5 - 0.04 * GROWTH);
        let mut small = lean_of(0.03, 0.04);
        assert_eq!(small.decay(20).to_bits(), 0.0f32.to_bits());
        // The step the lean's own size: 0.
        let mut exact = lean_of(0.75, 0.5);
        assert_eq!(exact.decay(20).to_bits(), 0.0f32.to_bits());
    }

    /// 0x00A6DE32..0x00A6DE6B: a negative lean rises by the step and stops at 0.
    #[test]
    fn decay_of_a_negative_lean_rises_and_stops_at_zero() {
        let mut lean = lean_of(-0.5, 0.04);
        assert_eq!(lean.decay(20), -0.5 + 0.04 * GROWTH);
        let mut small = lean_of(-0.03, 0.04);
        assert_eq!(small.decay(20).to_bits(), 0.0f32.to_bits());
        // The step the lean's own size: 0, the sum's positive zero.
        let mut exact = lean_of(-0.75, 0.5);
        assert_eq!(exact.decay(20).to_bits(), 0.0f32.to_bits());
    }

    /// 0x00A6DE48, 0x00A6DE6E: the answer is the lean stored; frame on frame it reaches 0, the step held under the cap.
    #[test]
    fn decay_answers_the_lean_and_reaches_zero() {
        let mut lean = lean_of(1.0, 0.0);
        let mut frames = 0;
        while lean.value != 0.0 {
            let answered = lean.decay(20);
            assert_eq!(answered, lean.value);
            assert!(lean.rate <= 1.0);
            frames += 1;
            assert!(frames < 20, "{}", lean.value);
        }
    }

    /// 0x00A6AA44: a frame with no turn after a turn decays from the step the turn left, not from the frame's seconds.
    #[test]
    fn decay_through_the_update_goes_on_from_the_turns_step() {
        let mut lean = Lean::default();
        let mut a = 0.0f32;
        lean.update(20, heading_at(a));
        for _ in 0..3 {
            a += 0.01;
            lean.update(20, heading_at(a));
        }
        let rate = lean.rate;
        assert!(rate > 0.02);
        let mut expected = lean;
        let decayed = expected.decay(20);
        assert_eq!(lean.update(20, heading_at(a)), decayed);
        assert_eq!(lean.rate, rate * GROWTH);
    }

    /// A lean controller holding `value` with the step `rate`, its last heading +y.
    fn lean_from(value: f32, rate: f32) -> Lean {
        Lean {
            heading: Some(heading_at(0.0)),
            value,
            rate,
        }
    }

    /// 0x00A6DEEE..0x00A6DF23: with no heading yet, the heading is stored and 0 answered; the lean and step untouched.
    #[test]
    fn update_with_no_heading_records_it_and_answers_zero() {
        let mut lean = Lean::default();
        assert_eq!(lean.update(20, heading_at(0.3)), 0.0);
        assert_eq!(lean.heading, Some(heading_at(0.3)));
        assert_eq!((lean.value, lean.rate), (0.0, 0.0));
        let mut stepped = lean_of(0.0, 0.3);
        assert_eq!(stepped.update(20, heading_at(0.3)), 0.0);
        assert_eq!(stepped.rate, 0.3);
    }

    /// 0x00A6DFCC..0x00A6DFF5 with the caller's decay (0x00A6AA2A..0x00A6AA45): a turn under a thousandth of a radian
    /// stores the heading and decays the lean; with no lean it answers 0, the step kept.
    #[test]
    fn update_below_a_thousandth_of_a_radian_decays() {
        let mut lean = lean_from(0.5, 0.04);
        let mut expected = lean_from(0.5, 0.04);
        let decayed = expected.decay(20);
        assert_eq!(lean.update(20, heading_at(0.0009)), decayed);
        assert_eq!((lean.value, lean.rate), (expected.value, expected.rate));
        assert_eq!(lean.heading, Some(heading_at(0.0009)));
        let mut still = lean_from(0.0, 0.3);
        assert_eq!(still.update(20, heading_at(0.0009)), 0.0);
        assert_eq!(still.rate, 0.3);
    }

    /// 0x00A6DFE7: a turn just over a thousandth of a radian is a turn, not a decay: a lean of 0 leaves it by the first step.
    #[test]
    fn update_from_a_thousandth_of_a_radian_is_a_turn() {
        let mut lean = lean_from(0.0, 0.0);
        assert_eq!(lean.update(20, heading_at(0.0011)), -frame_seconds(20));
        assert_eq!(lean.rate, frame_seconds(20));
    }

    /// 0x00A6E016..0x00A6E02C: a frame of 0 ms has no floor under its seconds: the target is a full lean, the first step 0
    /// (the lean stays), a grown step kept over the reversal's cap of 0.
    #[test]
    fn update_of_a_zero_ms_frame_targets_a_full_lean() {
        let mut first = lean_from(0.5, 0.0);
        assert_eq!(first.update(0, heading_at(0.5)), 0.5);
        assert_eq!(first.rate, 0.0);
        // The target -1, a reversal from 0.5: the step 0.4 x 1.5.
        let mut grown = lean_from(0.5, 0.4);
        assert_eq!(grown.update(0, heading_at(0.5)), 0.5 - (f64::from(0.4f32) * 1.5) as f32);
        // The target -1 is the lean: the step zeroed.
        let mut full = lean_from(-1.0, 0.4);
        assert_eq!(full.update(0, heading_at(0.5)), -1.0);
        assert_eq!(full.rate, 0.0);
    }

    /// 0x00A6E0B2..0x00A6E0BF: the cross's z is taken from products not rounded to floats. Here they differ by 2^-46
    /// (a float's products are equal): above 0, so a left turn.
    #[test]
    fn update_cross_is_taken_from_unrounded_products() {
        let e = f32::EPSILON;
        let mut lean = Lean {
            heading: Some(Vec2::new(-(1.0 + e), 1.0)),
            value: 0.0,
            rate: 0.0,
        };
        assert_eq!(
            lean.update(20, Vec2::new(1.0 + 2.0 * e, -(1.0 + e))),
            -frame_seconds(20)
        );
    }

    /// 0x00A6E01C..0x00A6E08F: the target is the angle over FULL_TURN times the frame's seconds, clamped to 1.
    #[test]
    fn update_target_is_the_angle_over_full_turn_seconds_clamped() {
        // A 1 s frame's first step is 1: the lean reaches the target, 0.5 / FULL_TURN.
        let mut lean = lean_from(0.0, 0.0);
        let got = lean.update(1000, heading_at(-0.5));
        assert!((got - 0.5 / FULL_TURN).abs() < 1e-5, "{got}");
        // 1 rad in half a second: past a full lean, clamped to 1 (the step 1, the cap 500 x 0.002).
        let mut fast = lean_from(0.0, 1.0);
        assert_eq!(fast.update(500, heading_at(1.0)), -1.0);
    }

    /// 0x00A6E0B2..0x00A6E0E6: a left turn (old x new above 0) leans negative, a right one positive.
    #[test]
    fn update_left_turn_leans_negative_and_right_turn_positive() {
        let mut left = lean_from(0.0, 0.0);
        assert_eq!(left.update(20, heading_at(0.01)), -frame_seconds(20));
        let mut right = lean_from(0.0, 0.0);
        assert_eq!(right.update(20, heading_at(-0.01)), frame_seconds(20));
    }

    /// 0x00A6E0E8: after a turn the new heading is stored, the next turn measured from it.
    #[test]
    fn update_stores_the_new_heading_after_a_turn() {
        let mut lean = lean_from(0.0, 0.0);
        lean.update(20, heading_at(0.01));
        assert_eq!(lean.heading, Some(heading_at(0.01)));
        lean.update(20, heading_at(0.0105));
        // 0.0005 rad from the stored heading: no turn, so a decay of the lean toward 0.
        assert!(lean.value > -frame_seconds(20), "{}", lean.value);
    }

    /// 0x00A6E0EF..0x00A6E0FB, 0x00A6E1D9: a target equal to the lean zeroes the step and answers the lean.
    #[test]
    fn update_target_equal_to_the_lean_zeroes_the_step() {
        let mut lean = lean_from(-1.0, 0.3);
        assert_eq!(lean.update(20, heading_at(1.0)), -1.0);
        assert_eq!(lean.rate, 0.0);
    }

    /// 0x00A6E101..0x00A6E114: a step of 0 becomes the frame's seconds.
    #[test]
    fn update_first_step_is_the_frames_seconds() {
        let mut lean = lean_from(0.0, 0.0);
        lean.update(20, heading_at(0.01));
        assert_eq!(lean.rate.to_bits(), 0.02f32.to_bits());
        assert_eq!(lean.value, -0.02);
    }

    /// 0x00A6E11A..0x00A6E13E, 0x00A6E144..0x00A6E180: on a reversal the step is the larger of 1.5 x step and 0.05 x ms.
    #[test]
    fn update_reversal_step_is_at_least_the_reverse_cap() {
        // Grown 0.6 under the cap 1.0: the cap.
        let mut under = lean_from(0.5, 0.4);
        under.update(20, heading_at(0.01));
        assert_eq!(under.rate, (20.0 * RATE_CAP_REVERSE) as f32);
        // Grown 1.2 over the cap 0.5: the grown step; a negative lean turning right too.
        let mut over = lean_from(-0.5, 0.8);
        over.update(10, heading_at(-0.01));
        assert_eq!(over.rate, (f64::from(0.8f32) * 1.5) as f32);
    }

    /// 0x00A6E162..0x00A6E180: no reversal (or a lean of 0) takes the smaller of 1.5 x step and 0.002 x ms.
    #[test]
    fn update_same_side_step_is_at_most_the_cap() {
        let mut grown = lean_from(-0.1, 0.02);
        grown.update(20, heading_at(0.01));
        assert_eq!(grown.rate, (f64::from(0.02f32) * 1.5) as f32);
        let mut capped = lean_from(-0.1, 0.04);
        capped.update(20, heading_at(0.01));
        assert_eq!(capped.rate, (20.0 * RATE_CAP) as f32);
        // A lean of 0 is no reversal: the cap 0.04, not 0.05 x 20.
        let mut zero = lean_from(0.0, 0.4);
        zero.update(20, heading_at(0.01));
        assert_eq!(zero.rate, (20.0 * RATE_CAP) as f32);
    }

    /// 0x00A6E183..0x00A6E1CB: the lean moves toward the target by the step, set to the target itself where the step
    /// reaches or passes it, either way; the answer is the lean stored.
    #[test]
    fn update_moves_toward_the_target_and_stops_on_it() {
        // Up by the step 0.15 toward a target of 1.
        let mut up = lean_from(0.3, 0.1);
        assert_eq!(
            up.update(1000, heading_at(-2.0)),
            0.3 + (f64::from(0.1f32) * 1.5) as f32
        );
        // Passing the target 1: set to it.
        let mut past = lean_from(0.9, 0.1);
        assert_eq!(past.update(1000, heading_at(-2.0)), 1.0);
        let mut left = lean_from(-0.9, 0.1);
        assert_eq!(left.update(1000, heading_at(2.0)), -1.0);
        // Down by the step toward a small target.
        let mut down = lean_from(0.9, 0.1);
        assert_eq!(
            down.update(1000, heading_at(-0.002)),
            0.9 - (f64::from(0.1f32) * 1.5) as f32
        );
        // Down past it: the target, small and positive.
        let mut onto = lean_from(0.1, 0.1);
        let got = onto.update(1000, heading_at(-0.002));
        assert!(got > 0.0 && got < 0.0013, "{got}");
        assert_eq!(got, onto.value);
    }

    /// 0x00A6E21E, 0x00A6E221: reset zeroes the lean and the step.
    #[test]
    fn reset_zeroes_the_lean_and_the_step() {
        let mut lean = lean_from(-0.4, 0.03);
        lean.reset();
        assert_eq!((lean.value, lean.rate), (0.0, 0.0));
    }

    /// 0x00A6E209..0x00A6E224 with Update 0x00A6DEEE..0x00A6DF23: reset clears the heading, so the next update takes
    /// its heading as the first: stored, 0 answered, no turn measured from the old one.
    #[test]
    fn reset_clears_the_heading_so_the_next_update_starts_over() {
        let mut lean = lean_from(-0.4, 0.03);
        lean.reset();
        assert_eq!(lean.heading, None);
        assert_eq!(lean.update(20, heading_at(1.0)), 0.0);
        assert_eq!(
            lean,
            Lean {
                heading: Some(heading_at(1.0)),
                value: 0.0,
                rate: 0.0
            }
        );
        // The next turn is from the heading stored after the reset: the first step, the frame's seconds.
        assert_eq!(lean.update(20, heading_at(1.01)), -frame_seconds(20));
    }

    /// A heading turned by `degrees` from +y, anticlockwise (to the left) positive.
    fn heading(degrees: f32) -> Vec2 {
        let a = degrees.to_radians();
        Vec2::new(-a.sin(), a.cos())
    }

    #[test]
    fn a_left_turn_leans_left_and_a_straight_run_decays() {
        let mut lean = Lean::default();
        let (ms, dt) = (17, 0.017);
        lean.update(ms, heading(0.0));
        // 90 degrees a second to the left: the target is a full lean, negative.
        let mut a = 0.0;
        for _ in 0..120 {
            a += 90.0 * dt;
            lean.update(ms, heading(a));
        }
        assert!(lean.value < -0.9, "{}", lean.value);
        let (runf, left, right) = Lean::weights(lean.value);
        assert!(left > 0.9 && right == 0.0 && runf < 0.1);
        // Straight again: back to 0.
        for _ in 0..120 {
            lean.update(ms, heading(a));
        }
        assert_eq!(lean.value, 0.0);
    }

    #[test]
    fn the_full_turn_is_the_exes_double_not_pi_over_two() {
        assert_eq!(f64::from_bits(0x3FF9_21FA_2000_0000) as f32, FULL_TURN);
        assert_ne!(FULL_TURN, std::f32::consts::FRAC_PI_2);
        // A turn of FULL_TURN rad/s is the lean's target 1 (the rate limit then moves the lean toward it).
        let (ms, dt) = (100, 0.1);
        let mut lean = Lean::default();
        lean.update(ms, Vec2::new(0.0, 1.0));
        let (s, c) = (FULL_TURN * dt).sin_cos();
        lean.update(ms, Vec2::new(-s, c));
        assert!(lean.value < 0.0 && lean.value >= -1.0);
    }

    #[test]
    fn a_right_turn_leans_right_by_half_at_45_degrees_a_second() {
        let mut lean = Lean::default();
        let (ms, dt) = (17, 0.017);
        lean.update(ms, heading(0.0));
        let mut a = 0.0;
        for _ in 0..240 {
            a -= 45.0 * dt;
            lean.update(ms, heading(a));
        }
        assert!((lean.value - 0.5).abs() < 0.02, "{}", lean.value);
    }
}
