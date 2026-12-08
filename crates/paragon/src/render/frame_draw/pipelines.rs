//! Layouts and cached pipeline variants for the frame's raster and compute passes.

use super::{Blend, Family, PassValues, SEMANTICS, dispatch};
use bevy::core_pipeline::FullscreenShader;
use bevy::prelude::*;
use bevy::render::render_resource::binding_types::{
    sampler, texture_2d, texture_depth_2d, texture_depth_2d_multisampled, texture_storage_2d, uniform_buffer,
};
use bevy::render::render_resource::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent, BlendFactor, BlendOperation, BlendState,
    CachedComputePipelineId, CachedRenderPipelineId, ColorTargetState, ColorWrites, ComputePipelineDescriptor,
    DynamicUniformBuffer, Extent3d, FilterMode, FragmentState, PipelineCache, RenderPipelineDescriptor, Sampler,
    SamplerBindingType, SamplerDescriptor, ShaderStages, StorageTextureAccess, TextureDescriptor, TextureDimension,
    TextureFormat, TextureSampleType, TextureUsages, TextureView, TextureViewDescriptor,
};
use bevy::render::renderer::RenderDevice;
use bevy::render::view::{Msaa, ViewTarget};
use bevy::shader::{Shader, ShaderDefVal};
use std::collections::{HashMap, HashSet};
pub(super) struct FrameLayouts {
    frame: BindGroupLayoutDescriptor,
    dof: BindGroupLayoutDescriptor,
    dof_msaa: BindGroupLayoutDescriptor,
}

impl FrameLayouts {
    pub(super) fn get(&self, family: Family, multisampled_depth: bool) -> &BindGroupLayoutDescriptor {
        match (family, multisampled_depth) {
            (Family::Frame, _) => &self.frame,
            (Family::Dof, false) => &self.dof,
            (Family::Dof, true) => &self.dof_msaa,
        }
    }
}

pub(super) struct FrameCompute {
    pub(super) layouts: FrameLayouts,
    shader: Handle<Shader>,
}

type PipelineKey = (usize, TextureFormat, bool);

#[derive(Resource)]
pub(crate) struct FramePipelines {
    pub(super) layouts: FrameLayouts,
    pub(super) compute: HashMap<TextureFormat, FrameCompute>,
    pub(super) compute_ids: HashMap<PipelineKey, CachedComputePipelineId>,
    pub(super) point: Sampler,
    pub(super) linear: Sampler,
    /// A texture a pass doesn't read.
    pub(super) blank: TextureView,
    frame_shader: Handle<Shader>,
    dof_shader: Handle<Shader>,
    vertex: bevy::render::render_resource::VertexState,
    pub(super) ids: HashMap<PipelineKey, CachedRenderPipelineId>,
    prepared: HashSet<(TextureFormat, bool)>,
    pub(super) shoulder_layout: BindGroupLayoutDescriptor,
    pub(super) shoulder: Option<CachedRenderPipelineId>,
    pub(super) values: DynamicUniformBuffer<PassValues>,
    /// Each draw's offset into `values`, by its place in the plan's steps.
    pub(super) offsets: Vec<u32>,
    pub(super) dispatch: std::sync::Mutex<dispatch::DispatchCache>,
}

pub(super) fn init_pipelines(
    mut commands: Commands,
    device: Res<RenderDevice>,
    assets: Res<AssetServer>,
    fullscreen: Res<FullscreenShader>,
) {
    let colour = || texture_2d(TextureSampleType::Float { filterable: true });
    let frame_layout = BindGroupLayoutDescriptor::new(
        "dao_frame_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                colour(),
                colour(),
                sampler(SamplerBindingType::Filtering),
                sampler(SamplerBindingType::Filtering),
                uniform_buffer::<PassValues>(true),
            ),
        ),
    );
    let dof_layout = |depth| {
        BindGroupLayoutDescriptor::new(
            "dao_dof_layout",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::FRAGMENT,
                (
                    colour(),
                    colour(),
                    depth,
                    sampler(SamplerBindingType::Filtering),
                    uniform_buffer::<PassValues>(true),
                ),
            ),
        )
    };
    let compute = [
        (
            TextureFormat::Rgba8Unorm,
            "embedded://paragon/render/shaders/dao_frame_compute.wgsl",
        ),
        (
            TextureFormat::Rgba16Float,
            "embedded://paragon/render/shaders/dao_frame_compute_hdr.wgsl",
        ),
    ]
    .into_iter()
    .map(|(format, path)| {
        let entries = BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                colour(),
                colour(),
                sampler(SamplerBindingType::Filtering),
                sampler(SamplerBindingType::Filtering),
                uniform_buffer::<PassValues>(true),
                texture_storage_2d(format, StorageTextureAccess::WriteOnly),
            ),
        );
        let dof_layout = |depth| {
            let mut dof_entries = entries.to_vec();
            dof_entries.extend_from_slice(&BindGroupLayoutEntries::with_indices(
                ShaderStages::COMPUTE,
                ((6, depth),),
            ));
            BindGroupLayoutDescriptor::new("dao_dof_compute_layout", &dof_entries)
        };
        let layouts = FrameLayouts {
            frame: BindGroupLayoutDescriptor::new("dao_frame_compute_layout", &entries),
            dof: dof_layout(texture_depth_2d()),
            dof_msaa: dof_layout(texture_depth_2d_multisampled()),
        };
        (
            format,
            FrameCompute {
                layouts,
                shader: assets.load(path),
            },
        )
    })
    .collect();
    // Clamped at the edges, point and linear as the effects' states say.
    let point = device.create_sampler(&SamplerDescriptor {
        mag_filter: FilterMode::Nearest,
        min_filter: FilterMode::Nearest,
        ..default()
    });
    let linear = device.create_sampler(&SamplerDescriptor {
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..default()
    });
    let blank = device
        .create_texture(&TextureDescriptor {
            label: Some("dao_frame_blank"),
            size: Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&TextureViewDescriptor::default());
    let shoulder_layout = BindGroupLayoutDescriptor::new(
        "dao_frame_shoulder_layout",
        &BindGroupLayoutEntries::single(
            ShaderStages::FRAGMENT,
            texture_2d(TextureSampleType::Float { filterable: false }),
        ),
    );
    commands.insert_resource(FramePipelines {
        layouts: FrameLayouts {
            frame: frame_layout,
            dof: dof_layout(texture_depth_2d()),
            dof_msaa: dof_layout(texture_depth_2d_multisampled()),
        },
        compute,
        compute_ids: HashMap::new(),
        point,
        linear,
        blank,
        frame_shader: assets.load("embedded://paragon/render/shaders/dao_frame.wesl"),
        dof_shader: assets.load("embedded://paragon/render/shaders/dao_dof.wesl"),
        vertex: fullscreen.to_vertex_state(),
        ids: HashMap::new(),
        prepared: HashSet::new(),
        shoulder_layout,
        shoulder: None,
        values: DynamicUniformBuffer::default(),
        offsets: Vec::new(),
        dispatch: default(),
    });
}

fn blend_of(blend: Blend) -> Option<BlendState> {
    let component = |src_factor, dst_factor| BlendComponent {
        src_factor,
        dst_factor,
        operation: BlendOperation::Add,
    };
    let source_alpha = component(BlendFactor::SrcAlpha, BlendFactor::OneMinusSrcAlpha);
    match blend {
        Blend::None => None,
        Blend::Add => {
            let add = component(BlendFactor::SrcAlpha, BlendFactor::One);
            Some(BlendState { color: add, alpha: add })
        }
        Blend::Mix => Some(BlendState {
            color: source_alpha,
            alpha: source_alpha,
        }),
        Blend::Fade => Some(BlendState {
            color: source_alpha,
            alpha: component(BlendFactor::One, BlendFactor::OneMinusSrcAlpha),
        }),
    }
}

fn prepare_shoulder(pipelines: &mut FramePipelines, cache: &PipelineCache) {
    pipelines.shoulder.get_or_insert_with(|| {
        cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some("dao_highlight_shoulder".into()),
            layout: vec![pipelines.shoulder_layout.clone()],
            vertex: pipelines.vertex.clone(),
            fragment: Some(FragmentState {
                shader: pipelines.frame_shader.clone(),
                shader_defs: vec![ShaderDefVal::Bool("DAO_HDR_FRAME".into(), true)],
                entry_point: Some("highlight_shoulder".into()),
                targets: vec![Some(ColorTargetState {
                    format: TextureFormat::Rgba16Float,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            ..default()
        })
    });
}

/// The named targets use the view's color format. DoF pipelines also specialize for its depth texture.
pub(super) fn prepare_pipelines(
    mut pipelines: ResMut<FramePipelines>,
    cache: Res<PipelineCache>,
    views: Query<(&ViewTarget, &Msaa), With<crate::render::frame::GameFrameEffects>>,
) {
    for (view, msaa) in &views {
        let format = view.main_texture_format();
        let multisampled = msaa.samples() > 1;
        if pipelines.prepared.contains(&(format, multisampled)) {
            continue;
        }
        pipelines.prepared.insert((format, multisampled));
        if format == TextureFormat::Rgba16Float {
            prepare_shoulder(&mut pipelines, &cache);
        }
        for (at, semantic) in SEMANTICS.iter().enumerate() {
            let multisampled_depth = semantic.family == Family::Dof && multisampled;
            let key = (at, format, multisampled_depth);
            if semantic.workgroup_size().is_some()
                && !pipelines.compute_ids.contains_key(&key)
                && let Some(compute) = pipelines.compute.get(&format)
            {
                let entry = match (semantic.entry, multisampled_depth) {
                    ("dof_downsample", false) => "dof_downsample_single",
                    (entry, _) => entry,
                };
                let id = cache.queue_compute_pipeline(ComputePipelineDescriptor {
                    label: Some(format!("dao_compute_{entry}_{format:?}").into()),
                    layout: vec![compute.layouts.get(semantic.family, multisampled_depth).clone()],
                    shader: compute.shader.clone(),
                    entry_point: Some(entry.into()),
                    ..default()
                });
                pipelines.compute_ids.insert(key, id);
            }
            if pipelines.ids.contains_key(&key) {
                continue;
            }
            let layout = pipelines.layouts.get(semantic.family, multisampled_depth).clone();
            let shader = match semantic.family {
                Family::Frame => pipelines.frame_shader.clone(),
                Family::Dof => pipelines.dof_shader.clone(),
            };
            let shader_defs = vec![
                ShaderDefVal::Bool("DAO_HDR_FRAME".into(), format == TextureFormat::Rgba16Float),
                ShaderDefVal::Bool("DAO_DOF_MSAA".into(), multisampled_depth),
            ];
            let descriptor = RenderPipelineDescriptor {
                label: Some(format!("dao_frame_{}", semantic.entry).into()),
                layout: vec![layout],
                vertex: pipelines.vertex.clone(),
                fragment: Some(FragmentState {
                    shader,
                    shader_defs,
                    entry_point: Some(semantic.entry.into()),
                    targets: vec![Some(ColorTargetState {
                        format,
                        blend: blend_of(semantic.blend),
                        write_mask: ColorWrites::ALL,
                    })],
                    ..default()
                }),
                ..default()
            };
            let id = cache.queue_render_pipeline(descriptor);
            pipelines.ids.insert(key, id);
        }
    }
}
