//! Ordered effect dispatch; GPU resources are resolved independently of uniform packing.

use super::{DISPLAY_FORMAT, DISPLAY_SRGB_VIEW, FadeMasks, Family, FramePipelines, FrameTargets, SEMANTICS};
use crate::render::frame::FramePlan;
use bevy::ecs::system::SystemParam;
use bevy::prelude::{Handle, Image, Local, Res, With, default};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, BufferId, ComputePassDescriptor, Extent3d, LoadOp, Operations, PipelineCache,
    RenderPassColorAttachment, RenderPassDescriptor, RenderPipeline, StoreOp, Texture as GpuTexture, TextureAspect,
    TextureDescriptor, TextureDimension, TextureFormat, TextureId, TextureUsages, TextureView, TextureViewDescriptor,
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
    output: Option<TextureViewId>,
}

/// One group per planned step bounds the cache as effects change. Texture and buffer identities invalidate it
/// after resize, image replacement, or uniform-buffer growth; dynamic offsets are supplied at draw time.
#[derive(Default)]
pub(super) struct DispatchCache {
    depth: Option<(TextureId, Option<TextureView>)>,
    groups: Vec<Option<(GroupKey, BindGroup)>>,
    compute_groups: Vec<Option<(GroupKey, BindGroup)>>,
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

/// The original EndFrame plan in vanilla mode, or the linear scene effects in HDR mode.
pub(crate) fn frame_effects(view: GameView, effects: Effects, mut ctx: RenderContext) {
    let (target, depth) = view.into_inner();
    draw_effects(
        &effects,
        Frame {
            texture: target.main_texture(),
            view: target.main_texture_view(),
            copy: None,
        },
        depth,
        &mut ctx,
    );
}

pub(super) struct DisplayFrame {
    texture: GpuTexture,
    raw: TextureView,
    srgb: TextureView,
}

impl DisplayFrame {
    fn new(ctx: &RenderContext, size: Extent3d) -> Self {
        let texture = ctx.render_device().create_texture(&TextureDescriptor {
            label: Some("dao_display_frame"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: DISPLAY_FORMAT,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[DISPLAY_SRGB_VIEW],
        });
        let raw = texture.create_view(&TextureViewDescriptor::default());
        let srgb = texture.create_view(&TextureViewDescriptor {
            format: Some(DISPLAY_SRGB_VIEW),
            ..default()
        });
        Self { texture, raw, srgb }
    }
}

pub(super) fn display_effects(
    view: GameView,
    effects: Effects,
    mut display: Local<Option<DisplayFrame>>,
    mut ctx: RenderContext,
) {
    let (target, depth) = view.into_inner();
    if target.main_texture_format() != TextureFormat::Rgba16Float
        || !effects.plan.steps.iter().any(|step| {
            matches!(step, PlannedStep::Draw(draw)
            if SEMANTICS[draw.semantic].runs_after_tonemapping())
        })
    {
        return;
    }
    let Some(transfers) = effects.pipelines.transfer_ids else {
        return;
    };
    let [encode, decode] = transfers.map(|id| effects.cache.get_render_pipeline(id));
    let (Some(encode), Some(decode)) = (encode, decode) else {
        return;
    };
    let size = target.main_texture().size();
    if display.as_ref().is_none_or(|frame| frame.texture.size() != size) {
        *display = Some(DisplayFrame::new(&ctx, size));
    }
    let display = display.as_ref().expect("display frame is allocated");
    // Bevy tonemapping swaps between the two linear Rgba16Float main textures. Store sRGB once for
    // all DAO display effects, then sample the sRGB view to return to linear for the UI and final blit.
    effects.blit(&mut ctx, encode, target.main_texture_view(), &display.srgb);
    draw_effects(
        &effects,
        Frame {
            texture: &display.texture,
            view: &display.raw,
            copy: Some(decode),
        },
        depth,
        &mut ctx,
    );
    let output = target.post_process_write();
    effects.blit(&mut ctx, decode, &display.srgb, output.destination);
}

struct Frame<'a> {
    texture: &'a GpuTexture,
    view: &'a TextureView,
    /// Display captures copy raw sRGB bytes into the named float targets.
    copy: Option<&'a RenderPipeline>,
}

impl Effects<'_> {
    fn blit(&self, ctx: &mut RenderContext, pipeline: &RenderPipeline, source: &TextureView, into: &TextureView) {
        let group = ctx.render_device().create_bind_group(
            "dao_frame_transfer",
            &self.cache.get_bind_group_layout(&self.pipelines.transfer_layout),
            &BindGroupEntries::single(source),
        );
        let mut pass = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
            label: Some("dao_frame_transfer"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: into,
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
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn draw_effects(effects: &Effects, frame: Frame, depth: &ViewDepthStencilTexture, ctx: &mut RenderContext) {
    let Effects {
        plan,
        targets,
        pipelines,
        cache,
        images,
        masks,
    } = effects;
    let Some(binding) = pipelines.values.binding() else {
        return;
    };
    let format = frame.texture.format();
    let display = frame.copy.is_some();
    let split_frame = display || format == TextureFormat::Rgba16Float;
    let targets = if display {
        &pipelines.display_targets
    } else {
        &**targets
    };
    let mut dispatch = pipelines.dispatch.lock().expect("frame dispatch cache");
    let depth_id = depth.texture().id();
    let depth_msaa = depth.texture().sample_count() > 1;
    if dispatch.depth.as_ref().is_none_or(|(id, _)| *id != depth_id) {
        dispatch.depth = Some((depth_id, depth_view(depth)));
    }
    let DispatchCache {
        depth,
        groups,
        compute_groups,
    } = &mut *dispatch;
    let depth = depth.as_ref().and_then(|(_, view)| view.as_ref());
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
            Texture::Curve => image(Some(&plan.curve)),
        }
    };
    let mut current_copies = std::collections::HashSet::new();
    let mut captured_backbuffer = false;
    for (at, step) in plan.steps.iter().enumerate() {
        match step {
            PlannedStep::Copy { source, destination } => {
                let (Surface::BackBuffer, Surface::Target(name)) = (source, destination) else {
                    continue;
                };
                let Some(into) = targets.0.get(name) else { continue };
                let size = frame.texture.size();
                if (size.width, size.height) != into.size
                    || (display && !targets.1.contains_key(name))
                    || (split_frame && !current_copies.insert(name))
                {
                    continue;
                }
                if let Some(copy) = frame.copy {
                    effects.blit(ctx, copy, frame.view, &into.view);
                    captured_backbuffer |= name.as_ref() == "BackBufferCopy";
                } else {
                    ctx.command_encoder().copy_texture_to_texture(
                        frame.texture.as_image_copy(),
                        into.texture.as_image_copy(),
                        size,
                    );
                }
            }
            PlannedStep::Draw(draw) => {
                let semantic = &SEMANTICS[draw.semantic];
                if split_frame && semantic.runs_after_tonemapping() != display {
                    continue;
                }
                if let Some(copy) = frame.copy {
                    // The first display effect can also run without a planned scene capture.
                    if !captured_backbuffer
                        && draw
                            .inputs
                            .iter()
                            .any(|input| matches!(input, Texture::Target(name) if name.as_ref() == "BackBufferCopy"))
                        && let Some(into) = targets.0.get("BackBufferCopy")
                        && into.size == (frame.texture.width(), frame.texture.height())
                    {
                        effects.blit(ctx, copy, frame.view, &into.view);
                        captured_backbuffer = true;
                    }
                }
                // Skipping the other phase's draws can leave several planned captures of the same frame.
                match &draw.into {
                    Surface::BackBuffer => current_copies.clear(),
                    Surface::Target(name) => {
                        current_copies.remove(name);
                    }
                }
                let (Some(first), Some(second)) = (view_of(&draw.inputs[0]), view_of(&draw.inputs[1])) else {
                    continue;
                };
                let (into, output) = match &draw.into {
                    Surface::BackBuffer => (frame.view, None),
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
            }
        }
    }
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
