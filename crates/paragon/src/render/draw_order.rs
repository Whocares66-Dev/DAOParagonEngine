//! The game's draw order between its world and its characters (#395): `dadefaultsub.sub.xml` draws the ground and
//! statics (Terrain, MultipassBatched, EverythingElse, Props), then `3dGUI` (`include class 3dgui`, the selection
//! rings' GeneralGui.mat, Reticle.sta: no depth test, none written), then the character groups (CharacterWeapons,
//! CharacterFace, CharacterEyes, OpaqueCharacters, CharacterHairOpaque), each group in file order (`Submit` 0x0046D0C0
//! runs every group in order, `SubmissionGroup::Render` 0x0046EAA0; DAOLib dev/EFFECTS.md, "The draw-order program"). A
//! ring drawn with no depth test after the ground therefore lies whole on it, and the characters, drawn after it, cover
//! it.
//!
//! Bevy 0.20's main opaque pass calls `Opaque3d::render` once, then draws alpha masks and the skybox. The binned phase
//! draws multidrawable and batchable meshes before unbatchable meshes, then invokes custom non-mesh draws. Its
//! pipeline/material keys only sort within those lists, and its prepared batch sets are private. Put the rings at the
//! end of the unbatchable list and use the non-mesh draw hook to submit a separate binned character phase on the same
//! render pass. Bevy prepares and batches that phase normally, including on the indirect GPU path.
//!
//! The blended objects are drawn farthest first by the eye's distance from each one's node, not by Bevy's planar depth
//! ([`order_transparent`], #430). Blended characters retain individual draws so indirect instance compaction preserves
//! their sorted order.

use crate::render::material::{character::DaoCharacter, effects::DaoVfxMesh};
use bevy::core_pipeline::core_3d::{
    Opaque3d, Opaque3dBatchSetKey, Opaque3dBinKey, Transparent3d, TransparentSortingInfo3d,
};
use bevy::ecs::schedule::ScheduleCleanupPolicy;
use bevy::ecs::system::SystemParam;
use bevy::material::OpaqueRendererMethod;
use bevy::math::{Affine3, Affine3Ext, FloatOrd};
use bevy::pbr::{
    DrawMaterial, MainPassOpaqueDrawFunction, MeshInputUniform, MeshPipeline, MeshUniform, PendingMeshMaterialQueues,
    PreparedMaterial, RenderMaterialInstances, RenderMeshInstances, SpecializedMaterialPipelineCache,
    queue_material_meshes,
};
use bevy::prelude::*;
use bevy::render::batching::gpu_preprocessing::{
    BatchedInstanceBuffers, GpuPreprocessingMode, GpuPreprocessingSupport,
};
use bevy::render::batching::{NoAutomaticBatching, sort_binned_render_phase};
use bevy::render::camera::DirtySpecializations;
use bevy::render::erased_render_asset::ErasedRenderAssets;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::mesh::allocator::{MeshAllocator, MeshSlabs};
use bevy::render::render_phase::{
    AddRenderCommand, BinnedPhaseItem, BinnedRenderPhase, BinnedRenderPhasePlugin, BinnedRenderPhaseType,
    CachedRenderPipelinePhaseItem, Draw, DrawError, DrawFunctionId, DrawFunctions, InputUniformIndex, PhaseItem,
    PhaseItemExtraIndex, SortedRenderPhase, TrackedRenderPass, ViewBinnedRenderPhases, ViewRangefinder3d,
    ViewSortedRenderPhases, sort_phase_system,
};
use bevy::render::render_resource::CachedRenderPipelineId;
use bevy::render::sync_world::{MainEntity, MainEntityHashSet};
use bevy::render::view::{ExtractedView, NoIndirectDrawing, RenderVisibleEntities};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderSystems};
use std::ops::Range;

/// Where the program draws an entity relative to the rings: absent, before them (the world); [`Self::Gui3d`], the
/// `3dGUI` group's; [`Self::Characters`], the character groups', after them. The order is the program's.
#[derive(Component, ExtractComponent, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[extract_app(RenderApp)]
pub enum DrawStage {
    Gui3d,
    Characters,
}

/// The stage of a bin in the sort (the world's is first).
fn rank(stage: Option<DrawStage>) -> u8 {
    match stage {
        None => 0,
        Some(DrawStage::Gui3d) => 1,
        Some(DrawStage::Characters) => 2,
    }
}

pub struct DrawOrderPlugin;

impl Plugin for DrawOrderPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(mark_ring).add_observer(mark_character);
        if app.get_sub_app(RenderApp).is_none() {
            return;
        }
        app.add_plugins(BinnedRenderPhasePlugin::<CharacterOpaque3d, MeshPipeline>::new(
            Default::default(),
        ));
        let render_app = app.sub_app_mut(RenderApp);
        render_app
            .init_resource::<DrawFunctions<CharacterOpaque3d>>()
            .init_resource::<StageEntities>()
            .add_render_command::<CharacterOpaque3d, DrawMaterial>()
            .add_render_command::<Transparent3d, DrawBlendedCharacter>()
            .add_render_command::<Transparent3d, DrawNextBlendedCharacter>()
            .add_systems(ExtractSchedule, extract_stages)
            .add_systems(
                Render,
                (
                    queue_characters
                        .in_set(RenderSystems::QueueMeshes)
                        .after(queue_material_meshes),
                    order_opaque
                        .in_set(RenderSystems::PhaseSort)
                        .after(sort_binned_render_phase::<Opaque3d>)
                        .after(sort_binned_render_phase::<CharacterOpaque3d>),
                ),
            );
        render_app
            .world()
            .resource::<DrawFunctions<Opaque3d>>()
            .write()
            .add(DrawCharacters);
    }

    fn finish(&self, app: &mut App) {
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            // Combine Bevy's planar tie-break and our radial key in a single sort.
            render_app.world_mut().schedule_scope(Render, |world, schedule| {
                schedule
                    .remove_systems_in_set(
                        sort_phase_system::<Transparent3d>,
                        world,
                        ScheduleCleanupPolicy::RemoveSystemsOnly,
                    )
                    .expect("Core3d's transparent phase sort must be registered");
                schedule.add_systems(order_transparent.in_set(RenderSystems::PhaseSort));
            });
        }
    }
}

#[derive(Resource, Default)]
struct StageEntities {
    rings: MainEntityHashSet,
    characters: MainEntityHashSet,
}

fn extract_stages(
    changed: Extract<Query<(Entity, &DrawStage), Changed<DrawStage>>>,
    mut removed: Extract<RemovedComponents<DrawStage>>,
    mut stages: ResMut<StageEntities>,
) {
    for entity in removed.read() {
        let entity = MainEntity::from(entity);
        stages.rings.remove(&entity);
        stages.characters.remove(&entity);
    }
    for (entity, stage) in &changed {
        let entity = MainEntity::from(entity);
        match stage {
            DrawStage::Gui3d => {
                stages.characters.remove(&entity);
                stages.rings.insert(entity);
            }
            DrawStage::Characters => {
                stages.rings.remove(&entity);
                stages.characters.insert(entity);
            }
        }
    }
}

/// A selection ring (Reticle.psh and ReticleTint.psh: GeneralGui.mat, class 3dgui) is the `3dGUI` group's.
fn mark_ring(
    insert: On<Insert<MeshMaterial3d<DaoVfxMesh>>>,
    mut commands: Commands,
    meshes: Query<&MeshMaterial3d<DaoVfxMesh>>,
    materials: Res<Assets<DaoVfxMesh>>,
) {
    let Ok(handle) = meshes.get(insert.entity) else { return };
    if materials.get(&handle.0).is_some_and(DaoVfxMesh::is_ring) {
        commands
            .entity(insert.entity)
            .insert((DrawStage::Gui3d, NoAutomaticBatching));
    }
}

/// A figure's parts (the character shader family: bodies, faces, eyes, weapons, hair) are in the groups after `3dGUI`.
fn mark_character(insert: On<Insert<MeshMaterial3d<DaoCharacter>>>, mut commands: Commands) {
    commands.entity(insert.entity).insert(DrawStage::Characters);
}

/// The same mesh draw item as `Opaque3d`, with its own draw registry and CPU/GPU batch buffers.
struct CharacterOpaque3d(Opaque3d);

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
struct CharacterQueue<'w, 's> {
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
fn queue_characters(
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
struct DrawCharacters;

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

fn order_opaque(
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
fn queue_character_draw(phase: &mut BinnedRenderPhase<Opaque3d>, has_characters: bool, draw_function: DrawFunctionId) {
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
fn order_by_stage(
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

/// Sort the original indices along with the keys to preserve ties, then apply the permutation in place.
fn apply_order<K: Ord>(order: &mut [(K, usize)], mut swap: impl FnMut(usize, usize)) {
    order.sort_unstable();
    for start in 0..order.len() {
        let mut index = start;
        loop {
            let next = std::mem::replace(&mut order[index].1, index);
            if next == start {
                break;
            }
            swap(index, next);
            index = next;
        }
    }
}

// Bevy includes the draw function ID in its batch key. These commands both delegate to DrawMaterial.
type DrawBlendedCharacter = (DrawMaterial,);
type DrawNextBlendedCharacter = (DrawBlendedCharacter,);

/// The game sorts its blended objects farthest first (`SODistanceSort::SortFarthestFirst` 0x00472060, `std::_Sort` by
/// `CameraDistanceGreater`). The key is `SODistanceSort::DistanceSquaredToEye` (0x0046F470): the squared distance from
/// the eye (`s_eyePosition`, 0x00C1F570) to the translation of the node's matrix (+0xc, +0x1c, +0x2c), i.e. its origin.
/// Bevy uses planar depth of the mesh bounds instead. Use the mesh's translation, which is also the node's
/// translation (the node owns the mesh or draws it through an identity child). Planar depth breaks exact radial ties
/// just as it did when Bevy's stable sort ran before ours.
fn order_transparent(
    views: Query<&ExtractedView>,
    mut phases: ResMut<ViewSortedRenderPhases<Transparent3d>>,
    instances: Res<RenderMeshInstances>,
    buffers: Option<Res<BatchedInstanceBuffers<MeshUniform, MeshInputUniform>>>,
    stages: Res<StageEntities>,
    draws: Res<DrawFunctions<Transparent3d>>,
    mut order: Local<Vec<((FloatOrd, FloatOrd), usize)>>,
) {
    let (draw_material, character_draws) = {
        let draws = draws.read();
        (
            draws.id::<DrawMaterial>(),
            [
                draws.id::<DrawBlendedCharacter>(),
                draws.id::<DrawNextBlendedCharacter>(),
            ],
        )
    };
    for view in &views {
        let Some(phase) = phases.get_mut(&view.retained_view_entity) else {
            continue;
        };
        order_by_eye_distance(
            phase,
            view.world_from_view.translation(),
            &view.rangefinder3d(),
            &mut order,
            |entity| match instances.as_ref() {
                RenderMeshInstances::CpuBuilding(meshes) => {
                    Some(meshes.get(&entity)?.transforms.world_from_local.translation)
                }
                RenderMeshInstances::GpuBuilding(meshes) => {
                    let index = meshes.get(&entity)?.gpu_specific.current_uniform_index();
                    Some(
                        buffers
                            .as_deref()
                            .and_then(|buffers| buffers.current_input_buffer.get(index))
                            .map_or(Vec3::ZERO, |input| {
                                Affine3::from_transpose(input.world_from_local).translation
                            }),
                    )
                }
            },
        );
        keep_blended_characters_unbatched(phase, &stages.characters, draw_material, character_draws);
    }
}

/// The indirect preprocessing shader can compact instances of one draw in any order. Use distinct draw IDs on
/// adjacent character items after sorting so each retains its own position, including characters that are fading.
fn keep_blended_characters_unbatched(
    phase: &mut SortedRenderPhase<Transparent3d>,
    characters: &MainEntityHashSet,
    draw_material: DrawFunctionId,
    character_draws: [DrawFunctionId; 2],
) {
    for (index, item) in phase.items.values_mut().enumerate() {
        if item.draw_function == draw_material || character_draws.contains(&item.draw_function) {
            item.draw_function = if characters.contains(&item.main_entity()) {
                character_draws[index % 2]
            } else {
                draw_material
            };
        }
    }
}

/// An item's key in the transparent phase: its draw group's bias (`order_bias`, in metres; a hair card's pass adds one
/// a pass) less the eye's distance from its origin, so the farthest sorts first in Bevy's ascending order. The game's
/// key is the distance squared (0x0046F470); the root keeps its order (the root of a non-negative number grows with it)
/// and keeps it in metres, beside the bias.
fn eye_key(eye: Vec3, origin: Vec3, depth_bias: f32) -> f32 {
    depth_bias - eye.distance(origin)
}

/// The rekey and the sort themselves. `origin_of` gives a mesh's origin by its main entity; where it gives none (no
/// mesh instance), the item's own sort centre stands in. An item drawn on top of all (`AlwaysOnTop`) keeps Bevy's key.
fn order_by_eye_distance(
    phase: &mut SortedRenderPhase<Transparent3d>,
    eye: Vec3,
    rangefinder: &ViewRangefinder3d,
    order: &mut Vec<((FloatOrd, FloatOrd), usize)>,
    origin_of: impl Fn(MainEntity) -> Option<Vec3>,
) {
    order.clear();
    order.extend(phase.items.values_mut().enumerate().map(|(index, item)| {
        let planar = item.sorting_info.sort_distance(rangefinder);
        item.distance = match item.sorting_info {
            TransparentSortingInfo3d::Sorted {
                mesh_center,
                depth_bias,
            } => {
                let origin = origin_of(item.main_entity()).unwrap_or(mesh_center);
                eye_key(eye, origin, depth_bias)
            }
            TransparentSortingInfo3d::AlwaysOnTop => planar,
        };
        ((FloatOrd(item.distance), FloatOrd(planar)), index)
    }));
    apply_order(order, |a, b| phase.items.swap_indices(a, b));
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::app::SubApp;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::render::view::RetainedViewEntity;

    /// The program's order: the world, the rings, the characters.
    #[test]
    fn the_stages_are_in_the_programs_order() {
        assert!(rank(None) < rank(Some(DrawStage::Gui3d)));
        assert!(rank(Some(DrawStage::Gui3d)) < rank(Some(DrawStage::Characters)));
    }

    /// Bins the entities as unbatchable meshes, the nth on pipeline n + 1 (so Bevy's sort keeps the order given),
    /// orders them by stage and gives each bin's main entity in the order the draw walks them.
    fn drawn_order(
        world: &mut World,
        entities: &[MainEntity],
        stage: impl Fn(MainEntity) -> Option<DrawStage>,
    ) -> Vec<MainEntity> {
        let view = RetainedViewEntity::new(MainEntity::from(world.spawn_empty().id()), None, 0);
        let mut phases = ViewBinnedRenderPhases::<Opaque3d>::default();
        phases.prepare_for_new_frame(view, GpuPreprocessingMode::None);
        let phase = phases.get_mut(&view).unwrap();
        for (pipeline, &entity) in (1..).zip(entities) {
            phase.add(
                Opaque3dBatchSetKey {
                    pipeline: bevy::render::render_resource::CachedRenderPipelineId::new(pipeline),
                    draw_function: bevy::render::render_phase::DrawFunctionId(0),
                    material_bind_group_index: None,
                    slabs: MeshSlabs::default(),
                    lightmap_slab: None,
                },
                Opaque3dBinKey {
                    asset_id: AssetId::<Mesh>::default().untyped(),
                },
                (Entity::PLACEHOLDER, entity),
                InputUniformIndex::default(),
                BinnedRenderPhaseType::UnbatchableMesh,
            );
        }
        phase.unbatchable_meshes.sort_unstable_keys();
        order_by_stage(phase, &mut Vec::new(), stage);
        phase
            .unbatchable_meshes
            .values()
            .map(|bin| *bin.entities.keys().next().unwrap())
            .collect()
    }

    /// `Submit` walks its groups first to last and renders each once; the only reordering is between groups. Bins of
    /// one stage keep the order they came in (each group's own list is walked as it stands): the world's three, mixed
    /// among a ring and two figures, come out first and in their own order, then the ring, then the figures in theirs.
    #[test]
    fn a_stage_keeps_the_order_of_its_own_bins() {
        let mut world = World::new();
        let [a, ring, b, figure_a, c, figure_b] = [(); 6].map(|_| MainEntity::from(world.spawn_empty().id()));
        let stage = |e: MainEntity| {
            if e == ring {
                Some(DrawStage::Gui3d)
            } else if e == figure_a || e == figure_b {
                Some(DrawStage::Characters)
            } else {
                None
            }
        };
        let order = drawn_order(&mut world, &[figure_a, a, ring, b, figure_b, c], stage);
        assert_eq!(order, [a, b, c, ring, figure_a, figure_b]);
    }

    /// Bevy sorts bins by pipeline id, which here puts the figure first, the ring next and the world's last: the order
    /// brings the world, then the ring, then the figure, looking the stage up by main entity (the bins hold a
    /// placeholder render entity).
    #[test]
    fn the_unbatchable_bins_come_out_world_ring_figure() {
        let mut world = World::new();
        let [figure, ring, ground] = [(); 3].map(|_| MainEntity::from(world.spawn_empty().id()));
        let stage = |e: MainEntity| {
            if e == figure {
                Some(DrawStage::Characters)
            } else if e == ring {
                Some(DrawStage::Gui3d)
            } else {
                None
            }
        };
        let order = drawn_order(&mut world, &[figure, ring, ground], stage);
        assert_eq!(order, [ground, ring, figure]);
    }

    #[test]
    fn batched_characters_draw_after_world_and_rings_in_the_opaque_pass() {
        let mut app = App::new();
        let mut render_app = SubApp::new();
        render_app
            .add_schedule(Render::base_schedule())
            .init_resource::<DrawFunctions<Opaque3d>>()
            .init_resource::<DrawFunctions<Transparent3d>>()
            .add_systems(Render, sort_phase_system::<Transparent3d>);
        app.insert_sub_app(RenderApp, render_app);
        app.add_plugins(DrawOrderPlugin);
        app.finish();
        let world = app.world_mut();
        let view = RetainedViewEntity::new(world.spawn_empty().id().into(), None, 0);
        let ground = MainEntity::from(world.spawn_empty().id());
        let ring = MainEntity::from(world.spawn_empty().id());
        let world_prop = MainEntity::from(world.spawn_empty().id());
        let figures = [(); 2].map(|_| {
            let entity = world.spawn(MeshMaterial3d::<DaoCharacter>(Handle::default()));
            assert_eq!(entity.get::<DrawStage>(), Some(&DrawStage::Characters));
            assert!(!entity.contains::<NoAutomaticBatching>());
            MainEntity::from(entity.id())
        });
        let mut opaque = ViewBinnedRenderPhases::<Opaque3d>::default();
        let mut characters = ViewBinnedRenderPhases::<CharacterOpaque3d>::default();
        opaque.prepare_for_new_frame(view, GpuPreprocessingMode::None);
        characters.prepare_for_new_frame(view, GpuPreprocessingMode::None);
        let opaque_phase = opaque.get_mut(&view).unwrap();
        let character_phase = characters.get_mut(&view).unwrap();
        let key = |pipeline| Opaque3dBatchSetKey {
            pipeline: CachedRenderPipelineId::new(pipeline),
            draw_function: DrawFunctionId(0),
            material_bind_group_index: None,
            slabs: MeshSlabs::default(),
            lightmap_slab: None,
        };
        let bin = Opaque3dBinKey {
            asset_id: AssetId::<Mesh>::default().untyped(),
        };
        for (pipeline, entity, phase_type) in [
            (3, ground, BinnedRenderPhaseType::BatchableMesh),
            (1, ring, BinnedRenderPhaseType::UnbatchableMesh),
            (2, world_prop, BinnedRenderPhaseType::UnbatchableMesh),
        ] {
            opaque_phase.add(
                key(pipeline),
                bin.clone(),
                (Entity::PLACEHOLDER, entity),
                InputUniformIndex::default(),
                phase_type,
            );
        }
        for figure in figures {
            character_phase.add(
                key(0),
                bin.clone(),
                (Entity::PLACEHOLDER, figure),
                InputUniformIndex::default(),
                BinnedRenderPhaseType::BatchableMesh,
            );
        }
        let world = app.sub_app_mut(RenderApp).world_mut();
        let callback = world
            .resource::<DrawFunctions<Opaque3d>>()
            .read()
            .id::<DrawCharacters>();
        let mut stages = StageEntities::default();
        stages.rings.insert(ring);
        world.insert_resource(stages);
        world.insert_resource(opaque);
        world.insert_resource(characters);

        world.run_system_once(sort_binned_render_phase::<Opaque3d>).unwrap();
        world.run_system_once(order_opaque).unwrap();

        let opaque = &world.resource::<ViewBinnedRenderPhases<Opaque3d>>()[&view];
        let characters = &world.resource::<ViewBinnedRenderPhases<CharacterOpaque3d>>()[&view];
        assert_eq!(characters.batchable_meshes.len(), 1);
        assert!(characters.unbatchable_meshes.is_empty());
        // Bevy renders the three opaque lists in this order. The last list calls DrawCharacters.
        let mut draw_order: Vec<_> = opaque
            .batchable_meshes
            .values()
            .flat_map(|bin| bin.entities().keys().copied())
            .chain(
                opaque
                    .unbatchable_meshes
                    .values()
                    .flat_map(|bin| bin.entities.keys().copied()),
            )
            .collect();
        assert_eq!(opaque.non_mesh_items.len(), 1);
        assert_eq!(opaque.non_mesh_items.keys().next().unwrap().0.draw_function, callback);
        draw_order.extend(
            characters
                .batchable_meshes
                .values()
                .flat_map(|bin| bin.entities().keys().copied()),
        );
        assert_eq!(draw_order, [ground, world_prop, ring, figures[0], figures[1]]);

        let other = world.spawn_empty().id().into();
        let mut opaque = world.resource_mut::<ViewBinnedRenderPhases<Opaque3d>>();
        let phase = opaque.get_mut(&view).unwrap();
        let other_draw = DrawFunctionId(callback.0 + 1);
        phase.add(
            Opaque3dBatchSetKey {
                draw_function: other_draw,
                ..key(3)
            },
            bin,
            (Entity::PLACEHOLDER, other),
            InputUniformIndex::default(),
            BinnedRenderPhaseType::NonMesh,
        );
        queue_character_draw(phase, true, callback);
        assert_eq!(
            phase
                .non_mesh_items
                .keys()
                .map(|(key, _)| key.draw_function)
                .collect::<Vec<_>>(),
            [other_draw, callback],
        );
        queue_character_draw(phase, false, callback);
        assert_eq!(phase.non_mesh_items.len(), 1);
        assert_eq!(phase.non_mesh_items.keys().next().unwrap().0.draw_function, other_draw);
    }

    /// The eye at the origin looking down -Z (Bevy's view axis). `near_side` is 9 m deep and 8 m to the side, so 12.04
    /// m from the eye; `ahead` is 10 m deep straight ahead, 10 m from the eye. Bevy's planar depth draws `ahead` first;
    /// the game's `CameraDistanceGreater` (0x0046F470's squared distance, farthest first) draws `near_side` first.
    /// `water` is nearer than both but in an earlier draw group (`WaterPlanes`, one `GROUP_STEP` before
    /// `TransparentGeometry`), so it stays first. Each item's bounds' centre is set off its origin, as Bevy keys by it
    /// and the game does not.
    #[test]
    fn blended_objects_are_drawn_farthest_from_the_eye_first() {
        use bevy::render::render_phase::{DrawFunctionId, PhaseItemExtraIndex};
        use bevy::render::render_resource::CachedRenderPipelineId;
        use paragon_core::rendering::material_instance::GROUP_STEP;

        let mut world = World::new();
        let [ahead, near_side, water, same_distance] = [(); 4].map(|_| MainEntity::from(world.spawn_empty().id()));
        let origins = [
            (same_distance, Vec3::new(8.0, 0.0, -6.0), 0.0),
            (ahead, Vec3::new(0.0, 0.0, -10.0), 0.0),
            (near_side, Vec3::new(8.0, 0.0, -9.0), 0.0),
            (water, Vec3::new(0.0, -1.0, -2.0), -GROUP_STEP),
        ];
        let eye = Vec3::ZERO;
        let rangefinder =
            bevy::render::render_phase::ViewRangefinder3d::from_world_from_view(&bevy::math::Affine3A::IDENTITY);
        let mut phase = SortedRenderPhase::<Transparent3d>::default();
        for (entity, origin, depth_bias) in origins {
            let sorting_info = TransparentSortingInfo3d::Sorted {
                mesh_center: origin + Vec3::new(0.0, 3.0, 0.0),
                depth_bias,
            };
            phase.add_retained(Transparent3d {
                sorting_info,
                distance: sorting_info.sort_distance(&rangefinder),
                pipeline: CachedRenderPipelineId::new(0),
                entity: (Entity::PLACEHOLDER, entity),
                draw_function: DrawFunctionId(0),
                batch_range: 0..1,
                extra_index: PhaseItemExtraIndex::None,
                indexed: true,
            });
        }
        phase.sort();
        let order = |phase: &SortedRenderPhase<Transparent3d>| -> Vec<MainEntity> {
            phase.items.values().map(PhaseItem::main_entity).collect()
        };
        assert_eq!(
            order(&phase),
            [water, ahead, near_side, same_distance],
            "Bevy's planar order, the premise"
        );

        // Reverse the input to verify the radial sort applies Bevy's planar tie-break itself.
        phase.items.reverse();
        order_by_eye_distance(&mut phase, eye, &rangefinder, &mut Vec::new(), |entity| {
            origins
                .iter()
                .find(|(e, ..)| *e == entity)
                .map(|(_, origin, _)| *origin)
        });
        assert_eq!(order(&phase), [water, near_side, ahead, same_distance]);

        let material_draw = DrawFunctionId(0);
        let character_draws = [DrawFunctionId(1), DrawFunctionId(2)];
        let characters = [near_side, ahead, same_distance].into_iter().collect();
        keep_blended_characters_unbatched(&mut phase, &characters, material_draw, character_draws);
        assert_eq!(
            phase.items.values().map(PhaseItem::draw_function).collect::<Vec<_>>(),
            [
                material_draw,
                character_draws[1],
                character_draws[0],
                character_draws[1]
            ],
        );
    }

    /// The key keeps the exe's order: farther from the eye (by the squared distance 0x0046F470 compares) is lower, and
    /// drawn earlier, at any bias.
    #[test]
    fn the_key_orders_as_the_squared_distance() {
        let eye = Vec3::new(1.0, 2.0, 3.0);
        let points = [
            Vec3::new(4.0, -2.0, 0.5),
            Vec3::new(-3.0, 2.0, 3.0),
            Vec3::new(1.0, 2.0, -1.0),
        ];
        for a in points {
            for b in points {
                let farther = eye.distance_squared(a) > eye.distance_squared(b);
                assert_eq!(eye_key(eye, a, 0.0) < eye_key(eye, b, 0.0), farther);
                assert_eq!(eye_key(eye, a, 2.0) < eye_key(eye, b, 2.0), farther);
            }
        }
    }
}
