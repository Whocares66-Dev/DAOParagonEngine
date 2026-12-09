//! DADistortionMask.mat's family: what a distortion surface is drawn with.

use bevy::prelude::*;
use bevy::render::render_resource::ShaderType;

/// The uniform block of [`DaoDistortion`], laid out as `shaders/dao_distortion.wesl`'s.
#[derive(ShaderType, Clone, Copy, Debug, PartialEq)]
pub struct DaoDistortionParams {
    /// mml_fdistortion_magnitude, mml_fdistortion_invert, mml_fdistortion_fade_distance,
    /// mml_fdistortion_fade_multiplier.
    pub params: Vec4,
    /// mml_vContactSheetParams (columns, rows, frames), w 1 for DistortionVFX_CS.vsh.
    pub contact_sheet: Vec4,
}

/// DADistortionMask.mat's Particle, Particle_CS and Default semantics with DistortionGeom.psh: what a distortion draw
/// holds, drawn into the DistortionMask target by distortion_mask.rs (not a Bevy `Material`: its draws are the mask's
/// pass of their own, `DistortionDraw`).
#[derive(Asset, TypePath, Clone, Debug)]
pub struct DaoDistortion {
    pub params: DaoDistortionParams,
    /// mml_tDistortion, a normal map (x in alpha, y in green), bound as stored.
    pub distortion: Handle<Image>,
    /// mml_tDistortionModifiers (Default_White where none).
    pub modifiers: Handle<Image>,
    /// A level mesh's DistortionGeom.vsh (position, uv, normal, tangent) in place of an emitter's particle vertex.
    pub geometry: bool,
}
