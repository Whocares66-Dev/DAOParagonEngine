//! A head preset (`.mop`): a recipe for a head in character creation (paragon-assets' `MorphConfig` lists them) — no vertices
//! and no bones, only morph target weights over the head's base models, material values, and the parts and tint files
//! a morph ([`crate::morph`]) also names. [`compose_head`] blends a preset into a [`morph::Morph`].
//!
//! Sources: the game's 84 `.mop` files (`face.erf`, `chargen.rim`); `DAOrigins.exe` (`Object::AddMorphTargets`
//! `0x0054EE40`, `ObjectNodeBlueprint::ApplyMorph` `0x00572290`, `ObjectNodeMeshBlueprint::ApplyMorph` `0x0057D940`,
//! `Morph::ApplyMaterialParameters` `0x00570B30`).
//!
//! # The file
//!
//! A GFF4 ([`crate::gff4`]) of type `"MOP"` (`"MOP "` in the header):
//!
//! | Label | What |
//! |---|---|
//! | 23000 | parts: list of 6 strings (face, eyes, hair, beard, neck, lashes; `""` for none) |
//! | 23001 | tints: list of 12 tint file names by slot (`""` for none) |
//! | 23008 | preset name (String) |
//! | 23018 | models: list of structs with model name (23016, String) and weight (23017, F32) |
//! | 23014 | material values: list of structs with node (23009), param (23010), index (23011, S32), value (23012, F32) |
//! | 23015 | material vectors: list of structs with node (23009), param (23010), index (23011, S32), vector (23013) |
//! | 23022 | textures: list of structs with node (23019), param (23020), texture (23021) |
//!
//! [`Preset::of`] also reads a MOP struct embedded inside a saved hero's head.

use crate::bytes::ReadError;
use crate::gff4;

mod compose;

pub use compose::compose_head;

const PARTS: u32 = 23000;
const TINTS: u32 = 23001;
const NAME: u32 = 23008;
const NODE_NAME: u32 = 23009;
const PARAM_NAME: u32 = 23010;
const PARAM_INDEX: u32 = 23011;
const PARAM_VALUE: u32 = 23012;
const PARAM_VECTOR: u32 = 23013;
const VALUES: u32 = 23014;
const VECTORS: u32 = 23015;
const MODEL_NAME: u32 = 23016;
const MODEL_VALUE: u32 = 23017;
const MODELS: u32 = 23018;
const TEX_NODE_NAME: u32 = 23019;
const TEX_PARAM_NAME: u32 = 23020;
const TEX_NAME: u32 = 23021;
const TEXTURES: u32 = 23022;

/// The file's type.
const PRESET_TYPE: &str = "MOP";

/// A morph target's weight: the model hierarchy's name, as written, and how much of it the head takes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelWeight {
    /// Model hierarchy name, e.g. `"UH_NOS_30a_0"` (`uh_nos_30a_0.mmh`).
    pub model: String,
    pub weight: f32,
}

/// One number a mesh node's material takes: a component of a parameter's vectors, `index / 4` the vector and
/// `index % 4` the element.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MaterialValue {
    /// Mesh node name, e.g. `"FaceM1"`.
    pub node: String,
    /// Parameter name, e.g. `"g_vFacialHairWeights"`.
    pub parameter: String,
    pub index: i32,
    pub value: f32,
}

/// One vector a mesh node's material takes, by its parameter's name and its index among the parameter's vectors.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MaterialVector {
    /// Mesh node name, e.g. `"HairM1"`.
    pub node: String,
    /// Parameter name, e.g. `"mml_vTintMaskColours"`.
    pub parameter: String,
    pub index: i32,
    pub value: [f32; 4],
}

/// A texture a mesh node's material takes in place of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Texture {
    /// Mesh node name, e.g. `"FaceM1"`.
    pub node: String,
    /// Parameter name, e.g. `"mml_tDiffuse"`.
    pub parameter: String,
    /// Texture resource name, e.g. `"uh_hed_dwfa_0d"`, some with `".dds"`.
    pub texture: String,
}

/// A head preset (`.mop`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Preset {
    /// `"hm_cps_p01"`; `"hm1"` for `hm_hm1.mop`.
    pub name: String,
    /// Face, eyes, hair, beard, neck, lashes; `""` for none.
    pub parts: Vec<String>,
    /// Twelve tint files by slot; `""` for none.
    pub tints: Vec<String>,
    /// Morph target weights, in file order.
    pub models: Vec<ModelWeight>,
    pub values: Vec<MaterialValue>,
    pub vectors: Vec<MaterialVector>,
    pub textures: Vec<Texture>,
}

/// One node of a head part or morph target model (`.mmh` + `.msh`), as [`compose_head`] walks it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MorphNode {
    /// Node name (`MMHName`, e.g. `"FaceM1"`, `"EyesM1"`, `"LashesM1"`, `"f_EyeL"`).
    pub name: String,
    /// Rest translation from parent (`trsl`).
    pub translation: [f32; 3],
    /// Whether this node is a skeleton bone (`MMHBoneIndex >= 0`).
    pub is_bone: bool,
    /// Whether this node is a strict descendant of `"headBase"` (`Object::AddMorphTargets` `0x0054EE40`).
    pub under_head_base: bool,
    /// Vertex positions (`[x, y, z, w]`) of this mesh node's chunk when it has a material, empty otherwise.
    pub vertices: Vec<[f32; 4]>,
}

/// A head part or morph target model's nodes in breadth-first order (matching `ObjectBlueprint::FindNodeByName`
/// `0x00567BE0`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MorphModel {
    pub nodes: Vec<MorphNode>,
}

impl Preset {
    /// Reads the preset a MOP struct holds: a `.mop`'s root, or a saved hero's head.
    pub fn of(mop: &gff4::Struct<'_>) -> Self {
        let models = mop
            .structs(MODELS)
            .iter()
            .map(|m| ModelWeight {
                model: m.string(MODEL_NAME).unwrap_or_default(),
                weight: m.f32(MODEL_VALUE).unwrap_or(0.0),
            })
            .collect();
        let values = mop
            .structs(VALUES)
            .iter()
            .map(|v| MaterialValue {
                node: v.string(NODE_NAME).unwrap_or_default(),
                parameter: v.string(PARAM_NAME).unwrap_or_default(),
                index: v.i32(PARAM_INDEX).unwrap_or(0),
                value: v.f32(PARAM_VALUE).unwrap_or(0.0),
            })
            .collect();
        let vectors = mop
            .structs(VECTORS)
            .iter()
            .map(|v| {
                let mut value = [0.0; 4];
                if let Some(floats) = v.floats(PARAM_VECTOR) {
                    for (o, f) in value.iter_mut().zip(floats.iter()) {
                        *o = *f;
                    }
                }
                MaterialVector {
                    node: v.string(NODE_NAME).unwrap_or_default(),
                    parameter: v.string(PARAM_NAME).unwrap_or_default(),
                    index: v.i32(PARAM_INDEX).unwrap_or(0),
                    value,
                }
            })
            .collect();
        let textures = mop
            .structs(TEXTURES)
            .iter()
            .map(|t| Texture {
                node: t.string(TEX_NODE_NAME).unwrap_or_default(),
                parameter: t.string(TEX_PARAM_NAME).unwrap_or_default(),
                texture: t.string(TEX_NAME).unwrap_or_default(),
            })
            .collect();
        Self {
            name: mop.string(NAME).unwrap_or_default(),
            parts: mop.strings(PARTS),
            tints: mop.strings(TINTS),
            models,
            values,
            vectors,
            textures,
        }
    }
}

/// Returns a head preset's parts, tints, morph targets and material values, or `None` for a GFF4 file that is not a
/// preset (`"MOP"`) or has no root.
pub fn from_file(file: &gff4::File<'_>) -> Option<Preset> {
    if file.file_type() != PRESET_TYPE {
        return None;
    }
    file.root().map(|root| Preset::of(&root))
}

/// Reads a head preset from a `.mop` file's bytes. An error for bytes that are no GFF4, for a GFF4 of another type
/// than `"MOP"`, or for one with no root struct.
pub fn read(bytes: &[u8]) -> Result<Preset, ReadError> {
    let file = gff4::File::parse(bytes)?;
    from_file(&file).ok_or(ReadError {
        at: 0,
        what: "a GFF4 that is no head preset",
    })
}

#[cfg(test)]
mod tests;
