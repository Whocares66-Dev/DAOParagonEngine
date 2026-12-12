use super::cloth::cloth_of;
use super::{
    CHILDREN, Export, Hierarchy, MATERIAL_OBJECT, MeshRef, NODE_ID, NODES_DEEP, Node, NodeKind, WeaponTrail, flag,
};
use crate::bytes::ReadError;
use crate::gff4::{self, Type};
use crate::mesh::{number, word};

pub(super) const MODEL_MESH_FILE: u32 = 6005;
pub(super) const MESH_GROUP_NAME: u32 = 6006;
pub(super) const TRANSLATION: u32 = 6047;
pub(super) const ROTATION: u32 = 6048;
pub(super) const EXPORT_NAME: u32 = 6052;
pub(super) const EXPORT_CONTROLLER_TYPE: u32 = 6053;
const MESH_CAST_RUNTIME_SHADOW: u32 = 6176;
pub(super) const MESH_CUT_AWAY: u32 = 6193;
const CRUST_HOOK_ID: u32 = 6235;
const EXPORT_VARIABLE_TYPE: u32 = 6238;
pub(super) const BONE_INDEX: u32 = 6254;
pub(super) const BONES_USED: u32 = 6255;
pub(super) const TOTAL_BONES: u32 = 6256;
const EXPORT_CONTROLLER_INDEX: u32 = 6274;
pub(super) const SCALE: u32 = 6278;
const TRAIL_SEGMENT_LENGTH: u32 = 6292;
const TRAIL_DURATION: u32 = 6293;
pub(super) const SOUND_MATERIAL: u32 = 6330;
/// MMHBoundingBoxMin and MMHBoundingBoxMax (0x17A6, 0x17A7): a `bbox` child's corners, four floats each.
pub(super) const BOUNDING_BOX_MIN: u32 = 6054;
pub(super) const BOUNDING_BOX_MAX: u32 = 6055;
const REMOTE_TINT: u32 = 6332;
const IS_VFX_MESH: u32 = 6334;
const USE_VARIATION_TINT: u32 = 6340;
const MESH_DEFAULT_HIDDEN: u32 = 6346;
pub(super) const MMH_NAME: u32 = 6000;

/// A transform or export of a node. A later transform of a kind replaces an earlier one.
fn transform_of(child: &gff4::Struct<'_>, node: &mut Node) {
    match child.label() {
        "trsl" => {
            if let Some(at) = child.floats(TRANSLATION).filter(|f| f.len() >= 3) {
                node.translation = [at[0], at[1], at[2]];
            }
        }
        "rota" => {
            if let Some(turn) = child.floats(ROTATION).filter(|f| f.len() >= 4) {
                node.rotation = [turn[0], turn[1], turn[2], turn[3]];
            }
        }
        "scal" => node.scale = child.f32(SCALE),
        "xprt" => node.exports.push(Export {
            name: child.string(EXPORT_NAME).unwrap_or_default(),
            controller_type: child.u32(EXPORT_CONTROLLER_TYPE).unwrap_or(0),
            variable_type: child.u32(EXPORT_VARIABLE_TYPE).unwrap_or(0),
            controller_index: child.u32(EXPORT_CONTROLLER_INDEX).unwrap_or(0),
        }),
        _ => {}
    }
}

/// Whether a child struct is a node: it has both a name and children.
fn is_node(s: &gff4::Struct<'_>) -> bool {
    s.has(CHILDREN) && s.has(MMH_NAME)
}

/// A mesh node's mesh, where it names a chunk.
fn mesh_of(s: &gff4::Struct<'_>) -> Option<MeshRef> {
    let chunk = s.string(MESH_GROUP_NAME).filter(|c| !c.is_empty())?;
    let bones = s
        .list_bytes(BONES_USED, Type::U32)
        .or_else(|| s.list_bytes(BONES_USED, Type::S32))
        .unwrap_or_default();
    Some(MeshRef {
        chunk,
        material: s.string(MATERIAL_OBJECT).unwrap_or_default(),
        part: s.string(NODE_ID).unwrap_or_default(),
        bones_used: bones
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(i32::from_le_bytes)
            .collect(),
        cut_away: flag(s, MESH_CUT_AWAY),
        use_variation_tint: flag(s, USE_VARIATION_TINT),
        default_hidden: flag(s, MESH_DEFAULT_HIDDEN),
        casts_runtime_shadow: flag(s, MESH_CAST_RUNTIME_SHADOW),
        is_vfx_mesh: flag(s, IS_VFX_MESH),
    })
}

fn node_of(s: &gff4::Struct<'_>, parent: Option<usize>) -> Node {
    let kind = NodeKind::from_label(s.label());
    Node {
        name: s.string(MMH_NAME).unwrap_or_default(),
        parent,
        sound_material: number(s, SOUND_MATERIAL).map(|m| m as u8),
        crust_hook: number(s, CRUST_HOOK_ID)
            .filter(|_| kind == NodeKind::Crust)
            .map(|h| h as u8),
        trail: (kind == NodeKind::WeaponTrail).then(|| WeaponTrail {
            material: s.string(MATERIAL_OBJECT).unwrap_or_default(),
            segment_length: s.f32(TRAIL_SEGMENT_LENGTH).unwrap_or(0.0),
            duration: s.f32(TRAIL_DURATION).unwrap_or(0.0),
            use_variation_tint: flag(s, USE_VARIATION_TINT),
        }),
        cloth: (kind == NodeKind::Cloth).then(|| cloth_of(s)),
        bone: number(s, BONE_INDEX)
            .and_then(|b| i32::try_from(b).ok())
            .and_then(|b| u32::try_from(b).ok()),
        mesh: mesh_of(s),
        kind,
        ..Node::default()
    }
}

/// The node kinds whose readers read a `bbox` child (`ReadBoneBlueprint` 0x00595610, `ReadMeshBlueprint` 0x00594D40,
/// `ReadEmitterTargetBlueprint` 0x00595A90, `ReadCrustBlueprint` 0x00591460, each calling `ReadNodeBoundingBox`); any
/// other kind's reader passes one over.
const READS_BOX: [NodeKind; 4] = [NodeKind::Node, NodeKind::Mesh, NodeKind::EmitterTarget, NodeKind::Crust];

/// A corner a `bbox` gives: its field's four floats, (0, 0, 0, 1) where it has none (`ReadFloatVector4`'s default,
/// 0x0058D2F0).
fn corner(s: &gff4::Struct<'_>, label: u32) -> [f32; 4] {
    s.vector4(label).unwrap_or([0.0, 0.0, 0.0, 1.0])
}

#[derive(Default)]
struct Tree {
    nodes: Vec<Node>,
    bounding_box: [[f32; 4]; 2],
}

impl Tree {
    /// Appends nodes in file order and stops at the depth limit. The last box read by a blueprint wins.
    fn walk(&mut self, s: &gff4::Struct<'_>, parent: Option<usize>, depth: usize, read_bounds: bool) {
        if depth > NODES_DEEP {
            return;
        }
        let index = self.nodes.len();
        let node = node_of(s, parent);
        let reads_box = read_bounds && READS_BOX.contains(&node.kind);
        self.nodes.push(node);
        if let Some(parent) = parent {
            self.nodes[parent].children.push(index);
        }
        let children = s.list(CHILDREN);
        for child in children.iter().flat_map(gff4::List::structs) {
            transform_of(&child, &mut self.nodes[index]);
            let is_box = child.label() == "bbox";
            if is_box && reads_box {
                self.bounding_box = [corner(&child, BOUNDING_BOX_MIN), corner(&child, BOUNDING_BOX_MAX)];
            }

            // A bbox with node fields is still in the hierarchy. The box reader treats it as a leaf.
            if is_node(&child) {
                self.walk(&child, Some(index), depth + 1, read_bounds && !is_box);
            }
        }
    }
}

/// Reads a model's hierarchy. Refuses bytes that are no GFF4, or whose top struct names no mesh file (6005).
pub fn read(bytes: &[u8]) -> Result<Hierarchy, ReadError> {
    let file = gff4::File::parse(bytes)?;
    let root = file.root().filter(|r| r.has(MODEL_MESH_FILE)).ok_or(ReadError {
        at: 0,
        what: "a model hierarchy: a top struct with a mesh file",
    })?;
    let mut tree = Tree::default();
    let children = root.list(CHILDREN);
    for top in children.iter().flat_map(gff4::List::structs) {
        if is_node(&top) {
            tree.walk(&top, None, 0, true);
        }
    }
    Ok(Hierarchy {
        name: root.string(MMH_NAME).unwrap_or_default(),
        mesh_file: root.string(MODEL_MESH_FILE).unwrap_or_default(),
        total_bones: word(&root, TOTAL_BONES),
        nodes: tree.nodes,
        bounding_box: tree.bounding_box,
        has_remote_material: root.has(REMOTE_TINT),
    })
}
