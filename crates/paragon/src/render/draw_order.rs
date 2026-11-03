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
use bevy::render::render_phase::ViewBinnedRenderPhases;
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
            .add_systems(Update, (mark_rings, mark_characters));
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

/// A selection ring (Reticle.psh and ReticleTint.psh: GeneralGui.mat, class 3dgui) is the `3dGUI` group's.
fn mark_rings(
    mut commands: Commands,
    meshes: Query<(Entity, &MeshMaterial3d<DaoVfxMesh>), Added<MeshMaterial3d<DaoVfxMesh>>>,
    materials: Res<Assets<DaoVfxMesh>>,
) {
    for (entity, handle) in &meshes {
        if materials.get(&handle.0).is_some_and(DaoVfxMesh::is_ring) {
            commands.entity(entity).insert((DrawStage::Gui3d, NoAutomaticBatching));
        }
    }
}

/// A figure's parts (the character shader family: bodies, faces, eyes, weapons, hair) are in the groups after `3dGUI`.
fn mark_characters(
    mut commands: Commands,
    added: Query<Entity, Added<MeshMaterial3d<DaoCharacter>>>,
    paths: Query<(Entity, &PathMaterials), Changed<PathMaterials>>,
) {
    for entity in &added {
        commands
            .entity(entity)
            .insert((DrawStage::Characters, NoAutomaticBatching));
    }
    for (entity, materials) in &paths {
        if matches!(materials.vanilla, Vanilla::Character(_)) {
            commands
                .entity(entity)
                .insert((DrawStage::Characters, NoAutomaticBatching));
        }
    }
}

/// Orders each view's `Opaque3d` unbatchable bins by stage, stably, so that the rings come after the world's and before
/// the figures'. Runs after Bevy's sort of the phase and before its batches are built (`PrepareResourcesBatchPhases`).
fn order_unbatchable(mut phases: ResMut<ViewBinnedRenderPhases<Opaque3d>>, stages: Query<&DrawStage>) {
    for phase in phases.values_mut() {
        // A bin's entities share a mesh and a material, so the first one's stage is the bin's.
        phase.unbatchable_meshes.sort_by(|_, a, _, b| {
            let stage = |bin: &bevy::render::render_phase::UnbatchableBinnedEntities| {
                let first = bin.entities.values().next();
                rank(first.and_then(|e| stages.get(*e).ok().copied()))
            };
            stage(a).cmp(&stage(b))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The program's order: the world, the rings, the characters.
    #[test]
    fn the_stages_are_in_the_programs_order() {
        assert!(rank(None) < rank(Some(DrawStage::Gui3d)));
        assert!(rank(Some(DrawStage::Gui3d)) < rank(Some(DrawStage::Characters)));
        assert!(DrawStage::Gui3d < DrawStage::Characters);
    }
}
