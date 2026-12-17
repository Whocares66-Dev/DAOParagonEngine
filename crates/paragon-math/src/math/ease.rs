//! The eases the exe's `Math` namespace computes in closed form.

use super::Vec3;

/// `Math::SineEase` (0x005CBC90): the value `t` of the way from `from` to `to` along a sine, from + (to - from) *
/// (sin(pi t - pi / 2) + 1) / 2, slow at both ends. Every product, difference and sum is a float's (the share by
/// [`sine_share`], the value's difference, product and sum on the x87 stack at 0x005CBCCD to 0x005CBCD9): the device
/// is created without D3DCREATE_FPU_PRESERVE, so the game thread's x87 rounds each result to 24 bits (see
/// [`Vec3::dot`]). So a difference of 1 and a speck under 2^-24 is 1, and the speck is lost.
pub fn sine_ease(from: f32, to: f32, t: f32) -> f32 {
    (to - from) * sine_share(t) + from
}

/// The share of the way both sine eases take at `t`, (sin(pi t - pi / 2) + 1) / 2, each operation rounded to a float
/// as the game thread's x87 rounds it: the product of `t` and pi's float, held as a double (0x00AF14C8, 0x005CBC94),
/// less the double half of it (0x00AFFE90, 0x005CBC9A), the sine `_CIsin` (0x008E8990) gives of that, and the share
/// (`SineEase` 0x005CBCA0 to 0x005CBCC5, `SineEaseVector` 0x0076EE84 to 0x0076EEB6).
fn sine_share(t: f32) -> f32 {
    let angle = t * std::f32::consts::PI - std::f32::consts::FRAC_PI_2;
    let sine = f64::from(angle).sin() as f32;
    (sine + 1.0) * 0.5
}

/// `Math::SineEaseVector` (0x0076EE60): the point `t` of the way from `from` to `to` along the sine of [`sine_ease`],
/// each axis from + share * (to - from). The share is [`sine_share`]'s float; the rest is in floats: the difference by
/// `SUBPS` (0x0076EEA5), each axis's product stored as a float (0x0076EEC8 to 0x0076EEDA), the sum by `ADDPS`
/// (0x0076EEE3).
pub fn sine_ease_vector(from: Vec3, to: Vec3, t: f32) -> Vec3 {
    from + (to - from) * sine_share(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x005CBC90: at t 0 the sine is -1, the share 0, and the value is `from` to the bit; at t 1 the sine is 1, the
    /// share 1, and the value is `to`; at a half the angle is 0, the share 0.5: the midpoint. 0x005CBCA0-0x005CBCC5:
    /// the angle, the sine and the share are floats where stored. At a half the angle is 0 and the share a half to the
    /// bit; at 1 the angle is half of pi's float, whose sine stored as a float is 1, so the value is `to` to the bit.
    #[test]
    fn sine_ease_runs_from_from_through_the_midpoint_to_to() {
        for (from, to, t, want, exact) in [
            (1.0, 0.0, 0.0, 1.0, true),
            (0.0, 1.0, 0.0, 0.0, true),
            (-3.5, 12.25, 0.0, -3.5, true),
            (1.0, 0.0, 1.0, 0.0, false),
            (0.0, 1.0, 1.0, 1.0, true),
            (-3.5, 12.25, 1.0, 12.25, true),
            (0.0, 1.0, 0.5, 0.5, false),
            (2.0, 6.0, 0.5, 4.0, true),
            (1.0, 0.0, 0.5, 0.5, false),
        ] {
            let got = sine_ease(from, to, t);
            if exact {
                assert_eq!(got, want, "{from} {to} {t}");
            } else {
                assert!((got - want).abs() < 1e-6, "{from} {to} {t}: {got}");
            }
        }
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

    /// The value moves one way, up or down, and the curve is the same run backwards. 0x005CBCD3-0x005CBCD7: with from
    /// and to the same the difference is 0 and the value stays put at every t.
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
            assert_eq!(sine_ease(0.7, 0.7, t), 0.7);
            assert_eq!(sine_ease(-2.0, -2.0, t), -2.0);
            up = u;
            down = d;
        }
    }

    /// 0x005CBC90 on the game thread after CreateDevice (0x00865D67, no FPU_PRESERVE).
    /// At the midpoint the weight is exactly 0.5. Subtracting 1 rounds the difference
    /// to -1 in 24-bit precision, so the small negative endpoint disappears.
    #[test]
    fn scalar_ease_rounds_the_difference_before_weighting() {
        assert_eq!(sine_ease(1.0, -3.0 / 67_108_864.0, 0.5), 0.5);
    }

    /// 0x0076EE60: at t 0 the share is 0 and the point is `from` to the bit on every axis; at t 1 the share is 1 and
    /// the point is `to`; at a half every axis is at its midpoint. Each axis takes the same share of its own way: a
    /// quarter in, (1 - sqrt(1/2)) / 2, under a straight line.
    #[test]
    fn sine_ease_vector_runs_every_axis_by_the_same_share() {
        let (from, to) = (Vec3::new(1.5, -2.25, 7.0), Vec3::new(-4.0, 9.0, 0.5));
        assert_eq!(sine_ease_vector(from, to, 0.0), from);
        let at = sine_ease_vector(from, to, 1.0);
        assert!((at - to).length() < 1e-5, "{at:?}");
        assert_eq!(
            sine_ease_vector(Vec3::ZERO, Vec3::new(4.0, 2.0, 1.0), 1.0),
            Vec3::new(4.0, 2.0, 1.0)
        );
        let at = sine_ease_vector(Vec3::new(0.0, 2.0, -6.0), Vec3::new(10.0, 4.0, 6.0), 0.5);
        assert!((at - Vec3::new(5.0, 3.0, 0.0)).length() < 1e-5, "{at:?}");
        let quarter = (1.0 - std::f32::consts::FRAC_1_SQRT_2) / 2.0;
        let at = sine_ease_vector(Vec3::ZERO, Vec3::new(10.0, 20.0, -40.0), 0.25);
        for (got, way) in at.to_array().into_iter().zip([10.0, 20.0, -40.0]) {
            assert!((got - way * quarter).abs() < 1e-5, "{at:?}");
        }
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

    /// 0x0076EE60: SUBPS loses the unit endpoint when subtracting 1e8.
    /// ADDPS therefore lands at zero even at full weight.
    #[test]
    fn vector_ease_rounds_the_difference_before_weighting() {
        let a = Vec3::new(1e8, -1e8, 8.0);
        let b = Vec3::new(1.0, -1.0, 2.0);
        assert_eq!(sine_ease_vector(a, b, 1.0), Vec3::new(0.0, 0.0, 2.0));
        for (from, to) in [
            (Vec3::new(-3.0, 0.5, 8.0), Vec3::new(5.0, -1.5, 2.0)),
            (Vec3::new(-3.1, 0.7, 8.3), Vec3::new(5.9, -1.3, 2.2)),
        ] {
            for i in 0..=40 {
                let t = i as f32 / 40.0;
                let at = sine_ease_vector(from, to, t).to_array();
                for (axis, (a, b)) in from.to_array().into_iter().zip(to.to_array()).enumerate() {
                    assert!((at[axis] - sine_ease(a, b, t)).abs() < 1e-5, "{t}");
                }
            }
        }
    }

    /// The ease does not clamp t (0x0076EE69-0x0076EE8C: no compare before the sine), so a t past 1 turns back from
    /// `to`; callers clamp `t` on their own.
    #[test]
    fn sine_ease_leaves_the_clamp_to_its_callers() {
        let at = sine_ease_vector(Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0), 1.5);
        assert!((at.x - 5.0).abs() < 1e-5, "{at:?}");
        assert!(sine_ease(0.0, 1.0, 1.5) < 0.9);
    }
}
