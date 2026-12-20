//! Submit the distortion mask and composite it onto the view.

use super::{MASK_CLEAR, ViewMask};
use crate::render::render_path::PathCamera;
use bevy::camera::{MainPassResolutionOverride, Viewport};
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::mesh::allocator::MeshAllocator;
use bevy::render::mesh::{RenderMesh, RenderMeshBufferInfo};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    LoadOp, Operations, PipelineCache, RenderPassColorAttachment, RenderPassDescriptor, StoreOp,
};
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::view::{ViewDepthStencilTexture, ViewTarget};
use paragon_core::rendering::frame_effects::effect_file::{clear_color_channels, set_clear_color};

/// What the game's clear stores: `D3DGraphicsDriver::SetClearColor` (slot 12, 0x00868490) packs each float times 255
/// truncated into the ARGB dword `Clear` takes ([`set_clear_color`]), so 0.5 is 127 of 255 and 0.705 is 179.
pub(super) fn truncated(clear: [f32; 4]) -> [f32; 4] {
    clear_color_channels(set_clear_color(clear[0], clear[1], clear[2], clear[3]))
}
/// StaticGeomEnd to DistortionMaskEnd: the mask cleared and drawn, then the composite over the frame.
pub(crate) fn distortion_mask(
    view: ViewQuery<
        (
            &ViewTarget,
            &ViewDepthStencilTexture,
            &ExtractedCamera,
            &ViewMask,
            Option<&MainPassResolutionOverride>,
        ),
        With<PathCamera>,
    >,
    views: Res<crate::render::draw_order::composite::Views>,
    meshes: Res<RenderAssets<RenderMesh>>,
    allocator: Res<MeshAllocator>,
    cache: Res<PipelineCache>,
    mut ctx: RenderContext,
) {
    let entity = view.entity();
    let (target, depth, camera, slot, resolution_override) = view.into_inner();
    let Some(mask) = &slot.0 else { return };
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
        if let Some(viewport) = Viewport::from_viewport_and_override(camera.viewport.as_ref(), resolution_override) {
            pass.set_camera_viewport(&viewport);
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
            pass.set_bind_group(0, mask.group_for(draw), &[draw.offset]);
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
        color_attachments: &[Some(views.attachment(entity, target))],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_render_pipeline(composite);
    pass.set_bind_group(0, &mask.composite_group, &[]);
    pass.draw(0..3, 0..1);
}
