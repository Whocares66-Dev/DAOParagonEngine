use super::{AreaMap, camera_orientation};
use std::f32::consts::{FRAC_PI_2, PI};

fn map() -> AreaMap {
    AreaMap {
        left: 100.0,
        right: 300.0,
        bottom: 50.0,
        top: 250.0,
        width: 1.0,
        height: 1.0,
        pixels: (400.0, 400.0),
        ..Default::default()
    }
}

/// WorldToMapPosition (0x0060CA10) scales each axis by its own pixel count. Y grows downwards,
/// and points outside the rectangle continue past the edges of the picture.
#[test]
fn world_to_map_position_uses_the_top_left_origin_without_clamping() {
    for (pixels, (x, y), expected) in [
        ((400.0, 900.0), (100.0, 150.0), (0.0, 450.0)),
        ((400.0, 900.0), (300.0, 150.0), (400.0, 450.0)),
        ((400.0, 900.0), (150.0, 150.0), (100.0, 450.0)),
        ((900.0, 400.0), (200.0, 250.0), (450.0, 0.0)),
        ((900.0, 400.0), (200.0, 50.0), (450.0, 400.0)),
        ((900.0, 400.0), (200.0, 200.0), (450.0, 100.0)),
        ((400.0, 400.0), (-100.0, 450.0), (-400.0, -400.0)),
        ((400.0, 400.0), (500.0, -150.0), (800.0, 800.0)),
    ] {
        let m = AreaMap { pixels, ..map() };
        assert_eq!(m.world_to_map_position(x, y), expected, "{pixels:?} at {x}, {y}");
    }
}

/// FSTP float at 0x0060CAB1 and 0x0060CAD1: the fraction is a float before the size multiplies it. 1/3 as a float
/// times 5 is the float above 5/3, where 5/3 itself rounds to the float below.
#[test]
fn the_fraction_is_rounded_to_a_float_before_the_size() {
    let m = AreaMap {
        left: 0.0,
        right: 3.0,
        top: 0.0,
        bottom: 3.0,
        pixels: (5.0, 5.0),
        ..map()
    };
    let (x, y) = m.world_to_map_position(1.0, 1.0);
    assert_eq!((x, y), (1.666_666_7, 1.666_666_7));
}

/// The camera icon turns by the way the camera looks (read in the running game: looking along -x gives 90, along +x
/// -90, along +y 0). The explore camera's yaw is the way from the pivot to the camera, so looking along +y is a yaw
/// of -90 degrees.
#[test]
fn the_camera_icon_turns_with_the_way_the_camera_looks() {
    // Camera at -y of the pivot looks along +y.
    assert!(camera_orientation(-FRAC_PI_2).abs() < 1e-3);
    // Camera at +x looks along -x.
    assert!((camera_orientation(0.0) - 90.0).abs() < 1e-3);
    // Camera at -x looks along +x.
    assert!((camera_orientation(PI) + 90.0).abs() < 1e-3);
    // Camera at +y looks along -y: atan2's end.
    assert!((camera_orientation(FRAC_PI_2).abs() - 180.0).abs() < 1e-3);
}

/// `GameModeExplore::UpdateCamera` (0x0070B6C0, at 0x0070B750) publishes `Quaternion::Yaw` (0x004EE310) of the
/// rig's orientation, in degrees. The rig turns +y onto the way the camera looks, from the camera to the pivot. The
/// icon's turn is that quaternion's yaw for every yaw of the explore camera.
#[test]
fn update_camera_0x0070b6c0_the_orientation_is_the_rigs_quaternion_yaw() {
    use crate::math::Quat;
    for yaw in [-3.0_f32, -FRAC_PI_2, -0.5, 0.0, 0.7, 2.0, 3.0] {
        // The turn about z that puts +y on (-cos yaw, -sin yaw), the way from the camera to the pivot.
        let rig = Quat::from_rotation_z(yaw + FRAC_PI_2);
        let want = rig.yaw();
        let got = camera_orientation(yaw);
        let diff = (got - want).rem_euclid(360.0);
        assert!(diff.min(360.0 - diff) < 1e-2, "{yaw}: {got} {want}");
    }
}
