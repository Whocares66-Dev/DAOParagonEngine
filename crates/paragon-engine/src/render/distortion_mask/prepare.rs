//! View textures, depth ordering, and GPU bindings for the mask draws.

use super::pipeline::{CompositePipelines, CompositeValues, DrawUniform, MaskKey, MaskPipeline, MaskView};
use super::{ExtractedDraws, MASK_FORMAT};
use crate::render::material::distortion::DistortionKind;
use crate::render::render_path::PathCamera;
use bevy::prelude::*;
use bevy::render::mesh::RenderMesh;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, Buffer, BufferId, CachedRenderPipelineId, ColorTargetState, ColorWrites,
    DynamicUniformBuffer, Extent3d, FragmentState, MultisampleState, PipelineCache, RenderPipelineDescriptor,
    SpecializedMeshPipelines, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages, TextureView,
    TextureViewDescriptor, TextureViewId, UniformBuffer,
};
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ExtractedView, ViewTarget};
use std::collections::HashMap;

/// Distortion.psh's `c3.z`: the mask's offset to the frame's (0.1 of the screen at a mask value of 1).
const OFFSET_SCALE: f32 = 0.1;
/// Distortion.psh's `c3.w`: the mask value of no offset the composite's test compares with, 127 / 255.
pub(super) const NEUTRAL: f32 = 127.0 / 255.0;
/// Distortion.psh's `c2.x`: how near the value must be.
pub(super) const TOLERANCE: f32 = 0.001;
/// Consecutive empty frames before an idle `ViewMask`'s full-resolution render targets are released.
const IDLE_FRAMES_TO_RELEASE: u32 = 120;

/// A view's mask: its textures (kept while the view's size, format and samples hold) and this frame's draws.
pub(super) struct PreparedMask {
    pub(super) size: Extent3d,
    format: TextureFormat,
    pub(super) samples: u32,
    /// BackBufferCopy.
    pub(super) copy: bevy::render::render_resource::Texture,
    /// The multisampled target, where the view is multisampled.
    pub(super) sampled: Option<TextureView>,
    /// The mask the composite reads: the target itself, or its resolve.
    pub(super) mask: TextureView,
    pub(super) composite_group: BindGroup,
    pub(super) composite: CachedRenderPipelineId,
    view_uniform: UniformBuffer<MaskView>,
    draw_buffer: Option<BufferId>,
    groups: HashMap<(bool, [TextureViewId; 2]), DrawGroup>,
    pub(super) draws: Vec<PreparedDraw>,
    empty_frames: u32,
}

struct DrawGroup {
    bind_group: BindGroup,
    used: bool,
}

impl PreparedMask {
    pub(super) fn group_for(&self, draw: &PreparedDraw) -> &BindGroup {
        &self.groups[&draw.group_key].bind_group
    }
}

pub(super) struct PreparedDraw {
    pub(super) pipeline: CachedRenderPipelineId,
    group_key: (bool, [TextureViewId; 2]),
    pub(super) mesh: AssetId<Mesh>,
    pub(super) offset: u32,
}

/// A render camera keeps its slot across idle periods. Dropping the prepared value
/// releases this view's target textures, uniforms and bind groups together.
#[derive(Component, Default)]
pub(crate) struct ViewMask(pub(super) Option<PreparedMask>);

#[derive(Default)]
pub(super) struct DrawScratch {
    order: Vec<(f32, usize)>,
    offsets: Vec<u32>,
    uniforms: DynamicUniformBuffer<DrawUniform>,
}

pub(super) fn prepare_masks(
    mut composites: ResMut<CompositePipelines>,
    mut specialised: ResMut<SpecializedMeshPipelines<MaskPipeline>>,
    pipeline: Option<Res<MaskPipeline>>,
    draws: Res<ExtractedDraws>,
    meshes: Res<RenderAssets<RenderMesh>>,
    images: Res<RenderAssets<GpuImage>>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut views: Query<(
        Entity,
        &mut ViewMask,
        Has<PathCamera>,
        Option<&ViewTarget>,
        Option<&ExtractedView>,
    )>,
    mut scratch: Local<DrawScratch>,
) {
    let DrawScratch {
        order,
        offsets,
        uniforms,
    } = &mut *scratch;
    offsets.clear();
    for (entity, mut slot, camera, target, view) in &mut views {
        // Required components outlive removal of the requiring component. A view may
        // also lose its target or extraction without despawning.
        let (true, Some(target), Some(view)) = (camera, target, view) else {
            if slot.0.is_some() {
                slot.0 = None;
            }
            continue;
        };
        if draws.0.is_empty() {
            if let Some(mask) = &mut slot.0 {
                mask.draws.clear();
                mask.groups.clear();
                mask.empty_frames += 1;
                if mask.empty_frames == IDLE_FRAMES_TO_RELEASE {
                    slot.0 = None;
                }
            }
            continue;
        }
        let Some(pipeline) = pipeline.as_deref() else {
            slot.0 = None;
            continue;
        };
        let size = target.main_texture().size();
        let samples = target.sampled_main_texture().map_or(1, |t| t.sample_count());
        if slot.0.as_ref().is_none_or(|mask| {
            mask.size != size || mask.format != target.main_texture_format() || mask.samples != samples
        }) {
            slot.0 = make_view_mask(entity, target, &mut composites, &cache, &device, &queue);
        }
        let Some(mask) = &mut slot.0 else { continue };
        mask.empty_frames = 0;
        mask.draws.clear();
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
        let view_values = MaskView {
            clip_from_world,
            view_z,
        };
        if mask.view_uniform.buffer().is_none() || mask.view_uniform.get() != &view_values {
            mask.view_uniform.set(view_values);
            mask.view_uniform.write_buffer(&device, &queue);
        }
        let buffer = uniforms.buffer().map(Buffer::id);
        if mask.draw_buffer != buffer {
            mask.groups.clear();
            mask.draw_buffer = buffer;
        }
        let layout_2d = cache.get_bind_group_layout(&pipeline.layout_2d);
        let layout_3d = cache.get_bind_group_layout(&pipeline.layout_3d);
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
            let is_volume = draw.kind == DistortionKind::WeaponTrail;
            let expected_dim = if is_volume {
                TextureDimension::D3
            } else {
                TextureDimension::D2
            };
            if distortion.texture_descriptor.dimension != expected_dim
                || modifiers.texture_descriptor.dimension != TextureDimension::D2
            {
                warn_once!("a distortion draw's texture dimension does not match its shader variant");
                continue;
            }
            let key = MaskKey {
                kind: draw.kind,
                samples,
            };
            let id = match specialised.specialize(&cache, pipeline, key, &gpu_mesh.layout) {
                Ok(id) => id,
                Err(e) => {
                    warn_once!("a distortion draw's pipeline: {e}");
                    continue;
                }
            };
            let group_key = (is_volume, [distortion.texture_view.id(), modifiers.texture_view.id()]);
            let layout = if is_volume { &layout_3d } else { &layout_2d };
            // Offsets select the draw uniform independently of the bound textures.
            let group = mask.groups.entry(group_key).or_insert_with(|| DrawGroup {
                bind_group: device.create_bind_group(
                    "dao_distortion_mask_group",
                    layout,
                    &BindGroupEntries::sequential((
                        view_binding.clone(),
                        draw_binding.clone(),
                        &distortion.texture_view,
                        &pipeline.distortion_sampler,
                        &modifiers.texture_view,
                        &pipeline.modifier_sampler,
                    )),
                ),
                used: false,
            });
            group.used = true;
            mask.draws.push(PreparedDraw {
                pipeline: id,
                group_key,
                mesh: draw.mesh,
                offset: offsets[i],
            });
        }
        mask.groups.retain(|_, group| std::mem::take(&mut group.used));
    }
}

fn make_view_mask(
    entity: Entity,
    target: &ViewTarget,
    composites: &mut CompositePipelines,
    cache: &PipelineCache,
    device: &RenderDevice,
    queue: &RenderQueue,
) -> Option<PreparedMask> {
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
    Some(PreparedMask {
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
        draw_buffer: None,
        groups: HashMap::new(),
        draws: Vec::new(),
        empty_frames: 0,
    })
}
