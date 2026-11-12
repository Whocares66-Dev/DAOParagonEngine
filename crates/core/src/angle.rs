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

/// `AngleBetweenUnit` (0x004D4B80) of two unit vectors: the dot (y, then x, then z), 0 or pi where its magnitude reaches 1
/// (the compare at 0x004D4BB0), else the x87 `acos` (0x008E5ED0) rounded to a float.
fn angle_between_unit(a: [f32; 3], b: [f32; 3]) -> f32 {
    let ([ax, ay, az], [bx, by, bz]) = (a, b);
    let dot = ay * by + ax * bx + az * bz;
    if dot.abs() >= 1.0 {
        return if dot < 0.0 { std::f32::consts::PI } else { 0.0 };
    }
    f64::from(dot).acos() as f32
}

/// `Vector3::AngleBetween` (0x004D4C90): the unsigned angle between two vectors on the ground, in degrees. Its radians
/// (`Vector3::AngleBetweenRadians`, CALL 0x004D4C9B, a vector-maths routine kept whole here) take both vectors with z 0,
/// normalise each ([`normalized`], so one too short is (1, 0, 0)) and answer [`angle_between_unit`]; they are multiplied by
/// the double at 0x00AF0E50 ([`DEGREES_PER_RADIAN`], 0x004D4CA0) and rounded to a float.
pub fn angle_between(a: [f32; 3], b: [f32; 3]) -> f32 {
    let ([ax, ay, _], [bx, by, _]) = (a, b);
    let a = normalized([ax, ay, 0.0]); // CALL 0x004D4C9B
    let b = normalized([bx, by, 0.0]); // CALL 0x004D4C9B
    let radians = angle_between_unit(a, b); // CALL 0x004D4C9B
    (f64::from(radians) * DEGREES_PER_RADIAN) as f32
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

/// The squared length at or under which a vector is no direction: the float 1e-6 `Vector3::Normalized` compares with
/// (0x00AE7094, at 0x00451A64) and `MovementController::SetDesiredFacing` (0x00A638EA) and `DirectionToTarget`'s normalise
/// (0x00A637E2) reach it through the same call; the float at 0x00B596B8 is the same value.
pub const NO_DIRECTION_SQUARED: f32 = 1e-6;

/// The squared length of `v`, summed z first, then y and x, as `Vector3::Normalized` (0x00451A64) leaves it.
pub fn squared_length(v: [f32; 3]) -> f32 {
    let [x, y, z] = v;
    z * z + (y * y + x * x)
}

/// `Vector3::Normalized` (0x00451A30): the unit vector of `v`, (1, 0, 0) for one whose squared length is 1e-6 (the float at
/// 0x00AE7094) or less (0x00451A64: the squared length, summed z first then y and x as `FADDP` leaves it, compared with
/// `FCOM`; a NaN is scaled, as the jump falls). A longer one is scaled by the float reciprocal of its length, `1 / sqrt`
/// rounded to a float and multiplied in (0x00451AB1 to 0x00451ADA), not divided.
pub fn normalized(v: [f32; 3]) -> [f32; 3] {
    let squared = squared_length(v);
    if squared <= NO_DIRECTION_SQUARED {
        return [1.0, 0.0, 0.0];
    }
    let k = 1.0 / squared.sqrt();
    [k * v[0], k * v[1], k * v[2]]
}

/// `Quaternion::GetYAxis` (0x004CBD30): +Y turned by the quaternion (x, y, z, w), not normalized first:
/// (2(xy - wz), 1 - 2(x² + z²), 2(zy + xw)). The loaders give an object this as its orientation vector
/// (`CCObject::ReadFields` 0x0069AC75, `LoadFromStruct` 0x00698F84, `LoadPlacementFromStruct` 0x00697BD2): tilted where the
/// quaternion has a pitch or a roll.
pub fn y_axis(q: [f32; 4]) -> [f32; 3] {
    let [x, y, z, w] = q;
    [
        (x * y - w * z) * 2.0,
        1.0 - (x * x + z * z) * 2.0,
        (z * y + x * w) * 2.0,
    ]
}

/// `Vector3::Elevation` (0x004EE5A0): the angle of `v` above the xy plane in degrees. h is the float square root of
/// y*y + x*x, each product and the sum rounded to a float; atan2 of (z, h) is taken in double precision and rounded to a
/// float, then multiplied by the double at 0x00AF0E50 ([`DEGREES_PER_RADIAN`]) and rounded to a float again.
pub fn elevation(v: [f32; 3]) -> f32 {
    let h = (v[1] * v[1] + v[0] * v[0]).sqrt();
    let radians = f64::from(v[2]).atan2(f64::from(h)) as f32;
    (f64::from(radians) * DEGREES_PER_RADIAN) as f32
}

/// `Vector3::ToAngle` (0x004EE570): the bearing of `v` on the ground in degrees, atan2(-x, y) taken in double precision and
/// rounded to a float, then multiplied by the double at 0x00AF0E50 ([`DEGREES_PER_RADIAN`]) and rounded again.
pub fn to_angle(v: [f32; 3]) -> f32 {
    let radians = f64::from(-v[0]).atan2(f64::from(v[1])) as f32;
    (f64::from(radians) * DEGREES_PER_RADIAN) as f32
}

/// The double at 0x00AF14C0 (bytes `00 00 00 C0 45 DF 91 3F`) the exe turns degrees to radians by (`FromYawPitchRoll`
/// 0x004EE200, `PartConfig::Load` 0x007F5C40): not pi / 180.
pub const RADIANS_PER_DEGREE: f64 = 0.017_453_279_346_227_646;

/// The double at 0x00AF0E50 (bytes `00 00 00 A0 DD A5 4C 40`) `Vector3::Elevation` turns radians to degrees by.
pub const DEGREES_PER_RADIAN: f64 = 57.295_825_958_251_95;

/// An angle in degrees turned to radians as `Quaternion::FromYawPitchRoll` (0x004EE200) does: the product with
/// [`RADIANS_PER_DEGREE`] rounded to a float.
pub fn degrees_to_radians(degrees: f32) -> f32 {
    (f64::from(degrees) * RADIANS_PER_DEGREE) as f32
}

#[cfg(test)]
mod exe_vector_tests {
    use super::*;

    /// 0x00451A30: a squared length of 1e-6 or less (zero included) gives (1, 0, 0); longer is scaled to unit length.
    #[test]
    fn a_short_vector_normalizes_to_unit_x_and_a_long_one_to_unit_length() {
        assert_eq!(normalized([0.0; 3]), [1.0, 0.0, 0.0]);
        assert_eq!(normalized([0.0, 0.0, 5e-4]), [1.0, 0.0, 0.0], "squared length 2.5e-7");
        assert_eq!(normalized([0.0, 0.0, 1e-2]), [0.0, 0.0, 1.0]);
        let n = normalized([3.0, 4.0, 0.0]);
        assert!((n[0] - 0.6).abs() < 1e-6 && (n[1] - 0.8).abs() < 1e-6);
        let k = 1.0 / 5.0_f32;
        assert_eq!(
            n,
            [k * 3.0, k * 4.0, 0.0],
            "multiplied by the float reciprocal, not divided (0x00451AB1)"
        );
    }

    /// 0x004EE5A0: the elevation is in degrees with the exe's factor 57.295826, not f32's `to_degrees`.
    #[test]
    fn the_elevation_uses_the_exes_degrees_factor() {
        assert_eq!(elevation([1.0, 0.0, 0.0]), 0.0);
        assert_eq!(
            elevation([0.0, 0.0, 1.0]),
            (std::f64::consts::FRAC_PI_2 as f32 as f64 * DEGREES_PER_RADIAN) as f32
        );
        assert!((elevation([1.0, 0.0, 1.0]) - 45.0).abs() < 1e-4);
        assert!((elevation([0.0, 3.0, -3.0]) + 45.0).abs() < 1e-4);
    }

    /// 0x004EE200: 90 degrees is 90 * 0.01745328 radians, not pi / 2.
    #[test]
    fn degrees_turn_to_radians_by_the_exes_factor() {
        assert_eq!(degrees_to_radians(90.0), (90.0_f64 * RADIANS_PER_DEGREE) as f32);
        assert_ne!(degrees_to_radians(90.0), 90.0_f32.to_radians());
        assert_eq!(degrees_to_radians(0.0), 0.0);
    }
}
