//! The eases the exe's `Math` namespace computes in closed form.

use super::Vec3;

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
    let share = sine_share(t);
    ((f64::from(to) - f64::from(from)) * f64::from(share) + f64::from(from)) as f32
}

/// The share of the way both sine eases take at `t`, (sin(pi t - pi / 2) + 1) / 2, rounded to a float where the x87 code
/// stores one: the angle, its sine (`_CIsin` 0x008E8990) and the share (`SineEase` 0x005CBCA0 to 0x005CBCC5,
/// `SineEaseVector` 0x0076EE84 to 0x0076EEB6).
fn sine_share(t: f32) -> f32 {
    let angle = (f64::from(t) * SINE_EASE_PI - SINE_EASE_HALF_PI) as f32;
    let sine = f64::from(angle).sin() as f32;
    ((f64::from(sine) + 1.0) * 0.5) as f32
}

/// `Math::SineEaseVector` (0x0076EE60): the point `t` of the way from `from` to `to` along the sine of [`sine_ease`], each
/// axis from + share * (to - from). The share is [`sine_share`]'s float; the rest is in floats: the difference by `SUBPS`
/// (0x0076EEA5), each axis's product stored as a float (0x0076EEC8 to 0x0076EEDA), the sum by `ADDPS` (0x0076EEE3).
pub fn sine_ease_vector(from: Vec3, to: Vec3, t: f32) -> Vec3 {
    from + (to - from) * sine_share(t)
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

    /// 0x005CBCCD-0x005CBCD9: the difference, the product and the sum stay in the register and are rounded to a float
    /// once. From 1 to -3 * 2^-26 at a half (share 0.5 exactly) the value is 0.5 - 3 * 2^-27, which rounds to the float
    /// under a half; a difference rounded to a float first would be -1 and give a half.
    #[test]
    fn sine_ease_rounds_the_value_once() {
        let to = -3.0 / 67_108_864.0;
        let under_a_half = 0.5 - 1.0 / 33_554_432.0;
        assert_eq!(sine_ease(1.0, to, 0.5), under_a_half);
        assert_ne!(sine_ease(1.0, to, 0.5), 0.5);
    }

    /// 0x005CBCA0-0x005CBCC5: the angle, the sine and the share are floats where stored. At a half the angle is 0 and the
    /// share a half to the bit; at 1 the angle is half of pi's float, whose sine stored as a float is 1, so the value is
    /// `to` to the bit.
    #[test]
    fn sine_ease_stores_the_angle_sine_and_share_as_floats() {
        assert_eq!(sine_ease(2.0, 6.0, 0.5), 4.0);
        assert_eq!(sine_ease(0.0, 1.0, 1.0), 1.0);
        assert_eq!(sine_ease(-3.5, 12.25, 1.0), 12.25);
    }

    /// 0x0076EE60: at t 0 the share is 0 and the point is `from` to the bit on every axis.
    #[test]
    fn sine_ease_vector_starts_at_from_exactly() {
        let from = Vec3::new(1.5, -2.25, 7.0);
        assert_eq!(sine_ease_vector(from, Vec3::new(-4.0, 9.0, 0.5), 0.0), from);
    }

    /// At t 1 the share is 1 and the point is `to`.
    #[test]
    fn sine_ease_vector_ends_at_to() {
        let to = Vec3::new(-4.0, 9.0, 0.5);
        let at = sine_ease_vector(Vec3::new(1.5, -2.25, 7.0), to, 1.0);
        assert!((at - to).length() < 1e-5, "{at:?}");
        assert_eq!(
            sine_ease_vector(Vec3::ZERO, Vec3::new(4.0, 2.0, 1.0), 1.0),
            Vec3::new(4.0, 2.0, 1.0)
        );
    }

    /// At a half every axis is at its midpoint.
    #[test]
    fn sine_ease_vector_is_the_midpoint_at_a_half() {
        let at = sine_ease_vector(Vec3::new(0.0, 2.0, -6.0), Vec3::new(10.0, 4.0, 6.0), 0.5);
        assert!((at - Vec3::new(5.0, 3.0, 0.0)).length() < 1e-5, "{at:?}");
    }

    /// Each axis takes the same share of its own way: a quarter in, (1 - sqrt(1/2)) / 2, under a straight line.
    #[test]
    fn sine_ease_vector_takes_the_sine_share_on_every_axis() {
        let quarter = (1.0 - std::f32::consts::FRAC_1_SQRT_2) / 2.0;
        let at = sine_ease_vector(Vec3::ZERO, Vec3::new(10.0, 20.0, -40.0), 0.25);
        assert!((at.x - 10.0 * quarter).abs() < 1e-5, "{at:?}");
        assert!((at.y - 20.0 * quarter).abs() < 1e-5, "{at:?}");
        assert!((at.z + 40.0 * quarter).abs() < 1e-5, "{at:?}");
        assert!(at.x < 2.5);
    }

    /// The axes are independent: one whose ends agree stays, one going down mirrors one going up.
    #[test]
    fn sine_ease_vector_moves_each_axis_on_its_own() {
        for i in 0..=10 {
            let t = i as f32 / 10.0;
            let at = sine_ease_vector(Vec3::new(0.0, 3.0, 1.0), Vec3::new(1.0, 3.0, 0.0), t);
            assert_eq!(at.y, 3.0, "{t}");
            assert!((at.x + at.z - 1.0).abs() < 1e-6, "{t} {at:?}");
        }
    }

    /// 0x0076EE69-0x0076EEB6 are 0x005CBC90's share: each axis is the scalar ease of that axis.
    #[test]
    fn sine_ease_vector_agrees_with_the_scalar_ease() {
        let (from, to) = (Vec3::new(-3.0, 0.5, 8.0), Vec3::new(5.0, -1.5, 2.0));
        for i in 0..=20 {
            let t = i as f32 / 20.0;
            let at = sine_ease_vector(from, to, t);
            assert!((at.x - sine_ease(from.x, to.x, t)).abs() < 1e-5, "{t}");
            assert!((at.y - sine_ease(from.y, to.y, t)).abs() < 1e-5, "{t}");
            assert!((at.z - sine_ease(from.z, to.z, t)).abs() < 1e-5, "{t}");
        }
    }

    /// 0x0076EEA5-0x0076EEE3: the difference, each axis's product and the sum are floats (`SUBPS`, the float stores,
    /// `ADDPS`), so each axis is from + (to - from) * share in floats to the bit, the share being the scalar ease's from 0
    /// to 1; the scalar ease's own value, held in the register, is rounded once and may differ in the last bit.
    #[test]
    fn sine_ease_vector_0x0076ee60_adds_the_float_product_on_each_axis() {
        let (from, to) = (Vec3::new(-3.1, 0.7, 8.3), Vec3::new(5.9, -1.3, 2.2));
        for i in 0..=40 {
            let t = i as f32 / 40.0;
            let share = sine_ease(0.0, 1.0, t);
            let at = sine_ease_vector(from, to, t);
            assert_eq!(at.x.to_bits(), (from.x + (to.x - from.x) * share).to_bits(), "{t}");
            assert_eq!(at.y.to_bits(), (from.y + (to.y - from.y) * share).to_bits(), "{t}");
            assert_eq!(at.z.to_bits(), (from.z + (to.z - from.z) * share).to_bits(), "{t}");
        }
    }

    /// 0x0076EE69-0x0076EE8C: no compare before the sine, so a t past 1 turns back from `to`; `VectorEase::Update`
    /// (0x0076F7F0, `Camera::step_ease`) holds the share at 1 instead.
    #[test]
    fn sine_ease_vector_does_not_clamp_t() {
        let at = sine_ease_vector(Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0), 1.5);
        assert!((at.x - 5.0).abs() < 1e-5, "{at:?}");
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
