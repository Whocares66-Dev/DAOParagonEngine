//! Water.mat's and Lava.mat's families: water planes, flowing water and lava.

use crate::render::material::scene_fog::SCENE_FOG;
use crate::render::ssr::WATER_SSR_SCENE_IMAGE;
use crate::render::state::Draw;
use bevy::ecs::system::SystemParamItem;
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, AsBindGroupError, BindGroupBuilder, BindGroupLayout, BindGroupLayoutEntry, ShaderType,
};
use bevy::render::renderer::RenderDevice;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

/// Water keeps the light direction in DAO's axes and takes the area's decoded sun colour.
pub(crate) fn water_sun_uniforms((direction, colour): (Vec3, Vec3)) -> (Vec4, Vec4) {
    (direction.normalize_or_zero().extend(1.0), colour.extend(1.0))
}

/// The uniform block of [`DaoWater`], laid out as `shaders/dao_water.wesl`'s `DaoWater`.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct DaoWaterParams {
    /// mml_vSkyParams[0..3].
    pub sky: [Vec4; 4],
    /// g_vLightParams[2]: the way the sun's light travels, in the game's axes.
    pub sun_direction: Vec4,
    /// g_vLightParams[3].
    pub sun_color: Vec4,
    /// mat_vVSHWaterParams.
    pub vsh: [Vec4; 3],
    /// mat_vPSHWaterParams.
    pub psh: [Vec4; 2],
    /// Which scene's fog the material takes ([`FogScene::uniform`](crate::render::material::scene_fog::FogScene::uniform)): x its row of the shared [`SCENE_FOG`](crate::render::material::scene_fog::SCENE_FOG).
    pub fog_scene: UVec4,
    /// mml_vWaterFogParams: x the density, y the least kept (a stand-in, see level.rs).
    pub water_fog: Vec4,
    /// The vertex colour the water's meshes lack: Direct3D's (0, 0, 0, 1).
    pub vertex_colour: Vec4,
    /// x 1 for Water0 (a sun highlight), 0 for Water0NoSpec.
    pub variant: Vec4,
}

/// Water.mat's "Default" and "NoSpec" semantics: Water0.vsh with Water0.psh or Water0NoSpec.psh
/// (`shaders/dao_water.wesl`), blended over what is behind. Drawn under Water.sta: not culled, depth written, a slope
/// bias.
#[derive(Asset, TypePath, Clone, Debug)]
pub struct DaoWater {
    pub params: DaoWaterParams,
    pub normal_map: Handle<Image>,
    /// The nearest probe's reflection cube (smpCubemap0).
    pub reflection: Handle<Image>,
    /// Its draw group's bias ([`order_bias`]).
    pub order: f32,
    /// Its pass's render state (`render::state::draw`).
    pub state: crate::render::state::Draw,
}

#[derive(AsBindGroup)]
pub struct DaoWaterBindings {
    #[uniform(0)]
    params: DaoWaterParams,
    #[texture(1)]
    #[sampler(2)]
    normal_map: Handle<Image>,
    #[texture(3, dimension = "cube")]
    #[sampler(4)]
    reflection: Handle<Image>,
    #[texture(5, visibility(fragment))]
    #[sampler(6, visibility(fragment))]
    ssr_scene: Handle<Image>,
    #[storage(40, read_only, visibility(fragment))]
    scene_fog: Handle<ShaderBuffer>,
}

impl AsBindGroup for DaoWater {
    type Data = Draw;
    type Param = <DaoWaterBindings as AsBindGroup>::Param;

    fn label() -> &'static str {
        "DaoWater"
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
        DaoWaterBindings {
            params: self.params,
            normal_map: self.normal_map.clone(),
            reflection: self.reflection.clone(),
            ssr_scene: WATER_SSR_SCENE_IMAGE.clone(),
            scene_fog: SCENE_FOG,
        }
        .build_bind_group(layout, render_device, param, force_no_bindless, output)
    }

    fn bind_group_layout_entries(render_device: &RenderDevice, force_no_bindless: bool) -> Vec<BindGroupLayoutEntry> {
        DaoWaterBindings::bind_group_layout_entries(render_device, force_no_bindless)
    }
}

draw_state!(DaoWater);

impl Material for DaoWater {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_water.wesl".into()
    }

    state_pipeline!();

    /// `WaterPlanes`, before the transparent geometry and the emitters ([`order_bias`]).
    fn depth_bias(&self) -> f32 {
        self.order
    }
}

/// The uniform block of [`DaoFlowingWater`], laid out as `shaders/dao_flowing_water.wesl`'s.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct DaoFlowingWaterParams {
    /// g_vLightParams[2]: the way the sun's light travels, in the game's axes.
    pub sun_direction: Vec4,
    /// g_vLightParams[3].
    pub sun_color: Vec4,
    /// mat_vVSHWaterParams.
    pub vsh: [Vec4; 3],
    /// mat_vPSHWaterParams.
    pub psh: [Vec4; 2],
    /// mml_vVSHWaterDiffuseParams.
    pub diffuse: [Vec4; 2],
    /// mml_vVSHWaterAlphaMaskParams.
    pub mask: Vec4,
    /// Which scene's fog the material takes ([`FogScene::uniform`](crate::render::material::scene_fog::FogScene::uniform)): x its row of the shared [`SCENE_FOG`](crate::render::material::scene_fog::SCENE_FOG).
    pub fog_scene: UVec4,
    /// mml_vWaterFogParams: x the density, y the least kept.
    pub water_fog: Vec4,
    /// The vertex colour a mesh lacks: Direct3D's (0, 0, 0, 1).
    pub vertex_colour: Vec4,
}

/// Water.mat's "FlowingWater" semantic: WaterFlowing0.vsh with WaterFlowing0.psh
/// (`shaders/dao_flowing_water.wesl`), blended over what is behind. Its distortion pass is not here.
#[derive(Asset, TypePath, Clone, Debug)]
pub struct DaoFlowingWater {
    pub params: DaoFlowingWaterParams,
    pub normal_map: Handle<Image>,
    /// The nearest probe's reflection cube (smpCubemap0).
    pub reflection: Handle<Image>,
    /// smpDecal: the foam (mml_tDecal).
    pub decal: Handle<Image>,
    /// smpWaterMask (mml_tWaterMask).
    pub water_mask: Handle<Image>,
    /// Its draw group's bias ([`order_bias`]).
    pub order: f32,
    /// Its pass's render state (`render::state::draw`).
    pub state: Draw,
}

#[derive(AsBindGroup)]
pub struct DaoFlowingWaterBindings {
    #[uniform(0)]
    params: DaoFlowingWaterParams,
    #[texture(1)]
    #[sampler(2)]
    normal_map: Handle<Image>,
    #[texture(3, dimension = "cube")]
    #[sampler(4)]
    reflection: Handle<Image>,
    #[texture(5)]
    #[sampler(6)]
    decal: Handle<Image>,
    #[texture(7)]
    #[sampler(8)]
    water_mask: Handle<Image>,
    #[texture(9, visibility(fragment))]
    #[sampler(10, visibility(fragment))]
    ssr_scene: Handle<Image>,
    #[storage(40, read_only, visibility(fragment))]
    scene_fog: Handle<ShaderBuffer>,
}

impl AsBindGroup for DaoFlowingWater {
    type Data = Draw;
    type Param = <DaoFlowingWaterBindings as AsBindGroup>::Param;

    fn label() -> &'static str {
        "DaoFlowingWater"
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
        DaoFlowingWaterBindings {
            params: self.params,
            normal_map: self.normal_map.clone(),
            reflection: self.reflection.clone(),
            decal: self.decal.clone(),
            water_mask: self.water_mask.clone(),
            ssr_scene: WATER_SSR_SCENE_IMAGE.clone(),
            scene_fog: SCENE_FOG,
        }
        .build_bind_group(layout, render_device, param, force_no_bindless, output)
    }

    fn bind_group_layout_entries(render_device: &RenderDevice, force_no_bindless: bool) -> Vec<BindGroupLayoutEntry> {
        DaoFlowingWaterBindings::bind_group_layout_entries(render_device, force_no_bindless)
    }
}

draw_state!(DaoFlowingWater);

impl Material for DaoFlowingWater {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_flowing_water.wesl".into()
    }

    state_pipeline!();

    /// `WaterPlanes` or, with the distortion class, `DistortionDiffuse_Water`: either way before the transparent
    /// geometry and the emitters ([`order_bias`]).
    fn depth_bias(&self) -> f32 {
        self.order
    }
}

/// The uniform block of [`DaoLava`], laid out as `shaders/dao_lava.wesl`'s.
#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct DaoLavaParams {
    /// mml_vLavaTint.
    pub tint: Vec4,
    /// x mml_fLavaBrightness, y mml_fLavaContrast.
    pub lava: Vec4,
    /// mml_vUVScrollSpeed.
    pub scroll: Vec4,
    /// mml_vMaskUVScrollSpeed.
    pub mask_scroll: Vec4,
    /// The vertex colour a mesh lacks: Direct3D's (0, 0, 0, 1).
    pub vertex_colour: Vec4,
}

/// Lava.mat's "Opaque" semantic: Lava0.vsh with Lava0.psh (`shaders/dao_lava.wesl`), opaque and unlit.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(Draw)]
pub struct DaoLava {
    #[uniform(0)]
    pub params: DaoLavaParams,
    /// smpDecal (mml_tDiffuse).
    #[texture(1)]
    #[sampler(2)]
    pub decal: Handle<Image>,
    /// smpLavaNoise (mml_tNoise).
    #[texture(3)]
    #[sampler(4)]
    pub noise: Handle<Image>,
    /// Its pass's render state (`render::state::draw`).
    pub state: Draw,
}

draw_state!(DaoLava);

impl Material for DaoLava {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_lava.wesl".into()
    }

    state_pipeline!();
}
