use super::fields::*;
use super::*;
use crate::gff4::GENERIC;
use crate::gff4::test_file::{F32, GENERIC_REFS, Gff4, STRING, U8, U32, VECTOR4};

#[test]
fn reads_emitter_light_remote_material_and_exports() {
    let mut g = Gff4::new(*b"MMH ", *b"V0.1");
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
    g.floats(root, PRESIMULATE_TIME, &[1.5]);
    g.u32(root, TOTAL_EXPORTS, 1);
    g.string(root, REMOTE_DECAL, "White.dds");
    g.floats(root, REMOTE_ALPHA, &[0.5]);
    g.floats(root, REMOTE_TINT, &[0.2, 0.4, 0.6, 1.0]);
    g.generic_structs(root, CHILDREN, &[emit, light]);

    g.string(emit, MMH_NAME, "Glow");
    g.string(emit, MATERIAL_OBJECT, "fx_glow");
    g.floats(emit, BIRTH_RATE, &[7.0]);
    g.put(emit, EMIT_TYPE, &[1]);
    g.generic_structs(emit, CHILDREN, &[xprt, child_light]);

    g.string(xprt, 6052, "Glow_BirthRate");
    g.u32(xprt, 6053, 1);
    g.u32(xprt, 6238, 8); // BirthRate
    g.u32(xprt, 6274, 0);

    g.string(child_light, MMH_NAME, "ChildLight");
    g.floats(child_light, LIGHT_RADIUS, &[3.0]);
    g.generic_structs(child_light, CHILDREN, &[]);

    g.string(light, MMH_NAME, "PointLight");
    g.floats(light, LIGHT_COLOUR, &[0.6, 1.4, 2.0, 1.0]);
    g.floats(light, LIGHT_RADIUS, &[5.0]);
    g.generic_structs(light, CHILDREN, &[]);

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

    let glow = &effect.items[0];
    assert_eq!(glow.node.name, "Glow");
    let e = glow.emitter.as_ref().expect("emitter");
    assert_eq!(e.material, "fx_glow");
    assert_eq!(e.birth_rate, 7.0);
    assert_eq!(e.kind, 1);
    assert_eq!(e.age_map_colour_multiplier, [1.0; 4]);
    assert_eq!(e.age_map_scale_x_multiplier, 1.0);

    let export = &glow.node.exports[0];
    assert_eq!((export.name.as_str(), export.variable_type), ("Glow_BirthRate", 8));

    let point = &effect.items[2];
    assert_eq!(point.node.name, "PointLight");
    let pl = point.light.expect("light data");
    assert_eq!(pl.colour, [0.6, 1.4, 2.0, 1.0]);
    assert_eq!(pl.radius, 5.0);
}
