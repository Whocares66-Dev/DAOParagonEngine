use super::*;
use crate::shadow_partition::{NEAR_MARGIN, build_light_space_hull};

const LEVEL_AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];

/// Fixture: a camera at (1, 2, 3) looking along +y, its right +x (so up is +z), a field of view whose half tangent
/// is 0.5, and an aspect of 2.
fn view_camera() -> ViewCamera {
    ViewCamera {
        position: Vec3::new(1.0, 2.0, 3.0),
        forward: Vec3::Y,
        right: Vec3::X,
        fov: 2.0 * 0.5f32.atan(),
        aspect: 2.0,
    }
}

fn near_enough(a: Vec3, b: Vec3) -> bool {
    (a - b).length() < 1e-4
}

fn assert_corners(got: &[Vec3], expected: &[Vec3]) {
    for (i, (g, e)) in got.iter().zip(expected).enumerate() {
        assert!(near_enough(*g, *e), "corner {i}: {g:?} against {e:?}");
    }
}

/// BuildFrustum 0x00451DB0 (0x00451EDF to 0x0045206C): the near corners are on the plane `near` along forward,
/// tan(fov / 2) x near up and down and that times the aspect across: top left, top right, bottom right, bottom
/// left. 0x00452073 to 0x004521F1: the far corners follow the near ones, the same way at `far`.
#[test]
fn build_frustum_0x00451db0_puts_the_corners_at_near_and_far_along_forward() {
    let slice = build_frustum(&view_camera(), 2.0, 10.0);
    // Near: centre (1, 4, 3); half height 1, half width 2. Far: centre (1, 12, 3); half height 5, half width 10.
    let corner = |x, y, z| Vec3::new(x, y, z);
    let near = [
        corner(-1.0, 4.0, 4.0),
        corner(3.0, 4.0, 4.0),
        corner(3.0, 4.0, 2.0),
        corner(-1.0, 4.0, 2.0),
    ];
    let far = [
        corner(-9.0, 12.0, 8.0),
        corner(11.0, 12.0, 8.0),
        corner(11.0, 12.0, -2.0),
        corner(-9.0, 12.0, -2.0),
    ];
    assert_corners(&slice.corners[..4], &near);
    assert_corners(&slice.corners[4..], &far);
}

/// 0x00451E8B to 0x00451EDB: up is right x forward, not made unit; the camera's own up is never asked. A right of
/// length 2 doubles both the height and the width, and a right turned over turns the slice over.
#[test]
fn build_frustum_0x00451db0_takes_up_as_right_cross_forward_unnormalised() {
    let first_corner = |right| build_frustum(&ViewCamera { right, ..view_camera() }, 2.0, 10.0).corners[0];
    // up = (2, 0, 0) x (0, 1, 0) = (0, 0, 2): half height 2, half width 2 x 2 x 1 = 4.
    let long = first_corner(Vec3::new(2.0, 0.0, 0.0));
    assert!(near_enough(long, Vec3::new(-3.0, 4.0, 5.0)), "{long:?}");
    // up = -z: the first corner is below and on +x.
    let flipped = first_corner(-Vec3::X);
    assert!(near_enough(flipped, Vec3::new(3.0, 4.0, 2.0)), "{flipped:?}");
}

/// 0x00451E49 to 0x00451E69: the half width is the half height times the aspect ratio exactly, with no aspect
/// correction, at any field of view.
#[test]
fn build_frustum_0x00451db0_widens_by_the_aspect_alone() {
    for (fov, aspect) in [(0.5f32, 1.0f32), (1.0, 16.0 / 9.0), (1.4, 0.75)] {
        let camera = ViewCamera {
            fov,
            aspect,
            ..view_camera()
        };
        let slice = build_frustum(&camera, 3.0, 7.0);
        for plane in [&slice.corners[..4], &slice.corners[4..]] {
            let width = (plane[1] - plane[0]).length();
            let height = (plane[0] - plane[3]).length();
            assert!((width / height - aspect).abs() < 1e-5, "{fov} {aspect}");
            let distance = (plane[0] - camera.position).dot(camera.forward);
            assert!((height * 0.5 - distance * (fov * 0.5).tan()).abs() < 1e-4);
        }
    }
}

/// 0x00452278 to 0x004522CB: the centre (+0x690) is the place plus near + (far - near) x 0.5 along forward.
#[test]
fn build_frustum_0x00451db0_puts_the_centre_halfway_between_the_planes() {
    let slice = build_frustum(&view_camera(), 2.0, 10.0);
    assert!(
        near_enough(slice.centre, Vec3::new(1.0, 8.0, 3.0)),
        "{:?}",
        slice.centre
    );
    let near_mid = slice.corners[..4].iter().fold(Vec3::ZERO, |s, &c| s + c) * 0.25;
    let far_mid = slice.corners[4..].iter().fold(Vec3::ZERO, |s, &c| s + c) * 0.25;
    assert!(near_enough(slice.centre, (near_mid + far_mid) * 0.5));
}

/// 0x00451EBB and 0x00452284: the place is only an offset; moving it moves every corner and the centre alike.
#[test]
fn build_frustum_0x00451db0_moves_with_the_cameras_place() {
    let at = build_frustum(&view_camera(), 2.0, 10.0);
    let shift = Vec3::new(-5.0, 7.0, 0.5);
    let moved = ViewCamera {
        position: view_camera().position + shift,
        ..view_camera()
    };
    let there = build_frustum(&moved, 2.0, 10.0);
    assert_corners(&there.corners, &at.corners.map(|c| c + shift));
    assert!(near_enough(there.centre, at.centre + shift));
}

/// 0x00451E22, 0x00451E57, 0x00452073: the planes are the slice's near and far (+0xC0, +0xC4), as given.
#[test]
fn build_frustum_0x00451db0_takes_the_slices_near_and_far() {
    let camera = view_camera();
    for (near, far) in [(10.0, 30.0), (0.5, 10.0)] {
        let slice = build_frustum(&camera, near, far);
        for (i, c) in slice.corners.iter().enumerate() {
            let plane = if i < 4 { near } else { far };
            assert!(((*c - camera.position).dot(camera.forward) - plane).abs() < 1e-4);
        }
    }
}

/// BeginFrame 0x00453710: BuildFrustum's corners are BuildLightSpaceHull's (0x00453680); in the level's own frame
/// the hull is their box, the far plane's width and height bounding it.
#[test]
fn begin_frame_0x00453710_builds_the_hull_from_the_frustums_corners() {
    let slice = build_frustum(&view_camera(), 2.0, 10.0);
    let (hull, margin) = build_light_space_hull(&LEVEL_AXES, &slice.corners);
    assert!(near_enough(hull.min, Vec3::new(-9.0, 4.0, -2.0)), "{hull:?}");
    assert!(near_enough(hull.max, Vec3::new(11.0, 12.0, 8.0)), "{hull:?}");
    assert!((margin - 10.0 * NEAR_MARGIN).abs() < 1e-3);
}

/// SetUpLightCamera 0x00452F90 reads the slice's centre (+0x690) and first far corner (+0x110): every far corner is
/// as far from the centre, so the light camera's reach does not hang on which one it is.
#[test]
fn build_frustum_0x00451db0_gives_far_corners_equally_far_from_the_centre() {
    let slice = build_frustum(&view_camera(), 2.0, 10.0);
    let first = (slice.corners[4] - slice.centre).length();
    for c in &slice.corners[5..] {
        assert!(((*c - slice.centre).length() - first).abs() < 1e-4);
    }
}

/// `GameModeCutscene::Update` (0x00692C60, 0x00692CCD): a running cut's focus room is the camera rig's place's, not
/// the controlled creature's.
#[test]
fn the_focus_follows_the_cuts_camera_rig() {
    let (creature, eye) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(40.0, 50.0, 60.0));
    assert_eq!(focus_place(creature, None), creature);
    assert_eq!(focus_place(creature, Some(eye)), eye);
}

/// 0x00452ABD: the way is made unit before anything else, so its length does not matter.
#[test]
fn the_way_is_made_unit_first() {
    let going = Vec3::new(0.1, 0.2, 1.0);
    let [_, _, toward] = set_light_direction(going);
    assert!((-toward - going.normalized()).length() < 1e-6, "{toward:?}");
    let [b, a, t] = set_light_direction(going * 7.0);
    let [b1, a1, t1] = set_light_direction(going);
    assert!((b - b1).length() < 1e-6 && (a - a1).length() < 1e-6 && (t - t1).length() < 1e-6);
}

/// 0x00452AF0: a way whose arc cosine of z is within [`STEEPEST`] is kept as it is, made unit only.
#[test]
fn a_way_within_the_limit_is_kept() {
    let going = Vec3::new(0.2, -0.3, 1.0).normalized();
    assert!(going.z.acos() < STEEPEST);
    let [_, _, toward] = set_light_direction(going);
    assert!((-toward - going).length() < 1e-6, "{toward:?}");
    // Just inside the limit on the other side of x.
    let just = Vec3::new((STEEPEST - 0.01).sin(), 0.0, (STEEPEST - 0.01).cos());
    let [_, _, toward] = set_light_direction(just);
    assert!((-toward - just.normalized()).length() < 1e-6, "{toward:?}");
}

/// 0x00452B58 to 0x00452B86: the second row is (1, 0, 0) x d made unit, (0, -d.z, d.y) normalised.
#[test]
fn the_second_row_is_x_cross_the_way() {
    let [_, a, toward] = set_light_direction(Vec3::new(0.3, -0.2, 0.9));
    let d = -toward;
    let expected = Vec3::new(0.0, -d.z, d.y).normalized();
    assert!((a - expected).length() < 1e-6, "{a:?} against {expected:?}");
}

/// 0x00452B8B to 0x00452BE0: the first row is d x the second, made unit.
#[test]
fn the_first_row_is_the_way_cross_the_second() {
    let [b, a, toward] = set_light_direction(Vec3::new(-0.4, 0.5, -0.7));
    let d = -toward;
    let expected = d.cross(a).normalized();
    assert!((b - expected).length() < 1e-6, "{b:?} against {expected:?}");
}

/// 0x00452BED to 0x00452C50: the rows are b, a and -d, each unit and each at right angles to the others.
#[test]
fn the_rows_are_orthonormal() {
    for going in [
        Vec3::new(0.3, -0.2, -0.9),
        Vec3::new(0.1, 0.1, 1.0),
        Vec3::new(-2.0, 3.0, -1.0),
    ] {
        let [b, a, toward] = set_light_direction(going);
        for r in [b, a, toward] {
            assert!((r.length() - 1.0).abs() < 1e-5, "{r:?}");
        }
        assert!(b.dot(a).abs() < 1e-5 && b.dot(toward).abs() < 1e-5 && a.dot(toward).abs() < 1e-5);
    }
    // Right-handed, and toward the sun for a sun going down.
    let [b, a, toward] = set_light_direction(Vec3::new(0.3, -0.2, -0.9));
    assert!((b.cross(a) - toward).length() < 1e-5);
    assert!(toward.z > 0.0);
}

/// 0x00452AF0 to 0x00452B1A: a way whose arc cosine of z is past [`STEEPEST`] has its z held to minus the limit's
/// cosine and is made unit again, so a low sun shines from steeper than it stands.
#[test]
fn a_low_sun_is_held_steeper() {
    // A sun 10 degrees above the horizon, going east: held to z = -cos 0.6 before normalising.
    let going = Vec3::new(10f32.to_radians().cos(), 0.0, -10f32.to_radians().sin());
    let [_, _, toward] = set_light_direction(going);
    let d = -toward;
    let expected = Vec3::new(going.x, 0.0, -0.6f32.cos()).normalized();
    assert!((d - expected).length() < 1e-5, "{d:?} against {expected:?}");
    // About 50 degrees from straight down, not 80.
    let from_down = 180.0 - d.z.acos().to_degrees();
    assert!((from_down - 50.0).abs() < 1.0, "{from_down}");
}

/// 0x00452ABD: the way is made unit by `Vector3::Normalized`, which gives (1, 0, 0) for no length, so no way at all
/// is taken as +x and held steeper from there. A way straight down keeps its frame: (0, 1, 0) across, +z toward the
/// sun.
#[test]
fn a_way_with_no_length_is_normalizeds_x_axis_and_straight_down_keeps_its_frame() {
    let [_, _, toward] = set_light_direction(Vec3::ZERO);
    let held = Vec3::new(1.0, 0.0, -STEEPEST.cos()).normalized();
    assert!((-toward - held).length() < 1e-6, "{toward:?}");
    // Straight down has no x or y to keep, so held and made unit again it is straight down still; its second row is
    // (1, 0, 0) x (0, 0, -1) = (0, 1, 0).
    let [_, a, toward] = set_light_direction(Vec3::new(0.0, 0.0, -1.0));
    assert!(
        (a - Vec3::Y).length() < 1e-6 && (toward - Vec3::Z).length() < 1e-6,
        "{a:?} {toward:?}"
    );
}
