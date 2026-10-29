//! PhysX-backed controller sweeps: install-free shapes framed like the game's .opf assets.

use daolib_sys::Collision;

/// A capsule of radius 0.4, its cylinder 1.0 tall, swept 1 m along x.
const RADIUS: f32 = 0.4;
const HEIGHT: f32 = 1.0;
const MOTION: [f32; 3] = [1.0, 0.0, 0.0];

#[test]
fn another_capsule_ahead_is_touched_on_the_way() {
    let scene = Collision::new();
    let other = [[1.2, 0.0, 0.0, HEIGHT, RADIUS]];
    let hit = scene
        .sweep_first([0.0, 0.0, 0.0], HEIGHT, RADIUS, MOTION, 0, &other)
        .expect("the capsule 1.2 m ahead is met");
    assert_eq!(hit.other, Some(0));
    assert!((hit.t - 0.4).abs() < 0.01, "met after 0.4 m of the 1 m, not {}", hit.t);
}

/// PhysX 5's `CollideGeoms` (CctCharacterController.cpp) with no overlap recovery drops a contact at distance 0: a
/// creature standing inside another walks out of it, either way (#246; the game's nxcharacter.dll, as an oracle, does
/// the same).
#[test]
fn another_capsule_already_overlapped_is_no_touch() {
    let scene = Collision::new();
    for x in [0.35, -0.35, 0.0] {
        let other = [[x, 0.0, 0.0, HEIGHT, RADIUS]];
        assert!(
            scene
                .sweep_first([0.0, 0.0, 0.0], HEIGHT, RADIUS, MOTION, 0, &other)
                .is_none(),
            "a capsule overlapped at x {x} holds nothing back"
        );
    }
}

/// The overlapped one ignored, one farther on still stops the sweep.
#[test]
fn an_overlapped_capsule_does_not_hide_one_farther_on() {
    let scene = Collision::new();
    let others = [[0.3, 0.0, 0.0, HEIGHT, RADIUS], [1.5, 0.0, 0.0, HEIGHT, RADIUS]];
    let hit = scene
        .sweep_first([0.0, 0.0, 0.0], HEIGHT, RADIUS, MOTION, 0, &others)
        .expect("the second capsule is met");
    assert_eq!(hit.other, Some(1));
}

/// The framing is the asset format, rather than a test-only geometry entry point:
/// total length, XML length, XML, zero actor records and zero shape records.
fn level(meshes: &str, shapes: &str, pose: &str) -> Collision {
    level_with_record(meshes, shapes, pose, None)
}

fn level_with_record(meshes: &str, shapes: &str, pose: &str, record: Option<[i32; 4]>) -> Collision {
    let xml = format!(
        r#"<NXUSTREAM2><NxuPhysicsCollection sdkVersion="281" nxuVersion="103">
        {meshes}<NxSceneDesc><NxActorDesc hasBody="false" userProperties="0">
        <globalPose>{pose}</globalPose>{shapes}
        </NxActorDesc></NxSceneDesc></NxuPhysicsCollection></NXUSTREAM2>"#
    );
    let mut bytes = vec![0; 4];
    bytes.extend_from_slice(&(xml.len() as u32).to_le_bytes());
    bytes.extend_from_slice(xml.as_bytes());
    bytes.extend_from_slice(&u32::from(record.is_some()).to_le_bytes());
    if let Some(record) = record {
        for value in record {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    bytes.extend_from_slice(&0u32.to_le_bytes());
    let total = (bytes.len() as u32).to_le_bytes();
    bytes[..4].copy_from_slice(&total);
    let mut scene = Collision::new();
    assert_eq!(scene.add_level(&bytes).expect("synthetic .opf"), 1);
    scene
}

const IDENTITY: &str = "1 0 0 0 1 0 0 0 1 0 0 0";

#[test]
fn a_box_sweep_preserves_distance_normal_and_mask() {
    let scene = level(
        "",
        r#"<NxBoxShapeDesc dimensions="0.5 2 2"><NxShapeDesc>
        <NxGroupsMask bits0="32"/></NxShapeDesc></NxBoxShapeDesc>"#,
        "1 0 0 0 1 0 0 0 1 2 0 0",
    );
    let hit = scene
        .sweep_first([0.0; 3], HEIGHT, RADIUS, [2.0, 0.0, 0.0], 32, &[])
        .expect("box ahead");
    assert!((hit.t - 0.55).abs() < 0.001, "{hit:?}");
    assert!((hit.point[0] - 1.5).abs() < 0.001, "{hit:?}");
    assert!(hit.normal[0] < -0.99, "{hit:?}");
    assert_eq!(hit.bits0, 32);
    assert!(!hit.starts_inside);
    assert!(
        scene
            .sweep_first([0.0; 3], HEIGHT, RADIUS, [2.0, 0.0, 0.0], 4, &[])
            .is_none()
    );
}

#[test]
fn a_rotated_box_uses_the_asset_pose() {
    let scene = level(
        "",
        r#"<NxBoxShapeDesc dimensions="0.25 2 2"><NxShapeDesc>
        <NxGroupsMask bits0="32"/></NxShapeDesc></NxBoxShapeDesc>"#,
        "0 -1 0 1 0 0 0 0 1 3 0 0",
    );
    let hit = scene
        .sweep_first([0.0; 3], HEIGHT, RADIUS, [2.0, 0.0, 0.0], 32, &[])
        .expect("the rotated long side is across the path");
    assert!((hit.t - 0.3).abs() < 0.001, "{hit:?}");
}

#[test]
fn an_asset_capsules_local_y_axis_is_converted_to_modern_physx() {
    let shapes = r#"<NxCapsuleShapeDesc radius="0.25" height="4"><NxShapeDesc>
        <NxGroupsMask bits0="32"/></NxShapeDesc></NxCapsuleShapeDesc>"#;
    let sideways = level("", shapes, "1 0 0 0 1 0 0 0 1 2 0 0");
    let upright = level("", shapes, "1 0 0 0 0 -1 0 1 0 2 0 0");
    assert!(
        sideways
            .sweep_first([0.0, 0.0, 1.5], 0.2, RADIUS, [2.0, 0.0, 0.0], 32, &[])
            .is_none()
    );
    let hit = upright
        .sweep_first([0.0, 0.0, 1.5], 0.2, RADIUS, [2.0, 0.0, 0.0], 32, &[])
        .expect("upright capsule");
    assert!((hit.t - 0.675).abs() < 0.001, "{hit:?}");
}

#[test]
fn cooked_mesh_sweeps_are_two_sided_and_filtered() {
    let scene = level(
        r#"<NxTriangleMeshDesc id="wall"><NxSimpleTriangleMesh>
        <points>2 -2 -2 2 2 -2 2 2 3 2 -2 3</points>
        <triangles>0 1 2 0 2 3</triangles>
        </NxSimpleTriangleMesh></NxTriangleMeshDesc>"#,
        r#"<NxTriangleMeshShapeDesc meshData="wall"><NxShapeDesc>
        <NxGroupsMask bits0="32"/></NxShapeDesc></NxTriangleMeshShapeDesc>"#,
        IDENTITY,
    );
    for (x, dx, normal) in [(0.0, 2.0, -1.0), (4.0, -2.0, 1.0)] {
        let hit = scene
            .sweep_first([x, 0.0, 0.0], HEIGHT, RADIUS, [dx, 0.0, 0.0], 32, &[])
            .expect("wall from either side");
        assert!((hit.t - 0.8).abs() < 0.001, "{hit:?}");
        assert!((hit.normal[0] - normal).abs() < 0.001, "{hit:?}");
        assert_eq!(hit.bits0, 32);
    }
    assert!(
        scene
            .sweep_first([0.0; 3], HEIGHT, RADIUS, [2.0, 0.0, 0.0], 4, &[])
            .is_none()
    );
}

#[test]
fn a_zero_length_sweep_has_no_hit() {
    let scene = Collision::new();
    assert!(
        scene
            .sweep_first(
                [0.0; 3],
                HEIGHT,
                RADIUS,
                [0.0; 3],
                0,
                &[[0.0, 0.0, 0.0, HEIGHT, RADIUS]]
            )
            .is_none()
    );
}

const BOX: &str = r#"<NxBoxShapeDesc dimensions="1 1 1"><NxShapeDesc>
    <NxGroupsMask bits0="32"/></NxShapeDesc></NxBoxShapeDesc>"#;

#[test]
fn primitive_rays_keep_room_and_sound_metadata_without_faceted_proxies() {
    let scene = level_with_record("", BOX, IDENTITY, Some([-1, 0, 7, 9]));
    let hit = scene.cast([0.0, 0.0, 3.0], [0.0, 0.0, -3.0], 32).expect("top face");
    assert!((hit.distance - 2.0).abs() < 0.001, "{hit:?}");
    assert_eq!(hit.room, Some(7));
    assert_eq!(hit.sound, 9);
    assert_eq!(hit.prop, None);
    assert!(hit.normal[2] > 0.99);
    assert_eq!(scene.room_at([0.0, 0.0, 1.5]), Some(7));
    assert_eq!(scene.triangle_count(), 0, "analytic boxes have no proxy triangles");
    assert!(scene.level_meets(32));
    assert!(!scene.level_meets(4));
}

#[test]
fn rays_inside_solids_keep_exits_but_cursor_rays_reject_them() {
    let scene = level("", BOX, IDENTITY);
    let hits = scene.cast_all([0.0; 3], [4.0, 0.0, 0.0], 32, 8);
    assert_eq!(hits.len(), 1);
    assert!((hits[0].distance - 1.0).abs() < 0.001);
    assert!(scene.cast_all_front([0.0; 3], [4.0, 0.0, 0.0], 32, 8).is_empty());
    let hits = scene.cast_all([-4.0, 0.0, 0.0], [4.0, 0.0, 0.0], 32, 8);
    assert_eq!(hits.len(), 2, "entry and exit exactly once");
    assert!((hits[0].distance - 3.0).abs() < 0.001);
    assert!((hits[1].distance - 5.0).abs() < 0.001);
    assert_eq!(scene.cast_all_front([-4.0, 0.0, 0.0], [4.0, 0.0, 0.0], 32, 8).len(), 1);
}

#[test]
fn primitive_overlaps_are_solid_and_filtered() {
    let scene = level("", BOX, IDENTITY);
    assert!(scene.overlaps_capsule([0.0; 3], 0.1, 0.1, 0.2, 32), "wholly inside");
    assert!(
        scene.overlaps_capsule([1.2, 0.0, 0.0], 0.3, 0.2, 0.2, 32),
        "crossing a face"
    );
    assert!(!scene.overlaps_capsule([1.5, 0.0, 0.0], 0.3, 0.2, 0.2, 32));
    assert!(!scene.overlaps_capsule([0.0; 3], 0.1, 0.1, 0.2, 4));
}

#[test]
fn camera_sweeps_stop_at_contact_and_hold_the_start_for_initial_overlap() {
    let scene = level("", BOX, "1 0 0 0 1 0 0 0 1 3 0 0");
    let centre = scene
        .sweep_capsule([0.0; 3], [5.0, 0.0, 0.0], 0.25, 0.1, 32)
        .expect("wall");
    assert!((centre[0] - 1.75).abs() < 0.001, "{centre:?}");
    assert!(scene.sweep_capsule([0.0; 3], [5.0, 0.0, 0.0], 0.25, 0.1, 4).is_none());
    for to in [[5.0, 0.0, 0.0], [3.0, 0.0, 0.0]] {
        assert_eq!(
            scene.sweep_capsule([3.0, 0.0, 0.0], to, 0.25, 0.1, 32),
            Some([3.0, 0.0, 0.0])
        );
    }
}

#[test]
fn mesh_rays_preserve_winding_and_capsule_overlap_tests_the_surface() {
    let scene = level(
        r#"<NxTriangleMeshDesc id="floor"><NxSimpleTriangleMesh>
        <points>-2 -2 0 2 -2 0 2 2 0 -2 2 0</points>
        <triangles>0 1 2 0 2 3</triangles></NxSimpleTriangleMesh></NxTriangleMeshDesc>"#,
        r#"<NxTriangleMeshShapeDesc meshData="floor"><NxShapeDesc><NxGroupsMask bits0="32"/>
        </NxShapeDesc></NxTriangleMeshShapeDesc>"#,
        IDENTITY,
    );
    assert_eq!(scene.cast_all_front([0.0, 0.0, 2.0], [0.0, 0.0, -2.0], 32, 8).len(), 1);
    assert!(
        scene
            .cast_all_front([0.0, 0.0, -2.0], [0.0, 0.0, 2.0], 32, 8)
            .is_empty()
    );
    let hit = scene
        .cast([0.0, 0.0, -2.0], [0.0, 0.0, 2.0], 32)
        .expect("back face for ground ray");
    assert!(hit.normal[2] > 0.99);
    assert!(scene.overlaps_capsule([0.0, 0.0, -0.2], 0.3, 0.1, 0.0, 32));
    assert!(!scene.overlaps_capsule([0.0, 0.0, 1.0], 0.3, 0.1, 0.0, 32));
}
