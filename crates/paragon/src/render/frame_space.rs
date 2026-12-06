//! The vanilla path's 3D pass in the game's gamma space (#104), and the one account of the frame's colour, in order:
//!
//! 1. the 3D draws, in gamma space, into the 8-bit `Rgba8Unorm` frame, clamped per blend (below);
//! 2. the frame effects of the area's end of frame (frame.rs, frame_draw.rs), the grade among them (grade.rs,
//!    da_hsvmatrix), then da_dof and the blurs after it;
//! 3. the vignette (vignette.rs);
//! 4. Bevy's UI nodes (the Bink movies, the load screen, the stand-ins);
//! 5. the interface's movies (ui/gui.rs, `interface_over_frame`);
//! 6. the player's Gamma ramp (display_gamma.rs), the last thing before present;
//! 7. Bevy's blit, which turns the frame linear once for the sRGB swap chain.
//!
//! This file is step 1 and the format of the whole; grade.rs is a matrix and a curve of step 2, display_gamma.rs
//! step 6.
//!
//! The game draws into an 8-bit A8R8G8B8 back buffer with no sRGB conversion: its blend units add
//! and lerp the stored gamma values, and clamp to [0, 1] after every blend. So the vanilla camera's
//! main texture is `Rgba8Unorm` holding gamma values, the ported shaders write their colours as
//! they are (no `gamma_to_linear`), the frame effects, the grade among them (frame_draw.rs), read and
//! write them so, and Bevy's last blit turns the frame linear once for the sRGB swap chain.
//!
//! The clamp: an 8-bit unorm target is exact per blend, as the game's is, where a float target
//! would let an additive stack run past 1 and clamp only where the effects first read it (right
//! for add-only stacks, wrong where an alpha blend follows an add that went over). Bevy 0.20 has
//! the format behind `CompositingSpace::Srgb` (`Rgba8Unorm`, with the clear colour as stored), so
//! the camera asks for it (render_path.rs). Bevy resolves that request to linear for a 3D camera
//! ("3d render paths write linear values") and its upscaling blit would then not decode the
//! frame; [`keep_gamma`] gives the vanilla view the space it asked for after Bevy's resolution, so
//! the blit decodes it (SRGB_TO_LINEAR) as it is meant to. The 8-bit banding is the game's own.
//!
//! What Bevy draws itself in this pass writes a colour's linear components into the gamma target as they are: the
//! StandardMaterials of the meshes no ported family draws are made unlit over textures as stored (level.rs), and
//! Paragon's own debug draws (the route's gizmos, the walk-grid overlay, the sphere a projectile is drawn as where
//! prj_base names no model) give their colours through [`as_stored`],
//! so the frame holds the gamma values their colours say (#113).

use crate::render::frame::GameFrameEffects;
use bevy::camera::CompositingSpace;
use bevy::prelude::*;
use bevy::render::view::{ResolveCompositingSpaces, ResolvedCompositingSpace};
use bevy::render::{Render, RenderApp, RenderSystems};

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
                .after(ResolveCompositingSpaces),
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

/// A colour for one of Bevy's own pipelines (a gizmo, an unlit StandardMaterial) drawing into the gamma frame: its sRGB
/// components given as linear ones, since those pipelines write the linear components into the target unconverted. The
/// frame then holds the colour's gamma values, as a ported shader's would, and the last blit shows the colour as given.
pub(crate) fn as_stored(color: impl Into<Color>) -> Color {
    let gamma = color.into().to_srgba();
    Color::linear_rgba(gamma.red, gamma.green, gamma.blue, gamma.alpha)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the gamma frame stores for a colour is its sRGB components, alpha untouched: the linear components Bevy's
    /// pipelines write are those.
    #[test]
    fn as_stored_writes_the_srgb_components() {
        let given = Color::srgba(0.2, 0.9, 0.3, 0.35);
        let written = as_stored(given).to_linear();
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
        assert!(given.to_linear().red < as_stored(given).to_linear().red);
    }
}
