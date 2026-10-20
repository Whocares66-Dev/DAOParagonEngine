//! da_dof, the game's depth of field, for the vanilla path (#32): the frame effect (layer 5, ahead of da_bloom) that
//! conversations and cutscenes switch on, its passes as `da_dof.ffx.xml` gives them and its shaders ported
//! (shaders/dao_dof.wesl). Run from frame.rs ahead of the bloom, as the game orders them.
//!
//! The parameters are an AFBE action's of a cutscene (cutscene.rs: `Dof::of_action`, each parameter by name through its
//! curve). The scene's distance is the main pass's depth buffer here; the game writes it into a second target
//! (oC1) that its shaders encode, and the effect decodes (dao_dof.wesl says how).
//!
//! Not read, so not ported (DAOLib's FRAME_EFFECTS.md has neither): the value of `scene_focalplane` (what the distance is
//! clamped to; the camera's far plane stands in, `FOCAL_PLANE`), and how a conversation with no cut chooses a row of
//! conversation_dof_values.gda (the lines read so far carry their own AFBE).

use crate::frame::GameFrameEffects;
use bevy::core_pipeline::FullscreenShader;
use bevy::prelude::*;
use bevy::render::render_resource::binding_types::{
    sampler, texture_2d, texture_depth_2d_multisampled, uniform_buffer,
};
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, CachedRenderPipelineId,
    ColorTargetState, ColorWrites, Extent3d, FilterMode, FragmentState, Operations, PipelineCache,
    RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor, Sampler, SamplerBindingType,
    SamplerDescriptor, ShaderStages, TextureAspect, TextureDescriptor, TextureDimension, TextureFormat,
    TextureSampleType, TextureUsages, TextureView, TextureViewDescriptor,
};
use bevy::render::renderer::{RenderContext, RenderDevice};
use bevy::render::texture::{CachedTexture, TextureCache};
use bevy::render::view::{ViewDepthStencilTexture, ViewTarget};
use bevy::shader::Shader;
use std::collections::HashMap;

/// What `scene_focalplane` is (the distance the scene's second target is saturated to): the engine's own value, set at
/// the frame's start by 0x0045EEE0 (FRAME_EFFECTS.md), whose number was not read. The camera's far plane stands in.
pub const FOCAL_PLANE: f32 = 4000.0;

/// The parameters of da_dof, each clamped to its `range` in the effect's file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dof {
    pub focus_distance: f32,
    pub focal_radius: f32,
    pub near_fade: f32,
    pub far_fade: f32,
    pub weight_blur: f32,
    pub artifact_blur: f32,
    pub max_blur: f32,
    pub render_blur_radius: f32,
}

impl Dof {
    /// The effect's defaults (da_dof.ffx.xml).
    pub fn defaults() -> Self {
        Self {
            focus_distance: 5.0,
            focal_radius: 2.0,
            near_fade: 1.0,
            far_fade: 1.0,
            weight_blur: 2.0,
            artifact_blur: 1.3,
            max_blur: 1.0,
            render_blur_radius: 0.0,
        }
    }

    /// An AFBE action's parameters at a time: each named parameter's curve sampled, the rest the defaults.
    pub fn of_parameters(parameters: &[daolib_sys::EffectParameter], mut value: impl FnMut(usize) -> f32) -> Self {
        let mut out = Self::defaults();
        for p in parameters {
            let v = p.curve.map_or(p.value, &mut value);
            match p.name.as_str() {
                "FocusDistance" => out.focus_distance = v.clamp(0.0, 100.0),
                "FocalRadius" => out.focal_radius = v.clamp(0.1, 100.0),
                "NearFade" => out.near_fade = v.clamp(0.0, 10.0),
                "FarFade" => out.far_fade = v.clamp(0.0, 10.0),
                "WeightBlur" => out.weight_blur = v.clamp(0.0, 2.0),
                "ArtifactBlur" => out.artifact_blur = v.clamp(0.0, 50.0),
                "MaxBlur" => out.max_blur = v.clamp(0.0, 1.0),
                "RenderBlurRadius" => out.render_blur_radius = v.clamp(0.0, 1.0),
                _ => {}
            }
        }
        out
    }

    /// Into the frame effects' uniform: dof_a, dof_b and dof_c's flag (1 where it runs).
    pub fn apply(self, effects: &mut GameFrameEffects) {
        effects.dof_a = Vec4::new(self.focus_distance, self.focal_radius, self.near_fade, self.far_fade);
        effects.dof_b = Vec4::new(
            self.weight_blur,
            self.artifact_blur,
            self.max_blur,
            self.render_blur_radius,
        );
        effects.dof_c.x = 1.0;
        effects.dof_c.z = FOCAL_PLANE;
    }
}

/// The passes, by the shader's entry point.
const PASSES: [&str; 5] = ["dof_downsample", "dof_hblur", "dof_vblur", "dof_small", "dof_compose"];

/// The stages' half-size targets: the game's A8R8G8B8.
const HALF: TextureFormat = TextureFormat::Rgba8Unorm;

#[derive(Resource)]
pub struct DofPipelines {
    layout: BindGroupLayoutDescriptor,
    point: Sampler,
    shader: Handle<Shader>,
    vertex: bevy::render::render_resource::VertexState,
    ids: HashMap<(&'static str, TextureFormat), CachedRenderPipelineId>,
}

pub fn init_pipelines(
    mut commands: Commands,
    device: Res<RenderDevice>,
    assets: Res<AssetServer>,
    fullscreen: Res<FullscreenShader>,
) {
    let layout = BindGroupLayoutDescriptor::new(
        "dao_dof_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                texture_2d(TextureSampleType::Float { filterable: true }),
                texture_2d(TextureSampleType::Float { filterable: true }),
                texture_depth_2d_multisampled(),
                sampler(SamplerBindingType::Filtering),
                uniform_buffer::<GameFrameEffects>(true),
            ),
        ),
    );
    // Every sample of the effect is a point sample, clamped at the edges (the states' TEXFILT_POINT, TEXADD_CLAMP).
    let point = device.create_sampler(&SamplerDescriptor {
        mag_filter: FilterMode::Nearest,
        min_filter: FilterMode::Nearest,
        ..default()
    });
    commands.insert_resource(DofPipelines {
        layout,
        point,
        shader: assets.load("embedded://paragon/shaders/dao_dof.wesl"),
        vertex: fullscreen.to_vertex_state(),
        ids: HashMap::new(),
    });
}

pub fn prepare_pipelines(
    mut pipelines: ResMut<DofPipelines>,
    cache: Res<PipelineCache>,
    views: Query<&ViewTarget, With<GameFrameEffects>>,
) {
    for view in &views {
        let frame = view.main_texture_format();
        for (i, pass) in PASSES.into_iter().enumerate() {
            let format = if i < 4 { HALF } else { frame };
            if pipelines.ids.contains_key(&(pass, format)) {
                continue;
            }
            let descriptor = RenderPipelineDescriptor {
                label: Some(format!("dao_dof_{pass}").into()),
                layout: vec![pipelines.layout.clone()],
                vertex: pipelines.vertex.clone(),
                fragment: Some(FragmentState {
                    shader: pipelines.shader.clone(),
                    entry_point: Some(pass.into()),
                    targets: vec![Some(ColorTargetState {
                        format,
                        blend: None,
                        write_mask: ColorWrites::ALL,
                    })],
                    ..default()
                }),
                ..default()
            };
            let id = cache.queue_render_pipeline(descriptor);
            pipelines.ids.insert((pass, format), id);
        }
    }
}

/// da_dof's DOFDownsampledCoC, DOFBlurredA and DOFBlurredB: half the frame's size.
#[derive(Component)]
pub struct DofTargets {
    downsampled: CachedTexture,
    blurred_a: CachedTexture,
    blurred_b: CachedTexture,
}

pub fn prepare_targets(
    mut commands: Commands,
    mut textures: ResMut<TextureCache>,
    device: Res<RenderDevice>,
    views: Query<(Entity, &ViewTarget), With<GameFrameEffects>>,
) {
    for (entity, view) in &views {
        let size = view.main_texture().size();
        let mut make = |label| {
            textures.get(
                &device,
                TextureDescriptor {
                    label: Some(label),
                    size: Extent3d {
                        width: (size.width / 2).max(1),
                        height: (size.height / 2).max(1),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format: HALF,
                    usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
            )
        };
        commands.entity(entity).insert(DofTargets {
            downsampled: make("dao_dof_downsampled_coc"),
            blurred_a: make("dao_dof_blurred_a"),
            blurred_b: make("dao_dof_blurred_b"),
        });
    }
}

/// The depth buffer's depth as a view the effect reads, where it was made to be read (main.rs gives the camera
/// TEXTURE_BINDING) and holds the samples the shader declares (the vanilla camera's four).
pub fn depth_view(depth: &ViewDepthStencilTexture) -> Option<TextureView> {
    let texture = depth.texture();
    (texture.sample_count() > 1 && texture.usage().contains(TextureUsages::TEXTURE_BINDING)).then(|| {
        texture.create_view(&TextureViewDescriptor {
            label: Some("dao_dof_depth"),
            aspect: TextureAspect::DepthOnly,
            ..default()
        })
    })
}

/// da_dof over the frame, if its pipelines are ready: the stages in the order of the effect's file, the last one
/// into the frame's next buffer (`target.post_process_write()`).
pub fn run(
    ctx: &mut RenderContext,
    pipelines: &DofPipelines,
    cache: &PipelineCache,
    target: &ViewTarget,
    targets: &DofTargets,
    depth: &TextureView,
    uniforms: &bevy::render::render_resource::BindingResource,
    index: u32,
) {
    let frame = target.main_texture_format();
    let get = |pass: &'static str, format| {
        pipelines
            .ids
            .get(&(pass, format))
            .and_then(|id| cache.get_render_pipeline(*id))
    };
    let (Some(downsample), Some(hblur), Some(vblur), Some(small), Some(compose)) = (
        get("dof_downsample", HALF),
        get("dof_hblur", HALF),
        get("dof_vblur", HALF),
        get("dof_small", HALF),
        get("dof_compose", frame),
    ) else {
        return;
    };
    let layout = cache.get_bind_group_layout(&pipelines.layout);
    let pass = |ctx: &mut RenderContext,
                pipeline: &bevy::render::render_resource::RenderPipeline,
                first: &TextureView,
                second: &TextureView,
                into: &TextureView| {
        let group: BindGroup = ctx.render_device().create_bind_group(
            "dao_dof_group",
            &layout,
            &BindGroupEntries::sequential((first, second, depth, &pipelines.point, uniforms.clone())),
        );
        let mut pass = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
            label: Some("dao_dof_pass"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: into,
                depth_slice: None,
                resolve_target: None,
                ops: Operations::default(),
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[index]);
        pass.draw(0..3, 0..1);
    };
    let (down, a, b) = (
        &targets.downsampled.default_view,
        &targets.blurred_a.default_view,
        &targets.blurred_b.default_view,
    );
    let main = target.main_texture_view().clone();
    pass(ctx, downsample, &main, &main, down);
    pass(ctx, hblur, down, down, a);
    pass(ctx, vblur, a, down, b);
    pass(ctx, small, b, b, a);
    let write = target.post_process_write();
    pass(ctx, compose, write.source, a, write.destination);
}
