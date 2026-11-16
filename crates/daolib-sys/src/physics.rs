//! A model's physics shapes (core's `collision::ShapesOf` over its .phy, native/daolib_shim.h): what an effect's
//! emitters are born on.

use crate::{ffi, text};

/// A shape's kind (MMHShapeType).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeKind {
    Sphere,
    Box,
    Capsule,
    Other,
}

/// One shape of a model's .phy, in the frame of the node it hangs under. `position` and `rotation` are the local pose
/// the engine hands PhysX: the file's, and for a capsule its own frame inside it (a turn of -pi/2 about x and
/// radius + height / 2 up the file's z: CapsuleShapePrototype 0x005AF440, SetShapeRadius 0x005AF750, SetShapeHeight
/// 0x005AF7E0, composed by 0x0081B420; native/daolib_shim.cpp's `ShapeLocalPose`), so a capsule lies along its y as
/// PhysX 2.8's does, standing on the file's position along the file frame's +z.
#[derive(Clone, Debug, PartialEq)]
pub struct PhysicsShape {
    /// The node it hangs under: "Chest1", "GOB".
    pub node: String,
    pub kind: ShapeKind,
    pub position: [f32; 3],
    /// x, y, z, w.
    pub rotation: [f32; 4],
    /// A box's half extents.
    pub dimensions: [f32; 3],
    pub radius: f32,
    /// A capsule's distance between its hemispheres' centres.
    pub height: f32,
    /// MMHShapeAllowEmitterSpawn.
    pub allow_emitter_spawn: bool,
    /// MMHShapeVolume: its weight among the shapes an emitter is born on.
    pub volume: f32,
    /// bits0, as the engine builds it from the MMHShapeCollisionMask* flags (0x00589DB0; DAOLib dev/COLLISION.md
    /// section 1): a creature's body capsules are Creatures | Nonwalkable (0x2 | 0x01000000).
    pub mask: u32,
}

/// `Physics::PhysicsObject::GetGroupsMask` (0x00839080) of a model's physics object as made from its `.phy` and `.mmh`
/// (`mmh` empty for none): the object's actors are asked from the first up (0x008390CC-0x008390D1), each for its own
/// groups mask (the actor's slot 0x64 at 0x008390C3-0x008390C6, `PhysicsActor::GetGroupsMask` 0x0081E6C0: the OR of
/// its shapes' bits0), and the first answer that is not 0 is returned (0x008390C8-0x008390CA); 0 with no actor (the
/// zeroed EAX of 0x00839098, the loop skipped at 0x0083909E), as for bytes that are no `.phy`, or with every actor's 0
/// (0x008390D1). The actors are in the order `PhysicsObject::CreateActor` 0x00839DA0 appended them (the push at
/// 0x00839EEF): one for each model node that holds a `.phy` cobj's prototype
/// (`PHYToBlueprintBuilder::EndCollisionObject` 0x005B00D0 keeps it at the node's +0x11C), each node's children in
/// their order before the node itself (`ObjectNode::CreatePhysicsActors` 0x0055E310: the children's slot 0x54 at
/// 0x0055E333-0x0055E361, its own actor at 0x0055E3B5), from the object's root
/// (`Object::CreateNodePhysicsActors` 0x0054D730). A node with no shape has no actor or one of mask 0: passed over
/// either way. What the engine keeps at a placeable's +0x6D8. Left: the array's start and count read again and tested
/// on every pass (0x008390A0-0x008390B1) and the default actor taken for an index past the count (0x008390BA), which
/// the loop's own test (0x008390CF-0x008390D1) never lets happen. Left too: a `.phy` node that is no child of that
/// name of the node it is read under (`ReadPHYNode` 0x0058BA10) is made a new last child of that node
/// (`PHYToBlueprintBuilder::BeginNode` 0x005B01F0: the children searched at 0x005B0285-0x005B02C5, the new node
/// pushed to them at 0x005B0307-0x005B0316), so its actor follows that node's other children's; a [`PhysicsShape`]
/// carries its node's name alone, not the node it was read under, so here a shape's node is the model's first of the
/// name, and the actors of the names the model lacks are asked after the model's, in the file's order, as all are
/// without a model.
pub fn physics_object_get_groups_mask(phy: &[u8], mmh: &[u8]) -> u32 {
    let shapes = physics_shapes(phy);
    let nodes = if mmh.is_empty() {
        Vec::new()
    } else {
        crate::Model::parse(mmh).map(|m| m.nodes()).unwrap_or_default()
    };
    let mut actors = vec![0u32; nodes.len()];
    let mut others: Vec<(&str, u32)> = Vec::new();
    for shape in &shapes {
        if let Some(at) = nodes.iter().position(|n| n.name == shape.node) {
            actors[at] |= shape.mask;
        } else if let Some(other) = others.iter_mut().find(|o| o.0 == shape.node) {
            other.1 |= shape.mask;
        } else {
            others.push((&shape.node, shape.mask));
        }
    }
    // The model's nodes come each before its children: a node's children are those after it that name it, in their
    // order, and a node with no such parent is a top.
    let mut children = vec![Vec::new(); nodes.len()];
    let mut tops = Vec::new();
    for (at, node) in nodes.iter().enumerate() {
        match node.parent {
            Some(parent) if parent < at => children[parent].push(at),
            _ => tops.push(at),
        }
    }
    // Each top's tree, children before their node: the node on the stack with the next of its children to enter.
    let mut stack: Vec<(usize, usize)> = Vec::new();
    for top in tops {
        stack.push((top, 0));
        while let Some(&(at, next)) = stack.last() {
            if let Some(&child) = children[at].get(next) {
                if let Some(entered) = stack.last_mut() {
                    entered.1 += 1;
                }
                stack.push((child, 0));
            } else if actors[at] != 0 {
                return actors[at];
            } else {
                stack.pop();
            }
        }
    }
    others.into_iter().map(|o| o.1).find(|&mask| mask != 0).unwrap_or(0)
}

/// The lowest MMHShapeType `ReadPHYShape` keeps, a sphere's: the 1 it takes from the type at 0x0058A303 before its
/// compare.
const SHAPE_TYPE_FIRST: i32 = 1;

/// A box's MMHShapeType: the second entry (0x0058A53C) of the jump table the switch at 0x0058A30F goes through, the
/// case that reads the dimensions 0x17B7.
const SHAPE_TYPE_BOX: i32 = 2;

/// A capsule's MMHShapeType: the table's third entry (0x0058A540), the case at 0x0058A36B that reads the radius and
/// the height.
const SHAPE_TYPE_CAPSULE: i32 = 3;

/// How far above [`SHAPE_TYPE_FIRST`] a kept MMHShapeType may be: the 4 of the unsigned compare at 0x0058A306, so
/// the last kept is 5, a mesh's.
const SHAPE_TYPE_SPAN: u32 = 4;

/// `ReadPHYShape` (0x00589DB0), the end of it: one shape as DAOLib's `core::collision::ShapesOf` read it from its
/// `shap` struct (`raw`, with the name of the node it hangs under), added to its collision object or cancelled. The
/// reads themselves are DAOLib's (`ShapeOf` and `MaskOf`, Collision.cpp), field for field what the exe reads: the
/// type 0x17AA, the position 0x17AD and rotation 0x17AC, the volume 0x1860, MMHShapeAllowEmitterSpawn 0x1864, bits0
/// from the mask flags of 0x00589F99-0x0058A1CD (All every bit, Items 0x1, Creatures 0x2, Placeables 0x4, Triggers
/// 0x8, StaticGeometry 0x20, Nonwalkable 0x01000000, Walkable 0x02000000, Water 0x100, TerrainWall 0x10000,
/// 0x80000000 with any, None read and dropped) and its 0x2000 for static geometry that is not MMHShapeFadeable
/// (0x0058A1D3-0x0058A20F), then from the type's struct 0x1B56 a sphere's radius 0x17B8, a box's dimensions 0x17B7,
/// a capsule's radius and height 0x17B9, a mesh's cooked stream 0x17BD. What is settled here is the switch at
/// 0x0058A2FF-0x0058A30F: a type from 1 to 5 ends in the builder's slot 0x74 (`PHYToBlueprintBuilder::AddShape`
/// 0x005AEE20), any other in its slot 0x78 (0x0058A4DE-0x0058A4E5, `CancelShape` 0x005AEE40), which made no
/// prototype for it (`SetShapeType` 0x005AF600, its setters each passing over a null one) and so leaves the object
/// without the shape: `None`. A convex (4) and a mesh (5) are kept as [`ShapeKind::Other`].
fn read_phy_shape(raw: &ffi::dl_shape, node: String) -> Option<PhysicsShape> {
    // One unsigned compare, as the exe's: a type below the first wraps above the span.
    if raw.kind.wrapping_sub(SHAPE_TYPE_FIRST) as u32 > SHAPE_TYPE_SPAN {
        return None;
    }
    Some(PhysicsShape {
        node,
        kind: match raw.kind {
            SHAPE_TYPE_FIRST => ShapeKind::Sphere,
            SHAPE_TYPE_BOX => ShapeKind::Box,
            SHAPE_TYPE_CAPSULE => ShapeKind::Capsule,
            _ => ShapeKind::Other,
        },
        position: raw.position,
        rotation: raw.rotation,
        dimensions: raw.dimensions,
        radius: raw.radius,
        height: raw.height,
        allow_emitter_spawn: raw.allow_emitter_spawn != 0,
        volume: raw.volume,
        mask: raw.mask,
    })
}

/// The shapes of a .phy's bytes, in the file's order, each as [`read_phy_shape`] keeps it; none for bytes that are
/// no .phy.
pub fn physics_shapes(phy: &[u8]) -> Vec<PhysicsShape> {
    let raw = unsafe { ffi::dl_shapes_parse(phy.as_ptr(), phy.len()) };
    if raw.is_null() {
        return Vec::new();
    }
    let shapes = (0..unsafe { ffi::dl_shapes_count(raw) })
        .filter_map(|i| {
            let mut s = ffi::dl_shape::default();
            if unsafe { ffi::dl_shapes_at(raw, i, &mut s) } == 0 {
                return None;
            }
            read_phy_shape(&s, text(unsafe { ffi::dl_shapes_node(raw, i) }))
        })
        .collect();
    unsafe { ffi::dl_shapes_free(raw) };
    shapes
}

#[cfg(test)]
mod tests {
    use super::{PhysicsShape, ShapeKind, physics_object_get_groups_mask, physics_shapes};

    /// GFF4 field flags and element types (DAOLib dao/core/Gff4.h).
    const LIST: u32 = 0x8000;
    const STRUCT: u32 = 0x4000;
    const REFERENCE: u32 = 0x2000;
    const GENERIC: u32 = 0xFFFF;
    const T_U8: u32 = 0;
    const T_U32: u32 = 4;
    const T_F32: u32 = 8;
    const T_VECTOR3: u32 = 10;
    const T_VECTOR4: u32 = 12;
    const T_QUATERNION: u32 = 13;

    /// The fields `ReadPHYShape` asks, each by the address of its push.
    const TYPE: u32 = 0x17AA; // 0x00589DFE
    const POSITION: u32 = 0x17AD; // 0x00589E7C
    const ROTATION: u32 = 0x17AC; // 0x00589EBA
    const VOLUME: u32 = 0x1860; // 0x00589F10
    const ALLOW_EMITTER_SPAWN: u32 = 0x1864; // 0x00589F6A
    const MASK_ALL: u32 = 0x17AF; // 0x00589F99
    const MASK_NONE: u32 = 0x17B0; // 0x00589FCD
    const MASK_ITEMS: u32 = 0x17B1; // 0x00589FF9
    const MASK_CREATURES: u32 = 0x17B2; // 0x0058A025
    const MASK_PLACEABLES: u32 = 0x17B3; // 0x0058A057
    const MASK_TRIGGERS: u32 = 0x17B4; // 0x0058A08A
    const MASK_STATIC_GEOMETRY: u32 = 0x17B5; // 0x0058A0BD
    const MASK_NONWALKABLE: u32 = 0x17B6; // 0x0058A0F7
    const MASK_WALKABLE: u32 = 0x18A1; // 0x0058A123
    const MASK_WATER: u32 = 0x1885; // 0x0058A158
    const MASK_TERRAIN_WALL: u32 = 0x1897; // 0x0058A18D
    const FADEABLE: u32 = 0x186C; // 0x0058A1D3
    const TYPE_STRUCT: u32 = 0x1B56; // 0x0058A2BF
    const RADIUS: u32 = 0x17B8; // 0x0058A37A, 0x0058A3D6
    const BOX_DIMENSIONS: u32 = 0x17B7; // case 2
    const HEIGHT: u32 = 0x17B9; // 0x0058A3A2
    const COOKED_STREAM: u32 = 0x17BD; // 0x0058A489
    /// A node's children (MMHChildren), which `ReadPHYNode` 0x0058BA10 walks down to each `shap`.
    const CHILDREN: u32 = 6999;

    /// A field's value in a test file.
    enum V {
        U8(u8),
        U32(u32),
        F32(f32),
        Floats(u32, Vec<f32>),
        Bytes(Vec<u8>),
    }

    type Fields = Vec<(u32, V)>;

    /// A struct laid out: its template's fields (id, type | flags << 16, offset), its bytes, and the byte lists its
    /// slots (by their place in the bytes) are to point at.
    struct Packed {
        fields: Vec<(u32, u32, u32)>,
        bytes: Vec<u8>,
        lists: Vec<(usize, Vec<u8>)>,
    }

    fn pack(fields: &[(u32, V)]) -> Packed {
        let mut p = Packed {
            fields: Vec::new(),
            bytes: Vec::new(),
            lists: Vec::new(),
        };
        for (id, v) in fields {
            let at = p.bytes.len();
            let kind = match v {
                V::U8(b) => {
                    p.bytes.push(*b);
                    T_U8
                }
                V::U32(n) => {
                    p.bytes.extend_from_slice(&n.to_le_bytes());
                    T_U32
                }
                V::F32(f) => {
                    p.bytes.extend_from_slice(&f.to_le_bytes());
                    T_F32
                }
                V::Floats(kind, floats) => {
                    for f in floats {
                        p.bytes.extend_from_slice(&f.to_le_bytes());
                    }
                    *kind
                }
                V::Bytes(bytes) => {
                    p.lists.push((at, bytes.clone()));
                    p.bytes.extend_from_slice(&[0; 4]);
                    T_U8 | (LIST << 16)
                }
            };
            p.fields.push((*id, kind, at as u32));
        }
        p
    }

    /// A `.phy` as the game lays a GFF4 out: a root whose children are the given `shap` structs, each with its own
    /// fields and, where given, its type's struct (0x1B56) held in place with its own.
    fn phy(shapes: &[(Fields, Option<Fields>)]) -> Vec<u8> {
        let mut templates: Vec<(&[u8; 4], Vec<(u32, u32, u32)>, u32)> =
            vec![(b"root", vec![(CHILDREN, GENERIC | ((LIST | REFERENCE) << 16), 0)], 4)];
        let mut data = Vec::new();
        data.extend_from_slice(&4u32.to_le_bytes());
        data.extend_from_slice(&(shapes.len() as u32).to_le_bytes());
        let elements_at = data.len();
        data.resize(elements_at + 8 * shapes.len(), 0);
        for (i, (own, kind)) in shapes.iter().enumerate() {
            let template = templates.len() as u32;
            let mut shap = pack(own);
            let mut inner_template = None;
            if let Some(kind) = kind {
                let inner = pack(kind);
                let at = shap.bytes.len();
                shap.fields
                    .push((TYPE_STRUCT, (template + 1) | (STRUCT << 16), at as u32));
                shap.lists.extend(inner.lists.into_iter().map(|(p, b)| (p + at, b)));
                shap.bytes.extend_from_slice(&inner.bytes);
                inner_template = Some((inner.fields, inner.bytes.len() as u32));
            }
            let start = data.len();
            let element = elements_at + 8 * i;
            data[element..element + 4].copy_from_slice(&(template | (STRUCT << 16)).to_le_bytes());
            data[element + 4..element + 8].copy_from_slice(&(start as u32).to_le_bytes());
            data.extend_from_slice(&shap.bytes);
            for (slot, bytes) in &shap.lists {
                let list = data.len() as u32;
                data.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                data.extend_from_slice(bytes);
                data[start + slot..start + slot + 4].copy_from_slice(&list.to_le_bytes());
            }
            templates.push((b"shap", shap.fields, shap.bytes.len() as u32));
            if let Some((fields, size)) = inner_template {
                templates.push((b"kind", fields, size));
            }
        }
        let mut file = b"GFF V4.0PC  PHY V1.0".to_vec();
        file.extend_from_slice(&(templates.len() as u32).to_le_bytes());
        file.extend_from_slice(&0u32.to_le_bytes());
        let mut fields_at = 28 + 16 * templates.len();
        let mut fields = Vec::new();
        for (label, list, size) in &templates {
            file.extend_from_slice(*label);
            file.extend_from_slice(&(list.len() as u32).to_le_bytes());
            file.extend_from_slice(&(fields_at as u32).to_le_bytes());
            file.extend_from_slice(&size.to_le_bytes());
            for (id, kind, offset) in list {
                for v in [id, kind, offset] {
                    fields.extend_from_slice(&v.to_le_bytes());
                }
            }
            fields_at += 12 * list.len();
        }
        file.extend_from_slice(&fields);
        let data_at = file.len() as u32;
        file[24..28].copy_from_slice(&data_at.to_le_bytes());
        file.extend_from_slice(&data);
        file
    }

    /// A shape of a type with the given fields more, its type's struct there and empty.
    fn typed(kind: u32, more: Fields) -> (Fields, Option<Fields>) {
        let mut fields = vec![(TYPE, V::U32(kind))];
        fields.extend(more);
        (fields, Some(Vec::new()))
    }

    /// The one shape of a file of one sphere with the given fields more.
    fn sphere_with(more: Fields) -> PhysicsShape {
        let shapes = physics_shapes(&phy(&[typed(1, more)]));
        assert_eq!(shapes.len(), 1);
        shapes.into_iter().next().expect("the sphere")
    }

    /// The bits0 of a sphere with the given flag bytes.
    fn mask_of(flags: &[(u32, u8)]) -> u32 {
        sphere_with(flags.iter().map(|&(id, byte)| (id, V::U8(byte))).collect()).mask
    }

    /// PhysX 2's cooked triangle mesh as a mesh shape's 0x17BD holds it: "NXS" 1 "MESH", version 1, flags 8 (an index
    /// a byte), the three height-field words, then four points and two triangles.
    fn cooked_square() -> Vec<u8> {
        let mut s = b"NXS\x01MESH".to_vec();
        s.extend_from_slice(&1u32.to_le_bytes());
        s.extend_from_slice(&8u32.to_le_bytes());
        s.extend_from_slice(&0.0f32.to_le_bytes());
        s.extend_from_slice(&255u32.to_le_bytes());
        s.extend_from_slice(&0.0f32.to_le_bytes());
        s.extend_from_slice(&4u32.to_le_bytes());
        s.extend_from_slice(&2u32.to_le_bytes());
        for point in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]] {
            for f in point {
                s.extend_from_slice(&f.to_le_bytes());
            }
        }
        s.extend_from_slice(&[0, 1, 2, 1, 3, 2]);
        s
    }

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

    /// `ReadPHYShape` 0x00589DB0, 0x0058A1C9-0x0058A1CD: with any mask bit set bits0 has 0x80000000 too; with none it
    /// is 0, the high bit not set.
    #[test]
    fn read_phy_shape_sets_the_high_bit_with_any_other() {
        assert_eq!(mask_of(&[]), 0);
        assert_eq!(mask_of(&[(MASK_ITEMS, 0), (MASK_NONE, 1)]), 0);
        assert_eq!(mask_of(&[(MASK_ITEMS, 1)]), 0x8000_0001);
        assert_eq!(mask_of(&[(MASK_TRIGGERS, 1)]) & 0x8000_0000, 0x8000_0000);
    }

    /// `ReadPHYShape` 0x00589DB0, 0x0058A1D3-0x0058A20F: static geometry (0x20) whose MMHShapeFadeable (0x186C) is 0
    /// or not there gets 0x2000 as well; a fadeable one does not, nor does a shape without 0x20 whatever its
    /// fadeable. All's every bit has both already.
    #[test]
    fn read_phy_shape_marks_static_geometry_that_does_not_fade() {
        assert_eq!(mask_of(&[(MASK_STATIC_GEOMETRY, 1)]), 0x8000_2020);
        assert_eq!(mask_of(&[(MASK_STATIC_GEOMETRY, 1), (FADEABLE, 0)]), 0x8000_2020);
        assert_eq!(mask_of(&[(MASK_STATIC_GEOMETRY, 1), (FADEABLE, 1)]), 0x8000_0020);
        assert_eq!(mask_of(&[(MASK_STATIC_GEOMETRY, 1), (FADEABLE, 7)]), 0x8000_0020);
        assert_eq!(mask_of(&[(MASK_PLACEABLES, 1), (FADEABLE, 0)]), 0x8000_0004);
        assert_eq!(mask_of(&[(FADEABLE, 0)]), 0);
        assert_eq!(mask_of(&[(MASK_ALL, 1), (FADEABLE, 1)]), 0xFFFF_FFFF);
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

    /// `ReadPHYShape` 0x00589DB0, 0x0058A3C7-0x0058A3ED: a sphere's radius is its type struct's 0x17B8.
    #[test]
    fn read_phy_shape_reads_a_spheres_radius() {
        let file = phy(&[(vec![(TYPE, V::U32(1))], Some(vec![(RADIUS, V::F32(0.75))]))]);
        let shapes = physics_shapes(&file);
        assert_eq!(shapes.len(), 1);
        assert_eq!((shapes[0].kind, shapes[0].radius), (ShapeKind::Sphere, 0.75));
    }

    /// `ReadPHYShape` 0x00589DB0, case 2: a box's dimensions are its type struct's 0x17B7, three floats handed to
    /// slot 0x50.
    #[test]
    fn read_phy_shape_reads_a_boxs_dimensions() {
        let dimensions = V::Floats(T_VECTOR3, vec![0.5, 1.25, 2.0]);
        let file = phy(&[(vec![(TYPE, V::U32(2))], Some(vec![(BOX_DIMENSIONS, dimensions)]))]);
        let shapes = physics_shapes(&file);
        assert_eq!(shapes.len(), 1);
        assert_eq!(
            (shapes[0].kind, shapes[0].dimensions),
            (ShapeKind::Box, [0.5, 1.25, 2.0])
        );
    }

    /// `ReadPHYShape` 0x00589DB0, 0x0058A36B-0x0058A3B9: a capsule's radius is its type struct's 0x17B8 and its
    /// height 0x17B9.
    #[test]
    fn read_phy_shape_reads_a_capsules_radius_and_height() {
        let kind = vec![(RADIUS, V::F32(0.25)), (HEIGHT, V::F32(1.5))];
        let file = phy(&[(vec![(TYPE, V::U32(3))], Some(kind))]);
        let shapes = physics_shapes(&file);
        assert_eq!(shapes.len(), 1);
        assert_eq!(
            (shapes[0].kind, shapes[0].radius, shapes[0].height),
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

    /// `CapsuleShapePrototype` 0x005AF440: the prototype `SetShapeType` 0x005AF600 makes for type 3 is of shape type
    /// 3 (the push at 0x005AF490), a capsule, and no other type's is.
    #[test]
    fn capsule_shape_prototype_is_of_the_capsule_kind() {
        assert_eq!(capsule_with(vec![], vec![]).kind, ShapeKind::Capsule);
        for other in [1, 2, 4, 5] {
            let shapes = physics_shapes(&phy(&[typed(other, vec![])]));
            assert_eq!(shapes.len(), 1);
            assert_ne!(shapes[0].kind, ShapeKind::Capsule, "type {other}");
        }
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

    /// The constructor's own radius 1, height 1 and inner z 1.5 (0x005AF49B, 0x005AF4A7, 0x005AF46D) never stand:
    /// `ReadPHYShape`'s capsule case hands both setters the file's value or 0 (0x0058A36B-0x0058A3B9), so a capsule
    /// whose type struct has neither is of radius 0 and height 0 at the file's position, and one with the radius
    /// alone is that radius up.
    #[test]
    fn capsule_shape_prototype_defaults_give_way_to_the_files_radius_and_height() {
        let position = || (POSITION, V::Floats(T_VECTOR4, vec![1.0, 2.0, 3.0, 1.0]));
        let bare = capsule_with(vec![position()], vec![]);
        assert_eq!((bare.radius, bare.height), (0.0, 0.0));
        assert!(near(bare.position, [1.0, 2.0, 3.0]), "{:?}", bare.position);
        let radius = capsule_with(vec![position()], vec![(RADIUS, V::F32(0.5))]);
        assert_eq!((radius.radius, radius.height), (0.5, 0.0));
        assert!(near(radius.position, [1.0, 2.0, 3.5]), "{:?}", radius.position);
        let height = capsule_with(vec![position()], vec![(HEIGHT, V::F32(3.0))]);
        assert_eq!((height.radius, height.height), (0.0, 3.0));
        assert!(near(height.position, [1.0, 2.0, 4.5]), "{:?}", height.position);
    }

    /// `ShapePrototype::GetLocalPose` 0x0081B420 puts the capsule's inner frame inside the file's pose, the inner
    /// first: under a file turn of +pi/2 about x the two turns cancel and the inner (0, 0, radius + height / 2) is
    /// turned to -y of the file's position, which itself is not turned.
    #[test]
    fn capsule_shape_prototype_frame_is_inside_the_files_pose() {
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let capsule = capsule_with(
            vec![
                (POSITION, V::Floats(T_VECTOR4, vec![1.0, 2.0, 3.0, 1.0])),
                (ROTATION, V::Floats(T_QUATERNION, vec![half, 0.0, 0.0, half])),
            ],
            vec![(RADIUS, V::F32(0.25)), (HEIGHT, V::F32(1.5))],
        );
        assert!(
            same_turn(capsule.rotation, [0.0, 0.0, 0.0, 1.0]),
            "{:?}",
            capsule.rotation
        );
        assert!(near(capsule.position, [1.0, 1.0, 3.0]), "{:?}", capsule.position);
    }

    /// `ShapePrototype::GetLocalPose` 0x0081B420: the file's position is the outer matrix's translation
    /// (`FromQuaternionTranslation` 0x004D3D00 at 0x0081B4D5), so the file's turn moves the inner offset but never the
    /// file's position: under a turn of +pi/2 about y, which takes z to +x, a capsule's lift of 1 goes to +x, and a
    /// sphere, which has no offset, stays at the file's position.
    #[test]
    fn get_local_pose_turns_the_inner_offset_and_not_the_files_position() {
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let pose = || {
            vec![
                (POSITION, V::Floats(T_VECTOR4, vec![1.0, 2.0, 3.0, 1.0])),
                (ROTATION, V::Floats(T_QUATERNION, vec![0.0, half, 0.0, half])),
            ]
        };
        let capsule = capsule_with(pose(), vec![(RADIUS, V::F32(0.25)), (HEIGHT, V::F32(1.5))]);
        assert!(near(capsule.position, [2.0, 2.0, 3.0]), "{:?}", capsule.position);
        let sphere = sphere_with(pose());
        assert!(near(sphere.position, [1.0, 2.0, 3.0]), "{:?}", sphere.position);
    }

    /// `ShapePrototype::GetLocalPose` 0x0081B420, 0x0081B497-0x0081B4D1: the file's position is divided by its w
    /// before it becomes the translation, so (2, 4, 6, 2) stands a sphere at (1, 2, 3) and a capsule lifted 1 at
    /// (1, 2, 4).
    #[test]
    fn get_local_pose_divides_the_files_position_by_its_w() {
        let position = || (POSITION, V::Floats(T_VECTOR4, vec![2.0, 4.0, 6.0, 2.0]));
        let sphere = sphere_with(vec![position()]);
        assert!(near(sphere.position, [1.0, 2.0, 3.0]), "{:?}", sphere.position);
        let capsule = capsule_with(vec![position()], vec![(RADIUS, V::F32(0.25)), (HEIGHT, V::F32(1.5))]);
        assert!(near(capsule.position, [1.0, 2.0, 4.0]), "{:?}", capsule.position);
    }

    /// `ShapePrototype::GetLocalPose` 0x0081B420, 0x0081B488-0x0081B4A0: a w of 0 gives the scale 1 (FLD1), not a
    /// division by 0, so (2, 4, 6, 0) stands a sphere at (2, 4, 6).
    #[test]
    fn get_local_pose_takes_a_position_of_w_0_as_it_is() {
        let sphere = sphere_with(vec![(POSITION, V::Floats(T_VECTOR4, vec![2.0, 4.0, 6.0, 0.0]))]);
        assert!(near(sphere.position, [2.0, 4.0, 6.0]), "{:?}", sphere.position);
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

    /// `SetShapeRadius` 0x005AF750, 0x005AF76D-0x005AF772: a capsule's prototype takes the radius, the height
    /// (`SetShapeHeight` 0x005AF7E0) being another field that the radius does not change.
    #[test]
    fn set_shape_radius_gives_a_capsule_its_radius() {
        let capsule = capsule_with(vec![], vec![(RADIUS, V::F32(0.75)), (HEIGHT, V::F32(2.0))]);
        assert_eq!((capsule.radius, capsule.height), (0.75, 2.0));
        let wider = capsule_with(vec![], vec![(RADIUS, V::F32(1.25)), (HEIGHT, V::F32(2.0))]);
        assert_eq!((wider.radius, wider.height), (1.25, 2.0));
    }

    /// `SetShapeRadius` 0x005AF750, 0x005AF77B-0x005AF7BD: a capsule's inner position is (0, 0, height * 0.5 + radius)
    /// (the 0.5 at 0x00AE70F8), so the radius lifts the centre by the whole of itself up the file's z, on top of half
    /// the height, and moves it along neither x nor y.
    #[test]
    fn set_shape_radius_lifts_a_capsules_centre_by_the_radius() {
        let at = |radius: f32, height: f32| {
            capsule_with(
                vec![(POSITION, V::Floats(T_VECTOR4, vec![1.0, 2.0, 3.0, 1.0]))],
                vec![(RADIUS, V::F32(radius)), (HEIGHT, V::F32(height))],
            )
            .position
        };
        // Radius 0.5 and height 2: 0.5 + 1 up.
        assert!(near(at(0.5, 2.0), [1.0, 2.0, 4.5]), "{:?}", at(0.5, 2.0));
        // The radius alone grown by 1: the centre 1 higher, not half of it.
        assert!(near(at(1.5, 2.0), [1.0, 2.0, 5.5]), "{:?}", at(1.5, 2.0));
        // With no height the centre is the radius up.
        assert!(near(at(0.25, 0.0), [1.0, 2.0, 3.25]), "{:?}", at(0.25, 0.0));
    }

    /// `SetShapeRadius` 0x005AF750 with `ShapePrototype::GetLocalPose` 0x0081B420: the radius is written to the inner
    /// position, which lies inside the file's pose, so it lifts the capsule along the file frame's z and not the
    /// node's: under a file turn of +pi/2 about x, which takes z to -y, a radius grown by 1 moves the centre 1 down y.
    #[test]
    fn set_shape_radius_lifts_a_capsule_along_the_files_own_z() {
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let at = |radius: f32| {
            capsule_with(
                vec![
                    (POSITION, V::Floats(T_VECTOR4, vec![1.0, 2.0, 3.0, 1.0])),
                    (ROTATION, V::Floats(T_QUATERNION, vec![half, 0.0, 0.0, half])),
                ],
                vec![(RADIUS, V::F32(radius)), (HEIGHT, V::F32(1.0))],
            )
            .position
        };
        assert!(near(at(0.5), [1.0, 1.0, 3.0]), "{:?}", at(0.5));
        assert!(near(at(1.5), [1.0, 0.0, 3.0]), "{:?}", at(1.5));
    }

    /// `SetShapeHeight` 0x005AF7E0, 0x005AF7F5-0x005AF7FB: a capsule's prototype takes the height it is handed, the
    /// file's 0x17B9 or the 0 `ReadPHYShape` reads for a type struct without it (0x0058A393), and its radius
    /// (`SetShapeRadius` 0x005AF750) is another field that the height does not change.
    #[test]
    fn set_shape_height_gives_a_capsule_its_height() {
        let capsule = capsule_with(vec![], vec![(RADIUS, V::F32(0.75)), (HEIGHT, V::F32(2.0))]);
        assert_eq!((capsule.radius, capsule.height), (0.75, 2.0));
        let taller = capsule_with(vec![], vec![(RADIUS, V::F32(0.75)), (HEIGHT, V::F32(3.5))]);
        assert_eq!((taller.radius, taller.height), (0.75, 3.5));
        let none = capsule_with(vec![], vec![(RADIUS, V::F32(0.75))]);
        assert_eq!((none.radius, none.height), (0.75, 0.0));
    }

    /// `SetShapeHeight` 0x005AF7E0, 0x005AF804-0x005AF848: a capsule's inner position is (0, 0, height * 0.5 + radius)
    /// (the 0.5 at 0x00AE70F8), so the height lifts the centre by half of itself up the file's z, on top of the whole
    /// radius, and moves it along neither x nor y.
    #[test]
    fn set_shape_height_lifts_a_capsules_centre_by_half_the_height() {
        let at = |radius: f32, height: f32| {
            capsule_with(
                vec![(POSITION, V::Floats(T_VECTOR4, vec![1.0, 2.0, 3.0, 1.0]))],
                vec![(RADIUS, V::F32(radius)), (HEIGHT, V::F32(height))],
            )
            .position
        };
        // Radius 0.5 and height 2: 0.5 + 1 up.
        assert!(near(at(0.5, 2.0), [1.0, 2.0, 4.5]), "{:?}", at(0.5, 2.0));
        // The height alone grown by 2: the centre 1 higher, not 2.
        assert!(near(at(0.5, 4.0), [1.0, 2.0, 5.5]), "{:?}", at(0.5, 4.0));
        // With no radius the centre is half the height up.
        assert!(near(at(0.0, 3.0), [1.0, 2.0, 4.5]), "{:?}", at(0.0, 3.0));
        // With no height the centre is the radius up.
        assert!(near(at(0.5, 0.0), [1.0, 2.0, 3.5]), "{:?}", at(0.5, 0.0));
    }

    /// `SetShapeHeight` 0x005AF7E0 with `ShapePrototype::GetLocalPose` 0x0081B420: the height is written to the inner
    /// position, which lies inside the file's pose, so it lifts the capsule along the file frame's z and not the
    /// node's: under a file turn of +pi/2 about x, which takes z to -y, a height grown by 2 moves the centre 1 down y.
    #[test]
    fn set_shape_height_lifts_a_capsule_along_the_files_own_z() {
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let at = |height: f32| {
            capsule_with(
                vec![
                    (POSITION, V::Floats(T_VECTOR4, vec![1.0, 2.0, 3.0, 1.0])),
                    (ROTATION, V::Floats(T_QUATERNION, vec![half, 0.0, 0.0, half])),
                ],
                vec![(RADIUS, V::F32(0.5)), (HEIGHT, V::F32(height))],
            )
            .position
        };
        assert!(near(at(1.0), [1.0, 1.0, 3.0]), "{:?}", at(1.0));
        assert!(near(at(3.0), [1.0, 0.0, 3.0]), "{:?}", at(3.0));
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
        let mut scene = crate::Collision::new();
        assert_eq!(scene.triangle_count(), 0);
        scene.add_prop(&file, &[], [0.0; 3], [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(scene.triangle_count(), 2);
    }

    /// `PhysicsObject::GetGroupsMask` 0x00839080: an object with no actors never asks one (the loop skipped at 0x0083909E)
    /// and answers the zeroed EAX (0x00839098), 0: bytes that are no `.phy`, with a model or without, make no actor.
    #[test]
    fn physics_object_get_groups_mask_of_no_actors_is_zero() {
        assert_eq!(physics_object_get_groups_mask(&[], &[]), 0);
        assert_eq!(physics_object_get_groups_mask(b"not a phy", &[]), 0);
        assert_eq!(physics_object_get_groups_mask(b"not a phy", b"not a model"), 0);
    }
}
