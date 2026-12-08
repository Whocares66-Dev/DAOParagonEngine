//! A head preset (`.mop`): a recipe for a head in character creation (listed by [`crate::morph_config`]) — no vertices
//! and no bones, only morph target weights over the head's base models, material values, and the parts and tint files
//! a morph ([`crate::morph`]) also names. [`compose_head`] blends a preset into a [`morph::Morph`].
//!
//! Sources: the game's 84 `.mop` files (`face.erf`, `chargen.rim`); DAOLib's reading (`src/dao/core/HeadPreset.h`,
//! `HeadPreset.cpp`), whose fields, labels, UV-matching blend and material layout this follows.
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
use crate::morph;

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

/// A head mesh's vertices as [`compose_head`] matches them: each one's position and texture coordinate, in its
/// chunk's order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshVertices {
    pub positions: Vec<[f32; 3]>,
    /// As many as `positions`.
    pub uvs: Vec<[f32; 2]>,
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

/// The face, eyes and lashes: the part's slot, the mesh node, the base and its targets' prefixes, in lower case.
struct MeshKind {
    part: usize,
    node: &'static str,
    base: &'static str,
    prefixes: [&'static str; 2],
}

const MESHES: [MeshKind; 3] = [
    MeshKind {
        part: 0,
        node: "FaceM1",
        base: "uh_uhm_basa_0",
        prefixes: ["uh_", "uhm_"],
    },
    MeshKind {
        part: 1,
        node: "EyesM1",
        base: "uh_uem_basa_0",
        prefixes: ["ue_", "uem_"],
    },
    MeshKind {
        part: 5,
        node: "LashesM1",
        base: "uh_ulm_basa_0",
        prefixes: ["ul_", "ulm_"],
    },
];

fn is_base(lower: &str) -> bool {
    MESHES.iter().any(|kind| lower == kind.base)
}

/// A mesh's vertices indexed by their exact UV bit patterns.
struct ByUv {
    mesh: MeshVertices,
    index: Vec<(u64, usize)>,
}

impl ByUv {
    fn new(mesh: MeshVertices) -> Self {
        let count = mesh.positions.len().min(mesh.uvs.len());
        let mut index: Vec<(u64, usize)> = mesh
            .uvs
            .iter()
            .take(count)
            .enumerate()
            .map(|(i, &uv)| (Self::key(uv), i))
            .collect();
        index.sort_unstable();
        Self { mesh, index }
    }

    fn key(uv: [f32; 2]) -> u64 {
        (u64::from(uv[0].to_bits()) << 32) | u64::from(uv[1].to_bits())
    }

    /// Returns the position of the vertex with this UV nearest to `near`; `None` if no vertex shares this UV.
    fn nearest(&self, uv: [f32; 2], near: [f32; 3]) -> Option<[f32; 3]> {
        let key = Self::key(uv);
        let start = self.index.partition_point(|&(k, _)| k < key);
        if self.index.get(start).is_none_or(|&(k, _)| k != key) {
            return None;
        }
        let mut best = self.index[start].1;
        let mut best_distance = f32::MAX;
        for &(k, i) in &self.index[start..] {
            if k != key {
                break;
            }
            let p = self.mesh.positions[i];
            let dx = p[0] - near[0];
            let dy = p[1] - near[1];
            let dz = p[2] - near[2];
            let distance = (dx * dx) + (dy * dy) + (dz * dz);
            if distance < best_distance {
                best_distance = distance;
                best = i;
            }
        }
        Some(self.mesh.positions[best])
    }
}

fn targets_of(
    preset: &Preset,
    kind: &MeshKind,
    mesh_of: &mut impl FnMut(&str) -> Option<MeshVertices>,
) -> Vec<(f32, ByUv)> {
    let mut targets = Vec::new();
    for model in &preset.models {
        let lower = model.model.to_lowercase();
        let ours = kind.prefixes.iter().any(|prefix| lower.starts_with(prefix));
        if !ours || is_base(&lower) {
            continue;
        }
        if let Some(target) = mesh_of(&model.model) {
            targets.push((model.weight, ByUv::new(target)));
        }
    }
    targets
}

fn places(preset: &Preset, kind: &MeshKind, mesh_of: &mut impl FnMut(&str) -> Option<MeshVertices>) -> Vec<[f32; 4]> {
    let part_name = preset.parts.get(kind.part).map_or("", String::as_str);
    if part_name.is_empty() {
        return Vec::new();
    }
    let Some(part) = mesh_of(part_name) else {
        return Vec::new();
    };
    let base = mesh_of(kind.base).map(ByUv::new);
    let targets = if base.is_some() {
        targets_of(preset, kind, mesh_of)
    } else {
        Vec::new()
    };
    let count = part.positions.len().min(part.uvs.len());
    let mut out = Vec::with_capacity(count);
    for (&at, &uv) in part.positions.iter().zip(&part.uvs) {
        let mut place = [at[0], at[1], at[2], 1.0];
        if let Some(from) = base.as_ref().and_then(|b| b.nearest(uv, at)) {
            for (weight, target) in &targets {
                if let Some(to) = target.nearest(uv, from) {
                    place[0] += weight * (to[0] - from[0]);
                    place[1] += weight * (to[1] - from[1]);
                    place[2] += weight * (to[2] - from[2]);
                }
            }
        }
        out.push(place);
    }
    out
}

fn node_named<'a>(head: &'a mut morph::Morph, name: &str) -> &'a mut morph::Node {
    if let Some(i) = head.nodes.iter().position(|n| n.name == name) {
        return &mut head.nodes[i];
    }
    head.nodes.push(morph::Node {
        name: name.to_owned(),
        ..morph::Node::default()
    });
    head.nodes.last_mut().expect("just pushed")
}

fn vectors_of<'a>(node: &'a mut morph::Node, name: &str, count: usize) -> &'a mut Vec<[f32; 4]> {
    let i = if let Some(i) = node.vectors.iter().position(|v| v.name == name) {
        i
    } else {
        node.vectors.push(morph::VectorParameter {
            name: name.to_owned(),
            values: Vec::new(),
        });
        node.vectors.len() - 1
    };
    let values = &mut node.vectors[i].values;
    if values.len() < count {
        values.resize(count, [0.0; 4]);
    }
    values
}

fn materials_of(preset: &Preset, head: &mut morph::Morph) {
    for vector in &preset.vectors {
        if let Ok(at) = usize::try_from(vector.index) {
            vectors_of(node_named(head, &vector.node), &vector.parameter, at + 1)[at] = vector.value;
        }
    }
    for value in &preset.values {
        if let Ok(at) = usize::try_from(value.index) {
            vectors_of(node_named(head, &value.node), &value.parameter, (at / 4) + 1)[at / 4][at % 4] = value.value;
        }
    }
    for texture in &preset.textures {
        node_named(head, &texture.node).textures.push(morph::TextureParameter {
            name: texture.parameter.clone(),
            texture: texture.texture.clone(),
        });
    }
}

/// Returns the morph a preset makes: its name, parts and tints, the face's, eyes' and lashes' mesh nodes (`FaceM1`,
/// `EyesM1`, `LashesM1`) with their vertices placed, and a node per mesh node its material values name, carrying them.
/// No bones.
///
/// `mesh_of` returns the vertices of a model's mesh chunk by the model's name as written in the preset (e.g.
/// `"HM_UHM_BASa_0"`, `"UH_NOS_30a_0"`, `"uh_uhm_basa_0"`), or `None` if unavailable. A mesh whose part is empty or
/// not found has no places; a target not found is left out.
pub fn compose_head(preset: &Preset, mut mesh_of: impl FnMut(&str) -> Option<MeshVertices>) -> morph::Morph {
    let mut head = morph::Morph {
        name: preset.name.clone(),
        parts: preset.parts.clone(),
        tints: preset.tints.clone(),
        nodes: Vec::new(),
    };
    for kind in &MESHES {
        node_named(&mut head, kind.node).places = places(preset, kind, &mut mesh_of);
    }
    materials_of(preset, &mut head);
    head
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff4::{LIST, NULL};
    use crate::level::test_file::{F32, Gff4, S32, STRING, STRUCT_REFS, VECTOR4};

    fn string_list(b: &mut Gff4, at: crate::level::test_file::At, label: u32, items: &[&str]) {
        let mut offsets = Vec::with_capacity(items.len() * 4);
        for item in items {
            if item.is_empty() {
                offsets.extend_from_slice(&NULL.to_le_bytes());
            } else {
                let units: Vec<u16> = item.encode_utf16().collect();
                let mut raw = (units.len() as u32).to_le_bytes().to_vec();
                raw.extend(units.iter().flat_map(|u| u.to_le_bytes()));
                let offset = b.append(&raw);
                offsets.extend_from_slice(&offset.to_le_bytes());
            }
        }
        b.list(at, label, items.len() as u32, &offsets);
    }

    fn build_preset(file_type: [u8; 4]) -> Vec<u8> {
        let mut b = Gff4::new(file_type);
        let t_mop = b.template(
            *b"MOP ",
            &[
                (NAME, STRING, 0),
                (PARTS, STRING, LIST),
                (TINTS, STRING, LIST),
                (MODELS, 1, STRUCT_REFS),
                (VALUES, 2, STRUCT_REFS),
                (VECTORS, 3, STRUCT_REFS),
                (TEXTURES, 4, STRUCT_REFS),
            ],
        );
        let t_mod = b.template(*b"MOD ", &[(MODEL_NAME, STRING, 0), (MODEL_VALUE, F32, 0)]);
        let t_val = b.template(
            *b"VAL ",
            &[
                (NODE_NAME, STRING, 0),
                (PARAM_NAME, STRING, 0),
                (PARAM_INDEX, S32, 0),
                (PARAM_VALUE, F32, 0),
            ],
        );
        let t_vec = b.template(
            *b"VEC ",
            &[
                (NODE_NAME, STRING, 0),
                (PARAM_NAME, STRING, 0),
                (PARAM_INDEX, S32, 0),
                (PARAM_VECTOR, VECTOR4, 0),
            ],
        );
        let t_tex = b.template(
            *b"TEX ",
            &[
                (TEX_NODE_NAME, STRING, 0),
                (TEX_PARAM_NAME, STRING, 0),
                (TEX_NAME, STRING, 0),
            ],
        );

        let root = b.add(t_mop);
        b.string(root, NAME, "hm_cps_p01");
        string_list(
            &mut b,
            root,
            PARTS,
            &[
                "HM_UHM_BASa_0",
                "HM_UEM_BASa_0",
                "hm_har_blda_0",
                "",
                "",
                "HM_ULM_BASa_0",
            ],
        );
        string_list(&mut b, root, TINTS, &["t1_skn_001", "", "t1_eye_001"]);

        let m1 = b.add(t_mod);
        b.string(m1, MODEL_NAME, "UH_NOS_30a_0");
        b.f32(m1, MODEL_VALUE, 0.5);
        b.structs(root, MODELS, &[m1]);

        let v1 = b.add(t_val);
        b.string(v1, NODE_NAME, "FaceM1");
        b.string(v1, PARAM_NAME, "g_vFacialHairWeights");
        b.i32(v1, PARAM_INDEX, 5);
        b.f32(v1, PARAM_VALUE, 0.75);
        b.structs(root, VALUES, &[v1]);

        let vec1 = b.add(t_vec);
        b.string(vec1, NODE_NAME, "HairM1");
        b.string(vec1, PARAM_NAME, "mml_vTintMaskColours");
        b.i32(vec1, PARAM_INDEX, 1);
        b.floats(vec1, PARAM_VECTOR, &[0.1, 0.2, 0.3, 0.4]);
        b.structs(root, VECTORS, &[vec1]);

        let tex1 = b.add(t_tex);
        b.string(tex1, TEX_NODE_NAME, "FaceM1");
        b.string(tex1, TEX_PARAM_NAME, "mml_tDiffuse");
        b.string(tex1, TEX_NAME, "uh_hed_dwfa_0d");
        b.structs(root, TEXTURES, &[tex1]);

        b.bytes()
    }

    /// A `.mop` file shall read its name, parts, tints, model weights, material values, vectors and textures.
    #[test]
    fn a_preset_reads_its_fields() {
        let preset = read(&build_preset(*b"MOP ")).expect("valid preset");
        assert_eq!(preset.name, "hm_cps_p01");
        assert_eq!(preset.parts.len(), 6);
        assert_eq!(preset.parts[0], "HM_UHM_BASa_0");
        assert!(preset.parts[3].is_empty());
        assert_eq!(preset.tints, ["t1_skn_001", "", "t1_eye_001"]);
        assert_eq!(
            preset.models,
            [ModelWeight {
                model: "UH_NOS_30a_0".to_owned(),
                weight: 0.5,
            }]
        );
        assert_eq!(
            preset.values,
            [MaterialValue {
                node: "FaceM1".to_owned(),
                parameter: "g_vFacialHairWeights".to_owned(),
                index: 5,
                value: 0.75,
            }]
        );
        assert_eq!(
            preset.vectors,
            [MaterialVector {
                node: "HairM1".to_owned(),
                parameter: "mml_vTintMaskColours".to_owned(),
                index: 1,
                value: [0.1, 0.2, 0.3, 0.4],
            }]
        );
        assert_eq!(
            preset.textures,
            [Texture {
                node: "FaceM1".to_owned(),
                parameter: "mml_tDiffuse".to_owned(),
                texture: "uh_hed_dwfa_0d".to_owned(),
            }]
        );
    }

    /// A GFF4 of another type, and bytes cut short, shall be refused.
    #[test]
    fn what_is_no_preset_is_refused() {
        assert!(read(&build_preset(*b"MORP")).is_err());
        assert!(read(&build_preset(*b"MOP ")[..16]).is_err());
        let other = build_preset(*b"WND ");
        let file = gff4::File::parse(&other).unwrap();
        assert!(from_file(&file).is_none());
    }

    /// `compose_head` shall blend part vertices by UV-matched target deltas (disambiguating seam UVs by nearest
    /// position), skip base entries and missing targets, and assemble material vectors, scalar components, and
    /// textures onto their nodes.
    #[test]
    fn compose_head_blends_vertices_and_assembles_materials() {
        let preset = Preset {
            name: "test_head".to_owned(),
            parts: vec![
                "HM_UHM_BASa_0".to_owned(),
                "HM_UEM_BASa_0".to_owned(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ],
            tints: vec!["t1_skn_001".to_owned()],
            models: vec![
                // Base entry: must be skipped even with a non-zero weight.
                ModelWeight {
                    model: "UH_UHM_BASa_0".to_owned(),
                    weight: -1.0,
                },
                // Face target.
                ModelWeight {
                    model: "UH_NOS_30a_0".to_owned(),
                    weight: 0.5,
                },
                // Missing target: silently ignored.
                ModelWeight {
                    model: "UH_MISSING_0".to_owned(),
                    weight: 2.0,
                },
                // Eyes target.
                ModelWeight {
                    model: "UE_EYE_01a_0".to_owned(),
                    weight: 1.0,
                },
            ],
            vectors: vec![
                MaterialVector {
                    node: "FaceM1".to_owned(),
                    parameter: "mml_vTintMaskColours".to_owned(),
                    index: 1,
                    value: [1.0, 2.0, 3.0, 4.0],
                },
                // Negative index ignored.
                MaterialVector {
                    node: "FaceM1".to_owned(),
                    parameter: "mml_vTintMaskColours".to_owned(),
                    index: -1,
                    value: [9.0; 4],
                },
            ],
            values: vec![
                // Overrides component 2 of vector 1 (index 6 -> 6/4 = 1, 6%4 = 2).
                MaterialValue {
                    node: "FaceM1".to_owned(),
                    parameter: "mml_vTintMaskColours".to_owned(),
                    index: 6,
                    value: 99.0,
                },
                MaterialValue {
                    node: "HairM1".to_owned(),
                    parameter: "g_vFacialHairWeights".to_owned(),
                    index: 5,
                    value: 1.0,
                },
                // Negative index ignored.
                MaterialValue {
                    node: "HairM1".to_owned(),
                    parameter: "g_vFacialHairWeights".to_owned(),
                    index: -2,
                    value: 5.0,
                },
            ],
            textures: vec![Texture {
                node: "FaceM1".to_owned(),
                parameter: "mml_tDiffuse".to_owned(),
                texture: "uh_hed_masa_0d".to_owned(),
            }],
        };

        let head = compose_head(&preset, |name| match name {
            // Face part: two vertices share UV (0.5, 0.5) on opposite sides of a seam; third has unmatched UV.
            "HM_UHM_BASa_0" => Some(MeshVertices {
                positions: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [3.0, 4.0, 5.0]],
                uvs: vec![[0.5, 0.5], [0.5, 0.5], [0.9, 0.9]],
            }),
            "uh_uhm_basa_0" => Some(MeshVertices {
                positions: vec![[10.1, 0.0, 0.0], [0.1, 0.0, 0.0]],
                uvs: vec![[0.5, 0.5], [0.5, 0.5]],
            }),
            "UH_NOS_30a_0" => Some(MeshVertices {
                // +2 in x for the near-0 vertex, +4 in y for the near-10 vertex.
                positions: vec![[2.1, 0.0, 0.0], [10.1, 4.0, 0.0]],
                uvs: vec![[0.5, 0.5], [0.5, 0.5]],
            }),
            // Eyes part present, but base missing -> part vertices kept unmoved.
            "HM_UEM_BASa_0" => Some(MeshVertices {
                positions: vec![[1.0, 2.0, 3.0]],
                uvs: vec![[0.0, 0.0]],
            }),
            _ => None,
        });

        assert_eq!(head.name, "test_head");
        assert_eq!(head.parts, preset.parts);
        assert_eq!(head.tints, preset.tints);
        assert_eq!(head.nodes.len(), 4);
        assert_eq!(head.nodes[0].name, "FaceM1");
        assert_eq!(head.nodes[1].name, "EyesM1");
        assert_eq!(head.nodes[2].name, "LashesM1");
        assert_eq!(head.nodes[3].name, "HairM1");

        // FaceM1:
        // v0: [0,0,0] + 0.5 * ([2.1,0,0] - [0.1,0,0]) = [1, 0, 0, 1]
        // v1: [10,0,0] + 0.5 * ([10.1,4,0] - [10.1,0,0]) = [10, 2, 0, 1]
        // v2: UV not in base -> [3, 4, 5, 1]
        let expected = [[1.0_f32, 0.0, 0.0, 1.0], [10.0, 2.0, 0.0, 1.0], [3.0, 4.0, 5.0, 1.0]];
        assert_eq!(head.nodes[0].places.len(), expected.len());
        for (got, want) in head.nodes[0].places.iter().zip(&expected) {
            for (g, w) in got.iter().zip(want) {
                assert!((g - w).abs() < 1e-6, "got {got:?}, expected {want:?}");
            }
        }
        // EyesM1: base missing -> part positions kept.
        assert_eq!(head.nodes[1].places, [[1.0, 2.0, 3.0, 1.0]]);
        // LashesM1: empty part -> empty places.
        assert!(head.nodes[2].places.is_empty());

        // Materials on FaceM1: vector 0 zero-padded, vector 1 has component 2 overwritten to 99.0.
        assert_eq!(
            head.nodes[0].vectors,
            [morph::VectorParameter {
                name: "mml_vTintMaskColours".to_owned(),
                values: vec![[0.0; 4], [1.0, 2.0, 99.0, 4.0]],
            }]
        );
        assert_eq!(
            head.nodes[0].textures,
            [morph::TextureParameter {
                name: "mml_tDiffuse".to_owned(),
                texture: "uh_hed_masa_0d".to_owned(),
            }]
        );
        // Materials on HairM1: index 5 -> vector 1, component 1.
        assert_eq!(
            head.nodes[3].vectors,
            [morph::VectorParameter {
                name: "g_vFacialHairWeights".to_owned(),
                values: vec![[0.0; 4], [0.0, 1.0, 0.0, 0.0]],
            }]
        );
    }
}
