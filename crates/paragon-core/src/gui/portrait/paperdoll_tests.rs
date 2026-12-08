use super::*;

/// `UpdateCamera` (0x007B38A0) makes the view radians by the double at 0x00AF14C0 (0x007B3CB5) and halves it: the
/// distance is the half height over that tangent, times the fit margin.
#[test]
fn the_fit_distance_is_the_half_height_over_the_half_views_tangent_times_the_margin() {
    let half_view = (f64::from(FOV) * crate::math::angle::RADIANS_PER_DEGREE * 0.5).tan() as f32;
    let d = fit_distance(1.0, FOV);
    assert!((d - FIT_MARGIN / half_view).abs() < 1e-5, "{d}");
    assert_eq!(framing(2.0, false, false).distance, fit_distance(1.1, FOV));
}

/// `UpdateCamera` 0x007B38A0: the camera stands back by half the subject over the tangent of half the field of
/// view, times the fit.
#[test]
fn the_distance_fits_half_the_subject_in_half_the_view() {
    let f = framing(DEFAULT_APPEARANCE_HEIGHT, false, false);
    assert_eq!(f.half, DEFAULT_APPEARANCE_HEIGHT * SUBJECT_SCALE * 0.5);
    // Half the view's angle seen from the distance spans half the subject over the fit.
    assert!(((FOV.to_radians() * 0.5).tan() * f.distance - f.half * FIT_MARGIN).abs() < TOLERANCE);
    assert_eq!(f.offset, 0.0);
}

/// Shale and appearance type 0xE have subject heights of their own, and Shale's look point is lowered.
#[test]
fn shale_and_the_tall_type_take_their_own_subjects() {
    let shale = framing(DEFAULT_APPEARANCE_HEIGHT, true, false);
    assert_eq!((shale.half, shale.offset), (SHALE_SUBJECT_HEIGHT * 0.5, SHALE_OFFSET));
    let tall = framing(DEFAULT_APPEARANCE_HEIGHT, false, true);
    assert_eq!((tall.half, tall.offset), (TYPE_E_SUBJECT_HEIGHT * 0.5, 0.0));
    assert!(tall.distance > shale.distance);
}

/// `UpdateCamera` 0x007B38A0 in mode 0 hands the scene's camera 0.1 and 200 as its near and far planes (0x007B41A8:
/// the floats 0x3DCCCCCD and 0x43480000), and a 40 degree view outside creation (0x007B3920).
#[test]
fn update_camera_0x007b38a0_gives_the_scene_camera_its_near_and_far_planes() {
    assert_eq!(NEAR.to_bits(), 0x3DCC_CCCD);
    assert_eq!(FAR.to_bits(), 0x4348_0000);
    assert_eq!(FOV, 40.0);
}

/// Fixture: how far a float round trip may be from its value.
const TOLERANCE: f32 = f32::EPSILON * 64.0;
