use super::*;
use crate::gff4::LIST;
use crate::gff4::test_file::{F32, Gff4, S32, STRING, STRUCT_REFS, VECTOR4};
use crate::morph;

fn build_preset(file_type: [u8; 4]) -> Vec<u8> {
    let mut b = Gff4::new(file_type, *b"V1.0");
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

    let root = b.add_unset(t_mop);
    b.string(root, NAME, "hm_cps_p01");
    b.string_list(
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
    b.string_list(root, TINTS, &["t1_skn_001", "", "t1_eye_001"]);

    let m1 = b.add_unset(t_mod);
    b.string(m1, MODEL_NAME, "UH_NOS_30a_0");
    b.f32(m1, MODEL_VALUE, 0.5);
    b.structs(root, MODELS, &[m1]);

    let v1 = b.add_unset(t_val);
    b.string(v1, NODE_NAME, "FaceM1");
    b.string(v1, PARAM_NAME, "g_vFacialHairWeights");
    b.i32(v1, PARAM_INDEX, 5);
    b.f32(v1, PARAM_VALUE, 0.75);
    b.structs(root, VALUES, &[v1]);

    let vec1 = b.add_unset(t_vec);
    b.string(vec1, NODE_NAME, "HairM1");
    b.string(vec1, PARAM_NAME, "mml_vTintMaskColours");
    b.i32(vec1, PARAM_INDEX, 1);
    b.floats(vec1, PARAM_VECTOR, &[0.1, 0.2, 0.3, 0.4]);
    b.structs(root, VECTORS, &[vec1]);

    let tex1 = b.add_unset(t_tex);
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

/// `compose_head` shall blend part mesh vertices by vanilla's adjacent-duplicate position alignment
/// (`ObjectNodeMeshBlueprint::ApplyMorph` 0x0057D940), accumulate bone translations under `headBase`
/// (`ObjectNodeBlueprint::ApplyMorph` 0x00572290), and assemble material vectors, scalar components, floats, and
/// textures onto their nodes.
#[test]
fn compose_head_blends_vertices_bones_and_materials() {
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
            // Base target (included directly with its own weight, matching vanilla).
            ModelWeight {
                model: "UH_UHM_BASa_0".to_owned(),
                weight: -0.5,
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
            // Negative index ignored for vectors.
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
            // Negative index writes a scalar float parameter (Morph::ApplyMaterialParameters 0x00570B30).
            MaterialValue {
                node: "HairM1".to_owned(),
                parameter: "mml_fAgeBlendWeight".to_owned(),
                index: -1,
                value: 0.5,
            },
        ],
        textures: vec![Texture {
            node: "FaceM1".to_owned(),
            parameter: "mml_tDiffuse".to_owned(),
            texture: "uh_hed_masa_0d".to_owned(),
        }],
    };

    let head = compose_head(&preset, |name| match name {
        // Face part: 3 vertices with 2 unique positions (v0 and v1 repeat at a seam); plus a bone under headBase.
        "HM_UHM_BASa_0" => Some(MorphModel {
            nodes: vec![
                MorphNode {
                    name: "headBase".to_owned(),
                    translation: [0.0, 0.0, 1.0],
                    is_bone: true,
                    under_head_base: false,
                    vertices: Vec::new(),
                },
                MorphNode {
                    name: "f_EyeL".to_owned(),
                    translation: [0.03, 0.05, 0.01],
                    is_bone: true,
                    under_head_base: true,
                    vertices: Vec::new(),
                },
                MorphNode {
                    name: "FaceM1".to_owned(),
                    vertices: vec![[0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0], [10.0, 0.0, 0.0, 1.0]],
                    ..MorphNode::default()
                },
            ],
        }),
        // Target with no seam duplicate on v0 (2 vertices, 2 unique positions): still aligns cleanly with 3-vert base.
        "UH_UHM_BASa_0" => Some(MorphModel {
            nodes: vec![
                MorphNode {
                    name: "f_EyeL".to_owned(),
                    translation: [0.03, 0.05, 0.01],
                    is_bone: true,
                    under_head_base: true,
                    vertices: Vec::new(),
                },
                MorphNode {
                    name: "FaceM1".to_owned(),
                    vertices: vec![[0.1, 0.0, 0.0, 1.0], [10.1, 0.0, 0.0, 1.0]],
                    ..MorphNode::default()
                },
            ],
        }),
        // Target with extra seam duplicate on v1 (3 vertices, 2 unique positions) and a moved f_EyeL bone.
        "UH_NOS_30a_0" => Some(MorphModel {
            nodes: vec![
                MorphNode {
                    name: "f_EyeL".to_owned(),
                    translation: [0.05, 0.07, 0.01],
                    is_bone: true,
                    under_head_base: true,
                    vertices: Vec::new(),
                },
                MorphNode {
                    name: "FaceM1".to_owned(),
                    vertices: vec![[2.1, 0.0, 0.0, 1.0], [10.1, 4.0, 0.0, 1.0], [10.1, 4.0, 0.0, 1.0]],
                    ..MorphNode::default()
                },
            ],
        }),
        // Eyes part: 3 vertices with 2 unique positions (v0 and v1 repeat at a seam).
        "HM_UEM_BASa_0" => Some(MorphModel {
            nodes: vec![MorphNode {
                name: "EyesM1".to_owned(),
                vertices: vec![[1.0, 2.0, 3.0, 1.0], [1.0, 2.0, 3.0, 1.0], [-1.0, 2.0, 3.0, 1.0]],
                ..MorphNode::default()
            }],
        }),
        // Eyes target: 2 vertices (2 unique positions) -> aligns with all 3 base vertices including seam pair.
        "UE_EYE_01a_0" => Some(MorphModel {
            nodes: vec![MorphNode {
                name: "EyesM1".to_owned(),
                vertices: vec![[2.0, 5.0, 3.0, 1.0], [-2.0, 5.0, 3.0, 1.0]],
                ..MorphNode::default()
            }],
        }),
        _ => None,
    });

    assert_eq!(head.name, "test_head");
    assert_eq!(head.parts, preset.parts);
    assert_eq!(head.tints, preset.tints);

    let node = |name: &str| head.nodes.iter().find(|n| n.name == name).expect(name);

    // FaceM1:
    // v0, v1 (seam pair): [0,0,0] - 0.5*([0.1,0,0]-[0,0,0]) + 0.5*([2.1,0,0]-[0,0,0]) = [1, 0, 0, 1]
    // v2:                 [10,0,0] - 0.5*([10.1,0,0]-[10,0,0]) + 0.5*([10.1,4,0]-[10,0,0]) = [10, 2, 0, 1]
    let face = node("FaceM1");
    let expected = [[1.0_f32, 0.0, 0.0, 1.0], [1.0, 0.0, 0.0, 1.0], [10.0, 2.0, 0.0, 1.0]];
    assert_eq!(face.places.len(), expected.len());
    for (got, want) in face.places.iter().zip(&expected) {
        for (g, w) in got.iter().zip(want) {
            assert!((g - w).abs() < 1e-6, "got {got:?}, expected {want:?}");
        }
    }

    // EyesM1: moved by 1.0 * (target - base) across both seam copies and the second unique vertex.
    assert_eq!(
        node("EyesM1").places,
        [[2.0, 5.0, 3.0, 1.0], [2.0, 5.0, 3.0, 1.0], [-2.0, 5.0, 3.0, 1.0]]
    );

    // f_EyeL bone under headBase: 0.5 * ([0.05,0.07,0.01] - [0.03,0.05,0.01]) = [0.01, 0.01, 0.0].
    let eye_bone = node("f_EyeL");
    for (g, w) in eye_bone.position.iter().zip([0.01_f32, 0.01, 0.0]) {
        assert!((g - w).abs() < 1e-6, "got {g}, expected {w}");
    }
    // headBase itself is NOT morphed (`apply == false`).
    assert!(head.nodes.iter().all(|n| n.name != "headBase"));

    // Materials on FaceM1: vector 0 zero-padded, vector 1 has component 2 overwritten to 99.0.
    assert_eq!(
        face.vectors,
        [morph::VectorParameter {
            name: "mml_vTintMaskColours".to_owned(),
            values: vec![[0.0; 4], [1.0, 2.0, 99.0, 4.0]],
        }]
    );
    assert_eq!(
        face.textures,
        [morph::TextureParameter {
            name: "mml_tDiffuse".to_owned(),
            texture: "uh_hed_masa_0d".to_owned(),
        }]
    );
    // Materials on HairM1: index 5 -> vector 1, component 1; index -1 -> scalar float parameter.
    let hair = node("HairM1");
    assert_eq!(
        hair.vectors,
        [morph::VectorParameter {
            name: "g_vFacialHairWeights".to_owned(),
            values: vec![[0.0; 4], [0.0, 1.0, 0.0, 0.0]],
        }]
    );
    assert_eq!(
        hair.floats,
        [morph::FloatParameter {
            name: "mml_fAgeBlendWeight".to_owned(),
            value: 0.5,
        }]
    );
}

/// Targets whose unique position count does not match the base mesh node are ignored
/// (`ObjectNodeMeshBlueprint::ApplyMorph` 0x0057D940).
#[test]
fn target_with_mismatched_unique_vertex_count_is_skipped() {
    let preset = Preset {
        parts: vec!["HM_UEM_BASa_0".to_owned()],
        models: vec![ModelWeight {
            model: "BAD_TARGET".to_owned(),
            weight: 1.0,
        }],
        ..Preset::default()
    };
    let head = compose_head(&preset, |name| match name {
        "HM_UEM_BASa_0" => Some(MorphModel {
            nodes: vec![MorphNode {
                name: "EyesM1".to_owned(),
                vertices: vec![[0.0, 0.0, 0.0, 1.0], [1.0, 0.0, 0.0, 1.0]],
                ..MorphNode::default()
            }],
        }),
        "BAD_TARGET" => Some(MorphModel {
            nodes: vec![MorphNode {
                name: "EyesM1".to_owned(),
                vertices: vec![[9.0, 9.0, 9.0, 1.0]],
                ..MorphNode::default()
            }],
        }),
        _ => None,
    });
    assert!(head.nodes.iter().all(|n| n.places.is_empty()));
}
