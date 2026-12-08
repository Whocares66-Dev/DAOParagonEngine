//! Stateless PhysX queries used by animated bodies, separate from asset-backed static collision scenes.

use paragon_native::Geometry;

fn capsule(a: [f32; 3], b: [f32; 3], radius: f32) -> Geometry {
    Geometry::Capsule { a, b, radius }
}

#[test]
fn capsule_rays_report_surface_entries_and_caps_in_any_frame() {
    // Along x, y and z: the adapter must not assume a capsule is world-vertical.
    for axis in 0..3 {
        let mut a = [2.0, 3.0, 4.0];
        let mut b = a;
        b[axis] += 2.0;
        let shape = capsule(a, b, 0.4);
        a[axis] -= 3.0;
        let mut direction = [0.0; 3];
        direction[axis] = 2.0; // normalization does not change the distance in metres.
        let entry = shape.raycast(a, direction, 5.0).unwrap();
        assert!((entry - 2.6).abs() < 1e-4, "axis {axis}: {entry}");
        assert!(shape.raycast(a, direction, 2.5).is_none());
        assert!(shape.raycast(a, direction.map(|d| -d), 5.0).is_none());
    }
}

#[test]
fn zero_length_capsules_match_spheres_and_inside_rays_report_zero() {
    let centre = [4.0, 2.0, 1.0];
    for shape in [capsule(centre, centre, 0.5), Geometry::Sphere { centre, radius: 0.5 }] {
        assert_eq!(shape.raycast(centre, [1.0, 0.0, 0.0], 10.0), Some(0.0));
        let entry = shape.raycast([0.0, 2.0, 1.0], [1.0, 0.0, 0.0], 10.0).unwrap();
        assert!((entry - 3.5).abs() < 1e-4);
        assert!(shape.overlaps_sphere([4.6, 2.0, 1.0], 0.2));
        assert!(!shape.overlaps_sphere([4.8, 2.0, 1.0], 0.2));
    }
}

#[test]
fn camera_spheres_overlap_capsule_sides_caps_and_interiors() {
    let shape = capsule([3.0, 0.0, 0.0], [3.0, 2.0, 0.0], 0.4);
    assert!(shape.overlaps_sphere([3.0, 1.0, 0.0], 0.25));
    assert!(shape.overlaps_sphere([3.6, 1.0, 0.0], 0.25));
    assert!(shape.overlaps_sphere([3.0, 2.6, 0.0], 0.25));
    assert!(!shape.overlaps_sphere([3.7, 1.0, 0.0], 0.25));
    assert!(!shape.overlaps_sphere([3.0, 2.7, 0.0], 0.25));
}

#[test]
fn rotated_boxes_keep_their_pose_and_round_corner_overlap() {
    let half_angle = std::f32::consts::FRAC_PI_4;
    let shape = Geometry::Box {
        centre: [3.0, 2.0, 1.0],
        rotation: [0.0, 0.0, half_angle.sin(), half_angle.cos()],
        half_extents: [2.0, 0.5, 1.0],
    };
    let entry = shape.raycast([3.0, -3.0, 1.0], [0.0, 1.0, 0.0], 10.0).unwrap();
    assert!((entry - 3.0).abs() < 1e-4, "{entry}");
    assert!(shape.overlaps_sphere([3.6, 2.0, 1.0], 0.2));
    assert!(!shape.overlaps_sphere([3.8, 2.0, 1.0], 0.2));
    // A corner of the expanded Aabb is outside the sphere-rounded box.
    assert!(!shape.overlaps_sphere([3.68, 4.18, 1.0], 0.2));
    assert!(shape.overlaps_sphere([3.6, 4.1, 1.0], 0.2));
}

#[test]
fn invalid_geometry_and_rays_are_rejected_without_sdk_errors() {
    let shape = capsule([0.0; 3], [0.0, 1.0, 0.0], 0.4);
    assert!(shape.raycast([1.0; 3], [0.0; 3], 10.0).is_none());
    assert!(shape.raycast([f32::NAN; 3], [1.0, 0.0, 0.0], 10.0).is_none());
    assert!(shape.raycast([1.0; 3], [1.0, 0.0, 0.0], f32::INFINITY).is_none());
    assert!(!shape.overlaps_sphere([0.0; 3], -1.0));
    assert!(!capsule([0.0; 3], [0.0; 3], -1.0).overlaps_sphere([0.0; 3], 0.5));
    let bad_box = Geometry::Box {
        centre: [0.0; 3],
        rotation: [0.0; 4],
        half_extents: [1.0; 3],
    };
    assert!(!bad_box.overlaps_sphere([0.0; 3], 0.5));
}

#[test]
fn controller_pairs_overlap_only_when_their_full_capsules_meet() {
    let first = capsule([0.0, 0.0, 0.4], [0.0, 0.0, 1.4], 0.3);
    for (x, z, expected) in [(0.5, 0.0, true), (0.7, 0.0, false), (0.0, 0.5, true), (0.0, 3.0, false)] {
        let other = capsule([x, 0.0, z + 0.4], [x, 0.0, z + 1.4], 0.3);
        assert_eq!(first.overlaps(other), expected, "at x {x}, z {z}");
        assert_eq!(other.overlaps(first), expected, "reversed at x {x}, z {z}");
    }
    assert_eq!(first.raycast([0.0, 0.0, 0.8], [0.0; 3], 0.0), Some(0.0));
    assert!(first.raycast([2.0, 0.0, 0.8], [0.0; 3], 0.0).is_none());
}
