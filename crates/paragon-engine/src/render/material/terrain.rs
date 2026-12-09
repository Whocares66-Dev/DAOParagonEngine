//! Terrain.mat's and Vista.mat's families: a terrain tile's ground and the distant scenery.

use crate::render::shadow::compute::NEAR_COVER_IMAGE;
use crate::render::state::Draw;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

/// The uniform block of [`DaoTerrain`], laid out as `shaders/dao_terrain.wesl`'s `DaoTerrain`.
#[derive(ShaderType, Clone, Debug, Default)]
pub struct DaoTerrainParams {
    pub lightmap_offset_scale: Vec4,
    pub ambient: Vec4,
    pub sun_direction: Vec4,
    pub sun_color: Vec4,
    /// mml_vPalette_dimensions: a cell's width and height, the palette's columns and rows.
    pub palette_dimensions: Vec4,
    /// mml_vPalette_parameters: a cell's border's width and height, its inside's width and height.
    pub palette_parameters: Vec4,
    /// mml_mUVScaleValues' first two rows: the eight layers' tiling.
    pub uv_scale: [Vec4; 2],
    pub fog_colour: Vec4,
    pub fog: Vec4,
    /// mml_vSpecularColor: the eight layers' specular colour, w the power (0 to 1, 255 w + 1).
    pub specular: [Vec4; 8],
    /// x: which of the game's shaders, [`TerrainModel`].
    pub model: Vec4,
}

/// Terrain.mat's "HighLod" semantic, Terrain1.vsh and Terrain1.psh: a terrain tile's ground,
/// painted from the level's palette by its masks. Every texture is bound as stored (not sRGB).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(Draw)]
pub struct DaoTerrain {
    #[uniform(0)]
    #[texture(15, visibility(fragment))]
    #[sampler(16, visibility(fragment))]
    pub params: DaoTerrainParams,
    #[texture(1)]
    #[sampler(2)]
    pub palette: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub lightmap: Handle<Image>,
    #[texture(5)]
    #[sampler(6)]
    pub mask_v: Handle<Image>,
    #[texture(7)]
    #[sampler(8)]
    pub mask_a: Handle<Image>,
    #[texture(9)]
    #[sampler(10)]
    pub mask_a2: Handle<Image>,
    #[texture(11)]
    #[sampler(12)]
    pub normal_palette: Handle<Image>,
    /// The nearest probe's reflection cube (smpCubemap0).
    #[texture(13, dimension = "cube")]
    #[sampler(14)]
    pub reflection: Handle<Image>,
    /// Its pass's render state (`render::state::draw`).
    pub state: Draw,
}

// AsBindGroup resolves the shared image without another field on every material instance.
impl From<&DaoTerrainParams> for Option<&Handle<Image>> {
    fn from(_: &DaoTerrainParams) -> Self {
        Some(&NEAR_COVER_IMAGE)
    }
}

draw_state!(DaoTerrain);

impl Material for DaoTerrain {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_terrain.wesl".into()
    }

    state_pipeline!();
}

/// The uniform block of [`DaoVista`], laid out as `shaders/dao_vista.wesl`'s `DaoVista`.
#[derive(ShaderType, Clone, Debug, Default)]
pub struct DaoVistaParams {
    pub ambient: Vec4,
    pub sun_direction: Vec4,
    pub sun_color: Vec4,
    pub fog_colour: Vec4,
    pub fog: Vec4,
    /// x mml_fOpacityMultiplier.
    pub opacity: Vec4,
}

/// Vista.mat's "Default" semantic, Vista3.vsh and Vista3.psh: the distant scenery, a picture of far country. Every
/// texture is bound as stored (not sRGB).
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(Draw)]
pub struct DaoVista {
    #[uniform(0)]
    pub params: DaoVistaParams,
    /// smpLowLodDiffuse, s6.
    #[texture(1)]
    #[sampler(2)]
    pub diffuse: Handle<Image>,
    /// smpLightmap, s1.
    #[texture(3)]
    #[sampler(4)]
    pub lightmap: Handle<Image>,
    /// Its pass's render state (`render::state::draw`).
    pub state: Draw,
}

draw_state!(DaoVista);

impl Material for DaoVista {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_vista.wesl".into()
    }

    state_pipeline!();
}
