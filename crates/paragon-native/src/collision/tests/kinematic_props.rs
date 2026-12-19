//! Kinematic placeable node pose tests (`PhysicsActor::SetGlobalPose` 0x0081E860).

use super::super::ControllerMove;
use super::{
    BOX_DIM, CHILDREN, Collision, F32, GENERIC, HEIGHT, KINEMATIC, LIST, MASK_PLACEABLES, MASK_STATIC, MMH_NAME,
    MODEL_MESH_FILE, NULL, OBJ_TYPE, PLACEABLES, POSITION, Part, QUARTER_Z, QUATERNION, RADIUS, REFERENCE, ROTATION,
    SHAPE_TYPE, SPHERE, STATIC, STATIC_GEOMETRY, STRUCT, T_STRING, TYPE_STRUCT, Template, U8, U32, UNTURNED, VECTOR3,
    box_part, cube, gff_string, gff4, is_near, near, round_part,
};

/// A model of collision objects, each a named node's (`name`, its MMHNodeCollisionObjType, its shapes): the `.phy`,
/// whose top holds a `cobj` for each with its `shap`s, and the `.mmh`, whose top holds a node of each name,
/// unturned at the model's origin.
fn model(cobjs: &[(&str, u32, &[Part])]) -> (Vec<u8>, Vec<u8>) {
    let list_of = |template: u32| template | ((LIST | STRUCT) << 16);
    let count = cobjs.len() as u32;

    let templates: Vec<Template> = vec![
        (b"root", vec![(CHILDREN, list_of(1), 0)], 4),
        (
            b"cobj",
            vec![(MMH_NAME, T_STRING, 0), (OBJ_TYPE, U32, 4), (CHILDREN, list_of(2), 8)],
            12,
        ),
        (
            b"shap",
            vec![
                (SHAPE_TYPE, U32, 0),
                (MASK_PLACEABLES, U8, 4),
                (MASK_STATIC, U8, 5),
                (POSITION, VECTOR3, 8),
                (ROTATION, QUATERNION, 20),
                (TYPE_STRUCT, 3 | (STRUCT << 16), 36),
            ],
            56,
        ),
        (
            b"boxs",
            vec![(BOX_DIM, VECTOR3, 0), (RADIUS, F32, 12), (HEIGHT, F32, 16)],
            20,
        ),
    ];
    // The top's list at 4: its count, the cobjs in place (name, type, shapes' list), then each one's name and list.
    let after = 8 + 12 * count;
    let mut heads = Vec::new();
    let mut tail = Vec::new();
    for (name, kind, parts) in cobjs {
        let name_at = after + tail.len() as u32;
        tail.extend(gff_string(name));
        let list_at = after + tail.len() as u32;
        tail.extend_from_slice(&(parts.len() as u32).to_le_bytes());
        for p in *parts {
            tail.extend_from_slice(&p.kind.to_le_bytes());
            tail.extend_from_slice(&[u8::from(p.bit == PLACEABLES), u8::from(p.bit == STATIC_GEOMETRY), 0, 0]);
            let floats = p
                .position
                .iter()
                .chain(&p.rotation)
                .chain(&p.dims)
                .chain([&p.radius, &p.height]);
            for f in floats {
                tail.extend_from_slice(&f.to_le_bytes());
            }
        }
        for word in [name_at, *kind, list_at] {
            heads.extend_from_slice(&word.to_le_bytes());
        }
    }
    let mut data = 4u32.to_le_bytes().to_vec();
    data.extend_from_slice(&count.to_le_bytes());
    data.extend(heads);
    data.extend(tail);
    let phy = gff4(*b"PHY ", &templates, &data);

    let templates: Vec<Template> = vec![
        (
            b"MMH ",
            vec![(MODEL_MESH_FILE, T_STRING, 0), (CHILDREN, list_of(1), 4)],
            8,
        ),
        (
            b"node",
            vec![
                (MMH_NAME, T_STRING, 0),
                (CHILDREN, GENERIC | ((LIST | REFERENCE) << 16), 4),
            ],
            8,
        ),
    ];
    // The top: no mesh file, its list at 8: the count, the nodes in place (name, no children), then the names.
    let after = 12 + 8 * count;
    let mut heads = Vec::new();
    let mut tail = Vec::new();
    for (name, _, _) in cobjs {
        for word in [after + tail.len() as u32, NULL] {
            heads.extend_from_slice(&word.to_le_bytes());
        }
        tail.extend(gff_string(name));
    }
    let mut data = NULL.to_le_bytes().to_vec();
    data.extend_from_slice(&8u32.to_le_bytes());
    data.extend_from_slice(&count.to_le_bytes());
    data.extend(heads);
    data.extend(tail);
    (phy, gff4(*b"MMH ", &templates, &data))
}

/// The model of `cobjs` added to `scene` as one placeable at `at` turned by `turn`; its id.
fn modelled(scene: &mut Collision, cobjs: &[(&str, u32, &[Part])], at: [f32; 3], turn: [f32; 4]) -> u32 {
    let (phy, mmh) = model(cobjs);
    scene.add_prop(&phy, &mmh, at, turn).expect("the model's shapes")
}

/// Where a ray along x from far on the low side, at `y` and `z`, first meets a placeable's shape: its x.
fn met_along_x(scene: &Collision, y: f32, z: f32) -> Option<f32> {
    scene
        .cast([-50.0, y, z], [50.0, y, z], PLACEABLES)
        .map(|hit| hit.point[0])
}

/// A controller's move of 3 m along x from the origin, in a scene with no floor, against the placeables.
fn walk_along_x(scene: &mut Collision) -> f32 {
    let movement = ControllerMove {
        centre: [0.0, 0.0, 0.85],
        radius: 0.3,
        height: 0.9,
        motion: [3.0, 0.0, 0.0],
        step_offset: 0.5,
        contact_offset: 0.1,
        slope_limit: 0.5,
        min_distance: 0.001,
        elapsed: 1.0 / 30.0,
        mask: PLACEABLES,
    };
    scene
        .move_controller(movement, &[])
        .expect("the controller moves")
        .centre[0]
}

/// `PhysicsActor::SetGlobalPose` 0x0081E860: every NxActor of the PhysicsActor (the loop 0x0081E870-0x0081E90A over
/// +0x10..+0x14) is given the one pose: each shape under the node is where the node's pose puts it, none left
/// behind, and the same pose given again leaves them there.
#[test]
fn physics_actor_set_global_pose_0x0081e860_poses_every_actor_of_the_node() {
    let mut scene = Collision::new();
    let parts = [
        cube([0.0, 0.0, 0.0]),
        cube([0.0, 0.0, 4.0]),
        round_part(SPHERE, [0.0, 0.0, 8.0], 0.5, 0.0),
    ];
    let prop = modelled(&mut scene, &[("leaf", KINEMATIC, &parts)], [0.0; 3], UNTURNED);
    for z in [0.0, 4.0, 8.0] {
        assert!(is_near(met_along_x(&scene, 0.0, z), -0.5), "at rest, z {z}");
    }
    for _ in 0..2 {
        scene.set_prop_node_pose(prop, "leaf", UNTURNED, [10.0, 0.0, 0.0]);
        for z in [0.0, 4.0, 8.0] {
            let met = met_along_x(&scene, 0.0, z);
            assert!(
                is_near(met, 9.5),
                "z {z}: every shape is at the pose, none at rest: {met:?}"
            );
        }
    }
}

/// 0x0081E860: a PhysicsActor with no actors (+0x10 null, 0x0081E875, or none in it, 0x0081E885) reaches the scene
/// with nothing: a node that has no kinematic actor (a static cobj's, a name the model lacks, a placeable that is
/// not there) moves no shape.
#[test]
fn physics_actor_set_global_pose_0x0081e860_of_no_actors_moves_nothing() {
    let mut scene = Collision::new();
    let prop = modelled(&mut scene, &[("wall", STATIC, &[cube([0.0; 3])])], [0.0; 3], UNTURNED);
    assert!(
        scene.prop_nodes(prop).is_empty(),
        "a static cobj's node has no kinematic actor"
    );
    scene.set_prop_node_pose(prop, "wall", UNTURNED, [10.0, 0.0, 0.0]);
    scene.set_prop_node_pose(prop, "leaf", UNTURNED, [10.0, 0.0, 0.0]);
    scene.set_prop_node_pose(prop + 7, "wall", UNTURNED, [10.0, 0.0, 0.0]);
    assert!(is_near(met_along_x(&scene, 0.0, 0.0), -0.5), "the cube is where it was");
}

/// 0x0081E860 hands the scene the caller's matrix relaid by `ToNxMat34` 0x00837AE0 (the rotation from elements 0-2,
/// 4-6, 8-10, the translation from 3, 7, 11) and nothing else: the actor takes the pose's turn and its place, its
/// shapes keep their own poses under it and their sizes, and a later pose replaces the earlier one and is not
/// added to it.
#[test]
fn physics_actor_set_global_pose_0x0081e860_gives_the_pose_as_it_is() {
    let mut scene = Collision::new();
    let parts = [box_part(PLACEABLES, [0.0; 3], [2.0, 0.5, 0.5]), cube([3.0, 0.0, 0.0])];
    let prop = modelled(&mut scene, &[("leaf", KINEMATIC, &parts)], [0.0; 3], UNTURNED);

    scene.set_prop_node_pose(prop, "leaf", QUARTER_Z, [10.0, 0.0, 0.0]);
    let along_y = scene
        .cast([10.0, -50.0, 0.0], [10.0, 50.0, 0.0], PLACEABLES)
        .expect("the turned box");
    assert!(near(along_y.point[1], -2.0), "its long side lies along y: {along_y:?}");
    assert!(
        is_near(met_along_x(&scene, 0.0, 0.0), 9.5),
        "its short side along x, unscaled"
    );
    assert!(
        is_near(met_along_x(&scene, 3.0, 0.0), 9.5),
        "the cube 3 m along the node's x is carried to its y"
    );
    assert!(met_along_x(&scene, -3.0, 0.0).is_none(), "and not to the other side");

    scene.set_prop_node_pose(prop, "leaf", UNTURNED, [0.0, 0.0, 3.0]);
    assert!(
        is_near(met_along_x(&scene, 0.0, 3.0), -2.0),
        "the new pose alone: unturned again, 3 m up"
    );
    assert!(
        met_along_x(&scene, 0.0, 0.0).is_none(),
        "nothing left of the first pose"
    );
    assert!(met_along_x(&scene, 3.0, 3.0).is_none(), "the cube back on the node's x");
    assert!(met_along_x(&scene, 3.0, 0.0).is_none());
}

/// 0x0081E860 in a scene that is never stepped (its byte +0xAC clear, 0x0081E88E: `Simulate` 0x0082CCC0 does not
/// step it, 0x0082CF53) sets each actor to the pose outright (`SetActorGlobalPose` 0x0082C580, applied at once
/// where no step is in progress, 0x0082C617): the scene the character controller sweeps has the actor at the new
/// pose on the very next query, with no step between, and no longer where it was.
#[test]
fn physics_actor_set_global_pose_0x0081e860_sets_the_actor_at_once_in_an_unstepped_scene() {
    let mut scene = Collision::new();
    let slab = box_part(PLACEABLES, [0.0; 3], [0.2, 5.0, 5.0]);
    let prop = modelled(&mut scene, &[("leaf", KINEMATIC, &[slab])], [0.0; 3], UNTURNED);
    scene.set_prop_node_pose(prop, "leaf", UNTURNED, [10.0, 0.0, 0.0]);
    let free = walk_along_x(&mut scene);
    assert!(free > 2.9, "nothing in the way: {free}");

    // The controller's scene is built now; the actor in it is moved, with no step.
    scene.set_prop_node_pose(prop, "leaf", UNTURNED, [1.5, 0.0, 0.0]);
    let stopped = walk_along_x(&mut scene);
    assert!(
        stopped > 0.5 && stopped < 1.1,
        "stopped before the slab's face at 1.3: {stopped}"
    );
    assert!(is_near(met_along_x(&scene, 0.0, 0.0), 1.3), "a ray meets it there too");

    scene.set_prop_node_pose(prop, "leaf", UNTURNED, [10.0, 0.0, 0.0]);
    let free = walk_along_x(&mut scene);
    assert!(free > 2.9, "the actor has left where it was: {free}");
}

/// 0x0081E860 writes nothing of the PhysicsActor itself and calls the scene for its own actors alone: the shapes
/// keep their size, mask and owner, the placeable its mask and its nodes, and another node's actors and a static
/// actor stay where they were.
#[test]
fn physics_actor_set_global_pose_0x0081e860_changes_only_where_its_own_actors_are() {
    let mut scene = Collision::new();
    let prop = modelled(
        &mut scene,
        &[
            ("leaf", KINEMATIC, &[cube([0.0, 0.0, 0.0])]),
            ("bolt", KINEMATIC, &[cube([0.0, 0.0, 4.0])]),
            ("wall", STATIC, &[cube([0.0, 0.0, 8.0])]),
        ],
        [0.0; 3],
        UNTURNED,
    );
    let nodes = scene.prop_nodes(prop);
    assert_eq!(nodes, ["leaf", "bolt"]);
    let mask = scene.prop_own_mask(prop);
    let before = scene
        .cast([-50.0, 0.0, 0.0], [50.0, 0.0, 0.0], PLACEABLES)
        .expect("the leaf at rest");

    scene.set_prop_node_pose(prop, "leaf", UNTURNED, [10.0, 0.0, 0.0]);
    let near_side = scene
        .cast([-50.0, 0.0, 0.0], [50.0, 0.0, 0.0], PLACEABLES)
        .expect("the leaf, posed");
    let far_side = scene
        .cast([50.0, 0.0, 0.0], [-50.0, 0.0, 0.0], PLACEABLES)
        .expect("the leaf from the other side");
    assert!(
        near(near_side.point[0], 9.5) && near(far_side.point[0], 10.5),
        "its size is kept"
    );
    assert_eq!((near_side.bits0, near_side.prop), (before.bits0, Some(prop)));
    assert!(
        is_near(met_along_x(&scene, 0.0, 4.0), -0.5),
        "another node's actor stays"
    );
    assert!(is_near(met_along_x(&scene, 0.0, 8.0), -0.5), "a static actor stays");
    assert_eq!(scene.prop_own_mask(prop), mask);
    assert_eq!(scene.prop_nodes(prop), nodes);
}

/// 0x0081E860 is called by `ObjectNode::UpdateWorldTransform` 0x0055E9D0 with the node's world matrix (0x0055EC33),
/// which carries its object's place and turn: a node posed in its model stands in the world where the placeable's
/// place and turn put that pose.
#[test]
fn physics_actor_set_global_pose_0x0081e860_takes_the_nodes_pose_in_the_world() {
    let mut scene = Collision::new();
    let prop = modelled(
        &mut scene,
        &[("leaf", KINEMATIC, &[cube([0.0; 3])])],
        [100.0, 0.0, 0.0],
        QUARTER_Z,
    );
    scene.set_prop_node_pose(prop, "leaf", UNTURNED, [5.0, 0.0, 0.0]);
    let met = scene
        .cast([50.0, 5.0, 0.0], [150.0, 5.0, 0.0], PLACEABLES)
        .map(|hit| hit.point[0]);
    assert!(
        is_near(met, 99.5),
        "5 m along the model's x is 5 m along the world's y: {met:?}"
    );
    assert!(
        scene.cast([50.0, 0.0, 0.0], [150.0, 0.0, 0.0], PLACEABLES).is_none(),
        "not at the placeable's own place, nor 5 m along the world's x"
    );
}

/// Long kinematic node names (>= 128 bytes) spill cleanly to heap `CString`, embedded NULs are rejected, and props
/// with > 16 shapes spill cleanly from the stack scratch buffer.
#[test]
fn kinematic_props_handle_long_node_names_interior_nuls_and_many_shapes() {
    let mut scene = Collision::new();
    let long_name = "k".repeat(160);
    let parts: Vec<Part> = (0..20).map(|i| cube([0.0, 0.0, i as f32 * 4.0])).collect();
    let prop = modelled(&mut scene, &[(&long_name, KINEMATIC, &parts)], [0.0; 3], UNTURNED);
    assert_eq!(scene.prop_nodes(prop), [long_name.as_str()]);

    scene.set_prop_node_pose(prop, "bad\0name", UNTURNED, [10.0, 0.0, 0.0]);
    assert!(is_near(met_along_x(&scene, 0.0, 0.0), -0.5), "embedded NUL ignored");

    scene.set_prop_node_pose(prop, &long_name, UNTURNED, [10.0, 0.0, 0.0]);
    assert!(is_near(met_along_x(&scene, 0.0, 0.0), 9.5));
    assert!(is_near(met_along_x(&scene, 0.0, 76.0), 9.5));
}

/// Moving a placeable's root pose updates static and kinematic shapes, lazy BVH bounds, and live controller-scene
/// actors in place so the old location is clear and the new location blocks immediately.
#[test]
fn set_prop_pose_moves_static_and_kinematic_props_in_rays_and_controller_scene() {
    let mut scene = Collision::new();
    let slab = box_part(PLACEABLES, [0.0; 3], [0.2, 5.0, 5.0]);
    let prop = modelled(&mut scene, &[("wall", STATIC, &[slab])], [10.0, 0.0, 0.0], UNTURNED);

    // Build controllerScene with the prop out of the way.
    assert!(walk_along_x(&mut scene) > 2.9);
    assert!(is_near(met_along_x(&scene, 0.0, 0.0), 9.8));

    // Move the static prop into the controller's path.
    scene.set_prop_pose(prop, [1.5, 0.0, 0.0], UNTURNED);
    let stopped = walk_along_x(&mut scene);
    assert!(
        stopped > 0.5 && stopped < 1.1,
        "moved static prop blocks controller at x = 1.3: {stopped}"
    );
    assert!(is_near(met_along_x(&scene, 0.0, 0.0), 1.3));

    // Turn the moved prop a quarter about z: its 0.2 half-extent now lies along y, 5.0 along x.
    scene.set_prop_pose(prop, [10.0, 0.0, 0.0], QUARTER_Z);
    assert!(walk_along_x(&mut scene) > 2.9, "old location is clear");
    assert!(
        is_near(met_along_x(&scene, 0.0, 0.0), 5.0),
        "turned slab spans [5, 15] along x"
    );

    // Kinematic prop: moving the root preserves a prior node pose relative to the new root.
    let mut kin = Collision::new();
    let door = modelled(&mut kin, &[("leaf", KINEMATIC, &[cube([0.0; 3])])], [0.0; 3], UNTURNED);
    kin.set_prop_node_pose(door, "leaf", UNTURNED, [5.0, 0.0, 0.0]);
    assert!(is_near(met_along_x(&kin, 0.0, 0.0), 4.5));
    kin.set_prop_pose(door, [20.0, 0.0, 0.0], QUARTER_Z);
    assert!(
        met_along_x(&kin, 0.0, 0.0).is_none(),
        "node moved off y = 0 with the turned root"
    );
    assert!(
        is_near(met_along_x(&kin, 5.0, 0.0), 19.5),
        "node's +5 x offset is now +5 y around x = 20"
    );
}

/// Enabling/disabling props, changing prop masks, and adding new props update an already-built `ControllerScene`
/// in place without needing a scene reset.
#[test]
fn prop_enable_mask_and_add_update_live_controller_scene_in_place() {
    let walk_with_mask = |scene: &mut Collision, mask: u32| {
        scene
            .move_controller(
                ControllerMove {
                    centre: [0.0, 0.0, 0.85],
                    radius: 0.3,
                    height: 0.9,
                    motion: [3.0, 0.0, 0.0],
                    step_offset: 0.5,
                    contact_offset: 0.1,
                    slope_limit: 0.5,
                    min_distance: 0.001,
                    elapsed: 1.0 / 30.0,
                    mask,
                },
                &[],
            )
            .expect("the controller moves")
            .centre[0]
    };

    let mut scene = Collision::new();
    let slab = box_part(PLACEABLES, [0.0; 3], [0.2, 5.0, 5.0]);
    let prop = modelled(&mut scene, &[("door", STATIC, &[slab])], [1.5, 0.0, 0.0], UNTURNED);

    // First move builds ControllerScene; prop blocks under PLACEABLES.
    assert!(walk_with_mask(&mut scene, PLACEABLES) < 1.1);

    // Disabling removes it from controller queries immediately.
    scene.set_prop_enabled(prop, false);
    assert!(walk_with_mask(&mut scene, PLACEABLES) > 2.9);

    // Re-enabling restores blocking immediately.
    scene.set_prop_enabled(prop, true);
    assert!(walk_with_mask(&mut scene, PLACEABLES) < 1.1);

    // Overriding mask to STATIC_GEOMETRY lets PLACEABLES through while blocking STATIC_GEOMETRY.
    scene.set_prop_mask(prop, Some(STATIC_GEOMETRY));
    assert!(walk_with_mask(&mut scene, PLACEABLES) > 2.9);
    assert!(walk_with_mask(&mut scene, STATIC_GEOMETRY) < 1.1);

    // Clearing override (0) restores the prop's own mask.
    scene.set_prop_mask(prop, None);
    assert!(walk_with_mask(&mut scene, PLACEABLES) < 1.1);
    assert!(walk_with_mask(&mut scene, STATIC_GEOMETRY) > 2.9);

    // Adding a brand-new prop after ControllerScene already exists attaches it live.
    scene.set_prop_enabled(prop, false);
    assert!(walk_with_mask(&mut scene, PLACEABLES) > 2.9);
    let second = modelled(&mut scene, &[("gate", STATIC, &[slab])], [1.8, 0.0, 0.0], UNTURNED);
    assert!(walk_with_mask(&mut scene, PLACEABLES) < 1.4);
    scene.set_prop_enabled(second, false);
    assert!(walk_with_mask(&mut scene, PLACEABLES) > 2.9);
}

#[test]
fn parsed_props_pack_names_up_to_first_nul_across_stack_limit() {
    use paragon_formats::collision::{Kind, Shape};
    for count in [15, 16, 17] {
        let mut scene = Collision::new();
        let mut shapes = vec![
            Shape {
                kind: Kind::Box,
                dimensions: [0.5; 3],
                mask: PLACEABLES,
                object_type: KINEMATIC,
                node: "Leaf\0ignored".into(),
                ..Shape::default()
            };
            count
        ];
        shapes.last_mut().unwrap().node = "Bolt".into();
        let prop = scene.add_prop_parsed(&shapes, Some(0), 0, [0.0; 3], UNTURNED).unwrap();
        assert_eq!(scene.prop_nodes(prop), ["Leaf", "Bolt"]);
        assert_eq!(
            scene.cast_all([-2.0, 0.0, 0.0], [2.0, 0.0, 0.0], PLACEABLES, 20).len(),
            count
        );
    }
}

#[test]
fn proof_kinematic_actors_differing_in_case_move_independently() {
    // ObjectNode::AttachPhysicsActors 0x0055E3D0 uses FindActorByLooseName 0x008398F0.
    // SetGlobalPose 0x0081E860 updates the matching actor only. Case is significant.
    let mut scene = Collision::new();
    let a = [cube([0.0; 3])];
    let b = [cube([0.0, 0.0, 4.0])];
    let nodes = [("Leaf", KINEMATIC, &a[..]), ("leaf", KINEMATIC, &b[..])];
    let prop = modelled(&mut scene, &nodes, [0.0; 3], UNTURNED);
    scene.set_prop_node_pose(prop, "leaf", UNTURNED, [10.0, 0.0, 0.0]);
    assert!(is_near(met_along_x(&scene, 0.0, 4.0), 9.5));
    let other = met_along_x(&scene, 0.0, 0.0);
    assert!(is_near(other, -0.5), "{other:?}");
}

/// Kinematic `Kind::Mesh` placeables (`MMHNodeCollisionObjType == 1`) follow animated node poses in rays, sweeps,
/// live `ControllerScene` moves, and root `set_prop_pose` updates, while sharing cooked meshes across instances.
#[test]
fn kinematic_triangle_mesh_placeable_follows_node_pose_in_rays_sweeps_and_controller() {
    use paragon_formats::collision::{Kind, Shape, TriangleMesh};

    let wall_mesh = TriangleMesh {
        id: String::new(),
        points: vec![[0.0, -2.0, -2.0], [0.0, -2.0, 2.0], [0.0, 2.0, 2.0], [0.0, 2.0, -2.0]],
        triangles: vec![[0, 1, 2], [0, 2, 3]],
    };
    let shapes = [
        Shape {
            kind: Kind::Mesh,
            mask: PLACEABLES,
            mesh: wall_mesh,
            object_type: KINEMATIC,
            node: "blade02".into(),
            ..Shape::default()
        },
        Shape {
            kind: Kind::Mesh,
            mask: PLACEABLES,
            object_type: KINEMATIC,
            node: "empty_mesh".into(),
            ..Shape::default()
        },
    ];

    let mut scene = Collision::new();
    let prop = scene
        .add_prop_parsed(&shapes, Some(0), 0x1234, [0.0; 3], UNTURNED)
        .expect("kinematic mesh prop");
    let sibling = scene
        .add_prop_parsed(&shapes, Some(0), 0x1234, [0.0, 20.0, 0.0], UNTURNED)
        .expect("cached sibling prop");
    assert_eq!(scene.prop_nodes(prop), ["blade02"]);

    // Move out of the way first and initialize the live controller scene.
    scene.set_prop_node_pose(prop, "blade02", UNTURNED, [10.0, 0.0, 0.0]);
    scene.set_prop_node_pose(sibling, "blade02", UNTURNED, [12.0, 0.0, 0.0]);
    assert!(walk_along_x(&mut scene) > 2.9);
    assert!(is_near(met_along_x(&scene, 0.0, 0.0), 10.0));
    assert!(is_near(met_along_x(&scene, 20.0, 0.0), 12.0));

    // Move into the controller's path without rebuilding the scene.
    scene.set_prop_node_pose(prop, "blade02", UNTURNED, [1.5, 0.0, 0.0]);
    let stopped = walk_along_x(&mut scene);
    assert!(
        stopped > 0.8 && stopped < 1.3,
        "kinematic mesh wall at x = 1.5 blocks controller: {stopped}"
    );
    assert!(is_near(met_along_x(&scene, 0.0, 0.0), 1.5));
    let swept = scene
        .sweep_first([0.0; 3], 0.9, 0.3, [3.0, 0.0, 0.0], PLACEABLES, &[])
        .expect("sweep meets moved kinematic mesh");
    assert!(near(swept.t, 0.4), "{swept:?}");
    assert!(is_near(met_along_x(&scene, 20.0, 0.0), 12.0), "sibling unchanged");

    // Move away again: path clears immediately.
    scene.set_prop_node_pose(prop, "blade02", UNTURNED, [10.0, 0.0, 0.0]);
    assert!(walk_along_x(&mut scene) > 2.9);

    // Moving the root preserves the kinematic mesh's node pose relative to the new root.
    scene.set_prop_pose(prop, [20.0, 0.0, 0.0], QUARTER_Z);
    assert!(met_along_x(&scene, 0.0, 0.0).is_none());
    let rotated = scene
        .cast([20.0, 0.0, 0.0], [20.0, 20.0, 0.0], PLACEABLES)
        .expect("rotated kinematic mesh");
    assert!(near(rotated.point[1], 10.0), "{rotated:?}");
}
