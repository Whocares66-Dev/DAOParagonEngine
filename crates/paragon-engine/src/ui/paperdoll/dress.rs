use crate::render::material::character::DaoCharacter;
use bevy::camera::visibility::RenderLayers;
use bevy::mesh::skinning::SkinnedMesh;
use bevy::prelude::*;
use paragon_core::rendering::model_node::{CLONE_UNAVAILABLE_LEVELS, lod_of_band_unavailable};
use std::collections::HashMap;

/// What dressing a copy reads of the figures.
pub(super) struct Parts<'a, 'w, 's> {
    pub(super) children: &'a Query<'w, 's, &'static Children>,
    pub(super) skins: &'a Query<'w, 's, &'static SkinnedMesh>,
    pub(super) meshes: &'a Query<'w, 's, (), With<Mesh3d>>,
    pub(super) materials: &'a Query<'w, 's, &'static MeshMaterial3d<DaoCharacter>>,
    pub(super) models: &'a crate::creature::figure::Figured<'w, 's, &'static crate::creature::model_lod::ModelLods>,
}

/// A figure's creature, the copy made of it (`copy_of`) and the render layer the copy is drawn on.
pub(super) struct Pair {
    pub(super) root: Entity,
    pub(super) copy: Entity,
    pub(super) layer: usize,
}

/// A copy whose entities are all there is dressed as a paperdoll's clone: its skins joined to its own bones, its level
/// of detail the clone's, its meshes on the copy's layer, and each character material its own, as `own` makes it of the
/// figure's. Answers the copy's entity for each of the figure's, and the copy's own materials.
pub(super) fn dress(
    commands: &mut Commands,
    parts: &Parts,
    characters: &mut Assets<DaoCharacter>,
    pair: &Pair,
    own: impl Fn(DaoCharacter) -> DaoCharacter,
) -> (HashMap<Entity, Entity>, Vec<Handle<DaoCharacter>>) {
    // The copy's skins name the joints of the creature, not of the copy: by the two trees' common shape, each joint's
    // counterpart (the portraits' studio does the same).
    let of: HashMap<Entity, Entity> = parts
        .children
        .iter_descendants(pair.root)
        .zip(parts.children.iter_descendants(pair.copy))
        .collect();
    // The copy draws level 0 whatever the figure's band: `RefreshPaperCreature` gives its clone
    // `SetUnavailableLevels(0xE)` (0x007B86B3, CALL 0x00695220 at 0x007B86BE), where the figure in the world shows the
    // meshes of its band's level.
    let clone_level = lod_of_band_unavailable(None, CLONE_UNAVAILABLE_LEVELS); // CALL 0x00A5D5D5
    if let Some(lods) = parts.models.of(pair.root) {
        for (&own_entity, &copied) in &of {
            if parts.meshes.get(copied).is_ok() {
                let shown = lods.shows_at(own_entity, clone_level);
                commands.entity(copied).insert(if shown {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
            }
        }
    }
    let mut materials = Vec::new();
    for d in parts.children.iter_descendants(pair.copy) {
        if let Ok(skin) = parts.skins.get(d) {
            let mut skin = skin.clone();
            for joint in &mut skin.joints {
                if let Some(&own_joint) = of.get(joint) {
                    *joint = own_joint;
                }
            }
            commands.entity(d).insert(skin);
        }
        if parts.meshes.get(d).is_err() {
            continue;
        }
        let mut entity = commands.entity(d);
        entity.insert(RenderLayers::layer(pair.layer));
        if let Ok(MeshMaterial3d(handle)) = parts.materials.get(d)
            && let Some(material) = characters.get(handle).cloned()
        {
            let made = characters.add(own(material));
            entity.insert(crate::render::render_path::PathMaterials::private_character(
                made.clone(),
            ));
            materials.push(made);
        }
    }
    (of, materials)
}
