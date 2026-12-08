use super::fields::*;
use super::*;
use crate::gff4::GENERIC;
use crate::mesh::tests::{F32, GENERIC_REFS, Gff, STRING, U8, U32, VECTOR4};

#[test]
fn row_model_for_chooses_nearest_and_scales() {
    let row = Row {
        sizes: vec![
            SizedModel {
                model: "fx_s".into(),
                size: 1.0,
            },
            SizedModel {
                model: "fx_m".into(),
                size: 2.0,
            },
            SizedModel {
                model: "fx_l".into(),
                size: 4.0,
            },
        ],
        tree: "fx_tree".into(),
        ..Row::default()
    };
    assert_eq!(row.tree_file(), "fx_tree.anb");
    // Tie at 1.5 picks the smaller (fx_s).
    let tie = row.model_for(1.5).expect("tie");
    assert_eq!(tie.model.file(), "fx_s.mmh");
    assert_eq!(tie.scale, 1.5);
    // 1.6 is closer to 2.0 -> fx_m.
    let mid = row.model_for(1.6).expect("mid");
    assert_eq!(mid.model.model, "fx_m");
    assert_eq!(mid.scale, 1.6 / 2.0);
    // Past last picks last.
    let big = row.model_for(6.0).expect("big");
    assert_eq!(big.model.model, "fx_l");
    assert_eq!(big.scale, 1.5);
    // Zero owner size picks first with scale 1.
    let zero = row.model_for(0.0).expect("zero");
    assert_eq!(zero.model.model, "fx_s");
    assert_eq!(zero.scale, 1.0);
}

#[test]
fn reads_emitter_light_remote_material_and_exports() {
    let mut g = Gff::new(*b"MMH ");
    let root_t = g.template(
        *b"mmh ",
        &[
            (MMH_NAME, STRING, 0),
            (6005, STRING, 0), // MODEL_MESH_FILE
            (PRESIMULATE_TIME, F32, 0),
            (TOTAL_EXPORTS, U32, 0),
            (REMOTE_DECAL, STRING, 0),
            (REMOTE_ALPHA, F32, 0),
            (REMOTE_TINT, VECTOR4, 0),
            (CHILDREN, GENERIC, GENERIC_REFS),
        ],
    );
    let nemt_t = g.template(
        *b"nemt",
        &[
            (MMH_NAME, STRING, 0),
            (MATERIAL_OBJECT, STRING, 0),
            (BIRTH_RATE, F32, 0),
            (EMIT_TYPE, U8, 0),
            (CHILDREN, GENERIC, GENERIC_REFS),
        ],
    );
    let nplt_t = g.template(
        *b"nplt",
        &[
            (MMH_NAME, STRING, 0),
            (LIGHT_COLOUR, VECTOR4, 0),
            (LIGHT_RADIUS, F32, 0),
            (CHILDREN, GENERIC, GENERIC_REFS),
        ],
    );
    let xprt_t = g.template(
        *b"xprt",
        &[
            (6052, STRING, 0), // EXPORT_NAME
            (6053, U32, 0),    // EXPORT_CONTROLLER_TYPE
            (6238, U32, 0),    // EXPORT_VARIABLE_TYPE
            (6274, U32, 0),    // EXPORT_CONTROLLER_INDEX
        ],
    );

    let root = g.add(root_t);
    let emit = g.add(nemt_t);
    let child_light = g.add(nplt_t);
    let light = g.add(nplt_t);
    let xprt = g.add(xprt_t);

    g.string(root, MMH_NAME, "fxc_wisp_c");
    g.string(root, 6005, "");
    g.f32s(root, PRESIMULATE_TIME, &[1.5]);
    g.u32(root, TOTAL_EXPORTS, 1);
    g.string(root, REMOTE_DECAL, "White.dds");
    g.f32s(root, REMOTE_ALPHA, &[0.5]);
    g.f32s(root, REMOTE_TINT, &[0.2, 0.4, 0.6, 1.0]);
    g.generic_refs(root, CHILDREN, &[emit, light]);

    g.string(emit, MMH_NAME, "Glow");
    g.string(emit, MATERIAL_OBJECT, "fx_glow");
    g.f32s(emit, BIRTH_RATE, &[7.0]);
    g.put(emit, EMIT_TYPE, &[1]);
    g.generic_refs(emit, CHILDREN, &[xprt, child_light]);

    g.string(xprt, 6052, "Glow_BirthRate");
    g.u32(xprt, 6053, 1);
    g.u32(xprt, 6238, 8); // BirthRate
    g.u32(xprt, 6274, 0);

    g.string(child_light, MMH_NAME, "ChildLight");
    g.f32s(child_light, LIGHT_RADIUS, &[3.0]);
    g.generic_refs(child_light, CHILDREN, &[]);

    g.string(light, MMH_NAME, "PointLight");
    g.f32s(light, LIGHT_COLOUR, &[0.6, 1.4, 2.0, 1.0]);
    g.f32s(light, LIGHT_RADIUS, &[5.0]);
    g.generic_refs(light, CHILDREN, &[]);

    let effect = read(&g.bytes()).expect("effect");
    assert_eq!(effect.name, "fxc_wisp_c");
    assert_eq!(effect.presimulate_time, 1.5);
    assert_eq!(effect.total_exports, 1);
    assert_eq!(effect.items.len(), 3);
    assert_eq!(effect.items[1].node.name, "ChildLight");
    assert_eq!(effect.items[1].node.parent, Some(0));
    assert_eq!(effect.items[1].light.as_ref().unwrap().radius, 3.0);
    let rm = effect.remote_material.as_ref().expect("remote material");
    assert_eq!(rm.decal, "White.dds");
    assert_eq!(rm.fresnel_falloff, 1.0);
    assert_eq!(rm.alpha, 0.5);
    assert_eq!(rm.tint, [0.2, 0.4, 0.6, 1.0]);

    let glow = effect.find("glow").expect("glow emitter");
    let e = glow.emitter.as_ref().expect("emitter");
    assert_eq!(e.material, "fx_glow");
    assert_eq!(e.birth_rate, 7.0);
    assert_eq!(e.kind, 1);
    assert_eq!(e.age_map_colour_multiplier, [1.0; 4]);
    assert_eq!(e.age_map_scale_x_multiplier, 1.0);

    let driven = effect.drives("GLOW_BIRTHRATE").expect("driven");
    assert_eq!(driven.item, 0);
    assert_eq!(driven.parameter, Parameter::BirthRate);

    let pl = effect.find("pointlight").expect("light").light.expect("light data");
    assert_eq!(pl.colour, [0.6, 1.4, 2.0, 1.0]);
    assert_eq!(pl.radius, 5.0);
}
