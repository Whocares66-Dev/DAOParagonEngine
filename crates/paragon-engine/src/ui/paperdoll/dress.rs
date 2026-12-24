use crate::render::material::character::{DaoCharacter, provide_remote_material_params};
use crate::render::render_path::PathMaterials;
use bevy::camera::visibility::RenderLayers;
use bevy::ecs::entity::EntityHashMap;
use bevy::mesh::skinning::SkinnedMesh;
use bevy::prelude::*;
use paragon_core::rendering::model_node::{CLONE_UNAVAILABLE_LEVELS, lod_of_band_unavailable};

/// What dressing a copy reads of the figures.
pub(super) struct Parts<'a, 'w, 's> {
    pub(super) children: &'a Query<'w, 's, &'static Children>,
    pub(super) skins: &'a Query<'w, 's, &'static SkinnedMesh>,
    pub(super) meshes: &'a Query<'w, 's, (), (With<Mesh3d>, Without<crate::render::vfx::start::EffectVisualMesh>)>,
    pub(super) hidden: &'a Query<'w, 's, &'static crate::creature::model_lod::NodeHidden>,
    pub(super) materials: &'a Query<'w, 's, &'static MeshMaterial3d<DaoCharacter>>,
    pub(super) path_materials: &'a Query<'w, 's, &'static PathMaterials>,
    pub(super) models: &'a crate::creature::figure::Figured<'w, 's, &'static crate::creature::model_lod::ModelLods>,
    pub(super) default_white: Option<&'a Handle<Image>>,
}

/// A figure's creature, the copy made of it (`copy_of`) and the render layer the copy is drawn on.
pub(super) struct Pair {
    pub(super) root: Entity,
    pub(super) copy: Entity,
    pub(super) layer: usize,
}

/// A copy whose entities are all there is dressed as a paperdoll's clone: its skins joined to its own bones via the
/// exact `of` (`source -> copy`) map captured during cloning, its level of detail the clone's, its meshes on the
/// copy's layer, and each character material its own, as `own` makes it of the figure's. Answers the copy's own
/// materials.
pub(super) fn dress(
    commands: &mut Commands,
    parts: &Parts,
    characters: &mut Assets<DaoCharacter>,
    pair: &Pair,
    of: &EntityHashMap<Entity>,
    own: impl Fn(DaoCharacter) -> DaoCharacter,
) -> Vec<Handle<DaoCharacter>> {
    // The copy draws level 0 whatever the figure's band: `RefreshPaperCreature` gives its clone
    // `SetUnavailableLevels(0xE)` (0x007B86B3, CALL 0x00695220 at 0x007B86BE), where the figure in the world shows the
    // meshes of its band's level. Only meshes tracked by `ModelLods` are switched, and semantically hidden nodes
    // (`NodeHidden`, e.g. decapitation stumps, `default_hidden` sub-meshes, `HideNode` clip events) stay hidden,
    // matching `show_lod`.
    let clone_level = lod_of_band_unavailable(None, CLONE_UNAVAILABLE_LEVELS); // CALL 0x00A5D5D5
    if let Some(lods) = parts.models.of(pair.root) {
        for own_entity in lods.mesh_entities() {
            let Some(&copied) = of.get(&own_entity) else {
                continue;
            };
            if copied != pair.copy && parts.meshes.get(copied).is_ok() {
                let semantically_hidden = parts.hidden.get(own_entity).is_ok_and(|h| h.0);
                let shown = !semantically_hidden && lods.shows_at(own_entity, clone_level);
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
        // Clone from the pre-override authored material when an active fade (e.g. Fade Shroud,
        // stealth, camera cutoff) or hover/glow tint replaced `MeshMaterial3d`, and strip any
        // live VFX remote material (`rmp` / `remote_decal`) so world spell VFX do not carry into
        // the paperdoll.
        let source_handle = parts
            .path_materials
            .get(d)
            .ok()
            .and_then(PathMaterials::original_character)
            .or_else(|| parts.materials.get(d).ok().map(|m| &m.0));
        if let Some(handle) = source_handle
            && let Some(mut material) = characters.get(handle).cloned()
        {
            material.params.rmp = provide_remote_material_params(None, None);
            if let Some(white) = parts.default_white {
                material.remote_decal = white.clone();
            }
            let made = characters.add(own(material));
            PathMaterials::bind_private_character(&mut entity, &made);
            materials.push(made);
        }
    }
    commands.entity(pair.copy).remove::<crate::ui::portrait::ClonedFrom>();
    materials
}
