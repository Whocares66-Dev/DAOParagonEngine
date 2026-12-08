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
//! is none (CULL_CW is not settled against Paragon's winding, #363); the weapon trail's Pass 1 and DistortionWater draw
//! no mask (trails.rs).
//!
//! The clear is 127, 127, 127, 179 of 255, not 0.5 and 0.705 rounded: `D3DGraphicsDriver::SetClearColor` (0x00868490,
//! driver slot 12) takes each float times 255 with the x87 rounding set to truncate. So a pixel nothing drew holds 127,
//! the value the composite's test calls undistorted (127 / 255 within 0.001), and the test spares exactly the pixels no
//! particle reached (a nearer object is not pulled into the distortion).
//!
//! INFERRED (#169): the order of the draws in the mask (the farthest first by the centre of each draw's bounds, as the
//! transparent geometry's: the group's order in the draw-order program is unread); the mask's samples (the view's:
//! whether the game's mask is multisampled with the back buffer's depth is unread).

use crate::render::material::{distortion::DaoDistortion, distortion::DaoDistortionParams};
use crate::render::render_path::PathCamera;
use bevy::asset::embedded_asset;
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::ViewVisibility;
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::core_3d::{CORE_3D_DEPTH_FORMAT, main_opaque_pass_3d, main_transparent_pass_3d};
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::extract_component::ExtractComponentPlugin;
use bevy::render::mesh::allocator::MeshAllocator;
use bevy::render::mesh::{RenderMesh, RenderMeshBufferInfo};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{sampler, texture_2d, uniform_buffer};
use bevy::render::render_resource::{
    AddressMode, BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent,
    BlendFactor, BlendOperation, BlendState, CachedRenderPipelineId, ColorTargetState, ColorWrites, CompareFunction,
    DepthStencilState, DynamicUniformBuffer, Extent3d, FilterMode, FragmentState, LoadOp, MipmapFilterMode,
    MultisampleState, Operations, PipelineCache, PrimitiveState, RenderPassColorAttachment, RenderPassDescriptor,
    RenderPipelineDescriptor, Sampler, SamplerBindingType, SamplerDescriptor, ShaderStages, ShaderType,
    SpecializedMeshPipeline, SpecializedMeshPipelineError, SpecializedMeshPipelines, StoreOp, TextureDescriptor,
    TextureDimension, TextureFormat, TextureSampleType, TextureUsages, TextureView, TextureViewDescriptor,
    UniformBuffer, VertexState,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ExtractedView, ViewDepthStencilTexture, ViewTarget};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::Shader;
use paragon_core::rendering::frame_effects::effect_file::{clear_color_channels, set_clear_color};
use std::collections::HashMap;

/// DistortionMask's autoclear (`da_distortion.ffx.xml`).
const MASK_CLEAR: [f32; 4] = [0.5, 0.5, 0.5, 0.705];
/// The offset and blend alpha use the game's 8-bit precision in both frame spaces.
const MASK_FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;

/// What the game's clear stores: `D3DGraphicsDriver::SetClearColor` (slot 12, 0x00868490) packs each float times 255
/// truncated into the ARGB dword `Clear` takes ([`set_clear_color`]), so 0.5 is 127 of 255 and 0.705 is 179.
fn truncated(clear: [f32; 4]) -> [f32; 4] {
    clear_color_channels(set_clear_color(clear[0], clear[1], clear[2], clear[3]))
}
/// Distortion.psh's `c3.z`: the mask's offset to the frame's (0.1 of the screen at a mask value of 1).
const OFFSET_SCALE: f32 = 0.1;
/// Distortion.psh's `c3.w`: the mask value of no offset the composite's test compares with, 127 / 255.
const NEUTRAL: f32 = 127.0 / 255.0;
/// Distortion.psh's `c2.x`: how near the value must be.
const TOLERANCE: f32 = 0.001;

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
        render_app
            .init_resource::<SpecializedMeshPipelines<MaskPipeline>>()
            .init_resource::<ExtractedDraws>()
            .init_resource::<MaskViews>()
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

/// A draw as the render world takes it each frame.
struct ExtractedDraw {
    mesh: AssetId<Mesh>,
    world_from_local: Mat4,
    /// The centre of the draw's bounds in the world, for its place in the mask's order.
    centre: Vec3,
    params: DaoDistortionParams,
    distortion: AssetId<Image>,
    modifiers: AssetId<Image>,
    geometry: bool,
}

#[derive(Resource, Default)]
struct ExtractedDraws(Vec<ExtractedDraw>);

fn extract_draws(
    mut draws: ResMut<ExtractedDraws>,
    query: Extract<
        Query<(
            &ViewVisibility,
            &GlobalTransform,
            &Mesh3d,
            &DistortionDraw,
            Option<&Aabb>,
        )>,
    >,
    materials: Extract<Res<Assets<DaoDistortion>>>,
) {
    draws.0.clear();
    for (visible, transform, mesh, draw, bounds) in &query {
        if !visible.get() {
            continue;
        }
        let Some(material) = materials.get(&draw.0) else {
            continue;
        };
        let world_from_local = transform.to_matrix();
        let local = bounds.map_or(Vec3::ZERO, |b| Vec3::from(b.center));
        draws.0.push(ExtractedDraw {
            mesh: mesh.0.id(),
            world_from_local,
            centre: world_from_local.transform_point3(local),
            params: material.params,
            distortion: material.distortion.id(),
            modifiers: material.modifiers.id(),
            geometry: material.geometry,
        });
    }
}

/// The view the mask is drawn for: its matrices.
#[derive(ShaderType)]
struct MaskView {
    clip_from_world: Mat4,
    /// The view matrix's third row.
    view_z: Vec4,
}

/// A draw's uniform, `dao_distortion.wesl`'s `DaoDistortion`.
#[derive(ShaderType)]
struct DrawUniform {
    world_from_local: Mat4,
    params: Vec4,
    contact_sheet: Vec4,
}

/// `dao_distortion_composite.wesl`'s `Composite`.
#[derive(ShaderType)]
struct CompositeValues {
    aspect: f32,
    scale: f32,
    neutral: f32,
    tolerance: f32,
}

#[derive(Resource)]
struct MaskPipeline {
    layout: BindGroupLayoutDescriptor,
    shader: Handle<Shader>,
    /// smpDistortion (stage 1 of DistortionMask.sta: linear, mips point, wrap) and smpDistortionModifiers (stage 4:
    /// linear, mips linear, wrap).
    distortion_sampler: Sampler,
    modifier_sampler: Sampler,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct MaskKey {
    geometry: bool,
    samples: u32,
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
struct CompositePipelines {
    layout: Option<BindGroupLayoutDescriptor>,
    shader: Handle<Shader>,
    vertex: Option<VertexState>,
    point_mirror: Option<Sampler>,
    point_clamp: Option<Sampler>,
    ids: HashMap<(TextureFormat, u32), CachedRenderPipelineId>,
}

fn init_pipelines(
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
        shader: assets.load("embedded://paragon/render/shaders/dao_distortion.wesl"),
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
    composite.shader = assets.load("embedded://paragon/render/shaders/dao_distortion_composite.wesl");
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

/// A view's mask: its textures (kept while the view's size, format and samples hold) and this frame's draws.
struct ViewMask {
    size: Extent3d,
    format: TextureFormat,
    samples: u32,
    /// BackBufferCopy.
    copy: bevy::render::render_resource::Texture,
    /// The multisampled target, where the view is multisampled.
    sampled: Option<TextureView>,
    /// The mask the composite reads: the target itself, or its resolve.
    mask: TextureView,
    composite_group: BindGroup,
    composite: CachedRenderPipelineId,
    view_uniform: UniformBuffer<MaskView>,
    draws: Vec<PreparedDraw>,
}

struct PreparedDraw {
    pipeline: CachedRenderPipelineId,
    group: BindGroup,
    mesh: AssetId<Mesh>,
    offset: u32,
}

#[derive(Resource, Default)]
struct MaskViews(HashMap<Entity, ViewMask>);

#[derive(Default)]
struct DrawScratch {
    order: Vec<(f32, usize)>,
    offsets: Vec<u32>,
    uniforms: DynamicUniformBuffer<DrawUniform>,
}

fn prepare_masks(
    mut masks: ResMut<MaskViews>,
    mut composites: ResMut<CompositePipelines>,
    mut specialised: ResMut<SpecializedMeshPipelines<MaskPipeline>>,
    pipeline: Option<Res<MaskPipeline>>,
    draws: Res<ExtractedDraws>,
    meshes: Res<RenderAssets<RenderMesh>>,
    images: Res<RenderAssets<GpuImage>>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    views: Query<(Entity, &ViewTarget, &ExtractedView), With<PathCamera>>,
    mut scratch: Local<DrawScratch>,
) {
    let Some(pipeline) = pipeline else { return };
    masks.0.retain(|entity, _| views.contains(*entity));
    let DrawScratch {
        order,
        offsets,
        uniforms,
    } = &mut *scratch;
    offsets.clear();
    for (entity, target, view) in &views {
        let size = target.main_texture().size();
        let samples = target.sampled_main_texture().map_or(1, |t| t.sample_count());
        let mask = match masks.0.entry(entity) {
            std::collections::hash_map::Entry::Occupied(entry)
                if entry.get().size == size
                    && entry.get().format == target.main_texture_format()
                    && entry.get().samples == samples =>
            {
                entry.into_mut()
            }
            entry => {
                let Some(mask) = make_view_mask(entity, target, &mut composites, &cache, &device, &queue) else {
                    continue;
                };
                entry.insert_entry(mask).into_mut()
            }
        };
        mask.draws.clear();
        if draws.0.is_empty() {
            continue;
        }
        if offsets.is_empty() {
            let Some(mut writer) = uniforms.get_writer(draws.0.len(), &device, &queue) else {
                continue;
            };
            offsets.extend(draws.0.iter().map(|draw| {
                writer.write(&DrawUniform {
                    world_from_local: draw.world_from_local,
                    params: draw.params.params,
                    contact_sheet: draw.params.contact_sheet,
                })
            }));
        }
        // The farthest first: the view's z of each draw's centre, nearest zero.
        let view_from_world = view.world_from_view.to_matrix().inverse();
        let clip_from_world = view.clip_from_world.unwrap_or(view.clip_from_view * view_from_world);
        let view_z = Vec4::new(
            view_from_world.x_axis.z,
            view_from_world.y_axis.z,
            view_from_world.z_axis.z,
            view_from_world.w_axis.z,
        );
        order.clear();
        order.extend(
            draws
                .0
                .iter()
                .enumerate()
                .map(|(i, draw)| (view_z.dot(draw.centre.extend(1.0)), i)),
        );
        // Keep extraction order for equal depths, including overlapping draws with different alpha.
        order.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        mask.view_uniform.set(MaskView {
            clip_from_world,
            view_z,
        });
        mask.view_uniform.write_buffer(&device, &queue);
        let layout = cache.get_bind_group_layout(&pipeline.layout);
        let (Some(view_binding), Some(draw_binding)) = (mask.view_uniform.binding(), uniforms.binding()) else {
            continue;
        };
        for &(_, i) in order.iter() {
            let draw = &draws.0[i];
            let (Some(gpu_mesh), Some(distortion), Some(modifiers)) = (
                meshes.get(draw.mesh),
                images.get(draw.distortion),
                images.get(draw.modifiers),
            ) else {
                continue;
            };
            let key = MaskKey {
                geometry: draw.geometry,
                samples,
            };
            let id = match specialised.specialize(&cache, &pipeline, key, &gpu_mesh.layout) {
                Ok(id) => id,
                Err(e) => {
                    warn_once!("a distortion draw's pipeline: {e}");
                    continue;
                }
            };
            let group = device.create_bind_group(
                "dao_distortion_mask_group",
                &layout,
                &BindGroupEntries::sequential((
                    view_binding.clone(),
                    draw_binding.clone(),
                    &distortion.texture_view,
                    &pipeline.distortion_sampler,
                    &modifiers.texture_view,
                    &pipeline.modifier_sampler,
                )),
            );
            mask.draws.push(PreparedDraw {
                pipeline: id,
                group,
                mesh: draw.mesh,
                offset: offsets[i],
            });
        }
    }
}

fn make_view_mask(
    entity: Entity,
    target: &ViewTarget,
    composites: &mut CompositePipelines,
    cache: &PipelineCache,
    device: &RenderDevice,
    queue: &RenderQueue,
) -> Option<ViewMask> {
    let size = target.main_texture().size();
    let format = target.main_texture_format();
    let samples = target.sampled_main_texture().map_or(1, |t| t.sample_count());
    let texture = |label: &'static str, usage, sample_count, format| {
        device.create_texture(&TextureDescriptor {
            label: Some(label),
            size,
            mip_level_count: 1,
            sample_count,
            dimension: TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    };
    let view_of = |t: &bevy::render::render_resource::Texture| t.create_view(&TextureViewDescriptor::default());
    // Copy and composite in the view's format so linear HDR values reach tonemapping at full range.
    let copy = texture(
        "dao_distortion_copy",
        TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING,
        1,
        format,
    );
    let usage = TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING;
    let (sampled, mask) = if samples > 1 {
        let sampled = texture(
            "dao_distortion_mask_sampled",
            TextureUsages::RENDER_ATTACHMENT,
            samples,
            MASK_FORMAT,
        );
        let resolved = texture("dao_distortion_mask", usage, 1, MASK_FORMAT);
        (Some(view_of(&sampled)), view_of(&resolved))
    } else {
        let mask = texture("dao_distortion_mask", usage, 1, MASK_FORMAT);
        (None, view_of(&mask))
    };
    let layout = cache.get_bind_group_layout(composites.layout.as_ref()?);
    let mut values = UniformBuffer::from(CompositeValues {
        // fWindowHeight / fWindowWidth (c1.x over c0.x): the engine's, the back buffer's.
        aspect: size.height as f32 / size.width as f32,
        scale: OFFSET_SCALE,
        neutral: NEUTRAL,
        tolerance: TOLERANCE,
    });
    values.write_buffer(device, queue);
    let copy_view = view_of(&copy);
    let group = device.create_bind_group(
        "dao_distortion_composite_group",
        &layout,
        &BindGroupEntries::sequential((
            &copy_view,
            &mask,
            composites.point_mirror.as_ref()?,
            composites.point_clamp.as_ref()?,
            values.binding()?,
        )),
    );
    let key = (format, samples);
    let id = if let Some(id) = composites.ids.get(&key) {
        *id
    } else {
        let descriptor = RenderPipelineDescriptor {
            label: Some("dao_distortion_composite".into()),
            layout: vec![composites.layout.clone()?],
            vertex: composites.vertex.clone()?,
            fragment: Some(FragmentState {
                shader: composites.shader.clone(),
                entry_point: Some("composite".into()),
                targets: vec![Some(ColorTargetState {
                    format,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            multisample: MultisampleState {
                count: samples,
                ..default()
            },
            ..default()
        };
        let id = cache.queue_render_pipeline(descriptor);
        composites.ids.insert(key, id);
        id
    };
    debug!(
        "the distortion mask's targets for {entity}: {}x{} x{samples}",
        size.width, size.height
    );
    Some(ViewMask {
        size,
        format,
        samples,
        copy,
        sampled,
        mask,
        composite_group: group,
        composite: id,
        view_uniform: UniformBuffer::from(MaskView {
            clip_from_world: Mat4::IDENTITY,
            view_z: Vec4::ZERO,
        }),
        draws: Vec::new(),
    })
}

/// StaticGeomEnd to DistortionMaskEnd: the mask cleared and drawn, then the composite over the frame.
fn distortion_mask(
    view: ViewQuery<(&ViewTarget, &ViewDepthStencilTexture, &ExtractedCamera), With<PathCamera>>,
    masks: Res<MaskViews>,
    meshes: Res<RenderAssets<RenderMesh>>,
    allocator: Res<MeshAllocator>,
    cache: Res<PipelineCache>,
    mut ctx: RenderContext,
) {
    let entity = view.entity();
    let (target, depth, camera) = view.into_inner();
    let Some(mask) = masks.0.get(&entity) else { return };
    if mask.draws.is_empty() {
        return;
    }
    let Some(composite) = cache.get_render_pipeline(mask.composite) else {
        return;
    };
    if depth.texture().sample_count() != mask.samples {
        return;
    }
    // The frame as it stands is BackBufferCopy (da_copybackbuffer, StaticGeomEnd).
    ctx.command_encoder().copy_texture_to_texture(
        target.main_texture().as_image_copy(),
        mask.copy.as_image_copy(),
        mask.size,
    );
    {
        let mut depth_attachment = depth.get_attachment(StoreOp::Store);
        // Tested against, not written: the pipeline's depth writes are off, so the depth comes out as it went in. The
        // attachment is loaded and stored rather than read-only (`depth_ops: None`), because wgpu 30 stores a read-only
        // attachment anyway (wgpu-core's `ResolvedPassChannel::ReadOnly` gives `StoreOp::Store`, and wgpu-hal's Vulkan
        // has no store-none) while tracking it as a read, so the next pass's barrier did not wait for that store
        // (#546).
        depth_attachment.depth_ops = Some(Operations {
            load: LoadOp::Load,
            store: StoreOp::Store,
        });
        let (view, resolve_target, store) = match &mask.sampled {
            Some(sampled) => (sampled, Some(&mask.mask), StoreOp::Discard),
            None => (&mask.mask, None, StoreOp::Store),
        };
        let clear = truncated(MASK_CLEAR);
        let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some("dao_distortion_mask_pass"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: resolve_target.map(|v| &**v),
                ops: Operations {
                    load: LoadOp::Clear(LinearRgba::new(clear[0], clear[1], clear[2], clear[3]).into()),
                    store,
                },
            })],
            depth_stencil_attachment: Some(depth_attachment),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if let Some(viewport) = camera.viewport.as_ref() {
            pass.set_camera_viewport(viewport);
        }
        for draw in &mask.draws {
            let Some(pipeline) = cache.get_render_pipeline(draw.pipeline) else {
                continue;
            };
            let (Some(gpu_mesh), Some(vertices)) = (meshes.get(draw.mesh), allocator.mesh_vertex_slice(&draw.mesh))
            else {
                continue;
            };
            let RenderMeshBufferInfo::Indexed { count, index_format } = &gpu_mesh.buffer_info else {
                continue;
            };
            let Some(indices) = allocator.mesh_index_slice(&draw.mesh) else {
                continue;
            };
            pass.set_render_pipeline(pipeline);
            pass.set_bind_group(0, &draw.group, &[draw.offset]);
            pass.set_vertex_buffer(0, vertices.buffer.slice(..));
            pass.set_index_buffer(indices.buffer.slice(..), *index_format);
            pass.draw_indexed(
                indices.range.start..(indices.range.start + *count),
                vertices.range.start as i32,
                0..1,
            );
        }
    }
    // ApplyDistortion over the whole back buffer (`viewport original`), every pixel written, the frame's samples too.
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("dao_distortion_composite_pass"),
        color_attachments: &[Some(target.get_color_attachment())],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_render_pipeline(composite);
    pass.set_bind_group(0, &mask.composite_group, &[]);
    pass.draw(0..3, 0..1);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// DistortionGeom.psh's `c5.z`, the alpha a passed pixel writes: 1 / sqrt 2.
    const ALPHA: f32 = std::f32::consts::FRAC_1_SQRT_2;

    /// A8R8G8B8: a float stored as the nearest of 255 steps.
    fn stored(v: f32) -> f32 {
        (v.clamp(0.0, 1.0) * 255.0).round() / 255.0
    }

    /// DistortionMask.sta over one pixel: the shader's colour and alpha (alpha 0 is dropped by the state's alpha test),
    /// blended by the target's alpha as the state says, stored in 8 bits.
    fn draw(target: [f32; 4], source: [f32; 4]) -> [f32; 4] {
        if source[3] <= 0.0 {
            return target;
        }
        let a = target[3];
        let mix = |s: f32, d: f32| stored(s * a + d * (1.0 - a));
        [
            mix(source[0], target[0]),
            mix(source[1], target[1]),
            mix(source[2], target[2]),
            stored(source[3] * a),
        ]
    }

    /// The mask the clear leaves, as stored.
    fn cleared() -> [f32; 4] {
        truncated(MASK_CLEAR).map(stored)
    }

    /// Distortion.psh's test of the pixel the offset reaches: undistorted where both components are within the
    /// tolerance of 127 / 255.
    fn reaches_undistorted(mask: [f32; 4]) -> bool {
        (mask[0] - NEUTRAL).abs() < TOLERANCE && (mask[1] - NEUTRAL).abs() < TOLERANCE
    }

    /// A quad's corner (fx_d_sphere_m's alpha is 0 there) fails the alpha test and writes nothing: the mask keeps what
    /// an earlier particle put there, which is the cut #377 was filed for.
    #[test]
    fn a_corner_writes_nothing() {
        let held = draw(cleared(), [0.8, 0.5, 0.0, ALPHA]);
        assert_eq!(draw(held, [0.5, 0.5, 0.0, 0.0]), held);
    }

    /// The state's blend: over the clear, colour moves 0.705 of the way to the source, alpha becomes source alpha times
    /// the target's 0.705 (0.4985).
    #[test]
    fn a_draw_over_the_clear_takes_its_share() {
        let first = draw(cleared(), [0.9, 0.5, 0.0, ALPHA]);
        assert!((first[0] - (0.5 + 0.4 * 0.705)).abs() < 0.01, "{first:?}");
        assert!((first[1] - 0.5).abs() < 0.01);
        assert!((first[3] - ALPHA * 0.705).abs() < 0.01, "{first:?}");
    }

    /// An overlap shares: a second draw weighs less than the first (the target's alpha fell), so the first stays in the
    /// mask where the earlier code's second quad replaced it with the undisplaced frame.
    #[test]
    fn an_overlap_keeps_the_first_draw() {
        let first = draw(cleared(), [0.9, 0.5, 0.0, ALPHA]);
        let second = draw(first, [0.5, 0.5, 0.0, ALPHA]);
        assert!(second[0] > 0.5 + 0.1, "{second:?}");
        assert!(second[3] < first[3]);
    }

    /// The game's clear truncates (0x00868490): 0.5 is 127 of 255, the composite's undistorted value, so a pixel
    /// nothing drew is undistorted to its test; a 128 is not.
    #[test]
    fn the_cleared_mask_is_the_undistorted_value() {
        assert_eq!(cleared().map(|c| (c * 255.0).round() as u32), [127, 127, 127, 179]);
        assert!(reaches_undistorted(cleared()));
        assert!(!reaches_undistorted([128.0 / 255.0, 127.0 / 255.0, 0.0, 0.0]));
    }

    /// The constants are the listing's: 127 / 255 and a tolerance under one step.
    #[test]
    fn the_composite_constants() {
        assert!((NEUTRAL - 127.0 / 255.0).abs() < 1e-6);
        const { assert!(TOLERANCE < 1.0 / 255.0) };
        assert_eq!(MASK_CLEAR, [0.5, 0.5, 0.5, 0.705]);
    }
}
