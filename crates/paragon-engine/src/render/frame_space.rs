//! Linear HDR frame-space colour decoding for DAO's authored gamma-encoded values.
//!
//! The scene camera renders into Bevy's `Rgba16Float` linear HDR target using a pure power-law
//! `WORKING_GAMMA = 2.2` working transfer so `albedo * lightmap` stays scale-invariant into deep
//! shadows (`(a^2.2 * L^2.2)^(1/2.2) == a * L`, matching 2009 DX9 without IEC sRGB's 12.92 linear
//! toe crush) while retaining linear HDR headroom for bloom, DoF, GTAO, and AgX highlight roll-off.
//! DAO frame effects (`grade` / `highlight_shoulder`) convert to display IEC sRGB linear before
//! Bevy dithering, UI, display gamma, and swap-chain output.

use bevy::prelude::Vec3;

/// Pure power-law exponent used for DAO's working linear HDR space.
pub(crate) const WORKING_GAMMA: f32 = 2.2;

/// Decodes authored gamma-encoded RGB channels into pure `γ = 2.2` working linear light.
/// Values above one retain their headroom while non-finite or uninitialized toolset values
/// (e.g. `oth000d`'s `mml_vSpecularColor[6].y = 1.95e35`) stay finite so `0.0 * color`
/// never produces `NaN` in shaders.
pub(crate) fn srgb_to_linear_rgb(c: Vec3) -> Vec3 {
    const MAX_FINITE_CHANNEL: f32 = 1.0e6;
    c.map(|channel| {
        if !channel.is_finite() || channel == 0.0 {
            0.0
        } else {
            let mag = channel.abs().min(MAX_FINITE_CHANNEL);
            mag.powf(WORKING_GAMMA).copysign(channel)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_working(c: Vec3) -> Vec3 {
        c.map(|v| v.max(0.0).powf(1.0 / WORKING_GAMMA))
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
    fn hdr_hair_decodes_both_authored_specular_intensities() {
        let shader = include_str!("shaders/dao_character.wesl");
        let hair = crate::render::shader_fn_body(shader, "hair");
        assert!(hair.contains("srgb_to_linear_extended(vec3<f32>(packed.a, material.hair.x, 0.0))"));
        assert!(hair.contains("specular.x * (first * specular.y + second * highlight_of)"));
        let hair2 = crate::render::shader_fn_body(shader, "hair2");
        assert!(hair2.contains("colour_of * (lit + probe_ambient(n))"));
        assert!(!hair2.contains("material.hair.x") && !hair2.contains("packed.a"));

        let highlight = srgb_to_linear_rgb(Vec3::new(0.4, 0.2, 0.1));
        let weights = srgb_to_linear_rgb(Vec3::new(0.5, 0.25, 0.0));
        let result = weights.x * (Vec3::splat(weights.y) + highlight);
        let expected = Vec3::new(0.039_299_8, 0.016_618_2, 0.011_681_9);
        assert!(result.abs_diff_eq(expected, 1e-5), "{result}");
        assert!(result.x > result.y && result.y > result.z);
        assert!(result.max_element() < (0.5 * (Vec3::splat(0.25) + highlight)).min_element());
    }
}
