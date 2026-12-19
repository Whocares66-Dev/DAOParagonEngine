use super::cloth::cloth_of;
use super::{
    CHILDREN, Export, Hierarchy, MATERIAL_OBJECT, MESH_CAST_RUNTIME_SHADOW, MeshRef, NODE_ID, NODES_DEEP, Node,
    NodeKind, WeaponTrail, flag,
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
const MODEL_MESH_LIST: u32 = 6306;
const NODE_MESH_NAME: u32 = 6307;
pub(super) const SOUND_MATERIAL: u32 = 6330;
/// MMHBoundingBoxMin and MMHBoundingBoxMax (0x17A6, 0x17A7): a `bbox` child's corners, four floats each.
pub(super) const BOUNDING_BOX_MIN: u32 = 6054;
pub(super) const BOUNDING_BOX_MAX: u32 = 6055;
const REMOTE_TINT: u32 = 6332;
const IS_VFX_MESH: u32 = 6334;
const USE_VARIATION_TINT: u32 = 6340;
const MESH_DEFAULT_HIDDEN: u32 = 6346;
pub(super) const MMH_NAME: u32 = 6000;

/// The variable types `ReadExport` passes over: a gob's rotation and translation.
const GOB_VARIABLE_TYPES: [u32; 2] = [4, 5];
/// The variable types `ReadExport` keeps on the blueprint itself: the remote material's tint colour, fresnel falloff
/// and alpha (0x21, 0x22, 0x23).
const REMOTE_MATERIAL_VARIABLE_TYPES: [u32; 3] = [33, 34, 35];

/// `ReadExport` (0x0058F690): files an `xprt` by its variable type. A gob's rotation or translation is passed over,
/// a remote material's export goes to the blueprint's list (`blueprint`) whichever node it sits under, and any other
/// goes to the node's (`node`). Under the top struct there is no node (`ReadObjectBlueprint` 0x00595E90 hands the
/// exe's reader a null one), so `node` is `None` there and an export of another type is left out.
fn export_of(child: &gff4::Struct<'_>, node: Option<&mut Node>, blueprint: &mut Vec<Export>) {
    let variable_type = child.u32(EXPORT_VARIABLE_TYPE).unwrap_or(0);
    if GOB_VARIABLE_TYPES.contains(&variable_type) {
        return;
    }
    let exports = if REMOTE_MATERIAL_VARIABLE_TYPES.contains(&variable_type) {
        blueprint
    } else if let Some(node) = node {
        &mut node.exports
    } else {
        return;
    };
    exports.push(Export {
        name: child.string(EXPORT_NAME).unwrap_or_default(),
        controller_type: child.u32(EXPORT_CONTROLLER_TYPE).unwrap_or(0),
        variable_type,
        controller_index: child.u32(EXPORT_CONTROLLER_INDEX).unwrap_or(0),
    });
}

/// A transform or export of a node. A later transform of a kind replaces an earlier one.
fn transform_of(child: &gff4::Struct<'_>, node: &mut Node, blueprint: &mut Vec<Export>) {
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
        "xprt" => export_of(child, Some(node), blueprint),
        // `ReadEmitterSplatParams` (0x005902D0) routes `xprt` children under `spla` onto the parent emitter blueprint.
        "spla" if node.kind == NodeKind::Emitter => {
            for sub in child.structs_iter(CHILDREN) {
                if sub.label() == "xprt" {
                    export_of(&sub, Some(&mut *node), blueprint);
                }
            }
        }
        _ => {}
    }
}

/// Whether a child struct is a node: it has both a name and children.
fn is_node(s: &gff4::Struct<'_>) -> bool {
    s.has(CHILDREN) && s.has(MMH_NAME)
}

fn same_name(a: &str, b: &str) -> bool {
    a.chars()
        .flat_map(char::to_lowercase)
        .eq(b.chars().flat_map(char::to_lowercase))
}

impl Node {
    /// Whether the node goes by a name, in any case.
    pub fn is_named(&self, name: &str) -> bool {
        same_name(&self.name, name)
    }
}

impl Export {
    /// Whether a clip's channel names this export, in any case.
    pub fn is_named(&self, channel: &str) -> bool {
        same_name(&self.name, channel)
    }
}

/// A mesh node's mesh, where it names a chunk.
fn mesh_of(s: &gff4::Struct<'_>, mesh_files: &[String]) -> Option<MeshRef> {
    let chunk = s.string(MESH_GROUP_NAME).filter(|c| !c.is_empty())?;
    let mesh_file = s.string(NODE_MESH_NAME).unwrap_or_default();
    let mesh_index = if mesh_file.is_empty() {
        0
    } else {
        mesh_files
            .iter()
            .position(|name| same_name(name, &mesh_file))
            .unwrap_or(0)
    };
    let bones = s
        .list_bytes(BONES_USED, Type::U32)
        .or_else(|| s.list_bytes(BONES_USED, Type::S32))
        .unwrap_or_default();
    Some(MeshRef {
        chunk,
        mesh_file,
        mesh_index,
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

fn node_of(s: &gff4::Struct<'_>, parent: Option<usize>, mesh_files: &[String]) -> Node {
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
        mesh: mesh_of(s, mesh_files),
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

/// Total nodes read from a single model hierarchy, bounding non-cyclic DAG fan-out.
const MAX_NODES: usize = 65_536;

struct Tree<'a> {
    mesh_files: &'a [String],
    nodes: Vec<Node>,
    /// The blueprint's own exports, from every depth.
    exports: Vec<Export>,
    bounding_box: [[f32; 4]; 2],
    ancestors: Vec<usize>,
}

impl<'a> Tree<'a> {
    fn new(mesh_files: &'a [String]) -> Self {
        Self {
            mesh_files,
            nodes: Vec::new(),
            exports: Vec::new(),
            bounding_box: [[0.0; 4]; 2],
            ancestors: Vec::new(),
        }
    }

    /// Appends nodes in file order and stops at the depth limit, ancestor cycles, or the total node cap. The last box
    /// read by a blueprint wins.
    fn walk(&mut self, s: &gff4::Struct<'_>, parent: Option<usize>, depth: usize, read_bounds: bool) {
        let at = s.offset();
        if depth > NODES_DEEP || self.nodes.len() >= MAX_NODES || self.ancestors.contains(&at) {
            return;
        }
        self.ancestors.push(at);
        let index = self.nodes.len();
        let node = node_of(s, parent, self.mesh_files);
        let reads_box = read_bounds && READS_BOX.contains(&node.kind);
        self.nodes.push(node);
        if let Some(parent) = parent {
            self.nodes[parent].children.push(index);
        }
        let children = s.list(CHILDREN);
        for child in children.iter().flat_map(gff4::List::structs) {
            transform_of(&child, &mut self.nodes[index], &mut self.exports);
            let is_box = child.label() == "bbox";
            if is_box && reads_box {
                self.bounding_box = [corner(&child, BOUNDING_BOX_MIN), corner(&child, BOUNDING_BOX_MAX)];
            }

            // A bbox with node fields is still in the hierarchy. The box reader treats it as a leaf.
            if is_node(&child) && self.nodes.len() < MAX_NODES {
                self.walk(&child, Some(index), depth + 1, read_bounds && !is_box);
            }
        }
        self.ancestors.pop();
    }
}

/// Reads a model's hierarchy. Refuses bytes that are no GFF4, or whose top struct names no mesh file (6005 or 6306).
pub fn read(bytes: &[u8]) -> Result<Hierarchy, ReadError> {
    let file = gff4::File::parse(bytes)?;
    let root = file
        .root()
        .filter(|r| r.has(MODEL_MESH_FILE) || r.has(MODEL_MESH_LIST))
        .ok_or(ReadError {
            at: 0,
            what: "a model hierarchy: a top struct with a mesh file",
        })?;
    let mesh_file = root.string(MODEL_MESH_FILE).unwrap_or_default();
    let mut mesh_files = Vec::new();
    if !mesh_file.is_empty() {
        mesh_files.push(mesh_file.clone());
    }
    mesh_files.extend(root.strings(MODEL_MESH_LIST));

    let mut tree = Tree::new(&mesh_files);
    tree.ancestors.push(root.offset());
    let children = root.list(CHILDREN);
    for top in children.iter().flat_map(gff4::List::structs) {
        if top.label() == "xprt" {
            export_of(&top, None, &mut tree.exports);
        } else if is_node(&top) {
            tree.walk(&top, None, 0, true);
        }
    }
    let Tree {
        nodes,
        exports,
        bounding_box,
        ..
    } = tree;
    Ok(Hierarchy {
        name: root.string(MMH_NAME).unwrap_or_default(),
        mesh_file,
        mesh_files,
        total_bones: word(&root, TOTAL_BONES),
        nodes,
        exports,
        bounding_box,
        has_remote_material: root.has(REMOTE_TINT),
    })
}

#[cfg(test)]
mod reader_tests {
    use super::*;
    use crate::gff4::test_file::{GENERIC_REFS, Gff4, STRING, U32};
    use crate::gff4::{GENERIC, LIST};
    use crate::gff4_writer::{FieldSpec, Writer};

    #[test]
    fn multi_mesh_model_resolves_mesh_name_list_and_node_mesh_names() {
        let mut w = Writer::new("MMH", "V0.1");
        let leaf_t = w.add_template("node", &[FieldSpec::scalar(MMH_NAME, Type::String)]);
        let mesh_t = w.add_template(
            "mshh",
            &[
                FieldSpec::scalar(MMH_NAME, Type::String),
                FieldSpec::scalar(MESH_GROUP_NAME, Type::String),
                FieldSpec::scalar(NODE_MESH_NAME, Type::String),
                FieldSpec::of_struct(CHILDREN, leaf_t, LIST),
            ],
        );
        let root = w.root(
            "mdlh",
            &[
                FieldSpec::scalar(MMH_NAME, Type::String),
                FieldSpec::scalar(MODEL_MESH_FILE, Type::String),
                FieldSpec::typed(MODEL_MESH_LIST, Type::String, LIST),
                FieldSpec::of_struct(CHILDREN, mesh_t, LIST),
            ],
        );
        w.string(root, MMH_NAME, "fxg_aoe_p");
        w.string(root, MODEL_MESH_FILE, "");
        w.strings(root, MODEL_MESH_LIST, &["first.msh", "Second.msh"]);

        let meshes = w.structs(root, CHILDREN, 2);
        w.string(meshes[0], MMH_NAME, "ring");
        w.string(meshes[0], MESH_GROUP_NAME, "ring_chunk");
        w.string(meshes[0], NODE_MESH_NAME, "SECOND.MSH");

        w.string(meshes[1], MMH_NAME, "fallback");
        w.string(meshes[1], MESH_GROUP_NAME, "fb_chunk");
        w.string(meshes[1], NODE_MESH_NAME, "");

        let h = read(&w.save()).expect("multi-mesh model");
        assert!(h.mesh_file.is_empty());
        assert_eq!(h.mesh_files, vec!["first.msh", "Second.msh"]);
        let ring = h.nodes[0].mesh.as_ref().expect("ring mesh");
        assert_eq!(ring.mesh_file, "SECOND.MSH");
        assert_eq!(ring.mesh_index, 1);
        assert_eq!(h.mesh_file_for(ring), "Second.msh");
        let fb = h.nodes[1].mesh.as_ref().expect("fallback mesh");
        assert_eq!(fb.mesh_index, 0);
        assert_eq!(h.mesh_file_for(fb), "first.msh");
    }

    /// `ReadExport` (0x0058F690): the remote material's exports reach the blueprint's list from the top struct and
    /// from under a node, a gob's exports are passed over at any depth, a top-level export of another type has no node
    /// to go to, and every other export stays with its node (a `spla` child's with the emitter).
    #[test]
    fn exports_are_filed_by_variable_type() {
        let mut g = Gff4::new(*b"MMH ", *b"V0.1");
        let root_t = g.template(
            *b"mdlh",
            &[
                (MMH_NAME, STRING, 0),
                (MODEL_MESH_LIST, STRING, LIST),
                (CHILDREN, GENERIC, GENERIC_REFS),
            ],
        );
        let nemt_t = g.template(*b"nemt", &[(MMH_NAME, STRING, 0), (CHILDREN, GENERIC, GENERIC_REFS)]);
        let spla_t = g.template(*b"spla", &[(CHILDREN, GENERIC, GENERIC_REFS)]);
        let xprt_t = g.template(
            *b"xprt",
            &[
                (EXPORT_NAME, STRING, 0),
                (EXPORT_CONTROLLER_TYPE, U32, 0),
                (EXPORT_VARIABLE_TYPE, U32, 0),
                (EXPORT_CONTROLLER_INDEX, U32, 0),
            ],
        );

        let root = g.add(root_t);
        g.string(root, MMH_NAME, "fxa_bl_pool_s_p");
        let root_xprt = g.add(xprt_t);
        g.string(root_xprt, EXPORT_NAME, "root_alpha");
        g.u32(root_xprt, EXPORT_VARIABLE_TYPE, 35);

        let splat_xprt = g.add(xprt_t);
        g.string(splat_xprt, EXPORT_NAME, "s_po_deca_f_splatcolourmultiplier");
        g.u32(splat_xprt, EXPORT_CONTROLLER_TYPE, 2);
        g.u32(splat_xprt, EXPORT_VARIABLE_TYPE, 37);
        g.u32(splat_xprt, EXPORT_CONTROLLER_INDEX, 1);

        let spla = g.add(spla_t);
        g.generic_structs(spla, CHILDREN, &[splat_xprt]);

        let mut typed = |name: &str, variable_type: u32| {
            let xprt = g.add(xprt_t);
            g.string(xprt, EXPORT_NAME, name);
            g.u32(xprt, EXPORT_VARIABLE_TYPE, variable_type);
            xprt
        };
        let root_birth_rate = typed("root_birthrate", 8);
        let root_gob = typed("root_gob", 4);
        let node_tint = typed("node_tint", 33);
        let node_falloff = typed("node_falloff", 34);
        let node_gob_rotation = typed("node_gob_rotation", 4);
        let node_gob_translation = typed("node_gob_translation", 5);
        let node_life = typed("node_life", 6);

        let emit = g.add(nemt_t);
        g.string(emit, MMH_NAME, "s_po_deca_f");
        g.generic_structs(
            emit,
            CHILDREN,
            &[
                node_tint,
                node_gob_rotation,
                spla,
                node_gob_translation,
                node_life,
                node_falloff,
            ],
        );

        g.generic_structs(root, CHILDREN, &[root_xprt, root_birth_rate, root_gob, emit]);

        let h = read(&g.bytes()).expect("model with root and spla exports");
        let filed = |exports: &[Export]| -> Vec<(String, u32)> {
            exports.iter().map(|e| (e.name.clone(), e.variable_type)).collect()
        };
        assert_eq!(
            filed(&h.exports),
            [
                ("root_alpha".to_owned(), 35),
                ("node_tint".to_owned(), 33),
                ("node_falloff".to_owned(), 34)
            ]
        );
        assert_eq!(h.nodes.len(), 1);
        assert_eq!(
            filed(&h.nodes[0].exports),
            [
                ("s_po_deca_f_splatcolourmultiplier".to_owned(), 37),
                ("node_life".to_owned(), 6)
            ]
        );
        assert_eq!(h.nodes[0].exports[0].controller_type, 2);
        assert_eq!(h.nodes[0].exports[0].controller_index, 1);
        assert!(h.nodes[0].is_named("S_PO_DECA_F"));
        assert!(h.nodes[0].exports[1].is_named("Node_Life"));
    }

    #[test]
    fn self_referencing_node_terminates_without_exponential_walk() {
        let mut g = Gff4::new(*b"MMH ", *b"V0.1");
        let root_t = g.template(
            *b"mdlh",
            &[
                (MMH_NAME, STRING, 0),
                (MODEL_MESH_FILE, STRING, 0),
                (CHILDREN, GENERIC, GENERIC_REFS),
            ],
        );
        let node_t = g.template(*b"node", &[(MMH_NAME, STRING, 0), (CHILDREN, GENERIC, GENERIC_REFS)]);

        let root = g.add(root_t);
        g.string(root, MMH_NAME, "cyclic");
        g.string(root, MODEL_MESH_FILE, "cyclic.msh");

        let looper = g.add(node_t);
        g.string(looper, MMH_NAME, "looper");
        g.generic_structs(looper, CHILDREN, &[looper, looper]);

        let sibling = g.add(node_t);
        g.string(sibling, MMH_NAME, "sibling");
        g.generic_structs(sibling, CHILDREN, &[]);

        g.generic_structs(root, CHILDREN, &[root, looper, sibling]);

        let h = read(&g.bytes()).expect("cyclic model terminates cleanly");
        assert_eq!(h.nodes.len(), 2);
        assert_eq!(h.nodes[0].name, "looper");
        assert!(h.nodes[0].children.is_empty());
        assert_eq!(h.nodes[1].name, "sibling");
    }

    #[test]
    fn shared_non_cyclic_leaf_is_visited_under_both_siblings() {
        let mut g = Gff4::new(*b"MMH ", *b"V0.1");
        let root_t = g.template(
            *b"mdlh",
            &[(MODEL_MESH_FILE, STRING, 0), (CHILDREN, GENERIC, GENERIC_REFS)],
        );
        let node_t = g.template(*b"node", &[(MMH_NAME, STRING, 0), (CHILDREN, GENERIC, GENERIC_REFS)]);

        let root = g.add(root_t);
        g.string(root, MODEL_MESH_FILE, "shared.msh");
        let leaf = g.add(node_t);
        g.string(leaf, MMH_NAME, "leaf");
        g.generic_structs(leaf, CHILDREN, &[]);

        let left = g.add(node_t);
        g.string(left, MMH_NAME, "left");
        g.generic_structs(left, CHILDREN, &[leaf]);

        let right = g.add(node_t);
        g.string(right, MMH_NAME, "right");
        g.generic_structs(right, CHILDREN, &[leaf]);

        g.generic_structs(root, CHILDREN, &[left, right]);

        let h = read(&g.bytes()).expect("shared leaf model");
        let names: Vec<&str> = h.nodes.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["left", "leaf", "right", "leaf"]);
    }

    #[test]
    fn diamond_dag_stops_at_node_cap() {
        let mut g = Gff4::new(*b"MMH ", *b"V0.1");
        let root_t = g.template(
            *b"mdlh",
            &[(MODEL_MESH_FILE, STRING, 0), (CHILDREN, GENERIC, GENERIC_REFS)],
        );
        let node_t = g.template(*b"node", &[(MMH_NAME, STRING, 0), (CHILDREN, GENERIC, GENERIC_REFS)]);

        let root = g.add(root_t);
        g.string(root, MODEL_MESH_FILE, "dag.msh");
        let layers: Vec<_> = (0..24)
            .map(|_| {
                let n = g.add(node_t);
                g.string(n, MMH_NAME, "n");
                n
            })
            .collect();
        for pair in layers.windows(2) {
            g.generic_structs(pair[0], CHILDREN, &[pair[1], pair[1]]);
        }
        g.generic_structs(layers[layers.len() - 1], CHILDREN, &[]);
        g.generic_structs(root, CHILDREN, &[layers[0]]);

        let h = read(&g.bytes()).expect("diamond DAG model terminates at cap");
        assert_eq!(h.nodes.len(), MAX_NODES);
    }
}
