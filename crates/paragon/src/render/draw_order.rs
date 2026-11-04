//! The game's draw order between its world and its characters (#395): `dadefaultsub.sub.xml` draws the ground and
//! statics (Terrain, MultipassBatched, EverythingElse, Props), then `3dGUI` (`include class 3dgui`, the selection rings'
//! GeneralGui.mat, Reticle.sta: no depth test, none written), then the character groups (CharacterWeapons, CharacterFace,
//! CharacterEyes, OpaqueCharacters, CharacterHairOpaque), each group in file order (`Submit` 0x0046D0C0 runs every group
//! in order, `SubmissionGroup::Render` 0x0046EAA0; DAOLib dev/EFFECTS.md, "The draw-order program"). A ring drawn with no
//! depth test after the ground therefore lies whole on it, and the characters, drawn after it, cover it.
//!
//! Bevy's `Opaque3d` phase is binned and sorted by pipeline id, so it has no such order. A binned phase cannot be drawn in
//! parts from outside bevy_render either (its batch sets are crate-private), so a pass of our own could not draw "the world,
//! then the rings" from one phase. What can be done is the order of the phase's bins, which the draw walks in order:
//! [`DrawStage`] marks an entity that the program draws after the world, the rings and the character family are made
//! unbatchable (`NoAutomaticBatching`: one bin each, in the phase's last list, `unbatchable_meshes`, which the draw walks
//! after every batchable bin), and that list is stably ordered by stage after Bevy's own sort and before the batches are
//! built from it. The world's bins keep Bevy's order, as the game's `sort by material` is a speed measure, not a rule.
//!
//! The same marks serve both render paths: the enhanced path's figures (StandardMaterial) are marked from their vanilla
//! material, so a ring there is drawn after the world and before the figures as well.

use crate::render::material::{DaoCharacter, DaoVfxMesh};
use crate::render::render_path::{PathMaterials, Vanilla};
use bevy::core_pipeline::core_3d::Opaque3d;
use bevy::prelude::*;
use bevy::render::batching::{NoAutomaticBatching, sort_binned_render_phase};
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::render_phase::{BinnedRenderPhase, ViewBinnedRenderPhases};
use bevy::render::sync_world::MainEntity;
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
            .add_observer(mark_character)
            .add_observer(mark_character_path);
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app.add_systems(
            Render,
            order_unbatchable
                .in_set(RenderSystems::PhaseSort)
                .after(sort_binned_render_phase::<Opaque3d>),
        );
    }
}

// The marks are made by observers, at the insertion itself: Bevy bins an entity once, when it is first queued, by whether
// it batches (`queue_material_meshes` only requeues what is newly visible or respecialised), so a mark made a frame later
// would leave it in the batchable bins.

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

/// The same from the vanilla material of a part drawn with another (the enhanced path's StandardMaterial).
fn mark_character_path(insert: On<Insert<PathMaterials>>, mut commands: Commands, paths: Query<&PathMaterials>) {
    if paths
        .get(insert.entity)
        .is_ok_and(|p| matches!(p.vanilla, Vanilla::Character(_)))
    {
        commands
            .entity(insert.entity)
            .insert((DrawStage::Characters, NoAutomaticBatching));
    }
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
/// entities are keyed by their main entity (the render entity they map to is a placeholder until the phase is prepared).
fn order_by_stage(phase: &mut BinnedRenderPhase<Opaque3d>, stage_of: impl Fn(MainEntity) -> Option<DrawStage>) {
    phase.unbatchable_meshes.sort_by(|_, a, _, b| {
        let stage = |bin: &bevy::render::render_phase::UnbatchableBinnedEntities| {
            rank(bin.entities.keys().next().and_then(|e| stage_of(*e)))
        };
        stage(a).cmp(&stage(b))
    });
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

    /// Bevy sorts bins by pipeline id, which here puts the figure first, the ring next and the world's last: the order
    /// brings the world, then the ring, then the figure, looking the stage up by main entity (the bins hold a placeholder
    /// render entity).
    #[test]
    fn the_unbatchable_bins_come_out_world_ring_figure() {
        let mut world = World::new();
        let [figure, ring, ground] = [(); 3].map(|_| MainEntity::from(world.spawn_empty().id()));
        let view = RetainedViewEntity::new(MainEntity::from(world.spawn_empty().id()), None, 0);
        let mut phases = ViewBinnedRenderPhases::<Opaque3d>::default();
        phases.prepare_for_new_frame(view, GpuPreprocessingMode::None);
        let phase = phases.get_mut(&view).unwrap();
        for (pipeline, entity) in [(1, figure), (2, ring), (3, ground)] {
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
        let stage = |e: MainEntity| {
            if e == figure {
                Some(DrawStage::Characters)
            } else if e == ring {
                Some(DrawStage::Gui3d)
            } else {
                None
            }
        };
        order_by_stage(phase, stage);
        let order: Vec<MainEntity> = phase
            .unbatchable_meshes
            .values()
            .map(|bin| *bin.entities.keys().next().unwrap())
            .collect();
        assert_eq!(order, [ground, ring, figure]);
    }
}
