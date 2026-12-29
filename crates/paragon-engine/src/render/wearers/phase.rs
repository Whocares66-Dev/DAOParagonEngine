//! The wearers' own depth phases, in place of Bevy's prepass phases.

use super::pass::{SetNumberPipeline, SetWearerNumber};
use super::prepare::NumberPipelines;
use super::{Wearers, prepare_stage_phases};
use bevy::core_pipeline::prepass::{
    AlphaMask3dPrepass, Opaque3dPrepass, OpaqueNoLightmap3dBatchSetKey, OpaqueNoLightmap3dBinKey,
};
use bevy::ecs::system::SystemParam;
use bevy::material::RenderPhaseType;
use bevy::pbr::{
    DrawMesh, PendingPrepassMeshMaterialQueues, PreparedMaterial, PrepassOpaqueDepthOnlyDrawFunction,
    RenderMaterialInstances, RenderMeshInstances, SetMaterialBindGroup, SetMeshBindGroup,
    SetPrepassEmptyMaterialBindGroup, SetPrepassViewBindGroup, SetPrepassViewEmptyBindGroup,
    SpecializedPrepassMaterialPipelineCache,
};
use bevy::prelude::*;
use bevy::render::Extract;
use bevy::render::batching::gpu_preprocessing::{GpuPreprocessingMode, GpuPreprocessingSupport};
use bevy::render::camera::DirtySpecializations;
use bevy::render::erased_render_asset::ErasedRenderAssets;
use bevy::render::mesh::allocator::MeshAllocator;
use bevy::render::render_phase::{
    BinnedPhaseItem, BinnedRenderPhaseType, CachedRenderPipelinePhaseItem, DrawFunctionId, DrawFunctions, PhaseItem,
    PhaseItemBatchSetKey, PhaseItemExtraIndex, SetItemPipeline, ViewBinnedRenderPhases,
};
use bevy::render::render_resource::CachedRenderPipelineId;
use bevy::render::sync_world::{MainEntity, MainEntityHashMap, MainEntityHashSet};
use bevy::render::view::{ExtractedView, NoIndirectDrawing, RenderVisibleEntities};
use std::ops::Range;

/// What a wearer's part is batched by: Bevy's key of the prepass, and the wearer, whose number a batch set shares.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct WearerBatchSetKey {
    prepass: OpaqueNoLightmap3dBatchSetKey,
    wearer: u8,
}

impl PhaseItemBatchSetKey for WearerBatchSetKey {
    fn indexed(&self) -> bool {
        self.prepass.indexed()
    }
}

/// A wearer's parts, opaque and alpha tested alike: into the view's depth (`NUMBER` false), then once more over it for
/// the number. The second draw tests for the depth the first one left, which stands in for every alpha test.
pub(super) struct WearerPhase<const NUMBER: bool> {
    key: WearerBatchSetKey,
    entity: (Entity, MainEntity),
    batch_range: Range<u32>,
    extra_index: PhaseItemExtraIndex,
}

impl<const NUMBER: bool> WearerPhase<NUMBER> {
    pub(super) fn wearer(&self) -> u8 {
        self.key.wearer
    }
}

impl<const NUMBER: bool> PhaseItem for WearerPhase<NUMBER> {
    fn entity(&self) -> Entity {
        self.entity.0
    }

    fn main_entity(&self) -> MainEntity {
        self.entity.1
    }

    fn draw_function(&self) -> DrawFunctionId {
        self.key.prepass.draw_function
    }

    fn batch_range(&self) -> &Range<u32> {
        &self.batch_range
    }

    fn batch_range_mut(&mut self) -> &mut Range<u32> {
        &mut self.batch_range
    }

    fn extra_index(&self) -> PhaseItemExtraIndex {
        self.extra_index.clone()
    }

    fn batch_range_and_extra_index_mut(&mut self) -> (&mut Range<u32>, &mut PhaseItemExtraIndex) {
        (&mut self.batch_range, &mut self.extra_index)
    }
}

impl<const NUMBER: bool> CachedRenderPipelinePhaseItem for WearerPhase<NUMBER> {
    fn cached_pipeline(&self) -> CachedRenderPipelineId {
        self.key.prepass.pipeline
    }
}

impl<const NUMBER: bool> BinnedPhaseItem for WearerPhase<NUMBER> {
    type BatchSetKey = WearerBatchSetKey;
    type BinKey = OpaqueNoLightmap3dBinKey;

    fn new(
        key: Self::BatchSetKey,
        _bin_key: Self::BinKey,
        entity: (Entity, MainEntity),
        batch_range: Range<u32>,
        extra_index: PhaseItemExtraIndex,
    ) -> Self {
        Self {
            key,
            entity,
            batch_range,
            extra_index,
        }
    }
}

/// The material's bind group of a part whose prepass reads its material (an alpha test), and the empty one of a part
/// drawn for its depth alone, as Bevy's `DrawPrepass` and `DrawDepthOnlyPrepass` bind them.
pub(super) type WithMaterial = SetMaterialBindGroup<3>;
pub(super) type DepthOnly = SetPrepassEmptyMaterialBindGroup<3>;

pub(super) type DrawDepth<Material> = (
    SetItemPipeline,
    SetPrepassViewBindGroup<0>,
    SetPrepassViewEmptyBindGroup<1>,
    SetMeshBindGroup<2>,
    Material,
    DrawMesh,
);

pub(super) type DrawNumber<Material> = (
    SetNumberPipeline,
    SetPrepassViewBindGroup<0>,
    SetPrepassViewEmptyBindGroup<1>,
    SetMeshBindGroup<2>,
    Material,
    SetWearerNumber,
    DrawMesh,
);

/// The wearers' parts as the render world has them, with each one's number.
#[derive(Resource, Default)]
pub(super) struct WearerParts(pub(super) MainEntityHashMap<u8>);

/// Takes the parts over. One that became a part, is one no more or changed its number is marked as changed, so that
/// Bevy queues it again and [`queue_wearers`] finds it.
pub(super) fn extract_wearers(
    wearers: Extract<Res<Wearers>>,
    mut parts: ResMut<WearerParts>,
    mut dirty: ResMut<DirtySpecializations>,
) {
    parts.0.retain(|&entity, _| {
        let kept = wearers.parts.contains_key(&*entity);
        if !kept {
            dirty.changed_renderables.insert(entity);
        }
        kept
    });
    for (&entity, &number) in &wearers.parts {
        let entity = MainEntity::from(entity);
        if parts.0.insert(entity, number) != Some(number) {
            dirty.changed_renderables.insert(entity);
        }
    }
}

#[derive(SystemParam)]
pub(super) struct WearerQueue<'w, 's> {
    views: Query<
        'w,
        's,
        (
            &'static ExtractedView,
            &'static RenderVisibleEntities,
            Has<NoIndirectDrawing>,
        ),
    >,
    parts: Res<'w, WearerParts>,
    dirty: Res<'w, DirtySpecializations>,
    pending: Res<'w, PendingPrepassMeshMaterialQueues>,
    pipelines: Res<'w, SpecializedPrepassMaterialPipelineCache>,
    mesh_instances: Res<'w, RenderMeshInstances>,
    material_instances: Res<'w, RenderMaterialInstances>,
    materials: Res<'w, ErasedRenderAssets<PreparedMaterial>>,
    meshes: Res<'w, MeshAllocator>,
    gpu_support: Res<'w, GpuPreprocessingSupport>,
}

/// Moves the wearers' parts from Bevy's prepass phases to their own, by the same deltas Bevy queues its phases by.
#[allow(clippy::too_many_arguments)]
pub(super) fn queue_wearers(
    queue: WearerQueue,
    mut opaque: ResMut<ViewBinnedRenderPhases<Opaque3dPrepass>>,
    mut alpha_mask: ResMut<ViewBinnedRenderPhases<AlphaMask3dPrepass>>,
    mut depths: ResMut<ViewBinnedRenderPhases<WearerPhase<false>>>,
    mut numbers: ResMut<ViewBinnedRenderPhases<WearerPhase<true>>>,
    depth_draws: Res<DrawFunctions<WearerPhase<false>>>,
    number_draws: Res<DrawFunctions<WearerPhase<true>>>,
    mut number_pipelines: ResMut<NumberPipelines>,
    mut queued: Local<MainEntityHashSet>,
) {
    let mode = |no_indirect: bool| {
        queue.gpu_support.min(if no_indirect {
            GpuPreprocessingMode::PreprocessingOnly
        } else {
            GpuPreprocessingMode::Culling
        })
    };
    let views: Vec<_> = queue
        .views
        .iter()
        .filter(|(view, _, _)| opaque.contains_key(&view.retained_view_entity))
        .map(|(view, _, no_indirect)| (view.retained_view_entity, mode(no_indirect)))
        .collect();
    let worn = !queue.parts.0.is_empty();
    depths.retain(|view, _| opaque.contains_key(view));
    numbers.retain(|view, _| opaque.contains_key(view));
    prepare_stage_phases(&mut depths, views.iter().copied(), worn);
    prepare_stage_phases(&mut numbers, views, worn);
    if !worn {
        return;
    }
    let depth_draws = {
        let draws = depth_draws.read();
        [
            draws.id::<DrawDepth<WithMaterial>>(),
            draws.id::<DrawDepth<DepthOnly>>(),
        ]
    };
    let number_draws = {
        let draws = number_draws.read();
        [
            draws.id::<DrawNumber<WithMaterial>>(),
            draws.id::<DrawNumber<DepthOnly>>(),
        ]
    };
    for (view, visible, _) in &queue.views {
        let key = view.retained_view_entity;
        let (Some(opaque), Some(depths), Some(numbers)) =
            (opaque.get_mut(&key), depths.get_mut(&key), numbers.get_mut(&key))
        else {
            continue;
        };
        let Some(visible) = visible.get::<Mesh3d>() else {
            continue;
        };
        for &entity in queue.dirty.iter_to_dequeue(key, visible) {
            depths.remove(entity);
            numbers.remove(entity);
        }
        let (Some(pipelines), Some(pending)) = (queue.pipelines.get(&key), queue.pending.get(&key)) else {
            continue;
        };
        for (_, &main_entity) in queue
            .dirty
            .iter_to_queue(key, visible, &pending.prev_frame, &mut queued)
        {
            let Some(&wearer) = queue.parts.0.get(&main_entity) else {
                continue;
            };
            let Some(&(_, pipeline, prepass_draw)) = pipelines.get(&main_entity) else {
                continue;
            };
            let (Some(material), Some(mesh)) = (
                queue
                    .material_instances
                    .instances
                    .get(&main_entity)
                    .and_then(|instance| queue.materials.get(instance.asset_id)),
                queue.mesh_instances.render_mesh_queue_data(main_entity),
            ) else {
                continue;
            };
            let Some(slabs) = queue.meshes.mesh_slabs(&mesh.mesh_asset_id()) else {
                continue;
            };
            match material.properties.render_phase_type {
                RenderPhaseType::Opaque => opaque.remove(main_entity),
                RenderPhaseType::AlphaMask => {
                    if let Some(phase) = alpha_mask.get_mut(&key) {
                        phase.remove(main_entity);
                    }
                }
                RenderPhaseType::Transmissive | RenderPhaseType::Transparent => continue,
            }
            let depth_only = material
                .properties
                .get_draw_function(PrepassOpaqueDepthOnlyDrawFunction)
                == Some(prepass_draw);
            number_pipelines.want(pipeline);
            let batch_set_key = |draws: [DrawFunctionId; 2]| WearerBatchSetKey {
                prepass: OpaqueNoLightmap3dBatchSetKey {
                    pipeline,
                    draw_function: draws[usize::from(depth_only)],
                    material_bind_group_index: (!depth_only).then_some(material.binding.group.0),
                    slabs,
                },
                wearer,
            };
            let bin_key = OpaqueNoLightmap3dBinKey {
                asset_id: mesh.mesh_asset_id().into(),
            };
            let entity = (Entity::PLACEHOLDER, main_entity);
            depths.remove(main_entity);
            depths.add(
                batch_set_key(depth_draws),
                bin_key.clone(),
                entity,
                mesh.current_uniform_index,
                BinnedRenderPhaseType::mesh(mesh.should_batch(), &queue.gpu_support),
            );
            numbers.remove(main_entity);
            numbers.add(
                batch_set_key(number_draws),
                bin_key,
                entity,
                mesh.current_uniform_index,
                BinnedRenderPhaseType::mesh(mesh.should_batch(), &queue.gpu_support),
            );
        }
    }
}
