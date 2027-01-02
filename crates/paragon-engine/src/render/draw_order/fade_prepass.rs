//! Order-independent 2-pass depth prepass for faded models (improvement over the exe, #693).
//!
//! Vanilla DAO's `FadeMode::Model` (`0x00A613B1`) and `FadeMode::Cutoff` (`0x004669C5`) fade meshes
//! in a single pass with `SrcAlpha / OneMinusSrcAlpha` blending and `depth_write = true`. Whenever a
//! deeper surface of a faded model draws before a closer one (overlapping submeshes, stealthed limbs
//! and weapons, or back-to-front triangles within a mesh), both layers pass the depth test and blend
//! twice (`1 - (1 - a)^2`, e.g. 84% instead of 60% at `a = 0.6`).
//!
//! Instead, Paragon groups contiguous faded `Transparent3d` draws belonging to the same [`FadeGroup`]
//! and submits each group in two passes within the existing transparent render pass:
//! 1. **Depth-only pass** (`ColorWrites::empty()`, `blend = None`, original `depth_write = true` and
//!    depth compare, keeping the exact vertex shader and fragment `discard` alpha test while
//!    suppressing stencil writes) writes the frontmost surface depth of the entire faded model.
//! 2. **Color pass** (`depth_write = false`, `depth_compare = Equal`, original blend and stencil)
//!    shades only the winning frontmost pixel so every pixel of the faded model blends exactly once
//!    regardless of submesh or triangle order, while preserving back-to-front layering between
//!    distinct faded models.

use super::{FadeGroup, StageEntities};
use bevy::core_pipeline::core_3d::Transparent3d;
use bevy::prelude::*;
use bevy::render::render_phase::{
    DrawError, DrawFunctions, PhaseItem, SortedRenderPhase, TrackedRenderPass, ViewSortedRenderPhases,
};
use bevy::render::render_resource::{
    CachedRenderPipelineId, ColorWrites, CompareFunction, PipelineCache, RenderPipelineDescriptor, StencilOperation,
};
use std::collections::HashMap;
use std::ops::RangeBounds;

/// Cached `(depth_only, color_equal)` twin pipelines derived from depth-writing blended
/// `Transparent3d` pipelines. `None` caches that the source pipeline is ineligible (e.g.
/// non-depth-writing hair passes, unblended depth-only passes, or skipped zero-opacity fades).
#[derive(Resource, Default)]
pub(super) struct FadePrepassPipelines {
    pairs: HashMap<CachedRenderPipelineId, Option<(CachedRenderPipelineId, CachedRenderPipelineId)>>,
}

impl FadePrepassPipelines {
    pub(super) fn get(
        &self,
        source: CachedRenderPipelineId,
    ) -> Option<(CachedRenderPipelineId, CachedRenderPipelineId)> {
        self.pairs.get(&source).copied().flatten()
    }
}

/// Returns whether `descriptor` is a depth-writing blended pipeline eligible for 2-pass fade
/// rendering (writes depth with a non-trivial depth test and blends into at least one color target).
pub(super) fn is_faded_depth_write_descriptor(descriptor: &RenderPipelineDescriptor) -> bool {
    let Some(depth) = descriptor.depth_stencil.as_ref() else {
        return false;
    };
    if depth.depth_write_enabled != Some(true) {
        return false;
    }
    if matches!(
        depth.depth_compare,
        None | Some(CompareFunction::Always | CompareFunction::Equal | CompareFunction::Never)
    ) {
        return false;
    }
    let Some(fragment) = descriptor.fragment.as_ref() else {
        return false;
    };
    fragment
        .targets
        .iter()
        .flatten()
        .any(|target| target.blend.is_some() && !target.write_mask.is_empty())
}

/// Builds the `(depth_only, color_equal)` pipeline descriptors from a depth-writing blended source
/// pipeline. Both keep the source vertex state, primitive/bias state, and fragment shader (preserving
/// exact clip-space depth invariance and alpha-test `discard`) so `CompareFunction::Equal` matches
/// the winning frontmost pixel identically across Metal, Vulkan, and DX12.
pub(super) fn build_fade_prepass_descriptors(
    source: &RenderPipelineDescriptor,
) -> Option<(RenderPipelineDescriptor, RenderPipelineDescriptor)> {
    if !is_faded_depth_write_descriptor(source) {
        return None;
    }

    let mut depth_only = source.clone();
    if let Some(label) = depth_only.label.as_ref() {
        depth_only.label = Some(format!("{label} (fade depth)").into());
    }
    if let Some(fragment) = depth_only.fragment.as_mut() {
        for target in fragment.targets.iter_mut().flatten() {
            target.blend = None;
            target.write_mask = ColorWrites::empty();
        }
    }
    if let Some(depth) = depth_only.depth_stencil.as_mut() {
        // Keep any stencil comparison test intact while preventing double stencil mutation before the color pass.
        depth.stencil.write_mask = 0;
        for face in [&mut depth.stencil.front, &mut depth.stencil.back] {
            face.fail_op = StencilOperation::Keep;
            face.depth_fail_op = StencilOperation::Keep;
            face.pass_op = StencilOperation::Keep;
        }
    }

    let mut color_equal = source.clone();
    if let Some(label) = color_equal.label.as_ref() {
        color_equal.label = Some(format!("{label} (fade color equal)").into());
    }
    if let Some(depth) = color_equal.depth_stencil.as_mut() {
        depth.depth_write_enabled = Some(false);
        depth.depth_compare = Some(CompareFunction::Equal);
    }

    Some((depth_only, color_equal))
}

/// Queues `(depth_only, color_equal)` twin pipelines for any [`FadeGroup`] items currently in
/// `Transparent3d`. Runs in `RenderSystems::PhaseSort` so Bevy's `process_pipeline_queue_system`
/// compiles newly queued variants before the render graph runs on the same frame.
///
/// Pipelines newly queued during `RenderSystems::Queue` are not yet in `PipelineCache::pipelines`
/// until `process_pipeline_queue_system` runs in `RenderSystems::Render`;
/// [`crate::render::render_pipeline_descriptor`] returns `None` for them (and invalid IDs), so we
/// defer inspecting their descriptor until the next frame rather than panicking (#696).
pub(super) fn prepare_fade_prepass_pipelines(
    stages: Res<StageEntities>,
    phases: Res<ViewSortedRenderPhases<Transparent3d>>,
    cache: Res<PipelineCache>,
    mut fade_pipelines: ResMut<FadePrepassPipelines>,
) {
    if stages.fade_groups.is_empty() {
        return;
    }
    for phase in phases.values() {
        for item in phase.items.values() {
            if !stages.fade_groups.contains_key(&item.main_entity()) {
                continue;
            }
            if fade_pipelines.pairs.contains_key(&item.pipeline) {
                continue;
            }
            let Some(source) = crate::render::render_pipeline_descriptor(&cache, item.pipeline) else {
                continue;
            };
            let pair = build_fade_prepass_descriptors(source).map(|(depth_desc, color_desc)| {
                let depth_id = cache.queue_render_pipeline(depth_desc);
                let color_id = cache.queue_render_pipeline(color_desc);
                (depth_id, color_id)
            });
            fade_pipelines.pairs.insert(item.pipeline, pair);
        }
    }
}

fn with_pipeline(item: &Transparent3d, pipeline: CachedRenderPipelineId) -> Transparent3d {
    Transparent3d {
        sorting_info: item.sorting_info,
        distance: item.distance,
        pipeline,
        entity: item.entity,
        draw_function: item.draw_function,
        batch_range: item.batch_range.clone(),
        extra_index: item.extra_index.clone(),
        indexed: item.indexed,
    }
}

/// Walks `0..len` in order, invoking `draw(index, pipeline_override)` so each contiguous run of
/// depth-writing faded items sharing a [`FadeGroup`] runs its depth-only pass across the whole run
/// before its `Equal`-depth color pass, while ungrouped or compiling items draw single-pass (`None`).
fn visit_transparent_passes<E>(
    len: usize,
    batch_len: impl Fn(usize) -> usize,
    ready_pair: impl Fn(usize) -> Option<(FadeGroup, CachedRenderPipelineId, CachedRenderPipelineId)>,
    mut draw: impl FnMut(usize, Option<CachedRenderPipelineId>) -> Result<(), E>,
) -> Result<(), E> {
    let mut index = 0;
    while index < len {
        let step = batch_len(index);
        if step == 0 {
            index += 1;
            continue;
        }
        let Some((group, _, _)) = ready_pair(index) else {
            draw(index, None)?;
            index += step;
            continue;
        };

        let mut end = index + step;
        while end < len {
            let next_len = batch_len(end);
            if next_len == 0 {
                end += 1;
                continue;
            }
            if ready_pair(end).is_some_and(|(next_group, _, _)| next_group == group) {
                end += next_len;
            } else {
                break;
            }
        }

        // Pass 1: depth-only prepass across every mesh in this faded group.
        let mut cursor = index;
        while cursor < end {
            let step = batch_len(cursor);
            if step == 0 {
                cursor += 1;
                continue;
            }
            let (_, depth_id, _) = ready_pair(cursor).expect("verified ready above");
            draw(cursor, Some(depth_id))?;
            cursor += step;
        }

        // Pass 2: Equal-depth blended color pass across every mesh in this faded group.
        let mut cursor = index;
        while cursor < end {
            let step = batch_len(cursor);
            if step == 0 {
                cursor += 1;
                continue;
            }
            let (_, _, color_id) = ready_pair(cursor).expect("verified ready above");
            draw(cursor, Some(color_id))?;
            cursor += step;
        }

        index = end;
    }
    Ok(())
}

/// Renders a range of `Transparent3d` items, submitting contiguous runs of depth-writing faded
/// meshes sharing a [`FadeGroup`] as a depth-only prepass followed by an `Equal`-depth color pass.
/// Falls back directly to [`SortedRenderPhase::render_range`] when no faded groups are active, and
/// falls back to the original single-pass pipeline for any item whose twin pipelines are still compiling.
pub(super) fn render_transparent_range<'w>(
    phase: &SortedRenderPhase<Transparent3d>,
    render_pass: &mut TrackedRenderPass<'w>,
    world: &'w World,
    view: Entity,
    range: impl RangeBounds<usize>,
) -> Result<(), DrawError> {
    let (Some(stages), Some(fade_pipelines), Some(cache)) = (
        world.get_resource::<StageEntities>(),
        world.get_resource::<FadePrepassPipelines>(),
        world.get_resource::<PipelineCache>(),
    ) else {
        return phase.render_range(render_pass, world, view, range);
    };
    if stages.fade_groups.is_empty() {
        return phase.render_range(render_pass, world, view, range);
    }

    let items = phase
        .items
        .get_range(range)
        .expect("`Range` provided to `render_transparent_range()` is out of bounds");

    let draw_functions = world.resource::<DrawFunctions<Transparent3d>>();
    let mut draw_functions = draw_functions.write();
    draw_functions.prepare(world);

    let ready_pair = |i: usize| -> Option<(FadeGroup, CachedRenderPipelineId, CachedRenderPipelineId)> {
        let item = &items[i];
        let &group = stages.fade_groups.get(&item.main_entity())?;
        let (depth_id, color_id) = fade_pipelines.get(item.pipeline)?;
        if cache.get_render_pipeline(depth_id).is_some() && cache.get_render_pipeline(color_id).is_some() {
            Some((group, depth_id, color_id))
        } else {
            None
        }
    };

    visit_transparent_passes(
        items.len(),
        |i| items[i].batch_range().len(),
        ready_pair,
        |i, override_pipeline| {
            let item = &items[i];
            let draw_function = draw_functions.get_mut(item.draw_function()).unwrap();
            match override_pipeline {
                Some(pipeline) => {
                    let overridden = with_pipeline(item, pipeline);
                    draw_function.draw(world, render_pass, view, &overridden)
                }
                None => draw_function.draw(world, render_pass, view, item),
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::material::effects::{AUTHORED_FORMAT, VFX_AUTHORED};
    use bevy::render::render_resource::{
        BlendState, ColorTargetState, DepthBiasState, DepthStencilState, FragmentState, MultisampleState,
        PrimitiveState, StencilFaceState, StencilState, TextureFormat, VertexState,
    };

    fn test_descriptor(
        depth_write: bool,
        depth_compare: CompareFunction,
        blend: Option<BlendState>,
        write_mask: ColorWrites,
    ) -> RenderPipelineDescriptor {
        let mut shaders = Assets::<Shader>::default();
        let dummy = shaders.add(Shader::from_wgsl(
            "@vertex fn vs() -> @builtin(position) vec4<f32> { return vec4<f32>(0.0); }",
            "dummy.wgsl",
        ));
        let face = StencilFaceState {
            compare: CompareFunction::Always,
            fail_op: StencilOperation::Keep,
            depth_fail_op: StencilOperation::Keep,
            pass_op: StencilOperation::IncrementClamp,
        };
        RenderPipelineDescriptor {
            label: Some("dao_static".into()),
            layout: Vec::new(),
            immediate_size: 0,
            vertex: VertexState {
                shader: dummy.clone(),
                shader_defs: Vec::new(),
                entry_point: None,
                constants: Vec::new(),
                buffers: Vec::new(),
            },
            primitive: PrimitiveState::default(),
            depth_stencil: Some(DepthStencilState {
                format: TextureFormat::Depth32Float,
                depth_write_enabled: Some(depth_write),
                depth_compare: Some(depth_compare),
                stencil: StencilState {
                    front: face,
                    back: face,
                    read_mask: 0xFF,
                    write_mask: 0xFF,
                },
                bias: DepthBiasState::default(),
            }),
            multisample: MultisampleState::default(),
            fragment: Some(FragmentState {
                shader: dummy,
                shader_defs: vec![VFX_AUTHORED.into()],
                entry_point: None,
                constants: Vec::new(),
                targets: vec![Some(ColorTargetState {
                    format: AUTHORED_FORMAT,
                    blend,
                    write_mask,
                })],
            }),
            zero_initialize_workgroup_memory: true,
        }
    }

    #[test]
    fn builds_depth_only_and_equal_color_twins_for_faded_depth_writing_pipelines() {
        let source = test_descriptor(
            true,
            CompareFunction::GreaterEqual,
            Some(BlendState::ALPHA_BLENDING),
            ColorWrites::ALL,
        );
        let (depth_only, color_equal) = build_fade_prepass_descriptors(&source).expect("eligible");

        // Depth-only pass writes depth, suppresses color/blend and stencil mutation, keeps fragment shader for discard.
        let depth_ds = depth_only.depth_stencil.as_ref().unwrap();
        assert_eq!(depth_ds.depth_write_enabled, Some(true));
        assert_eq!(depth_ds.depth_compare, Some(CompareFunction::GreaterEqual));
        assert_eq!(depth_ds.stencil.write_mask, 0);
        assert_eq!(depth_ds.stencil.front.pass_op, StencilOperation::Keep);
        assert_eq!(depth_ds.stencil.back.pass_op, StencilOperation::Keep);
        let depth_target = depth_only.fragment.as_ref().unwrap().targets[0].as_ref().unwrap();
        assert_eq!(depth_target.write_mask, ColorWrites::empty());
        assert_eq!(depth_target.blend, None);
        assert_eq!(depth_target.format, AUTHORED_FORMAT);

        // Color pass disables depth write, compares Equal, keeps original blend/write mask/stencil/VFX_AUTHORED.
        let color_ds = color_equal.depth_stencil.as_ref().unwrap();
        assert_eq!(color_ds.depth_write_enabled, Some(false));
        assert_eq!(color_ds.depth_compare, Some(CompareFunction::Equal));
        assert_eq!(color_ds.stencil.write_mask, 0xFF);
        assert_eq!(color_ds.stencil.front.pass_op, StencilOperation::IncrementClamp);
        let color_frag = color_equal.fragment.as_ref().unwrap();
        assert!(color_frag.shader_defs.contains(&VFX_AUTHORED.into()));
        let color_target = color_frag.targets[0].as_ref().unwrap();
        assert_eq!(color_target.write_mask, ColorWrites::ALL);
        assert_eq!(color_target.blend, Some(BlendState::ALPHA_BLENDING));
    }

    #[test]
    fn skips_non_depth_writing_unblended_and_skipped_pipelines() {
        // Non-depth-writing blended (e.g. hair pass 3, VFX, FadeMode::Tile)
        assert!(
            build_fade_prepass_descriptors(&test_descriptor(
                false,
                CompareFunction::GreaterEqual,
                Some(BlendState::ALPHA_BLENDING),
                ColorWrites::ALL,
            ))
            .is_none()
        );
        // Unblended depth-only (e.g. hair pass 1)
        assert!(
            build_fade_prepass_descriptors(&test_descriptor(
                true,
                CompareFunction::GreaterEqual,
                None,
                ColorWrites::empty(),
            ))
            .is_none()
        );
        // Skipped zero-opacity fade (ColorWrites::empty())
        assert!(
            build_fade_prepass_descriptors(&test_descriptor(
                true,
                CompareFunction::GreaterEqual,
                Some(BlendState::ALPHA_BLENDING),
                ColorWrites::empty(),
            ))
            .is_none()
        );
        // Already Equal-depth pass
        assert!(
            build_fade_prepass_descriptors(&test_descriptor(
                true,
                CompareFunction::Equal,
                Some(BlendState::ALPHA_BLENDING),
                ColorWrites::ALL,
            ))
            .is_none()
        );
    }

    #[test]
    fn groups_same_fade_group_into_depth_then_color_and_separates_distinct_models() {
        let mut world = World::new();
        let door = FadeGroup(world.spawn_empty().id());
        let warden = FadeGroup(world.spawn_empty().id());
        let d_pipe = CachedRenderPipelineId::new(10);
        let c_pipe = CachedRenderPipelineId::new(11);
        let d_char = CachedRenderPipelineId::new(20);
        let c_char = CachedRenderPipelineId::new(21);

        // Order in phase: [smoke (not faded), door_boards, door_uprights, warden_body, warden_sword, hair_pass3 (not eligible)]
        let entries: Vec<Option<(FadeGroup, CachedRenderPipelineId, CachedRenderPipelineId)>> = vec![
            None,
            Some((door, d_pipe, c_pipe)),
            Some((door, d_pipe, c_pipe)),
            Some((warden, d_char, c_char)),
            Some((warden, d_char, c_char)),
            None,
        ];
        let mut emitted = Vec::new();
        visit_transparent_passes(
            entries.len(),
            |_| 1,
            |i| entries[i],
            |idx, pipe| -> Result<(), ()> {
                emitted.push((idx, pipe));
                Ok(())
            },
        )
        .unwrap();

        assert_eq!(
            emitted,
            [
                (0, None),         // smoke single-pass
                (1, Some(d_pipe)), // door depth-only (boards + uprights together)
                (2, Some(d_pipe)),
                (1, Some(c_pipe)), // door Equal-color (boards + uprights together -> uniform 60%)
                (2, Some(c_pipe)),
                (3, Some(d_char)), // warden depth-only (body + sword together, AFTER door color)
                (4, Some(d_char)),
                (3, Some(c_char)), // warden Equal-color (blends cleanly over faded door!)
                (4, Some(c_char)),
                (5, None), // hair pass 3 single-pass
            ]
        );
    }

    /// Regression test for #696: pipelines newly queued during `RenderSystems::Queue` are not yet in
    /// `PipelineCache::pipelines` when `prepare_fade_prepass_pipelines` runs in `PhaseSort`.
    /// Skipping `CachedPipelineState::Queued` avoids panicking in `get_render_pipeline_descriptor`
    /// and retries cleanly once `PipelineCache::process_queue` has drained them.
    #[test]
    fn skips_unprocessed_queued_pipelines_until_process_queue_drains_them() {
        use bevy::core_pipeline::core_3d::TransparentSortingInfo3d;
        use bevy::ecs::system::RunSystemOnce;
        use bevy::render::render_phase::{DrawFunctionId, PhaseItemExtraIndex};
        use bevy::render::sync_world::MainEntity;
        use bevy::render::view::RetainedViewEntity;

        let Some(gpu) = crate::render::test_gpu::resources() else {
            return;
        };
        let cache = PipelineCache::new(gpu.0, false);
        let source_id = cache.queue_render_pipeline(test_descriptor(
            true,
            CompareFunction::GreaterEqual,
            Some(BlendState::ALPHA_BLENDING),
            ColorWrites::ALL,
        ));

        let mut world = World::new();
        let group_entity = world.spawn_empty().id();
        let faded_entity = MainEntity::from(world.spawn_empty().id());
        let invalid_entity = MainEntity::from(world.spawn_empty().id());

        let mut stages = StageEntities::default();
        stages.fade_groups.insert(faded_entity, FadeGroup(group_entity));
        stages.fade_groups.insert(invalid_entity, FadeGroup(group_entity));

        let mut phase = SortedRenderPhase::<Transparent3d>::default();
        for (entity, pipeline) in [
            (faded_entity, source_id),
            (invalid_entity, CachedRenderPipelineId::INVALID),
        ] {
            phase.add_retained(Transparent3d {
                sorting_info: TransparentSortingInfo3d::Sorted {
                    mesh_center: Vec3::ZERO,
                    depth_bias: 0.0,
                },
                distance: 1.0,
                pipeline,
                entity: (Entity::PLACEHOLDER, entity),
                draw_function: DrawFunctionId(0),
                batch_range: 0..1,
                extra_index: PhaseItemExtraIndex::None,
                indexed: true,
            });
        }
        let mut phases = ViewSortedRenderPhases::<Transparent3d>::default();
        phases.insert(RetainedViewEntity::new(group_entity.into(), None, 0), phase);

        world.insert_resource(stages);
        world.insert_resource(phases);
        world.insert_resource(cache);
        world.init_resource::<FadePrepassPipelines>();

        // Frame 0 PhaseSort: source_id is still in `new_pipelines` (not in `pipelines`).
        world.run_system_once(prepare_fade_prepass_pipelines).unwrap();
        assert!(
            !world.resource::<FadePrepassPipelines>().pairs.contains_key(&source_id),
            "unprocessed pipeline must be deferred rather than cached as ineligible"
        );
        assert!(
            !world
                .resource::<FadePrepassPipelines>()
                .pairs
                .contains_key(&CachedRenderPipelineId::INVALID),
            "invalid pipeline id must be safely skipped"
        );

        // Frame 0 Render: `process_queue` drains `source_id` into `PipelineCache::pipelines`.
        world.resource_mut::<PipelineCache>().process_queue();

        // Frame 1 PhaseSort: `source_id` is now inspectable and its `(depth, color)` twins are queued.
        world.run_system_once(prepare_fade_prepass_pipelines).unwrap();
        let (depth_id, color_id) = world
            .resource::<FadePrepassPipelines>()
            .get(source_id)
            .expect("twins must be queued once process_queue drains source_id");
        assert_ne!(depth_id, source_id);
        assert_ne!(color_id, source_id);
        assert_ne!(depth_id, color_id);
    }
}
