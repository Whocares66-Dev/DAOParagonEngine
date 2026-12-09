//! Mesh and composite pipeline layouts, specialization, and sampling state.

use super::MASK_FORMAT;
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::core_3d::CORE_3D_DEPTH_FORMAT;
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::prelude::*;
use bevy::render::render_resource::binding_types::{sampler, texture_2d, uniform_buffer};
use bevy::render::render_resource::{
    AddressMode, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent, BlendFactor, BlendOperation,
    BlendState, CachedRenderPipelineId, ColorTargetState, ColorWrites, CompareFunction, DepthStencilState, FilterMode,
    FragmentState, MipmapFilterMode, MultisampleState, PrimitiveState, RenderPipelineDescriptor, Sampler,
    SamplerBindingType, SamplerDescriptor, ShaderStages, ShaderType, SpecializedMeshPipeline,
    SpecializedMeshPipelineError, TextureFormat, TextureSampleType, VertexState,
};
use bevy::render::renderer::RenderDevice;
use bevy::shader::Shader;
use std::collections::HashMap;

/// The view the mask is drawn for: its matrices.
#[derive(PartialEq, ShaderType)]
pub(super) struct MaskView {
    pub(super) clip_from_world: Mat4,
    /// The view matrix's third row.
    pub(super) view_z: Vec4,
}

/// A draw's uniform, `dao_distortion.wesl`'s `DaoDistortion`.
#[derive(ShaderType)]
pub(super) struct DrawUniform {
    pub(super) world_from_local: Mat4,
    pub(super) params: Vec4,
    pub(super) contact_sheet: Vec4,
}

/// `dao_distortion_composite.wesl`'s `Composite`.
#[derive(ShaderType)]
pub(super) struct CompositeValues {
    pub(super) aspect: f32,
    pub(super) scale: f32,
    pub(super) neutral: f32,
    pub(super) tolerance: f32,
}

#[derive(Resource)]
pub(super) struct MaskPipeline {
    pub(super) layout: BindGroupLayoutDescriptor,
    shader: Handle<Shader>,
    /// smpDistortion (stage 1 of DistortionMask.sta: linear, mips point, wrap) and smpDistortionModifiers (stage 4:
    /// linear, mips linear, wrap).
    pub(super) distortion_sampler: Sampler,
    pub(super) modifier_sampler: Sampler,
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct MaskKey {
    pub(super) geometry: bool,
    pub(super) samples: u32,
}

/// DistortionMask.sta's blend: colour by the target's alpha, alpha as source times the target's.
fn mask_blend() -> BlendState {
    BlendState {
        color: BlendComponent {
            src_factor: BlendFactor::DstAlpha,
            dst_factor: BlendFactor::OneMinusDstAlpha,
            operation: BlendOperation::Add,
        },
        alpha: BlendComponent {
            src_factor: BlendFactor::DstAlpha,
            dst_factor: BlendFactor::Zero,
            operation: BlendOperation::Add,
        },
    }
}

impl SpecializedMeshPipeline for MaskPipeline {
    type Key = MaskKey;

    fn specialize(
        &self,
        key: MaskKey,
        layout: &MeshVertexBufferLayoutRef,
    ) -> Result<RenderPipelineDescriptor, SpecializedMeshPipelineError> {
        let mut shader_defs = Vec::new();
        let vertex = if key.geometry {
            shader_defs.push("DISTORTION_GEOM".into());
            layout.0.get_layout(&[
                Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
                Mesh::ATTRIBUTE_UV_0.at_shader_location(1),
                Mesh::ATTRIBUTE_NORMAL.at_shader_location(4),
                Mesh::ATTRIBUTE_TANGENT.at_shader_location(5),
            ])?
        } else {
            layout.0.get_layout(&[
                Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
                Mesh::ATTRIBUTE_UV_0.at_shader_location(1),
                crate::render::material::effects::ATTRIBUTE_VFX_FRAME.at_shader_location(2),
                Mesh::ATTRIBUTE_COLOR.at_shader_location(3),
                Mesh::ATTRIBUTE_NORMAL.at_shader_location(4),
                Mesh::ATTRIBUTE_TANGENT.at_shader_location(5),
                crate::render::material::effects::ATTRIBUTE_VFX_BINORMAL.at_shader_location(6),
            ])?
        };
        Ok(RenderPipelineDescriptor {
            label: Some("dao_distortion_mask".into()),
            layout: vec![self.layout.clone()],
            vertex: VertexState {
                shader: self.shader.clone(),
                shader_defs: shader_defs.clone(),
                buffers: vec![vertex],
                ..default()
            },
            fragment: Some(FragmentState {
                shader: self.shader.clone(),
                shader_defs,
                targets: vec![Some(ColorTargetState {
                    format: MASK_FORMAT,
                    blend: Some(mask_blend()),
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            primitive: PrimitiveState {
                cull_mode: None,
                ..default()
            },
            // ZENABLE, ZWRITEENABLE false: the main pass's depth as it stands (reverse-Z, as Bevy's).
            depth_stencil: Some(DepthStencilState {
                format: CORE_3D_DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(CompareFunction::GreaterEqual),
                stencil: default(),
                bias: default(),
            }),
            multisample: MultisampleState {
                count: key.samples,
                ..default()
            },
            ..default()
        })
    }
}

/// The composite's pipelines, by the main texture's format and samples.
#[derive(Resource, Default)]
pub(super) struct CompositePipelines {
    pub(super) layout: Option<BindGroupLayoutDescriptor>,
    pub(super) shader: Handle<Shader>,
    pub(super) vertex: Option<VertexState>,
    pub(super) point_mirror: Option<Sampler>,
    pub(super) point_clamp: Option<Sampler>,
    pub(super) ids: HashMap<(TextureFormat, u32), CachedRenderPipelineId>,
}

pub(super) fn init_pipelines(
    mut commands: Commands,
    device: Res<RenderDevice>,
    assets: Res<AssetServer>,
    fullscreen: Res<FullscreenShader>,
    mut composite: ResMut<CompositePipelines>,
) {
    let colour = || texture_2d(TextureSampleType::Float { filterable: true });
    // Linear and wrapped, the mips by `mips`.
    let linear_wrap = |mips| {
        device.create_sampler(&SamplerDescriptor {
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            mipmap_filter: mips,
            ..default()
        })
    };
    commands.insert_resource(MaskPipeline {
        layout: BindGroupLayoutDescriptor::new(
            "dao_distortion_mask_layout",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::VERTEX_FRAGMENT,
                (
                    uniform_buffer::<MaskView>(false),
                    uniform_buffer::<DrawUniform>(true),
                    colour(),
                    sampler(SamplerBindingType::Filtering),
                    colour(),
                    sampler(SamplerBindingType::Filtering),
                ),
            ),
        ),
        shader: assets.load("embedded://paragon_engine/render/shaders/dao_distortion.wesl"),
        distortion_sampler: linear_wrap(MipmapFilterMode::Nearest),
        modifier_sampler: linear_wrap(MipmapFilterMode::Linear),
    });
    composite.layout = Some(BindGroupLayoutDescriptor::new(
        "dao_distortion_composite_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                texture_2d(TextureSampleType::Float { filterable: false }),
                texture_2d(TextureSampleType::Float { filterable: false }),
                sampler(SamplerBindingType::NonFiltering),
                sampler(SamplerBindingType::NonFiltering),
                uniform_buffer::<CompositeValues>(false),
            ),
        ),
    ));
    composite.shader = assets.load("embedded://paragon_engine/render/shaders/dao_distortion_composite.wesl");
    composite.vertex = Some(fullscreen.to_vertex_state());
    // PPQuadNoBlendMirror.sta: point filters, the scene mirrored (stage 0), the mask clamped (stage 1).
    let point = |mode| {
        device.create_sampler(&SamplerDescriptor {
            address_mode_u: mode,
            address_mode_v: mode,
            mag_filter: FilterMode::Nearest,
            min_filter: FilterMode::Nearest,
            ..default()
        })
    };
    composite.point_mirror = Some(point(AddressMode::MirrorRepeat));
    composite.point_clamp = Some(point(AddressMode::ClampToEdge));
}
