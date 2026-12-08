//! A head's morph (`.mor`): the head models it is made for, its tint files, and its nodes — a face bone's offset or a
//! mesh node's vertices placed again along with its material's parameter overrides.
//!
//! Sources: the game's files (GFF4 `"MORP"`, e.g. `hm_arl210cr_chamberlain.mor`, `hm_genfl_alistair.mor`); DAOLib's
//! reading (`src/dao/core/Morph.h`, `Morph.cpp`), whose fields, labels and edge-case rules this follows.
//!
//! # The file
//!
//! A GFF4 ([`crate::gff4`]) of type `"MORP"`. Its top struct holds:
//!
//! | Label | Name | Type |
//! |---|---|---|
//! | 2 | Name | String |
//! | 23000 | MorphParts | list of String (head models' names, `""` for an empty slot) |
//! | 23001 | MorphTintFileNames | list of String |
//! | 23002 | MorphNodes | list of Struct |
//!
//! Each node holds its Name (2), Position (4, floats — a face bone's offset), MeshStreamVertexCount (8013, U32),
//! MeshStreamVertexData (8024, list of F32, four floats per vertex in the chunk's order), and material parameter lists:
//! MorphTextureParam (23004, Name 2 and TextureName 23003), MorphVector4fParam (23005, Name 2 and Vector4fList 17), and
//! MorphFloatParam (23006, Name 2 and FloatValue 23007). A node whose vertex data runs short of `vertex_count * 16`
//! bytes has no places.

use crate::bytes::ReadError;
use crate::gff4;

const NAME: u32 = 2;
const POSITION: u32 = 4;
const VECTORS: u32 = 17;
const VERTEX_COUNT: u32 = 8013;
const VERTEX_DATA: u32 = 8024;
const PARTS: u32 = 23000;
const TINTS: u32 = 23001;
const NODES: u32 = 23002;
const TEXTURE_NAME: u32 = 23003;
const TEXTURE_PARAMETERS: u32 = 23004;
const VECTOR_PARAMETERS: u32 = 23005;
const FLOAT_PARAMETERS: u32 = 23006;
const FLOAT_VALUE: u32 = 23007;

/// The file's type.
const MORPH_TYPE: &str = "MORP";

/// A texture a mesh node's material takes in place of its own, by the parameter's name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextureParameter {
    /// Parameter name, e.g. `"mml_tDiffuse"`.
    pub name: String,
    /// Texture name without extension, e.g. `"uh_hed_masa_0d"`.
    pub texture: String,
}

/// Values a mesh node's material takes in place of its own, e.g. `"mml_vTintMaskColours"` (ten vectors).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VectorParameter {
    pub name: String,
    pub values: Vec<[f32; 4]>,
}

/// A scalar float a mesh node's material takes in place of its own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FloatParameter {
    pub name: String,
    pub value: f32,
}

/// A face bone's offset or a mesh node's vertex placements and material parameters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    /// A face bone's name, or a mesh node's name of a part (`"FaceM1"`, `"EyesM1"`, `"LashesM1"`).
    pub name: String,
    /// A face bone's offset.
    pub position: [f32; 3],
    /// A mesh node's vertices placed again, in its chunk's order, each `[x, y, z, w]`; empty for a bone.
    pub places: Vec<[f32; 4]>,
    /// A mesh node's texture parameters, in file order; empty for a bone.
    pub textures: Vec<TextureParameter>,
    /// A mesh node's vector parameters, in file order; empty for a bone.
    pub vectors: Vec<VectorParameter>,
    /// A mesh node's float parameters, in file order; empty for a bone.
    pub floats: Vec<FloatParameter>,
}

/// A head's morph (`.mor`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Morph {
    pub name: String,
    /// The head models it is made for, as named; `""` for an empty slot.
    pub parts: Vec<String>,
    /// Its tint files.
    pub tints: Vec<String>,
    pub nodes: Vec<Node>,
}

impl Morph {
    /// Reads a morph from its top GFF4 struct.
    pub fn of(root: &gff4::Struct<'_>) -> Self {
        Self {
            name: root.string(NAME).unwrap_or_default(),
            parts: root.strings(PARTS),
            tints: root.strings(TINTS),
            nodes: root.structs(NODES).iter().map(node_of).collect(),
        }
    }
}

/// Returns a morph file's parts and nodes, or `None` for a GFF4 file that is not a morph (`"MORP"`) or has no root.
pub fn from_file(file: &gff4::File<'_>) -> Option<Morph> {
    if file.file_type() != MORPH_TYPE {
        return None;
    }
    file.root().map(|root| Morph::of(&root))
}

/// Reads a morph from a `.mor` file's bytes. An error for bytes that are no GFF4, for a GFF4 of another type than
/// `"MORP"`, or for one with no root struct.
pub fn read(bytes: &[u8]) -> Result<Morph, ReadError> {
    let file = gff4::File::parse(bytes)?;
    from_file(&file).ok_or(ReadError {
        at: 0,
        what: "a GFF4 that is no morph file",
    })
}

fn read_vec4s(bytes: &[u8]) -> Vec<[f32; 4]> {
    bytes
        .as_chunks::<16>()
        .0
        .iter()
        .map(|chunk| {
            let (floats, _) = chunk.as_chunks::<4>();
            [
                f32::from_le_bytes(floats[0]),
                f32::from_le_bytes(floats[1]),
                f32::from_le_bytes(floats[2]),
                f32::from_le_bytes(floats[3]),
            ]
        })
        .collect()
}

fn node_of(from: &gff4::Struct<'_>) -> Node {
    let mut position = [0.0; 3];
    if let Some(floats) = from.floats(POSITION) {
        for (o, f) in position.iter_mut().zip(floats.iter()) {
            *o = *f;
        }
    }
    let count = from.u32(VERTEX_COUNT).unwrap_or(0) as usize;
    let places = if count != 0
        && let Some(data) = from.list_bytes(VERTEX_DATA, gff4::Type::F32)
        && let Some(needed) = count.checked_mul(16)
        && data.len() >= needed
    {
        read_vec4s(&data[..needed])
    } else {
        Vec::new()
    };
    let textures = from
        .structs(TEXTURE_PARAMETERS)
        .iter()
        .map(|p| TextureParameter {
            name: p.string(NAME).unwrap_or_default(),
            texture: p.string(TEXTURE_NAME).unwrap_or_default(),
        })
        .collect();
    let vectors = from
        .structs(VECTOR_PARAMETERS)
        .iter()
        .map(|p| VectorParameter {
            name: p.string(NAME).unwrap_or_default(),
            values: p
                .list_bytes(VECTORS, gff4::Type::Vector4)
                .map_or_else(Vec::new, read_vec4s),
        })
        .collect();
    let floats = from
        .structs(FLOAT_PARAMETERS)
        .iter()
        .map(|p| FloatParameter {
            name: p.string(NAME).unwrap_or_default(),
            value: p.f32(FLOAT_VALUE).unwrap_or(0.0),
        })
        .collect();
    Node {
        name: from.string(NAME).unwrap_or_default(),
        position,
        places,
        textures,
        vectors,
        floats,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff4::{LIST, NULL};
    use crate::level::test_file::{F32, Gff4, STRING, STRUCT_REFS, U32, VECTOR3, VECTOR4};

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

    fn build_morph(file_type: [u8; 4], short_vertex_data: bool) -> Vec<u8> {
        let mut b = Gff4::new(file_type);
        let t_morp = b.template(
            *b"morp",
            &[
                (NAME, STRING, 0),
                (PARTS, STRING, LIST),
                (TINTS, STRING, LIST),
                (NODES, 4, STRUCT_REFS),
            ],
        );
        let t_tprm = b.template(*b"tprm", &[(NAME, STRING, 0), (TEXTURE_NAME, STRING, 0)]);
        let t_vprm = b.template(*b"vprm", &[(NAME, STRING, 0), (VECTORS, VECTOR4, LIST)]);
        let t_fprm = b.template(*b"fprm", &[(NAME, STRING, 0), (FLOAT_VALUE, F32, 0)]);
        let t_node = b.template(
            *b"node",
            &[
                (NAME, STRING, 0),
                (POSITION, VECTOR3, 0),
                (VERTEX_COUNT, U32, 0),
                (VERTEX_DATA, F32, LIST),
                (TEXTURE_PARAMETERS, t_tprm, STRUCT_REFS),
                (VECTOR_PARAMETERS, t_vprm, STRUCT_REFS),
                (FLOAT_PARAMETERS, t_fprm, STRUCT_REFS),
            ],
        );

        let root = b.add(t_morp);
        b.string(root, NAME, "hm_test");
        string_list(&mut b, root, PARTS, &["hm_uhm_basa_0", "", "hm_har_blda_0"]);
        string_list(&mut b, root, TINTS, &["t1_skn_001", "t3_har_wht"]);

        let bone = b.add(t_node);
        b.string(bone, NAME, "Jaw");
        b.floats(bone, POSITION, &[0.1, -0.2, 0.3]);

        let mesh = b.add(t_node);
        b.string(mesh, NAME, "FaceM1");
        b.put(mesh, VERTEX_COUNT, &2u32.to_le_bytes());
        let verts: &[f32] = if short_vertex_data {
            &[1.0, 2.0, 3.0, 1.0, 4.0]
        } else {
            &[1.0, 2.0, 3.0, 1.0, 4.0, 5.0, 6.0, 1.0]
        };
        let vert_bytes: Vec<u8> = verts.iter().flat_map(|v| v.to_le_bytes()).collect();
        b.list(mesh, VERTEX_DATA, verts.len() as u32, &vert_bytes);

        let tex = b.add(t_tprm);
        b.string(tex, NAME, "mml_tDiffuse");
        b.string(tex, TEXTURE_NAME, "uh_hed_masa_0d");
        b.structs(mesh, TEXTURE_PARAMETERS, &[tex]);

        let vec = b.add(t_vprm);
        b.string(vec, NAME, "mml_vTintMaskColours");
        let vec_bytes: Vec<u8> = [0.25f32, 0.5, 0.75, 1.0, 0.1, 0.2, 0.3, 0.4]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        b.list(vec, VECTORS, 2, &vec_bytes);
        b.structs(mesh, VECTOR_PARAMETERS, &[vec]);

        let flt = b.add(t_fprm);
        b.string(flt, NAME, "mml_fAgeBlendWeight");
        b.f32(flt, FLOAT_VALUE, 0.45);
        b.structs(mesh, FLOAT_PARAMETERS, &[flt]);

        b.structs(root, NODES, &[bone, mesh]);
        b.bytes()
    }

    /// A morph shall read its name, parts (keeping empty slots), tints, bone offsets, mesh vertex placements, and
    /// material parameters in file order.
    #[test]
    fn a_morph_reads_its_parts_nodes_and_parameters() {
        let morph = read(&build_morph(*b"MORP", false)).expect("valid morph");
        assert_eq!(morph.name, "hm_test");
        assert_eq!(morph.parts, ["hm_uhm_basa_0", "", "hm_har_blda_0"]);
        assert_eq!(morph.tints, ["t1_skn_001", "t3_har_wht"]);
        assert_eq!(morph.nodes.len(), 2);

        let bone = &morph.nodes[0];
        assert_eq!(bone.name, "Jaw");
        assert_eq!(bone.position, [0.1, -0.2, 0.3]);
        assert!(bone.places.is_empty());
        assert!(bone.textures.is_empty());

        let mesh = &morph.nodes[1];
        assert_eq!(mesh.name, "FaceM1");
        assert_eq!(mesh.position, [0.0, 0.0, 0.0]);
        assert_eq!(mesh.places, [[1.0, 2.0, 3.0, 1.0], [4.0, 5.0, 6.0, 1.0]]);
        assert_eq!(
            mesh.textures,
            [TextureParameter {
                name: "mml_tDiffuse".to_owned(),
                texture: "uh_hed_masa_0d".to_owned(),
            }]
        );
        assert_eq!(
            mesh.vectors,
            [VectorParameter {
                name: "mml_vTintMaskColours".to_owned(),
                values: vec![[0.25, 0.5, 0.75, 1.0], [0.1, 0.2, 0.3, 0.4]],
            }]
        );
        assert_eq!(
            mesh.floats,
            [FloatParameter {
                name: "mml_fAgeBlendWeight".to_owned(),
                value: 0.45,
            }]
        );
    }

    /// A mesh node whose vertex data has fewer bytes than `vertex_count * 16` shall yield no places.
    #[test]
    fn a_node_with_short_vertex_data_has_no_places() {
        let morph = read(&build_morph(*b"MORP", true)).expect("valid morph");
        assert!(morph.nodes[1].places.is_empty());
    }

    /// A GFF4 of another type, and bytes cut short, shall be refused.
    #[test]
    fn what_is_no_morph_is_refused() {
        assert!(read(&build_morph(*b"MOP ", false)).is_err());
        assert!(read(&build_morph(*b"MORP", false)[..16]).is_err());
        let other = build_morph(*b"WND ", false);
        let file = gff4::File::parse(&other).unwrap();
        assert!(from_file(&file).is_none());
    }
}
