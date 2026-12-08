use super::*;

#[test]
fn cooked_mesh_reads_byte_short_and_word_indices() {
    for (flags, width) in [(0x8u32, 1usize), (0x10u32, 2usize), (0u32, 4usize)] {
        let mut stream = Vec::new();
        stream.extend_from_slice(b"NXS\x01MESH");
        stream.extend_from_slice(&1u32.to_le_bytes());
        stream.extend_from_slice(&flags.to_le_bytes());
        stream.extend_from_slice(&[0u8; 12]); // threshold, axis, extent
        stream.extend_from_slice(&3u32.to_le_bytes());
        stream.extend_from_slice(&1u32.to_le_bytes());
        for p in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
            for f in p {
                stream.extend_from_slice(&f.to_le_bytes());
            }
        }
        for idx in [0u32, 1, 2] {
            match width {
                1 => stream.push(idx as u8),
                2 => stream.extend_from_slice(&(idx as u16).to_le_bytes()),
                _ => stream.extend_from_slice(&idx.to_le_bytes()),
            }
        }
        let mesh = cooked_mesh_of(&stream).expect("valid cooked mesh");
        assert_eq!(mesh.points.len(), 3);
        assert_eq!(mesh.triangles, vec![[0, 1, 2]]);
    }
    assert!(cooked_mesh_of(b"not a mesh").is_none());
}

#[test]
fn overlap_and_sweep_against_box_and_picked_centre() {
    let mut phys = StaticPhysics::default();
    phys.actors.push(Actor {
        room: 7,
        shapes: vec![StaticShape {
            kind: Kind::Box,
            dimensions: [1.0, 1.0, 1.0],
            local_pose: Pose {
                translation: [5.0, 0.0, 0.0],
                ..Pose::default()
            },
            groups_mask: [STATIC_GEOMETRY, 0, 0, 0],
            ..StaticShape::default()
        }],
        ..Actor::default()
    });

    assert!(overlaps_sphere(&phys, [3.8, 0.0, 0.0], 0.25, STATIC_GEOMETRY));
    assert!(!overlaps_sphere(&phys, [3.5, 0.0, 0.0], 0.25, STATIC_GEOMETRY));
    assert!(!overlaps_sphere(&phys, [3.8, 0.0, 0.0], 0.25, PLACEABLES));

    let cap = swept_capsule([0.0, 0.0, 0.0], 0.5);
    let hits = sweep_all_static(&phys, cap, [10.0, 0.0, 0.0], STATIC_GEOMETRY);
    assert_eq!(hits.len(), 1);
    assert_eq!((hits[0].actor, hits[0].room, hits[0].shape), (0, 7, 0));
    // Box front face is at x = 4.0; capsule of radius 0.5 hits at x = 3.5 -> t = 0.35.
    assert!((hits[0].hit.t - 0.35).abs() < 1e-4);
    assert!((hits[0].hit.point[0] - 4.0).abs() < 1e-4);
    assert!((hits[0].hit.normal[0] + 1.0).abs() < 1e-4);

    let centre = picked_centre(&hits, cap.p0, 0.5, Pick::Nearest).expect("centre");
    assert!((centre[0] - 3.5).abs() < 1e-4);
    assert!(picked_centre(&[], cap.p0, 0.5, Pick::Nearest).is_none());
}

#[test]
fn pose_compose_and_quaternion() {
    // 90 degrees about Z: (1, 0, 0) -> (0, 1, 0).
    let s = std::f32::consts::FRAC_1_SQRT_2;
    let p = pose_of([0.0, 0.0, s, s], [1.0, 2.0, 3.0]);
    let moved = apply(p, [1.0, 0.0, 0.0]);
    assert!((moved[0] - 1.0).abs() < 1e-5);
    assert!((moved[1] - 3.0).abs() < 1e-5);
    assert!((moved[2] - 3.0).abs() < 1e-5);
}
