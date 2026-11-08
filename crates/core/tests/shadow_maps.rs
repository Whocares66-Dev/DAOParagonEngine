//! Contracts of the sun's shadow maps held in core, through its public API. Each test is named for the exe function
//! whose behaviour it holds.

use paragon_core::light_camera::{LEAST_DISTANCE, set_up_light_camera};

fn unit(v: [f32; 3]) -> [f32; 3] {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    [v[0] / n, v[1] / n, v[2] / n]
}

fn at(from: [f32; 3], along: [f32; 3], t: f32) -> [f32; 3] {
    [from[0] + along[0] * t, from[1] + along[1] * t, from[2] + along[2] * t]
}

/// Partition::SetUpLightCamera 0x00452F90: up is world (0, 1, 0) for a light of unit length (0x0045300C, the test
/// |d.z| - 1 < 0.001 holds), the camera's x axis is `Normalized(d x up)` (0x00453014) and its z axis the light's own
/// direction; the axes are not made perpendicular.
#[test]
fn set_up_light_camera_0x00452f90_has_the_exes_axes() {
    let d = unit([0.3, 0.5, -0.8]);
    let camera = set_up_light_camera(d, [0.0; 3], [10.0, 0.0, 0.0]);
    assert_eq!(camera.axes[1], [0.0, 1.0, 0.0]);
    assert_eq!(camera.axes[2], d);
    // d x Y = (-dz, 0, dx), over its length.
    let n = (d[2] * d[2] + d[0] * d[0]).sqrt();
    let expected = [-d[2] / n, 0.0, d[0] / n];
    for (a, e) in camera.axes[0].iter().zip(expected) {
        assert!((a - e).abs() < 1e-6, "{:?} against {expected:?}", camera.axes[0]);
    }
}

/// 0x00452F90: the camera stands back from the slice's centre by max(the centre's distance to the corner, 80) (0x004530C6)
/// along the light, and looks 2D deep.
#[test]
fn set_up_light_camera_0x00452f90_stands_back_by_at_least_eighty() {
    let d = [0.0, 0.0, -1.0];
    let near = set_up_light_camera(d, [1.0, 2.0, 3.0], [1.0, 2.0 + 5.0, 3.0]);
    assert_eq!(near.half, 5.0);
    assert_eq!(near.position, [1.0, 2.0, 3.0 + LEAST_DISTANCE]);
    assert_eq!(near.far, 2.0 * LEAST_DISTANCE);
    let far = set_up_light_camera(d, [0.0; 3], [0.0, 120.0, 0.0]);
    assert_eq!(far.position, [0.0, 0.0, 120.0]);
    assert_eq!(far.far, 240.0);
}

/// 0x00452F90: the box's y runs along world Y, not along a perpendicular to the light: a point `half` away along Y is on
/// its edge for a slanting sun, where a perpendicular frame's would put it beyond.
#[test]
fn set_up_light_camera_0x00452f90_the_y_extent_runs_along_world_y() {
    let d = unit([0.3, 0.5, -0.8]);
    let centre = [4.0, -2.0, 1.0];
    let camera = set_up_light_camera(d, centre, [centre[0] + 10.0, centre[1], centre[2]]);
    assert!(camera.meets_sphere(at(centre, [0.0, 1.0, 0.0], 9.9), 0.0));
    assert!(!camera.meets_sphere(at(centre, [0.0, 1.0, 0.0], 10.1), 0.0));
    // The x extent runs along the camera's x axis, and a sphere's radius reaches in.
    assert!(camera.meets_sphere(at(centre, camera.axes[0], 9.9), 0.0));
    assert!(!camera.meets_sphere(at(centre, camera.axes[0], 10.1), 0.0));
    assert!(camera.meets_sphere(at(centre, camera.axes[0], 10.9), 2.0));
}

/// 0x00452F90: along the light the camera sees from 0.001 past its position (0x00AE7110) to twice its distance back:
/// a sphere behind the camera is not seen, one beyond the slice by up to D is.
#[test]
fn set_up_light_camera_0x00452f90_sees_from_the_near_plane_to_twice_the_distance() {
    let d = [0.0, 0.0, -1.0];
    let camera = set_up_light_camera(d, [0.0; 3], [5.0, 0.0, 0.0]);
    // The camera is at z = +80 looking down: the centre is 80 in front, z = -79 is 159 in front, z = 90 is behind it.
    assert!(camera.meets_sphere([0.0, 0.0, -79.0], 0.0));
    assert!(!camera.meets_sphere([0.0, 0.0, -81.0], 0.0));
    assert!(!camera.meets_sphere([0.0, 0.0, 90.0], 0.0));
    assert!(camera.meets_sphere([0.0, 0.0, 90.0], 11.0));
}
