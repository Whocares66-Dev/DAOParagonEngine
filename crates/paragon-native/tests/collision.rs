//! PhysX-backed controller sweeps: install-free shapes framed like the game's .opf assets.

use paragon_native::{Collision, ControllerMove};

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
    let bytes = level_bytes(meshes, shapes, pose, record);
    let mut scene = Collision::new();
    assert!(scene.add_level(&bytes).expect("synthetic .opf") > 0);
    scene
}

fn level_bytes(meshes: &str, shapes: &str, pose: &str, record: Option<[i32; 4]>) -> Vec<u8> {
    let xml = format!(
        r#"<NXUSTREAM2><NxuPhysicsCollection sdkVersion="281" nxuVersion="103">
        {meshes}<NxSceneDesc><NxActorDesc hasBody="false" userProperties="0,0,0,0,0,0,0,0">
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
    bytes
}

const IDENTITY: &str = "1 0 0 0 1 0 0 0 1 0 0 0";

fn controller_move(motion: [f32; 3]) -> ControllerMove {
    ControllerMove {
        centre: [0.0, 0.0, 0.85],
        radius: 0.3,
        height: 0.9,
        motion,
        step_offset: 0.5,
        contact_offset: 0.1,
        slope_limit: 0.500_001_7,
        min_distance: 0.001,
        elapsed: 1.0 / 30.0,
        mask: 32,
    }
}

fn controller_floor(wall: bool) -> Collision {
    let wall = if wall {
        r#"<NxBoxShapeDesc dimensions="0.1 5 5"><NxShapeDesc><localPose>1 0 0 0 1 0 0 0 1 1 0 2</localPose><NxGroupsMask bits0="32"/></NxShapeDesc></NxBoxShapeDesc>"#
    } else {
        ""
    };
    level(
        "",
        &format!(
            r#"<NxBoxShapeDesc dimensions="20 20 0.5"><NxShapeDesc><localPose>1 0 0 0 1 0 0 0 1 0 0 -0.5</localPose><NxGroupsMask bits0="32"/></NxShapeDesc></NxBoxShapeDesc>{wall}"#
        ),
        IDENTITY,
    )
}

#[test]
fn sdk_controller_stands_on_the_floor_and_honours_masks() {
    let mut scene = controller_floor(false);
    let moved = scene.move_controller(controller_move([0.2, 0.0, -9.81]), &[]).unwrap();
    assert!((moved.centre[0] - 0.2).abs() < 0.005, "{moved:?}");
    assert!((moved.centre[2] - 0.85).abs() < 0.01, "{moved:?}");
    assert_ne!(moved.flags & 4, 0, "colliding down: {moved:?}");
    let missed = scene
        .move_controller(
            ControllerMove {
                mask: 1,
                ..controller_move([0.0, 0.0, -1.0])
            },
            &[],
        )
        .unwrap();
    assert!(
        (missed.centre[2] + 0.15).abs() < 0.01,
        "mask excludes floor: {missed:?}"
    );
    assert_eq!(missed.flags & 4, 0);
}

#[test]
fn sdk_controller_stops_at_walls_and_slides_with_sdk_policy() {
    let mut scene = controller_floor(true);
    let moved = scene.move_controller(controller_move([1.5, 0.5, -9.81]), &[]).unwrap();
    assert!(
        moved.centre[0] <= 0.51 && moved.centre[0] > 0.4,
        "wall clearance: {moved:?}"
    );
    assert!(moved.centre[1] > 0.45, "SDK slides along the wall: {moved:?}");
    assert_ne!(moved.flags & 1, 0);
    assert_ne!(moved.flags & 4, 0);
}

/// A 0.32 m box across the floor is a step within the capsule's 0.5 m, climbed alike whether its mask says Nonwalkable
/// (0x01000020) or Walkable (0x02000020): the exe's controller move (`CCCreature::UpdateController` 0x006B6880, one
/// `NxController::move` under 0x2011134) reads no shape's mask beyond that filter, and NxCharacter 2.8 knows none of
/// the game's bits (DAOLib dev/PATHFINDING.md, "The controller's descriptor and its move"). A sword lying on the floor
/// is walked over.
#[test]
fn a_low_step_is_climbed_whatever_its_walkable_bits() {
    let mut ends = Vec::new();
    for bits in [0x0100_0020, 0x0200_0020] {
        let mut scene = level(
            "",
            &format!(
                r#"<NxBoxShapeDesc dimensions="20 20 0.5"><NxShapeDesc><localPose>1 0 0 0 1 0 0 0 1 0 0 -0.5</localPose><NxGroupsMask bits0="33554464"/></NxShapeDesc></NxBoxShapeDesc><NxBoxShapeDesc dimensions="0.5 2 0.16"><NxShapeDesc><localPose>1 0 0 0 1 0 0 0 1 1.5 0 0.16</localPose><NxGroupsMask bits0="{bits}"/></NxShapeDesc></NxBoxShapeDesc>"#
            ),
            IDENTITY,
        );
        let mut centre = [0.0f32, 0.0, 0.85];
        for _ in 0..10 {
            centre = scene
                .move_controller(
                    ControllerMove {
                        centre,
                        ..controller_move([0.2, 0.0, -9.81])
                    },
                    &[],
                )
                .unwrap()
                .centre;
        }
        assert!(
            (centre[2] - 1.17).abs() < 0.03,
            "bits {bits:#x}: the 0.32 m step is climbed (centre z about 1.17): {centre:?}"
        );
        ends.push(centre);
    }
    assert_eq!(ends[0], ends[1], "the mask makes no difference");

    // Small flat floor clutter (like `prp_wpnsword_01_0`: a 0.073 m radius capsule lying flat on the
    // floor with PROPS | NONWALKABLE) must be walked right over instead of acting as a wall.
    let mut sword_scene = level(
        "",
        concat!(
            r#"<NxBoxShapeDesc dimensions="20 20 0.5"><NxShapeDesc><localPose>1 0 0 0 1 0 0 0 1 0 0 -0.5</localPose><NxGroupsMask bits0="33554464"/></NxShapeDesc></NxBoxShapeDesc>"#,
            r#"<NxCapsuleShapeDesc radius="0.073" height="1.0"><NxShapeDesc><localPose>1 0 0 0 1 0 0 0 1 1.2 0 0.073</localPose><NxGroupsMask bits0="16777248"/></NxShapeDesc></NxCapsuleShapeDesc>"#,
        ),
        IDENTITY,
    );
    let mut centre = [0.0f32, 0.0, 0.85];
    for _ in 0..14 {
        let moved = sword_scene
            .move_controller(
                ControllerMove {
                    centre,
                    ..controller_move([0.2, 0.0, -9.81])
                },
                &[],
            )
            .unwrap();
        centre = moved.centre;
    }
    assert!(
        centre[0] > 2.2,
        "controller must walk over flat floor sword prop instead of blocking on it: {centre:?}"
    );
    assert!(
        (centre[2] - 0.85).abs() < 0.03,
        "controller should land back on the floor after crossing the sword: {centre:?}"
    );
}

#[test]
fn sdk_controller_uses_other_controllers_and_releases_removed_ones() {
    let mut scene = controller_floor(false);
    let others = [[1.5, 0.0, 0.4, 0.9, 0.3]];
    let movement = controller_move([2.0, 0.0, -9.81]);
    let blocked = scene.move_controller(movement, &others).unwrap();
    assert!(blocked.centre[0] < 1.0, "other controller: {blocked:?}");
    let clear = scene.move_controller(movement, &[]).unwrap();
    assert!((clear.centre[0] - 2.0).abs() < 0.01, "removed controller: {clear:?}");
    let escaped = scene.move_controller(movement, &[[0.3, 0.0, 0.4, 0.9, 0.3]]).unwrap();
    assert!(
        (escaped.centre[0] - 2.0).abs() < 0.01,
        "overlap recovery is off: {escaped:?}"
    );
    assert!(
        scene
            .move_controller(
                ControllerMove {
                    radius: -1.0,
                    ..movement
                },
                &[]
            )
            .is_err()
    );
}

/// Collision scenes are many and on many threads (each test, each loaded level), and the SDK's controller managers share
/// one global list and call each other's deletion listeners (#404). Several threads at once each make a scene, are held
/// back by another controller, step clear once it is released and drop the scene, and every one moves as it does alone.
#[test]
fn controller_scenes_on_many_threads_at_once_each_move_as_alone() {
    const THREADS: usize = 8;
    const ROUNDS: usize = 25;
    let start = std::sync::Barrier::new(THREADS);
    std::thread::scope(|threads| {
        for _ in 0..THREADS {
            threads.spawn(|| {
                start.wait();
                for _ in 0..ROUNDS {
                    let mut scene = controller_floor(false);
                    let movement = controller_move([2.0, 0.0, -9.81]);
                    let blocked = scene.move_controller(movement, &[[1.5, 0.0, 0.4, 0.9, 0.3]]).unwrap();
                    assert!(blocked.centre[0] < 1.0, "other controller: {blocked:?}");
                    let clear = scene.move_controller(movement, &[]).unwrap();
                    assert!((clear.centre[0] - 2.0).abs() < 0.01, "removed controller: {clear:?}");
                }
            });
        }
    });
}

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

/// A physics particle collides with the level's statics alone, whatever their bits0 (group 5; DAOLib dev/COLLISION.md
/// section 7): a shape of a mask no query uses still stops it, and a sphere already inside one is held at its start.
#[test]
fn a_particle_meets_every_static_shape_whatever_its_mask() {
    let scene = level(
        "",
        r#"<NxBoxShapeDesc dimensions="0.5 2 2"><NxShapeDesc>
        <NxGroupsMask bits0="4"/></NxShapeDesc></NxBoxShapeDesc>"#,
        "1 0 0 0 1 0 0 0 1 2 0 0",
    );
    let hit = scene
        .sweep_static([0.0; 3], 0.1, [2.0, 0.0, 0.0])
        .expect("the box is met at any bits0");
    assert!((hit.t - 0.7).abs() < 0.001, "{hit:?}");
    assert!(hit.normal[0] < -0.99, "{hit:?}");
    let inside = scene
        .sweep_static([2.0, 0.0, 0.0], 0.1, [0.0; 3])
        .expect("inside the box");
    assert!(inside.starts_inside && inside.normal[2] > 0.99, "{inside:?}");
    assert!(scene.sweep_static([0.0, 0.0, 0.0], 0.1, [0.0; 3]).is_none());
}

#[test]
fn sdk_controller_accepts_small_creatures_with_the_games_step_setting() {
    let mut scene = controller_floor(false);
    let movement = ControllerMove {
        centre: [0.0, 0.0, 0.3],
        radius: 0.1,
        height: 0.2,
        ..controller_move([0.2, 0.0, -9.81])
    };
    let moved = scene.move_controller(movement, &[[2.0, 0.0, 0.2, 0.2, 0.1]]).unwrap();
    assert!((moved.centre[0] - 0.2).abs() < 0.01, "{moved:?}");
    assert!((moved.centre[2] - 0.3).abs() < 0.01, "{moved:?}");
    assert_ne!(moved.flags & 4, 0);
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

/// A capsule or sphere swept at a cooked mesh meets only the faces it moves against: PhysX 2.8.1's
/// `TriangleMeshShape::sweepCapsule` (PhysXCore.dll 0x100EDF70) hands `sweepCapsuleTriangle` (0x100E8670) the flags 7,
/// whose clear bit 3 culls every triangle whose normal does not oppose the motion (`dot(N, motion) >= 0`). The wall
/// here is wound to face +x: a sweep toward -x meets it across `sweep_capsule`, `sweep_first`, and `sweep_static`, one
/// toward +x passes through its back, and a mask that does not share its bit meets nothing from the front either.
#[test]
fn cooked_mesh_sweeps_cull_back_faces_and_are_filtered() {
    let scene = level(
        r#"<NxTriangleMeshDesc id="wall"><NxSimpleTriangleMesh>
        <points>2 -2 -2 2 2 -2 2 2 3 2 -2 3</points>
        <triangles>0 1 2 0 2 3</triangles>
        </NxSimpleTriangleMesh></NxTriangleMeshDesc>"#,
        r#"<NxTriangleMeshShapeDesc meshData="wall"><NxShapeDesc>
        <NxGroupsMask bits0="32"/></NxShapeDesc></NxTriangleMeshShapeDesc>"#,
        IDENTITY,
    );
    let (front, toward_front) = ([4.0, 0.0, 0.0], [-2.0, 0.0, 0.0]);
    let cam = scene
        .sweep_capsule(front, [0.0; 3], 0.25, 0.1, 32)
        .expect("front-facing wall stops camera sweep");
    assert!(
        (cam[0] - 2.25).abs() < 0.01 && cam[1].abs() < 0.01 && cam[2].abs() < 0.01,
        "{cam:?}"
    );
    let hit = scene
        .sweep_first(front, HEIGHT, RADIUS, toward_front, 32, &[])
        .expect("the wall's front face");
    assert!((hit.t - 0.8).abs() < 0.001, "{hit:?}");
    assert!((hit.point[0] - 2.0).abs() < 0.01, "{hit:?}");
    assert!((hit.normal[0] - 1.0).abs() < 0.001, "{hit:?}");
    assert_eq!(hit.bits0, 32);
    let particle = scene
        .sweep_static(front, 0.2, [-4.0, 0.0, 0.0])
        .expect("front-facing wall stops sweep_static");
    assert!(
        (particle.t - 0.45).abs() < 0.01 && particle.normal[0] > 0.99,
        "{particle:?}"
    );
    assert!(
        scene.sweep_capsule([0.0; 3], front, 0.25, 0.1, 32).is_none(),
        "the back face is culled in sweep_capsule"
    );
    assert!(
        scene
            .sweep_first([0.0; 3], HEIGHT, RADIUS, [4.0, 0.0, 0.0], 32, &[])
            .is_none(),
        "the back face is culled in sweep_first"
    );
    assert!(
        scene.sweep_static([0.0; 3], 0.2, [4.0, 0.0, 0.0]).is_none(),
        "the back face is culled in sweep_static"
    );
    assert!(
        scene.sweep_capsule(front, [0.0; 3], 0.25, 0.1, 4).is_none(),
        "the front face under a mask without its bit (sweep_capsule)"
    );
    assert!(
        scene.sweep_first(front, HEIGHT, RADIUS, toward_front, 4, &[]).is_none(),
        "the front face under a mask without its bit (sweep_first)"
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
    assert_eq!(scene.first_room_hit([0.0, 0.0, 1.5]), Some(7));
    assert_eq!(scene.triangle_count(), 0, "analytic boxes have no proxy triangles");
    assert!(scene.level_meets(32));
    assert!(!scene.level_meets(4));
}

/// IAreaLayout::RoomAt 0x005D1E00: a hit whose shape's groups have bit 2 (Placeables, 4) is skipped.
#[test]
fn area_layout_room_at_skips_a_placeables_shape() {
    const PLACEABLE_BOX: &str = r#"<NxBoxShapeDesc dimensions="1 1 1"><NxShapeDesc>
    <NxGroupsMask bits0="36"/></NxShapeDesc></NxBoxShapeDesc>"#;
    let scene = level_with_record("", PLACEABLE_BOX, IDENTITY, Some([-1, 0, 7, 9]));
    assert_eq!(scene.room_hits([0.0, 0.0, 1.5]), Vec::<i32>::new());
    assert_eq!(scene.first_room_hit([0.0, 0.0, 1.5]), None);
    let scene = level_with_record("", BOX, IDENTITY, Some([-1, 0, 7, 9]));
    let hits = scene.room_hits([0.0, 0.0, 1.5]);
    assert!(!hits.is_empty() && hits.iter().all(|r| *r == 7), "{hits:?}");
}

/// IAreaLayout::RoomAt 0x005D1E00 takes the first room of its ray's hits: where two rooms' floors are met at one
/// distance (a seam of the level, as Lake Calenhad's tower, lak303d, has), `room_at` answers the room `room_hits` lists
/// first, the same as `cast_all`'s first hit with a room.
#[test]
fn room_at_is_the_first_of_room_hits_where_two_rooms_floors_meet_at_one_distance() {
    let actor = |record: u32| {
        format!(
            r#"<NxActorDesc hasBody="false" userProperties="{record},0"><globalPose>{IDENTITY}</globalPose>
            <NxTriangleMeshShapeDesc meshData="floor"><NxShapeDesc><NxGroupsMask bits0="32"/>
            </NxShapeDesc></NxTriangleMeshShapeDesc></NxActorDesc>"#
        )
    };
    let xml = format!(
        r#"<NXUSTREAM2><NxuPhysicsCollection sdkVersion="281" nxuVersion="103">
        <NxTriangleMeshDesc id="floor"><NxSimpleTriangleMesh>
        <points>-2 -2 0 2 -2 0 2 2 0 -2 2 0</points>
        <triangles>0 1 2 0 2 3</triangles></NxSimpleTriangleMesh></NxTriangleMeshDesc>
        <NxSceneDesc>{}{}</NxSceneDesc></NxuPhysicsCollection></NXUSTREAM2>"#,
        actor(0),
        actor(1)
    );
    let mut bytes = vec![0; 4];
    bytes.extend_from_slice(&(xml.len() as u32).to_le_bytes());
    bytes.extend_from_slice(xml.as_bytes());
    bytes.extend_from_slice(&2u32.to_le_bytes());
    for room in [7, 8] {
        for value in [-1, 0, room, 9] {
            bytes.extend_from_slice(&i32::to_le_bytes(value));
        }
    }
    bytes.extend_from_slice(&0u32.to_le_bytes());
    let total = (bytes.len() as u32).to_le_bytes();
    bytes[..4].copy_from_slice(&total);
    let mut scene = Collision::new();
    assert_eq!(scene.add_level(&bytes).expect("synthetic .opf"), 2);
    let at = [0.5, 0.5, 0.0];
    assert_eq!(scene.room_hits(at), [7, 8]);
    let first = scene
        .cast_all([0.5, 0.5, 2.0], [0.5, 0.5, -2.0], 32, 8)
        .iter()
        .find_map(|h| h.room);
    assert_eq!(first, Some(7));
    assert_eq!(scene.first_room_hit(at), Some(7));
}

/// `PhysicsScene::RaycastAllSegment` (0x0082E420) asks each shape as the closest ray does: a box where the ray enters
/// it, once, and not at all from inside it (`BoxShape::raycast`, PhysXCore.dll 2.8.1.21 0x1003A060), from near or 50
/// km off.
#[test]
fn a_box_meets_every_ray_once_where_it_enters_and_none_from_inside() {
    let scene = level("", BOX, IDENTITY);
    assert!(scene.cast_all([0.0; 3], [4.0, 0.0, 0.0], 32, 8).is_empty());
    for from in [-4.0, -50_000.0] {
        let hits = scene.cast_all([from, 0.0, 0.0], [4.0, 0.0, 0.0], 32, 8);
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert!((hits[0].distance - (-1.0 - from)).abs() < 0.01, "{hits:?}");
    }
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
fn mesh_rays_preserve_winding_and_a_mesh_overlaps_a_capsule_only_within_its_box() {
    let scene = level(
        r#"<NxTriangleMeshDesc id="floor"><NxSimpleTriangleMesh>
        <points>-2 -2 0 2 -2 0 2 2 0 -2 2 0</points>
        <triangles>0 1 2 0 2 3</triangles></NxSimpleTriangleMesh></NxTriangleMeshDesc>"#,
        r#"<NxTriangleMeshShapeDesc meshData="floor"><NxShapeDesc><NxGroupsMask bits0="32"/>
        </NxShapeDesc></NxTriangleMeshShapeDesc>"#,
        IDENTITY,
    );
    assert_eq!(scene.cast_all([0.0, 0.0, 2.0], [0.0, 0.0, -2.0], 32, 8).len(), 1);
    assert!(scene.cast_all([0.0, 0.0, -2.0], [0.0, 0.0, 2.0], 32, 8).is_empty());
    // The closest ray culls the back faces of a shape that is not double-sided (TriangleMeshShape::raycast, PhysXCore.dll
    // 2.8.1.21 0x100F7CF0), as the all-hits ray above does.
    let hit = scene
        .cast([0.0, 0.0, 2.0], [0.0, 0.0, -2.0], 32)
        .expect("the front face");
    assert!(hit.normal[2] > 0.99 && (hit.distance - 2.0).abs() < 0.001, "{hit:?}");
    assert!(
        scene.cast([0.0, 0.0, -2.0], [0.0, 0.0, 2.0], 32).is_none(),
        "the back face"
    );
    // OverlapCapsule (0x0082EC20) counts a mesh only where a triangle also meets the box between the caps' centres, half
    // sizes (radius, radius, p1.z - p0.z) (0x0082EDE5-0x0082EF3C, DAOLib #345): a squat capsule whose cap alone reaches
    // the floor does not overlap it, the box spanning -0.3 to -0.1; one whose box reaches it does.
    assert!(
        !scene.overlaps_capsule([0.0, 0.0, -0.2], 0.3, 0.1, 0.0, 32),
        "the cap alone"
    );
    assert!(
        scene.overlaps_capsule([0.0, 0.0, -0.2], 0.3, 0.5, 0.0, 32),
        "the box reaching the floor"
    );
    assert!(!scene.overlaps_capsule([0.0, 0.0, 1.0], 0.3, 0.1, 0.0, 32));
    // OverlapSphere (0x0082E980) has no such test: a sphere that touches the floor overlaps it.
    assert!(scene.overlaps_sphere([0.0, 0.0, -0.2], 0.3, 32), "a sphere touching");
    assert!(
        !scene.overlaps_sphere([0.0, 0.0, -0.4], 0.3, 32),
        "a sphere short of it"
    );
}

/// `NxScene::raycastClosestShape` as `PhysicsScene::RaycastClosestSegment` (0x0082DEB0) casts it, shape by shape as
/// PhysX 2.8.1 answers (PhysXCore.dll 2.8.1.21): a box the ray starts inside is not met at all (`BoxShape::raycast`
/// 0x1003A060: `NxRayAABBIntersect2` 0x1017A440 answers 0 for an origin within the bounds, 0x1017A602), so the ray goes
/// on to what lies beyond it; a sphere or a capsule the ray starts inside is met at the start (`SphereShape::raycast`
/// 0x100DE2E0 over the test at 0x101743E0, which writes the origin and time 0; `CapsuleShape::raycast` 0x1003ECB0,
/// whose nearer root below 0 is taken as 0 at 0x1003F03F), its normal from the centre or the axis to the start.
#[test]
fn the_closest_ray_from_inside_a_solid_misses_a_box_and_meets_a_sphere_or_capsule_at_its_start() {
    const SPHERE: &str = r#"<NxSphereShapeDesc radius="1"><NxShapeDesc>
        <NxGroupsMask bits0="32"/></NxShapeDesc></NxSphereShapeDesc>"#;
    const CAPSULE: &str = r#"<NxCapsuleShapeDesc radius="1" height="2"><NxShapeDesc>
        <NxGroupsMask bits0="32"/></NxShapeDesc></NxCapsuleShapeDesc>"#;
    let from_outside = |scene: &Collision| {
        let hit = scene.cast([-4.0, 0.0, 0.0], [4.0, 0.0, 0.0], 32).expect("entered");
        assert!((hit.distance - 3.0).abs() < 0.001, "{hit:?}");
    };
    let scene = level("", BOX, IDENTITY);
    from_outside(&scene);
    assert!(
        scene.cast([0.0; 3], [4.0, 0.0, 0.0], 32).is_none(),
        "from inside the box"
    );
    assert!(
        scene.cast([0.5, 0.25, 0.0], [0.5, 0.25, -4.0], 32).is_none(),
        "and downward"
    );
    // Two boxes of the level, at x 0 and x 3: from inside the first, the second's near face at x 2 is the closest hit.
    let two = format!(
        r#"{BOX}<NxBoxShapeDesc dimensions="1 1 1"><NxShapeDesc><localPose>1 0 0 0 1 0 0 0 1 3 0 0</localPose>
        <NxGroupsMask bits0="32"/></NxShapeDesc></NxBoxShapeDesc>"#
    );
    let hit = level("", &two, IDENTITY)
        .cast([0.0; 3], [6.0, 0.0, 0.0], 32)
        .expect("the box beyond");
    assert!((hit.distance - 2.0).abs() < 0.001, "{hit:?}");
    for round in [SPHERE, CAPSULE] {
        let scene = level("", round, IDENTITY);
        from_outside(&scene);
        let start = [0.5, 0.0, 0.0];
        let hit = scene.cast(start, [4.0, 0.0, 0.0], 32).expect("at the start");
        assert!(hit.distance < 0.001, "{hit:?}");
        assert!(
            (hit.point[0] - start[0]).abs() < 0.001 && hit.point[1].abs() < 0.001,
            "{hit:?}"
        );
        assert!(
            hit.normal[0] > 0.99,
            "from the centre or the axis to the start: {hit:?}"
        );
    }
    // Placeable sphere + capsule at the origin: both closest and all-rays (`RaycastAllSegment` 0x0082E420) hit at
    // distance 0 from inside.
    let mut prop_scene = Collision::new();
    let shapes = [
        paragon_formats::collision::Shape {
            kind: paragon_formats::collision::Kind::Sphere,
            radius: 1.0,
            mask: paragon_formats::collision::PLACEABLES,
            ..Default::default()
        },
        paragon_formats::collision::Shape {
            kind: paragon_formats::collision::Kind::Capsule,
            radius: 1.0,
            height: 2.0,
            mask: paragon_formats::collision::PLACEABLES,
            ..Default::default()
        },
    ];
    prop_scene
        .add_prop_parsed(&shapes, None, 0, [0.0; 3], [0.0, 0.0, 0.0, 1.0])
        .expect("round placeable");
    let (a, b) = ([0.0; 3], [3.0, 0.0, 0.0]);
    let closest = prop_scene
        .cast(a, b, paragon_formats::collision::PLACEABLES)
        .map(|h| h.distance);
    let front = prop_scene.cast_all(a, b, paragon_formats::collision::PLACEABLES, 8);
    assert_eq!((closest, front.len()), (Some(0.0), 2));
    assert!(front.iter().all(|hit| hit.distance == 0.0));
}

/// `TriangleMeshShape::raycast` (PhysXCore.dll 2.8.1.21 0x100F7CF0) culls a mesh's back faces unless its shape has
/// `NX_MESH_DOUBLE_SIDED` (0x100F802F..0x100F8045), which a level's shape takes from its file.
#[test]
fn the_closest_ray_meets_the_back_of_a_double_sided_mesh_shape_alone() {
    const FLOOR: &str = r#"<NxTriangleMeshDesc id="floor"><NxSimpleTriangleMesh>
        <points>-2 -2 0 2 -2 0 2 2 0 -2 2 0</points>
        <triangles>0 1 2 0 2 3</triangles></NxSimpleTriangleMesh></NxTriangleMeshDesc>"#;
    let shape = |double_sided: bool| {
        format!(
            r#"<NxTriangleMeshShapeDesc meshData="floor"><NxMeshShapeFlag id="meshFlags">
            <NX_MESH_SMOOTH_SPHERE_COLLISIONS>false</NX_MESH_SMOOTH_SPHERE_COLLISIONS>
            <NX_MESH_DOUBLE_SIDED>{double_sided}</NX_MESH_DOUBLE_SIDED></NxMeshShapeFlag>
            <NxShapeDesc><NxGroupsMask bits0="32"/></NxShapeDesc></NxTriangleMeshShapeDesc>"#
        )
    };
    let (above, below) = ([0.0, 0.0, 2.0], [0.0, 0.0, -2.0]);
    let single = level(FLOOR, &shape(false), IDENTITY);
    assert!(single.cast(above, below, 32).is_some());
    assert!(single.cast(below, above, 32).is_none());
    let double = level(FLOOR, &shape(true), IDENTITY);
    assert!(double.cast(above, below, 32).is_some());
    let hit = double.cast(below, above, 32).expect("the back face");
    assert!((hit.distance - 2.0).abs() < 0.001, "{hit:?}");
}

/// A tree's collision objects as `SpeedTreeInstance::CreatePhysicsActor` (0x005313E0) makes them: scaled by the instance,
/// a capsule stood up on the ground (its prototype's inner pose, 0x0052D380), the actor turned by the tree's heading, the
/// mask 0x01001020 (a ray with the camera's 0x1024 meets it, one with 0x4 does not).
#[test]
fn a_trees_collision_objects_stand_where_the_instance_puts_them() {
    use paragon_native::{TreeActor, TreeObject};
    use std::sync::Arc;
    let capsule = TreeObject {
        kind: 1,
        position: [0.0; 3],
        dimensions: [1.0, 6.0, 0.0],
        angles: [0.0; 3],
    };
    let mut scene = Collision::new();
    let added = scene.add_trees(&[TreeActor {
        objects: Arc::new(vec![capsule]),
        at: [10.0, 0.0, 0.0],
        yaw: 0.0,
        scale: 0.5,
    }]);
    assert_eq!(added, 1);
    // Radius 0.5, 3 m between the caps' centres, its centre at 0.5 + 1.5 = 2 m up.
    let hit = scene
        .cast([0.0, 0.0, 2.0], [20.0, 0.0, 2.0], 0x1024)
        .expect("the trunk is met");
    assert!((hit.point[0] - 9.5).abs() < 0.01, "met at {:?}", hit.point);
    assert!(
        scene.cast([0.0, 0.0, 3.9], [20.0, 0.0, 3.9], 0x1024).is_some(),
        "up to the top cap (0.5 + 3 + 0.5)"
    );
    assert!(
        scene.cast([0.0, 0.0, 4.2], [20.0, 0.0, 4.2], 0x1024).is_none(),
        "and no higher"
    );
    assert!(
        scene.cast([0.0, 0.0, 2.0], [20.0, 0.0, 2.0], 0x4).is_none(),
        "placeables' mask alone does not meet it"
    );

    // A box of half-extents 2 in x and 0.5 in y, turned a quarter about z by the heading: 0.5 in x.
    let mut scene = Collision::new();
    let box_object = TreeObject {
        kind: 2,
        position: [0.0, 0.0, 1.0],
        dimensions: [2.0, 0.5, 1.0],
        angles: [0.0; 3],
    };
    scene.add_trees(&[TreeActor {
        objects: Arc::new(vec![box_object]),
        at: [10.0, 0.0, 0.0],
        yaw: std::f32::consts::FRAC_PI_2,
        scale: 1.0,
    }]);
    let hit = scene
        .cast([0.0, 0.0, 1.0], [20.0, 0.0, 1.0], 0x1000)
        .expect("the box is met");
    assert!(
        (hit.point[0] - 9.5).abs() < 0.01,
        "turned, its half-extent along x is 0.5: met at {:?}",
        hit.point
    );
}

/// One tree at (10, 0, 0), unturned and unscaled, holding one capsule (`CapsuleShapePrototype::CapsuleShapePrototype`
/// 0x0052D380) of radius 0.5 and height 2 placed at `position` in the tree.
fn one_capsule_tree(position: [f32; 3]) -> Collision {
    use paragon_native::{TreeActor, TreeObject};
    let mut scene = Collision::new();
    let added = scene.add_trees(&[TreeActor {
        objects: std::sync::Arc::new(vec![TreeObject {
            kind: 1,
            position,
            dimensions: [0.5, 2.0, 0.0],
            angles: [0.0; 3],
        }]),
        at: [10.0, 0.0, 0.0],
        yaw: 0.0,
        scale: 1.0,
    }]);
    assert_eq!(added, 1);
    scene
}

/// The tree's mask, 0x01001020, has this bit.
const TREE_RAY: u32 = 0x1000;

/// 0x0052D380 builds a ShapePrototype of type 3, a capsule: its top is rounded. Straight down onto its axis a ray meets
/// the top at 3, but 0.3 off the axis it meets the cap lower, at 2.5 + sqrt(0.25 - 0.09) = 2.9. A box or cylinder would
/// be flat there.
#[test]
fn the_capsule_prototype_is_a_capsule_with_rounded_caps() {
    let scene = one_capsule_tree([0.0; 3]);
    let on_axis = scene
        .cast([10.0, 0.0, 10.0], [10.0, 0.0, -10.0], TREE_RAY)
        .expect("the top is met");
    assert!((on_axis.point[2] - 3.0).abs() < 0.01, "met at {:?}", on_axis.point);
    let off_axis = scene
        .cast([10.3, 0.0, 10.0], [10.3, 0.0, -10.0], TREE_RAY)
        .expect("the cap is met");
    assert!((off_axis.point[2] - 2.9).abs() < 0.01, "met at {:?}", off_axis.point);
}

/// The radius given (stored at +0xE0, 0x0052D3E2) is the capsule's radius in every direction across its axis.
#[test]
fn the_capsule_keeps_the_radius_it_is_given() {
    let scene = one_capsule_tree([0.0; 3]);
    let along_x = scene
        .cast([0.0, 0.0, 1.5], [20.0, 0.0, 1.5], TREE_RAY)
        .expect("met along x");
    assert!((along_x.point[0] - 9.5).abs() < 0.01, "met at {:?}", along_x.point);
    let along_y = scene
        .cast([10.0, -10.0, 1.5], [10.0, 10.0, 1.5], TREE_RAY)
        .expect("met along y");
    assert!((along_y.point[1] + 0.5).abs() < 0.01, "met at {:?}", along_y.point);
}

/// The height given (stored at +0xE4, 0x0052D3F3) is the distance between the caps' centres. With radius 0.5 and height
/// 2 the capsule reaches 0.5 + 2 + 0.5 = 3: a ray at 2.95 meets it and one at 3.05 does not.
#[test]
fn the_capsule_keeps_the_height_it_is_given() {
    let scene = one_capsule_tree([0.0; 3]);
    assert!(scene.cast([0.0, 0.0, 2.95], [20.0, 0.0, 2.95], TREE_RAY).is_some());
    assert!(scene.cast([0.0, 0.0, 3.05], [20.0, 0.0, 3.05], TREE_RAY).is_none());
}

/// The inner pose turns by -pi/2 about x (0x00AF6F68), laying the capsule's own y along z: it stands upright. A ray at
/// 2.6 meets it, though a capsule lying along y around 1.5 would reach only 2. A ray 1.2 to the side does not, though a
/// lying capsule would reach 1.5 there.
#[test]
fn the_capsules_inner_turn_stands_it_upright() {
    let scene = one_capsule_tree([0.0; 3]);
    assert!(
        scene.cast([0.0, 0.0, 2.6], [20.0, 0.0, 2.6], TREE_RAY).is_some(),
        "upright, it reaches 2.6"
    );
    assert!(
        scene.cast([0.0, 1.2, 1.5], [20.0, 1.2, 1.5], TREE_RAY).is_none(),
        "and is 0.5 wide, not 1.5 along y"
    );
}

/// The inner pose moves the capsule radius + height * 0.5 up z (the 0.5 at 0x00AE70F8): its centre is at 1.5 and its
/// bottom cap touches the ground at 0. Rising from below, a ray meets it at 0.
#[test]
fn the_capsules_inner_offset_stands_it_on_the_ground() {
    let scene = one_capsule_tree([0.0; 3]);
    let from_below = scene
        .cast([10.0, 0.0, -10.0], [10.0, 0.0, 10.0], TREE_RAY)
        .expect("the bottom is met");
    assert!(from_below.point[2].abs() < 0.01, "met at {:?}", from_below.point);
    let at_centre = scene
        .cast([0.0, 0.0, 1.5], [20.0, 0.0, 1.5], TREE_RAY)
        .expect("the centre is met");
    assert!(
        (at_centre.point[0] - 9.5).abs() < 0.01,
        "full radius at the centre: {:?}",
        at_centre.point
    );
}

/// `CreatePhysicsActor` (0x005313E0) applies the prototype's inner pose inside the object's own place, not around it. A
/// capsule placed at (0, 0, 1) has its bottom at 1 and its top at 4.
#[test]
fn the_capsules_inner_pose_is_taken_from_the_objects_place() {
    let scene = one_capsule_tree([0.0, 0.0, 1.0]);
    let from_below = scene
        .cast([10.0, 0.0, -10.0], [10.0, 0.0, 10.0], TREE_RAY)
        .expect("the bottom is met");
    assert!(
        (from_below.point[2] - 1.0).abs() < 0.01,
        "met at {:?}",
        from_below.point
    );
    let from_above = scene
        .cast([10.0, 0.0, 10.0], [10.0, 0.0, -10.0], TREE_RAY)
        .expect("the top is met");
    assert!(
        (from_above.point[2] - 4.0).abs() < 0.01,
        "met at {:?}",
        from_above.point
    );
}

/// The all-shapes ray asks each shape once: PhysX 2.8.1's `Scene::raycastAllShapes` callback (PhysXCore.dll
/// 0x100CCE20) calls the shape's raycast with one `NxRaycastHit` and hands that one hit to the report, so a triangle
/// mesh shape answers with its nearest front face alone however many of its faces the ray crosses, and two mesh shapes
/// answer once each.
///
/// The walls stand across x: one at 2 facing +x (its back to a ray along +x), one 0.2 mm behind it facing -x, and one
/// at 6 facing -x.
#[test]
fn cast_all_reports_the_nearest_front_face_of_each_mesh_shape_once() {
    const NEAR_WALLS: &str = "2 -2 -2  2 2 -2  2 2 3  2 -2 3  2.0002 -2 -2  2.0002 2 -2  2.0002 2 3  2.0002 -2 3";
    const NEAR_FACES: &str = "0 1 2  0 2 3  4 6 5  4 7 6";
    const FAR_WALL: &str = "6 -2 -2  6 2 -2  6 2 3  6 -2 3";
    let mesh = |id: &str, points: &str, triangles: &str| {
        format!(
            r#"<NxTriangleMeshDesc id="{id}"><NxSimpleTriangleMesh><points>{points}</points>
            <triangles>{triangles}</triangles></NxSimpleTriangleMesh></NxTriangleMeshDesc>"#
        )
    };
    let shape = |id: &str| {
        format!(
            r#"<NxTriangleMeshShapeDesc meshData="{id}"><NxShapeDesc>
            <NxGroupsMask bits0="32"/></NxShapeDesc></NxTriangleMeshShapeDesc>"#
        )
    };
    let (from, to) = ([0.0, 0.0, 0.0], [10.0, 0.0, 0.0]);

    // One shape of all three walls: the back face ahead does not hide the front face 0.2 mm on, and the front face
    // at 6 is the same shape's second, which is not reported.
    let one = level(
        &mesh(
            "walls",
            &format!("{NEAR_WALLS}  {FAR_WALL}"),
            &format!("{NEAR_FACES}  8 10 9  8 11 10"),
        ),
        &shape("walls"),
        IDENTITY,
    );
    for hits in [one.cast_all(from, to, 32, 8), one.cast_all_ray(from, to, 32, 8)] {
        assert_eq!(hits.len(), 1, "one mesh shape, its nearest front face: {hits:?}");
        assert!((hits[0].distance - 2.0002).abs() < 1e-3, "{hits:?}");
    }

    // The same walls as two shapes of one actor: each reports its own nearest front face, nearest first.
    let two = level(
        &format!(
            "{}{}",
            mesh("near", NEAR_WALLS, NEAR_FACES),
            mesh("far", FAR_WALL, "0 2 1  0 3 2")
        ),
        &format!("{}{}", shape("near"), shape("far")),
        IDENTITY,
    );
    for hits in [two.cast_all(from, to, 32, 8), two.cast_all_ray(from, to, 32, 8)] {
        assert_eq!(hits.len(), 2, "two mesh shapes, one hit each: {hits:?}");
        assert!((hits[0].distance - 2.0002).abs() < 1e-3, "{hits:?}");
        assert!((hits[1].distance - 6.0).abs() < 1e-3, "{hits:?}");
    }
}

#[test]
fn sdk_controller_reuses_pooled_obstacle_controllers_across_varying_counts() {
    let mut scene = controller_floor(false);
    let movement = controller_move([3.0, 0.0, -9.81]);

    // Grow high-water mark to 3 obstacles; nearest at x = 1.5 blocks.
    let three = [
        [1.5, 0.0, 0.4, 0.9, 0.3],
        [4.0, 0.0, 0.4, 0.9, 0.3],
        [6.0, 0.0, 0.4, 0.9, 0.3],
    ];
    assert!(scene.move_controller(movement, &three).unwrap().centre[0] < 1.0);

    // Shrink to 1 obstacle further out at x = 2.5: parked controllers must not block at x = 1.5.
    let one = [[2.5, 0.0, 0.4, 0.9, 0.3]];
    let moved = scene.move_controller(movement, &one).unwrap();
    assert!(
        moved.centre[0] > 1.5 && moved.centre[0] < 2.1,
        "blocked only at 2.5: {moved:?}"
    );

    // Shrink to 0 obstacles: full 3 m move succeeds.
    let clear = scene.move_controller(movement, &[]).unwrap();
    assert!((clear.centre[0] - 3.0).abs() < 0.02, "all parked: {clear:?}");

    // Grow back to 2 obstacles (reusing pooled slots): blocked by second slot at x = 1.6.
    let two = [[5.0, 0.0, 0.4, 0.9, 0.3], [1.6, 0.0, 0.4, 0.9, 0.3]];
    assert!(scene.move_controller(movement, &two).unwrap().centre[0] < 1.1);
}

#[test]
fn a_low_square_lip_across_a_walkable_floor_does_not_trap_small_steps() {
    // The last tread of the cellar stair has a raised, nonwalkable edge. The normal on the
    // rounded bottom of a moving capsule changes with the distance advanced in one frame.
    let mut scene = level(
        "",
        concat!(
            r#"<NxBoxShapeDesc dimensions="20 20 0.5"><NxShapeDesc><localPose>1 0 0 0 1 0 0 0 1 0 0 -0.5</localPose><NxGroupsMask bits0="33554464"/></NxShapeDesc></NxBoxShapeDesc>"#,
            r#"<NxBoxShapeDesc dimensions="0.2 2 0.085"><NxShapeDesc><localPose>1 0 0 0 1 0 0 0 1 1 0 0.085</localPose><NxGroupsMask bits0="16777248"/></NxShapeDesc></NxBoxShapeDesc>"#,
        ),
        IDENTITY,
    );
    for pace in [0.05, 0.1, 0.2] {
        let mut centre = [0., 0., 0.8];
        for _ in 0..(2.0_f32 / pace) as usize {
            centre = scene
                .move_controller(
                    ControllerMove {
                        centre,
                        radius: 0.21,
                        height: 0.98,
                        ..controller_move([pace, 0., -9.81])
                    },
                    &[],
                )
                .unwrap()
                .centre;
        }
        assert!(
            centre[0] > 1.7 && (centre[2] - 0.8).abs() < 0.02,
            "pace {pace} ended at {centre:?}"
        );
    }
}

/// A kerb across the floor, a triangle mesh 0.36 m high: the capsule steps over it within its 0.5 m step and comes down
/// beyond, whatever its mask (Nonwalkable 0x01000020, Walkable 0x02000020 or the static bit alone), and with a 0.2 m
/// step it is a wall (the step is counted from the capsule's bottom, which stands the 0.1 m skin over the floor). The exe's move reads no mask and no walk grid (`CCCreature::UpdateController` 0x006B6880); a
/// mesh's triangle is judged by NxCharacter's own tests, which PhysX 5 makes of it too (DAOLib dev/PATHFINDING.md,
/// "moveCharacter"). Ostagar's ramp has such an end of a side wall's mesh, 0.36 m high where a path crosses it.
#[test]
fn a_low_kerb_mesh_is_stepped_over_whatever_its_mask() {
    const TOP: f32 = 0.36;
    const FLOOR: &str = r#"<NxBoxShapeDesc dimensions="20 20 0.5"><NxShapeDesc><localPose>1 0 0 0 1 0 0 0 1 0 0 -0.5</localPose><NxGroupsMask bits0="33554464"/></NxShapeDesc></NxBoxShapeDesc>"#;
    let meshes = format!(
        r#"<NxTriangleMeshDesc id="kerb"><NxSimpleTriangleMesh>
        <points>0.75 -1 0 1.25 -1 0 1.25 1 0 0.75 1 0 0.75 -1 {TOP} 1.25 -1 {TOP} 1.25 1 {TOP} 0.75 1 {TOP}</points>
        <triangles>4 5 6 4 6 7 0 3 7 0 7 4 1 5 6 1 6 2 0 4 5 0 5 1 3 2 6 3 6 7</triangles>
        </NxSimpleTriangleMesh></NxTriangleMeshDesc>"#
    );
    for bits in [0x0100_0020, 0x0200_0020, 0x20] {
        for (step, crosses) in [(0.5, true), (0.2, false)] {
            let kerb = format!(
                r#"<NxTriangleMeshShapeDesc meshData="kerb"><NxShapeDesc><NxGroupsMask bits0="{bits}"/></NxShapeDesc></NxTriangleMeshShapeDesc>"#
            );
            let mut scene = level(&meshes, &format!("{kerb}{FLOOR}"), IDENTITY);
            let mut centre = [0., 0., 0.8];
            let mut peak = centre[2];
            for _ in 0..40 {
                centre = scene
                    .move_controller(
                        ControllerMove {
                            centre,
                            radius: 0.21,
                            height: 0.98,
                            step_offset: step,
                            ..controller_move([0.05, 0., -9.81])
                        },
                        &[],
                    )
                    .unwrap()
                    .centre;
                peak = peak.max(centre[2]);
            }
            let case = format!("bits {bits:#x}, step {step}: {centre:?}, peak {peak}");
            assert!((centre[2] - 0.8).abs() < 0.03, "{case}");
            if crosses {
                assert!(centre[0] > 1.9 && (peak - 0.8 - TOP).abs() < 0.03, "{case}");
            } else {
                assert!(centre[0] < 0.75 && peak < 0.83, "{case}");
            }
        }
    }
}

/// A log within the step (a capsule of radius 0.2 lying on the floor): NxCharacter 2.8 judges the down pass's touch of
/// a primitive by the hit normal. Where the capsule's bottom first comes down on the log far out on its rounded side
/// (a short move a frame), that normal is steeper than the slope limit, the move is run again as the walk experiment
/// and the log is a wall; where it first comes down well over it (a long move), the normal is within the limit and the
/// capsule climbs (DAOLib dev/PATHFINDING.md, "moveCharacter"). PhysX 5 makes no such test of a capsule or a sphere
/// (HitReport in native/physx_queries.cpp). A box kerb 0.29 m high PhysX 5 tessellates and judges as triangles, by its
/// faces, so it is a step at either pace. The mask plays no part.
#[test]
fn a_logs_edge_is_judged_by_its_hit_normal_and_a_boxs_by_its_faces() {
    const FLOOR: &str = r#"<NxBoxShapeDesc dimensions="20 20 0.5"><NxShapeDesc><localPose>1 0 0 0 1 0 0 0 1 0 0 -0.5</localPose><NxGroupsMask bits0="33554464"/></NxShapeDesc></NxBoxShapeDesc>"#;
    // The box's near face at x 0.75, the log's axis along y at x 1.0.
    const BOX: &str = r#"<NxBoxShapeDesc dimensions="0.25 1 0.145"><NxShapeDesc><localPose>1 0 0 0 1 0 0 0 1 1 0 0.145</localPose><NxGroupsMask bits0="16777248"/></NxShapeDesc></NxBoxShapeDesc>"#;
    const LOG: &str = r#"<NxCapsuleShapeDesc radius="0.2" height="2.0"><NxShapeDesc><localPose>1 0 0 0 1 0 0 0 1 1 0 0.2</localPose><NxGroupsMask bits0="16777248"/></NxShapeDesc></NxCapsuleShapeDesc>"#;
    for (name, shape, pace, crosses) in [
        ("box", BOX, 0.05, true),
        ("box", BOX, 0.2, true),
        ("log", LOG, 0.05, false),
        ("log", LOG, 0.2, true),
    ] {
        let mut scene = level("", &format!("{shape}{FLOOR}"), IDENTITY);
        let mut centre = [0., 0., 0.8];
        let mut peak = centre[2];
        for _ in 0..(2.4 / pace) as usize {
            centre = scene
                .move_controller(
                    ControllerMove {
                        centre,
                        radius: 0.21,
                        height: 0.98,
                        ..controller_move([pace, 0., -9.81])
                    },
                    &[],
                )
                .unwrap()
                .centre;
            peak = peak.max(centre[2]);
        }
        let case = format!("{name} at {pace}: {centre:?}, peak {peak}");
        assert!((centre[2] - 0.8).abs() < 0.03, "{case}");
        if crosses {
            assert!(centre[0] > 1.9 && peak > 0.8 + 0.2, "{case}");
        } else {
            assert!(centre[0] < 0.75 && peak < 0.8 + 0.03, "{case}");
        }
    }
}
