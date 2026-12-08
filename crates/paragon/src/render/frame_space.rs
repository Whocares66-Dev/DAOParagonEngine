//! The scene camera uses Bevy's linear HDR target and tone maps after the frame effects and vignette.
//! Bevy's UI pass and the player's display gamma ramp follow tone mapping, before the output blit.
//!
//! In vanilla gamma mode the 3D camera draws directly into an 8-bit `Rgba8Unorm` target. As in the game's
//! A8R8G8B8 back buffer, the blend units operate on stored gamma values and clamp after each blend.
//! Bevy resolves 3D cameras to linear by default. For the comparison path, [`keep_gamma`] restores the requested
//! sRGB compositing space so the final blit decodes the stored values for the sRGB swap chain.

use crate::render::frame::GameFrameEffects;
use bevy::camera::CompositingSpace;
use bevy::prelude::*;
use bevy::render::view::{ResolveCompositingSpaces, ResolvedCompositingSpace};
use bevy::render::{Render, RenderApp, RenderSystems};

/// Enables the original 8-bit gamma-space render path for comparison runs.
pub fn vanilla_gamma_enabled() -> bool {
    vanilla_gamma_requested(std::env::var("PARAGON_VANILLA_GAMMA").ok().as_deref())
}

fn vanilla_gamma_requested(value: Option<&str>) -> bool {
    matches!(value, Some("1" | "true"))
}

pub struct FrameSpacePlugin;

impl Plugin for FrameSpacePlugin {
    fn build(&self, app: &mut App) {
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app.add_systems(
            Render,
            keep_gamma
                .in_set(RenderSystems::CreateViews)
                .after(ResolveCompositingSpaces)
                .run_if(vanilla_gamma_enabled),
        );
    }
}

/// The vanilla view (the one with the game's frame effects) composites in sRGB, whatever Bevy's
/// resolution made of the request.
fn keep_gamma(mut views: Query<&mut ResolvedCompositingSpace, With<GameFrameEffects>>) {
    for mut space in &mut views {
        space.0 = Some(CompositingSpace::Srgb);
    }
}

/// Decodes sRGB RGB channels to linear light using the IEC 61966-2-1 transfer function.
/// Values above one retain their headroom.
pub(crate) fn srgb_to_linear_rgb(c: Vec3) -> Vec3 {
    c.map(|channel| {
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    })
}

/// Decodes an authored colour for the HDR frame while preserving extended-range components.
pub(crate) fn linearize_unclamped_if_hdr(c: Vec3) -> Vec3 {
    if vanilla_gamma_enabled() {
        c
    } else {
        srgb_to_linear_rgb(c)
    }
}

/// Supplies Bevy's own pipelines with gamma components as stored values in vanilla mode.
pub(crate) fn as_stored(color: impl Into<Color>) -> Color {
    let color = color.into();
    if let Color::Srgba(gamma) = color {
        let rgb = linearize_unclamped_if_hdr(Vec3::new(gamma.red, gamma.green, gamma.blue));
        return Color::linear_rgba(rgb.x, rgb.y, rgb.z, gamma.alpha);
    }
    if vanilla_gamma_enabled() {
        gamma_as_linear(color)
    } else {
        color
    }
}

fn gamma_as_linear(color: Color) -> Color {
    let gamma = color.to_srgba();
    Color::linear_rgba(gamma.red, gamma.green, gamma.blue, gamma.alpha)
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
    fn srgb_decode_round_trips_through_the_display_transfer() {
        for srgb in [Vec3::new(0.0, 0.02, 0.041), Vec3::new(0.5, 1.0, 2.0)] {
            let encoded = srgb_to_linear_rgb(srgb).map(bevy::color::Srgba::gamma_function_inverse);
            assert!(encoded.abs_diff_eq(srgb, 5e-7), "{encoded}");
        }
    }

    #[test]
    fn hdr_is_default_and_vanilla_gamma_is_opt_in() {
        assert!(!vanilla_gamma_requested(None));
        for option in ["", "0", "false"] {
            assert!(!vanilla_gamma_requested(Some(option)));
        }
        for option in ["1", "true"] {
            assert!(vanilla_gamma_requested(Some(option)));
        }
    }

    /// What the gamma frame stores for a colour is its sRGB components, alpha untouched: the linear components Bevy's
    /// pipelines write are those.
    #[test]
    fn as_stored_writes_the_srgb_components() {
        let given = Color::srgba(0.2, 0.9, 0.3, 0.35);
        let written = gamma_as_linear(given).to_linear();
        let expected = given.to_srgba();
        assert_eq!(
            [written.red, written.green, written.blue, written.alpha],
            [expected.red, expected.green, expected.blue, expected.alpha]
        );
    }

    /// The colour as given would land darker: Bevy writes its linear components, below the sRGB ones for a mid tone.
    #[test]
    fn a_colour_as_given_would_land_darker() {
        let given = Color::srgb(0.6, 0.7, 1.0);
        assert!(given.to_linear().red < gamma_as_linear(given).to_linear().red);
    }
}
