use super::{PhysicsShape, ShapeKind, physics_object_get_groups_mask, physics_shapes};

mod fixtures;

use fixtures::*;

/// `ReadPHYShape` 0x00589DB0: a type from 1 to 5 ends in AddShape (slot 0x74; the switch at
/// 0x0058A2FF-0x0058A30F), so the object has the shape: a sphere, a box and a capsule of their kinds, a convex
/// and a mesh as the other kind, in the file's order.
#[test]
fn read_phy_shape_adds_a_shape_of_type_1_to_5() {
    let file = phy(&[
        typed(1, vec![]),
        typed(2, vec![]),
        typed(3, vec![]),
        typed(4, vec![]),
        typed(5, vec![]),
    ]);
    let kinds: Vec<ShapeKind> = physics_shapes(&file).iter().map(|s| s.kind).collect();
    assert_eq!(
        kinds,
        [
            ShapeKind::Sphere,
            ShapeKind::Box,
            ShapeKind::Capsule,
            ShapeKind::Other,
            ShapeKind::Other
        ]
    );
}

/// `ReadPHYShape` 0x00589DB0: a type outside 1..=5 (one unsigned compare of type - 1 against 4,
/// 0x0058A303-0x0058A309) ends in CancelShape (slot 0x78, 0x0058A4DE-0x0058A4E5): the object has no such shape,
/// whatever its mask, and the shapes around it are kept in their order. A shape with no type field reads the
/// default 0 (0x00589E0C) and is cancelled too.
#[test]
fn read_phy_shape_cancels_a_shape_of_any_other_type() {
    for cancelled in [0, 6, 7, 0x100, 0x8000_0001, u32::MAX] {
        let file = phy(&[typed(cancelled, vec![(MASK_ALL, V::U8(1))])]);
        assert!(physics_shapes(&file).is_empty(), "type {cancelled:#x}");
    }
    let untyped = phy(&[(vec![(MASK_ALL, V::U8(1))], Some(Vec::new()))]);
    assert!(physics_shapes(&untyped).is_empty());
    let mixed = phy(&[
        typed(1, vec![]),
        typed(0, vec![]),
        typed(2, vec![]),
        typed(6, vec![]),
        typed(3, vec![]),
    ]);
    let kinds: Vec<ShapeKind> = physics_shapes(&mixed).iter().map(|s| s.kind).collect();
    assert_eq!(kinds, [ShapeKind::Sphere, ShapeKind::Box, ShapeKind::Capsule]);
}

/// A cancelled shape is in no actor, so `PhysicsObject::GetGroupsMask` 0x00839080 never sees its bits0: beside a
/// kept shape the object's mask is the kept one's alone, and alone it leaves the object's mask 0.
#[test]
fn a_cancelled_shape_gives_the_object_no_mask() {
    let beside = phy(&[
        typed(0, vec![(MASK_ITEMS, V::U8(1))]),
        typed(1, vec![(MASK_CREATURES, V::U8(1))]),
    ]);
    assert_eq!(physics_object_get_groups_mask(&beside, &[]), 0x8000_0002);
    let alone = phy(&[typed(9, vec![(MASK_ITEMS, V::U8(1))])]);
    assert_eq!(physics_object_get_groups_mask(&alone, &[]), 0);
}

/// `ReadPHYShape` 0x00589DB0: a kept shape carries what was read: its position (0x17AD) and rotation (0x17AC,
/// slot 0x54 at 0x0058A256), its volume (0x1860, slot 0x60), its bits0 (slot 0x58 at 0x0058A2AE), and
/// MMHShapeAllowEmitterSpawn (0x1864) true for any byte that is not 0 (TEST AL,AL / SETNZ, 0x00589F97-0x00589FA2).
#[test]
fn read_phy_shape_carries_the_pose_volume_mask_and_emitter_flag() {
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let shape = sphere_with(vec![
        (POSITION, V::Floats(T_VECTOR4, vec![1.5, -2.0, 3.25, 1.0])),
        (ROTATION, V::Floats(T_QUATERNION, vec![0.0, 0.0, half, half])),
        (VOLUME, V::F32(2.5)),
        (ALLOW_EMITTER_SPAWN, V::U8(2)),
        (MASK_PLACEABLES, V::U8(1)),
    ]);
    assert_eq!(shape.node, "");
    for (got, want) in shape.position.iter().zip([1.5, -2.0, 3.25]) {
        assert!((got - want).abs() < 1e-5, "{:?}", shape.position);
    }
    // The same turn, by either of its two quaternions.
    let dot: f32 = shape
        .rotation
        .iter()
        .zip([0.0, 0.0, half, half])
        .map(|(a, b)| a * b)
        .sum();
    assert!((dot.abs() - 1.0).abs() < 1e-5, "{:?}", shape.rotation);
    assert_eq!(shape.volume, 2.5);
    assert!(shape.allow_emitter_spawn);
    assert_eq!(shape.mask, 0x8000_0004);
    assert!(!sphere_with(vec![(ALLOW_EMITTER_SPAWN, V::U8(0))]).allow_emitter_spawn);
}

/// `ReadPHYShape` 0x00589DB0, 0x00589F99-0x0058A1C9: each mask flag that is not 0 gives its bit of bits0: All
/// every bit, Items 0x1, Creatures 0x2, Placeables 0x4, Triggers 0x8, StaticGeometry 0x20, Nonwalkable
/// 0x01000000, Walkable 0x02000000, Water 0x100, TerrainWall 0x10000, together their OR; None (0x17B0) is read
/// and gives nothing. A byte of any value but 0 counts (NEG AL / SBB).
#[test]
fn read_phy_shape_builds_bits0_from_the_mask_flags() {
    // Fadeable throughout, so that StaticGeometry's own bit is seen without its 0x2000.
    let any = 0x8000_0000u32;
    assert_eq!(mask_of(&[(MASK_ALL, 1)]), 0xFFFF_FFFF);
    for (flag, bit) in [
        (MASK_ITEMS, 0x1u32),
        (MASK_CREATURES, 0x2),
        (MASK_PLACEABLES, 0x4),
        (MASK_TRIGGERS, 0x8),
        (MASK_STATIC_GEOMETRY, 0x20),
        (MASK_NONWALKABLE, 0x0100_0000),
        (MASK_WALKABLE, 0x0200_0000),
        (MASK_WATER, 0x100),
        (MASK_TERRAIN_WALL, 0x1_0000),
    ] {
        assert_eq!(mask_of(&[(flag, 1), (FADEABLE, 1)]), bit | any, "flag {flag:#x}");
        assert_eq!(mask_of(&[(flag, 0x80), (FADEABLE, 1)]), bit | any, "flag {flag:#x}");
        assert_eq!(mask_of(&[(flag, 0), (FADEABLE, 1)]), 0, "flag {flag:#x}");
    }
    assert_eq!(mask_of(&[(MASK_NONE, 1)]), 0);
    assert_eq!(mask_of(&[(MASK_NONE, 1), (MASK_ITEMS, 1)]), 0x1 | any);
    assert_eq!(
        mask_of(&[(MASK_CREATURES, 1), (MASK_NONWALKABLE, 1), (MASK_WATER, 1)]),
        0x2 | 0x0100_0000 | 0x100 | any
    );
}

/// ReadPHYShape (0x00589DB0) sets the high bit for any nonempty mask. Non-fading
/// static geometry also gets 0x2000, including when the fadeable flag is absent.
#[test]
fn shape_mask_tracks_nonempty_and_non_fading_static_geometry() {
    for (flags, expected) in [
        (&[][..], 0),
        (&[(MASK_ITEMS, 0), (MASK_NONE, 1)], 0),
        (&[(MASK_ITEMS, 1)], 0x8000_0001),
        (&[(MASK_TRIGGERS, 1)], 0x8000_0008),
        (&[(MASK_STATIC_GEOMETRY, 1)], 0x8000_2020),
        (&[(MASK_STATIC_GEOMETRY, 1), (FADEABLE, 0)], 0x8000_2020),
        (&[(MASK_STATIC_GEOMETRY, 1), (FADEABLE, 1)], 0x8000_0020),
        (&[(MASK_STATIC_GEOMETRY, 1), (FADEABLE, 7)], 0x8000_0020),
        (&[(MASK_PLACEABLES, 1), (FADEABLE, 0)], 0x8000_0004),
        (&[(FADEABLE, 0)], 0),
        (&[(MASK_ALL, 1), (FADEABLE, 1)], 0xFFFF_FFFF),
    ] {
        assert_eq!(mask_of(flags), expected, "{flags:?}");
    }
}

/// `ReadPHYShape` 0x00589DB0: a field the struct lacks reads its default: the position and rotation (0, 0, 0, 1)
/// (0x00589E69-0x00589E88, 0x00589EA7-0x00589EC6), the volume 0 (0x00589F0E), every flag byte 0 (0x00589F7A and
/// on), a sphere's radius 0 (0x0058A3C9).
#[test]
fn read_phy_shape_reads_a_missing_field_as_its_default() {
    let shape = sphere_with(vec![]);
    assert_eq!(shape.kind, ShapeKind::Sphere);
    assert_eq!(shape.position, [0.0; 3]);
    let rotation = shape.rotation;
    assert!(
        rotation[..3].iter().all(|c| c.abs() < 1e-6) && (rotation[3].abs() - 1.0).abs() < 1e-6,
        "{rotation:?}"
    );
    assert_eq!(shape.volume, 0.0);
    assert!(!shape.allow_emitter_spawn);
    assert_eq!(shape.mask, 0);
    assert_eq!(shape.radius, 0.0);
}

/// ReadPHYShape (0x00589DB0) dispatches to each primitive's own type struct:
/// 0x17B7 for box dimensions, 0x17B8 for radius, 0x17B9 for capsule height.
#[test]
fn primitive_sizes_come_from_the_shape_type_struct() {
    let dimensions = V::Floats(T_VECTOR3, vec![0.5, 1.25, 2.0]);
    let file = phy(&[
        (vec![(TYPE, V::U32(1))], Some(vec![(RADIUS, V::F32(0.75))])),
        (vec![(TYPE, V::U32(2))], Some(vec![(BOX_DIMENSIONS, dimensions)])),
        (
            vec![(TYPE, V::U32(3))],
            Some(vec![(RADIUS, V::F32(0.25)), (HEIGHT, V::F32(1.5))]),
        ),
    ]);
    let shapes = physics_shapes(&file);
    assert_eq!(shapes.len(), 3);
    assert_eq!((shapes[0].kind, shapes[0].radius), (ShapeKind::Sphere, 0.75));
    assert_eq!(
        (shapes[1].kind, shapes[1].dimensions),
        (ShapeKind::Box, [0.5, 1.25, 2.0])
    );
    assert_eq!(
        (shapes[2].kind, shapes[2].radius, shapes[2].height),
        (ShapeKind::Capsule, 0.25, 1.5)
    );
}

/// The one shape of a file of one capsule with the given fields of its own and of its type's struct.
fn capsule_with(own: Fields, kind: Fields) -> PhysicsShape {
    let mut fields = vec![(TYPE, V::U32(3))];
    fields.extend(own);
    let shapes = physics_shapes(&phy(&[(fields, Some(kind))]));
    assert_eq!(shapes.len(), 1);
    shapes.into_iter().next().expect("the capsule")
}

/// Whether two quaternions are one turn (either sign).
fn same_turn(got: [f32; 4], want: [f32; 4]) -> bool {
    let dot: f32 = got.iter().zip(want).map(|(a, b)| a * b).sum();
    (dot.abs() - 1.0).abs() < 1e-5
}

fn near(got: [f32; 3], want: [f32; 3]) -> bool {
    got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-5)
}

/// `CapsuleShapePrototype` 0x005AF440: the capsule's inner frame is turned -pi/2 about +x (the axis (1, 0, 0) of
/// 0x005AF44C-0x005AF45D, the angle at 0x00AF6F68, `FromAxisAngle` 0x004CBC40), so under a file rotation of none
/// the shape's turn is (-sin(pi/4), 0, 0, cos(pi/4)): PhysX's capsule, along its own y, stands along the file's z.
/// A sphere's and a box's prototypes have no such turn.
#[test]
fn capsule_shape_prototype_turns_the_capsule_a_quarter_back_about_x() {
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let capsule = capsule_with(vec![], vec![(RADIUS, V::F32(0.25)), (HEIGHT, V::F32(1.5))]);
    assert!(
        same_turn(capsule.rotation, [-half, 0.0, 0.0, half]),
        "{:?}",
        capsule.rotation
    );
    // Not the turn the other way: the x of the quaternion has the sign against its w.
    assert!(
        capsule.rotation[0] * capsule.rotation[3] < 0.0,
        "{:?}",
        capsule.rotation
    );
    for other in [1, 2] {
        let shapes = physics_shapes(&phy(&[typed(other, vec![])]));
        assert!(same_turn(shapes[0].rotation, [0.0, 0.0, 0.0, 1.0]), "type {other}");
    }
}

/// `CapsuleShapePrototype` 0x005AF440 with its setters: the inner position has x and y 0 (0x005AF465-0x005AF469)
/// and, once `SetShapeRadius` 0x005AF750 and `SetShapeHeight` 0x005AF7E0 have run, z radius + height / 2: under a
/// file rotation of none the capsule's centre is that far up z from the file's position.
#[test]
fn capsule_shape_prototype_stands_the_capsule_on_the_files_position() {
    let capsule = capsule_with(
        vec![(POSITION, V::Floats(T_VECTOR4, vec![1.5, -2.0, 3.25, 1.0]))],
        vec![(RADIUS, V::F32(0.25)), (HEIGHT, V::F32(1.5))],
    );
    assert!(near(capsule.position, [1.5, -2.0, 4.25]), "{:?}", capsule.position);
    // The same fields on a sphere leave it at the file's position.
    let sphere = sphere_with(vec![(POSITION, V::Floats(T_VECTOR4, vec![1.5, -2.0, 3.25, 1.0]))]);
    assert!(near(sphere.position, [1.5, -2.0, 3.25]), "{:?}", sphere.position);
}

/// `SetShapeRadius` 0x005AF750, 0x005AF7C6-0x005AF7C9: a sphere's prototype takes the radius and nothing else of
/// it is touched, so the sphere stays at the file's position under the file's turn whatever its radius.
#[test]
fn set_shape_radius_gives_a_sphere_its_radius_and_leaves_its_pose() {
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let sphere = |radius: f32| {
        let own = vec![
            (TYPE, V::U32(1)),
            (POSITION, V::Floats(T_VECTOR4, vec![1.0, 2.0, 3.0, 1.0])),
            (ROTATION, V::Floats(T_QUATERNION, vec![half, 0.0, 0.0, half])),
        ];
        let shapes = physics_shapes(&phy(&[(own, Some(vec![(RADIUS, V::F32(radius))]))]));
        assert_eq!(shapes.len(), 1);
        shapes.into_iter().next().expect("the sphere")
    };
    for radius in [0.5, 2.0] {
        let shape = sphere(radius);
        assert_eq!((shape.kind, shape.radius), (ShapeKind::Sphere, radius));
        assert!(near(shape.position, [1.0, 2.0, 3.0]), "{:?}", shape.position);
        assert!(
            same_turn(shape.rotation, [half, 0.0, 0.0, half]),
            "{:?}",
            shape.rotation
        );
    }
}

/// ReadPHYShape (0x00589DB0) supplies zero for missing dimensions. SetShapeRadius
/// (0x005AF750) and SetShapeHeight (0x005AF7E0) position the centre one radius and
/// half the height above the file's position, along the local Z axis.
#[test]
fn capsule_dimensions_and_centres_include_missing_and_explicit_zero_sizes() {
    for (radius, height, z) in [
        (None, None, 3.0),
        (Some(0.5), None, 3.5),
        (None, Some(3.0), 4.5),
        (Some(0.75), None, 3.75),
        (Some(0.75), Some(2.0), 4.75),
        (Some(1.25), Some(2.0), 5.25),
        (Some(0.75), Some(3.5), 5.5),
        (Some(0.5), Some(2.0), 4.5),
        (Some(1.5), Some(2.0), 5.5),
        (Some(0.25), Some(0.0), 3.25),
        (Some(0.5), Some(4.0), 5.5),
        (Some(0.0), Some(3.0), 4.5),
        (Some(0.5), Some(0.0), 3.5),
    ] {
        let mut fields = Vec::new();
        if let Some(value) = radius {
            fields.push((RADIUS, V::F32(value)));
        }
        if let Some(value) = height {
            fields.push((HEIGHT, V::F32(value)));
        }
        let capsule = capsule_with(vec![(POSITION, V::Floats(T_VECTOR4, vec![1.0, 2.0, 3.0, 1.0]))], fields);
        assert_eq!(
            (capsule.radius, capsule.height),
            (radius.unwrap_or(0.0), height.unwrap_or(0.0))
        );
        assert!(near(capsule.position, [1.0, 2.0, z]), "{capsule:?}");
    }
}

/// GetLocalPose (0x0081B420) composes the inner pose with the file's. A quarter
/// turn about X cancels the prototype's turn and moves its centre along -Y.
#[test]
fn a_rotated_capsule_moves_its_centre_along_the_files_own_z() {
    let half = std::f32::consts::FRAC_1_SQRT_2;
    for (radius, height, y) in [(0.25, 1.5, 1.0), (0.5, 1.0, 1.0), (1.5, 1.0, 0.0), (0.5, 3.0, 0.0)] {
        let capsule = capsule_with(
            vec![
                (POSITION, V::Floats(T_VECTOR4, vec![1.0, 2.0, 3.0, 1.0])),
                (ROTATION, V::Floats(T_QUATERNION, vec![half, 0.0, 0.0, half])),
            ],
            vec![(RADIUS, V::F32(radius)), (HEIGHT, V::F32(height))],
        );
        assert!(same_turn(capsule.rotation, [0.0, 0.0, 0.0, 1.0]), "{capsule:?}");
        assert!(near(capsule.position, [1.0, y, 3.0]), "{capsule:?}");
    }
}

/// `ReadPHYShape` 0x00589DB0, 0x0058A489-0x0058A4D3: a mesh's (type 5) cooked stream is its type struct's byte
/// list 0x17BD, handed whole to the shape (slot 0x70) before it is added: the placeable's collision has the
/// stream's two triangles, and the shape is kept with its mask.
#[test]
fn read_phy_shape_hands_a_mesh_its_cooked_stream() {
    let own = vec![
        (TYPE, V::U32(5)),
        (MASK_STATIC_GEOMETRY, V::U8(1)),
        (FADEABLE, V::U8(1)),
    ];
    let file = phy(&[(own, Some(vec![(COOKED_STREAM, V::Bytes(cooked_square()))]))]);
    let shapes = physics_shapes(&file);
    assert_eq!(shapes.len(), 1);
    assert_eq!((shapes[0].kind, shapes[0].mask), (ShapeKind::Other, 0x8000_0020));
    #[cfg(feature = "native")]
    {
        let mut scene = crate::Collision::new();
        assert_eq!(scene.triangle_count(), 0);
        scene.add_prop(&file, &[], [0.0; 3], [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(scene.triangle_count(), 2);
    }
}

/// `PhysicsObject::GetGroupsMask` 0x00839080: an object with no actors never asks one (the loop skipped at
/// 0x0083909E) and answers the zeroed EAX (0x00839098), 0: bytes that are no `.phy`, with a model or without, make
/// no actor.
#[test]
fn physics_object_get_groups_mask_of_no_actors_is_zero() {
    assert_eq!(physics_object_get_groups_mask(&[], &[]), 0);
    assert_eq!(physics_object_get_groups_mask(b"not a phy", &[]), 0);
    assert_eq!(physics_object_get_groups_mask(b"not a phy", b"not a model"), 0);
}

#[test]
fn groups_mask_uses_model_child_order_and_ors_the_winning_actors_shapes() {
    // GetGroupsMask (0x00839080) takes the first nonzero actor in child-first order (0x0055E310).
    use paragon_formats::gff4::{LIST, Type};
    use paragon_formats::gff4_writer::{FieldSpec, Writer};

    const NAME: u32 = 6000;
    const MESH_FILE: u32 = 6005;
    let mut model = Writer::new("MMH", "V1.0");
    let name = FieldSpec::scalar(NAME, Type::String);
    let leaf = model.add_template("node", &[name, FieldSpec::of_struct(CHILDREN, 0, LIST)]);
    let parent = model.add_template("node", &[name, FieldSpec::of_struct(CHILDREN, leaf, LIST)]);
    let root = model.root(
        "root",
        &[
            FieldSpec::scalar(MESH_FILE, Type::String),
            FieldSpec::of_struct(CHILDREN, parent, LIST),
        ],
    );
    let top = model.structs(root, CHILDREN, 1)[0];
    model.string(top, NAME, "parent");
    let leaves = model.structs(top, CHILDREN, 2);
    model.string(leaves[0], NAME, "first");
    model.string(leaves[1], NAME, "second");

    let model = model.save();
    for (first, second, parent, expected, without_model) in [
        (
            &[MASK_CREATURES, MASK_ITEMS][..],
            MASK_TRIGGERS,
            MASK_TRIGGERS,
            0x8000_0003,
            0x8000_0008,
        ),
        (&[0], MASK_ITEMS, MASK_TRIGGERS, 0x8000_0001, 0x8000_0008),
        (&[0], 0, MASK_TRIGGERS, 0x8000_0008, 0x8000_0008),
        (&[0], 0, 0, 0, 0),
    ] {
        let mut physics = Writer::new("PHY", "V1.0");
        let shape = physics.add_template(
            "shap",
            &[
                FieldSpec::scalar(TYPE, Type::U32),
                FieldSpec::scalar(MASK_CREATURES, Type::U8),
                FieldSpec::scalar(MASK_ITEMS, Type::U8),
                FieldSpec::scalar(MASK_TRIGGERS, Type::U8),
            ],
        );
        let node = physics.add_template("node", &[name, FieldSpec::of_struct(CHILDREN, shape, LIST)]);
        let root = physics.root("root", &[FieldSpec::of_struct(CHILDREN, node, LIST)]);
        let nodes = physics.structs(root, CHILDREN, 3);
        for (node, name, flags) in [
            (nodes[0], "parent", &[parent][..]),
            (nodes[1], "second", &[second][..]),
            (nodes[2], "first", first),
        ] {
            physics.string(node, NAME, name);
            let shapes = physics.structs(node, CHILDREN, flags.len());
            for (shape, &flag) in shapes.into_iter().zip(flags) {
                physics.u32(shape, TYPE, 1);
                for field in [MASK_CREATURES, MASK_ITEMS, MASK_TRIGGERS] {
                    physics.u8(shape, field, u8::from(field == flag));
                }
            }
        }

        let phy = physics.save();
        assert_eq!(physics_object_get_groups_mask(&phy, &model), expected);
        assert_eq!(physics_object_get_groups_mask(&phy, &[]), without_model);
    }
}
