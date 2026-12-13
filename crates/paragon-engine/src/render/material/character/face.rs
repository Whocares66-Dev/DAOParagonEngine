//! Face textures and the head and expression inputs read by the face shader.

use super::{CharacterLights, DaoCharacter};
use crate::render::material::DefaultTextures;
use crate::render::render_path::{PathMaterials, Vanilla, material_handles};
use bevy::prelude::*;

/// A face's surface, with the head bone its shader shadows about (Face0.psh's v_HeadBonePositionAndIndex).
#[derive(Component, Clone)]
#[component(storage = "SparseSet")]
pub struct FaceHead {
    pub head: Entity,
    pub material: Handle<DaoCharacter>,
}

/// Gives each visible face material's storage slot its head bone position and expression weights without mutating
/// `Assets<DaoCharacter>` or triggering bind-group rebuilds.
pub(in crate::render::material) fn face_heads(
    faces: Query<(
        Entity,
        &FaceHead,
        Option<&ViewVisibility>,
        Option<&PathMaterials>,
        Option<&MeshMaterial3d<DaoCharacter>>,
    )>,
    places: Query<&GlobalTransform>,
    parents: Query<&ChildOf>,
    players: Query<&crate::creature::face::FaceRig>,
    mut lights: ResMut<CharacterLights>,
) {
    let lights = lights.bypass_change_detection();
    for (entity, face, visibility, path, bound) in &faces {
        if visibility.is_some_and(|v| !v.get()) {
            continue;
        }
        // The weights the face player of the figure this face belongs to last gave its material (`ApplyPose`
        // 0x0084F550).
        let weights = std::iter::successors(Some(entity), |e| parents.get(*e).ok().map(ChildOf::parent))
            .find_map(|e| players.get(e).ok())
            .map_or([0.0; 8], crate::creature::face::FaceRig::emotions);
        let emotions = [
            Vec4::new(weights[0], weights[1], weights[2], weights[3]),
            Vec4::new(weights[4], weights[5], weights[6], weights[7]),
        ];
        let head = places.get(face.head).ok().map(|place| place.translation().extend(1.0));
        // Keep the original ready for the end of a transient glow/fade, including the
        // frame when the bound material still differs from the path's new handle.
        let vanilla = match path.map(|path| &path.vanilla) {
            Some(Vanilla::Character(handle)) => handle,
            _ => &face.material,
        };
        lights.update_face(face.material.id(), head, emotions);
        for handle in material_handles(vanilla, bound).filter(|h| **h != face.material) {
            lights.update_face(handle.id(), head, emotions);
        }
    }
}

/// A face's own maps, as [`DaoCharacter`] binds them: the emotions' two masks and normal map, the age's normal map,
/// the brows' and stubble's cover and normal map.
pub struct FaceMaps {
    pub mask0: Handle<Image>,
    pub mask1: Handle<Image>,
    pub normal: Handle<Image>,
    pub age_normal: Handle<Image>,
    pub brow_stubble: Handle<Image>,
    pub brow_stubble_normal: Handle<Image>,
}

impl FaceMaps {
    /// Face.mat's defaults, for a surface with none of its own: no region, no crease, no age, no facial hair.
    pub fn none(defaults: &DefaultTextures) -> Self {
        Self {
            mask0: defaults.black.clone(),
            mask1: defaults.black.clone(),
            normal: defaults.flat_normal.clone(),
            age_normal: defaults.flat_normal.clone(),
            brow_stubble: defaults.black.clone(),
            brow_stubble_normal: defaults.flat_normal.clone(),
        }
    }
}
