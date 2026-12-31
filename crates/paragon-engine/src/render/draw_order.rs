//! The game's draw order between its world and its characters (#395): `dadefaultsub.sub.xml` draws the ground and
//! statics (Terrain, MultipassBatched, EverythingElse, Props), then `3dGUI` (`include class 3dgui`, the selection
//! rings' GeneralGui.mat, Reticle.sta: no depth test, none written), then the character groups (CharacterWeapons,
//! CharacterFace, CharacterEyes, OpaqueCharacters, CharacterHairOpaque), each group in file order (`Submit` 0x0046D0C0
//! runs every group in order, `SubmissionGroup::Render` 0x0046EAA0; DAOLib dev/EFFECTS.md, "The draw-order program"). A
//! ring drawn with no depth test after the ground therefore lies whole on it, and the characters, drawn after it, cover
//! it.
//!
//! Split Bevy's binned opaque phase at the attachment changes. World, GUI and characters
//! each retain their own batch buffers, including when GPU preprocessing is active.
//!
//! The blended objects are drawn farthest first by the eye's distance from each one's node, not by Bevy's planar depth
//! ([`order_transparent`], #430). Blended `DrawMaterial` items retain individual draws so indirect instance compaction
//! preserves their sorted order.

use crate::render::material::{
    character::DaoCharacter,
    effects::{DaoVfx, DaoVfxMesh},
};
use bevy::camera::primitives::Aabb;
use bevy::core_pipeline::core_3d::Transparent3d;
use bevy::ecs::schedule::ScheduleCleanupPolicy;
use bevy::pbr::{DrawMaterial, MeshPipeline, queue_material_meshes};
use bevy::prelude::*;
use bevy::render::batching::NoAutomaticBatching;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_phase::{AddRenderCommand, BinnedRenderPhasePlugin, DrawFunctions, sort_phase_system};
use bevy::render::sync_world::{MainEntity, MainEntityHashMap, MainEntityHashSet};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderSystems};

mod fade_prepass;
mod opaque;
mod transparent;
pub(super) use opaque::prepare_stage_phases;
use opaque::{CharacterOpaque3d, GuiOpaque3d, queue_stage};
pub(super) mod composite;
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

/// World-baked meshes sit at the level root. Trails and splats sort by their bounds,
/// but the particle cloud can drift away from the node used for sorting.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub enum SortOrigin {
    BoundsCenter,
    Node(Vec3),
}

/// Deterministic tie-breaker for co-located transparent meshes (such as overlapping smoke and additive
/// flame emitters attached to the same bone): smaller values draw first when eye distance ties.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SortSubOrder(pub u32);

/// Groups meshes belonging to the same faded model or cutaway (`FadeMode::Model` / `FadeMode::Cutoff`)
/// so `Transparent3d` runs a depth-only prepass across the group before its `Equal`-depth blended color
/// pass (improvement over the exe, #693: eliminates self-double-blending on overlapping faded surfaces).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[component(storage = "SparseSet")]
pub struct FadeGroup(pub Entity);

/// Bit set in [`SortSubOrder`] for additive VFX sprite emitters so co-located alpha-blended smoke
/// always draws before additive fire/glow.
const ADDITIVE_SUB_ORDER_BIT: u32 = 1 << 16;

pub struct DrawOrderPlugin;

impl Plugin for DrawOrderPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(mark_ring)
            .add_observer(mark_character)
            .add_observer(mark_vfx_additive);
        if app.get_sub_app(RenderApp).is_none() {
            return;
        }
        app.add_plugins((
            BinnedRenderPhasePlugin::<CharacterOpaque3d, MeshPipeline>::new(default()),
            BinnedRenderPhasePlugin::<GuiOpaque3d, MeshPipeline>::new(default()),
            composite::CompositePlugin,
        ));
        let render_app = app.sub_app_mut(RenderApp);
        render_app
            .init_resource::<DrawFunctions<CharacterOpaque3d>>()
            .init_resource::<DrawFunctions<GuiOpaque3d>>()
            .add_render_command::<GuiOpaque3d, DrawMaterial>()
            .init_resource::<StageEntities>()
            .init_resource::<fade_prepass::FadePrepassPipelines>()
            .add_render_command::<CharacterOpaque3d, DrawMaterial>()
            .add_render_command::<Transparent3d, DrawBlended>()
            .add_render_command::<Transparent3d, DrawNextBlended>()
            .add_systems(ExtractSchedule, extract_stages)
            .add_systems(
                Render,
                (queue_stage::<true>, queue_stage::<false>)
                    .in_set(RenderSystems::QueueMeshes)
                    .after(queue_material_meshes),
            );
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
                schedule.add_systems(
                    (order_transparent, fade_prepass::prepare_fade_prepass_pipelines)
                        .chain()
                        .in_set(RenderSystems::PhaseSort),
                );
            });
        }
    }
}

#[derive(Resource, Default)]
struct StageEntities {
    rings: MainEntityHashSet,
    transfer_boxes: MainEntityHashMap<Mat4>,
    characters: MainEntityHashSet,
    bounds_origins: MainEntityHashMap<Vec3>,
    sub_orders: MainEntityHashMap<u32>,
    fade_groups: MainEntityHashMap<FadeGroup>,
}

#[allow(clippy::too_many_arguments)]
fn extract_stages(
    changed: Extract<Query<(Entity, &DrawStage), Changed<DrawStage>>>,
    mut removed: Extract<RemovedComponents<DrawStage>>,
    effects: Extract<
        Query<
            (Entity, &Aabb, &GlobalTransform, &ViewVisibility),
            Or<(With<MeshMaterial3d<DaoVfx>>, With<MeshMaterial3d<DaoVfxMesh>>)>,
        >,
    >,
    changed_bounds: Extract<
        Query<
            (Entity, &Aabb, &GlobalTransform, &SortOrigin),
            Or<(Changed<SortOrigin>, Changed<Aabb>, Changed<GlobalTransform>)>,
        >,
    >,
    mut removed_bounds: Extract<RemovedComponents<SortOrigin>>,
    changed_sub_orders: Extract<Query<(Entity, &SortSubOrder), Changed<SortSubOrder>>>,
    mut removed_sub_orders: Extract<RemovedComponents<SortSubOrder>>,
    changed_fade_groups: Extract<Query<(Entity, &FadeGroup), Changed<FadeGroup>>>,
    mut removed_fade_groups: Extract<RemovedComponents<FadeGroup>>,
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
    // Both VFX vertex shaders use the ordinary mesh transform. Include retained draws
    // and use the actual geometry bounds even when the sort origin is elsewhere.
    stages.transfer_boxes.clear();
    for (entity, aabb, transform, visible) in &effects {
        if visible.get() {
            let local =
                Mat4::from_scale_rotation_translation(aabb.half_extents.into(), Quat::IDENTITY, aabb.center.into());
            stages
                .transfer_boxes
                .insert(entity.into(), transform.to_matrix() * local);
        }
    }
    for entity in removed_bounds.read() {
        stages.bounds_origins.remove(&MainEntity::from(entity));
    }
    for (entity, aabb, global, origin) in &changed_bounds {
        let point = match origin {
            SortOrigin::BoundsCenter => aabb.center.into(),
            SortOrigin::Node(position) => *position,
        };
        stages
            .bounds_origins
            .insert(entity.into(), global.transform_point(point));
    }
    for entity in removed_sub_orders.read() {
        stages.sub_orders.remove(&MainEntity::from(entity));
    }
    for (entity, order) in &changed_sub_orders {
        stages.sub_orders.insert(MainEntity::from(entity), order.0);
    }
    for entity in removed_fade_groups.read() {
        stages.fade_groups.remove(&MainEntity::from(entity));
    }
    for (entity, &group) in &changed_fade_groups {
        stages.fade_groups.insert(MainEntity::from(entity), group);
    }
}

/// Tags additive sprite emitters (`DstFactor::One`) with [`ADDITIVE_SUB_ORDER_BIT`] so co-located
/// smoke (`Blend`) always renders before co-located fire/glow (`Addv`).
fn mark_vfx_additive(
    insert: On<Insert<MeshMaterial3d<DaoVfx>>>,
    mut commands: Commands,
    meshes: Query<(&MeshMaterial3d<DaoVfx>, Option<&SortSubOrder>)>,
    materials: Res<Assets<DaoVfx>>,
) {
    let Ok((handle, existing)) = meshes.get(insert.entity) else {
        return;
    };
    let is_additive = materials.get(&handle.0).is_some_and(|material| {
        material
            .state
            .blend
            .is_some_and(|blend| blend.color.dst_factor == bevy::render::render_resource::BlendFactor::One)
    });
    if is_additive {
        let base = existing.map_or(0, |order| order.0);
        commands
            .entity(insert.entity)
            .insert_if_neq(SortSubOrder(base | ADDITIVE_SUB_ORDER_BIT));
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
