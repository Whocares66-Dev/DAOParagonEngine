//! Reading placeable collision shapes and their cooked meshes.

use super::{
    ALL, ANY, CREATURES, ITEMS, Kind, NONWALKABLE, NOT_FADEABLE, PLACEABLES, Point, Pose, STATIC_GEOMETRY, Shape,
    TERRAIN_WALL, TRIGGERS, TriangleMesh, WALKABLE, WATER, compose, pose_of,
};
use crate::bytes;
use crate::gff4::{self, Type};
use crate::model;

// GFF4 field labels in `.phy` files.
const MMH_NAME: u32 = 6000;
const OBJ_TYPE: u32 = 6057;
const SHAPE_TYPE: u32 = 6058;
const SHAPE_ROTATION: u32 = 6060;
const SHAPE_POSITION: u32 = 6061;
const MASK_ALL: u32 = 6063;
const MASK_ITEMS: u32 = 6065;
const MASK_CREATURES: u32 = 6066;
const MASK_PLACEABLES: u32 = 6067;
const MASK_TRIGGERS: u32 = 6068;
const MASK_STATIC_GEOMETRY: u32 = 6069;
const MASK_NONWALKABLE: u32 = 6070;
const BOX_DIM: u32 = 6071;
const RADIUS: u32 = 6072;
const HEIGHT: u32 = 6073;
const COOKED_STREAM: u32 = 6077;
const SHAPE_VOLUME: u32 = 6240;
const SHAPE_NAME: u32 = 6241;
const ALLOW_EMITTER_SPAWN: u32 = 6244;
const FADEABLE: u32 = 6252;
const MASK_WATER: u32 = 6277;
const MASK_TERRAIN_WALL: u32 = 6295;
const MASK_WALKABLE: u32 = 6305;
const TYPE_STRUCT: u32 = 6998;
const CHILDREN: u32 = 6999;

const MAX_PHY_DEPTH: usize = 64;
const MAX_PHY_VISITED: usize = 65_536;

/// Returns a triangle mesh from PhysX's cooked form, the `MMHShapeCookedDataStream` of a `.phy`'s mesh shape: its
/// points and its triangles' indices.
///
/// Returns `None` for bytes that are not a cooked mesh of version 1, or that run out.
pub fn cooked_mesh_of(stream: &[u8]) -> Option<TriangleMesh> {
    const MAGIC: &[u8; 8] = b"NXS\x01MESH";
    const BYTE_INDICES: u32 = 0x8;
    const SHORT_INDICES: u32 = 0x10;
    // After the magic (8), version (4), flags (4), convex edge threshold (4), height field axis (4) and extent (4).
    const COUNTS_AT: usize = 28;
    if stream.len() < COUNTS_AT + 8
        || &stream[..8] != MAGIC
        || bytes::u32_at(stream, 8, "cooked version").ok() != Some(1)
    {
        return None;
    }
    let flags = bytes::u32_at(stream, 12, "cooked flags").unwrap_or(0);
    let points = bytes::u32_at(stream, COUNTS_AT, "cooked points").unwrap_or(0) as usize;
    let triangles = bytes::u32_at(stream, COUNTS_AT + 4, "cooked triangles").unwrap_or(0) as usize;
    let width: usize = if flags & BYTE_INDICES != 0 {
        1
    } else if flags & SHORT_INDICES != 0 {
        2
    } else {
        4
    };
    let points_at = COUNTS_AT + 8;
    if (stream.len() - points_at) / 12 < points {
        return None;
    }
    let indices_at = points_at + points * 12;
    if (stream.len() - indices_at) / (3 * width) < triangles {
        return None;
    }
    let mut mesh = TriangleMesh {
        id: String::new(),
        points: Vec::with_capacity(points),
        triangles: Vec::with_capacity(triangles),
    };
    for i in 0..points {
        let at = points_at + i * 12;
        mesh.points.push([
            bytes::f32_at(stream, at, "cooked x").unwrap_or(0.0),
            bytes::f32_at(stream, at + 4, "cooked y").unwrap_or(0.0),
            bytes::f32_at(stream, at + 8, "cooked z").unwrap_or(0.0),
        ]);
    }
    let index = |n: usize| -> u32 {
        let at = indices_at + n * width;
        match width {
            1 => u32::from(stream[at]),
            2 => u32::from(bytes::u16_at(stream, at, "cooked idx16").unwrap_or(0)),
            _ => bytes::u32_at(stream, at, "cooked idx32").unwrap_or(0),
        }
    };
    for t in 0..triangles {
        mesh.triangles.push([index(3 * t), index(3 * t + 1), index(3 * t + 2)]);
    }
    Some(mesh)
}

/// Returns the mask the engine builds from a `.phy` shape's `MMHShapeCollisionMask*` flags (`0x00589DB0`).
pub fn mask_of_struct(shap: &gff4::Struct<'_>) -> u32 {
    const FLAGS: [(u32, u32); 9] = [
        (MASK_ITEMS, ITEMS),
        (MASK_CREATURES, CREATURES),
        (MASK_PLACEABLES, PLACEABLES),
        (MASK_TRIGGERS, TRIGGERS),
        (MASK_STATIC_GEOMETRY, STATIC_GEOMETRY),
        (MASK_NONWALKABLE, NONWALKABLE),
        (MASK_WALKABLE, WALKABLE),
        (MASK_WATER, WATER),
        (MASK_TERRAIN_WALL, TERRAIN_WALL),
    ];
    let flag = |label: u32| shap.u8(label).unwrap_or(0) != 0;
    let mut mask = if flag(MASK_ALL) { ALL } else { 0 };
    for (label, bit) in FLAGS {
        if flag(label) {
            mask |= bit;
        }
    }
    if mask != 0 {
        mask |= ANY;
    }
    if !flag(FADEABLE) && (mask & STATIC_GEOMETRY) != 0 {
        mask |= NOT_FADEABLE;
    }
    mask
}

fn point_of_floats(floats: Option<gff4::Floats>) -> Point {
    match floats {
        Some(f) if f.len() >= 3 => [f[0], f[1], f[2]],
        _ => [0.0; 3],
    }
}

fn shape_of(shap: &gff4::Struct<'_>, node: &str, object_type: u32) -> Shape {
    let mut shape = Shape {
        name: shap.string(SHAPE_NAME).unwrap_or_default(),
        node: node.to_owned(),
        kind: Kind::from_u32(shap.u32(SHAPE_TYPE).unwrap_or(0)),
        position: point_of_floats(shap.floats(SHAPE_POSITION)),
        mask: mask_of_struct(shap),
        fadeable: shap.u8(FADEABLE).unwrap_or(0) != 0,
        object_type,
        allow_emitter_spawn: shap.u8(ALLOW_EMITTER_SPAWN).unwrap_or(0) != 0,
        volume: shap.f32(SHAPE_VOLUME).unwrap_or(0.0),
        ..Shape::default()
    };
    if let Some(rot) = shap.floats(SHAPE_ROTATION)
        && rot.len() == 4
    {
        shape.rotation = [rot[0], rot[1], rot[2], rot[3]];
    }
    if let Some(size) = shap.child(TYPE_STRUCT) {
        shape.dimensions = point_of_floats(size.floats(BOX_DIM));
        shape.radius = size.f32(RADIUS).unwrap_or(0.0);
        shape.height = size.f32(HEIGHT).unwrap_or(0.0);
        if shape.kind == Kind::Mesh
            && let Some(raw) = size.list_bytes(COOKED_STREAM, Type::U8)
        {
            shape.mesh = cooked_mesh_of(raw).unwrap_or_default();
        }
    }
    shape
}

fn walk_phy(
    node: &gff4::Struct<'_>,
    name: &str,
    object_type: u32,
    depth: usize,
    ancestors: &mut Vec<usize>,
    visited: &mut usize,
    out: &mut Vec<Shape>,
) {
    let at = node.offset();
    if depth >= MAX_PHY_DEPTH || *visited >= MAX_PHY_VISITED || ancestors.contains(&at) {
        return;
    }
    *visited += 1;
    let Some(children) = node.list(CHILDREN) else {
        return;
    };
    ancestors.push(at);
    for child in children.structs() {
        if *visited >= MAX_PHY_VISITED {
            break;
        }
        let label = child.label();
        if label == "shap" {
            out.push(shape_of(&child, name, object_type));
            continue;
        }
        let own = child.string(MMH_NAME);
        let next_name = own.as_deref().unwrap_or(name);
        let next_type = if label == "cobj" {
            child.u32(OBJ_TYPE).unwrap_or(0)
        } else {
            object_type
        };
        walk_phy(&child, next_name, next_type, depth + 1, ancestors, visited, out);
    }
    ancestors.pop();
}

/// Returns a placeable model's shapes, in the file's order; empty for a file that is no `.phy`.
pub fn shapes_of(phy: &gff4::File<'_>) -> Vec<Shape> {
    let mut out = Vec::new();
    let Some(root) = phy.root() else {
        return out;
    };
    if phy.file_type() != "PHY" {
        return out;
    }
    let root_name = root.string(MMH_NAME).unwrap_or_default();
    let mut ancestors = Vec::new();
    let mut visited = 0;
    walk_phy(&root, &root_name, 0, 0, &mut ancestors, &mut visited, &mut out);
    out
}

/// Returns a placeable model's shapes, each in its node's place in the model ([`Shape::frame`]): a door's leaf where
/// the `.mmh`'s node puts it. A shape under a node the model lacks keeps its identity frame.
pub fn shapes_of_with_model(phy: &gff4::File<'_>, model: &model::Hierarchy) -> Vec<Shape> {
    let mut shapes = shapes_of(phy);
    let mut chain = Vec::new();
    for shape in &mut shapes {
        let Some(found_idx) = model.nodes.iter().position(|n| n.name == shape.node) else {
            continue;
        };
        chain.clear();
        let mut cur = Some(found_idx);
        while let Some(at) = cur {
            if at >= model.nodes.len() || chain.len() > model.nodes.len() {
                break;
            }
            chain.push(&model.nodes[at]);
            cur = model.nodes[at].parent;
        }
        let mut frame = Pose::default();
        for node in chain.iter().rev() {
            frame = compose(frame, pose_of(node.rotation, node.translation));
        }
        shape.frame = frame;
    }
    shapes
}

/// Returns a shape's pose in its model, as the engine hands it to PhysX: its node's frame, then its own pose, and for
/// a capsule its inner pose, which stands it up along its own `z` on its position.
pub fn local_pose_of(shape: &Shape) -> Pose {
    let mut own = pose_of(shape.rotation, shape.position);
    if shape.kind == Kind::Capsule {
        const HALF_ROOT_2: f32 = std::f32::consts::FRAC_1_SQRT_2;
        own = compose(
            own,
            pose_of(
                [-HALF_ROOT_2, 0.0, 0.0, HALF_ROOT_2],
                [0.0, 0.0, shape.radius + (shape.height / 2.0)],
            ),
        );
    }
    compose(shape.frame, own)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff4::GENERIC;
    use crate::gff4::test_file::{GENERIC_REFS, Gff4, STRING, U32};

    #[test]
    fn self_referencing_phy_node_terminates_cleanly() {
        let mut g = Gff4::new(*b"PHY ", *b"V0.1");
        let root_t = g.template(*b"GOB ", &[(MMH_NAME, STRING, 0), (CHILDREN, GENERIC, GENERIC_REFS)]);
        let cobj_t = g.template(
            *b"cobj",
            &[
                (MMH_NAME, STRING, 0),
                (OBJ_TYPE, U32, 0),
                (CHILDREN, GENERIC, GENERIC_REFS),
            ],
        );
        let shap_t = g.template(*b"shap", &[(SHAPE_NAME, STRING, 0), (SHAPE_TYPE, U32, 0)]);

        let root = g.add(root_t);
        g.string(root, MMH_NAME, "GOB");
        let cobj = g.add(cobj_t);
        g.string(cobj, MMH_NAME, "door");
        g.u32(cobj, OBJ_TYPE, 2);
        let shap = g.add(shap_t);
        g.string(shap, SHAPE_NAME, "box0");
        g.u32(shap, SHAPE_TYPE, Kind::Box as u32);

        g.generic_structs(cobj, CHILDREN, &[shap, cobj, cobj]);
        g.generic_structs(root, CHILDREN, &[root, cobj]);

        let raw = g.bytes();
        let phy = gff4::File::parse(&raw).expect("valid GFF4");
        let shapes = shapes_of(&phy);
        assert_eq!(shapes.len(), 1);
        assert_eq!(shapes[0].name, "box0");
        assert_eq!(shapes[0].node, "door");
        assert_eq!(shapes[0].object_type, 2);
    }
}
