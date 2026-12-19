//! Linear HDR frame-space colour decoding for DAO's authored gamma-encoded values.
//!
//! The scene camera renders into Bevy's `Rgba16Float` linear HDR target using a pure power-law
//! `WORKING_GAMMA = 2.2` working transfer so `albedo * lightmap` stays scale-invariant into deep
//! shadows (`(a^2.2 * L^2.2)^(1/2.2) == a * L`, matching 2009 DX9 without IEC sRGB's 12.92 linear
//! toe crush) while retaining linear HDR headroom for bloom, DoF, GTAO, and AgX highlight roll-off.
//! DAO frame effects (`grade` / `highlight_shoulder`) convert to display IEC sRGB linear before
//! Bevy dithering, UI, display gamma, and swap-chain output.

use bevy::prelude::{Vec3, Vec4};

/// Pure power-law exponent used for DAO's working linear HDR space.
pub(crate) const WORKING_GAMMA: f32 = 2.2;

const MAX_FINITE_CHANNEL: f32 = 1.0e6;

/// Sanitizes an authored channel, replacing non-finite values with `0.0` and clamping huge
/// uninitialized toolset values (e.g. `oth000d`'s `mml_vSpecularColor[6].y = 1.95e35`) so
/// `0.0 * color` never produces `NaN` in shaders.
pub(crate) fn sanitize_authored_scalar(channel: f32) -> f32 {
    if !channel.is_finite() {
        0.0
    } else if channel == 0.0 {
        0.0_f32.copysign(channel)
    } else {
        channel.abs().min(MAX_FINITE_CHANNEL).copysign(channel)
    }
}

/// Sanitizes authored RGB channels while preserving sign and clamping non-finite or uninitialized
/// toolset values.
pub(crate) fn sanitize_authored_rgb(c: Vec3) -> Vec3 {
    c.map(sanitize_authored_scalar)
}

/// Sanitizes authored RGB channels while preserving alpha or any scalar packed in `w`.
pub(crate) fn sanitize_authored_rgba(rgba: Vec4) -> Vec4 {
    sanitize_authored_rgb(rgba.truncate()).extend(rgba.w)
}

/// Sanitizes an authored fog RGB colour, replacing non-finite values with `0.0` and clamping below
/// `0.0` (matching the non-negative clamp `linear_to_srgb_extended` applied before fog blending).
pub(crate) fn sanitize_fog_rgb(c: Vec3) -> Vec3 {
    sanitize_authored_rgb(c).max(Vec3::ZERO)
}

/// Precomputes the working-linear reciprocal divisor `1 / authored_to_linear_signed(safe(1 - rgb))`
/// for DAO's `tint_divide` (`colour / (1 - tint.rgb)` in authored γ=2.2 space).
pub(crate) fn tint_divide_rgb_factors(rgb: Vec3) -> Vec3 {
    rgb.map(|c| {
        let divisor_srgb = 1.0 - sanitize_authored_scalar(c);
        let safe_srgb = if divisor_srgb.abs() < 0.0001 {
            0.0001
        } else {
            divisor_srgb
        };
        1.0 / srgb_to_linear_scalar(safe_srgb)
    })
}

/// Precomputes the working-linear alpha factor `max(1 - alpha, 0)^WORKING_GAMMA` for DAO's
/// `tint_divide`.
pub(crate) fn tint_divide_alpha_factor(alpha: f32) -> f32 {
    let clean = sanitize_authored_scalar(alpha);
    srgb_to_linear_scalar((1.0 - clean).max(0.0))
}

/// Precomputes `(1 / safe_divisor_linear.rgb, kept_alpha_linear)` for `dao_common.wesl::tint_divide`.
pub(crate) fn tint_divide_factors(tint: Vec4) -> Vec4 {
    tint_divide_rgb_factors(tint.truncate()).extend(tint_divide_alpha_factor(tint.w))
}

/// Decodes a single authored gamma-encoded channel into pure `γ = 2.2` working linear light,
/// preserving sign and clamping non-finite or uninitialized toolset values so `0.0 * color`
/// never produces `NaN` in shaders.
pub(crate) fn srgb_to_linear_scalar(channel: f32) -> f32 {
    let clean = sanitize_authored_scalar(channel);
    if clean == 0.0 {
        clean
    } else {
        clean.abs().powf(WORKING_GAMMA).copysign(clean)
    }
}

/// Decodes authored gamma-encoded RGB channels into pure `γ = 2.2` working linear light.
/// Values above one retain their headroom while non-finite or uninitialized toolset values
/// (e.g. `oth000d`'s `mml_vSpecularColor[6].y = 1.95e35`) stay finite so `0.0 * color`
/// never produces `NaN` in shaders.
pub(crate) fn srgb_to_linear_rgb(c: Vec3) -> Vec3 {
    c.map(srgb_to_linear_scalar)
}

/// Converts an authored RGB light colour to working linear HDR while preserving exact authored
/// `R:G:B` chromaticity (`c * peak^(WORKING_GAMMA - 1)`).
///
/// For `peak == 1.0`, `chroma_preserving_linear(c) == c`, so warm orange firelight added linearly
/// to cool blue moonlight stays warm golden-orange without component-wise `^2.2` pink shift.
pub(crate) fn chroma_preserving_linear(rgb: Vec3) -> Vec3 {
    let clean = rgb.map(|c| if c.is_finite() { c } else { 0.0 });
    let peak = clean.abs().max_element();
    if peak <= 0.0 {
        Vec3::ZERO
    } else {
        clean * peak.powf(WORKING_GAMMA - 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_working(c: Vec3) -> Vec3 {
        c.map(|v| v.max(0.0).powf(1.0 / WORKING_GAMMA))
    }

    #[test]
    fn character_highlight_and_probe_mip_follow_dx9() {
        let shader = include_str!("shaders/dao_character.wesl");
        let body = crate::render::shader_fn_body(shader, "fragment");
        assert!(body.contains("srgb_to_linear_extended(authored_diffuse + authored_specular + emissive_authored)"));
        assert!(
            body.contains(
                "srgb_to_linear_extended(face_authored_diffuse + face_authored_specular + emissive_authored)"
            )
        );
        assert!(body.contains("let lod = (1.0 - authored_exponent / 255.0) * 9.0"));
        assert!(body.contains("dao_env_fresnel_boost(n, v, authored_exponent)"));
        assert!(body.contains("blinn_phong_light(n, v, l, mat_sun_color().rgb, direct_exponent)"));
        assert!(body.contains("let authored_exponent = mask.a * 255.0 + 1.0"));
        assert!(body.contains("let direct_exponent = dao_calmed_exponent(authored_exponent, n)"));

        // INV45-02 & INV45-05: Hair0 and Eye0 sum authored highlights before decoding, and Eye0 reads cornea normal from .rg.
        let eye_body = crate::render::shader_fn_body(shader, "eye");
        assert!(eye_body.contains("sample_specular(in.uv).rg * 2.0 - 1.0"));
        assert!(eye_body.contains("srgb_to_linear_extended(authored_diffuse + authored_specular)"));
        let hair_body = crate::render::shader_fn_body(shader, "hair");
        assert!(hair_body.contains("srgb_to_linear_extended(authored_diffuse + authored_specular)"));

        for (shader, variant) in [("armtnt", 0), ("notnt", 1), ("", 5)] {
            for lod in [1, 2] {
                let pixel = format!("ch{lod}{shader}.psh");
                assert_eq!(
                    paragon_core::rendering::material_instance::character_variant(&pixel),
                    Some(variant)
                );
            }
        }
        let diffuse = 0.3;
        let specular = 0.05;
        let combined = srgb_to_linear_scalar(diffuse + specular);
        assert!((combined.powf(WORKING_GAMMA.recip()) - diffuse - specular).abs() < 1e-6);
        assert!(combined > srgb_to_linear_scalar(diffuse) + srgb_to_linear_scalar(specular));
    }

    #[test]
    fn terrain_specular_and_probe_mip_follow_dx9() {
        let shader = include_str!("shaders/dao_terrain.wesl");
        let body = crate::render::shader_fn_body(shader, "fragment");
        assert!(body.contains("let authored_power = 255.0 * s.w + 1.0"));
        assert!(body.contains("let power = dao_calmed_exponent(authored_power, n)"));
        assert!(body.contains("let cube_lod = 9.0 * (1.0 - authored_power / 255.0)"));
        assert!(body.contains("let specular_authored = specular_in_authored * (s.rgb * albedo.a * detail.w * fade)"));
        assert!(body.contains("let colour_authored = fog_authored("));
        assert!(body.contains("max(diffuse_authored + specular_authored, vec3<f32>(0.0)),"));
        assert!(body.contains("let colour = srgb_to_linear_extended(colour_authored);"));

        // Lothering layer 6 rock (`s = 1`, `albedo.a = 0.116`, `specular_in_authored = 3.05`):
        // scaling in authored space matches DX9 instead of blowing out by `albedo.a / albedo.a^2.2` (~13x).
        let spec_in = 3.05_f32;
        let alpha = 0.116_f32;
        let authored_linear = srgb_to_linear_scalar(spec_in * alpha);
        let blown_out_linear = srgb_to_linear_scalar(spec_in) * alpha;
        assert!(blown_out_linear > 1.0);
        assert!(authored_linear < 0.15);
        assert!(blown_out_linear / authored_linear > 10.0);

        let sanitized = sanitize_authored_rgba(Vec4::new(1.95e35, f32::NAN, f32::INFINITY, 0.1));
        assert!(sanitized.is_finite());
        assert_eq!(sanitized, Vec4::new(MAX_FINITE_CHANNEL, 0.0, 0.0, 0.1));
    }

    #[test]
    fn srgb_decode_uses_pure_power_law_preserving_shadow_products_and_headroom() {
        assert_eq!(srgb_to_linear_rgb(Vec3::ZERO), Vec3::ZERO);
        assert_eq!(srgb_to_linear_rgb(Vec3::ONE), Vec3::ONE);
        let decoded = srgb_to_linear_rgb(Vec3::new(0.04045, 0.5, 1.5));
        let expected = Vec3::new(0.000_861_431_5, 0.217_637_64, 2.440_061_6);
        assert!(decoded.abs_diff_eq(expected, 5e-7), "{decoded}");

        // Pure γ=2.2 preserves albedo * lightmap identically down into deep shadows (no IEC toe crush).
        for value in [0.05_f32, 0.15, 0.20, 0.25, 0.50] {
            let a = Vec3::splat(value);
            let product = encode_working(srgb_to_linear_rgb(a) * srgb_to_linear_rgb(a));
            assert!(product.abs_diff_eq(a * a, 1e-6), "{value}: {product}");
        }
    }

    #[test]
    fn srgb_decode_keeps_extreme_and_non_finite_mao_values_finite() {
        let decoded = srgb_to_linear_rgb(Vec3::new(1.95e35, f32::NAN, f32::INFINITY));
        assert!(decoded.is_finite(), "{decoded}");
        assert_eq!(decoded.y, 0.0);
        assert_eq!(decoded.z, 0.0);
        assert_eq!(0.0 * decoded.x, 0.0);
    }

    #[test]
    fn srgb_decode_round_trips_through_the_working_transfer() {
        for srgb in [Vec3::new(0.0, 0.02, 0.041), Vec3::new(0.5, 1.0, 2.0)] {
            let encoded = encode_working(srgb_to_linear_rgb(srgb));
            assert!(encoded.abs_diff_eq(srgb, 5e-7), "{encoded}");
        }
    }

    #[test]
    fn perceptual_hdr_fog_matches_the_vanilla_blend_and_keeps_headroom() {
        let shader = include_str!("shaders/dao_common.wesl");
        let mix_target = crate::render::shader_fn_body(shader, "mix_toward_authored");
        assert!(
            mix_target.contains("srgb_to_linear_extended(mix(linear_to_srgb_extended(colour_lin), target_auth, t))")
        );
        let fog = crate::render::shader_fn_body(shader, "mix_hdr_fog");
        assert!(fog.contains("mix_toward_authored(colour, fog_auth, 1.0 - kept)"));
        let auth_fog = crate::render::shader_fn_body(shader, "fog_authored");
        assert!(auth_fog.contains("mix(fog.colour.rgb, max(colour_auth, vec3<f32>(0.0)), kept)"));
        assert!(!auth_fog.contains("pow(") && !auth_fog.contains("srgb_to_linear"));
    }

    #[test]
    fn remote_material_lerps_in_authored_space_to_match_dx9_and_preserve_hdr() {
        let shader = include_str!("shaders/dao_character.wesl");
        let blend = crate::render::shader_fn_body(shader, "remote_blend");
        assert!(blend.contains("RemoteBlend(decal.rgb * rmp0.rgb, w)"));
        let body = crate::render::shader_fn_body(shader, "remote");
        assert!(body.contains("mix_toward_authored(colour, blend.colour, blend.weight)"));
        let auth = crate::render::shader_fn_body(shader, "remote_authored");
        assert!(auth.contains("mix(colour_auth, blend.colour, blend.weight)"));
    }

    #[test]
    fn hdr_hair_decodes_both_authored_specular_intensities() {
        let shader = include_str!("shaders/dao_character.wesl");
        let hair = crate::render::shader_fn_body(shader, "hair");
        assert!(hair.contains("srgb_to_linear_extended(authored_diffuse + authored_specular)"));
        assert!(hair.contains("srgb_to_linear_extended(vec3<f32>(packed.a, hair_p.x, 0.0))"));
        let hair2 = crate::render::shader_fn_body(shader, "hair2");
        assert!(hair2.contains(
            "let authored_diffuse = max(lit_authored + probe_ambient_authored(n), vec3<f32>(0.0)) * colour_of_authored;"
        ));
        assert!(hair2.contains("var colour = srgb_to_linear_extended(authored_diffuse);"));
        assert!(!hair2.contains("hair_p.x") && !hair2.contains("mat_hair().x") && !hair2.contains("packed.a"));

        let highlight = srgb_to_linear_rgb(Vec3::new(0.4, 0.2, 0.1));
        let weights = srgb_to_linear_rgb(Vec3::new(0.5, 0.25, 0.0));
        let result = weights.x * (Vec3::splat(weights.y) + highlight);
        let expected = Vec3::new(0.039_299_8, 0.016_618_2, 0.011_681_9);
        assert!(result.abs_diff_eq(expected, 1e-5), "{result}");
        assert!(result.x > result.y && result.y > result.z);
        assert!(result.max_element() < (0.5 * (Vec3::splat(0.25) + highlight)).min_element());
    }

    #[test]
    fn tint_divide_factors_match_authored_gamma_divide_and_alpha() {
        assert_eq!(tint_divide_factors(Vec4::ZERO), Vec4::ONE);
        let tint = Vec4::new(0.5, 0.25, 1.0, 0.4);
        let factors = tint_divide_factors(tint);
        let expected_rgb = Vec3::new(
            1.0 / srgb_to_linear_scalar(0.5),
            1.0 / srgb_to_linear_scalar(0.75),
            1.0 / srgb_to_linear_scalar(0.0001),
        );
        assert!(factors.truncate().abs_diff_eq(expected_rgb, 1e-3), "{factors:?}");
        assert!((factors.w - srgb_to_linear_scalar(0.6)).abs() < 1e-6);
        // Oversaturated tint > 1.0 yields negative factor so shader `frame_colour` clamps to 0.
        assert!(tint_divide_rgb_factors(Vec3::splat(1.5)).x < 0.0);
        // Alpha >= 1.0 clamps kept factor to 0.
        assert_eq!(tint_divide_alpha_factor(1.2), 0.0);
    }

    #[test]
    fn inv49_and_inv45_shader_contracts_hold() {
        let common = include_str!("shaders/dao_common.wesl");
        assert!(!common.contains("fn iec_to_working_linear"));
        assert!(!common.contains("fn linear_to_authored_signed"));

        for (name, src) in [
            ("dao_character", include_str!("shaders/dao_character.wesl")),
            ("dao_static", include_str!("shaders/dao_static.wesl")),
            ("dao_terrain", include_str!("shaders/dao_terrain.wesl")),
            ("dao_tree", include_str!("shaders/dao_tree.wesl")),
            ("dao_vista", include_str!("shaders/dao_vista.wesl")),
            ("dao_water", include_str!("shaders/dao_water.wesl")),
            ("dao_flowing_water", include_str!("shaders/dao_flowing_water.wesl")),
            ("dao_lava", include_str!("shaders/dao_lava.wesl")),
            ("dao_sky", include_str!("shaders/dao_sky.wesl")),
            ("dao_clouds", include_str!("shaders/dao_clouds.wesl")),
            ("dao_vfx", include_str!("shaders/dao_vfx.wesl")),
            ("dao_vfx_mesh", include_str!("shaders/dao_vfx_mesh.wesl")),
        ] {
            assert!(
                !src.contains("iec_linear_to_srgb"),
                "{name} must not call iec_linear_to_srgb"
            );
            assert!(
                !src.contains("iec_to_working_linear"),
                "{name} must not call iec_to_working_linear"
            );
            assert!(
                !src.contains("linear_to_authored_signed"),
                "{name} must not call linear_to_authored_signed"
            );
        }

        // INV45-01: Lava0.psh signed room allows negative values to carve dark veins in > 1.0 cores.
        let lava = include_str!("shaders/dao_lava.wesl");
        assert!(lava.contains("let room = 1.0 - max(colour.x, max(colour.y, colour.z));"));

        // INV-49 P2: VFX sprite and mesh shaders apply fog in authored space with zero pow()s under VFX_AUTHORED.
        for (name, src) in [
            ("dao_vfx", include_str!("shaders/dao_vfx.wesl")),
            ("dao_vfx_mesh", include_str!("shaders/dao_vfx_mesh.wesl")),
        ] {
            assert!(src.contains("fog_authored("), "{name} must use fog_authored");
            assert!(
                !src.contains("linear_to_srgb_extended"),
                "{name} must not call linear_to_srgb_extended"
            );
            assert!(
                !src.contains("srgb_to_linear_extended"),
                "{name} must not call srgb_to_linear_extended"
            );
        }
    }

    /// Authored rig colours can be negative or overbright. A signed gamma of 2.2 keeps both.
    #[test]
    fn signed_light_channels_keep_their_sign_and_hdr_headroom() {
        for (colour, expected) in [
            (Vec3::new(-2.0, -0.0, 2.0), Vec3::new(-4.594_793_3, 0.0, 4.594_793_3)),
            (Vec3::new(-0.35, 0.0, 1.25), Vec3::new(-0.099_300_1, 0.0, 1.633_811_8)),
        ] {
            let linear = srgb_to_linear_rgb(colour);
            assert!(linear.abs_diff_eq(expected, 1e-6), "{colour}");
            assert_eq!(linear.y.to_bits(), colour.y.to_bits());
        }
    }

    #[test]
    fn all_lit_surface_shaders_link_and_lower_to_spirv_and_metal_msl() {
        use bevy::asset::Assets;
        use bevy::shader::{Shader, ShaderCache, ShaderCacheSource, ShaderDefVal};

        let mut cache = ShaderCache::new((), |_, source, _| match source {
            ShaderCacheSource::Wgsl(wgsl) => Ok(wgsl),
            _ => panic!("expected WGSL"),
        });
        let mut shaders = Assets::<Shader>::default();
        for (path, source) in [
            (
                "embedded://bevy_pbr/render/forward_io.wesl",
                crate::render::shader_validation::FORWARD_IO,
            ),
            (
                "embedded://bevy_pbr/render/mesh_functions.wesl",
                r#"fn get_tag(instance: u32) -> u32 { return instance; }
                   fn get_world_from_local(instance: u32) -> mat4x4<f32> { return mat4x4<f32>(); }
                   fn mesh_normal_local_to_world(n: vec3<f32>, instance: u32) -> vec3<f32> { return n; }
                   fn mesh_tangent_local_to_world(m: mat4x4<f32>, t: vec4<f32>, instance: u32) -> vec4<f32> { return t; }"#,
            ),
            (
                crate::render::shader_validation::MESH_VIEW_TYPES_PATH,
                crate::render::shader_validation::MESH_VIEW_TYPES,
            ),
            (
                "embedded://bevy_pbr/render/mesh_view_bindings.wesl",
                r#"import bevy_pbr::render::mesh_view_types::Lights;
                   struct View {
                       world_position: vec3<f32>,
                       view_from_world: mat4x4<f32>,
                       world_from_view: mat4x4<f32>,
                       clip_from_world: mat4x4<f32>,
                   };
                   struct Globals { time: f32 };
                   @group(0) @binding(0) var<uniform> view: View;
                   @group(0) @binding(1) var<uniform> lights: Lights;
                   @group(0) @binding(2) var<uniform> globals: Globals;"#,
            ),
            (
                "embedded://paragon_engine/render/shaders/dao_shadow.wesl",
                r#"fn sun_shadow_biased_visibility(p: vec3<f32>, g: vec3<f32>, l: vec3<f32>, f: f32) -> vec2<f32> { return vec2<f32>(f, 1.0); }
                   fn sun_shadow_biased_fallback(p: vec3<f32>, g: vec3<f32>, l: vec3<f32>, f: f32) -> f32 { return f; }
                   fn sun_shadow_biased(p: vec3<f32>, g: vec3<f32>, l: vec3<f32>) -> f32 { return 1.0; }
                   fn sun_shadow_taps(p: vec3<f32>, fast: bool) -> f32 { return 1.0; }
                   fn sun_shadow_foliage(p: vec3<f32>) -> f32 { return 1.0; }
                   fn sun_shadow_replaces_baked() -> bool { return false; }
                   fn sun_shadow_prefiltered(p: vec3<f32>, t: texture_2d<f32>, s: sampler) -> f32 { return 1.0; }
                   fn sun_shadow_to_light() -> vec3<f32> { return vec3<f32>(0.0, 1.0, 0.0); }
                   fn point_light_shadow(p: vec3<f32>, g: vec3<f32>, lp: vec3<f32>) -> f32 { return 1.0; }"#,
            ),
            (
                "embedded://paragon_engine/render/shaders/dao_common.wesl",
                include_str!("shaders/dao_common.wesl"),
            ),
        ] {
            let shader = Shader::from_wesl(source, path);
            cache.set_shader(shaders.add(shader.clone()).id(), shader);
        }

        let msl_options = naga::back::msl::Options {
            lang_version: (2, 1),
            ..Default::default()
        };
        for flag in [false, true] {
            for (path, source, expected_entries) in [
                (
                    "embedded://paragon_engine/render/shaders/dao_character.wesl",
                    include_str!("shaders/dao_character.wesl"),
                    1usize,
                ),
                (
                    "embedded://paragon_engine/render/shaders/dao_static.wesl",
                    include_str!("shaders/dao_static.wesl"),
                    1usize,
                ),
                (
                    "embedded://paragon_engine/render/shaders/dao_terrain.wesl",
                    include_str!("shaders/dao_terrain.wesl"),
                    2usize,
                ),
                (
                    "embedded://paragon_engine/render/shaders/dao_vista.wesl",
                    include_str!("shaders/dao_vista.wesl"),
                    1usize,
                ),
                (
                    "embedded://paragon_engine/render/shaders/dao_tree.wesl",
                    include_str!("shaders/dao_tree.wesl"),
                    2usize,
                ),
            ] {
                let shader = Shader::from_wesl(source, path);
                let id = shaders.add(shader.clone()).id();
                cache.set_shader(id, shader);
                let wgsl = cache
                    .get(
                        0,
                        id,
                        &[
                            ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3),
                            ShaderDefVal::Bool("ENHANCED_RELIEF".into(), flag),
                            ShaderDefVal::Bool("LEAF_MESH".into(), flag),
                            ShaderDefVal::Bool("ALPHA_TO_COVERAGE".into(), flag),
                        ],
                    )
                    .unwrap();
                let module = naga::front::wgsl::parse_str(&wgsl)
                    .unwrap_or_else(|err| panic!("{path}: {}", err.emit_to_string(&wgsl)));
                let info = naga::valid::Validator::new(
                    naga::valid::ValidationFlags::all(),
                    naga::valid::Capabilities::empty(),
                )
                .validate(&module)
                .unwrap();
                let spirv =
                    naga::back::spv::write_vec(&module, &info, &naga::back::spv::Options::default(), None).unwrap();
                assert_eq!(spirv[0], 0x0723_0203);
                let (_, translation) =
                    naga::back::msl::write_string(&module, &info, &msl_options, &Default::default()).unwrap();
                assert_eq!(translation.entry_point_names.len(), expected_entries);
                assert!(translation.entry_point_names.iter().all(Result::is_ok));
            }
        }
    }
}
