use super::*;
use crate::gff4::{LIST, NULL};
use crate::level::test_file::{F32, Gff4, S32, STRING, STRUCT_REFS, VECTOR4};
use crate::morph;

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
