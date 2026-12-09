//! The retained character phase and its position in the main opaque pass.

use super::{DrawStage, StageEntities, apply_order};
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
use bevy::render::mesh::allocator::{MeshAllocator, MeshSlabs};
use bevy::render::render_phase::{
    BinnedPhaseItem, BinnedRenderPhase, BinnedRenderPhaseType, CachedRenderPipelinePhaseItem, Draw, DrawError,
    DrawFunctionId, DrawFunctions, InputUniformIndex, PhaseItem, PhaseItemExtraIndex, TrackedRenderPass,
    ViewBinnedRenderPhases,
};
use bevy::render::render_resource::CachedRenderPipelineId;
use bevy::render::sync_world::{MainEntity, MainEntityHashSet};
use bevy::render::view::{ExtractedView, NoIndirectDrawing, RenderVisibleEntities};
use std::ops::Range;

/// The stage of a bin in the sort (the world is first).
pub(super) fn rank(stage: Option<DrawStage>) -> u8 {
    match stage {
        None => 0,
        Some(DrawStage::Gui3d) => 1,
        Some(DrawStage::Characters) => 2,
    }
}
/// The same mesh draw item as `Opaque3d`, with its own draw registry and CPU/GPU batch buffers.
pub(super) struct CharacterOpaque3d(Opaque3d);

impl PhaseItem for CharacterOpaque3d {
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

impl CachedRenderPipelinePhaseItem for CharacterOpaque3d {
    fn cached_pipeline(&self) -> CachedRenderPipelineId {
        self.0.cached_pipeline()
    }
}

impl BinnedPhaseItem for CharacterOpaque3d {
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
pub(super) struct CharacterQueue<'w, 's> {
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

/// Move newly queued opaque character meshes to their own retained phase. Use the same visibility deltas, asset
/// retries and specialization as Bevy's material queue. Changes and removals invalidate the character bin as well.
pub(super) fn queue_characters(
    queue: CharacterQueue,
    mut opaque: ResMut<ViewBinnedRenderPhases<Opaque3d>>,
    mut characters: ResMut<ViewBinnedRenderPhases<CharacterOpaque3d>>,
    draws: Res<DrawFunctions<CharacterOpaque3d>>,
    mut queued: Local<MainEntityHashSet>,
) {
    characters.retain(|view, _| opaque.contains_key(view));
    if queue.stages.characters.is_empty() {
        characters.clear();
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
        characters.prepare_for_new_frame(key, mode);
        let phase = characters.get_mut(&key).unwrap();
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
            if !queue.stages.characters.contains(&main_entity) {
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
            // DaoCharacter uses the forward opaque phase or the transparent phase, according to its alpha mode.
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

/// Bevy invokes non-mesh draws after the world and rings. The character phase has a distinct draw registry, so
/// submitting it here can use the current render pass while the opaque phase holds its own registry lock.
pub(super) struct DrawCharacters;

impl Draw<Opaque3d> for DrawCharacters {
    fn draw<'w>(
        &mut self,
        world: &'w World,
        pass: &mut TrackedRenderPass<'w>,
        view: Entity,
        _: &Opaque3d,
    ) -> Result<(), DrawError> {
        let view_key = world
            .get::<ExtractedView>(view)
            .ok_or(DrawError::InvalidViewQuery)?
            .retained_view_entity;
        if let Some(phase) = world
            .resource::<ViewBinnedRenderPhases<CharacterOpaque3d>>()
            .get(&view_key)
        {
            phase.render(pass, world, view)?;
        }
        Ok(())
    }
}

pub(super) fn order_opaque(
    mut phases: ResMut<ViewBinnedRenderPhases<Opaque3d>>,
    characters: Res<ViewBinnedRenderPhases<CharacterOpaque3d>>,
    stages: Res<StageEntities>,
    draws: Res<DrawFunctions<Opaque3d>>,
    mut order: Local<Vec<(u8, usize)>>,
) {
    let draw_function = draws.read().id::<DrawCharacters>();
    for (view, phase) in phases.iter_mut() {
        if !stages.rings.is_empty() {
            order_by_stage(phase, &mut order, |entity| {
                stages.rings.contains(&entity).then_some(DrawStage::Gui3d)
            });
        }
        queue_character_draw(
            phase,
            characters.get(view).is_some_and(|phase| !phase.is_empty()),
            draw_function,
        );
    }
}

/// Install the callback after Bevy's bin sort. Its synthetic entity belongs only to this phase.
pub(super) fn queue_character_draw(
    phase: &mut BinnedRenderPhase<Opaque3d>,
    has_characters: bool,
    draw_function: DrawFunctionId,
) {
    let entity = MainEntity::from(Entity::PLACEHOLDER);
    if !has_characters {
        phase.remove(entity);
        return;
    }
    let key = (
        Opaque3dBatchSetKey {
            pipeline: CachedRenderPipelineId::INVALID,
            draw_function,
            material_bind_group_index: None,
            slabs: MeshSlabs::default(),
            lightmap_slab: None,
        },
        Opaque3dBinKey {
            asset_id: AssetId::<Mesh>::default().untyped(),
        },
    );
    if let Some(index) = phase.non_mesh_items.get_index_of(&key) {
        // Match the order of removing and re-appending the bin while keeping its entity map allocated.
        let last = phase.non_mesh_items.len() - 1;
        phase.non_mesh_items.swap_indices(index, last);
        return;
    }
    phase.remove(entity);
    phase.add(
        key.0,
        key.1,
        (Entity::PLACEHOLDER, entity),
        InputUniformIndex::default(),
        BinnedRenderPhaseType::NonMesh,
    );
}

/// A bin's entities share a mesh and material. Read its stage once, then keep Bevy's order within each stage.
pub(super) fn order_by_stage(
    phase: &mut BinnedRenderPhase<Opaque3d>,
    order: &mut Vec<(u8, usize)>,
    stage_of: impl Fn(MainEntity) -> Option<DrawStage>,
) {
    order.clear();
    order.extend(phase.unbatchable_meshes.values().enumerate().map(|(index, bin)| {
        (
            rank(bin.entities.keys().next().and_then(|entity| stage_of(*entity))),
            index,
        )
    }));
    apply_order(order, |a, b| phase.unbatchable_meshes.swap_indices(a, b));
}
