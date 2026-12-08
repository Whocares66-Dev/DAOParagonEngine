//! Ordered effect dispatch; GPU resources are resolved independently of uniform packing.

use super::{FadeMasks, Family, FramePipelines, FrameTargets, PassValues, SEMANTICS};
use crate::render::frame::FramePlan;
use bevy::ecs::system::SystemParam;
use bevy::prelude::{Handle, Image, Res, With, default};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, BufferId, ComputePassDescriptor, LoadOp, Operations, PipelineCache,
    RenderPassColorAttachment, RenderPassDescriptor, StoreOp, TextureAspect, TextureFormat, TextureId, TextureUsages,
    TextureView, TextureViewDescriptor, TextureViewId,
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
    output: Option<TextureViewId>,
}

/// One group per planned step bounds the cache as effects change. Texture and buffer identities invalidate it
/// after resize, image replacement, or uniform-buffer growth; dynamic offsets are supplied at draw time.
#[derive(Default)]
pub(super) struct DispatchCache {
    depth: Option<(TextureId, Option<TextureView>)>,
    groups: Vec<Option<(GroupKey, BindGroup)>>,
    compute_groups: Vec<Option<(GroupKey, BindGroup)>>,
    shoulder_groups: [Option<(TextureViewId, BindGroup)>; 2],
    shoulder_next: usize,
    pub(super) last_values: Vec<Option<PassValues>>,
    pub(super) packed_values: Vec<Option<PassValues>>,
}

/// The depth-only view for DoF. The pipeline binds either single-sample or multisampled depth.
fn depth_view(depth: &ViewDepthStencilTexture) -> Option<TextureView> {
    let texture = depth.texture();
    texture.usage().contains(TextureUsages::TEXTURE_BINDING).then(|| {
        texture.create_view(&TextureViewDescriptor {
            label: Some("dao_dof_depth"),
            aspect: TextureAspect::DepthOnly,
            ..default()
        })
    })
}

type GameView<'w, 's> = ViewQuery<
    'w,
    's,
    (&'static ViewTarget, &'static ViewDepthStencilTexture),
    With<crate::render::frame::GameFrameEffects>,
>;

#[derive(SystemParam)]
pub(crate) struct Effects<'w> {
    plan: Res<'w, FramePlan>,
    targets: Res<'w, FrameTargets>,
    pipelines: Res<'w, FramePipelines>,
    cache: Res<'w, PipelineCache>,
    images: Res<'w, RenderAssets<GpuImage>>,
    masks: Option<Res<'w, FadeMasks>>,
}

/// Run EndFrame on Bevy's view. If no grade reaches the view, roll off highlights before Bevy dithers.
pub(crate) fn frame_effects(view: GameView, effects: Effects, mut ctx: RenderContext) {
    let (target, depth) = view.into_inner();
    let graded = draw_effects(&effects, target, depth, &mut ctx);
    if !graded && target.main_texture_format() == TextureFormat::Rgba16Float {
        apply_shoulder(&effects, target, &mut ctx);
    }
}

fn apply_shoulder(effects: &Effects, target: &ViewTarget, ctx: &mut RenderContext) {
    let Some(pipeline) = effects
        .pipelines
        .shoulder
        .and_then(|id| effects.cache.get_render_pipeline(id))
    else {
        return;
    };
    let output = target.post_process_write();
    let source_id = output.source.id();
    let mut dispatch = effects.pipelines.dispatch.lock().expect("frame dispatch cache");
    let slot = if dispatch.shoulder_groups[0]
        .as_ref()
        .is_some_and(|(id, _)| *id == source_id)
    {
        0
    } else if dispatch.shoulder_groups[1]
        .as_ref()
        .is_some_and(|(id, _)| *id == source_id)
    {
        1
    } else {
        let slot = dispatch.shoulder_next;
        dispatch.shoulder_next = 1 - slot;
        let group = ctx.render_device().create_bind_group(
            "dao_highlight_shoulder",
            &effects.cache.get_bind_group_layout(&effects.pipelines.shoulder_layout),
            &BindGroupEntries::single(output.source),
        );
        dispatch.shoulder_groups[slot] = Some((source_id, group));
        slot
    };
    let group = &dispatch.shoulder_groups[slot]
        .as_ref()
        .expect("shoulder group was prepared")
        .1;
    let mut pass = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
        label: Some("dao_highlight_shoulder"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: output.destination,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load: LoadOp::Clear(default()),
                store: StoreOp::Store,
            },
        })],
        ..default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, &[]);
    pass.draw(0..3, 0..1);
}

fn draw_effects(
    effects: &Effects,
    frame: &ViewTarget,
    depth: &ViewDepthStencilTexture,
    ctx: &mut RenderContext,
) -> bool {
    let Effects {
        plan,
        targets,
        pipelines,
        cache,
        images,
        masks,
    } = effects;
    if plan.steps.is_empty() {
        return false;
    }
    let Some(binding) = pipelines.values.binding() else {
        return false;
    };
    let format = frame.main_texture_format();
    let texture = frame.main_texture();
    let main_view = frame.main_texture_view();
    let mut dispatch = pipelines.dispatch.lock().expect("frame dispatch cache");
    let needs_depth = plan
        .steps
        .iter()
        .any(|step| matches!(step, PlannedStep::Draw(draw) if SEMANTICS[draw.semantic].family == Family::Dof));
    let depth_msaa = if needs_depth {
        let depth_id = depth.texture().id();
        if dispatch.depth.as_ref().is_none_or(|(id, _)| *id != depth_id) {
            dispatch.depth = Some((depth_id, depth_view(depth)));
        }
        depth.texture().sample_count() > 1
    } else {
        false
    };
    let DispatchCache {
        depth,
        groups,
        compute_groups,
        ..
    } = &mut *dispatch;
    let depth = if needs_depth {
        depth.as_ref().and_then(|(_, view)| view.as_ref())
    } else {
        None
    };
    groups.resize_with(plan.steps.len(), || None);
    compute_groups.resize_with(plan.steps.len(), || None);
    let buffer = pipelines.values.buffer().expect("uniform binding has a buffer").id();
    let image = |handle: Option<&Handle<Image>>| handle.and_then(|h| images.get(h)).map(|g| &g.texture_view);
    let view_of = |texture: &Texture| -> Option<&TextureView> {
        match texture {
            Texture::None => Some(&pipelines.blank),
            Texture::Target(name) => targets.0.get(name).map(|t| &t.view),
            Texture::SaturateMask => image(masks.as_deref().map(|m| &m.saturate)),
            Texture::EffectMask => image(masks.as_deref().map(|m| &m.effect)),
            Texture::Curve => image(Some(&plan.curve.image)),
        }
    };
    let mut graded = false;
    for (at, step) in plan.steps.iter().enumerate() {
        match step {
            PlannedStep::Copy { source, destination } => {
                let (Surface::BackBuffer, Surface::Target(name)) = (source, destination) else {
                    continue;
                };
                let Some(into) = targets.0.get(name) else { continue };
                let size = texture.size();
                if (size.width, size.height) == into.size {
                    ctx.command_encoder().copy_texture_to_texture(
                        texture.as_image_copy(),
                        into.texture.as_image_copy(),
                        size,
                    );
                }
            }
            PlannedStep::Draw(draw) => {
                let semantic = &SEMANTICS[draw.semantic];
                let (Some(first), Some(second)) = (view_of(&draw.inputs[0]), view_of(&draw.inputs[1])) else {
                    continue;
                };
                let (into, output) = match &draw.into {
                    Surface::BackBuffer => (main_view, None),
                    Surface::Target(name) => match targets.0.get(name) {
                        Some(t) => (&t.view, Some(t)),
                        None => continue,
                    },
                };
                let format = output.map_or(format, |output| output.format);
                let multisampled_depth = semantic.family == Family::Dof && depth_msaa;
                let pipeline_key = (draw.semantic, format, multisampled_depth);
                let key = GroupKey {
                    family: semantic.family,
                    inputs: [first.id(), second.id()],
                    depth: if semantic.family == Family::Dof {
                        depth.map(TextureView::id)
                    } else {
                        None
                    },
                    buffer,
                    output: None,
                };
                if let Some(output) = output
                    && let Some(compute) = pipelines.compute.get(&output.format)
                    && first.id() != output.view.id()
                    && second.id() != output.view.id()
                    && let Some(workgroup) = semantic.workgroup_size()
                    && let Some(pipeline) = pipelines
                        .compute_ids
                        .get(&pipeline_key)
                        .and_then(|id| cache.get_compute_pipeline(*id))
                    && (semantic.family == Family::Frame || depth.is_some())
                {
                    let key = GroupKey {
                        output: Some(output.view.id()),
                        ..key
                    };
                    let cached = &mut compute_groups[at];
                    if cached.as_ref().is_none_or(|(previous, _)| *previous != key) {
                        let layout =
                            cache.get_bind_group_layout(compute.layouts.get(semantic.family, multisampled_depth));
                        let group = match semantic.family {
                            Family::Frame => ctx.render_device().create_bind_group(
                                "dao_frame_compute_group",
                                &layout,
                                &BindGroupEntries::sequential((
                                    first,
                                    second,
                                    &pipelines.point,
                                    &pipelines.linear,
                                    binding.clone(),
                                    &output.view,
                                )),
                            ),
                            Family::Dof => ctx.render_device().create_bind_group(
                                "dao_dof_compute_group",
                                &layout,
                                &BindGroupEntries::sequential((
                                    first,
                                    second,
                                    &pipelines.point,
                                    &pipelines.linear,
                                    binding.clone(),
                                    &output.view,
                                    depth.expect("compute depth was checked"),
                                )),
                            ),
                        };
                        *cached = Some((key, group));
                    }
                    let group = &cached.as_ref().expect("compute group was prepared").1;
                    let mut pass = ctx.command_encoder().begin_compute_pass(&ComputePassDescriptor {
                        label: Some("dao_frame_compute_pass"),
                        ..default()
                    });
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, group, &[pipelines.offsets[at]]);
                    let (x, y) = dispatch_size(output.size, workgroup);
                    pass.dispatch_workgroups(x, y, 1);
                    continue;
                }
                let Some(pipeline) = pipelines
                    .ids
                    .get(&pipeline_key)
                    .and_then(|id| cache.get_render_pipeline(*id))
                else {
                    continue;
                };
                let cached = &mut groups[at];
                if cached.as_ref().is_none_or(|(previous, _)| *previous != key) {
                    let layout =
                        cache.get_bind_group_layout(pipelines.layouts.get(semantic.family, multisampled_depth));
                    let group = match semantic.family {
                        Family::Frame => ctx.render_device().create_bind_group(
                            "dao_frame_group",
                            &layout,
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
                                &layout,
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
                graded |= semantic.entry == "grade" && output.is_none();
            }
        }
    }
    graded
}

/// Ceiling division also covers partial workgroups at the right and bottom edges.
fn dispatch_size(size: (u32, u32), workgroup: (u32, u32)) -> (u32, u32) {
    (size.0.div_ceil(workgroup.0), size.1.div_ceil(workgroup.1))
}

#[cfg(test)]
mod tests {
    use super::dispatch_size;

    #[test]
    fn dispatch_covers_partial_and_exact_tiles() {
        for group in [(8, 8), (64, 1), (1, 64)] {
            for size in [(1, 1), (64, 64), (65, 127), (1920, 1080), (0, 0)] {
                let dispatched = dispatch_size(size, group);
                assert!(dispatched.0 * group.0 >= size.0);
                assert!(dispatched.1 * group.1 >= size.1);
                assert!(dispatched.0 == 0 || (dispatched.0 - 1) * group.0 < size.0);
                assert!(dispatched.1 == 0 || (dispatched.1 - 1) * group.1 < size.1);
            }
        }
    }
}
