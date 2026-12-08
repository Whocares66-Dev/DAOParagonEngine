use crate::math::Vec2;

/// `MovementAnimController::ComputeRunLean` (0x00A6A9A0): the lean of the run's turn, asked of the lean controller
/// ([`Lean::update`], `LeanController::Update` 0x00A6DEE0, which decays it, `Decay` 0x00A6DDC0, where it answers 0 with
/// a lean left: 0x00A6AA2A..0x00A6AA45) only out of combat (+0x6C), with both run lean clips in the current tree
/// (`HasAnimationById` of rows 0x42 and 0x41; `lean_clips`), at the run speed (`IsRunSpeed` 0x00A69C70 of the speed the
/// animation is given, `speeds` holding it and the run speed) and with neither strafe bit (0x10, 0x20). Else 0, the
/// controller left as it was: its heading and lean are not touched. The exe's null check on the controller (+0x14,
/// 0x00A6A9AA) is not ported: the caller's controller always holds a [`Lean`] (`MovementController`,
/// movement_controller.rs).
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

/// A full lean at a turn of about 90 degrees a second: the double at 0x00B59BF0 (bytes 0x3FF921FA20000000), which is pi
/// / 2 cut to a float's 24 bits, 1.5707952, not `FRAC_PI_2` (1.5707964; `LeanController::Update` 0x00A6DEE0 divides the
/// angle by this times the frame's seconds).
const FULL_TURN: f32 = f64::from_bits(0x3FF9_21FA_2000_0000) as f32;
/// The rate's caps, per millisecond: toward the turn (the double at 0x00B0FC00, `Update` 0x00A6E162) and on a reversal
/// or a decay (the double at 0x00AF70B0, which `Update` 0x00A6E144 and `Decay` 0x00A6DE05 multiply the milliseconds by
/// as doubles). Each double holds a float widened, not the decimal: 0x3F60624DE0000000 is 0.002f
/// (0.0020000000949949026) and 0x3FA99999A0000000 is 0.05f (0.05000000074505806).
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
    /// `LeanController::Update` (0x00A6DEE0) with the frame's whole milliseconds and the creature's heading (a unit
    /// vector in the ground's plane), with its caller's decay folded in (`ComputeRunLean` 0x00A6AA2A..0x00A6AA45: an
    /// answer of 0 with a lean left decays it, [`Self::decay`]). Returns the lean.
    /// - No heading yet (the stored one all 0, 0x00A6DEEE..0x00A6DF0B): the heading kept, the lean (0: only a reset or
    ///   a new controller has none) answered.
    /// - The angle from the old heading (`acos` of their dot, taken wide and clamped to [-1, 1],
    ///   0x00A6DF2B..0x00A6DFA3, kept as a float) in thousandths flooring to 0 (0x00A6DFCC..0x00A6DFE7): the heading
    ///   kept, the decay.
    /// - Else the target is the angle over [`FULL_TURN`] times the frame's seconds (the product not rounded,
    ///   0x00A6E02A; 0 ms divides to infinity), clamped to [0, 1], negated where the z of old x new is above 0 (a left
    ///   turn, 0x00A6E0CF); the heading kept. A target equal to the lean zeroes the step (+0x24, 0x00A6E1D9) and
    ///   answers it. Else the step is the frame's seconds where it was 0, else half as much again (as a double), on a
    ///   reversal (the lean and target of opposite signs, 0x00A6E11A..0x00A6E13E) no less than [`RATE_CAP_REVERSE`] a
    ///   millisecond, else no more than [`RATE_CAP`] (0x00A6E144..0x00A6E180); the lean moves toward the target by it,
    ///   stored as the target where it would reach or pass it (0x00A6E183..0x00A6E1CB).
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

    /// `LeanController::Decay` (0x00A6DDC0), the frame's whole milliseconds `ms`: a lean of 0 is answered as it is, the
    /// step (+0x24) kept (0x00A6DDCA). Else the step is the frame's seconds where it was 0 (0x00A6DDEC), else half as
    /// much again, capped at [`RATE_CAP_REVERSE`] a millisecond (0x00A6DE05..0x00A6DE23: both products are doubles',
    /// compared before the store rounds the one kept to a float, the grown step kept where it is not over the cap); and
    /// the lean (+0x20) moves toward 0 by the step, stopping at 0 (0x00A6DE26..0x00A6DE6B). Answers the lean. The exe's
    /// +2^32 on a millisecond count below 0 (0x00A6DDE6, 0x00A6DDFF) is not ported: the count is `ftol` of the frame's
    /// time, never below 0 (`CCCreature::UpdateMovement` 0x006BB8B0, [`crate::ai::movement::controller_ms`]).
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
mod tests;
