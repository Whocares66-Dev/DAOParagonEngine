//! Angles by glam's own arithmetic, so the evade's and the aim's angles are the same to the bit.

/// glam's `acos_approx` (from DirectXMath's `XMScalarAcos`): a 7th-degree minimax approximation, the input clamped to [-1, 1].
#[allow(clippy::approx_constant)]
pub(crate) fn acos_approx(v: f32) -> f32 {
    let nonnegative = v >= 0.0;
    let x = v.abs();
    let mut omx = 1.0 - x;
    if omx < 0.0 {
        omx = 0.0;
    }
    let root = omx.sqrt();
    let mut result =
        ((((((-0.001_262_491_1 * x + 0.006_670_09) * x - 0.017_088_126) * x + 0.030_891_88) * x - 0.050_174_303) * x
            + 0.088_978_99)
            * x
            - 0.214_598_8)
            * x
            + 1.570_796_3;
    result *= root;
    if nonnegative {
        result
    } else {
        std::f32::consts::PI - result
    }
}

/// `Angle::Wrap` (0x004EDD70): an angle in degrees brought into [`min`, `max`] by adding or taking off whole turns of 360 one
/// at a time, so an angle already inside is untouched, to the bit, and the ends themselves stay (-180 is -180, not 180). The
/// steering, turning and look-at callers pass -180 and 180. A value that is not finite is answered as it is (the exe's loop
/// would never end).
pub fn wrap_degrees(mut angle: f32, min: f32, max: f32) -> f32 {
    if !angle.is_finite() || !min.is_finite() || !max.is_finite() || max - min < 360.0 {
        return angle;
    }
    // A turn count too large for single steps to move the value would spin: take most of it off at once.
    if angle.abs() > 1.0e6 {
        angle = angle.rem_euclid(360.0);
    }
    while angle < min {
        angle += 360.0;
    }
    while angle > max {
        angle -= 360.0;
    }
    angle
}

/// `Vector3::SignedAngleBetweenRadians` (0x004D4CC0) of two unit vectors: `AngleBetweenUnit` (0x004D4B80: the 3D dot, summed
/// z first, then x and y; 0 or pi where its magnitude reaches 1, else the x87 `acos` rounded to a float), negated when the xy
/// cross `b.y * a.x - a.y * b.x` is below 0 (counterclockwise is positive).
pub fn signed_angle_between_radians(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dot = a[2] * b[2] + a[0] * b[0] + a[1] * b[1];
    let angle = if dot.abs() >= 1.0 {
        if dot < 0.0 { std::f32::consts::PI } else { 0.0 }
    } else {
        f64::from(dot).acos() as f32
    };
    if b[1] * a[0] - a[1] * b[0] < 0.0 { -angle } else { angle }
}

/// `Vector3::SignedAngleBetween` (0x004D4D10): the same in degrees (the radians times 57.295826).
pub fn signed_angle_between(a: [f32; 3], b: [f32; 3]) -> f32 {
    signed_angle_between_radians(a, b) * 57.295_826
}

#[cfg(test)]
mod tests {
    use super::wrap_degrees;

    /// The wrapped angle is the same direction, inside the range, and one already inside is not touched; the range's own
    /// ends stay where they are (0x004EDD70 tests `<` and `>`).
    #[test]
    fn wrap_keeps_the_direction_and_the_range_ends() {
        for a in [-725.0f32, -540.0, -181.0, 0.0, 90.0, 179.5, 181.0, 360.0, 1000.0] {
            let w = wrap_degrees(a, -180.0, 180.0);
            assert!((-180.0..=180.0).contains(&w));
            assert!(((w - a) / 360.0 - ((w - a) / 360.0).round()).abs() < 1e-4);
        }
        assert_eq!(wrap_degrees(-180.0, -180.0, 180.0), -180.0);
        assert_eq!(wrap_degrees(180.0, -180.0, 180.0), 180.0);
        assert_eq!(wrap_degrees(37.25, -180.0, 180.0), 37.25);
    }

    /// The signed angle is positive counterclockwise (toward +y from +x), negative clockwise, 0 ahead and pi behind, and
    /// swapping the vectors flips its sign (0x004D4CC0).
    #[test]
    fn the_signed_angle_turns_counterclockwise_positive() {
        use super::signed_angle_between;
        let x = [1.0, 0.0, 0.0];
        let y = [0.0, 1.0, 0.0];
        assert!((signed_angle_between(x, y) - 90.0).abs() < 1e-3);
        assert!((signed_angle_between(y, x) + 90.0).abs() < 1e-3);
        assert_eq!(signed_angle_between(x, x), 0.0);
        assert!((signed_angle_between(x, [-1.0, 0.0, 0.0]).abs() - 180.0).abs() < 1e-3);
    }
}
