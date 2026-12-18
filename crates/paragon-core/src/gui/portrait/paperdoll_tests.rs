use super::*;

/// UpdateCamera (0x007B38A0, 0x007B3CB5–0x007B3CE5) uses a 1.1 fit margin.
/// At 90 degrees the half-view is 45 degrees, so the distance is just the half-height plus 10%.
#[test]
fn fit_distance_uses_the_given_view_and_margin() {
    for (half, fov, expected) in [(1.0, 40.0, 3.022_227_5), (1.1, 40.0, 3.324_450_5), (2.0, 90.0, 2.2)] {
        let distance = fit_distance(half, fov);
        assert!((distance - expected).abs() < 1e-5, "{half}, {fov}: {distance}");
    }
}

/// UpdateCamera (0x007B38A0) outside creation. Half-heights and offsets come from the
/// subject branches. Distances use the exe's 40 degree view and 0.017453279346 radians per degree.
#[test]
fn framing_fits_the_appearance_or_the_special_subject() {
    for (height, shale, tall, half, offset, distance) in [
        (DEFAULT_APPEARANCE_HEIGHT, false, false, 0.99, 0.0, 2.992_005_3),
        (2.0, false, false, 1.1, 0.0, 3.324_450_5),
        (DEFAULT_APPEARANCE_HEIGHT, true, false, 1.05, -0.1, 3.173_339),
        (DEFAULT_APPEARANCE_HEIGHT, false, true, 1.9, 0.0, 5.742_232_3),
        (DEFAULT_APPEARANCE_HEIGHT, true, true, 1.05, -0.1, 3.173_339),
    ] {
        let f = framing(height, shale, tall, None, None, 270.0 / 459.0);
        assert_eq!((f.half, f.offset), (half, offset), "{f:?}");
        assert!((f.distance - distance).abs() < 1e-6, "{f:?}");
    }
}

/// The Fade mouse's c_rata_0 bounds are much longer than the 0.5 m height from apr_base.
#[test]
fn book_camera_fits_depth_and_the_creature_diagonal() {
    let bounds = ObjectBounds::instantiate(
        [
            [-0.138477, -1.03714, -0.000277, 1.0],
            [0.138477, 0.408912, 0.326828, 1.0],
        ],
        [],
    );
    let fit = |race| framing(0.5, false, false, Some(&bounds), Some(race), 270.0 / 459.0);
    assert!((fit("H").distance - 1.554139).abs() < 1e-5);
    assert!((fit("C").distance - 4.123647).abs() < 1e-5);
}

/// `UpdateCamera` 0x007B38A0 in mode 0 hands the scene's camera 0.1 and 200 as its near and far planes (0x007B41A8:
/// the floats 0x3DCCCCCD and 0x43480000), and a 40 degree view outside creation (0x007B3920).
#[test]
fn update_camera_0x007b38a0_gives_the_scene_camera_its_near_and_far_planes() {
    assert_eq!(NEAR.to_bits(), 0x3DCC_CCCD);
    assert_eq!(FAR.to_bits(), 0x4348_0000);
    assert_eq!(FOV, 40.0);
}
