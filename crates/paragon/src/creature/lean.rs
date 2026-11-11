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

use bevy::math::Vec2;

/// A full lean at a turn of about 90 degrees a second: the double at 0x00B59BF0 (bytes 0x3FF921FA20000000), which is
/// pi / 2 cut to a float's 24 bits, 1.5707952, not `FRAC_PI_2` (1.5707964; `LeanController::Update` 0x00A6DEE0 divides the
/// angle by this times the frame's seconds).
const FULL_TURN: f32 = f64::from_bits(0x3FF9_21FA_2000_0000) as f32;
/// The rate's caps, per millisecond: toward the turn (0x00B0FC00) and on a reversal or a decay (0x00AF70B0).
const RATE_CAP: f32 = 0.002;
const RATE_CAP_REVERSE: f32 = 0.05;
/// The rate's growth a frame (0x00B03BE8).
const GROWTH: f32 = 1.5;

/// The lean of one creature: its last heading, the lean and the rate it moves at.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lean {
    heading: Option<Vec2>,
    value: f32,
    rate: f32,
}

impl Lean {
    /// The controller's update (0x00A6DEE0) with the frame's time in seconds and the creature's heading (a unit vector
    /// in the ground's plane); with no turn this frame, its decay (0x00A6DDC0). Returns the lean.
    pub fn update(&mut self, dt: f32, heading: Vec2) -> f32 {
        let Some(prev) = self.heading.replace(heading) else {
            return self.value;
        };
        let angle = prev.dot(heading).clamp(-1.0, 1.0).acos();
        // No turn this frame (the angle in thousandths floors to 0, 0x00A6DFCC): the decay.
        if (angle * 1000.0).floor() == 0.0 {
            return self.decay(dt);
        }
        let mut target = (angle / (FULL_TURN * dt.max(1e-6))).clamp(0.0, 1.0);
        // The z of prev x cur: positive is a turn to the left, a negative lean.
        if prev.perp_dot(heading) > 0.0 {
            target = -target;
        }
        if target == self.value {
            self.rate = 0.0;
            return self.value;
        }
        let ms = dt * 1000.0;
        self.rate = if self.rate == 0.0 {
            dt
        } else if self.value * target < 0.0 {
            (self.rate * GROWTH).max(ms * RATE_CAP_REVERSE)
        } else {
            (self.rate * GROWTH).min(ms * RATE_CAP)
        };
        self.value += (target - self.value).clamp(-self.rate, self.rate);
        self.value
    }

    /// The decay toward 0 (0x00A6DDC0).
    fn decay(&mut self, dt: f32) -> f32 {
        if self.value == 0.0 {
            return 0.0;
        }
        let ms = dt * 1000.0;
        self.rate = if self.rate == 0.0 {
            dt
        } else {
            (self.rate * GROWTH).min(ms * RATE_CAP_REVERSE)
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

    /// A heading turned by `degrees` from +y, anticlockwise (to the left) positive.
    fn heading(degrees: f32) -> Vec2 {
        let a = degrees.to_radians();
        Vec2::new(-a.sin(), a.cos())
    }

    #[test]
    fn a_left_turn_leans_left_and_a_straight_run_decays() {
        let mut lean = Lean::default();
        let dt = 1.0 / 60.0;
        lean.update(dt, heading(0.0));
        // 90 degrees a second to the left: the target is a full lean, negative.
        let mut a = 0.0;
        for _ in 0..120 {
            a += 90.0 * dt;
            lean.update(dt, heading(a));
        }
        assert!(lean.value < -0.9, "{}", lean.value);
        let (runf, left, right) = Lean::weights(lean.value);
        assert!(left > 0.9 && right == 0.0 && runf < 0.1);
        // Straight again: back to 0.
        for _ in 0..120 {
            lean.update(dt, heading(a));
        }
        assert_eq!(lean.value, 0.0);
    }

    #[test]
    fn the_full_turn_is_the_exes_double_not_pi_over_two() {
        assert_eq!(f64::from_bits(0x3FF9_21FA_2000_0000) as f32, FULL_TURN);
        assert_ne!(FULL_TURN, std::f32::consts::FRAC_PI_2);
        // A turn of FULL_TURN rad/s is the lean's target 1 (the rate limit then moves the lean toward it).
        let dt = 0.1;
        let mut lean = Lean::default();
        lean.update(dt, Vec2::Y);
        let (s, c) = (FULL_TURN * dt).sin_cos();
        lean.update(dt, Vec2::new(-s, c));
        assert!(lean.value < 0.0 && lean.value >= -1.0);
    }

    #[test]
    fn a_right_turn_leans_right_by_half_at_45_degrees_a_second() {
        let mut lean = Lean::default();
        let dt = 1.0 / 60.0;
        lean.update(dt, heading(0.0));
        let mut a = 0.0;
        for _ in 0..240 {
            a -= 45.0 * dt;
            lean.update(dt, heading(a));
        }
        assert!((lean.value - 0.5).abs() < 0.02, "{}", lean.value);
    }
}
