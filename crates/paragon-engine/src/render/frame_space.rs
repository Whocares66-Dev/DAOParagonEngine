//! Linear HDR frame-space colour decoding for authored sRGB values.
//!
//! The scene camera renders into Bevy's `Rgba16Float` linear HDR target; DAO frame effects and
//! linear highlight roll-off run before Bevy dithering, UI, display gamma, and swap-chain output.

use bevy::prelude::Vec3;

/// Decodes sRGB RGB channels to linear light using the IEC 61966-2-1 transfer function.
/// Values above one retain their headroom while non-finite or uninitialized toolset values
/// (e.g. `oth000d`'s `mml_vSpecularColor[6].y = 1.95e35`) stay finite so `0.0 * color`
/// never produces `NaN` in shaders.
pub(crate) fn srgb_to_linear_rgb(c: Vec3) -> Vec3 {
    const MAX_FINITE_CHANNEL: f32 = 1.0e6;
    c.map(|channel| {
        if !channel.is_finite() {
            0.0
        } else if channel <= 0.04045 {
            channel.max(-MAX_FINITE_CHANNEL) / 12.92
        } else {
            ((channel.min(MAX_FINITE_CHANNEL) + 0.055) / 1.055).powf(2.4)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_decode_matches_the_iec_transfer_including_headroom() {
        assert_eq!(srgb_to_linear_rgb(Vec3::ZERO), Vec3::ZERO);
        assert_eq!(srgb_to_linear_rgb(Vec3::ONE), Vec3::ONE);
        let decoded = srgb_to_linear_rgb(Vec3::new(0.04045, 0.5, 1.5));
        let expected = Vec3::new(0.003_130_805, 0.214_041_14, 2.537_155_2);
        assert!(decoded.abs_diff_eq(expected, 5e-7), "{decoded}");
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
    fn srgb_decode_round_trips_through_the_display_transfer() {
        for srgb in [Vec3::new(0.0, 0.02, 0.041), Vec3::new(0.5, 1.0, 2.0)] {
            let encoded = srgb_to_linear_rgb(srgb).map(bevy::color::Srgba::gamma_function_inverse);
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
        let encode = |c: Vec3| c.map(bevy::color::Srgba::gamma_function_inverse);
        let hdr_fog = |surface: Vec3, haze: Vec3, t: f32| srgb_to_linear_rgb(encode(surface).lerp(encode(haze), t));
        for fog_t in [0.0, 0.1, 0.25, 0.5, 0.9, 1.0] {
            let actual = hdr_fog(srgb_to_linear_rgb(surface), srgb_to_linear_rgb(haze), fog_t);
            let vanilla = haze + (1.0 - fog_t) * (surface - haze);
            assert!(encode(actual).abs_diff_eq(vanilla, 5e-7), "{fog_t}: {actual}");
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
        assert!(result.abs_diff_eq(Vec3::new(0.039_329, 0.017_975, 0.013_035), 2e-6));
        assert!(result.x > result.y && result.y > result.z);
        assert!(result.max_element() < (0.5 * (Vec3::splat(0.25) + highlight)).min_element());
    }
}
