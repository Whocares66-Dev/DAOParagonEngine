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
    let aspect = 270.0 / 459.0;
    for (height, shale, tall, half, offset, distance) in [
        (DEFAULT_APPEARANCE_HEIGHT, false, false, 0.99, 0.0, 2.992_005_3),
        (2.0, false, false, 1.1, 0.0, 3.324_450_5),
        (DEFAULT_APPEARANCE_HEIGHT, true, false, 1.05, -0.1, 3.173_339),
        (DEFAULT_APPEARANCE_HEIGHT, false, true, 1.9, 0.0, 5.742_232_3),
        (DEFAULT_APPEARANCE_HEIGHT, true, true, 1.05, -0.1, 3.173_339),
    ] {
        let f = framing(height, shale, tall, 0.0, 0.0, false, aspect);
        assert_eq!((f.half, f.offset), (half, offset), "{f:?}");
        assert!((f.distance - distance).abs() < 1e-6, "{f:?}");
    }
}

/// UpdateCamera (0x007B38A0) adds half the model bounding-box depth and, for `apr_base.ModelRace == "C"`, raises the
/// distance to fit the horizontal `xy` diagonal `width` plus `width * 0.4`. Shipped Dog (`apr_base` rows 34/35:
/// `Height = 1.338`, `c_doga_0.mmh` `depth = 1.4574`, `width = 1.5662`, `aspect = 270 / 459`) frames at ~4.387 m;
/// part-assembled humanoids (`depth = 0, width = 0, race_c = false`) and Shale / type `0xE` stay unchanged.
#[test]
fn framing_applies_box_depth_and_race_c_width_fit_for_dog() {
    let aspect = 270.0 / 459.0;
    let dog = framing(1.338, false, false, 1.4574, 1.5662, true, aspect);
    assert!((dog.half - 0.7359).abs() < 1e-6, "{dog:?}");
    assert_eq!(dog.offset, 0.0);
    assert!(
        (dog.distance - 4.386_582).abs() < 1e-4,
        "expected Dog to frame at ~4.387 m, got {}",
        dog.distance
    );

    // Non-"C" whole model adds depth * 0.5 without the horizontal width fit.
    let non_race_c = framing(1.338, false, false, 1.4574, 1.5662, false, aspect);
    let expected_depth_only = fit_distance(0.7359, FOV) + 1.4574 * 0.5;
    assert!(
        (non_race_c.distance - expected_depth_only).abs() < 1e-6,
        "{non_race_c:?}"
    );

    // Part-assembled humanoid with zero box extents stays unchanged.
    let humanoid = framing(DEFAULT_APPEARANCE_HEIGHT, false, false, 0.0, 0.0, false, aspect);
    assert!((humanoid.distance - 2.992_005_3).abs() < 1e-6, "{humanoid:?}");

    // Shale and appearance 0xE use their fixed subject heights without box extents.
    let shale = framing(1.338, true, false, 1.4574, 1.5662, true, aspect);
    assert!((shale.distance - 3.173_339).abs() < 1e-6, "{shale:?}");
    let type_e = framing(1.338, false, true, 1.4574, 1.5662, true, aspect);
    assert!((type_e.distance - 5.742_232_3).abs() < 1e-6, "{type_e:?}");
}

/// `UpdateCamera` 0x007B38A0 in mode 0 hands the scene's camera 0.1 and 200 as its near and far planes (0x007B41A8:
/// the floats 0x3DCCCCCD and 0x43480000), and a 40 degree view outside creation (0x007B3920).
#[test]
fn update_camera_0x007b38a0_gives_the_scene_camera_its_near_and_far_planes() {
    assert_eq!(NEAR.to_bits(), 0x3DCC_CCCD);
    assert_eq!(FAR.to_bits(), 0x4348_0000);
    assert_eq!(FOV, 40.0);
}
