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
//! ([`order_transparent`], #430). Blended `DrawMaterial` items retain individual draws so indirect instance compaction
//! preserves their sorted order.

use crate::render::material::{character::DaoCharacter, effects::DaoVfxMesh};
use bevy::camera::primitives::Aabb;
use bevy::core_pipeline::core_3d::{Opaque3d, Transparent3d};
use bevy::ecs::schedule::ScheduleCleanupPolicy;
use bevy::pbr::{DrawMaterial, MeshPipeline, queue_material_meshes};
use bevy::prelude::*;
use bevy::render::batching::{NoAutomaticBatching, sort_binned_render_phase};
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_phase::{AddRenderCommand, BinnedRenderPhasePlugin, DrawFunctions, sort_phase_system};
use bevy::render::sync_world::{MainEntity, MainEntityHashMap, MainEntityHashSet};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderSystems};

mod opaque;
mod transparent;
use opaque::{CharacterOpaque3d, DrawCharacters, order_opaque, queue_characters};
use transparent::{DrawBlended, DrawNextBlended, order_transparent};

#[cfg(test)]
mod tests;

/// Where the program draws an entity relative to the rings: absent, before them (the world); [`Self::Gui3d`], the
/// `3dGUI` group's; [`Self::Characters`], the character groups', after them. The order is the program's.
#[derive(Component, ExtractComponent, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[extract_app(RenderApp)]
pub enum DrawStage {
    Gui3d,
    Characters,
}

/// Marks a world-baked mesh placed at `Transform::IDENTITY` under the level root (particle emitters, splats, weapon
/// trails) whose transparent sort origin is its world-space ECS [`Aabb`] centre rather than its node translation
/// (`Vec3::ZERO`) or Bevy's static `RenderMesh.aabb_center` (which stays at `Vec3::ZERO` for GPU-computed VFX).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SortByBounds;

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
            .add_render_command::<Transparent3d, DrawBlended>()
            .add_render_command::<Transparent3d, DrawNextBlended>()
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
    bounds_origins: MainEntityHashMap<Vec3>,
}

fn extract_stages(
    changed: Extract<Query<(Entity, &DrawStage), Changed<DrawStage>>>,
    mut removed: Extract<RemovedComponents<DrawStage>>,
    changed_bounds: Extract<
        Query<
            (Entity, &Aabb, &GlobalTransform),
            (
                With<SortByBounds>,
                Or<(Added<SortByBounds>, Changed<Aabb>, Changed<GlobalTransform>)>,
            ),
        >,
    >,
    mut removed_bounds: Extract<RemovedComponents<SortByBounds>>,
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
    for entity in removed_bounds.read() {
        stages.bounds_origins.remove(&MainEntity::from(entity));
    }
    for (entity, aabb, global) in &changed_bounds {
        stages.bounds_origins.insert(
            MainEntity::from(entity),
            global.transform_point(Vec3::from(aabb.center)),
        );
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
            .insert_if_neq(DrawStage::Gui3d)
            .insert_if_new(NoAutomaticBatching);
    }
}

/// A figure's parts (the character shader family: bodies, faces, eyes, weapons, hair) are in the groups after `3dGUI`.
fn mark_character(insert: On<Insert<MeshMaterial3d<DaoCharacter>>>, mut commands: Commands) {
    commands.entity(insert.entity).insert_if_neq(DrawStage::Characters);
}
/// Sort the original indices along with the keys to preserve ties, then apply the permutation in place.
fn apply_order<K: Ord>(order: &mut [(K, usize)], mut swap: impl FnMut(usize, usize)) {
    if order.is_sorted() {
        return;
    }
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
