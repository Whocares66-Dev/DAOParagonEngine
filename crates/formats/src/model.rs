//! A model's hierarchy (`.mmh`): its tree of nodes, each with its own transform, and the bones, meshes, weapon trails
//! and cloths its nodes carry.
//!
//! Sources: the game's files (DAOLib's reading of them, 2026-10-14 and on: the ogre's body decoded by hand, the
//! banners' cloth in `prp_bannerred_04_0.mmh`, the doors' exports in `plc_smferdrb_01_0.mmh`); DAOLib's reading
//! (`src/dao/core/Model.cpp`, `Model.h`, `ModelNodes.h` at daa5266), which this follows and which is its oracle; and
//! the exe's reader (`ModelHierarchyReader`, DAODecomp `src/Rendering/ModelHierarchyReader.cpp`), cited where DAOLib
//! cites it.
//!
//! # The file
//!
//! A GFF4 ([`crate::gff4`]) whose top struct holds the model's name (MMHName, 6000), its mesh file (6005, the `.msh`
//! its chunks are in), its count of bones (6256) and its children (6999), a list of structs of any template. A node
//! is a child struct that has both a name (6000) and children (6999); its struct's label is its kind (`"node"`, a
//! mesh's `"mshh"`, a weapon trail's `"wtrl"`, a cloth's `"nclt"`, an effect's hook `"crst"` ...). A node's other
//! children are its own transform and exports, by their labels:
//!
//! | Label | Field | What |
//! |---|---|---|
//! | `trsl` | 6047 | its translation from its parent, three floats |
//! | `rota` | 6048 | its rotation, x, y, z, w |
//! | `scal` | 6278 | its scale, a float |
//! | `xprt` | name 6052, controller type 6053, variable type 6238, controller index 6274 | a controller it exports: a clip's channel names it, not the node (`"doorlow_rotation"`) |
//!
//! There is no bind pose in the file: the nodes' own transforms are it. A node's fields:
//!
//! | Label | Name | What |
//! |---|---|---|
//! | 6254 | MMHBoneIndex | its index among the model's bones; none below 0 |
//! | 6006 | MMHMeshGroupName | a mesh node's chunk in the `.msh` |
//! | 6001 | MMHMaterialObject | a mesh's, trail's or cloth's `.mao`, without its extension |
//! | 6004 | MMHID | a mesh's id, which a room's lightmaps know it by |
//! | 6255 | MMHBonesUsed | a mesh's bones: blend index i is the model's bone `bones_used[i]` |
//! | 6193 | MMHMeshCutAway | a mesh the area's cutoff fades and hides |
//! | 6340 | MMHUseVariationTint | an effect's tint reaches the mesh's (or trail's) material |
//! | 6346 | MMHMeshDefaultHidden | the mesh is made hidden; no shipped model sets it |
//! | 6176 | MMHMeshCastRuntimeShadow | the mesh casts into the shadow maps (`ReadMeshBlueprint` 0x00594F5A) |
//! | 6330 | MMHNodeSoundMaterial | the node's sound material |
//! | 6235 | MMHNodeCrustHookID | a `crst` node's hook on a creature |
//! | 6292, 6293 | MMHWeapontrailSegmentLength, Duration | a `wtrl` node's streak: its edge's length in metres, its life in seconds |
//! | 6195 to 6209 | MMHCloth... | an `nclt` node's PhysX 2.x `NxClothDesc`: see [`Cloth`] |
//! | 6211 to 6224 | MMHClothFlag... | the cloth's flags, one field each: see [`Cloth::flags`] |
//! | 6233 | MMHClothMeshGroupStruct | the cloth's mesh at rest where no child holds it |
//!
//! A cloth's attachments are the children of its `catl` child, each a type (6225), a two-way flag (6227), a
//! tearable flag (6228), a shape's name (6229), a vertex (6230, the file's null for none) and a local place (6231);
//! its mesh at rest is an `msgr` child read as a `.msh` chunk is ([`crate::mesh`]), with its own vertex (8022) and
//! index (8023) lists. A mesh group whose vertex count is 0 or the file's null is none.
//!
//! # Reading
//!
//! A number is read whatever the width and sign the file gave it ([`crate::mesh`]'s `number`, as DAOLib reads it);
//! a cloth's real number may be kept as a whole one. The nodes are walked in the file's order, each before its
//! children, at most [`NODES_DEEP`] deep: a struct may name itself through a reference, and a tree deeper than that is
//! not a model's.

use crate::bytes::ReadError;
use crate::gff4::{self, Type};
use crate::mesh::{self, Chunk, number, word};

const MATERIAL_OBJECT: u32 = 6001;
const NODE_ID: u32 = 6004;
const MODEL_MESH_FILE: u32 = 6005;
const MESH_GROUP_NAME: u32 = 6006;
const TRANSLATION: u32 = 6047;
const ROTATION: u32 = 6048;
const EXPORT_NAME: u32 = 6052;
const EXPORT_CONTROLLER_TYPE: u32 = 6053;
const MESH_CAST_RUNTIME_SHADOW: u32 = 6176;
const MESH_CUT_AWAY: u32 = 6193;
const CRUST_HOOK_ID: u32 = 6235;
const EXPORT_VARIABLE_TYPE: u32 = 6238;
const BONE_INDEX: u32 = 6254;
const BONES_USED: u32 = 6255;
const TOTAL_BONES: u32 = 6256;
const EXPORT_CONTROLLER_INDEX: u32 = 6274;
const SCALE: u32 = 6278;
const TRAIL_SEGMENT_LENGTH: u32 = 6292;
const TRAIL_DURATION: u32 = 6293;
const SOUND_MATERIAL: u32 = 6330;
/// MMHBoundingBoxMin and MMHBoundingBoxMax (0x17A6, 0x17A7): a `bbox` child's corners, four floats each.
const BOUNDING_BOX_MIN: u32 = 6054;
const BOUNDING_BOX_MAX: u32 = 6055;
const USE_VARIATION_TINT: u32 = 6340;
const MESH_DEFAULT_HIDDEN: u32 = 6346;
const MMH_NAME: u32 = 6000;
const CHILDREN: u32 = 6999;
/// MMHClothThickness, the first of the cloth's eleven reals; the others follow it in [`Cloth`]'s order.
const CLOTH_THICKNESS: u32 = 6195;
const CLOTH_SOLVER_ITERATIONS: u32 = 6206;
const CLOTH_EXTERNAL_ACCELERATION: u32 = 6207;
const CLOTH_WAKE_UP_COUNTER: u32 = 6208;
const CLOTH_SLEEP_LINEAR_VELOCITY: u32 = 6209;
/// MMHClothFlagPressure, the first of the cloth's fourteen flags.
const CLOTH_FLAG_FIRST: u32 = 6211;
/// The cloth's flag fields, 6211 (pressure) to 6224 (COM damping).
const CLOTH_FLAGS: u32 = 14;
const CLOTH_ATTACHMENT_TYPE: u32 = 6225;
const CLOTH_ATTACHMENT_TWO_WAY: u32 = 6227;
const CLOTH_ATTACHMENT_TEARABLE: u32 = 6228;
const CLOTH_ATTACHMENT_SHAPE: u32 = 6229;
const CLOTH_ATTACHMENT_VERTEX: u32 = 6230;
const CLOTH_ATTACHMENT_LOCAL_POS: u32 = 6231;
const CLOTH_MESH_GROUP: u32 = 6233;

/// How deep the walk of a model's tree goes: a tree deeper than this is not one (DAOLib's bound).
pub const NODES_DEEP: usize = 64;

/// A mesh node's mesh: its chunk, its material, its id and its bones.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MeshRef {
    /// MMHMeshGroupName: the chunk's name in the model's `.msh`.
    pub chunk: String,
    /// MMHMaterialObject: the `.mao`, without its extension.
    pub material: String,
    /// MMHID: what a room's lightmap list knows the mesh by.
    pub part: String,
    /// MMHBonesUsed: a blend index's bone among the model's.
    pub bones_used: Vec<i32>,
    /// MMHMeshCutAway: a mesh the area's cutoff fades and hides (a roof, an upper floor).
    pub cut_away: bool,
    /// MMHUseVariationTint: a visual effect's tint reaches this mesh's material.
    pub use_variation_tint: bool,
    /// MMHMeshDefaultHidden: the node is made hidden. No shipped model sets it.
    pub default_hidden: bool,
    /// MMHMeshCastRuntimeShadow: the mesh is drawn into the shadow maps; not where absent (`ReadMeshBlueprint`
    /// 0x00594F5A, 0 when absent).
    pub casts_runtime_shadow: bool,
}

/// A controller a node exports: the name a clip's channel goes by, and what it drives.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Export {
    /// `"doorlow_rotation"`, as `ip_door.closetoopen.ani`'s channel names it.
    pub name: String,
    /// 8 a rotation, 6 a translation, as the files have them.
    pub controller_type: u32,
    pub variable_type: u32,
    pub controller_index: u32,
}

/// A weapon trail's node (`wtrl`): its material and how long a streak it draws.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WeaponTrail {
    /// MMHMaterialObject: `"weapontrail_streaks"`.
    pub material: String,
    /// MMHWeapontrailSegmentLength, in metres; 0 where absent or not a float.
    pub segment_length: f32,
    /// MMHWeapontrailDuration, in seconds; 0 where absent or not a float.
    pub duration: f32,
    pub use_variation_tint: bool,
}

/// A cloth's attachment: what holds the cloth, as PhysX 2.x's attachments.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClothAttachment {
    /// MMHClothAttachmentType: 1 in the banners.
    pub kind: u32,
    /// MMHClothAttachmentFlagTwoWayAttachment.
    pub two_way: bool,
    /// MMHClothAttachmentFlagTearableAttachment.
    pub tearable: bool,
    /// MMHClothAttachmentShapeName: the object's shape a type-2 or type-3 attachment names; empty for none.
    pub shape: String,
    /// MMHClothAttachmentVertexID; the file's null ([`gff4::NULL`]) for none.
    pub vertex: u32,
    /// MMHClothAttachmentLocalPos, where the file has one with three finite floats.
    pub local_position: Option<[f32; 3]>,
}

/// A cloth node's cloth (`nclt`): a banner's or a flag's, simulated by PhysX 2.x in the game. Its parameters are
/// `NxClothDesc`'s, each an MMHCloth field of the node (a real 0 where absent); its mesh at rest is a chunk of its own.
/// The cooked stream the game simulates from is skipped here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cloth {
    /// MMHMaterialObject: `"Banners"`.
    pub material: String,
    /// MMHID.
    pub part: String,
    /// 6195 to 6205, in this order.
    pub thickness: f32,
    pub density: f32,
    pub bending_stiffness: f32,
    pub stretching_stiffness: f32,
    pub damping_coefficient: f32,
    pub friction: f32,
    pub pressure: f32,
    pub tear_factor: f32,
    pub collision_response_coefficient: f32,
    pub attachment_response_coefficient: f32,
    pub attachment_tear_factor: f32,
    /// 6206: the file's, even 0 (the exe's reader assigns it over its constructor's 5).
    pub solver_iterations: u32,
    /// 6207, where it has three finite floats; else 0.
    pub external_acceleration: [f32; 3],
    pub wake_up_counter: f32,
    pub sleep_linear_velocity: f32,
    /// The flag fields 6211 to 6224 as bits, bit n set where field 6211 + n is not 0: see [`Cloth::PRESSURE`] and the
    /// others.
    pub flags: u32,
    pub attachments: Vec<ClothAttachment>,
    /// The cloth at rest, in the node's own frame, its vertices and indices its own; none where the node has none
    /// whole.
    pub rest: Option<Chunk>,
}

impl Cloth {
    pub const PRESSURE: u32 = 1 << 0;
    pub const STATIC: u32 = 1 << 1;
    pub const DISABLE_COLLISION: u32 = 1 << 2;
    pub const SELF_COLLISION: u32 = 1 << 3;
    pub const VISUALIZATION: u32 = 1 << 4;
    pub const GRAVITY: u32 = 1 << 5;
    pub const BENDING: u32 = 1 << 6;
    pub const BENDING_ORTHO: u32 = 1 << 7;
    pub const DAMPING: u32 = 1 << 8;
    pub const COLLISION_TWO_WAY: u32 = 1 << 9;
    pub const TRIANGLE_COLLISION: u32 = 1 << 10;
    pub const TEARABLE: u32 = 1 << 11;
    pub const HARDWARE: u32 = 1 << 12;
    pub const COM_DAMPING: u32 = 1 << 13;
}

/// A node of a model's tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// MMHName.
    pub name: String,
    /// Its struct's label: `"node"`, `"mshh"`, `"nplt"` ...
    pub kind: String,
    /// Its parent's index in [`Hierarchy::nodes`]; none for a top node.
    pub parent: Option<usize>,
    /// Its children's indices, in the file's order.
    pub children: Vec<usize>,
    /// From its `trsl`; 0 where it has none.
    pub translation: [f32; 3],
    /// From its `rota`, x, y, z, w; no turn where it has none.
    pub rotation: [f32; 4],
    /// From its `scal`; none where it has none, or it is no float.
    pub scale: Option<f32>,
    /// Its index among the model's bones, if it is one.
    pub bone: Option<u32>,
    /// A `crst` node's MMHNodeCrustHookID: the place on a creature it is the effect's hook for.
    pub crust_hook: Option<u8>,
    /// MMHNodeSoundMaterial, where the node has it.
    pub sound_material: Option<u8>,
    /// A node with a chunk's name.
    pub mesh: Option<MeshRef>,
    /// A `wtrl` node's weapon trail.
    pub trail: Option<WeaponTrail>,
    /// An `nclt` node's cloth.
    pub cloth: Option<Cloth>,
    /// Its `xprt` children, in the file's order.
    pub exports: Vec<Export>,
}

impl Default for Node {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: String::new(),
            parent: None,
            children: Vec::new(),
            translation: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: None,
            bone: None,
            crust_hook: None,
            sound_material: None,
            mesh: None,
            trail: None,
            cloth: None,
            exports: Vec::new(),
        }
    }
}

/// A model's hierarchy.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hierarchy {
    /// MMHName.
    pub name: String,
    /// The `.msh` its chunks are in, as the file names it.
    pub mesh_file: String,
    /// The model's count of bones (6256).
    pub total_bones: u32,
    /// In the file's order, each before its children.
    pub nodes: Vec<Node>,
    /// The model's box, min and max (x, y, z, w, as the file keeps them): the blueprint's (+0xE0 and +0xF0), which each
    /// `bbox` child read sets anew (`ReadNodeBoundingBox` 0x0058D2F0), so the last in the readers' walk; zeros where
    /// the file has none (the blueprint's constructor, 0x00568A30).
    pub bounding_box: [[f32; 4]; 2],
}

impl Hierarchy {
    /// A bone's node: the last node in the file's order that carries it; none for a bone no node carries or one past
    /// [`Hierarchy::total_bones`].
    pub fn bone_node(&self, bone: u32) -> Option<usize> {
        if bone >= self.total_bones {
            return None;
        }
        self.nodes.iter().rposition(|n| n.bone == Some(bone))
    }

    /// Each of the model's bones' node, in the bones' order: [`Hierarchy::bone_node`] of 0 to
    /// [`Hierarchy::total_bones`]. Lazy, as the count is the file's.
    pub fn bones(&self) -> impl Iterator<Item = Option<usize>> + '_ {
        (0..self.total_bones).map(|b| self.bone_node(b))
    }

    /// The model's sound material: its first top node's, 0 where that node has none or there is no node. The loaders
    /// keep the field in the node's blueprint (0x00595747), and an object takes it from the top of its first node's
    /// parents (0x00543E70 to 0x00543EA3); that the object's first node is the file's first top node is DAOLib's
    /// inference.
    pub fn sound_material(&self) -> u8 {
        self.nodes
            .iter()
            .find(|n| n.parent.is_none())
            .and_then(|n| n.sound_material)
            .unwrap_or(0)
    }
}

/// A real field the file may keep as a whole number; 0 where absent.
fn real(s: &gff4::Struct<'_>, label: u32) -> f32 {
    s.f32(label).unwrap_or_else(|| number(s, label).unwrap_or(0) as f32)
}

/// A whole-number field read as a flag: set where not 0.
fn flag(s: &gff4::Struct<'_>, label: u32) -> bool {
    number(s, label).unwrap_or(0) != 0
}

/// A field's first three floats where it has three and all are finite.
fn triple(s: &gff4::Struct<'_>, label: u32) -> Option<[f32; 3]> {
    let f = s.floats(label).filter(|f| f.len() >= 3)?;
    let three = [f[0], f[1], f[2]];
    three.iter().all(|v| v.is_finite()).then_some(three)
}

/// A cloth's mesh group: a chunk with its own vertex and index bytes. One that is no `msgr`, or whose vertex count is
/// 0 or the file's null (an unused MMHClothMeshGroupStruct), is none.
fn rest_of(group: &gff4::Struct<'_>) -> Option<Chunk> {
    let vertices = word(group, mesh::CHUNK_VERTEX_COUNT);
    if group.label() != "msgr" || vertices == gff4::NULL || vertices == 0 {
        return None;
    }
    let bytes_of = |label| group.list_bytes(label, Type::U8).unwrap_or_default();
    mesh::chunk_of(group, bytes_of(mesh::MESH_VERTICES), bytes_of(mesh::MESH_INDICES))
}

/// An `nclt` node's cloth. Its mesh at rest is the first child (not its `catl`) that is a whole mesh group, else its
/// MMHClothMeshGroupStruct field's (DAOLib #261: in `prp_bannerred_04_0.mmh` that field is all nulls and an `msgr`
/// child holds the mesh).
fn cloth_of(s: &gff4::Struct<'_>) -> Cloth {
    let reals: [f32; 11] = std::array::from_fn(|i| real(s, CLOTH_THICKNESS + i as u32));
    let [
        thickness,
        density,
        bending_stiffness,
        stretching_stiffness,
        damping_coefficient,
        friction,
        pressure,
        tear_factor,
        collision_response_coefficient,
        attachment_response_coefficient,
        attachment_tear_factor,
    ] = reals;
    let mut cloth = Cloth {
        material: s.string(MATERIAL_OBJECT).unwrap_or_default(),
        part: s.string(NODE_ID).unwrap_or_default(),
        thickness,
        density,
        bending_stiffness,
        stretching_stiffness,
        damping_coefficient,
        friction,
        pressure,
        tear_factor,
        collision_response_coefficient,
        attachment_response_coefficient,
        attachment_tear_factor,
        solver_iterations: word(s, CLOTH_SOLVER_ITERATIONS),
        external_acceleration: triple(s, CLOTH_EXTERNAL_ACCELERATION).unwrap_or_default(),
        wake_up_counter: real(s, CLOTH_WAKE_UP_COUNTER),
        sleep_linear_velocity: real(s, CLOTH_SLEEP_LINEAR_VELOCITY),
        flags: (0..CLOTH_FLAGS)
            .filter(|&bit| flag(s, CLOTH_FLAG_FIRST + bit))
            .fold(0, |bits, bit| bits | (1 << bit)),
        ..Cloth::default()
    };
    for child in s.structs(CHILDREN) {
        if child.label() == "catl" {
            cloth
                .attachments
                .extend(child.structs(CHILDREN).iter().map(|held| ClothAttachment {
                    kind: word(held, CLOTH_ATTACHMENT_TYPE),
                    two_way: flag(held, CLOTH_ATTACHMENT_TWO_WAY),
                    tearable: flag(held, CLOTH_ATTACHMENT_TEARABLE),
                    shape: held.string(CLOTH_ATTACHMENT_SHAPE).unwrap_or_default(),
                    vertex: word(held, CLOTH_ATTACHMENT_VERTEX),
                    local_position: triple(held, CLOTH_ATTACHMENT_LOCAL_POS),
                }));
        } else if cloth.rest.is_none() {
            cloth.rest = rest_of(&child);
        }
    }
    if cloth.rest.is_none() {
        cloth.rest = s.child(CLOTH_MESH_GROUP).and_then(|group| rest_of(&group));
    }
    cloth
}

/// A node's own transform and exports: its children of those kinds, a later one of a kind over an earlier.
fn transform_of(s: &gff4::Struct<'_>, node: &mut Node) {
    for child in s.structs(CHILDREN) {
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
}

/// Whether a child struct is a node: it has both a name and children.
fn is_node(s: &gff4::Struct<'_>) -> bool {
    s.has(CHILDREN) && s.has(MMH_NAME)
}

/// A mesh node's mesh, where it names a chunk.
fn mesh_of(s: &gff4::Struct<'_>) -> Option<MeshRef> {
    let chunk = s.string(MESH_GROUP_NAME).filter(|c| !c.is_empty())?;
    Some(MeshRef {
        chunk,
        material: s.string(MATERIAL_OBJECT).unwrap_or_default(),
        part: s.string(NODE_ID).unwrap_or_default(),
        bones_used: s.numbers(BONES_USED).into_iter().map(|b| b as i32).collect(),
        cut_away: flag(s, MESH_CUT_AWAY),
        use_variation_tint: flag(s, USE_VARIATION_TINT),
        default_hidden: flag(s, MESH_DEFAULT_HIDDEN),
        casts_runtime_shadow: flag(s, MESH_CAST_RUNTIME_SHADOW),
    })
}

/// A node and the nodes under it, appended in the file's order; nothing deeper than [`NODES_DEEP`].
fn walk(s: &gff4::Struct<'_>, parent: Option<usize>, deep: usize, nodes: &mut Vec<Node>) {
    if deep > NODES_DEEP {
        return;
    }
    let index = nodes.len();
    let kind = s.label().to_owned();
    let mut node = Node {
        name: s.string(MMH_NAME).unwrap_or_default(),
        parent,
        sound_material: number(s, SOUND_MATERIAL).map(|m| m as u8),
        crust_hook: number(s, CRUST_HOOK_ID).filter(|_| kind == "crst").map(|h| h as u8),
        trail: (kind == "wtrl").then(|| WeaponTrail {
            material: s.string(MATERIAL_OBJECT).unwrap_or_default(),
            segment_length: s.f32(TRAIL_SEGMENT_LENGTH).unwrap_or(0.0),
            duration: s.f32(TRAIL_DURATION).unwrap_or(0.0),
            use_variation_tint: flag(s, USE_VARIATION_TINT),
        }),
        cloth: (kind == "nclt").then(|| cloth_of(s)),
        bone: number(s, BONE_INDEX)
            .and_then(|b| i32::try_from(b).ok())
            .and_then(|b| u32::try_from(b).ok()),
        mesh: mesh_of(s),
        kind,
        ..Node::default()
    };
    transform_of(s, &mut node);
    nodes.push(node);
    if let Some(p) = parent.and_then(|p| nodes.get_mut(p)) {
        p.children.push(index);
    }
    for child in s.structs(CHILDREN) {
        if is_node(&child) {
            walk(&child, Some(index), deep + 1, nodes);
        }
    }
}

/// The node kinds whose readers read a `bbox` child (`ReadBoneBlueprint` 0x00595610, `ReadMeshBlueprint` 0x00594D40,
/// `ReadEmitterTargetBlueprint` 0x00595A90, `ReadCrustBlueprint` 0x00591460, each calling `ReadNodeBoundingBox`); any
/// other kind's reader passes one over.
const READS_BOX: [&str; 4] = ["node", "mshh", "emtg", "crst"];

/// A corner a `bbox` gives: its field's four floats, (0, 0, 0, 1) where it has none (`ReadFloatVector4`'s default,
/// 0x0058D2F0).
fn corner(s: &gff4::Struct<'_>, label: u32) -> [f32; 4] {
    s.vector4(label).unwrap_or([0.0, 0.0, 0.0, 1.0])
}

/// The model's box as its readers leave the blueprint's: a node's children are read in the file's order, a child node
/// read whole where it is met (each reader's loop over MMHChildren), and each `bbox` child of a node of a kind in
/// [`READS_BOX`] sets the box anew, so the last such `bbox` met is the model's. The walk goes through the nodes
/// [`read`]'s does, no deeper than [`NODES_DEEP`].
fn bounding_box(s: &gff4::Struct<'_>, deep: usize, held: &mut [[f32; 4]; 2]) {
    if deep > NODES_DEEP {
        return;
    }
    let reads_box = READS_BOX.contains(&s.label());
    for child in s.structs(CHILDREN) {
        if child.label() == "bbox" {
            if reads_box {
                *held = [corner(&child, BOUNDING_BOX_MIN), corner(&child, BOUNDING_BOX_MAX)];
            }
        } else if is_node(&child) {
            bounding_box(&child, deep + 1, held);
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
    let mut nodes = Vec::new();
    let mut box_held = [[0.0; 4]; 2];
    for top in root.structs(CHILDREN) {
        if is_node(&top) {
            walk(&top, None, 0, &mut nodes);
            bounding_box(&top, 0, &mut box_held);
        }
    }
    Ok(Hierarchy {
        name: root.string(MMH_NAME).unwrap_or_default(),
        mesh_file: root.string(MODEL_MESH_FILE).unwrap_or_default(),
        total_bones: word(&root, TOTAL_BONES),
        nodes,
        bounding_box: box_held,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff4::GENERIC;
    use crate::mesh::tests::{
        At, F32, GENERIC_REFS, Gff, QUATERNION, S32, STRING, U8, U32, VECTOR3, VECTOR4, chunk, chunk_templates,
        declarator,
    };

    /// The templates of a model file the tests make.
    struct Templates {
        root: u16,
        node: u16,
        mesh: u16,
        trsl: u16,
        rota: u16,
        scal: u16,
        xprt: u16,
    }

    fn templates(g: &mut Gff) -> Templates {
        let root = g.template(
            *b"mmh ",
            &[
                (MMH_NAME, STRING, 0),
                (MODEL_MESH_FILE, STRING, 0),
                (TOTAL_BONES, U32, 0),
                (CHILDREN, GENERIC, GENERIC_REFS),
            ],
        );
        let node = g.template(
            *b"node",
            &[
                (MMH_NAME, STRING, 0),
                (BONE_INDEX, S32, 0),
                (SOUND_MATERIAL, U8, 0),
                (CHILDREN, GENERIC, GENERIC_REFS),
            ],
        );
        let mesh = g.template(
            *b"mshh",
            &[
                (MMH_NAME, STRING, 0),
                (MESH_GROUP_NAME, STRING, 0),
                (MATERIAL_OBJECT, STRING, 0),
                (NODE_ID, STRING, 0),
                (BONES_USED, U32, gff4::LIST),
                (MESH_CUT_AWAY, U8, 0),
                (CHILDREN, GENERIC, GENERIC_REFS),
            ],
        );
        let trsl = g.template(*b"trsl", &[(TRANSLATION, VECTOR3, 0)]);
        let rota = g.template(*b"rota", &[(ROTATION, QUATERNION, 0)]);
        let scal = g.template(*b"scal", &[(SCALE, F32, 0)]);
        let xprt = g.template(*b"xprt", &[(EXPORT_NAME, STRING, 0), (EXPORT_CONTROLLER_TYPE, U32, 0)]);
        Templates {
            root,
            node,
            mesh,
            trsl,
            rota,
            scal,
            xprt,
        }
    }

    /// A model of a bone node "root" (bone 1 of 3, sound material 7) turned and moved and scaled, exporting
    /// "root_rotation", with a mesh node "body" under it and a child that is no node.
    fn model() -> Vec<u8> {
        let mut g = Gff::new(*b"MMH ");
        let t = templates(&mut g);
        let root = g.add(t.root);
        g.string(root, MMH_NAME, "a_model");
        g.string(root, MODEL_MESH_FILE, "a_model.msh");
        g.u32(root, TOTAL_BONES, 3);
        let bone = g.add(t.node);
        g.string(bone, MMH_NAME, "root");
        g.u32(bone, BONE_INDEX, 1);
        g.put(bone, SOUND_MATERIAL, &[7]);
        let trsl = g.add(t.trsl);
        g.f32s(trsl, TRANSLATION, &[1.0, 2.0, 3.0, 0.0]);
        let rota = g.add(t.rota);
        g.f32s(rota, ROTATION, &[0.0, 0.0, 1.0, 0.0]);
        let scal = g.add(t.scal);
        g.f32s(scal, SCALE, &[2.0]);
        let xprt = g.add(t.xprt);
        g.string(xprt, EXPORT_NAME, "root_rotation");
        g.u32(xprt, EXPORT_CONTROLLER_TYPE, 8);
        let body = g.add(t.mesh);
        g.string(body, MMH_NAME, "body");
        g.string(body, MESH_GROUP_NAME, "body_chunk");
        g.string(body, MATERIAL_OBJECT, "skin");
        g.string(body, NODE_ID, "part_1");
        g.list(
            body,
            BONES_USED,
            2,
            &[1u32, 0].iter().flat_map(|b| b.to_le_bytes()).collect::<Vec<_>>(),
        );
        g.put(body, MESH_CUT_AWAY, &[1]);
        g.generic_refs(body, CHILDREN, &[]);
        g.generic_refs(bone, CHILDREN, &[trsl, rota, scal, xprt, body]);
        g.generic_refs(root, CHILDREN, &[bone]);
        g.bytes()
    }

    /// The nodes shall be read in the file's order, each before its children, with its parent and children, its
    /// own transform from its `trsl`, `rota` and `scal`, its exports, and a mesh node's chunk, material, id, bones and
    /// flags; a bone's node shall be found by its index, a bone no node carries shall have none.
    #[test]
    fn the_tree_reads_with_transforms_bones_and_meshes() {
        let h = read(&model()).unwrap();
        assert_eq!(
            (h.name.as_str(), h.mesh_file.as_str(), h.total_bones),
            ("a_model", "a_model.msh", 3)
        );
        let [root, body] = h.nodes.as_slice() else {
            panic!("two nodes")
        };
        assert_eq!(
            (root.name.as_str(), root.kind.as_str(), root.parent),
            ("root", "node", None)
        );
        assert_eq!(root.children, vec![1]);
        assert_eq!(
            (root.translation, root.rotation, root.scale),
            ([1.0, 2.0, 3.0], [0.0, 0.0, 1.0, 0.0], Some(2.0))
        );
        assert_eq!((root.bone, root.sound_material), (Some(1), Some(7)));
        assert_eq!(root.exports[0].name, "root_rotation");
        assert_eq!(root.exports[0].controller_type, 8);
        assert_eq!((body.kind.as_str(), body.parent, body.bone), ("mshh", Some(0), None));
        assert_eq!(
            (body.translation, body.rotation, body.scale),
            ([0.0; 3], [0.0, 0.0, 0.0, 1.0], None)
        );
        let mesh = body.mesh.as_ref().unwrap();
        assert_eq!(
            (mesh.chunk.as_str(), mesh.material.as_str(), mesh.part.as_str()),
            ("body_chunk", "skin", "part_1")
        );
        assert_eq!(mesh.bones_used, vec![1, 0]);
        assert!(mesh.cut_away && !mesh.use_variation_tint && !mesh.casts_runtime_shadow);
        assert_eq!(h.bones().collect::<Vec<_>>(), vec![None, Some(0), None]);
        assert_eq!(h.sound_material(), 7);
    }

    /// A model whose top node holds a `bbox` of corners at -1 and 1 and a mesh node holding one at -2 and 2, and,
    /// where `last`, one at -3 and 3 after the mesh node; the model's box as read.
    fn boxed(last: bool) -> [[f32; 4]; 2] {
        let mut g = Gff::new(*b"MMH ");
        let t = templates(&mut g);
        let bbox = g.template(
            *b"bbox",
            &[(BOUNDING_BOX_MIN, VECTOR4, 0), (BOUNDING_BOX_MAX, VECTOR4, 0)],
        );
        let a_box = |g: &mut Gff, low: f32, high: f32| {
            let b = g.add(bbox);
            g.f32s(b, BOUNDING_BOX_MIN, &[low, low, low, 1.0]);
            g.f32s(b, BOUNDING_BOX_MAX, &[high, high, high, 1.0]);
            b
        };
        let root = g.add(t.root);
        g.string(root, MODEL_MESH_FILE, "boxed.msh");
        let top = g.add(t.node);
        g.string(top, MMH_NAME, "GOB");
        let mesh = g.add(t.mesh);
        g.string(mesh, MMH_NAME, "mesh");
        let first = a_box(&mut g, -1.0, 1.0);
        let inner = a_box(&mut g, -2.0, 2.0);
        g.generic_refs(mesh, CHILDREN, &[inner]);
        let mut children = vec![first, mesh];
        if last {
            children.push(a_box(&mut g, -3.0, 3.0));
        }
        g.generic_refs(top, CHILDREN, &children);
        g.generic_refs(root, CHILDREN, &[top]);
        read(&g.bytes()).unwrap().bounding_box
    }

    /// `ReadNodeBoundingBox` (0x0058D2F0): the model's box shall be the last `bbox` its readers meet, a node's children
    /// read in the file's order and a child node read whole where it is met; a model with none shall keep the
    /// blueprint's zeros (0x00568A30).
    #[test]
    fn the_box_is_the_last_bbox_met() {
        assert_eq!(boxed(false), [[-2.0, -2.0, -2.0, 1.0], [2.0, 2.0, 2.0, 1.0]]);
        assert_eq!(boxed(true), [[-3.0, -3.0, -3.0, 1.0], [3.0, 3.0, 3.0, 1.0]]);
        assert_eq!(read(&model()).unwrap().bounding_box, [[0.0; 4]; 2]);
    }

    /// A tree deeper than [`NODES_DEEP`] shall be cut there: a chain of nodes each under the last is read to that
    /// depth and no further.
    #[test]
    fn a_tree_too_deep_is_cut() {
        let mut g = Gff::new(*b"MMH ");
        let t = templates(&mut g);
        let root = g.add(t.root);
        let chain: Vec<At> = (0..NODES_DEEP + 5).map(|_| g.add(t.node)).collect();
        for pair in chain.windows(2) {
            g.string(pair[0], MMH_NAME, "link");
            g.generic_refs(pair[0], CHILDREN, &[pair[1]]);
        }
        let last = chain[chain.len() - 1];
        g.string(last, MMH_NAME, "link");
        g.generic_refs(last, CHILDREN, &[]);
        g.string(root, MODEL_MESH_FILE, "deep.msh");
        g.generic_refs(root, CHILDREN, &[chain[0]]);
        assert_eq!(read(&g.bytes()).unwrap().nodes.len(), NODES_DEEP + 1);
    }

    /// Bytes that are no GFF4, are cut short, or whose top struct names no mesh file shall be refused.
    #[test]
    fn no_model_is_refused() {
        let whole = model();
        assert!(read(&whole[..24]).is_err());
        let mut g = Gff::new(*b"MMH ");
        let top = g.template(*b"mmh ", &[(MMH_NAME, STRING, 0)]);
        g.add(top);
        assert!(read(&g.bytes()).is_err());
    }

    /// A cloth node's parameters shall be read from its fields, a whole number standing for a real, its flags as bits
    /// in their fields' order, its attachments from its `catl`'s children (a missing local place none), and its mesh
    /// at rest from its `msgr` child, read as a mesh chunk is.
    #[test]
    fn a_cloth_reads_its_parameters_attachments_and_mesh_at_rest() {
        let mut g = Gff::new(*b"MMH ");
        let t = templates(&mut g);
        let mut cloth_fields = vec![
            (MMH_NAME, STRING, 0),
            (MATERIAL_OBJECT, STRING, 0),
            (CLOTH_THICKNESS, F32, 0),
            (CLOTH_THICKNESS + 1, U32, 0),
            (CLOTH_SOLVER_ITERATIONS, U32, 0),
            (CLOTH_EXTERNAL_ACCELERATION, VECTOR3, 0),
            (CHILDREN, GENERIC, GENERIC_REFS),
        ];
        cloth_fields.extend((0..CLOTH_FLAGS).map(|i| (CLOTH_FLAG_FIRST + i, U8, 0)));
        let cloth_template = g.template(*b"nclt", &cloth_fields);
        let catl = g.template(*b"catl", &[(CHILDREN, GENERIC, GENERIC_REFS)]);
        let att = g.template(
            *b"att ",
            &[
                (CLOTH_ATTACHMENT_TYPE, U32, 0),
                (CLOTH_ATTACHMENT_TWO_WAY, U8, 0),
                (CLOTH_ATTACHMENT_SHAPE, STRING, 0),
                (CLOTH_ATTACHMENT_VERTEX, U32, 0),
            ],
        );
        let parts = chunk_templates(&mut g, &[]);
        let msgr = g.template(
            *b"msgr",
            &[
                (2, STRING, 0),
                (8000, U32, 0),
                (mesh::CHUNK_VERTEX_COUNT, U32, 0),
                (8002, U32, 0),
                (8025, parts.0, mesh::tests::STRUCT_REFS),
                (mesh::MESH_VERTICES, U8, gff4::LIST),
                (mesh::MESH_INDICES, U8, gff4::LIST),
            ],
        );
        let root = g.add(t.root);
        g.string(root, MODEL_MESH_FILE, "banner.msh");
        let cloth = g.add(cloth_template);
        g.string(cloth, MMH_NAME, "banner");
        g.string(cloth, MATERIAL_OBJECT, "Banners");
        g.f32s(cloth, CLOTH_THICKNESS, &[0.5]);
        g.u32(cloth, CLOTH_THICKNESS + 1, 3);
        g.f32s(cloth, CLOTH_EXTERNAL_ACCELERATION, &[0.0, 0.0, -9.8, 0.0]);
        g.put(cloth, CLOTH_FLAG_FIRST + 5, &[1]);
        g.put(cloth, CLOTH_FLAG_FIRST + 8, &[1]);
        let held = g.add(att);
        g.u32(held, CLOTH_ATTACHMENT_TYPE, 1);
        g.put(held, CLOTH_ATTACHMENT_TWO_WAY, &[1]);
        g.string(held, CLOTH_ATTACHMENT_SHAPE, "pole");
        g.u32(held, CLOTH_ATTACHMENT_VERTEX, 2);
        let list = g.add(catl);
        g.generic_refs(list, CHILDREN, &[held]);
        let position = declarator(
            &mut g,
            parts.0,
            mesh::Format::Float3 as u32,
            mesh::Usage::Position as u32,
            0,
            0,
        );
        let group = g.add(msgr);
        g.u32(group, 8000, 12);
        g.u32(group, mesh::CHUNK_VERTEX_COUNT, 1);
        g.u32(group, 8002, 1);
        g.refs(group, 8025, &[position]);
        let vertex: Vec<u8> = [1.0f32, 2.0, 3.0].iter().flat_map(|f| f.to_le_bytes()).collect();
        g.list(group, mesh::MESH_VERTICES, vertex.len() as u32, &vertex);
        g.list(group, mesh::MESH_INDICES, 2, &[0, 0]);
        g.generic_refs(cloth, CHILDREN, &[list, group]);
        g.generic_refs(root, CHILDREN, &[cloth]);
        let h = read(&g.bytes()).unwrap();
        let c = h.nodes[0].cloth.as_ref().expect("a cloth");
        assert_eq!((c.material.as_str(), c.thickness, c.density), ("Banners", 0.5, 3.0));
        assert_eq!((c.solver_iterations, c.external_acceleration), (0, [0.0, 0.0, -9.8]));
        assert_eq!(c.flags, Cloth::GRAVITY | Cloth::DAMPING);
        assert_eq!(
            c.attachments,
            vec![ClothAttachment {
                kind: 1,
                two_way: true,
                tearable: false,
                shape: "pole".into(),
                vertex: 2,
                local_position: None,
            }]
        );
        let rest = c.rest.as_ref().expect("a mesh at rest");
        let element = rest.find(mesh::Usage::Position, 0).unwrap();
        assert_eq!(rest.floats(element), Some(vec![[1.0, 2.0, 3.0, 1.0]]));
        assert_eq!(rest.indices(), vec![0]);
    }

    /// A mesh group whose vertex count is the file's null is none, and the cloth then has no mesh at rest.
    #[test]
    fn an_unused_mesh_group_is_no_mesh_at_rest() {
        let mut g = Gff::new(*b"MMH ");
        let t = templates(&mut g);
        let cloth_template = g.template(*b"nclt", &[(MMH_NAME, STRING, 0), (CHILDREN, GENERIC, GENERIC_REFS)]);
        let msgr = g.template(*b"msgr", &[(mesh::CHUNK_VERTEX_COUNT, U32, 0)]);
        let root = g.add(t.root);
        g.string(root, MODEL_MESH_FILE, "banner.msh");
        let cloth = g.add(cloth_template);
        g.string(cloth, MMH_NAME, "banner");
        let group = g.add(msgr);
        g.u32(group, mesh::CHUNK_VERTEX_COUNT, gff4::NULL);
        g.generic_refs(cloth, CHILDREN, &[group]);
        g.generic_refs(root, CHILDREN, &[cloth]);
        let h = read(&g.bytes()).unwrap();
        assert_eq!(h.nodes[0].cloth.as_ref().map(|c| c.rest.is_none()), Some(true));
    }

    /// A cloth's child that is no `msgr` shall give no mesh at rest, though it hold a chunk's fields and lists.
    #[test]
    fn a_child_that_is_no_mesh_group_is_no_mesh_at_rest() {
        let mut g = Gff::new(*b"MMH ");
        let t = templates(&mut g);
        let cloth_template = g.template(*b"nclt", &[(MMH_NAME, STRING, 0), (CHILDREN, GENERIC, GENERIC_REFS)]);
        let parts = chunk_templates(
            &mut g,
            &[
                (mesh::MESH_VERTICES, U8, gff4::LIST),
                (mesh::MESH_INDICES, U8, gff4::LIST),
            ],
        );
        let root = g.add(t.root);
        g.string(root, MODEL_MESH_FILE, "banner.msh");
        let cloth = g.add(cloth_template);
        g.string(cloth, MMH_NAME, "banner");
        let position = declarator(
            &mut g,
            parts.0,
            mesh::Format::Float1 as u32,
            mesh::Usage::Position as u32,
            0,
            0,
        );
        let group = chunk(&mut g, parts, "rest", [4, 1, 0, 0, 0, 0, 0, 0, 1, 0], &[position]);
        g.list(group, mesh::MESH_VERTICES, 4, &1.0f32.to_le_bytes());
        g.list(group, mesh::MESH_INDICES, 0, &[]);
        g.generic_refs(cloth, CHILDREN, &[group]);
        g.generic_refs(root, CHILDREN, &[cloth]);
        let h = read(&g.bytes()).unwrap();
        assert_eq!(h.nodes[0].cloth.as_ref().map(|c| c.rest.is_none()), Some(true));
    }
}
