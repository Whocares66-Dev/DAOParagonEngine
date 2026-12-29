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
use bevy::render::view::{ExtractedView, NoIndirectDrawing, RenderVisibleEntities, RetainedViewEntity};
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

/// Gives every view that has an `Opaque3d` phase this frame a staged phase too, emptied when the stage has no entities
/// (`staged` false), instead of leaving the view without one.
///
/// Bevy's GPU preprocessing keeps each phase's work-item buffers per view across frames and clears them every frame,
/// but only `batch_and_prepare_binned_render_phase` gives a view's buffers this frame's late occlusion-culling dispatch
/// arguments (`init_work_item_buffers`), and it does so only for the views the phase has. The late mesh preprocessing
/// pass (`late_gpu_preprocess`) dispatches for every view that still has buffers. A staged phase removed from a live
/// view (the rings' phase when a line cut takes the selection rings away) therefore left that view's late dispatch
/// reading offset 0 of an argument buffer not written this frame: last frame's counts, last frame's late work items, and
/// indirect-parameter metadata not rebuilt this frame, so `mesh_preprocess.wesl` stored `MeshUniform`s far outside the
/// phase's output buffer (`output[base_output_index + early + late]`). Unchecked on Metal, those stores page-faulted or
/// wedged the GPU (dev/qa/gpu-hang.md).
pub(in crate::render) fn prepare_stage_phases<Item: BinnedPhaseItem>(
    phases: &mut ViewBinnedRenderPhases<Item>,
    views: impl IntoIterator<Item = (RetainedViewEntity, GpuPreprocessingMode)>,
    staged: bool,
) {
    for (view, mode) in views {
        if !staged && phases.get(&view).is_some_and(|phase| !phase.is_empty()) {
            phases.remove(&view);
        }
        phases.prepare_for_new_frame(view, mode);
    }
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
    let mode = |no_indirect: bool| {
        queue.gpu_support.min(if no_indirect {
            GpuPreprocessingMode::PreprocessingOnly
        } else {
            GpuPreprocessingMode::Culling
        })
    };
    prepare_stage_phases(
        &mut phases,
        queue
            .views
            .iter()
            .filter(|(view, _, _)| opaque.contains_key(&view.retained_view_entity))
            .map(|(view, _, no_indirect)| (view.retained_view_entity, mode(no_indirect))),
        !entities.is_empty(),
    );
    if entities.is_empty() {
        return;
    }
    let draw_function = draws.read().id::<DrawMaterial>();
    for (view, visible, _) in &queue.views {
        let key = view.retained_view_entity;
        let Some(opaque) = opaque.get_mut(&key) else { continue };
        let Some(phase) = phases.get_mut(&key) else { continue };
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

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::UntypedAssetId;
    use bevy::render::mesh::allocator::MeshSlabs;
    use bevy::render::render_phase::{BinnedRenderPhase, InputUniformIndex};

    fn view(index: u32) -> RetainedViewEntity {
        RetainedViewEntity::new(MainEntity::from(Entity::PLACEHOLDER), None, index)
    }

    /// A view keeps its staged phase, emptied, when the stage loses its last entity: Bevy prepares a phase's late
    /// occlusion-culling dispatch only for the views the phase has.
    #[test]
    fn an_emptied_stage_keeps_an_empty_phase_for_every_view_with_an_opaque_phase() {
        let mode = GpuPreprocessingMode::Culling;
        let mut phases = ViewBinnedRenderPhases::<GuiOpaque3d>::default();
        prepare_stage_phases(&mut phases, [(view(0), mode), (view(1), mode)], true);
        phases.get_mut(&view(0)).unwrap().add(
            Opaque3dBatchSetKey {
                pipeline: CachedRenderPipelineId::INVALID,
                draw_function: DrawFunctionId(0),
                material_bind_group_index: None,
                slabs: MeshSlabs::default(),
                lightmap_slab: None,
            },
            Opaque3dBinKey {
                asset_id: UntypedAssetId::from(AssetId::<Mesh>::default()),
            },
            (Entity::PLACEHOLDER, MainEntity::from(Entity::PLACEHOLDER)),
            InputUniformIndex(0),
            BinnedRenderPhaseType::UnbatchableMesh,
        );
        assert!(!phases[&view(0)].is_empty());

        prepare_stage_phases(&mut phases, [(view(0), mode), (view(1), mode)], false);
        for index in 0..2 {
            assert!(phases.get(&view(index)).is_some_and(BinnedRenderPhase::is_empty));
        }
    }
}
