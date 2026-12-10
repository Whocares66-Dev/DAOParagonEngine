//! DADistortionMask.mat and Weapontrail.mat (Pass 1) distortion family: what a distortion surface is drawn with.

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

/// Which vertex shader and normal-map dimension in `shaders/dao_distortion.wesl` draws a [`DaoDistortion`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DistortionKind {
    /// `DistortionVFX.vsh` / `DistortionVFX_CS.vsh` + `DistortionGeom.psh`: emitter particle quads, 2D normal map.
    #[default]
    Particle,
    /// `DistortionGeom.vsh` + `DistortionGeom.psh`: level/prop geometry mesh, 2D normal map.
    Geometry,
    /// `DistortionWpnTrl.vsh` + `DistortionGeomVol.psh`: weapon-trail ribbon, 3D volume normal map (`Weapontrail.mat`
    /// Pass 1).
    WeaponTrail,
}

/// DADistortionMask.mat's Particle, Particle_CS and Default semantics (`DistortionGeom.psh`) and Weapontrail.mat's
/// Pass 1 (`DistortionWpnTrl.vsh` + `DistortionGeomVol.psh`): what a distortion draw holds, drawn into the
/// DistortionMask target by distortion_mask.rs (not a Bevy `Material`: its draws are the mask's pass of their own,
/// `DistortionDraw`).
#[derive(Asset, TypePath, Clone, Debug)]
pub struct DaoDistortion {
    pub params: DaoDistortionParams,
    /// `mml_tDistortion` (2D) or `mml_tDistortionVolume` (3D for [`DistortionKind::WeaponTrail`]), bound as stored.
    pub distortion: Handle<Image>,
    /// `mml_tDistortionModifiers` (`Default_White` where none).
    pub modifiers: Handle<Image>,
    pub kind: DistortionKind,
}
