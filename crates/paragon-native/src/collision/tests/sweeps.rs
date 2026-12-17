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
