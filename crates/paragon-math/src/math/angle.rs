//! The angles' own rules: the wrap into a range and the doubles the exe turns degrees and radians by.

/// The half turn callers bring an angle into with [`wrap_degrees`], from its negative to it: the float -180 at
/// 0x00B10810 and its positive twin, as `CameraRig::GetYawDegrees` passes them (0x006C21E4).
pub const HALF_TURN: f32 = 180.0;

/// `Angle::Wrap` (0x004EDD70): an angle in degrees brought into [`min`, `max`] by adding or taking off whole turns of
/// 360 one at a time, so an angle already inside is untouched, to the bit, and the ends themselves stay (-180 is -180,
/// not 180). The steering, turning and look-at callers pass -180 and 180. Improvement over the exe (A25): a value that
/// is not finite is answered as it is, and a huge one is reduced first (the exe's loops would never end).
pub fn wrap_degrees(mut angle: f32, min: f32, max: f32) -> f32 {
    if !angle.is_finite() || !min.is_finite() || !max.is_finite() || max - min < 360.0 {
        return angle;
    }
    // Improvement over the exe: a turn count too large for single steps to move the value would spin, so whole turns
    // are taken off at once, keeping the sign (`%` is exact): the side the loops then reach an end from is the exe's.
    if angle.abs() > 1.0e6 {
        angle %= 360.0;
    }
    while angle < min {
        angle += 360.0;
    }
    while angle > max {
        angle -= 360.0;
    }
    angle
}

/// The double at 0x00AF14C0 (bytes `00 00 00 C0 45 DF 91 3F`) the exe turns degrees to radians by (`FromYawPitchRoll`
/// 0x004EE200, `PartConfig::Load` 0x007F5C40): a float widened, not pi / 180.
/// `f64` for now only because paragon-core, -audio and -pathfinding still read it as one; math reads it `as f32`.
pub const RADIANS_PER_DEGREE: f64 = 0.017_453_279_346_227_646;

/// The double at 0x00AF0E50 (bytes `00 00 00 A0 DD A5 4C 40`, a float widened) `Vector3::Elevation` turns radians to
/// degrees by.
/// `f64` for now only because paragon-core, -audio and -pathfinding still read it as one; math reads it `as f32`.
pub const DEGREES_PER_RADIAN: f64 = 57.295_825_958_251_95;

/// An angle in degrees turned to radians as `Quaternion::FromYawPitchRoll` (0x004EE200) does: times
/// [`RADIANS_PER_DEGREE`].
pub fn degrees_to_radians(degrees: f32) -> f32 {
    degrees * RADIANS_PER_DEGREE as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x004EDD70 uses strict comparisons, so an endpoint stays on its own side even
    /// after whole turns. Each step rounds to f32, including -1e-6 + 360.
    #[test]
    fn wrap_preserves_in_range_bits_and_both_endpoints() {
        for (a, expected) in [
            (-1090.0, -10.0_f32),
            (-725.0, -5.0),
            (-540.0, -180.0),
            (-190.0, 170.0),
            (-181.0, 179.0),
            (-180.0, -180.0),
            (-179.99, -179.99),
            (-0.0, -0.0),
            (0.0, 0.0),
            (0.1, 0.1),
            (37.25, 37.25),
            (90.0, 90.0),
            (123.456_79, 123.456_79),
            (179.5, 179.5),
            (179.999_98, 179.999_98),
            (180.0, 180.0),
            (181.0, -179.0),
            (190.0, -170.0),
            (340.0, -20.0),
            (360.0, 0.0),
            (540.0, 180.0),
            (1000.0, -80.0),
            (1090.0, 10.0),
        ] {
            assert_eq!(wrap_degrees(a, -180.0, 180.0).to_bits(), expected.to_bits(), "{a}");
        }
        for (a, expected) in [
            (-725.0, 355.0_f32),
            (-360.0, 0.0),
            (-90.0, 270.0),
            (-1e-6, 360.0),
            (0.0, 0.0),
            (0.000_1, 0.000_1),
            (270.5, 270.5),
            (359.999_97, 359.999_97),
            (360.0, 360.0),
            (450.0, 90.0),
            (720.0, 360.0),
        ] {
            assert_eq!(wrap_degrees(a, 0.0, 360.0).to_bits(), expected.to_bits(), "{a}");
        }
    }

    /// `Quaternion::FromYawPitchRoll` 0x004EE200: 90 degrees is 90 times the double at 0x00AF14C0 (0.01745328) radians,
    /// rounded to a float, not pi / 2.
    #[test]
    fn degrees_turn_to_radians_by_the_exes_factor() {
        assert_eq!(degrees_to_radians(90.0).to_bits(), 0x3FC9_0FD1);
        assert_ne!(degrees_to_radians(90.0), 90.0_f32.to_radians());
        assert_eq!(degrees_to_radians(0.0), 0.0);
    }

    /// An unordered compare skips the add loop (JNZ at 0x004EDD8B) and returns before the subtract loop (JNP at
    /// 0x004EDDBB).
    #[test]
    fn wrap_0x004edd70_answers_nan_as_nan() {
        assert!(wrap_degrees(f32::NAN, -HALF_TURN, HALF_TURN).is_nan());
        assert!(wrap_degrees(f32::NAN, 0.0, 360.0).is_nan());
    }

    /// Improvement over the exe (A25): an infinite angle, or one so large a single turn no longer moves it, would spin
    /// Angle::Wrap 0x004EDD70's loops forever; here the first comes back as it is and the second is wrapped.
    #[test]
    fn wrap_0x004edd70_terminates_on_infinite_and_huge_angles() {
        assert_eq!(wrap_degrees(f32::INFINITY, -HALF_TURN, HALF_TURN), f32::INFINITY);
        assert_eq!(
            wrap_degrees(f32::NEG_INFINITY, -HALF_TURN, HALF_TURN),
            f32::NEG_INFINITY
        );
        for huge in [1.0e30_f32, -1.0e30, f32::MAX, f32::MIN] {
            let wrapped = wrap_degrees(huge, -HALF_TURN, HALF_TURN);
            assert!((-HALF_TURN..=HALF_TURN).contains(&wrapped), "{huge}: {wrapped}");
        }
    }

    /// Angle::Wrap 0x004EDD70 adds turns to the inclusive lower endpoint, even above a million degrees.
    #[test]
    fn geometry_proof_negative_half_turns_stop_at_the_lower_endpoint() {
        assert_eq!(wrap_degrees(-1_080_180.0, -180.0, 180.0), -180.0);
    }
}
