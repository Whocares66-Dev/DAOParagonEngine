//! `PhysicsScene::SweepCapsule` (0x0082F600) tests.

use super::{
    CREATURES, Collision, PLACEABLES, STATIC_GEOMETRY, TREE_MASK, UNTURNED, box_part, near3, placeable, spheres,
};

/// The height in z of the capsule `PhysicsScene::SweepCapsule` 0x0082F600 sweeps: the start plus (0, 0, the float
/// at 0x00AE7BD8) is its second end (0x0082F694-0x0082F6AE).
const SWEEP_CAPSULE_HEIGHT: f32 = 0.1;
/// The camera's capsule radius (the pull-in's 0.25, 0x006C3710).
const SWEEP_RADIUS: f32 = 0.25;

/// The centre the camera's sweep from the origin along x to `to_x` makes of its nearest hit, under `mask`.
fn swept_along_x(scene: &Collision, to_x: f32, radius: f32, mask: u32) -> Option<[f32; 3]> {
    scene.sweep_capsule([0.0; 3], [to_x, 0.0, 0.0], radius, SWEEP_CAPSULE_HEIGHT, mask)
}

/// `PhysicsScene::SweepCapsule` 0x0082F600: the capsule runs from the start up to the start plus (0, 0, 0.1)
/// (0x0082F6AE), of the radius passed (0x0082F76A): a sphere 1.2 above its top end and one 1.2 below its bottom end
/// are within 1.25 and touched, ones 1.3 off are not.
#[test]
fn sweep_capsule_sweeps_a_capsule_from_the_start_up_by_its_height() {
    for (z, touched) in [(1.3, true), (1.4, false), (-1.2, true), (-1.3, false)] {
        let mut scene = Collision::new();
        spheres(&mut scene, &[[10.0, 0.0, z]]);
        assert_eq!(
            swept_along_x(&scene, 20.0, SWEEP_RADIUS, TREE_MASK).is_some(),
            touched,
            "a sphere at z {z}"
        );
    }
}

/// `PhysicsScene::SweepCapsule` 0x0082F600: the radius is the caller's (0x0082F76A): a wider capsule stops sooner
/// against the same sphere, at 10 - 1 - radius.
#[test]
fn sweep_capsule_is_of_the_radius_passed() {
    let mut scene = Collision::new();
    spheres(&mut scene, &[[10.0, 0.0, 0.0]]);
    for radius in [SWEEP_RADIUS, 0.5] {
        let centre = swept_along_x(&scene, 20.0, radius, TREE_MASK).expect("the sphere");
        assert!(near3(centre, [9.0 - radius, 0.0, 0.0]), "radius {radius}: {centre:?}");
    }
}

/// `PhysicsScene::SweepCapsule` 0x0082F600 moves the capsule along end - start (0x0082F7F2): a shape behind the
/// start or past the end is not touched, and an end at the start sweeps nowhere.
#[test]
fn sweep_capsule_moves_along_end_less_start() {
    let mut scene = Collision::new();
    spheres(&mut scene, &[[-10.0, 0.0, 0.0], [30.0, 0.0, 0.0]]);
    assert!(swept_along_x(&scene, 20.0, SWEEP_RADIUS, TREE_MASK).is_none());
    assert!(swept_along_x(&scene, 0.0, SWEEP_RADIUS, TREE_MASK).is_none());
    let back = scene
        .sweep_capsule(
            [0.0; 3],
            [-20.0, 0.0, 0.0],
            SWEEP_RADIUS,
            SWEEP_CAPSULE_HEIGHT,
            TREE_MASK,
        )
        .expect("the sphere behind, swept toward");
    assert!(near3(back, [-8.75, 0.0, 0.0]), "{back:?}");
}

/// `PhysicsScene::SweepCapsule` 0x0082F600 puts the caller's mask in the sweep's groups mask (0x0082F7EF): a shape
/// is touched when its bits share one with the mask and not otherwise, though it lies in the way.
#[test]
fn sweep_capsule_touches_only_the_shapes_the_mask_meets() {
    let mut scene = Collision::new();
    spheres(&mut scene, &[[10.0, 0.0, 0.0]]);
    assert!(swept_along_x(&scene, 20.0, SWEEP_RADIUS, STATIC_GEOMETRY).is_some());
    assert!(swept_along_x(&scene, 20.0, SWEEP_RADIUS, CREATURES).is_none());
    assert!(swept_along_x(&scene, 20.0, SWEEP_RADIUS, PLACEABLES).is_none());
    placeable(
        &mut scene,
        &[box_part(PLACEABLES, [0.0; 3], [1.0; 3])],
        [5.0, 0.0, 0.0],
        UNTURNED,
    );
    let prop = swept_along_x(&scene, 20.0, SWEEP_RADIUS, PLACEABLES).expect("the placeable");
    assert!(near3(prop, [3.75, 0.0, 0.0]), "{prop:?}");
    let tree = swept_along_x(&scene, 20.0, SWEEP_RADIUS, STATIC_GEOMETRY).expect("the tree");
    assert!(
        near3(tree, [8.75, 0.0, 0.0]),
        "the placeable is not in the way: {tree:?}"
    );
}

/// `PhysicsScene::SweepCapsule` 0x0082F600 sweeps static and dynamic shapes and reports every hit (flags 0xB,
/// 0x0082F80C): the level's shapes and a placeable's both, from which the camera's caller (0x006490B0) takes the
/// nearest, whichever was added first.
#[test]
fn sweep_capsule_reports_the_levels_shapes_and_the_placeables_both() {
    let both = STATIC_GEOMETRY | PLACEABLES;
    let mut scene = Collision::new();
    spheres(&mut scene, &[[20.0, 0.0, 0.0]]);
    placeable(
        &mut scene,
        &[box_part(PLACEABLES, [0.0; 3], [1.0; 3])],
        [10.0, 0.0, 0.0],
        UNTURNED,
    );
    let centre = swept_along_x(&scene, 40.0, SWEEP_RADIUS, both).expect("the placeable, nearer");
    assert!(near3(centre, [8.75, 0.0, 0.0]), "{centre:?}");

    let mut scene = Collision::new();
    spheres(&mut scene, &[[10.0, 0.0, 0.0]]);
    placeable(
        &mut scene,
        &[box_part(PLACEABLES, [0.0; 3], [1.0; 3])],
        [20.0, 0.0, 0.0],
        UNTURNED,
    );
    let centre = swept_along_x(&scene, 40.0, SWEEP_RADIUS, both).expect("the tree, nearer");
    assert!(near3(centre, [8.75, 0.0, 0.0]), "{centre:?}");
}

/// `PhysicsScene::SweepCapsule` 0x0082F600 reports every shape it touches, not only the first in the scene
/// (flags 0xB, 0x0082F80C): of three spheres in a row the nearest is the one the camera's caller is given.
#[test]
fn sweep_capsule_reports_every_shape_it_touches() {
    let mut scene = Collision::new();
    spheres(&mut scene, &[[30.0, 0.0, 0.0], [20.0, 0.0, 0.0], [10.0, 0.0, 0.0]]);
    let centre = swept_along_x(&scene, 40.0, SWEEP_RADIUS, TREE_MASK).expect("a sphere");
    assert!(near3(centre, [8.75, 0.0, 0.0]), "{centre:?}");
}

/// `PhysicsScene::SweepCapsule` 0x0082F600 reports each hit's contact (+0x18) and normal (+0x24)
/// (0x0082F913-0x0082F967), which the camera's caller makes contact + normal * radius: the centre of the capsule
/// where it touched. A sphere off to the side is touched on its flank, the capsule still on its line: (10 -
/// sqrt(1.25^2 - 1), 0, 0).
#[test]
fn sweep_capsule_hit_is_its_contact_and_normal() {
    let mut scene = Collision::new();
    spheres(&mut scene, &[[10.0, 1.0, 0.0]]);
    let centre = swept_along_x(&scene, 20.0, SWEEP_RADIUS, TREE_MASK).expect("the sphere's flank");
    assert!(near3(centre, [9.25, 0.0, 0.0]), "{centre:?}");
}

/// `PhysicsScene::SweepCapsule` 0x0082F600 answers whether any hit was recorded (0x0082F9D2): none in an empty
/// scene or one whose shapes are out of the way.
#[test]
fn sweep_capsule_answers_nothing_where_it_touches_nothing() {
    let mut scene = Collision::new();
    assert!(swept_along_x(&scene, 20.0, SWEEP_RADIUS, u32::MAX).is_none());
    spheres(&mut scene, &[[10.0, 5.0, 0.0]]);
    assert!(swept_along_x(&scene, 20.0, SWEEP_RADIUS, u32::MAX).is_none());
    assert!(swept_along_x(&scene, 20.0, SWEEP_RADIUS, TREE_MASK).is_none());
}

#[test]
fn proof_capsule_overlap_needs_both_tests_on_the_same_mesh_shape() {
    // PhysicsScene::OverlapCapsule (0x0082EC20) calls overlapAABBTriangles on each reported NxShape.
    // The low floor hits only the capsule. The triangle in the box corner misses the capsule.
    let xml = r#"<NXUSTREAM2><NxuPhysicsCollection sdkVersion="281" nxuVersion="103">
      <NxTriangleMeshDesc id="low"><NxSimpleTriangleMesh>
        <points>-2 -2 -0.3 2 -2 -0.3 0 2 -0.3</points><triangles>0 1 2</triangles>
      </NxSimpleTriangleMesh></NxTriangleMeshDesc>
      <NxTriangleMeshDesc id="corner"><NxSimpleTriangleMesh>
        <points>0.8 0.8 0 1.2 0.8 0 0.8 1.2 0</points><triangles>0 1 2</triangles>
      </NxSimpleTriangleMesh></NxTriangleMeshDesc>
      <NxSceneDesc><NxActorDesc hasBody="false">
        <NxTriangleMeshShapeDesc meshData="low"><NxShapeDesc><NxGroupsMask bits0="32"/>
        </NxShapeDesc></NxTriangleMeshShapeDesc>
        <NxTriangleMeshShapeDesc meshData="corner"><NxShapeDesc><NxGroupsMask bits0="32"/>
        </NxShapeDesc></NxTriangleMeshShapeDesc>
      </NxActorDesc></NxSceneDesc></NxuPhysicsCollection></NXUSTREAM2>"#;
    let mut bytes = ((xml.len() + 16) as u32).to_le_bytes().to_vec();
    bytes.extend_from_slice(&(xml.len() as u32).to_le_bytes());
    bytes.extend_from_slice(xml.as_bytes());
    bytes.extend_from_slice(&[0; 8]);
    let mut scene = Collision::new();
    assert_eq!(scene.add_level(&bytes).unwrap(), 2);
    assert!(!scene.overlaps_capsule([0.0; 3], 1.0, 0.1, 0.0, STATIC_GEOMETRY));
}

/// PhysX 2.8.1 `TriangleMeshShape::sweepCapsule` (0x100edf70 -> `sweepCapsuleTriangle` 0x100e8670, flags = 7)
/// culls backfaces (`dot(N, motion) >= 0`); `Mesh::Sweep` and `Mesh::SweepAll` honour `doubleSided`, and all
/// 9,176 `.opf` + 24,908 `.arl` shipped mesh shapes have `doubleSided = false`. Sweeping into a single-sided wall
/// hits from the front and passes cleanly through from the back across `sweep_capsule`, `sweep_first`, and
/// `sweep_static`.
#[test]
fn mesh_sweeps_cull_backfaces_like_physx_2_8() {
    let xml = r#"<NXUSTREAM2><NxuPhysicsCollection sdkVersion="281" nxuVersion="103">
      <NxTriangleMeshDesc id="wall"><NxSimpleTriangleMesh>
        <points>2 -2 -2  2 2 -2  2 2 3  2 -2 3</points>
        <triangles>0 2 1  0 3 2</triangles>
      </NxSimpleTriangleMesh></NxTriangleMeshDesc>
      <NxSceneDesc><NxActorDesc hasBody="false" userProperties="0,0">
        <NxTriangleMeshShapeDesc meshData="wall"><NxShapeDesc><NxGroupsMask bits0="32"/>
        </NxShapeDesc></NxTriangleMeshShapeDesc>
      </NxActorDesc></NxSceneDesc></NxuPhysicsCollection></NXUSTREAM2>"#;
    let mut bytes = ((xml.len() + 28) as u32).to_le_bytes().to_vec();
    bytes.extend_from_slice(&(xml.len() as u32).to_le_bytes());
    bytes.extend_from_slice(xml.as_bytes());
    for word in [0_u32, 1, 0, 0, 0] {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    let mut scene = Collision::new();
    assert_eq!(scene.add_level(&bytes).unwrap(), 1);

    // Front face (normal -X): all three sweep queries hit when moving +X.
    let cam = scene
        .sweep_capsule(
            [0.0; 3],
            [4.0, 0.0, 0.0],
            SWEEP_RADIUS,
            SWEEP_CAPSULE_HEIGHT,
            STATIC_GEOMETRY,
        )
        .expect("front-facing wall stops camera sweep");
    assert!(near3(cam, [1.75, 0.0, 0.0]), "{cam:?}");
    let first = scene
        .sweep_first([0.0; 3], 1.0, 0.4, [4.0, 0.0, 0.0], STATIC_GEOMETRY, &[])
        .expect("front-facing wall stops sweep_first");
    assert!(
        (first.point[0] - 2.0).abs() < 0.01 && first.normal[0] < -0.99,
        "{first:?}"
    );
    let particle = scene
        .sweep_static([0.0; 3], 0.2, [4.0, 0.0, 0.0])
        .expect("front-facing wall stops sweep_static");
    assert!(
        (particle.t - 0.45).abs() < 0.01 && particle.normal[0] < -0.99,
        "{particle:?}"
    );

    // Back face (moving -X along the normal): all three sweep queries pass cleanly through.
    assert!(
        scene
            .sweep_capsule(
                [4.0, 0.0, 0.0],
                [0.0; 3],
                SWEEP_RADIUS,
                SWEEP_CAPSULE_HEIGHT,
                STATIC_GEOMETRY
            )
            .is_none(),
        "backface culled in sweep_capsule"
    );
    assert!(
        scene
            .sweep_first([4.0, 0.0, 0.0], 1.0, 0.4, [-4.0, 0.0, 0.0], STATIC_GEOMETRY, &[])
            .is_none(),
        "backface culled in sweep_first"
    );
    assert!(
        scene.sweep_static([4.0, 0.0, 0.0], 0.2, [-4.0, 0.0, 0.0]).is_none(),
        "backface culled in sweep_static"
    );
}

/// Controller walk-experiment parity:
/// - Static steep wall already resolved by PhysX 5's internal pass slides cleanly and preserves collision flags.
/// - Non-rising steep sphere slides cleanly along Y when walked into diagonally without getting stuck or climbing.
/// - Kinematic mesh ramp blocks climbing when steep (> 60 deg) and becomes walkable when rotated flat.
#[test]
fn controller_move_preserves_static_wall_slide_and_slides_along_steep_non_static_obstacles() {
    use super::super::ControllerMove;
    use super::KINEMATIC;
    use paragon_formats::collision::{Kind, Shape, TriangleMesh};

    let move_at = |centre: [f32; 3], motion: [f32; 3], mask: u32| ControllerMove {
        centre,
        radius: 0.3,
        height: 0.9,
        motion,
        step_offset: 0.5,
        contact_offset: 0.1,
        slope_limit: 0.500_001_7,
        min_distance: 0.001,
        elapsed: 1.0 / 30.0,
        mask,
    };

    let pack_level = |body: &str| {
        let xml = format!(
            r#"<NXUSTREAM2><NxuPhysicsCollection sdkVersion="281" nxuVersion="103">{body}</NxuPhysicsCollection></NXUSTREAM2>"#
        );
        let mut bytes = ((xml.len() + 16) as u32).to_le_bytes().to_vec();
        bytes.extend_from_slice(&(xml.len() as u32).to_le_bytes());
        bytes.extend_from_slice(xml.as_bytes());
        bytes.extend_from_slice(&[0; 8]);
        let mut scene = Collision::new();
        assert!(scene.add_level(&bytes).unwrap() > 0);
        scene
    };

    // Static floor + tall vertical static mesh wall at x = 1.0 facing -X.
    let mut wall_scene = pack_level(
        r#"<NxTriangleMeshDesc id="wall"><NxSimpleTriangleMesh>
          <points>1 -5 0  1 5 0  1 5 3  1 -5 3</points>
          <triangles>0 2 1  0 3 2</triangles>
        </NxSimpleTriangleMesh></NxTriangleMeshDesc>
        <NxSceneDesc><NxActorDesc hasBody="false">
          <NxBoxShapeDesc dimensions="20 20 0.5"><NxShapeDesc>
            <localPose>1 0 0 0 1 0 0 0 1 0 0 -0.5</localPose><NxGroupsMask bits0="32"/>
          </NxShapeDesc></NxBoxShapeDesc>
          <NxTriangleMeshShapeDesc meshData="wall"><NxShapeDesc><NxGroupsMask bits0="32"/>
          </NxShapeDesc></NxTriangleMeshShapeDesc>
        </NxActorDesc></NxSceneDesc>"#,
    );
    // The side pass stops the contact offset short of the wall along its own motion, not along the wall's normal
    // (PhysX 5.9 `SweepTest::doSweepTest` advances `C.mDistance - mContactOffset` along the sweep, as nxcharacter.dll's
    // `DoSweepTest` 0x10005010 advances to the touch less the skin), so the gap it leaves to the wall is the offset
    // times the motion's share across the wall, and the slide along the wall keeps that x.
    let (motion, wall_x) = ([0.5_f32, 0.4, -9.81], 1.0);
    let moving = move_at([0.55, 0.0, 0.85], motion, STATIC_GEOMETRY);
    let across = motion[0] / motion[0].hypot(motion[1]);
    let stop = wall_x - moving.radius - moving.contact_offset * across;
    let slid = wall_scene.move_controller(moving, &[]).unwrap();
    assert!(
        (slid.centre[0] - stop).abs() < 1e-3 && slid.centre[1] > 0.35,
        "stops at {stop}: {slid:?}"
    );
    assert!((slid.centre[2] - 0.85).abs() < 0.02, "{slid:?}");
    assert_ne!(slid.flags & 1, 0, "side collision flag kept: {slid:?}");
    assert_ne!(slid.flags & 4, 0, "down collision flag kept: {slid:?}");

    // Static floor + steep sphere whose equator lies below the capsule's centre (z = 0.5 vs 0.85).
    let mut sphere_scene = pack_level(
        r#"<NxSceneDesc><NxActorDesc hasBody="false">
          <NxBoxShapeDesc dimensions="20 20 0.5"><NxShapeDesc>
            <localPose>1 0 0 0 1 0 0 0 1 0 0 -0.5</localPose><NxGroupsMask bits0="32"/>
          </NxShapeDesc></NxBoxShapeDesc>
          <NxSphereShapeDesc radius="0.8"><NxShapeDesc>
            <localPose>1 0 0 0 1 0 0 0 1 1.5 0 0.5</localPose><NxGroupsMask bits0="32"/>
          </NxShapeDesc></NxSphereShapeDesc>
        </NxActorDesc></NxSceneDesc>"#,
    );
    let mut centre = [0.3, 0.0, 0.85];
    for _ in 0..4 {
        centre = sphere_scene
            .move_controller(move_at(centre, [0.2, 0.2, -9.81], STATIC_GEOMETRY), &[])
            .unwrap()
            .centre;
    }
    assert!(
        centre[1] > 0.5 && (centre[2] - 0.85).abs() < 0.04,
        "diagonal walk against steep sphere slides cleanly without climbing: {centre:?}"
    );

    // Kinematic mesh ramp: blocks climbing at 70 deg, walkable once lowered flat to a 0.25 m bridge.
    let mut ramp_scene = pack_level(
        r#"<NxSceneDesc><NxActorDesc hasBody="false">
          <NxBoxShapeDesc dimensions="20 20 0.5"><NxShapeDesc>
            <localPose>1 0 0 0 1 0 0 0 1 0 0 -0.5</localPose><NxGroupsMask bits0="32"/>
          </NxShapeDesc></NxBoxShapeDesc>
        </NxActorDesc></NxSceneDesc>"#,
    );
    let deck = TriangleMesh {
        id: String::new(),
        points: vec![[-2.0, -2.0, 0.0], [2.0, -2.0, 0.0], [2.0, 2.0, 0.0], [-2.0, 2.0, 0.0]],
        triangles: vec![[0, 1, 2], [0, 2, 3]],
    };
    let prop = ramp_scene
        .add_prop_parsed(
            &[Shape {
                kind: Kind::Mesh,
                mask: PLACEABLES,
                mesh: deck,
                object_type: KINEMATIC,
                node: "bridge".into(),
                ..Shape::default()
            }],
            Some(0),
            0,
            [0.0; 3],
            UNTURNED,
        )
        .unwrap();
    let half = (-70.0_f32).to_radians() * 0.5;
    let steep_turn = [0.0, half.sin(), 0.0, half.cos()];
    ramp_scene.set_prop_node_pose(prop, "bridge", steep_turn, [1.5, 0.0, 0.5]);
    let mut centre = [0.0, 0.0, 0.85];
    for _ in 0..15 {
        centre = ramp_scene
            .move_controller(move_at(centre, [0.15, 0.0, -9.81], STATIC_GEOMETRY | PLACEABLES), &[])
            .unwrap()
            .centre;
    }
    assert!(
        centre[0] < 1.3 && centre[2] < 0.95,
        "70 deg kinematic mesh ramp blocks climbing: {centre:?}"
    );

    // Lower bridge flat to z = 0.25 (spanning x in [1, 5]): capsule steps onto it and crosses.
    ramp_scene.set_prop_node_pose(prop, "bridge", UNTURNED, [3.0, 0.0, 0.25]);
    let mut centre = [0.0, 0.0, 0.85];
    for _ in 0..15 {
        centre = ramp_scene
            .move_controller(move_at(centre, [0.15, 0.0, -9.81], STATIC_GEOMETRY | PLACEABLES), &[])
            .unwrap()
            .centre;
    }
    assert!(
        centre[0] > 1.8 && (centre[2] - 1.10).abs() < 0.04,
        "flat kinematic mesh bridge is walked onto: {centre:?}"
    );
}

/// `PhysicsScene::SweepCapsule` (0x0082F600, `NX_SF_ALL_HITS`) reports at least one hit per original `NxShape`, and
/// `World::SweepCapsuleNearest` (0x006490B0) picks the hit whose contact point is nearest `from` (not the earliest
/// sweep distance). Two level mesh shapes sharing the same merge key (`bits0`, `room`, `sound`, `doubleSided`,
/// `flags`, `recorded`) are cooked into one merged mesh, yet `sweep_capsule` must still report both shapes' hits:
/// - `front`: vertical wall at x = 1.0 facing -X -> touched earlier at d = 0.75, contact (1.0, 0.0, z), |P| >= 1.00 m.
/// - `flank`: angled wall through (0.92, 0.24, 0) with unit normal (-0.28, -0.96, 0) -> touched later at d = 0.85,
///   contact (0.92, 0.24, z), |P| ~= 0.95 m < 1.00 m -> `Pick::Nearest` chooses `flank` (centre [0.85, 0.0, z]).
///
/// Also exercises the >256 overlapping-triangle buffer-growth path in `OverlapTriangles` (`Mesh::SweepAll`).
#[test]
fn sweep_capsule_reports_per_original_shape_hits_for_merged_level_meshes() {
    let pack_recorded_level = |front_mesh: &str, shape_order: [&str; 2]| {
        let xml = format!(
            r#"<NXUSTREAM2><NxuPhysicsCollection sdkVersion="281" nxuVersion="103">
              <NxTriangleMeshDesc id="front"><NxSimpleTriangleMesh>{front_mesh}</NxSimpleTriangleMesh></NxTriangleMeshDesc>
              <NxTriangleMeshDesc id="flank"><NxSimpleTriangleMesh>
                <points>0.44 0.38 -1  1.40 0.10 -1  1.40 0.10 1  0.44 0.38 1</points>
                <triangles>0 1 2  0 2 3</triangles>
              </NxSimpleTriangleMesh></NxTriangleMeshDesc>
              <NxSceneDesc><NxActorDesc hasBody="false" userProperties="0,0,0">
                <NxTriangleMeshShapeDesc meshData="{}"><NxShapeDesc><NxGroupsMask bits0="32"/>
                </NxShapeDesc></NxTriangleMeshShapeDesc>
                <NxTriangleMeshShapeDesc meshData="{}"><NxShapeDesc><NxGroupsMask bits0="32"/>
                </NxShapeDesc></NxTriangleMeshShapeDesc>
              </NxActorDesc></NxSceneDesc></NxuPhysicsCollection></NXUSTREAM2>"#,
            shape_order[0], shape_order[1]
        );
        // Header (8) + xml + actor_count (0) + shape_count (2) + 2 * 3 u32 shape-record words = xml + 40.
        let mut bytes = ((xml.len() + 40) as u32).to_le_bytes().to_vec();
        bytes.extend_from_slice(&(xml.len() as u32).to_le_bytes());
        bytes.extend_from_slice(xml.as_bytes());
        for word in [0_u32, 2, 0, 0, 0, 0, 0, 0] {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
        let mut scene = Collision::new();
        assert_eq!(scene.add_level(&bytes).unwrap(), 2);
        scene
    };

    let simple_front = "<points>1 -0.5 -1  1 0.5 -1  1 0.5 1  1 -0.5 1</points><triangles>0 2 1  0 3 2</triangles>";

    // Subdivided front wall (160 strips -> 320 triangles, all overlapping the swept capsule OBB) to exercise
    // `OverlapTriangles` overflow (> 256 triangles).
    let strips = 160_u32;
    let mut pts = String::new();
    let mut tris = String::new();
    for i in 0..=strips {
        let y = -0.2 + 0.4 * (i as f32) / (strips as f32);
        pts.push_str(&format!("1 {y:.5} -0.2  1 {y:.5} 0.3  "));
    }
    for i in 0..strips {
        let b = i * 2;
        tris.push_str(&format!("{b} {} {}  {b} {} {}  ", b + 3, b + 2, b + 1, b + 3));
    }
    let dense_front = format!("<points>{pts}</points><triangles>{tris}</triangles>");

    for front_mesh in [simple_front, dense_front.as_str()] {
        for order in [["front", "flank"], ["flank", "front"]] {
            let scene = pack_recorded_level(front_mesh, order);
            // `sweep_first` wants the overall earliest sweep distance (d = 0.75 on `front`, t = 0.75 / 4.0 = 0.1875).
            let first = scene
                .sweep_first(
                    [0.0; 3],
                    SWEEP_CAPSULE_HEIGHT,
                    SWEEP_RADIUS,
                    [4.0, 0.0, 0.0],
                    STATIC_GEOMETRY,
                    &[],
                )
                .expect("earliest merged mesh touch");
            assert!(
                (first.t - 0.1875).abs() < 1e-3 && (first.point[0] - 1.0).abs() < 1e-2,
                "order {order:?}: sweep_first must still hit `front` earliest: {first:?}"
            );

            // `sweep_capsule` reports both original shapes and picks `flank`'s closer contact point,
            // yielding centre = (0.92, 0.24, z) + (-0.28, -0.96, 0) * 0.25 = (0.85, 0.0, z).
            let centre = scene
                .sweep_capsule(
                    [0.0; 3],
                    [4.0, 0.0, 0.0],
                    SWEEP_RADIUS,
                    SWEEP_CAPSULE_HEIGHT,
                    STATIC_GEOMETRY,
                )
                .expect("merged level mesh hits");
            assert!(
                (centre[0] - 0.85).abs() < 0.01 && centre[1].abs() < 0.01,
                "order {order:?}: expected nearer contact on `flank` (x ~= 0.85), got {centre:?}"
            );
        }
    }
}
