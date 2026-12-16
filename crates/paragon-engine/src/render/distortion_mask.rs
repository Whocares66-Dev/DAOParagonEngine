//! The game's distortion, whole (#377): the DistortionMask target, the distortion draws into it, and the composite that
//! offsets the frame by it.
//!
//! What the game does (DAOLib dev/FRAME_EFFECTS.md; `da_distortion.ffx.xml` and `distortionmask.sta.xml`,
//! `dadistortion.mat.xml`, `ppquadnoblendmirror.sta.xml`, `distortion.psh.fxo` of patch002.erf, read through ghilana
//! and fxc /dumpbin, 2026-11-05):
//!
//! - **The target**: `DistortionMask`, A8R8G8B8 at the back buffer's size, `autoclear="0.5 0.5 0.5 0.705"`, drawn over
//!   the back buffer's depth (`depth="BACKBUFFER"`). The effect binds it at StaticGeomEnd (`bind DistortionMask at 0
//!   viewport stored`), after da_copybackbuffer's copy of the frame (BackBufferCopy).
//! - **The draws** (the `Distortion` and `Distortion_Diffuse` groups, after the water and the fading trees, before the
//!   transparent geometry): DistortionMask.sta, no depth write, cull CW, alpha test GREATER 0, blend SRCBLEND DESTALPHA
//!   and DESTBLEND INVDESTALPHA, with SEPARATEALPHABLENDENABLE: alpha SRCBLENDALPHA DESTALPHA and DESTBLENDALPHA ZERO.
//!   The pixel shader is DistortionGeom.psh (`dao_distortion.wesl`).
//! - **The composite** at DistortionMaskEnd (`ApplyDistortion`: PassThrough.vsh with Distortion.psh under
//!   PPQuadNoBlendMirror.sta): a full-screen pass over the back buffer, the frame redrawn from BackBufferCopy at each
//!   pixel's offset in the mask, unless the pixel it reaches is itself undistorted (`dao_distortion_composite.wesl`).
//!   The effect then copies the back buffer to BackBufferCopy and rebinds the back buffer.
//!
//! Here the draws are this pass over the main pass's depth buffer, read as it stands (the shader's texkill against the
//! distance target, b5, is a depth test), in the render graph after the opaque pass and before the transparent one,
//! where Bevy's transmissive phase (the distortion's old place) sat. A copy of the main texture is BackBufferCopy.
//! Meshes are the entities carrying a [`DistortionDraw`]: an emitter's quads (vfx/start.rs) and a level surface's
//! second pass (level.rs).
//!
//! Departures: the effect's other events (da_copybackbuffer's copy and the two after the composite) are not driven, the
//! frame effects keep their own `BackBufferCopy` (frame.rs); a frame with no distortion draw makes no mask and no
//! composite (the game's composite then redraws the frame unchanged but for the resolve of the antialiased edges); cull
//! is none (CULL_CW is not settled against Paragon's winding, #363); DistortionWater draws no mask.
//!
//! The clear is 127, 127, 127, 179 of 255, not 0.5 and 0.705 rounded: `D3DGraphicsDriver::SetClearColor` (0x00868490,
//! driver slot 12) takes each float times 255 with the x87 rounding set to truncate. So a pixel nothing drew holds 127,
//! the value the composite's test calls undistorted (127 / 255 within 0.001), and the test spares exactly the pixels no
//! particle reached (a nearer object is not pulled into the distortion).
//!
//! INFERRED (#169): the order of the draws in the mask (the farthest first by the centre of each draw's bounds, as the
//! transparent geometry's: the group's order in the draw-order program is unread); the mask's samples (the view's:
//! whether the game's mask is multisampled with the back buffer's depth is unread).

use crate::render::material::distortion::DaoDistortion;
use crate::render::render_path::PathCamera;
use bevy::asset::embedded_asset;
use bevy::core_pipeline::core_3d::{main_opaque_pass_3d, main_transparent_pass_3d};
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::prelude::*;
use bevy::render::extract_component::ExtractComponentPlugin;
use bevy::render::render_resource::{SpecializedMeshPipelines, TextureFormat};
use bevy::render::{ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};

mod extraction;
mod pass;
mod pipeline;
mod prepare;
use extraction::{ExtractedDraws, extract_draws};
pub(crate) use pass::distortion_mask;
use pipeline::{CompositePipelines, MaskPipeline, init_pipelines};
use prepare::{ViewMask, prepare_masks};

#[cfg(test)]
mod tests;

/// DistortionMask's autoclear (`da_distortion.ffx.xml`).
const MASK_CLEAR: [f32; 4] = [0.5, 0.5, 0.5, 0.705];
/// The offset and blend alpha use the game's 8-bit precision in both frame spaces.
pub(super) const MASK_FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;

/// An entity whose mesh the game draws into the distortion mask: a distortion emitter's quads, or a level surface's
/// distortion pass (DADistortionMask.mat's Particle, Particle_CS and Default semantics).
#[derive(Component, Clone, Debug)]
pub struct DistortionDraw(pub Handle<DaoDistortion>);

pub struct DistortionMaskPlugin;

impl Plugin for DistortionMaskPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/dao_distortion.wesl");
        embedded_asset!(app, "shaders/dao_distortion_composite.wesl");
        app.init_asset::<DaoDistortion>()
            .add_plugins(ExtractComponentPlugin::<PathCamera>::default());
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        // Extraction inserts the slot with the render camera. Prepare writes it in place,
        // so even the first Core3d pass sees the finished mask without a deferred command.
        render_app
            .world_mut()
            .register_required_components::<PathCamera, ViewMask>();
        render_app
            .init_resource::<SpecializedMeshPipelines<MaskPipeline>>()
            .init_resource::<ExtractedDraws>()
            .init_resource::<CompositePipelines>()
            .add_systems(RenderStartup, init_pipelines)
            .add_systems(ExtractSchedule, extract_draws)
            .add_systems(Render, prepare_masks.in_set(RenderSystems::PrepareResources))
            .add_systems(
                Core3d,
                distortion_mask
                    .after(main_opaque_pass_3d)
                    .before(main_transparent_pass_3d)
                    .in_set(Core3dSystems::MainPass),
            );
    }
}
