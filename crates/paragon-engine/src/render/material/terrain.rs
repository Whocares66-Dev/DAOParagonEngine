//! Terrain.mat's and Vista.mat's families: a terrain tile's ground and the distant scenery.

use crate::render::material::scene_fog::SCENE_FOG;
use crate::render::material::static_mesh::{DYNAMIC_LIGHTS, SCENE_LIGHTS};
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
    /// x: which of the game's shaders, [`TerrainModel`]. y: 1 where the player has a height map of the palette, z: 1
    /// where they have an occlusion, roughness and metallic map, w: the normal palette's
    /// [`NormalLayout`](paragon_core::rendering::material_instance::NormalLayout). All 0 for the game's own ground.
    pub model: Vec4,
    /// The lowest and highest height of the eight layers in the player's height map, two layers a row.
    pub height_ranges: [Vec4; 4],
    /// Terrain2.vsh c0/c1, the one-based index into SCENE_LIGHTS. Zero means no lamp.
    pub static_lamp: u32,
}

/// Terrain.mat's "HighLod" semantic, Terrain2.vsh and Terrain1.psh: a terrain tile's ground,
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
    /// The authored occlusion, roughness and metallic of the palette's layers, laid out as the palette.
    pub orm: Handle<Image>,
    /// The authored heights of the palette's layers in red, laid out as the palette. Mid grey is the tile's surface.
    pub height: Handle<Image>,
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
    #[storage(16, read_only, visibility(vertex))]
    scene_lights: Handle<ShaderBuffer>,
    #[storage(17, read_only, visibility(fragment))]
    dynamic_lights: Handle<ShaderBuffer>,
    #[texture(18)]
    orm: Handle<Image>,
    #[texture(19)]
    height: Handle<Image>,
    #[storage(40, read_only, visibility(fragment))]
    scene_fog: Handle<ShaderBuffer>,
}

/// Pipeline specialization key for [`DaoTerrain`]: render state plus compile-time `DAO_PBR` / `DAO_HEIGHT`
/// specialization flags so vanilla terrain pays zero PBR or parallax occlusion overhead (#644).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TerrainDrawKey {
    pub draw: Draw,
    pub pbr: bool,
    pub authored_height: bool,
}

impl TerrainDrawKey {
    fn from_material(m: &DaoTerrain) -> Self {
        Self {
            draw: m.state,
            pbr: m.params.model.z > 0.5 || m.params.model.w > 0.5,
            authored_height: m.params.model.y > 0.5,
        }
    }
}

delegate_draw_bindings!(
    DaoTerrain,
    DaoTerrainBindings,
    TerrainDrawKey,
    |m| TerrainDrawKey::from_material(m),
    |m| DaoTerrainBindings {
        params: m.params.clone(),
        palette: m.palette.clone(),
        lightmap: m.lightmap.clone(),
        mask_v: m.mask_v.clone(),
        mask_a: m.mask_a.clone(),
        mask_a2: m.mask_a2.clone(),
        normal_palette: m.normal_palette.clone(),
        reflection: m.reflection.clone(),
        scene_lights: SCENE_LIGHTS,
        dynamic_lights: DYNAMIC_LIGHTS,
        orm: m.orm.clone(),
        height: m.height.clone(),
        scene_fog: SCENE_FOG,
    }
);

draw_state!(DaoTerrain);

impl Material for DaoTerrain {
    fn vertex_shader() -> ShaderRef {
        Self::fragment_shader()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_terrain.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        self.state.alpha_mode()
    }

    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        specialize_terrain_pipeline(descriptor, key.mesh_key, &key.bind_group_data);
        Ok(())
    }
}

/// Cast terrain shadows from both sides of a ridge. The camera's depth and color passes
/// must cull the same faces. Otherwise a camera under the terrain sees depth from the
/// underside with no corresponding color, hiding the scene beyond it.
fn specialize_terrain_pipeline(
    descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
    mesh_key: bevy::pbr::MeshPipelineKey,
    key: &TerrainDrawKey,
) {
    crate::render::state::apply(descriptor, &key.draw);
    crate::render::material::apply_opaque_no_discard(descriptor, mesh_key);
    crate::render::material::apply_pbr_and_height(descriptor, key.pbr, key.authored_height);
    if super::is_shadow_pass(descriptor, mesh_key) {
        descriptor.primitive.cull_mode = None;
    }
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

delegate_draw_bindings!(DaoVista, DaoVistaBindings, |m| DaoVistaBindings {
    params: m.params.clone(),
    diffuse: m.diffuse.clone(),
    lightmap: m.lightmap.clone(),
    scene_fog: SCENE_FOG,
});

draw_state!(DaoVista);

impl Material for DaoVista {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon_engine/render/shaders/dao_vista.wesl".into()
    }

    state_pipeline!();
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::render::render_resource::{
        ColorTargetState, DepthStencilState, Face, FragmentState, MultisampleState, PrimitiveState,
        RenderPipelineDescriptor, StencilState, TextureFormat, VertexState,
    };
    use bevy::shader::ShaderDefVal;

    #[test]
    fn terrain_only_casts_two_sided_into_shadow_maps() {
        use bevy::pbr::MeshPipelineKey as Key;

        let mut shaders = Assets::<Shader>::default();
        let dummy = shaders.add(Shader::from_wgsl(
            "@vertex fn vs() -> @builtin(position) vec4<f32> { return vec4<f32>(0.0); }",
            "dummy.wgsl",
        ));
        let mut draw = Draw::opaque();
        draw.cull = Some(Face::Back);

        let base_descriptor = |prepass: bool, has_fragment: bool| RenderPipelineDescriptor {
            label: None,
            layout: Vec::new(),
            immediate_size: 0,
            vertex: VertexState {
                shader: dummy.clone(),
                shader_defs: if prepass {
                    vec![ShaderDefVal::Bool("PREPASS_PIPELINE".into(), true)]
                } else {
                    Vec::new()
                },
                entry_point: None,
                constants: Vec::new(),
                buffers: Vec::new(),
            },
            primitive: PrimitiveState {
                cull_mode: Some(Face::Back),
                ..default()
            },
            depth_stencil: Some(DepthStencilState {
                format: TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(bevy::render::render_resource::CompareFunction::GreaterEqual),
                stencil: StencilState::default(),
                bias: Default::default(),
            }),
            multisample: MultisampleState::default(),
            fragment: has_fragment.then(|| FragmentState {
                shader: dummy.clone(),
                shader_defs: Vec::new(),
                entry_point: None,
                constants: Vec::new(),
                targets: vec![Some(ColorTargetState {
                    format: TextureFormat::Rgba16Float,
                    blend: None,
                    write_mask: bevy::render::render_resource::ColorWrites::ALL,
                })],
            }),
            zero_initialize_workgroup_memory: true,
        };

        let draw_key = TerrainDrawKey {
            draw,
            pbr: false,
            authored_height: false,
        };
        let depth = Key::DEPTH_PREPASS;
        let mut main_pass = base_descriptor(false, true);
        specialize_terrain_pipeline(&mut main_pass, depth | Key::VIEW_PROJECTION_PERSPECTIVE, &draw_key);
        assert_eq!(main_pass.primitive.cull_mode, Some(Face::Back));
        let main_defs = &main_pass.fragment.as_ref().unwrap().shader_defs;
        assert!(!main_defs.iter().any(
            |d| matches!(d, ShaderDefVal::Bool(n, true) if n == super::super::DAO_PBR || n == super::super::DAO_HEIGHT)
        ));

        let mut pbr_height_pass = base_descriptor(false, true);
        specialize_terrain_pipeline(
            &mut pbr_height_pass,
            depth | Key::VIEW_PROJECTION_PERSPECTIVE,
            &TerrainDrawKey {
                draw,
                pbr: true,
                authored_height: true,
            },
        );
        let pbr_defs = &pbr_height_pass.fragment.as_ref().unwrap().shader_defs;
        assert!(
            pbr_defs
                .iter()
                .any(|d| matches!(d, ShaderDefVal::Bool(n, true) if n == super::super::DAO_PBR))
        );
        assert!(
            pbr_defs
                .iter()
                .any(|d| matches!(d, ShaderDefVal::Bool(n, true) if n == super::super::DAO_HEIGHT))
        );

        for key in [depth, depth | Key::NORMAL_PREPASS, depth | Key::MOTION_VECTOR_PREPASS] {
            let mut camera = base_descriptor(true, key != depth);
            specialize_terrain_pipeline(&mut camera, key, &draw_key);
            assert_eq!(camera.primitive.cull_mode, main_pass.primitive.cull_mode, "{key:?}");
        }

        for projection in [Key::VIEW_PROJECTION_PERSPECTIVE, Key::VIEW_PROJECTION_ORTHOGRAPHIC] {
            let mut shadow_pass = base_descriptor(true, false);
            specialize_terrain_pipeline(&mut shadow_pass, depth | projection, &draw_key);
            assert_eq!(shadow_pass.primitive.cull_mode, None, "{projection:?}");
        }
    }

    #[test]
    fn dao_sample_lightmap_gates_bicubic_filtering_on_enhanced_relief() {
        use crate::render::shader_validation::{LinkedShaderCache, msl_2_1_options, validate_and_lower_with_caps};
        use naga::valid::Capabilities;

        let mut harness = LinkedShaderCache::new();
        let caller_id = harness.register(
            r#"import paragon_engine::render::shaders::dao_common::dao_sample_lightmap;
@group(0) @binding(0) var lm_texture: texture_2d<f32>;
@group(0) @binding(1) var lm_sampler: sampler;
@fragment
fn fragment(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    return dao_sample_lightmap(lm_texture, lm_sampler, uv, vec4<f32>(0.0, 0.0, 1.0, 1.0));
}"#,
            "shaders/lightmap_caller.wesl",
        );

        let mat_group = ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3);
        let check_samples =
            |m: &crate::render::shader_validation::LinkedModule, func, grad_func, tex, relief, label: &str| {
                let active_fn = if relief {
                    assert!(m.calls(func, grad_func), "{label}: {func} -> {grad_func}");
                    grad_func
                } else {
                    func
                };
                assert_eq!(m.calls(active_fn, "dao_bicubic_lightmap_taps"), relief, "{label}");
                assert_eq!(
                    m.sample_count(active_fn, tex, |lvl, _| matches!(
                        lvl,
                        naga::SampleLevel::Gradient { .. }
                    )),
                    if relief { 4 } else { 0 },
                    "{label}"
                );
                assert_eq!(
                    m.sample_count(active_fn, tex, |lvl, _| matches!(lvl, naga::SampleLevel::Auto)),
                    if relief { 0 } else { 1 },
                    "{label}"
                );
            };

        for relief in [false, true] {
            let label = format!("lightmap_caller (relief={relief})");
            let wgsl = harness.link(
                caller_id,
                &[ShaderDefVal::Bool("ENHANCED_RELIEF".into(), relief)],
                &label,
            );
            let m = validate_and_lower_with_caps(&label, &wgsl, Capabilities::empty(), msl_2_1_options());
            check_samples(
                &m,
                "dao_sample_lightmap",
                "dao_sample_lightmap_grad",
                None,
                relief,
                &label,
            );

            let t_defs = [mat_group.clone(), ShaderDefVal::Bool("ENHANCED_RELIEF".into(), relief)];
            let tr = harness.link_module("dao_terrain.wesl", include_str!("../shaders/dao_terrain.wesl"), &t_defs);
            for fn_name in ["fragment", "terrain3"] {
                assert!(tr.calls(fn_name, "dao_sample_lightmap") && !tr.calls(fn_name, "dao_bicubic_lightmap_taps"));
            }
            check_samples(
                &tr,
                "dao_sample_lightmap",
                "dao_sample_lightmap_grad",
                None,
                relief,
                "dao_terrain",
            );

            // Non-bindless `dao_static` delegates to `dao_sample_lightmap`; bindless inlines bicubic taps
            // directly on `bindless_textures_2d[...]` inside `sample_lightmap_grad` to avoid Naga's
            // SPIR-V `OpFunctionCall` mismatch on `binding_array` arguments.
            for bindless in [false, true] {
                let s_defs = [
                    mat_group.clone(),
                    ShaderDefVal::Bool("BINDLESS".into(), bindless),
                    ShaderDefVal::Bool("ENHANCED_RELIEF".into(), relief),
                ];
                let st = harness.link_module("dao_static.wesl", include_str!("../shaders/dao_static.wesl"), &s_defs);
                if bindless {
                    assert!(!st.calls("sample_lightmap", "dao_sample_lightmap"));
                    check_samples(
                        &st,
                        "sample_lightmap",
                        "sample_lightmap_grad",
                        Some("bindless_textures_2d"),
                        relief,
                        "dao_static_bindless",
                    );
                } else {
                    assert!(st.calls("sample_lightmap", "dao_sample_lightmap"));
                    assert!(!st.calls("sample_lightmap", "dao_bicubic_lightmap_taps"));
                    check_samples(
                        &st,
                        "dao_sample_lightmap",
                        "dao_sample_lightmap_grad",
                        None,
                        relief,
                        "dao_static",
                    );
                }
            }
        }
    }
}
