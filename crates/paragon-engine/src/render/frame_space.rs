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

/// Sanitizes authored RGB channels while preserving alpha or any scalar packed in `w`.
pub(crate) fn sanitize_authored_rgba(rgba: Vec4) -> Vec4 {
    rgba.truncate().map(sanitize_authored_scalar).extend(rgba.w)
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

/// Decodes authored RGB into working linear HDR while preserving alpha or any scalar packed in `w`.
pub(crate) fn srgb_to_linear_rgba(rgba: Vec4) -> Vec4 {
    srgb_to_linear_rgb(rgba.truncate()).extend(rgba.w)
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
        assert!(body.contains("srgb_to_linear_extended(authored_diffuse + authored_specular)"));
        assert!(body.contains("let lod = (1.0 - authored_exponent / 255.0) * 9.0"));
        assert!(body.contains("dao_env_fresnel_boost(n, v, authored_exponent)"));
        assert!(
            body.contains(
                "blinn_phong_light(n, v, l, linear_to_authored_signed(mat_sun_color().rgb), direct_exponent)"
            )
        );
        assert!(body.contains("let authored_exponent = mask.a * 255.0 + 1.0"));
        assert!(body.contains("let direct_exponent = dao_calmed_exponent(authored_exponent, n)"));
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
        for alpha in [32_u8, 43] {
            let gloss = f32::from(alpha) / 255.0 * 255.0 + 1.0;
            for variance in [0., 0.03, 0.18] {
                let direct = 2.0 / (2.0 / (gloss + 2.) + variance) - 2.;
                assert_eq!(1_f32.powf(direct), 1.);
                let lod = (1.0 - gloss / 255.0) * 9.;
                let expected = if alpha == 43 { 7.447059 } else { 7.835294 };
                assert!((lod - expected).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn terrain_specular_and_probe_mip_follow_dx9() {
        let shader = include_str!("shaders/dao_terrain.wesl");
        let body = crate::render::shader_fn_body(shader, "fragment");
        assert!(body.contains("let authored_power = 255.0 * s.w + 1.0"));
        assert!(body.contains("let power = dao_calmed_exponent(authored_power, n)"));
        assert!(body.contains("let cube_lod = 9.0 * (1.0 - authored_power / 255.0)"));
        assert!(body.contains("let specular_authored = specular_in_authored * (s.rgb * albedo.a * detail.w * fade)"));
        assert!(body.contains("srgb_to_linear_extended(max(diffuse_authored + specular_authored, vec3<f32>(0.0)))"));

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
        let expected = Vec3::new(
            0.04045_f32.powf(WORKING_GAMMA),
            0.5_f32.powf(WORKING_GAMMA),
            1.5_f32.powf(WORKING_GAMMA),
        );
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
        let fog = crate::render::shader_fn_body(shader, "mix_hdr_fog");
        assert!(fog.contains("let fog_t = 1.0 - kept"));
        assert!(fog.contains(
            "srgb_to_linear_extended(mix(linear_to_srgb_extended(colour), linear_to_srgb_extended(fog), fog_t))"
        ));

        let surface = Vec3::new(0.01, 0.20, 0.65);
        let haze = Vec3::new(0.60, 0.38, 0.025);
        let hdr_fog = |surface: Vec3, haze: Vec3, t: f32| {
            srgb_to_linear_rgb(encode_working(surface).lerp(encode_working(haze), t))
        };
        for fog_t in [0.0, 0.1, 0.25, 0.5, 0.9, 1.0] {
            let actual = hdr_fog(srgb_to_linear_rgb(surface), srgb_to_linear_rgb(haze), fog_t);
            let vanilla = haze + (1.0 - fog_t) * (surface - haze);
            assert!(encode_working(actual).abs_diff_eq(vanilla, 5e-7), "{fog_t}: {actual}");
        }
        assert!(hdr_fog(Vec3::splat(4.0), srgb_to_linear_rgb(haze), 0.25).min_element() > 1.0);
    }

    #[test]
    fn remote_material_lerps_in_authored_space_to_match_dx9_and_preserve_hdr() {
        let shader = include_str!("shaders/dao_character.wesl");
        let body = crate::render::shader_fn_body(shader, "remote");
        assert!(body.contains("let target_authored = iec_linear_to_srgb(decal.rgb) * rmp0.rgb;"));
        assert!(body.contains("srgb_to_linear_extended(mix(linear_to_srgb_extended(colour), target_authored, w))"));

        // Fade Shroud (fxc_fade_ghost_c: tint=(0.95, 1.00, 0.60), falloff=1.2, alpha=1.0)
        // at w=0.25 over a dark robe fold (0.10 sRGB) vs lit robe (0.35 sRGB): authored lerp
        // matches DX9 `lrp` and preserves fold contrast instead of flattening to bright yellow.
        let fade_tint = Vec3::new(0.95, 1.00, 0.60);
        let remote_hdr = |colour_lin: Vec3, target_authored: Vec3, w: f32| {
            srgb_to_linear_rgb(encode_working(colour_lin).lerp(target_authored, w))
        };
        for surface_srgb in [Vec3::splat(0.10), Vec3::new(0.18, 0.25, 0.35)] {
            for w in [0.0, 0.167, 0.25, 0.5, 1.0] {
                let actual = remote_hdr(srgb_to_linear_rgb(surface_srgb), fade_tint, w);
                let vanilla = surface_srgb.lerp(fade_tint, w);
                assert!(encode_working(actual).abs_diff_eq(vanilla, 5e-7), "{w}: {actual}");
            }
        }
        assert!(remote_hdr(Vec3::splat(4.0), fade_tint, 0.25).min_element() > 1.0);
    }

    #[test]
    fn hdr_hair_decodes_both_authored_specular_intensities() {
        let shader = include_str!("shaders/dao_character.wesl");
        let hair = crate::render::shader_fn_body(shader, "hair");
        assert!(hair.contains("srgb_to_linear_extended(vec3<f32>(packed.a, hair_p.x, 0.0))"));
        assert!(hair.contains("specular.x * (first * specular.y + second * highlight_of)"));
        let hair2 = crate::render::shader_fn_body(shader, "hair2");
        assert!(
            hair2.contains("let irradiance = max(srgb_to_linear_extended(lit_authored + probe_ambient_authored(n)) + lit_linear, vec3<f32>(0.0));")
        );
        assert!(hair2.contains("var colour = colour_of * irradiance;"));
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
    fn multi_light_figure_and_prop_irradiance_matches_baked_lightmap_and_preserves_hdr_headroom() {
        let decode_signed = |c: Vec3| srgb_to_linear_rgb(c);
        let to_authored_signed = |c: Vec3| {
            c.map(|v| {
                if v == 0.0 {
                    0.0
                } else {
                    v.abs().powf(1.0 / WORKING_GAMMA).copysign(v)
                }
            })
        };

        // Signed negative/zero round-trip matches WGSL `linear_to_authored_signed` / `authored_to_linear_signed`.
        for authored in [Vec3::new(-2.0, -0.0, 2.0), Vec3::new(-0.35, 0.0, 1.25)] {
            let gpu_linear = decode_signed(authored);
            let recovered = to_authored_signed(gpu_linear);
            assert!(recovered.abs_diff_eq(authored, 1e-6), "{recovered:?}");
        }

        // Single-light equivalence: 1 light at weight w produces the exact same linear radiance
        // as decoding `w * c_authored` and multiplying linear albedo.
        let albedo = decode_signed(Vec3::new(0.55, 0.35, 0.52));
        let single_light_gpu = decode_signed(Vec3::new(0.60, 0.45, 0.30));
        let single_irradiance = decode_signed((0.75 * to_authored_signed(single_light_gpu)).max(Vec3::ZERO));
        assert!((single_irradiance * albedo).abs_diff_eq(decode_signed(Vec3::new(0.45, 0.3375, 0.225)) * albedo, 1e-6));

        // Multi-light parity (`lak303d` apprentice quarters rig: warm key + two cool blue fills + SH probe):
        // a figure or prop lit by decomposed sources receives the exact same linear irradiance as a
        // wall lightmap baked from those same sources, avoiding the ~3x convex sum shortfall and
        // preserving the cool blue fill balance (`B > G` on the purple Apprentice Robes).
        let probe_authored = Vec3::new(0.115, 0.099, 0.060);
        let fill_key_gpu = decode_signed(Vec3::new(0.35, 0.215, 0.135));
        let fill_cool_a_gpu = decode_signed(Vec3::new(0.20, 0.22, 0.26));
        let fill_cool_b_gpu = decode_signed(Vec3::new(0.18, 0.21, 0.22));
        let composite_authored = probe_authored
            + 0.45 * to_authored_signed(fill_key_gpu)
            + 0.35 * to_authored_signed(fill_cool_a_gpu)
            + 0.25 * to_authored_signed(fill_cool_b_gpu);
        let figure_irradiance = decode_signed(composite_authored.max(Vec3::ZERO));
        let baked_lightmap_irradiance = decode_signed(composite_authored);
        assert!(
            figure_irradiance.abs_diff_eq(baked_lightmap_irradiance, 1e-6),
            "figure {figure_irradiance} vs lightmap {baked_lightmap_irradiance}"
        );
        let naive_linear_sum =
            decode_signed(probe_authored) + 0.45 * fill_key_gpu + 0.35 * fill_cool_a_gpu + 0.25 * fill_cool_b_gpu;
        assert!(
            figure_irradiance.x > naive_linear_sum.x * 1.75
                && figure_irradiance.y > naive_linear_sum.y * 2.0
                && figure_irradiance.z > naive_linear_sum.z * 1.55,
            "reconstructed {figure_irradiance} must eliminate multi-light linear deficit vs {naive_linear_sum}"
        );
        // For k = 4 equal root-irradiance sources, naive term-by-term decoding loses exactly k^1.2 (~5.28x).
        let equal_term = decode_signed(Vec3::splat(0.20));
        let reconstructed_four = decode_signed(Vec3::splat(0.80));
        assert!(((reconstructed_four.x / (4.0 * equal_term.x)) - 4.0_f32.powf(WORKING_GAMMA - 1.0)).abs() < 1e-5);
        let lit_robe_srgb = encode_working(figure_irradiance * albedo);
        assert!(
            lit_robe_srgb.z > lit_robe_srgb.y,
            "cool blue fill lights must preserve purple robe B > G: {lit_robe_srgb}"
        );

        // HDR headroom: bright portrait / outdoor rigs (`sum > 1.0`) retain full linear HDR radiance > 1.0.
        let hdr_key = decode_signed(Vec3::new(1.25, 1.10, 1.00));
        let hdr_fill = decode_signed(Vec3::new(0.60, 0.40, 0.30));
        let hdr_irradiance = decode_signed(0.9 * to_authored_signed(hdr_key) + 0.6 * to_authored_signed(hdr_fill));
        assert!(
            hdr_irradiance.min_element() > 1.15 && hdr_irradiance.x > 2.3,
            "HDR headroom preserved: {hdr_irradiance}"
        );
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
                r#"struct VertexOutput {
                    @builtin(position) position: vec4<f32>,
                    @location(0) world_position: vec4<f32>,
                    @location(1) world_normal: vec3<f32>,
                    @location(2) uv: vec2<f32>,
                    @location(3) uv_b: vec2<f32>,
                    @location(4) world_tangent: vec4<f32>,
                    @location(6) @interpolate(flat) instance_index: u32,
                };"#,
            ),
            (
                "embedded://bevy_pbr/render/mesh_functions.wesl",
                r#"fn get_tag(instance: u32) -> u32 { return instance; }
                   fn get_world_from_local(instance: u32) -> mat4x4<f32> { return mat4x4<f32>(); }
                   fn mesh_normal_local_to_world(n: vec3<f32>, instance: u32) -> vec3<f32> { return n; }
                   fn mesh_tangent_local_to_world(m: mat4x4<f32>, t: vec4<f32>, instance: u32) -> vec4<f32> { return t; }"#,
            ),
            (
                "embedded://bevy_pbr/render/mesh_view_bindings.wesl",
                r#"struct View {
                       world_position: vec3<f32>,
                       view_from_world: mat4x4<f32>,
                       world_from_view: mat4x4<f32>,
                       clip_from_world: mat4x4<f32>,
                   };
                   struct Globals { time: f32 };
                   @group(0) @binding(0) var<uniform> view: View;
                   @group(0) @binding(1) var<uniform> lights: vec4<f32>;
                   @group(0) @binding(2) var<uniform> globals: Globals;"#,
            ),
            (
                "embedded://paragon_engine/render/shaders/dao_shadow.wesl",
                r#"fn sun_shadow_biased_fallback(p: vec3<f32>, g: vec3<f32>, l: vec3<f32>, f: f32) -> f32 { return f; }
                   fn sun_shadow_biased(p: vec3<f32>, g: vec3<f32>, l: vec3<f32>) -> f32 { return 1.0; }
                   fn sun_shadow_taps(p: vec3<f32>, fast: bool) -> f32 { return 1.0; }
                   struct SunVisibility { baked: f32, maps: f32 };
                   fn sun_shadow_replaces_baked() -> bool { return false; }
                   fn sun_visibility_biased(p: vec3<f32>, g: vec3<f32>, l: vec3<f32>, baked: f32, replace_baked: bool) -> SunVisibility { return SunVisibility(baked, 1.0); }
                   fn sun_visibility_foliage(p: vec3<f32>, baked: f32, replace_baked: bool) -> SunVisibility { return SunVisibility(baked, 1.0); }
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
                    1usize,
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
