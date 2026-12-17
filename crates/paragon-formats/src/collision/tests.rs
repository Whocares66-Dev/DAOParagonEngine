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
fn sweep_against_box_and_picked_centre() {
    let pose = Pose {
        translation: [5.0, 0.0, 0.0],
        ..Pose::default()
    };
    let cap = swept_capsule([0.0, 0.0, 0.0], 0.5);
    let hit = sweep_shape(cap, [10.0, 0.0, 0.0], Kind::Box, [1.0; 3], 0.0, 0.0, pose).expect("the box");
    // Box front face is at x = 4.0; capsule of radius 0.5 hits at x = 3.5 -> t = 0.35.
    assert!((hit.t - 0.35).abs() < 1e-4);
    assert!((hit.point[0] - 4.0).abs() < 1e-4);
    assert!((hit.normal[0] + 1.0).abs() < 1e-4);

    let centre = picked_centre(&[hit], cap.p0, 0.5, Pick::Nearest).expect("centre");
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

#[test]
fn proof_sweep_tie_keeps_first_contact_after_square_root() {
    // World::SweepCapsuleNearest 0x006490B0 compares float distances after sqrtf.
    // The extra component changes the squared distance by one ULP, but both roots round to 1.
    let first = SweepHit {
        point: [1.0, 0.00035, 0.0],
        normal: [-1.0, 0.0, 0.0],
        ..SweepHit::default()
    };
    let second = SweepHit {
        point: [1.0, 0.0, 0.0],
        normal: [0.0, 0.0, 1.0],
        ..first
    };
    let centre = picked_centre(&[first, second], [0.0; 3], 0.2, Pick::Nearest);
    assert_eq!(centre, Some([0.8, 0.00035, 0.0]));
}
