//! The vanilla path's 3D pass in the game's gamma space (#104).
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
//! What Bevy draws itself in this pass writes linear values into the gamma target: the stand-in
//! StandardMaterials are made unlit over textures as stored (level.rs), and debug draws (gizmos,
//! the walk grid, projectile spheres) come out darker than their colours say.

use crate::render::frame::GameFrameEffects;
use bevy::camera::CompositingSpace;
use bevy::prelude::*;
use bevy::render::view::{ResolveCompositingSpaces, ResolvedCompositingSpace};
use bevy::render::{Render, RenderApp, RenderSystems};

pub struct GammaPlugin;

impl Plugin for GammaPlugin {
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
