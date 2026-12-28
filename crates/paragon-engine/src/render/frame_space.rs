//! Linear HDR frame-space colour decoding for DAO's authored gamma-encoded values.
//!
//! The scene camera renders into Bevy's `Rgba16Float` linear HDR target using a pure power-law
//! `WORKING_GAMMA = 2.2` working transfer so `albedo * lightmap` stays scale-invariant into deep
//! shadows (`(a^2.2 * L^2.2)^(1/2.2) == a * L`, matching 2009 DX9 without IEC sRGB's 12.92 linear
//! toe crush) while retaining linear HDR headroom for bloom, DoF, GTAO, and AgX highlight roll-off.
//! DAO frame effects (`grade` / `highlight_shoulder`) convert to display IEC sRGB linear before
//! SMAA, CAS, UI, final-stage display gamma + SDR TPDF dithering, and swap-chain output.

use bevy::prelude::{Vec3, Vec4};

/// Pure power-law exponent used for DAO's working linear HDR space.
pub(crate) const WORKING_GAMMA: f32 = 2.2;

/// Rec.709 relative luminance for linear RGB values.
pub(crate) fn luminance(rgb: Vec3) -> f32 {
    rgb.dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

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

/// Computes the non-zero authored divisor `1 - tint` for DAO's `tint_divide` (`colour / (1 - tint)`).
fn safe_tint_divisor(channel: f32) -> f32 {
    let divisor = 1.0 - sanitize_authored_scalar(channel);
    if divisor.abs() < 0.0001 { 0.0001 } else { divisor }
}

/// Precomputes the working-linear reciprocal divisor `1 / srgb_to_linear_scalar(safe(1 - rgb))`
/// for DAO's `tint_divide` (`colour / (1 - tint.rgb)` in authored γ=2.2 space).
pub(crate) fn tint_divide_rgb_factors(rgb: Vec3) -> Vec3 {
    rgb.map(|c| 1.0 / srgb_to_linear_scalar(safe_tint_divisor(c)))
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

/// Precomputes authored γ=2.2 `tint_divide` factors `(1 / safe(1 - tint.rgb), max(1 - tint.a, 0))`
/// for shaders evaluated directly in authored space (e.g. `VFXChunkyDD`).
pub(crate) fn tint_divide_authored_factors(tint: Vec4) -> Vec4 {
    let rgb = tint.truncate().map(|c| 1.0 / safe_tint_divisor(c));
    let alpha = (1.0 - sanitize_authored_scalar(tint.w)).max(0.0);
    rgb.extend(alpha)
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
    use crate::render::shader_validation::{check_constants, link_material_shader};

    fn encode_working(c: Vec3) -> Vec3 {
        c.map(|v| v.max(0.0).powf(1.0 / WORKING_GAMMA))
    }

    #[test]
    fn character_highlight_and_probe_mip_follow_dx9() {
        let shader = include_str!("shaders/dao_character.wesl");
        let m = link_material_shader("dao_character.wesl", shader);
        for callee in [
            "dao_calmed_exponent",
            "blinn_phong_light",
            "dao_env_fresnel_boost",
            "srgb_to_linear_extended",
        ] {
            assert!(m.calls("fragment", callee), "dao_character::fragment -> {callee}");
        }
        // INV45-05: Eye0 reads cornea normal from .rg (not DXT5nm .ag) and sums authored highlights before decoding.
        assert!(m.calls("eye", "sample_specular") && m.calls("eye", "srgb_to_linear_extended"));
        let eye_fn = m.func("eye").0;
        let spec_res = eye_fn
            .body
            .iter()
            .find_map(|s| match s {
                naga::Statement::Call {
                    function,
                    result: Some(r),
                    ..
                } if m.module.functions[*function].name.as_deref() == Some("sample_specular") => Some(*r),
                _ => None,
            })
            .unwrap();
        assert!(eye_fn.expressions.iter().any(|(_, e)| matches!(
            e,
            naga::Expression::Swizzle {
                size: naga::VectorSize::Bi,
                vector,
                pattern: [naga::SwizzleComponent::X, naga::SwizzleComponent::Y, ..],
            } if *vector == spec_res
        )));

        let exp = shader
            .lines()
            .find(|l| l.trim_start().starts_with("let authored_exponent ="))
            .unwrap()
            .replace("mask.a", "mask_a");
        let lod = shader
            .lines()
            .find(|l| l.trim_start().starts_with("let lod ="))
            .unwrap();
        for (a, want_e, want_l) in [
            (0.0_f32, 1.0_f32, (254.0 / 255.0) * 9.0),
            (0.5, 128.5, (1.0 - 128.5 / 255.0) * 9.0),
        ] {
            check_constants(&format!(
                "const mask_a = {a:?}f; {exp} {lod}
                 const_assert abs(authored_exponent - {want_e:?}) < 1e-5 && abs(lod - {want_l:?}) < 1e-5;"
            ));
        }
        let combined = srgb_to_linear_scalar(0.3 + 0.05);
        assert!((combined.powf(WORKING_GAMMA.recip()) - 0.35).abs() < 1e-6);
        assert!(combined > srgb_to_linear_scalar(0.3) + srgb_to_linear_scalar(0.05));
    }

    #[test]
    fn terrain_specular_and_probe_mip_follow_dx9() {
        let shader = include_str!("shaders/dao_terrain.wesl");
        let m = link_material_shader("dao_terrain.wesl", shader);
        for callee in ["dao_calmed_exponent", "fog_authored", "srgb_to_linear_extended"] {
            assert!(m.calls("fragment", callee), "dao_terrain::fragment -> {callee}");
        }
        let power = shader
            .lines()
            .find(|l| l.trim_start().starts_with("let authored_power ="))
            .unwrap()
            .replace("s.w", "sw");
        let lod = shader
            .lines()
            .find(|l| l.trim_start().starts_with("let cube_lod ="))
            .unwrap();
        let spec = shader
            .lines()
            .find(|l| l.trim_start().starts_with("let specular_authored ="))
            .unwrap()
            .replace("s.rgb", "s_rgb")
            .replace("albedo.a", "albedo_a")
            .replace("detail.w", "detail_w");
        let dec = crate::render::shader_fn_body(include_str!("shaders/dao_common.wesl"), "srgb_to_linear_extended")
            .split_once("return ")
            .unwrap()
            .1;
        check_constants(&format!(
            "const WORKING_GAMMA = 2.2f; const sw = 0.5f; {power} {lod}
             const_assert abs(authored_power - 128.5) < 1e-5 && abs(cube_lod - 9.0 * (1.0 - 128.5 / 255.0)) < 1e-5;
             const specular_in_authored = vec3f(3.05); const s_rgb = vec3f(1.0); const albedo_a = 0.116f; const detail_w = 1.0f; const fade = 1.0f;
             {spec} const c = max(specular_authored, vec3f(0.0)); const decoded = {dec}
             const_assert decoded.x < 0.15;"
        ));

        // Lothering layer 6 rock: scaling in authored space avoids ~13x blowout.
        let authored_linear = srgb_to_linear_scalar(3.05 * 0.116);
        let blown_out_linear = srgb_to_linear_scalar(3.05) * 0.116;
        assert!(blown_out_linear > 1.0 && authored_linear < 0.15 && blown_out_linear / authored_linear > 10.0);
        let sanitized = sanitize_authored_rgba(Vec4::new(1.95e35, f32::NAN, f32::INFINITY, 0.1));
        assert!(sanitized.is_finite() && sanitized == Vec4::new(MAX_FINITE_CHANNEL, 0.0, 0.0, 0.1));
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
        let ch = link_material_shader("dao_character.wesl", include_str!("shaders/dao_character.wesl"));
        assert!(ch.calls("apply_fog", "mix_hdr_fog") && ch.calls("mix_hdr_fog", "mix_toward_authored"));
        assert!(ch.calls("mix_toward_authored", "linear_to_srgb_extended"));
        assert!(ch.calls("mix_toward_authored", "srgb_to_linear_extended"));
        let tr = link_material_shader("dao_terrain.wesl", include_str!("shaders/dao_terrain.wesl"));
        assert!(!tr.reachable_has_pow("fog_authored"));

        let common = include_str!("shaders/dao_common.wesl");
        let ret = |name| {
            crate::render::shader_fn_body(common, name)
                .split_once("return ")
                .unwrap()
                .1
                .trim_end_matches(';')
                .trim()
        };
        let enc = ret("linear_to_srgb_extended").replace("(c,", "(colour_lin,");
        let dec = ret("srgb_to_linear_extended").replace("(c,", "(blended_auth,");
        let mix_t = ret("mix_hdr_fog").rsplit_once(',').unwrap().1.trim_end_matches(')');
        let mix_body = ret("mix_toward_authored")
            .strip_prefix("srgb_to_linear_extended(")
            .unwrap()
            .strip_suffix(')')
            .unwrap()
            .replace("linear_to_srgb_extended(colour_lin)", &enc);
        let fog_mix = crate::render::shader_fn_body(common, "fog_authored")
            .lines()
            .find(|l| l.trim_start().starts_with("return mix("))
            .unwrap()
            .split_once("return ")
            .unwrap()
            .1
            .replace("fog.colour.rgb", "fog_auth");
        let clamp_expr = ret("frame_colour");
        check_constants(&format!(
            "const WORKING_GAMMA = 2.2f; const INV_WORKING_GAMMA = 1.0 / 2.2;
             const colour_lin = vec3f(pow(0.5, 2.2), pow(2.0, 2.2), -1.0);
             const target_auth = vec3f(0.2, 0.5, 0.4); const fog_auth = target_auth; const kept = 0.5f;
             const t = {mix_t}; const blended_auth = {mix_body}; const hdr_fog = {dec};
             const_assert abs(hdr_fog.x - pow(0.35, 2.2)) < 1e-5 && abs(hdr_fog.y - pow(1.25, 2.2)) < 1e-4 && hdr_fog.y > 1.0 && abs(hdr_fog.z - pow(0.2, 2.2)) < 1e-5;
             const colour_auth = vec3f(0.5, 2.0, -1.0); const auth_fog = {fog_mix}
             const_assert all(abs(auth_fog - vec3f(0.35, 1.25, 0.2)) < vec3f(1e-6));
             const colour = vec3f(-0.5, 0.5, 3.0); const clamped = {clamp_expr};
             const_assert all(clamped == vec3f(0.0, 0.5, 3.0));"
        ));
    }

    #[test]
    fn remote_material_lerps_in_authored_space_to_match_dx9_and_preserve_hdr() {
        let shader = include_str!("shaders/dao_character.wesl");
        let m = link_material_shader("dao_character.wesl", shader);
        assert!(m.calls("remote", "remote_blend") && m.calls("remote", "mix_toward_authored"));
        assert!(m.calls("remote_authored", "remote_blend") && !m.reachable_has_pow("remote_authored"));

        let blend = crate::render::shader_fn_body(shader, "remote_blend");
        let x_line = blend.lines().find(|l| l.trim_start().starts_with("let x =")).unwrap();
        let w_line = blend.lines().find(|l| l.trim_start().starts_with("let w =")).unwrap();
        let colour = blend
            .rsplit_once("return RemoteBlend(")
            .unwrap()
            .1
            .rsplit_once(',')
            .unwrap()
            .0;
        check_constants(&format!(
            "const n = vec3f(0.0, 0.0, 1.0); const v = vec3f(0.0, 0.0, 1.0);
             const falloff = 2.0f; const invert = 0.0f;
             const decal = vec4f(0.5, 0.25, 1.0, 0.8); const rmp0 = vec4f(0.4, 0.8, 0.5, 0.5); const rmp1 = vec4f(0.5, falloff, invert, 1.0);
             {x_line} {w_line} const remote_col = {colour};
             const_assert abs(x - 0.5) < 1e-6 && abs(w - 0.1) < 1e-6 && all(abs(remote_col - vec3f(0.2, 0.2, 0.5)) < vec3f(1e-6));"
        ));
    }

    #[test]
    fn hdr_hair_decodes_both_authored_specular_intensities() {
        let m = link_material_shader("dao_character.wesl", include_str!("shaders/dao_character.wesl"));
        for callee in [
            "srgb_to_linear_extended",
            "probe_authored",
            "tint_divide",
            "remote",
            "apply_scene_fog",
        ] {
            assert!(m.calls("hair", callee), "hair -> {callee}");
        }
        for callee in [
            "probe_ambient_authored",
            "srgb_to_linear_extended",
            "tint_divide",
            "remote",
            "apply_scene_fog",
        ] {
            assert!(m.calls("hair2", callee), "hair2 -> {callee}");
        }
        assert!(!m.has_pow("hair2"));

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
        assert!(tint_divide_rgb_factors(Vec3::splat(1.5)).x < 0.0);
        assert_eq!(tint_divide_alpha_factor(1.2), 0.0);
    }

    /// INV45-01: Lava0.psh signed room allows negative values to carve dark veins in > 1.0 cores.
    #[test]
    fn lava_signed_room_carves_dark_veins_in_overbright_cores() {
        let lava = include_str!("shaders/dao_lava.wesl");
        let room = lava.lines().find(|l| l.trim_start().starts_with("let room =")).unwrap();
        let combine = lava
            .lines()
            .find(|l| l.trim_start().starts_with("colour = noise.rgb * room"))
            .unwrap()
            .replace("colour =", "let veined =");
        check_constants(&format!(
            "const colour = vec3f(1.5, 0.5, 0.2); const noise = vec4f(0.8); {room} {combine}
             const_assert abs(room + 0.5) < 1e-6 && abs(veined.x - 1.1) < 1e-6 && abs(veined.y - 0.1) < 1e-6 && veined.z < 0.0;"
        ));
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
}
