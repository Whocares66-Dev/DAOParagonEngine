//! The wearers drawn into the view's depth, and their numbers.

use super::phase::WearerPhase;
use super::prepare::{NoWearers, NumberPipelines, ViewWearers};
use crate::render::pre_render::GpuPassTimer;
use bevy::camera::{MainPassResolutionOverride, Viewport};
use bevy::core_pipeline::prepass::ViewPrepassTextures;
use bevy::ecs::query::ROQueryItem;
use bevy::ecs::system::SystemParamItem;
use bevy::ecs::system::lifetimeless::{Read, SRes};
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::render_phase::{
    CachedRenderPipelinePhaseItem, PhaseItem, RenderCommand, RenderCommandResult, TrackedRenderPass,
    ViewBinnedRenderPhases,
};
use bevy::render::render_resource::{
    LoadOp, Operations, PipelineCache, RenderPassColorAttachment, RenderPassDescriptor, StoreOp, TextureView,
};
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::view::{ExtractedView, ViewDepthStencilTexture};

/// The number's pipeline for the item's prepass pipeline.
pub(super) struct SetNumberPipeline;

impl RenderCommand<WearerPhase<true>> for SetNumberPipeline {
    type Param = (SRes<NumberPipelines>, SRes<PipelineCache>);
    type ViewQuery = ();
    type ItemQuery = ();

    fn render<'w>(
        item: &WearerPhase<true>,
        _view: (),
        _entity: Option<()>,
        (pipelines, cache): SystemParamItem<'w, '_, Self::Param>,
        pass: &mut TrackedRenderPass<'w>,
    ) -> RenderCommandResult {
        let Some(pipeline) = pipelines
            .into_inner()
            .get(item.cached_pipeline())
            .and_then(|id| cache.into_inner().get_render_pipeline(id))
        else {
            return RenderCommandResult::Skip;
        };
        pass.set_render_pipeline(pipeline);
        RenderCommandResult::Success
    }
}

/// The item's wearer as the blend constant.
pub(super) struct SetWearerNumber;

impl RenderCommand<WearerPhase<true>> for SetWearerNumber {
    type Param = ();
    type ViewQuery = ();
    type ItemQuery = ();

    fn render<'w>(
        item: &WearerPhase<true>,
        _view: (),
        _entity: Option<()>,
        _param: (),
        pass: &mut TrackedRenderPass<'w>,
    ) -> RenderCommandResult {
        let number = f32::from(item.wearer()) / f32::from(u8::MAX);
        pass.set_blend_constant(LinearRgba::new(number, number, number, number));
        RenderCommandResult::Success
    }
}

/// Binds the view's numbers and the depth behind the wearers for the blended draws; a draw without use for them has no
/// such group in its layout.
pub(crate) struct SetWearers<const I: usize>;

impl<P: PhaseItem, const I: usize> RenderCommand<P> for SetWearers<I> {
    type Param = Option<SRes<NoWearers>>;
    type ViewQuery = Option<Read<ViewWearers>>;
    type ItemQuery = ();

    fn render<'w>(
        _item: &P,
        view: ROQueryItem<'w, '_, Self::ViewQuery>,
        _entity: Option<()>,
        stand_in: SystemParamItem<'w, '_, Self::Param>,
        pass: &mut TrackedRenderPass<'w>,
    ) -> RenderCommandResult {
        let Some(stand_in) = stand_in else {
            return RenderCommandResult::Success;
        };
        let group = view
            .and_then(ViewWearers::group)
            .unwrap_or(&stand_in.into_inner().group);
        pass.set_bind_group(I, group, &[]);
        RenderCommandResult::Success
    }
}

fn cleared(view: &TextureView) -> RenderPassColorAttachment<'_> {
    RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: Operations {
            load: LoadOp::Clear(default()),
            store: StoreOp::Store,
        },
    }
}

/// After the prepass, which left the wearers out: draws them into the view's depth, then their numbers where they are
/// in front, keeps one sample a pixel of those and of the depth there was, and copies the whole depth for its readers.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn draw_wearers(
    world: &World,
    view: ViewQuery<(
        &ExtractedCamera,
        &ExtractedView,
        &ViewDepthStencilTexture,
        &ViewPrepassTextures,
        &ViewWearers,
        Option<&MainPassResolutionOverride>,
    )>,
    depths: Res<ViewBinnedRenderPhases<WearerPhase<false>>>,
    numbers: Res<ViewBinnedRenderPhases<WearerPhase<true>>>,
    cache: Res<PipelineCache>,
    timer: Option<Res<GpuPassTimer>>,
    mut ctx: RenderContext,
) {
    let entity = view.entity();
    let (camera, extracted, depth, prepass, slot, resolution) = view.into_inner();
    let key = &extracted.retained_view_entity;
    let Some(phase) = depths.get(key).filter(|phase| !phase.is_empty()) else {
        return;
    };
    let viewport = Viewport::from_viewport_and_override(camera.viewport.as_ref(), resolution);
    let writes = |label| timer.as_ref().and_then(|timer| timer.pass_writes(label));
    {
        // The attachments of Bevy's prepass (`run_prepass_system`), whose pipelines these are.
        let mut colours = vec![
            prepass.normal.as_ref().map(|texture| texture.get_attachment()),
            prepass.motion_vectors.as_ref().map(|texture| texture.get_attachment()),
            None,
            None,
        ];
        if colours.iter().all(Option::is_none) {
            colours.clear();
        }
        let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some("dao_wearers_depth"),
            color_attachments: &colours,
            depth_stencil_attachment: Some(depth.get_attachment(StoreOp::Store)),
            timestamp_writes: writes("dao_wearers_depth"),
            ..default()
        });
        if let Some(viewport) = &viewport {
            pass.set_camera_viewport(viewport);
        }
        if let Err(err) = phase.render(&mut pass, world, entity) {
            error!("the wearers' depth: {err:?}");
        }
    }
    if slot.ready
        && let Some(targets) = &slot.targets
        && let Some((_, keep_group)) = &targets.keep_group
        && let Some(keep) = cache.get_render_pipeline(targets.keep)
        && let Some(phase) = numbers.get(key)
    {
        {
            let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
                label: Some("dao_wearers_numbers"),
                color_attachments: &[Some(cleared(&targets.drawn))],
                // Tested, not written, yet stored: see distortion_mask/pass.rs (#546).
                depth_stencil_attachment: Some(depth.get_attachment(StoreOp::Store)),
                timestamp_writes: writes("dao_wearers_numbers"),
                ..default()
            });
            if let Some(viewport) = &viewport {
                pass.set_camera_viewport(viewport);
            }
            if let Err(err) = phase.render(&mut pass, world, entity) {
                error!("the wearers' numbers: {err:?}");
            }
        }
        // The prepass's copy of the depth is still the one without the wearers.
        let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some("dao_wearers_keep"),
            color_attachments: &[Some(cleared(&targets.behind)), Some(cleared(&targets.number))],
            timestamp_writes: writes("dao_wearers_keep"),
            ..default()
        });
        pass.set_render_pipeline(keep);
        pass.set_bind_group(0, keep_group, &[]);
        pass.draw(0..3, 0..1);
    }
    if let Some(copy) = &prepass.depth {
        ctx.command_encoder().copy_texture_to_texture(
            depth.texture().as_image_copy(),
            copy.texture.texture.as_image_copy(),
            prepass.size,
        );
    }
}
