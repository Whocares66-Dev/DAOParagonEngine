use super::*;
use crate::lights::manager::{LightsChoice, RENDERABLE_MESH, choice_for};

/// 0x004F6660: each category name gives its own bit, transparent the lowest and LowLOD 1 << 37, the last six in the
/// high word (EDX).
#[test]
fn each_material_category_gives_its_bit() {
    let expected: [&str; 38] = [
        "transparent",
        "additive",
        "opaque",
        "punchthrough",
        "debug",
        "primitive",
        "emitter",
        "vista",
        "Occluder",
        "terrain",
        "character",
        "shadowreceiver",
        "cloth",
        "speedtree",
        "static1",
        "static2",
        "static3",
        "static0",
        "eye",
        "hair",
        "weapon",
        "sky",
        "tooloverlay",
        "3dgui",
        "face",
        "closeup",
        "2dgui",
        "distortion",
        "prop",
        "emittergroup",
        "MultipassHair",
        "Black",
        "distortion_diffuse",
        "emittersplat",
        "water",
        "transparent_body",
        "StaticBlendFlat",
        "LowLOD",
    ];
    for (i, name) in expected.iter().enumerate() {
        assert_eq!(parse_material_category(name), 1u64 << i, "{name}");
    }
    assert_eq!(parse_material_category("Black"), 0x8000_0000);
    assert_eq!(parse_material_category("distortion_diffuse"), 0x1_0000_0000);
    assert_eq!(parse_material_category("LowLOD"), 0x20_0000_0000);
}

/// `_wcsicmp`: a category's name is matched whatever its case.
#[test]
fn material_category_ignores_case() {
    assert_eq!(parse_material_category("OPAQUE"), 4);
    assert_eq!(parse_material_category("Opaque"), 4);
    assert_eq!(parse_material_category("occluder"), 0x100);
    assert_eq!(parse_material_category("lowlod"), 1 << 37);
    assert_eq!(parse_material_categories("ShadowReceiver"), 0x800);
    assert_eq!(parse_material_categories("TERRAIN, multipasshair"), 0x200 | 0x4000_0000);
    // Only A to Z fold: the Kelvin sign is not a k.
    assert_eq!(parse_material_category("s\u{212A}y"), 0);
}

/// 0x004F6A51: a name that is no category gives 0; a name is matched whole, a separator in it included.
#[test]
fn unknown_category_gives_nothing() {
    assert_eq!(parse_material_category("glass"), 0);
    assert_eq!(parse_material_category(""), 0);
    assert_eq!(parse_material_category("opaque "), 0);
}

#[test]
fn parse_material_categories_0x004f6b40() {
    for (list, categories) in [
        // 0x004F6BA4 to 0x004F6BA6: every name's bits are or'd, the high word's (EDX) with the low's (EAX); the
        // whole table in one list gives all 38 bits.
        ("opaque,terrain", 4 | 0x200),
        ("Black, LowLOD, transparent", 0x8000_0000 | (1 << 37) | 1),
        ("water,StaticBlendFlat", (1 << 34) | (1 << 36)),
        // `wcstok` with ", ": a comma, a space, or any mix of the two ends a name; nothing else does.
        ("opaque terrain", 4 | 0x200),
        ("opaque, terrain sky,eye", 4 | 0x200 | 0x20_0000 | 0x4_0000),
        ("opaque;terrain", 0),
        ("opaque\tterrain", 0),
        // `wcstok` skips runs of separators and the ones at a list's ends: they give no name, and an empty list or
        // one of separators only gives 0 (0x004F6B95).
        ("", 0),
        (" , ,, ", 0),
        (" ,opaque ,  ,water, ", 4 | (1 << 34)),
        (",,opaque", 4),
        ("opaque  ", 4),
        // A name that is no category adds nothing; the names around it still count.
        ("opaque, glass, hair", 4 | 0x80000),
        ("opaque-hair", 0),
        // A category named twice gives its bit once.
        ("opaque, OPAQUE, opaque", 4),
    ] {
        assert_eq!(parse_material_categories(list), categories, "{list:?}");
    }
    let all = MATERIAL_CATEGORIES.map(|(name, _)| name).join(", ");
    assert_eq!(parse_material_categories(&all), (1 << 38) - 1);
}

/// `create_material_instance`'s flags as (object, node).
fn instance(categories: u64, has_pssm: bool, node: u32) -> (u32, u32) {
    let flags = create_material_instance(categories, has_pssm, node);
    (flags.object, flags.node)
}

#[test]
fn each_category_flags_its_object() {
    for (categories, node, flags) in [
        // 0x0055A1C3..0x0055A1EA: a terrain semantic flags its object 0x400 and leaves the node as it was.
        (parse_material_category("terrain"), 0x21, (0x400, 0x21)),
        // 0x0055A1F7..0x0055A21E: water's bit is in the high dword (EDX, 1 << 34), and gives the object 0x40000.
        (1 << 34, 0, (0x4_0000, 0)),
        // 0x0055A22B..0x0055A252: a vista semantic flags its object 0x800.
        (parse_material_categories("Opaque, Vista"), 0, (0x800, 0)),
        // 0x0055A25F..0x0055A29D: a character semantic flags its object 0x100 and ORs 0x4000 into the node, its
        // other bits kept; the node bit is what the light manager lights as a figure.
        (parse_material_category("character"), 0x201, (0x100, 0x201 | 0x4000)),
        // 0x0055A2B3..0x0055A2DA: a prop semantic (1 << 28) flags its object 0x10000, which the light manager reads
        // as a prop.
        (1 << 28, 0, (0x1_0000, 0)),
    ] {
        assert_eq!(instance(categories, false, node), flags, "{categories:#x}");
    }
    assert_eq!(
        [
            OBJECT_TERRAIN,
            OBJECT_WATER,
            OBJECT_VISTA,
            OBJECT_CHARACTER,
            NODE_CHARACTER,
            OBJECT_PROP
        ],
        [0x400, 0x4_0000, 0x800, 0x100, 0x4000, 0x1_0000]
    );
    let (object, node) = instance(parse_material_category("character"), false, 0x201);
    assert_eq!(choice_for(RENDERABLE_MESH, node, object), Some(LightsChoice::Figure));
    let (object, node) = instance(1 << 28, false, 0);
    assert_eq!(
        choice_for(RENDERABLE_MESH, node, object),
        Some(LightsChoice::Level { prop: true })
    );
}

/// Each of the five tests is its own: several categories set every flag that applies; other categories, and an
/// instance with no semantic (0, 0x004F2510), set none.
#[test]
fn categories_set_their_flags_each_and_others_none() {
    let all = parse_material_categories("terrain water vista character prop");
    let objects = OBJECT_TERRAIN | OBJECT_WATER | OBJECT_VISTA | OBJECT_CHARACTER | OBJECT_PROP;
    assert_eq!(instance(all, false, 0), (objects, NODE_CHARACTER));
    let others = parse_material_categories("opaque, static1, distortion_diffuse, transparent, sky");
    assert_eq!(instance(others, false, 0x7), (0, 0x7));
    assert_eq!(create_material_instance(0, false, 0), MeshInstanceFlags::default());
}

/// 0x0055A320..0x0055A330: a material with a PSSM semantic clears the node's 0x20000 after the categories, the
/// other bits kept; without one the node keeps it.
#[test]
fn a_pssm_semantic_clears_the_node_bit() {
    assert_eq!(NODE_NO_PSSM, 0x2_0000);
    let node = NODE_NO_PSSM | 0x5;
    assert_eq!(instance(0, true, node), (0, 0x5));
    assert_eq!(instance(0, false, node), (0, node));
    let character = parse_material_category("character");
    assert_eq!(
        instance(character, true, node),
        (OBJECT_CHARACTER, 0x5 | NODE_CHARACTER)
    );
}

/// 0x0055A2DC..0x0055A30C, 0x00503140: the "PSSM" semantic is found among all the material's semantics by its name
/// with the case ignored; another name, or no semantic, finds none.
#[test]
fn the_pssm_semantic_is_found_by_name_in_any_case() {
    assert_eq!(PSSM_SEMANTIC, "PSSM");
    assert!(has_pssm_semantic(["Default", "PSSM"]));
    assert!(has_pssm_semantic(["pssm", "Default"]));
    assert!(has_pssm_semantic(["Wireframe", "Pssm", "Blend"]));
    assert!(!has_pssm_semantic(["Default", "PSSMSkin", "PSS"]));
    assert!(!has_pssm_semantic([]));
    let node = create_material_instance(0, has_pssm_semantic(["Default", "pSSm"]), NODE_NO_PSSM | 0x1).node;
    assert_eq!(node, 0x1);
}

/// The level loader's prop test: a pass's RenderClass parsed is the semantic's categories, and only one naming prop
/// flags the model's object; prop.mat's class does, DistortionMaskDiffuse.mat's Distortion_Diffuse does not.
#[test]
fn only_a_render_class_naming_prop_flags_the_object_prop() {
    let flags = |class: &str| create_material_instance(parse_material_categories(class), false, 0).object;
    assert_ne!(flags("Opaque, Prop") & OBJECT_PROP, 0);
    assert_ne!(flags("PunchThrough,prop") & OBJECT_PROP, 0);
    assert_eq!(flags("Distortion_Diffuse") & OBJECT_PROP, 0);
    assert_eq!(flags("Opaque,Static1") & OBJECT_PROP, 0);
}
