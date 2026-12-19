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

mod cloth;
mod reader;
#[cfg(test)]
mod tests;

pub use reader::read;

use crate::gff4;
use crate::mesh::Chunk;

const MATERIAL_OBJECT: u32 = 6001;
const NODE_ID: u32 = 6004;
const MESH_CAST_RUNTIME_SHADOW: u32 = 6176;
const CHILDREN: u32 = 6999;

/// How deep the walk of a model's tree goes: a tree deeper than this is not one (DAOLib's bound).
pub const NODES_DEEP: usize = 64;

/// A mesh node's mesh: its chunk, its material, its id and its bones.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MeshRef {
    /// MMHMeshGroupName: the chunk's name in the model's `.msh`.
    pub chunk: String,
    /// MMHNodeMeshName (6307): the `.msh` file this mesh node references in a multi-mesh model; empty when absent.
    pub mesh_file: String,
    /// Resolved index into [`Hierarchy::mesh_files`] from `MMHNodeMeshName` (case-insensitive match,
    /// `ReadMeshBlueprint` 0x00594D40); `0` when absent or unmatched.
    pub mesh_index: usize,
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
    /// MMHMeshIsVFXMesh (6334): the mesh is a VFX mesh node (`ObjectNodeVFXMesh`, `ReadMeshBlueprint` 0x005950D3).
    pub is_vfx_mesh: bool,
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
    /// The flag fields 6211 to 6224 packed into PhysX `NxClothFlag` bit positions (`0x1..=0x200` and
    /// `0x800..=0x4000`, skipping `0x400`, matching `ReadClothBlueprint` 0x005918A0): see [`Cloth::PRESSURE`] and the
    /// others.
    pub flags: u32,
    /// MMHMeshCastRuntimeShadow (6176): whether the cloth casts into shadow maps (`ReadClothBlueprint` 0x005918A0).
    pub casts_runtime_shadow: bool,
    /// Collision groups mask built from `MMHShapeCollisionMask*` (`groupsMaskBits` in `ReadClothBlueprint` 0x005918A0).
    pub collision_mask: u32,
    pub attachments: Vec<ClothAttachment>,
    /// The cloth at rest, in the node's own frame, its vertices and indices its own; none where the node has none
    /// whole.
    pub rest: Option<Chunk>,
}

/// The GFF4 struct kind of a model hierarchy (`.mmh`) node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum NodeKind {
    /// Generic transform / bone node (`"node"`).
    #[default]
    Node,
    /// Mesh node (`"mshh"`).
    Mesh,
    /// Point light node (`"nplt"`).
    Light,
    /// Ambient light node (`"nalt"`).
    AmbientLight,
    /// Light probe node (`"nlpr"`).
    LightProbe,
    /// Particle emitter node (`"nemt"`).
    Emitter,
    /// Emitter group node (`"nemg"`).
    EmitterGroup,
    /// Emitter target node (`"emtg"`).
    EmitterTarget,
    /// Crust hook node (`"crst"`).
    Crust,
    /// Cloth simulation node (`"nclt"`).
    Cloth,
    /// Weapon trail node (`"wtrl"`).
    WeaponTrail,
    /// Placeable use-point node (`"usrp"`).
    UsePoint,
    /// Toolset room-tile snap point node (`"snap"`).
    SnapPoint,
    /// Terrain node (`"ntrn"`).
    Terrain,
    /// Any other 4-byte GFF4 struct tag (for unknown or modded `.mmh` tags).
    Other([u8; 4]),
}

impl NodeKind {
    /// Parses a GFF4 struct label into a [`NodeKind`].
    pub fn from_label(label: &str) -> Self {
        match label {
            "node" => Self::Node,
            "mshh" => Self::Mesh,
            "nplt" => Self::Light,
            "nalt" => Self::AmbientLight,
            "nlpr" => Self::LightProbe,
            "nemt" => Self::Emitter,
            "nemg" => Self::EmitterGroup,
            "emtg" => Self::EmitterTarget,
            "crst" => Self::Crust,
            "nclt" => Self::Cloth,
            "wtrl" => Self::WeaponTrail,
            "usrp" => Self::UsePoint,
            "snap" => Self::SnapPoint,
            "ntrn" => Self::Terrain,
            other => {
                let mut bytes = [0u8; 4];
                for (dst, &src) in bytes.iter_mut().zip(other.as_bytes()) {
                    *dst = src;
                }
                Self::Other(bytes)
            }
        }
    }

    /// Returns the 4-byte ASCII GFF4 tag for display / diagnostics.
    pub fn as_str(&self) -> &str {
        match self {
            Self::Node => "node",
            Self::Mesh => "mshh",
            Self::Light => "nplt",
            Self::AmbientLight => "nalt",
            Self::LightProbe => "nlpr",
            Self::Emitter => "nemt",
            Self::EmitterGroup => "nemg",
            Self::EmitterTarget => "emtg",
            Self::Crust => "crst",
            Self::Cloth => "nclt",
            Self::WeaponTrail => "wtrl",
            Self::UsePoint => "usrp",
            Self::SnapPoint => "snap",
            Self::Terrain => "ntrn",
            Self::Other(bytes) => {
                let len = bytes.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
                std::str::from_utf8(&bytes[..len]).unwrap_or("")
            }
        }
    }
}

impl std::fmt::Display for NodeKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A node of a model's tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// MMHName.
    pub name: String,
    /// Its GFF4 struct kind (`Node`, `Mesh`, `Light`, `Emitter`, `Crust`, `Cloth`, `WeaponTrail`, ...).
    pub kind: NodeKind,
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
            kind: NodeKind::Node,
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
    /// The primary `.msh` its chunks are in (`MMHModelHierarchyModelDataName`, 6005), as the file names it.
    pub mesh_file: String,
    /// All `.msh` files referenced by the model (`MMHModelHierarchyModelDataName` 6005 if non-empty, followed by
    /// `MMHModelMeshNameList` 6306, matching `ReadObjectBlueprint` 0x00595E90).
    pub mesh_files: Vec<String>,
    /// The model's count of bones (6256).
    pub total_bones: u32,
    /// In the file's order, each before its children.
    pub nodes: Vec<Node>,
    /// Root-level `xprt` children directly under the top `mdlh` struct (`ReadObjectBlueprint` 0x00595E90).
    pub exports: Vec<Export>,
    /// The model's box, min and max (x, y, z, w, as the file keeps them): the blueprint's (+0xE0 and +0xF0), which each
    /// `bbox` child read sets anew (`ReadNodeBoundingBox` 0x0058D2F0), so the last in the readers' walk; zeros where
    /// the file has none (the blueprint's constructor, 0x00568A30).
    pub bounding_box: [[f32; 4]; 2],
    /// Whether the top struct carries `MMHRemoteMaterialTint` (6332), indicating a remote material overlay.
    pub has_remote_material: bool,
}

impl Hierarchy {
    /// Resolves a mesh node's `.msh` file name: its `mesh_index` into [`Self::mesh_files`], falling back to
    /// [`Self::mesh_file`] when `mesh_files` is empty or the index is out of range.
    pub fn mesh_file_for(&self, mesh: &MeshRef) -> &str {
        self.mesh_files
            .get(mesh.mesh_index)
            .map_or(self.mesh_file.as_str(), String::as_str)
    }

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

/// A mesh flag as `ModelHierarchyReader::ReadMeshBlueprint` (0x00594D40) reads it, by `ReadByte`: set where the slot's
/// first byte is not 0 whatever the field's type.
fn flag(s: &gff4::Struct<'_>, label: u32) -> bool {
    s.read_byte(label).unwrap_or(0) != 0
}
