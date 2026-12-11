//! Terrain.mat's and Vista.mat's families: a terrain tile's ground and the distant scenery.

use crate::render::material::scene_fog::SCENE_FOG;
use crate::render::material::static_mesh::DYNAMIC_LIGHTS;
use crate::render::state::Draw;
use bevy::ecs::system::SystemParamItem;
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, AsBindGroupError, BindGroupBuilder, BindGroupLayout, BindGroupLayoutEntry, ShaderType,
};
use bevy::render::renderer::RenderDevice;
use bevy::render::storage::ShaderBuffer;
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
    /// Which scene's fog the material takes ([`FogScene::uniform`](crate::render::material::scene_fog::FogScene::uniform)): x its row of the shared [`SCENE_FOG`](crate::render::material::scene_fog::SCENE_FOG).
    pub fog_scene: UVec4,
    /// mml_vSpecularColor: the eight layers' specular colour, w the power (0 to 1, 255 w + 1).
    pub specular: [Vec4; 8],
    /// x: which of the game's shaders, [`TerrainModel`].
    pub model: Vec4,
}

/// Terrain.mat's "HighLod" semantic, Terrain1.vsh and Terrain1.psh: a terrain tile's ground,
/// painted from the level's palette by its masks. Every texture is bound as stored (not sRGB).
#[derive(Asset, TypePath, Clone, Debug)]
pub struct DaoTerrain {
    pub params: DaoTerrainParams,
    pub palette: Handle<Image>,
    pub lightmap: Handle<Image>,
    pub mask_v: Handle<Image>,
    pub mask_a: Handle<Image>,
    pub mask_a2: Handle<Image>,
    pub normal_palette: Handle<Image>,
    /// The nearest probe's reflection cube (smpCubemap0).
    pub reflection: Handle<Image>,
    /// Its pass's render state (`render::state::draw`).
    pub state: Draw,
}

#[derive(AsBindGroup)]
pub struct DaoTerrainBindings {
    #[uniform(0)]
    params: DaoTerrainParams,
    #[texture(1)]
    #[sampler(2)]
    palette: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    lightmap: Handle<Image>,
    #[texture(5)]
    #[sampler(6)]
    mask_v: Handle<Image>,
    #[texture(7)]
    #[sampler(8)]
    mask_a: Handle<Image>,
    #[texture(9)]
    #[sampler(10)]
    mask_a2: Handle<Image>,
    #[texture(11)]
    #[sampler(12)]
    normal_palette: Handle<Image>,
    #[texture(13, dimension = "cube")]
    #[sampler(14)]
    reflection: Handle<Image>,
    #[storage(17, read_only, visibility(fragment))]
    dynamic_lights: Handle<ShaderBuffer>,
    #[storage(40, read_only, visibility(fragment))]
    scene_fog: Handle<ShaderBuffer>,
}

impl AsBindGroup for DaoTerrain {
    type Data = Draw;
    type Param = <DaoTerrainBindings as AsBindGroup>::Param;

    fn label() -> &'static str {
        "DaoTerrain"
    }

    fn bind_group_data(&self) -> Draw {
        self.state
    }

    fn build_bind_group(
        &self,
        layout: &BindGroupLayout,
        render_device: &RenderDevice,
        param: &mut SystemParamItem<'_, '_, Self::Param>,
        force_no_bindless: bool,
        output: &mut BindGroupBuilder,
    ) -> Result<(), AsBindGroupError> {
        DaoTerrainBindings {
            params: self.params.clone(),
            palette: self.palette.clone(),
            lightmap: self.lightmap.clone(),
            mask_v: self.mask_v.clone(),
            mask_a: self.mask_a.clone(),
            mask_a2: self.mask_a2.clone(),
            normal_palette: self.normal_palette.clone(),
            reflection: self.reflection.clone(),
            dynamic_lights: DYNAMIC_LIGHTS,
            scene_fog: SCENE_FOG,
        }
        .build_bind_group(layout, render_device, param, force_no_bindless, output)
    }

    fn bind_group_layout_entries(render_device: &RenderDevice, force_no_bindless: bool) -> Vec<BindGroupLayoutEntry> {
        DaoTerrainBindings::bind_group_layout_entries(render_device, force_no_bindless)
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
    /// Which scene's fog the material takes ([`FogScene::uniform`](crate::render::material::scene_fog::FogScene::uniform)): x its row of the shared [`SCENE_FOG`](crate::render::material::scene_fog::SCENE_FOG).
    pub fog_scene: UVec4,
    /// x mml_fOpacityMultiplier.
    pub opacity: Vec4,
}

/// Vista.mat's "Default" semantic, Vista3.vsh and Vista3.psh: the distant scenery, a picture of far country. Every
/// texture is bound as stored (not sRGB).
#[derive(Asset, TypePath, Clone, Debug)]
pub struct DaoVista {
    pub params: DaoVistaParams,
    /// smpLowLodDiffuse, s6.
    pub diffuse: Handle<Image>,
    /// smpLightmap, s1.
    pub lightmap: Handle<Image>,
    /// Its pass's render state (`render::state::draw`).
    pub state: Draw,
}

#[derive(AsBindGroup)]
pub struct DaoVistaBindings {
    #[uniform(0)]
    params: DaoVistaParams,
    #[texture(1)]
    #[sampler(2)]
    diffuse: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    lightmap: Handle<Image>,
    #[storage(40, read_only, visibility(fragment))]
    scene_fog: Handle<ShaderBuffer>,
}

impl AsBindGroup for DaoVista {
    type Data = Draw;
    type Param = <DaoVistaBindings as AsBindGroup>::Param;

    fn label() -> &'static str {
        "DaoVista"
    }

    fn bind_group_data(&self) -> Draw {
        self.state
    }

    fn build_bind_group(
        &self,
        layout: &BindGroupLayout,
        render_device: &RenderDevice,
        param: &mut SystemParamItem<'_, '_, Self::Param>,
        force_no_bindless: bool,
        output: &mut BindGroupBuilder,
    ) -> Result<(), AsBindGroupError> {
        DaoVistaBindings {
            params: self.params.clone(),
            diffuse: self.diffuse.clone(),
            lightmap: self.lightmap.clone(),
            scene_fog: SCENE_FOG,
        }
        .build_bind_group(layout, render_device, param, force_no_bindless, output)
    }

    fn bind_group_layout_entries(render_device: &RenderDevice, force_no_bindless: bool) -> Vec<BindGroupLayoutEntry> {
        DaoVistaBindings::bind_group_layout_entries(render_device, force_no_bindless)
    }
}

draw_state!(DaoVista);

impl Material for DaoVista {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_vista.wesl".into()
    }

    state_pipeline!();
}
