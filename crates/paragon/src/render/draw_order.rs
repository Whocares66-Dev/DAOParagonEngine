//! The game's draw order between its world and its characters (#395): `dadefaultsub.sub.xml` draws the ground and
//! statics (Terrain, MultipassBatched, EverythingElse, Props), then `3dGUI` (`include class 3dgui`, the selection
//! rings' GeneralGui.mat, Reticle.sta: no depth test, none written), then the character groups (CharacterWeapons,
//! CharacterFace, CharacterEyes, OpaqueCharacters, CharacterHairOpaque), each group in file order (`Submit` 0x0046D0C0
//! runs every group in order, `SubmissionGroup::Render` 0x0046EAA0; DAOLib dev/EFFECTS.md, "The draw-order program"). A
//! ring drawn with no depth test after the ground therefore lies whole on it, and the characters, drawn after it, cover
//! it.
//!
//! Bevy's `Opaque3d` phase is binned and sorted by pipeline id, so it has no such order. A binned phase cannot be drawn
//! in parts from outside bevy_render either (its batch sets are crate-private), so a pass of our own could not draw
//! "the world, then the rings" from one phase. What can be done is the order of the phase's bins, which the draw walks
//! in order: [`DrawStage`] marks an entity that the program draws after the world, the rings and the character family
//! are made unbatchable (`NoAutomaticBatching`: one bin each, in the phase's last list, `unbatchable_meshes`, which the
//! draw walks after every batchable bin), and that list is stably ordered by stage after Bevy's own sort and before the
//! batches are built from it. The world's bins keep Bevy's order, as the game's `sort by material` is a speed measure,
//! not a rule.
//!
//! The blended objects are drawn farthest first by the eye's distance from each one's node, not by Bevy's planar depth
//! ([`order_transparent`], #430).

use crate::render::material::{character::DaoCharacter, effects::DaoVfxMesh};
use bevy::core_pipeline::core_3d::{Opaque3d, Transparent3d, TransparentSortingInfo3d};
use bevy::pbr::{MeshInputUniform, MeshUniform, RenderMeshInstances, get_mesh_instance_world_from_local};
use bevy::prelude::*;
use bevy::render::batching::gpu_preprocessing::BatchedInstanceBuffers;
use bevy::render::batching::{NoAutomaticBatching, sort_binned_render_phase};
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::render_phase::{
    BinnedRenderPhase, PhaseItem, SortedRenderPhase, ViewBinnedRenderPhases, ViewSortedRenderPhases, sort_phase_system,
};
use bevy::render::sync_world::MainEntity;
use bevy::render::view::ExtractedView;
use bevy::render::{Render, RenderApp, RenderSystems};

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
        app.add_plugins(ExtractComponentPlugin::<DrawStage>::default())
            .add_observer(mark_ring)
            .add_observer(mark_character);
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app.add_systems(
            Render,
            (
                order_unbatchable
                    .in_set(RenderSystems::PhaseSort)
                    .after(sort_binned_render_phase::<Opaque3d>),
                order_transparent
                    .in_set(RenderSystems::PhaseSort)
                    .after(sort_phase_system::<Transparent3d>),
            ),
        );
    }
}

// The marks are made by observers, at the insertion itself: Bevy bins an entity once, when it is first queued, by
// whether it batches (`queue_material_meshes` only requeues what is newly visible or respecialised), so a mark made a
// frame later would leave it in the batchable bins.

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
    commands
        .entity(insert.entity)
        .insert((DrawStage::Characters, NoAutomaticBatching));
}

/// Orders each view's `Opaque3d` unbatchable bins by stage, stably, so that the rings come after the world's and before
/// the figures'. Runs after Bevy's sort of the phase and before its batches are built (`PrepareResourcesBatchPhases`).
fn order_unbatchable(mut phases: ResMut<ViewBinnedRenderPhases<Opaque3d>>, stages: Query<(&MainEntity, &DrawStage)>) {
    let stages: bevy::platform::collections::HashMap<MainEntity, DrawStage> =
        stages.iter().map(|(e, s)| (*e, *s)).collect();
    for phase in phases.values_mut() {
        order_by_stage(phase, |entity| stages.get(&entity).copied());
    }
}

/// The ordering itself. A bin's entities share a mesh and a material, so the first one's stage is the bin's. The bin's
/// entities are keyed by their main entity (the render entity they map to is a placeholder until the phase is
/// prepared).
fn order_by_stage(phase: &mut BinnedRenderPhase<Opaque3d>, stage_of: impl Fn(MainEntity) -> Option<DrawStage>) {
    phase.unbatchable_meshes.sort_by(|_, a, _, b| {
        let stage = |bin: &bevy::render::render_phase::UnbatchableBinnedEntities| {
            rank(bin.entities.keys().next().and_then(|e| stage_of(*e)))
        };
        stage(a).cmp(&stage(b))
    });
}

/// The game sorts its blended objects farthest first (`SODistanceSort::SortFarthestFirst` 0x00472060, `std::_Sort` by
/// `CameraDistanceGreater`). The key is `SODistanceSort::DistanceSquaredToEye` (0x0046F470): the squared distance from
/// the eye (`s_eyePosition`, 0x00C1F570) to the translation of the node's matrix (+0xc, +0x1c, +0x2c), i.e. its origin.
/// Bevy keys its `Transparent3d` phase by the view-space depth of the mesh's bounds' centre instead, so two objects at
/// one depth but different lateral offsets come out in the other order. This system runs after Bevy's sort, puts the
/// game's key in place of the depth term and sorts the phase again, before its batches are built
/// (`PrepareResourcesBatchPhases`). A mesh is drawn by its node's entity or by a child at the identity (level.rs), so
/// the mesh's world translation is the node's.
fn order_transparent(
    views: Query<&ExtractedView>,
    mut phases: ResMut<ViewSortedRenderPhases<Transparent3d>>,
    instances: Res<RenderMeshInstances>,
    buffers: Option<Res<BatchedInstanceBuffers<MeshUniform, MeshInputUniform>>>,
) {
    for view in &views {
        let Some(phase) = phases.get_mut(&view.retained_view_entity) else {
            continue;
        };
        let eye = view.world_from_view.translation();
        order_by_eye_distance(phase, eye, |entity| {
            let data = instances.render_mesh_queue_data(entity)?;
            Some(
                get_mesh_instance_world_from_local(entity, data.current_uniform_index, &instances, buffers.as_deref())
                    .translation,
            )
        });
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
    origin_of: impl Fn(MainEntity) -> Option<Vec3>,
) {
    for item in phase.items.values_mut() {
        if let TransparentSortingInfo3d::Sorted {
            mesh_center,
            depth_bias,
        } = item.sorting_info
        {
            let origin = origin_of(item.main_entity()).unwrap_or(mesh_center);
            item.distance = eye_key(eye, origin, depth_bias);
        }
    }
    phase.sort();
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::core_pipeline::core_3d::{Opaque3dBatchSetKey, Opaque3dBinKey};
    use bevy::render::batching::gpu_preprocessing::GpuPreprocessingMode;
    use bevy::render::mesh::allocator::MeshSlabs;
    use bevy::render::render_phase::{BinnedRenderPhaseType, InputUniformIndex};
    use bevy::render::sync_world::MainEntity;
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
        order_by_stage(phase, stage);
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
        let [ahead, near_side, water] = [(); 3].map(|_| MainEntity::from(world.spawn_empty().id()));
        let origins = [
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
            [water, ahead, near_side],
            "Bevy's planar order, the premise"
        );

        order_by_eye_distance(&mut phase, eye, |entity| {
            origins
                .iter()
                .find(|(e, ..)| *e == entity)
                .map(|(_, origin, _)| *origin)
        });
        assert_eq!(order(&phase), [water, near_side, ahead]);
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
