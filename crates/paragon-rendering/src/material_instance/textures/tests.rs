use super::*;

/// The texture manager's missing name, as a test gives it.
const MISSING: &str = "default_missing";

/// The requests `AddTextureRequest` makes of (name, resource) pairs while rendering, with "missing" as the missing
/// texture.
fn declared(pairs: &[(&str, &str)]) -> Vec<TextureRequest> {
    let mut requests = Vec::new();
    for (name, resource) in pairs {
        add_texture_request(&mut requests, name, resource, true, "missing");
    }
    requests
}

fn request(name: &str, resource: &str, rendering: bool) -> TextureRequest {
    let mut requests = Vec::new();
    add_texture_request(&mut requests, name, resource, rendering, MISSING);
    assert_eq!(requests.len(), 1);
    requests.remove(0)
}

/// 0x00500F8A: one record a call, pushed at the back.
#[test]
fn each_call_appends_one_request_after_those_there() {
    let requests = declared(&[("first", "a.dds"), ("second", "b.dds"), ("first", "c.dds")]);
    let bases: Vec<&str> = requests.iter().map(|r| r.base.as_str()).collect();
    assert_eq!(bases, ["a", "b", "c"]);
}

/// 0x00500E52: the record's slot is the name given.
#[test]
fn the_request_keeps_its_parameter_name_as_given() {
    assert_eq!(request("mml_tLightmap", "LM.dds", true).name, "mml_tLightmap");
    assert_eq!(request("lightmap", "x.dds", true).name, "lightmap");
}

#[test]
fn add_texture_request_cuts_the_resource() {
    for (resource, rendering, base, extension) in [
        // 0x00500EFF, 0x00500F21, 0x00500F53: cut at the first '.', the dot going with the extension, case kept.
        ("LM.dds", true, "LM", ".dds"),
        ("a.b.dds", true, "a", ".b.dds"),
        (".dds", true, "", ".dds"),
        // 0x00500F09: no '.' and the whole resource is the base.
        ("Texture", true, "Texture", ""),
        // The substitute does not change the cut: an lm.dds request still has its base and extension as written,
        // which `ApplyDeclaredTextures` (0x004F63CE) joins about the variant.
        ("Lm.DDS", false, "Lm", ".DDS"),
    ] {
        let request = request("n", resource, rendering);
        assert_eq!(
            (request.base.as_str(), request.extension.as_str()),
            (base, extension),
            "{resource}"
        );
    }
}

#[test]
fn add_texture_request_substitutes_lm_dds_alone() {
    for (resource, rendering, substitute) in [
        // 0x00500E62 to 0x00500EBA: lm.dds in any case, while the game renders, is substituted by the missing
        // texture.
        ("lm.dds", true, Some(MISSING)),
        ("LM.dds", true, Some(MISSING)),
        ("Lm.DDS", true, Some(MISSING)),
        // 0x00500EC1: not rendering, the substitute is Default_Black.
        ("lm.dds", false, Some("Default_Black")),
        ("LM.dds", false, Some("Default_Black")),
    ] {
        assert_eq!(
            request("n", resource, rendering).substitute.as_deref(),
            substitute,
            "{resource}"
        );
    }
    // 0x00500E90: the whole lowercased name must be lm.dds, else +0x3C is not written.
    for resource in ["lm2.dds", "lm", "xlm.dds", "lm.dds.dds", "lm.tga", "", "diffuse.dds"] {
        for rendering in [true, false] {
            assert_eq!(request("n", resource, rendering).substitute, None, "{resource}");
        }
    }
}

/// `apply_declared_textures`' (parameter, texture) pairs, owned.
fn bound(requests: &[TextureRequest], infix: &str) -> Vec<(String, String)> {
    apply_declared_textures(requests, infix)
        .into_iter()
        .map(|(parameter, texture)| (parameter.to_owned(), texture))
        .collect()
}

fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected.iter().map(|&(p, t)| (p.to_owned(), t.to_owned())).collect()
}

/// ApplyDeclaredTextures 0x004F6310: with a variant, a declaration binds its base + the variant + its extension
/// (0x004F63CE to 0x004F63F1), for an lm.dds one too, and its resource's case is kept.
#[test]
fn apply_declared_textures_0x004f6310_binds_base_variant_extension() {
    let requests = declared(&[
        ("mml_tDiffuse", "Wall.tga"),
        ("mml_tLightmap", "LM.dds"),
        ("mml_tMask", "plain"),
    ]);
    assert_eq!(
        bound(&requests, "X"),
        pairs(&[
            ("mml_tDiffuse", "WallX.tga"),
            (LIGHTMAP_PARAMETER, "LMX.dds"),
            ("mml_tMask", "plainX")
        ])
    );
}

/// ApplyDeclaredTextures 0x004F6310: with the empty variant, a declaration binds its substitute (0x004F63F8). An
/// lm.dds one binds the missing texture while rendering, else DEFAULT_BLACK (`AddTextureRequest` 0x00500E98 to
/// 0x00500EC1).
#[test]
fn apply_declared_textures_0x004f6310_the_empty_variant_binds_the_substitute() {
    let rendering = declared(&[("mml_tLightmap", "LM.dds")]);
    assert_eq!(bound(&rendering, ""), pairs(&[(LIGHTMAP_PARAMETER, "missing")]));
    let mut not_rendering = Vec::new();
    add_texture_request(&mut not_rendering, "mml_tLightmap", "lm.DDS", false, "missing");
    assert_eq!(bound(&not_rendering, ""), pairs(&[(LIGHTMAP_PARAMETER, DEFAULT_BLACK)]));
}

/// ApplyDeclaredTextures 0x004F6310: a texture that comes out empty binds nothing (0x004F6417). A declaration with
/// no substitute binds nothing under the empty variant, though it binds under a variant.
#[test]
fn apply_declared_textures_0x004f6310_an_empty_texture_binds_nothing() {
    let requests = declared(&[("mml_tDiffuse", "Wall.tga")]);
    assert_eq!(apply_declared_textures(&requests, ""), vec![]);
    assert_eq!(apply_declared_textures(&requests, "X").len(), 1);
}

/// ApplyDeclaredTextures 0x004F6310: every declaration is visited in order (0x004F639D to 0x004F6485). One that
/// binds nothing does not stop those after it.
#[test]
fn apply_declared_textures_0x004f6310_visits_every_declaration_in_order() {
    let requests = declared(&[("a", "x.dds"), ("b", "LM.dds"), ("c", "y.dds"), ("d", "lm.dds")]);
    assert_eq!(bound(&requests, ""), pairs(&[("b", "missing"), ("d", "missing")]));
    let names: Vec<&str> = apply_declared_textures(&requests, "V")
        .into_iter()
        .map(|(p, _)| p)
        .collect();
    assert_eq!(names, ["a", "b", "c", "d"]);
    // No declarations: the loop is not entered (0x004F6393).
    assert_eq!(apply_declared_textures(&[], "V"), vec![]);
    assert_eq!(apply_declared_textures(&[], ""), vec![]);
}

#[test]
fn authored_pbr_with_stock_color_requires_the_explicit_static_orm() {
    let diffuse = Some("plaster");
    let files = ["plaster_pbr_orm.dds"];
    let standard = PbrTexturePair {
        base: "plaster_pbr_base.dds".to_owned(),
        orm: "plaster_pbr_orm.dds".to_owned(),
        uses_native_diffuse: false,
    };
    assert_eq!(
        super::pbr_texture_pair("plaster", diffuse, |name| files.contains(&name)),
        standard
    );

    let native = ["plaster_pbr_native_orm.dds", "plaster_pbr_base.dds"];
    assert_eq!(
        super::pbr_texture_pair("plaster", diffuse, |name| native.contains(&name)),
        PbrTexturePair {
            base: "plaster.dds".to_owned(),
            orm: "plaster_pbr_native_orm.dds".to_owned(),
            uses_native_diffuse: true,
        }
    );
    assert_eq!(
        super::pbr_texture_pair("plaster", None, |name| native.contains(&name)),
        standard
    );

    assert_eq!(
        super::pbr_texture_pair("plaster", diffuse, |name| native.contains(&name)
            || files.contains(&name)),
        standard
    );
}

#[test]
fn pbr_normals_name_the_stock_normal_first_in_each_layout() {
    use super::NormalLayout::{Dao, DirectX, OpenGl};
    let named = |names: [&str; 3]| {
        let [dao, gl, dx] = names.map(str::to_owned);
        [(dao, Dao), (gl, OpenGl), (dx, DirectX)]
    };
    let own = named([
        "fci_ewood1_d_pbr_normal.dds",
        "fci_ewood1_d_pbr_normalgl.dds",
        "fci_ewood1_d_pbr_normaldx.dds",
    ]);
    assert_eq!(
        super::pbr_normals("fci_ewood1_d", Some("FCI_IWOOD1S_N.DDS")),
        [
            named([
                "fci_ewood1_d_pbr_normal_fci_iwood1s_n.dds",
                "fci_ewood1_d_pbr_normalgl_fci_iwood1s_n.dds",
                "fci_ewood1_d_pbr_normaldx_fci_iwood1s_n.dds",
            ]),
            own.clone()
        ]
    );
    for stock in [Some("../incorrect.dds"), None] {
        assert_eq!(super::pbr_normals("fci_ewood1_d", stock), std::slice::from_ref(&own));
    }
}

#[test]
fn pbr_files_are_named_after_the_diffuse_texture() {
    for (key, diffuse) in [
        ("pm_arm_hvye", "pm_arm_hvye_0d.dds"),
        ("pm_arm_hvye_l2", "pm_arm_hvye_0dl2.dds"),
        ("pm_arm_hvye_l3.mao", "pm_arm_hvye_0dl3.dds"),
    ] {
        assert_eq!(super::pbr_stem(key, diffuse), "pm_arm_hvye_0d");
    }
    // The Sentinel's material and texture have different names.
    assert_eq!(super::pbr_stem("arm_masg_l2", "pn_arm_mash_0dl2.dds"), "pn_arm_mash_0d");
    // A lower model on the full texture, and a full model whose texture's name only looks like a copy's.
    assert_eq!(super::pbr_stem("wall_l2", "wall_d.dds"), "wall_d");
    assert_eq!(super::pbr_stem("wall", "wall_dl2"), "wall_dl2");
}
