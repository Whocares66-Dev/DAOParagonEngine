//! The retained GUI and character phases in the main opaque pass.

use super::StageEntities;
use bevy::core_pipeline::core_3d::{Opaque3d, Opaque3dBatchSetKey, Opaque3dBinKey};
use bevy::ecs::system::SystemParam;
use bevy::material::OpaqueRendererMethod;
use bevy::pbr::{
    DrawMaterial, MainPassOpaqueDrawFunction, PendingMeshMaterialQueues, PreparedMaterial, RenderMaterialInstances,
    RenderMeshInstances, SpecializedMaterialPipelineCache,
};
use bevy::prelude::*;
use bevy::render::batching::gpu_preprocessing::{GpuPreprocessingMode, GpuPreprocessingSupport};
use bevy::render::camera::DirtySpecializations;
use bevy::render::erased_render_asset::ErasedRenderAssets;
use bevy::render::mesh::allocator::MeshAllocator;
use bevy::render::render_phase::{
    BinnedPhaseItem, BinnedRenderPhaseType, CachedRenderPipelinePhaseItem, DrawFunctionId, DrawFunctions, PhaseItem,
    PhaseItemExtraIndex, ViewBinnedRenderPhases,
};
use bevy::render::render_resource::CachedRenderPipelineId;
use bevy::render::sync_world::{MainEntity, MainEntityHashSet};
use bevy::render::view::{ExtractedView, NoIndirectDrawing, RenderVisibleEntities};
use std::ops::Range;

/// One retained opaque phase per DAO submission group. Separate instance buffers let us
/// switch colour attachments without disturbing Bevy's indirect draw offsets.
pub(super) type CharacterOpaque3d = StagedOpaque3d<false>;
pub(super) type GuiOpaque3d = StagedOpaque3d<true>;
pub(super) struct StagedOpaque3d<const GUI: bool>(Opaque3d);

impl<const GUI: bool> PhaseItem for StagedOpaque3d<GUI> {
    fn entity(&self) -> Entity {
        self.0.entity()
    }

    fn main_entity(&self) -> MainEntity {
        self.0.main_entity()
    }

    fn draw_function(&self) -> DrawFunctionId {
        self.0.draw_function()
    }

    fn batch_range(&self) -> &Range<u32> {
        self.0.batch_range()
    }

    fn batch_range_mut(&mut self) -> &mut Range<u32> {
        self.0.batch_range_mut()
    }

    fn extra_index(&self) -> PhaseItemExtraIndex {
        self.0.extra_index()
    }

    fn batch_range_and_extra_index_mut(&mut self) -> (&mut Range<u32>, &mut PhaseItemExtraIndex) {
        self.0.batch_range_and_extra_index_mut()
    }
}

impl<const GUI: bool> CachedRenderPipelinePhaseItem for StagedOpaque3d<GUI> {
    fn cached_pipeline(&self) -> CachedRenderPipelineId {
        self.0.cached_pipeline()
    }
}

impl<const GUI: bool> BinnedPhaseItem for StagedOpaque3d<GUI> {
    type BatchSetKey = Opaque3dBatchSetKey;
    type BinKey = Opaque3dBinKey;

    fn new(
        batch_set_key: Self::BatchSetKey,
        bin_key: Self::BinKey,
        entity: (Entity, MainEntity),
        batch_range: Range<u32>,
        extra_index: PhaseItemExtraIndex,
    ) -> Self {
        Self(Opaque3d::new(batch_set_key, bin_key, entity, batch_range, extra_index))
    }
}

#[derive(SystemParam)]
pub(super) struct StageQueue<'w, 's> {
    views: Query<
        'w,
        's,
        (
            &'static ExtractedView,
            &'static RenderVisibleEntities,
            Has<NoIndirectDrawing>,
        ),
    >,
    stages: Res<'w, StageEntities>,
    dirty: Res<'w, DirtySpecializations>,
    pending: Res<'w, PendingMeshMaterialQueues>,
    pipelines: Res<'w, SpecializedMaterialPipelineCache>,
    mesh_instances: Res<'w, RenderMeshInstances>,
    material_instances: Res<'w, RenderMaterialInstances>,
    materials: Res<'w, ErasedRenderAssets<PreparedMaterial>>,
    meshes: Res<'w, MeshAllocator>,
    gpu_support: Res<'w, GpuPreprocessingSupport>,
}

/// Move newly queued opaque stage meshes to their own retained phase. Use the same visibility deltas, asset
/// retries and specialization as Bevy's material queue. Changes and removals invalidate the stage bin as well.
pub(super) fn queue_stage<const GUI: bool>(
    queue: StageQueue,
    mut opaque: ResMut<ViewBinnedRenderPhases<Opaque3d>>,
    mut phases: ResMut<ViewBinnedRenderPhases<StagedOpaque3d<GUI>>>,
    draws: Res<DrawFunctions<StagedOpaque3d<GUI>>>,
    mut queued: Local<MainEntityHashSet>,
) {
    let entities = if GUI {
        &queue.stages.rings
    } else {
        &queue.stages.characters
    };
    phases.retain(|view, _| opaque.contains_key(view));
    if entities.is_empty() {
        phases.clear();
        return;
    }
    let draw_function = draws.read().id::<DrawMaterial>();
    for (view, visible, no_indirect) in &queue.views {
        let key = view.retained_view_entity;
        let Some(opaque) = opaque.get_mut(&key) else { continue };
        let mode = queue.gpu_support.min(if no_indirect {
            GpuPreprocessingMode::PreprocessingOnly
        } else {
            GpuPreprocessingMode::Culling
        });
        phases.prepare_for_new_frame(key, mode);
        let phase = phases.get_mut(&key).unwrap();
        let Some(visible) = visible.get::<Mesh3d>() else {
            continue;
        };

        for &entity in queue.dirty.iter_to_dequeue(key, visible) {
            phase.remove(entity);
        }
        let (Some(pipelines), Some(pending)) = (queue.pipelines.get(&key), queue.pending.get(&key)) else {
            continue;
        };
        for (_, &main_entity) in queue
            .dirty
            .iter_to_queue(key, visible, &pending.prev_frame, &mut queued)
        {
            if !entities.contains(&main_entity) {
                continue;
            }
            let Some(&pipeline) = pipelines.get(&main_entity) else {
                continue;
            };
            let Some(material) = queue
                .material_instances
                .instances
                .get(&main_entity)
                .and_then(|instance| queue.materials.get(instance.asset_id))
            else {
                continue;
            };
            // The material uses the forward opaque phase or the transparent phase, according to its alpha mode.
            if material.properties.alpha_mode != AlphaMode::Opaque
                || material.properties.render_method == OpaqueRendererMethod::Deferred
                || material
                    .properties
                    .get_draw_function(MainPassOpaqueDrawFunction)
                    .is_none()
            {
                continue;
            }
            let Some(mesh) = queue.mesh_instances.render_mesh_queue_data(main_entity) else {
                continue;
            };
            let Some(slabs) = queue.meshes.mesh_slabs(&mesh.mesh_asset_id()) else {
                continue;
            };
            opaque.remove(main_entity);
            phase.remove(main_entity);
            phase.add(
                Opaque3dBatchSetKey {
                    pipeline,
                    draw_function,
                    material_bind_group_index: Some(material.binding.group.0),
                    slabs,
                    lightmap_slab: mesh.shared.lightmap_slab_index().map(|index| *index),
                },
                Opaque3dBinKey {
                    asset_id: mesh.mesh_asset_id().into(),
                },
                (Entity::PLACEHOLDER, main_entity),
                mesh.current_uniform_index,
                BinnedRenderPhaseType::mesh(mesh.should_batch(), &queue.gpu_support),
            );
        }
    }
}
