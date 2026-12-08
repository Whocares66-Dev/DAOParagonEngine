use super::*;

/// The pose with this camera and nothing else.
fn camera(pitch: f32, distance: f32, x: f32, z: f32) -> Pose {
    Pose {
        pitch,
        distance,
        x,
        z,
        ..Pose::DEFAULT
    }
}

fn near(a: Vec3, b: Vec3) -> bool {
    (a - b).length_squared() < 1e-10
}

/// The camera stands ((s_cameraDistanceBias + distance) * 30) / s_fovDegrees off the head along +Y with no pitch
/// (0x007F3393-0x007F33B2): three times the row's distance.
#[test]
fn the_camera_stands_thirty_over_the_view_times_the_distance_off_the_head() {
    let d = ((f64::from(PORTRAIT_DISTANCE_BIAS) + 0.5) * PORTRAIT_DISTANCE_SCALE / f64::from(PORTRAIT_FOV)) as f32;
    assert_eq!(d, 1.5);
    let place = place_camera(&camera(0.0, 0.5, 0.0, 0.0), Some(Vec3::ZERO));
    assert!(near(place.eye, Vec3::new(0.0, d, 0.0)), "{:?}", place.eye);
}

/// The offset (0, D, 0) is turned by `FromYawPitchRoll(0, pitch, 0)`, a turn about X (0x007F33C5, 0x007F33D6).
#[test]
fn the_pitch_turns_the_offset_about_x() {
    let place = place_camera(&camera(30.0, 1.0, 0.0, 0.0), Some(Vec3::ZERO));
    let r = 30f32.to_radians();
    assert!(
        near(place.eye, Vec3::new(0.0, 3.0 * r.cos(), 3.0 * r.sin())),
        "{:?}",
        place.eye
    );
    let place = place_camera(&camera(-30.0, 1.0, 0.0, 0.0), Some(Vec3::ZERO));
    assert!(
        near(place.eye, Vec3::new(0.0, 3.0 * r.cos(), -3.0 * r.sin())),
        "{:?}",
        place.eye
    );
}

/// The camera looks back along the offset at the head: the turn it is handed, conjugated back, takes -Z to -offset
/// and +Y to its axes' Z, the camera's up (0x007F3417-0x007F353C).
#[test]
fn the_camera_looks_back_at_the_head_with_its_up_square_to_the_look() {
    let pitch = 20.0;
    let place = place_camera(&camera(pitch, 1.0, 0.0, 0.0), Some(Vec3::ZERO));
    let turn = place.view.conjugate();
    let look = turn.rotate(-Vec3::Z);
    assert!(near(look, (-place.eye).normalized()), "{look:?}");
    let up = turn.rotate(Vec3::Y);
    let r = f32::to_radians(pitch);
    assert!(near(up, Vec3::new(0.0, -r.sin(), r.cos())), "{up:?}");
    assert!(look.dot(up).abs() < 1e-6);
}

/// The view handed over is the conjugate (0x007F353C) of the axes times `FromYawPitchRoll(0, 90, 0)` (0x007F350D).
#[test]
fn the_view_is_the_conjugate_of_the_axes_turned_a_quarter_about_x() {
    let place = place_camera(&camera(0.0, 1.0, 0.0, 0.0), Some(Vec3::ZERO));
    let axes = Quat::from_yaw_pitch_roll(180.0, 0.0, 0.0);
    let expected = (axes * Quat::from_yaw_pitch_roll(0.0, 90.0, 0.0)).conjugate();
    let same = |a: Quat, b: Quat| a.dot(b).abs() > 1.0 - 1e-6;
    assert!(same(place.view, expected), "{:?}", place.view);
}

/// The head's place is added to the eye last (0x007F35F9-0x007F3632): it moves the eye whole and leaves the turn
/// alone.
#[test]
fn the_heads_place_is_added_to_the_eye() {
    let head = Vec3::new(1.0, 2.0, 3.0);
    let pose = camera(30.0, 1.0, 0.2, 0.1);
    let at_head = place_camera(&pose, Some(head));
    let at_origin = place_camera(&pose, Some(Vec3::ZERO));
    assert!(near(at_head.eye - at_origin.eye, head), "{:?}", at_head.eye);
    assert_eq!(at_head.view, at_origin.view);
}

/// A figure with no head node: `HeadTransform` (0x006A1EF0) writes nothing, and the head's place stays the origin
/// PlaceCamera set (0x007F356C-0x007F357C).
#[test]
fn a_figure_with_no_head_node_is_framed_from_its_origin() {
    let pose = camera(30.0, 1.0, 0.2, 0.1);
    assert_eq!(place_camera(&pose, None), place_camera(&pose, Some(Vec3::ZERO)));
    let place = place_camera(&camera(0.0, 1.0, 0.0, 0.0), None);
    assert!(near(place.eye, Vec3::new(0.0, 3.0, 0.0)), "{:?}", place.eye);
}

/// The X adjust moves the eye along the camera's own right (its axes' X, normalised), the Z adjust along its up
/// (its axes' Z) (0x007F3429-0x007F34E7). Facing back along -Y, its right is -X.
#[test]
fn the_adjusts_move_the_eye_along_the_cameras_right_and_up() {
    let place = place_camera(&camera(0.0, 1.0, 0.2, 0.1), Some(Vec3::ZERO));
    assert!(near(place.eye, Vec3::new(-0.2, 3.0, 0.1)), "{:?}", place.eye);
    let pitched = place_camera(&camera(30.0, 1.0, 0.0, 0.1), Some(Vec3::ZERO));
    let unmoved = place_camera(&camera(30.0, 1.0, 0.0, 0.0), Some(Vec3::ZERO));
    let r = 30f32.to_radians();
    assert!(
        near(pitched.eye - unmoved.eye, Vec3::new(0.0, -0.1 * r.sin(), 0.1 * r.cos())),
        "the up adjust follows the pitched up"
    );
}

/// The figure faces (sin(-r), cos(-r), 0) for the rotation r in degrees (0x007F3580-0x007F35CD): its bearing is r.
#[test]
fn the_figure_faces_the_rotation_turned_the_other_way() {
    assert!(near(figure_facing(0.0), Vec3::Y));
    assert!(near(figure_facing(90.0), Vec3::new(-1.0, 0.0, 0.0)));
    let r = 23.5f32.to_radians();
    assert!(near(figure_facing(23.5), Vec3::new(-r.sin(), r.cos(), 0.0)));
    assert!((figure_facing(23.5).to_angle() - 23.5).abs() < 1e-4);
}

/// The camera's planes are 0.15 and 40 (0x007F36DC-0x007F36F7).
#[test]
fn the_portrait_camera_has_near_0_15_and_far_40() {
    assert_eq!((PORTRAIT_NEAR, PORTRAIT_FAR), (0.15, 40.0));
}

/// The camera's view is s_fovDegrees (0x00C11C4C), 10 degrees (0x007F36A6-0x007F36D7), the view also the divisor of
/// the distance.
#[test]
fn the_portrait_camera_has_ten_degrees_of_view() {
    assert_eq!(PORTRAIT_FOV, 10.0);
    let a = place_camera(&camera(0.0, 1.0, 0.0, 0.0), Some(Vec3::ZERO));
    assert!(near(
        a.eye,
        Vec3::new(0.0, (PORTRAIT_DISTANCE_SCALE / f64::from(PORTRAIT_FOV)) as f32, 0.0)
    ));
}
