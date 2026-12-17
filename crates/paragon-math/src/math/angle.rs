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
mod tests {
    use super::*;

    /// The wrapped angle is the same direction, inside the range, and one already inside is not touched; the range's
    /// own ends stay where they are (0x004EDD70 tests `<` and `>`).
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

    /// 0x004EDD82 and 0x004EDDBB: an angle inside the range skips both loops and comes back to the bit.
    #[test]
    fn wrap_0x004edd70_leaves_an_angle_inside_the_range_to_the_bit() {
        for a in [-179.99f32, -0.0, 0.1, 123.456_79, 179.999_98] {
            assert_eq!(wrap_degrees(a, -HALF_TURN, HALF_TURN).to_bits(), a.to_bits());
        }
        for a in [0.0f32, 0.000_1, 270.5, 359.999_97] {
            assert_eq!(wrap_degrees(a, 0.0, 360.0).to_bits(), a.to_bits());
        }
    }

    /// The add loop runs only on `angle < min` (TEST AH,0x41 at 0x004EDD82) and the subtract loop only on `angle > max`
    /// (TEST AH,0x5 at 0x004EDDB8): the range's own ends stay.
    #[test]
    fn wrap_0x004edd70_keeps_the_ends_of_the_range() {
        assert_eq!(wrap_degrees(-HALF_TURN, -HALF_TURN, HALF_TURN), -HALF_TURN);
        assert_eq!(wrap_degrees(HALF_TURN, -HALF_TURN, HALF_TURN), HALF_TURN);
        assert_eq!(wrap_degrees(0.0, 0.0, 360.0), 0.0);
        assert_eq!(wrap_degrees(360.0, 0.0, 360.0), 360.0);
        // One turn past an end lands on that end, not the other.
        assert_eq!(wrap_degrees(-540.0, -HALF_TURN, HALF_TURN), -HALF_TURN);
        assert_eq!(wrap_degrees(540.0, -HALF_TURN, HALF_TURN), HALF_TURN);
        assert_eq!(wrap_degrees(720.0, 0.0, 360.0), 360.0);
        assert_eq!(wrap_degrees(-360.0, 0.0, 360.0), 0.0);
    }

    /// The loop at 0x004EDD91..0x004EDDA2 adds whole turns until the angle is no longer below `min`.
    #[test]
    fn wrap_0x004edd70_raises_an_angle_below_the_range_by_whole_turns() {
        assert_eq!(wrap_degrees(-190.0, -HALF_TURN, HALF_TURN), 170.0);
        assert_eq!(wrap_degrees(-725.0, 0.0, 360.0), 355.0);
        assert_eq!(wrap_degrees(-1090.0, -HALF_TURN, HALF_TURN), -10.0);
        assert_eq!(wrap_degrees(-90.0, 0.0, 360.0), 270.0);
    }

    /// The loop at 0x004EDDC2..0x004EDDD7 takes whole turns off until the angle is no longer above `max`.
    #[test]
    fn wrap_0x004edd70_lowers_an_angle_above_the_range_by_whole_turns() {
        assert_eq!(wrap_degrees(190.0, -HALF_TURN, HALF_TURN), -170.0);
        assert_eq!(wrap_degrees(450.0, 0.0, 360.0), 90.0);
        assert_eq!(wrap_degrees(1090.0, -HALF_TURN, HALF_TURN), 10.0);
        assert_eq!(wrap_degrees(340.0, -HALF_TURN, HALF_TURN), -20.0);
    }

    /// Each step is stored as a float (0x004EDD93, 0x004EDDC8): -0.000001 plus 360 rounds to 360 itself, which is not
    /// above 360, so the answer is 360 and not 359.999999.
    #[test]
    fn wrap_0x004edd70_rounds_each_turn_to_a_float() {
        assert_eq!(wrap_degrees(-1.0e-6, 0.0, 360.0), 360.0);
        assert_eq!(wrap_degrees(-1.0e-6, 0.0, 360.0).to_bits(), 360.0f32.to_bits());
    }

    /// `Quaternion::FromYawPitchRoll` 0x004EE200: 90 degrees is 90 times the double at 0x00AF14C0 (0.01745328) radians,
    /// rounded to a float, not pi / 2.
    #[test]
    fn degrees_turn_to_radians_by_the_exes_factor() {
        assert_eq!(degrees_to_radians(90.0), (90.0_f64 * RADIANS_PER_DEGREE) as f32);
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
