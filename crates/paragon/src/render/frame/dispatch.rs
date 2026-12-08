//! Ordered effect dispatch; GPU resources are resolved independently of uniform packing.

use super::{FadeMasks, Family, FramePipelines, FrameTargets, SEMANTICS};
use crate::render::frame::FramePlan;
use bevy::prelude::{Handle, Image, Res, With, default};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, BufferId, LoadOp, Operations, PipelineCache, RenderPassColorAttachment,
    RenderPassDescriptor, StoreOp, TextureAspect, TextureId, TextureUsages, TextureView, TextureViewDescriptor,
    TextureViewId,
};
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ViewDepthStencilTexture, ViewTarget};
use paragon_core::rendering::frame_effects::PlannedStep;
use paragon_core::rendering::frame_effects::effect_file::{Surface, Texture};

#[derive(PartialEq, Eq)]
struct GroupKey {
    family: Family,
    inputs: [TextureViewId; 2],
    depth: Option<TextureViewId>,
    buffer: BufferId,
}

/// One group per planned step bounds the cache as effects change. Texture and buffer identities invalidate it
/// after resize, image replacement, or uniform-buffer growth; dynamic offsets are supplied at draw time.
#[derive(Default)]
pub(super) struct DispatchCache {
    depth: Option<(TextureId, Option<TextureView>)>,
    groups: Vec<Option<(GroupKey, BindGroup)>>,
}

/// The depth buffer's depth as a view the effect reads, where it was made to be read (main.rs gives the camera
/// TEXTURE_BINDING) and holds the samples the shader declares (the vanilla camera's four).
fn depth_view(depth: &ViewDepthStencilTexture) -> Option<TextureView> {
    let texture = depth.texture();
    (texture.sample_count() > 1 && texture.usage().contains(TextureUsages::TEXTURE_BINDING)).then(|| {
        texture.create_view(&TextureViewDescriptor {
            label: Some("dao_dof_depth"),
            aspect: TextureAspect::DepthOnly,
            ..default()
        })
    })
}

/// The plan's steps in order, at the frame's end (`trigger endframe`, before the vignette and the interface).
pub(crate) fn frame_effects(
    view: ViewQuery<(&ViewTarget, &ViewDepthStencilTexture), With<crate::render::frame::GameFrameEffects>>,
    plan: Res<FramePlan>,
    targets: Res<FrameTargets>,
    pipelines: Res<FramePipelines>,
    cache: Res<PipelineCache>,
    images: Res<RenderAssets<GpuImage>>,
    masks: Option<Res<FadeMasks>>,
    mut ctx: RenderContext,
) {
    let (target, depth) = view.into_inner();
    let Some(binding) = pipelines.values.binding() else {
        return;
    };
    let format = target.main_texture_format();
    let mut dispatch = pipelines.dispatch.lock().expect("frame dispatch cache");
    let depth_id = depth.texture().id();
    if dispatch.depth.as_ref().is_none_or(|(id, _)| *id != depth_id) {
        dispatch.depth = Some((depth_id, depth_view(depth)));
    }
    let DispatchCache { depth, groups } = &mut *dispatch;
    let depth = depth.as_ref().and_then(|(_, view)| view.as_ref());
    groups.resize_with(plan.steps.len(), || None);
    let buffer = pipelines.values.buffer().expect("uniform binding has a buffer").id();
    let frame_layout = cache.get_bind_group_layout(&pipelines.frame_layout);
    let dof_layout = cache.get_bind_group_layout(&pipelines.dof_layout);
    let image = |handle: Option<&Handle<Image>>| handle.and_then(|h| images.get(h)).map(|g| &g.texture_view);
    let view_of = |texture: &Texture| -> Option<&TextureView> {
        match texture {
            Texture::None => Some(&pipelines.blank),
            Texture::Target(name) => targets.0.get(name).map(|t| &t.view),
            Texture::SaturateMask => image(masks.as_deref().map(|m| &m.saturate)),
            Texture::EffectMask => image(masks.as_deref().map(|m| &m.effect)),
            Texture::Curve => image(Some(&plan.curve)),
        }
    };
    for (at, step) in plan.steps.iter().enumerate() {
        match step {
            PlannedStep::Copy { source, destination } => {
                let (Surface::BackBuffer, Surface::Target(name)) = (source, destination) else {
                    continue;
                };
                let Some(into) = targets.0.get(name) else { continue };
                let size = target.main_texture().size();
                if (size.width, size.height) == into.size {
                    ctx.command_encoder().copy_texture_to_texture(
                        target.main_texture().as_image_copy(),
                        into.texture.as_image_copy(),
                        size,
                    );
                }
            }
            PlannedStep::Draw(draw) => {
                let semantic = &SEMANTICS[draw.semantic];
                let Some(pipeline) = pipelines
                    .ids
                    .get(&(draw.semantic, format))
                    .and_then(|id| cache.get_render_pipeline(*id))
                else {
                    continue;
                };
                let (Some(first), Some(second)) = (view_of(&draw.inputs[0]), view_of(&draw.inputs[1])) else {
                    continue;
                };
                let into = match &draw.into {
                    Surface::BackBuffer => target.main_texture_view(),
                    Surface::Target(name) => match targets.0.get(name) {
                        Some(t) => &t.view,
                        None => continue,
                    },
                };
                let key = GroupKey {
                    family: semantic.family,
                    inputs: [first.id(), second.id()],
                    depth: if semantic.family == Family::Dof {
                        depth.map(TextureView::id)
                    } else {
                        None
                    },
                    buffer,
                };
                let cached = &mut groups[at];
                if cached.as_ref().is_none_or(|(previous, _)| *previous != key) {
                    let group = match semantic.family {
                        Family::Frame => ctx.render_device().create_bind_group(
                            "dao_frame_group",
                            &frame_layout,
                            &BindGroupEntries::sequential((
                                first,
                                second,
                                &pipelines.point,
                                &pipelines.linear,
                                binding.clone(),
                            )),
                        ),
                        Family::Dof => {
                            let Some(depth) = depth else { continue };
                            ctx.render_device().create_bind_group(
                                "dao_dof_group",
                                &dof_layout,
                                &BindGroupEntries::sequential((
                                    first,
                                    second,
                                    depth,
                                    &pipelines.point,
                                    binding.clone(),
                                )),
                            )
                        }
                    };
                    *cached = Some((key, group));
                }
                let group = &cached.as_ref().expect("group was prepared").1;
                let mut pass = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
                    label: Some("dao_frame_pass"),
                    color_attachments: &[Some(RenderPassColorAttachment {
                        view: into,
                        depth_slice: None,
                        resolve_target: None,
                        ops: Operations {
                            load: LoadOp::Load,
                            store: StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, group, &[pipelines.offsets[at]]);
                pass.draw(0..3, 0..1);
            }
        }
    }
}
