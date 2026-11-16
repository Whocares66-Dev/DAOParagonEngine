//! The eases the exe's `Math` namespace computes in closed form.

/// Pi as a float, held as a double (0x00AF14C8), which `Math::SineEase` multiplies the way along by (0x005CBC94).
pub const SINE_EASE_PI: f64 = std::f32::consts::PI as f64;

/// Half of [`SINE_EASE_PI`], the double at 0x00AFFE90 `Math::SineEase` takes off the product (0x005CBC9A), so the sine
/// runs from -1 at the start to 1 at the end.
pub const SINE_EASE_HALF_PI: f64 = std::f32::consts::FRAC_PI_2 as f64;

/// `Math::SineEase` (0x005CBC90): the value `t` of the way from `from` to `to` along a sine, from + (to - from) *
/// (sin(pi t - pi / 2) + 1) / 2, slow at both ends. The x87 code rounds to a float where it stores one: the angle
/// (0x005CBCA0), the sine `_CIsin` (0x008E8990) gives of it (0x005CBCAD), the share (sine + 1) * 0.5 (0x005CBCC5), and the
/// value, whose difference, product and sum are held in the register (0x005CBCCD to 0x005CBCD9).
pub fn sine_ease(from: f32, to: f32, t: f32) -> f32 {
    let angle = (f64::from(t) * SINE_EASE_PI - SINE_EASE_HALF_PI) as f32;
    let sine = f64::from(angle).sin() as f32;
    let share = ((f64::from(sine) + 1.0) * 0.5) as f32;
    ((f64::from(to) - f64::from(from)) * f64::from(share) + f64::from(from)) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::rooms::{FADE_SECONDS, SineFade};

    /// 0x005CBC90: at t 0 the sine is -1, the share 0, and the value is `from` to the bit.
    #[test]
    fn sine_ease_starts_at_from_exactly() {
        assert_eq!(sine_ease(1.0, 0.0, 0.0), 1.0);
        assert_eq!(sine_ease(0.0, 1.0, 0.0), 0.0);
        assert_eq!(sine_ease(-3.5, 12.25, 0.0), -3.5);
    }

    /// At t 1 the sine is 1, the share 1, and the value is `to`.
    #[test]
    fn sine_ease_ends_at_to() {
        assert!(sine_ease(1.0, 0.0, 1.0).abs() < 1e-6);
        assert!((sine_ease(0.0, 1.0, 1.0) - 1.0).abs() < 1e-6);
        assert!((sine_ease(-3.5, 12.25, 1.0) - 12.25).abs() < 1e-5);
    }

    /// At a half the angle is 0, the share 0.5: the midpoint.
    #[test]
    fn sine_ease_is_the_midpoint_at_a_half() {
        assert!((sine_ease(0.0, 1.0, 0.5) - 0.5).abs() < 1e-6);
        assert!((sine_ease(2.0, 6.0, 0.5) - 4.0).abs() < 1e-6);
        assert!((sine_ease(1.0, 0.0, 0.5) - 0.5).abs() < 1e-6);
    }

    /// Between the ends the way is (1 - cos(pi t)) / 2: under a straight line before the half, over it after.
    #[test]
    fn sine_ease_follows_the_sine_curve() {
        let quarter = (1.0 - std::f32::consts::FRAC_1_SQRT_2) / 2.0;
        assert!((sine_ease(0.0, 1.0, 0.25) - quarter).abs() < 1e-6);
        assert!((sine_ease(0.0, 1.0, 0.75) - (1.0 - quarter)).abs() < 1e-6);
        assert!(sine_ease(0.0, 1.0, 0.25) < 0.25);
        assert!(sine_ease(0.0, 1.0, 0.75) > 0.75);
        for i in 0..=20 {
            let t = i as f32 / 20.0;
            let way = (1.0 - (std::f32::consts::PI * t).cos()) / 2.0;
            assert!((sine_ease(10.0, 20.0, t) - (10.0 + 10.0 * way)).abs() < 1e-5, "{t}");
        }
    }

    /// The value moves one way, up or down, and the curve is the same run backwards.
    #[test]
    fn sine_ease_moves_one_way_and_is_symmetric() {
        let mut up = sine_ease(0.0, 1.0, 0.0);
        let mut down = sine_ease(1.0, 0.0, 0.0);
        for i in 1..=100 {
            let t = i as f32 / 100.0;
            let u = sine_ease(0.0, 1.0, t);
            let d = sine_ease(1.0, 0.0, t);
            assert!(u >= up, "{t}");
            assert!(d <= down, "{t}");
            assert!((u - sine_ease(1.0, 0.0, 1.0 - t)).abs() < 1e-6, "{t}");
            up = u;
            down = d;
        }
    }

    /// 0x005CBCD3-0x005CBCD7: with from and to the same the difference is 0 and the value stays put at every t.
    #[test]
    fn sine_ease_with_from_equal_to_stays() {
        for i in 0..=10 {
            let t = i as f32 / 10.0;
            assert_eq!(sine_ease(0.7, 0.7, t), 0.7);
            assert_eq!(sine_ease(-2.0, -2.0, t), -2.0);
        }
    }

    /// The ease does not clamp t (no compare before the sine); `SineFade::Advance` (0x005CC4D0) clamps the elapsed time to
    /// the length, so a step past the end lands the fade on `to` and no further.
    #[test]
    fn sine_ease_leaves_the_clamp_to_the_fade() {
        // Unclamped: past the end the sine turns back below `to`.
        assert!(sine_ease(0.0, 1.0, 1.5) < 0.9);
        let mut fade = SineFade::settled(0.0);
        fade.from = 0.0;
        fade.to = 1.0;
        fade.elapsed = 0.0;
        fade.advance(FADE_SECONDS * 3.0);
        assert_eq!(fade.elapsed, FADE_SECONDS);
        assert!((fade.level - 1.0).abs() < 1e-6, "{}", fade.level);
    }
}
