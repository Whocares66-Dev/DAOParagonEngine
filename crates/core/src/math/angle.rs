//! Angles by glam's own arithmetic, so the evade's and the aim's angles are the same to the bit.

use super::{Quat, Vec2, Vec3};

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

/// The half turn callers bring an angle into with [`wrap_degrees`], from its negative to it: the float -180 at 0x00B10810
/// and its positive twin, as `CameraRig::GetYawDegrees` passes them (0x006C21E4).
pub const HALF_TURN: f32 = 180.0;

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

/// [`Vec3::signed_angle_between_radians`] (0x004D4CC0) over arrays.
pub fn signed_angle_between_radians(a: [f32; 3], b: [f32; 3]) -> f32 {
    Vec3::from_array(a).signed_angle_between_radians(Vec3::from_array(b))
}

/// [`Vec3::angle_between_radians`] (0x004D4C20) over arrays.
pub fn angle_between_radians(a: [f32; 3], b: [f32; 3]) -> f32 {
    Vec3::from_array(a).angle_between_radians(Vec3::from_array(b))
}

/// [`Vec3::angle_between`] (0x004D4C90) over arrays.
pub fn angle_between(a: [f32; 3], b: [f32; 3]) -> f32 {
    Vec3::from_array(a).angle_between(Vec3::from_array(b))
}

/// [`Vec3::signed_angle_between`] (0x004D4D10) over arrays.
pub fn signed_angle_between(a: [f32; 3], b: [f32; 3]) -> f32 {
    Vec3::from_array(a).signed_angle_between(Vec3::from_array(b))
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
        assert!(
            (signed_angle_between(x, [-1.0, 0.0, 0.0]) - 180.0).abs() < 1e-3,
            "pi behind, positive"
        );
    }

    const X: [f32; 3] = [1.0, 0.0, 0.0];
    const Y: [f32; 3] = [0.0, 1.0, 0.0];

    /// 0x004D4CC0's size is AngleBetweenUnit's (0x004D4B80): acos of the 3D dot, rounded to a float.
    #[test]
    fn the_signed_angles_size_is_the_acos_of_the_dot() {
        use super::signed_angle_between_radians;
        let b = [0.6, 0.8, 0.0];
        assert_eq!(signed_angle_between_radians(X, b), f64::from(0.6_f32).acos() as f32);
        assert_eq!(signed_angle_between_radians(X, Y), std::f64::consts::FRAC_PI_2 as f32);
    }

    /// AngleBetweenUnit's ends (0x004D4BB0): a dot of magnitude 1 or more is 0 or pi exactly, never a NaN, and pi comes
    /// back positive (the cross of two opposite ground vectors is 0).
    #[test]
    fn a_dot_past_one_is_zero_or_pi_exactly() {
        use super::signed_angle_between_radians;
        let long = [1.001, 0.0, 0.0];
        assert_eq!(signed_angle_between_radians(long, long), 0.0);
        assert_eq!(
            signed_angle_between_radians(long, [-1.001, 0.0, 0.0]),
            std::f32::consts::PI
        );
    }

    /// The angle is negated exactly when the xy cross b.y*a.x - a.y*b.x is below 0 (FCHS 0x004D4CF7): counterclockwise
    /// from a to b is positive, clockwise negative.
    #[test]
    fn the_signed_angle_is_negative_clockwise() {
        use super::signed_angle_between_radians;
        let quarter = std::f64::consts::FRAC_PI_2 as f32;
        assert_eq!(signed_angle_between_radians(X, Y), quarter);
        assert_eq!(signed_angle_between_radians(Y, X), -quarter);
        assert_eq!(
            signed_angle_between_radians(X, [0.6, -0.8, 0.0]),
            -(f64::from(0.6_f32).acos() as f32)
        );
        assert_eq!(
            signed_angle_between_radians(Y, [-0.6, 0.8, 0.0]),
            f64::from(0.8_f32).acos() as f32
        );
    }

    /// A cross of exactly 0 is not negated (0x004D4CF5 jumps over FCHS on equal): the same vector is 0 and the opposite one
    /// +pi, in either order.
    #[test]
    fn a_zero_cross_leaves_the_angle_positive() {
        use super::signed_angle_between_radians;
        let pi = std::f32::consts::PI;
        let west = [-1.0, 0.0, 0.0];
        assert_eq!(signed_angle_between_radians(X, X), 0.0);
        assert_eq!(signed_angle_between_radians(X, west), pi);
        assert_eq!(signed_angle_between_radians(west, X), pi);
        assert_eq!(signed_angle_between_radians(Y, [0.0, -1.0, 0.0]), pi);
    }

    /// Only x and y decide the sign; z enters the size alone, through the 3D dot.
    #[test]
    fn z_changes_the_size_but_not_the_sign() {
        use super::signed_angle_between_radians;
        // Straight up from east: cross 0, dot 0.
        assert_eq!(
            signed_angle_between_radians(X, [0.0, 0.0, 1.0]),
            std::f64::consts::FRAC_PI_2 as f32
        );
        // Tilted east: cross 0, so positive whatever the z's sign.
        assert_eq!(
            signed_angle_between_radians(X, [0.6, 0.0, 0.8]),
            f64::from(0.6_f32).acos() as f32
        );
        assert_eq!(
            signed_angle_between_radians(X, [0.6, 0.0, -0.8]),
            f64::from(0.6_f32).acos() as f32
        );
        // Tilted to the right of east, its z up or down: the dot 0.6, the cross -0.48, negative.
        let up = [0.6, -0.48, 0.64];
        let down = [0.6, -0.48, -0.64];
        let size = f64::from(0.6_f32).acos() as f32;
        assert_eq!(signed_angle_between_radians(X, up), -size);
        assert_eq!(signed_angle_between_radians(X, down), -size);
    }

    /// Swapping the vectors keeps the size (the dot is symmetric) and flips the sign of a nonzero cross.
    #[test]
    fn swapping_the_vectors_flips_the_sign() {
        use super::signed_angle_between_radians;
        let pairs = [
            (X, Y),
            ([0.6, 0.8, 0.0], [-0.8, 0.6, 0.0]),
            ([0.0, 0.6, 0.8], [0.8, 0.0, 0.6]),
        ];
        for (a, b) in pairs {
            let ab = signed_angle_between_radians(a, b);
            let ba = signed_angle_between_radians(b, a);
            assert_ne!(ab, 0.0);
            assert_eq!(ab, -ba, "{a:?} {b:?}");
        }
    }

    /// 0x004D4C20 reads x and y alone: z is replaced by 0 (FLDZ 0x004D4C40), so any z, a NaN too, gives the ground angle.
    #[test]
    fn angle_between_radians_ignores_z() {
        use super::angle_between_radians;
        let flat = angle_between_radians([0.6, 0.8, 0.0], X);
        assert_eq!(angle_between_radians([0.6, 0.8, 5.0], [1.0, 0.0, -3.0]), flat);
        assert_eq!(angle_between_radians([0.6, 0.8, f32::NAN], [1.0, 0.0, f32::NAN]), flat);
        assert_eq!(
            angle_between_radians([0.0, 0.0, 1.0], X),
            0.0,
            "straight up is no direction on the ground"
        );
        assert_eq!(
            angle_between_radians([0.0, 1.0, 1.0], X),
            std::f64::consts::FRAC_PI_2 as f32,
            "not the 3-D 45 degrees"
        );
    }

    /// A vector whose squared ground length is at or under 1e-6 (Normalized 0x00451A30) counts as +x: the angle from it is
    /// the other vector's angle from +x, whatever way it pointed.
    #[test]
    fn angle_between_radians_takes_a_too_short_vector_as_plus_x() {
        use super::{NO_DIRECTION_SQUARED, angle_between_radians};
        let quarter = std::f64::consts::FRAC_PI_2 as f32;
        assert_eq!(angle_between_radians([0.0, 0.0, 0.0], Y), quarter);
        assert_eq!(angle_between_radians(Y, [0.0, 0.0, 0.0]), quarter);
        // Pointing down -y, but too short: +x, a quarter turn from +y, not pi.
        let tiny = (NO_DIRECTION_SQUARED * 0.25).sqrt();
        assert_eq!(angle_between_radians([0.0, -tiny, 0.0], Y), quarter);
        assert_eq!(angle_between_radians([-tiny, 0.0, 0.0], X), 0.0);
        // Long enough: its own direction.
        assert_eq!(angle_between_radians([0.0, -0.5, 0.0], Y), std::f32::consts::PI);
    }

    /// The lengths do not count, only the directions: the angle is AngleBetweenUnit (0x004D4B80) of the two unit vectors.
    #[test]
    fn angle_between_radians_does_not_depend_on_length() {
        use super::angle_between_radians;
        let base = angle_between_radians([3.0, 4.0, 0.0], [4.0, 0.0, 0.0]);
        assert_eq!(angle_between_radians([6.0, 8.0, 0.0], [1.0, 0.0, 0.0]), base);
        assert_eq!(angle_between_radians([0.75, 1.0, 0.0], [0.5, 0.0, 0.0]), base);
        assert!((f64::from(base) - 0.6f64.acos()).abs() < 1e-6, "{base}");
    }

    /// The angle is unsigned, in [0, pi], and the same either way round and either side (no cross sign, unlike 0x004D4CC0).
    #[test]
    fn angle_between_radians_is_unsigned_and_symmetric() {
        use super::angle_between_radians;
        let left = [0.6, 0.8, 0.0];
        let right = [0.6, -0.8, 0.0];
        let a = angle_between_radians(X, left);
        assert!(a > 0.0 && a < std::f32::consts::PI);
        assert_eq!(angle_between_radians(left, X), a);
        assert_eq!(angle_between_radians(X, right), a);
        assert_eq!(angle_between_radians(right, X), a);
        let wide = angle_between_radians([-3.0, 1.0, 0.0], [2.0, -5.0, 0.0]);
        assert_eq!(angle_between_radians([2.0, -5.0, 0.0], [-3.0, 1.0, 0.0]), wide);
        assert!((0.0..=std::f32::consts::PI).contains(&wide));
    }

    /// Parallel vectors give exactly 0 and opposite ones exactly pi (AngleBetweenUnit's compare at 0x004D4BB0), never a NaN.
    #[test]
    fn angle_between_radians_is_exactly_zero_or_pi_at_the_ends() {
        use super::angle_between_radians;
        let pi = std::f32::consts::PI;
        assert_eq!(angle_between_radians(X, [5.0, 0.0, 0.0]), 0.0);
        assert_eq!(angle_between_radians(X, [-2.0, 0.0, 0.0]), pi);
        assert_eq!(angle_between_radians([0.0, 3.0, 0.0], Y), 0.0);
        assert_eq!(angle_between_radians(Y, [0.0, -3.0, 0.0]), pi);
        assert_eq!(angle_between_radians([0.0, 0.0, 0.0], [-1.0, 0.0, 0.0]), pi);
    }

    /// `Vector3::AngleBetween` (0x004D4C90) is these radians times the double at 0x00AF0E50, rounded to a float.
    #[test]
    fn angle_between_is_the_radians_in_degrees() {
        use super::{DEGREES_PER_RADIAN, angle_between, angle_between_radians};
        for (a, b) in [
            (X, Y),
            ([3.0, 4.0, 2.0], [-1.0, 0.5, 0.0]),
            ([0.0; 3], [0.0, -1.0, 0.0]),
        ] {
            let radians = angle_between_radians(a, b);
            assert_eq!(angle_between(a, b), (f64::from(radians) * DEGREES_PER_RADIAN) as f32);
        }
    }
}

pub use super::NO_DIRECTION_SQUARED;

/// [`Vec3::length_squared`] over an array.
pub fn squared_length(v: [f32; 3]) -> f32 {
    Vec3::from_array(v).length_squared()
}

/// [`Vec3::normalized`] (0x00451A30) over an array.
pub fn normalized(v: [f32; 3]) -> [f32; 3] {
    Vec3::from_array(v).normalized().to_array()
}

/// [`Vec3::Z`] (0x0057C4F0) as an array.
pub const UNIT_Z: [f32; 3] = Vec3::Z.to_array();

/// [`Vec3::cross`] (0x00451AF0) over arrays.
pub fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    Vec3::from_array(a).cross(Vec3::from_array(b)).to_array()
}

/// [`Vec3::divide_scalar`] (0x004D47E0) over an array.
pub fn divide_scalar(v: [f32; 3], s: f32) -> [f32; 3] {
    Vec3::from_array(v).divide_scalar(s).to_array()
}

/// [`Vec3::rotate_about_axis`] (0x0053DFA0) over arrays.
pub fn rotate_about_axis(v: [f32; 3], axis: [f32; 3], angle: f32) -> [f32; 3] {
    Vec3::from_array(v)
        .rotate_about_axis(Vec3::from_array(axis), angle)
        .to_array()
}

/// [`Vec3::dot`] (0x008D8B60) over arrays.
pub fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    Vec3::from_array(a).dot(Vec3::from_array(b))
}

/// [`Vec2::within_radius`] (0x004EB340) over arrays.
pub fn within_radius_2d(a: [f32; 2], ra: f32, b: [f32; 2], rb: f32) -> bool {
    Vec2::from_array(a).within_radius(ra, Vec2::from_array(b), rb)
}

/// [`Vec3::project_onto`] (0x0076EA20) over arrays.
pub fn project_onto(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    Vec3::from_array(a).project_onto(Vec3::from_array(b)).to_array()
}

/// [`Quat::y_axis`] (0x004CBD30) over arrays.
pub fn y_axis(q: [f32; 4]) -> [f32; 3] {
    Quat::from_array(q).y_axis().to_array()
}

/// [`Vec3::elevation`] (0x004EE5A0) over an array.
pub fn elevation(v: [f32; 3]) -> f32 {
    Vec3::from_array(v).elevation()
}

/// [`Vec3::to_angle`] (0x004EE570) over an array.
pub fn to_angle(v: [f32; 3]) -> f32 {
    Vec3::from_array(v).to_angle()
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

    /// 0x0053DFA0: the right-handed turn c v + (1 - c)(a.v) a + s (a x v) about the axis as given; the cosine and 1 - c are
    /// rounded to floats, so a float quarter turn (cosine -4.4e-8, 1 - c rounding to 1) lands exactly on the axis.
    #[test]
    fn rotate_about_axis_is_the_right_handed_rodrigues_turn() {
        let quarter = std::f32::consts::FRAC_PI_2;
        assert_eq!(
            rotate_about_axis([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], quarter),
            [0.0, 0.0, 1.0],
            "+y to +z about +x"
        );
        assert_eq!(
            rotate_about_axis([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], quarter),
            [0.0, 1.0, 0.0],
            "+x to +y about +z"
        );
        assert_eq!(
            rotate_about_axis([0.3, -0.2, 0.9], [0.6, 0.0, 0.8], 0.0),
            [0.3, -0.2, 0.9],
            "no turn"
        );
        assert_eq!(
            rotate_about_axis([1.0, 0.0, 0.0], [0.0, 0.0, 2.0], quarter),
            [0.0, 2.0, 0.0],
            "the axis is not normalised"
        );
        let (v, a, angle) = ([0.3f32, -0.2, 0.9], [0.6f32, 0.0, 0.8], 0.7f32);
        let (s, c) = (f64::from(angle).sin(), f64::from(angle).cos());
        let [vx, vy, vz] = v.map(f64::from);
        let [ax, ay, az] = a.map(f64::from);
        let dot = ax * vx + ay * vy + az * vz;
        let x = [ay * vz - az * vy, az * vx - ax * vz, ax * vy - ay * vx];
        let got = rotate_about_axis(v, a, angle);
        for i in 0..3 {
            let want = c * [vx, vy, vz][i] + (1.0 - c) * dot * [ax, ay, az][i] + s * x[i];
            assert!((f64::from(got[i]) - want).abs() < 1e-6, "{got:?} {want}");
        }
    }

    /// 0x004D47E0: the vector times the float reciprocal of the scalar, which is not each component divided.
    #[test]
    fn divide_scalar_multiplies_by_the_float_reciprocal() {
        let k = 1.0 / 3.0_f32;
        assert_eq!(divide_scalar([10.0, -7.0, 0.1], 3.0), [10.0 * k, -7.0 * k, 0.1 * k]);
        assert_ne!(divide_scalar([10.0, 0.0, 0.0], 3.0)[0], 10.0 / 3.0_f32);
        assert_eq!(divide_scalar([2.0, 4.0, 8.0], 0.5), [4.0, 8.0, 16.0]);
    }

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

    /// 0x004EB340: circles whose centres are closer than the radii's sum meet (C0 alone: the `JP` at 0x004EB392 is not
    /// taken).
    #[test]
    fn circles_closer_than_their_radii_meet() {
        assert!(within_radius_2d([0.0, 0.0], 1.0, [3.0, 0.0], 2.5));
        assert!(within_radius_2d([1.0, -2.0], 0.5, [1.5, -1.0], 1.0));
    }

    /// 0x004EB340: touching counts, the squared ground distance equal to the radii's sum squared (C3 alone at `TEST AH,
    /// 0x41`, 0x004EB38F: the `JP` at 0x004EB392 is not taken).
    #[test]
    fn circles_meet_when_touching() {
        assert!(within_radius_2d([0.0, 0.0], 0.5, [3.0, 0.0], 2.5));
        assert!(
            within_radius_2d([1.0, 1.0], 2.0, [4.0, 5.0], 3.0),
            "5 apart, radii summing to 5"
        );
        assert!(
            within_radius_2d([2.0, -3.0], 0.0, [2.0, -3.0], 0.0),
            "one point, no radii"
        );
    }

    /// 0x004EB340: circles further apart than the radii's sum do not meet.
    #[test]
    fn circles_further_apart_than_their_radii_do_not_meet() {
        assert!(!within_radius_2d([0.0, 0.0], 0.4, [3.0, 0.0], 2.5));
        assert!(!within_radius_2d([1.0, 1.0], 2.0, [4.0, 5.0], 2.9));
    }

    /// 0x004EB340: the answer is the same with the circles swapped, each difference squared (0x004EB36D, 0x004EB371) and
    /// the radii added (0x004EB368).
    #[test]
    fn swapping_the_circles_changes_nothing() {
        let (a, ra, b, rb) = ([1.25, -7.5], 3.0, [-4.0, 12.125], 17.0);
        assert_eq!(within_radius_2d(a, ra, b, rb), within_radius_2d(b, rb, a, ra));
        assert_eq!(within_radius_2d(a, ra, b, 18.0), within_radius_2d(b, 18.0, a, ra));
        assert!(!within_radius_2d(a, ra, b, rb) && within_radius_2d(a, ra, b, 18.0));
    }

    /// 0x004EB355: the difference of the centres is rounded to a float (`SUBPS`) before it is squared. 1e8 less -3.5 is
    /// 100000003.5, rounded to 1e8, so radii 1e8 and 2 meet although the exact distance is beyond their sum.
    #[test]
    fn the_difference_is_rounded_to_a_float_first() {
        assert!(within_radius_2d([1e8, 0.0], 1e8, [-3.5, 0.0], 2.0));
    }

    /// 0x004EB368: the radii are added, and only their sum counts, not how it is split between the circles.
    #[test]
    fn only_the_sum_of_the_radii_counts() {
        for (ra, rb) in [(1.0, 4.0), (2.5, 2.5), (5.0, 0.0), (0.0, 5.0)] {
            assert!(within_radius_2d([0.0, 0.0], ra, [3.0, 4.0], rb), "{ra} + {rb}");
            assert!(!within_radius_2d([0.0, 0.0], ra, [3.0, 4.5], rb), "{ra} + {rb}");
        }
    }

    /// 0x004EB392: an unordered compare (C3, C2, C0 set) takes the `JP` to 0: a NaN anywhere does not meet.
    #[test]
    fn a_nan_does_not_meet() {
        let nan = f32::NAN;
        assert!(!within_radius_2d([nan, 0.0], 1.0, [0.0, 0.0], 1.0));
        assert!(!within_radius_2d([0.0, 0.0], 1.0, [0.0, nan], 1.0));
        assert!(!within_radius_2d([0.0, 0.0], nan, [0.0, 0.0], 1.0));
        assert!(!within_radius_2d([0.0, 0.0], 1.0, [0.0, 0.0], nan));
    }

    /// 0x004EB389: the radii's sum is squared, so its sign does not count: radii -1 and -1 reach 2.
    #[test]
    fn negative_radii_reach_as_far_as_positive_ones() {
        assert!(within_radius_2d([0.0, 0.0], -1.0, [2.0, 0.0], -1.0));
        assert!(!within_radius_2d([0.0, 0.0], -1.0, [2.5, 0.0], -1.0));
    }

    /// `Vector3::ProjectOnto` (0x0076EA20): b scaled by a.b / b.b, each component k times b's (0x0076EA6E..0x0076EA87).
    #[test]
    fn project_onto_scales_b_by_the_dot_over_its_squared_length() {
        assert_eq!(project_onto([2.0, 3.0, 7.0], [1.0, 1.0, 0.0]), [2.5, 2.5, 0.0]);
        assert_eq!(project_onto([1.0, 0.0, 0.0], [2.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
    }

    /// 0x0076EA20: the projection on b and on any multiple of it, of either sign, is the same vector.
    #[test]
    fn project_onto_does_not_depend_on_bs_length() {
        let a = [2.0, 3.0, 7.0];
        assert_eq!(project_onto(a, [4.0, 4.0, 0.0]), [2.5, 2.5, 0.0]);
        assert_eq!(project_onto(a, [-2.0, -2.0, 0.0]), [2.5, 2.5, 0.0]);
    }

    /// 0x0076EA20: a perpendicular to b projects to the zero vector.
    #[test]
    fn project_onto_of_a_perpendicular_is_zero() {
        assert_eq!(project_onto([1.0, -1.0, 5.0], [1.0, 1.0, 0.0]), [0.0; 3]);
    }

    /// 0x0076EA20: a pointing away from b gives a negative factor, the result along -b.
    #[test]
    fn project_onto_keeps_the_sign_of_the_dot() {
        assert_eq!(project_onto([-3.0, -3.0, 0.0], [1.0, 1.0, 0.0]), [-3.0, -3.0, 0.0]);
    }

    /// 0x0076EA20: z is in the dot (0x0076EA3C..0x0076EA43) and in b.b (0x0076EA5C): a's z moves the result along a b with a z.
    #[test]
    fn project_onto_counts_the_z_in_both_sums() {
        assert_eq!(project_onto([0.0, 2.0, 4.0], [0.0, 1.0, 1.0]), [0.0, 3.0, 3.0]);
        assert_eq!(project_onto([0.0, 2.0, 0.0], [0.0, 1.0, 1.0]), [0.0, 1.0, 1.0]);
    }

    /// 0x0076EA20: no guard on b: a zero b is 0/0 at the FDIV (0x0076EA66), every component NaN.
    #[test]
    fn project_onto_a_zero_vector_is_nan() {
        assert!(project_onto([1.0, 2.0, 3.0], [0.0; 3]).iter().all(|c| c.is_nan()));
    }

    /// `Vector3::RotateAboutAxis` 0x0053DFA0: about a unit axis the vector turns by the angle, right-handed, its length
    /// kept.
    #[test]
    fn rotate_about_axis_turns_right_handed_about_a_unit_axis() {
        let quarter = std::f32::consts::FRAC_PI_2;
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6);
        assert!(near(
            rotate_about_axis([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], quarter),
            [0.0, 1.0, 0.0]
        ));
        assert!(near(
            rotate_about_axis([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], quarter),
            [0.0, 0.0, 1.0]
        ));
        assert!(near(
            rotate_about_axis([0.0, 0.0, 1.0], [0.0, 1.0, 0.0], quarter),
            [1.0, 0.0, 0.0]
        ));
        let v = [1.0, 2.0, 3.0];
        let axis = normalized([1.0, 1.0, 0.0]);
        let turned = rotate_about_axis(v, axis, 0.7);
        assert!((squared_length(turned) - squared_length(v)).abs() < 1e-4);
        // The axis's own part is kept.
        assert!((dot3(turned, axis) - dot3(v, axis)).abs() < 1e-5);
    }

    /// `Vector3::RotateAboutAxis` 0x0053DFA0: the axis as given; a zero axis leaves the diagonal `1 - (1 - cos)`, the
    /// vector scaled by the cosine.
    #[test]
    fn rotate_about_a_zero_axis_scales_by_the_cosine() {
        let angle = 1.0_f32;
        let t = (1.0 - f64::from(angle.cos())) as f32;
        let scale = (1.0 - f64::from(t)) as f32;
        let turned = rotate_about_axis([1.0, 2.0, 3.0], [0.0; 3], angle);
        for (got, v) in turned.iter().zip([1.0_f32, 2.0, 3.0]) {
            assert!((got - v * scale).abs() < 1e-6, "{turned:?}");
        }
    }
}

#[cfg(test)]
// The game's maths contracts, through core's public API. Each test is named for the exe function whose behaviour it holds.
mod maths_tests {
    use crate::animation::quat::Quat;

    use crate::math::angle::{
        DEGREES_PER_RADIAN, RADIANS_PER_DEGREE, degrees_to_radians, elevation, normalized, to_angle,
    };

    /// Vector3::Normalized 0x00451A30: a squared length of 1e-6 or less, zero included, gives (1, 0, 0) (0x00451A64).
    #[test]
    fn vector3_normalized_0x00451a30_gives_unit_x_below_1e_6() {
        assert_eq!(normalized([0.0; 3]), [1.0, 0.0, 0.0]);
        assert_eq!(normalized([0.0, 0.0, 5e-4]), [1.0, 0.0, 0.0]);
        assert_eq!(normalized([0.0, 3e-4, 0.0]), [1.0, 0.0, 0.0]);
    }

    /// Vector3::Normalized 0x00451A30: a longer vector is multiplied by the float reciprocal of its length (0x00451AB1).
    #[test]
    fn vector3_normalized_0x00451a30_scales_a_long_vector_by_the_reciprocal() {
        let k = 1.0 / 5.0_f32;
        assert_eq!(normalized([3.0, 4.0, 0.0]), [k * 3.0, k * 4.0, 0.0]);
        let n = normalized([0.0, 0.0, 0.01]);
        assert!((n[2] - 1.0).abs() < 1e-6);
    }

    /// Vector3::Elevation 0x004EE5A0: degrees by the double at 0x00AF0E50, atan2 of z over the float length of x and y.
    #[test]
    fn vector3_elevation_0x004ee5a0_is_in_degrees_by_the_exes_factor() {
        assert_eq!(elevation([1.0, 0.0, 0.0]), 0.0);
        assert!((elevation([1.0, 0.0, 1.0]) - 45.0).abs() < 1e-4);
        assert!((elevation([0.0, 3.0, -3.0]) + 45.0).abs() < 1e-4);
        let up = (f64::from(std::f64::consts::FRAC_PI_2 as f32) * DEGREES_PER_RADIAN) as f32;
        assert_eq!(elevation([0.0, 0.0, 1.0]), up);
    }

    /// Vector3::ToAngle 0x004EE570: the bearing atan2(-x, y) in degrees, 0 along +y, 90 along -x.
    #[test]
    fn vector3_to_angle_0x004ee570_is_the_bearing_in_degrees() {
        assert_eq!(to_angle([0.0, 1.0, 0.0]), 0.0);
        assert!((to_angle([-1.0, 0.0, 0.0]) - 90.0).abs() < 1e-4);
        assert!((to_angle([1.0, 0.0, 0.0]) + 90.0).abs() < 1e-4);
    }

    /// Quaternion::FromYawPitchRoll 0x004EE200: the degrees go to radians by the double at 0x00AF14C0, not pi / 180.
    #[test]
    fn quaternion_from_yaw_pitch_roll_0x004ee200_turns_degrees_by_the_exes_factor() {
        assert_eq!(degrees_to_radians(90.0), (90.0_f64 * RADIANS_PER_DEGREE) as f32);
        assert_ne!(degrees_to_radians(90.0), 90.0_f32.to_radians());
    }

    /// Quaternion::FromYawPitchRoll 0x004EE200: yaw about z, then pitch about x, then roll about y.
    #[test]
    fn quaternion_from_yaw_pitch_roll_0x004ee200_multiplies_yaw_pitch_roll() {
        let q = Quat::from_yaw_pitch_roll(30.0, 20.0, 10.0);
        let expected = Quat::from_rotation_z(degrees_to_radians(30.0))
            * Quat::from_rotation_x(degrees_to_radians(20.0))
            * Quat::from_rotation_y(degrees_to_radians(10.0));
        assert_eq!(q, expected);
        let ahead = Quat::from_yaw_pitch_roll(90.0, 0.0, 0.0).rotate([0.0, 1.0, 0.0]);
        assert!(
            (ahead[0] + 1.0).abs() < 1e-5,
            "+y turned 90 degrees about z points along -x"
        );
    }

    /// Quaternion::Normalize 0x0068CB00: a squared length under 1e-6 is the identity (0x0068CB63).
    #[test]
    fn quaternion_normalize_0x0068cb00_gives_the_identity_below_1e_6() {
        assert_eq!(Quat::from_xyzw(0.0, 0.0, 0.0, 0.0).normalize(), Quat::IDENTITY);
        assert_eq!(Quat::from_xyzw(0.0, 0.0, 5e-4, 0.0).normalize(), Quat::IDENTITY);
        let q = Quat::from_xyzw(1.0, 2.0, 3.0, 4.0).normalize();
        assert!((q.dot(q) - 1.0).abs() < 1e-6);
    }

    /// `Vector3::AngleBetween` (0x004D4C90, through `AngleBetweenRadians`): both vectors on the ground (z 0) and normalised,
    /// a vector too short for that being (1, 0, 0); the answer in degrees.
    #[test]
    fn vector3_angle_between_0x004d4c90_takes_both_on_the_ground() {
        use crate::math::angle::angle_between;
        /// Fixture: east, tilted well up.
        const EAST_UP: [f32; 3] = [1.0, 0.0, 5.0];
        /// Fixture: north, tilted well down.
        const NORTH_DOWN: [f32; 3] = [0.0, 1.0, -7.0];
        /// Fixture: a right angle in degrees, and the tolerance it is met to.
        const RIGHT: f32 = 90.0;
        /// Fixture: the tolerance.
        const NEAR: f32 = 1e-3;
        assert!((angle_between([0.0, 1.0, 0.0], EAST_UP) - RIGHT).abs() < NEAR);
        assert_eq!(angle_between([0.0, 1.0, 0.0], NORTH_DOWN), 0.0);
        assert_eq!(
            angle_between([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
            0.0,
            "straight up is (1, 0, 0) on the ground"
        );
    }
}
