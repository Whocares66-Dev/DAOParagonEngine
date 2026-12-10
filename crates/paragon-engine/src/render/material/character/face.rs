//! Face textures and the head and expression inputs read by the face shader.

use super::DaoCharacter;
use crate::render::material::DefaultTextures;
use bevy::prelude::*;

/// A face's surface, with the head bone its shader shadows about (Face0.psh's v_HeadBonePositionAndIndex).
#[derive(Component)]
#[component(storage = "SparseSet")]
pub struct FaceHead {
    pub head: Entity,
    pub material: Handle<DaoCharacter>,
}

/// Gives each face material its head bone's place, in Bevy's space, as the frame draws it.
pub(in crate::render::material) fn face_heads(
    faces: Query<(Entity, &FaceHead)>,
    places: Query<&GlobalTransform>,
    parents: Query<&ChildOf>,
    players: Query<&crate::creature::face::FaceRig>,
    mut materials: ResMut<Assets<DaoCharacter>>,
) {
    let mut changed = false;
    for (entity, face) in &faces {
        let Some(mut material) = materials.bypass_change_detection().get_mut(&face.material) else {
            continue;
        };
        // The weights the face player of the figure this face belongs to last gave its material (`ApplyPose`
        // 0x0084F550).
        let weights = std::iter::successors(Some(entity), |e| parents.get(*e).ok().map(ChildOf::parent))
            .find_map(|e| players.get(e).ok())
            .map_or([0.0; 8], crate::creature::face::FaceRig::emotions);
        let emotions = [
            Vec4::new(weights[0], weights[1], weights[2], weights[3]),
            Vec4::new(weights[4], weights[5], weights[6], weights[7]),
        ];
        if material.params.emotions != emotions {
            material.params.emotions = emotions;
            changed = true;
        }
        let Ok(place) = places.get(face.head) else { continue };
        let head = place.translation().extend(1.0);
        if material.params.head != head {
            material.params.head = head;
            changed = true;
        }
    }
    if changed {
        materials.set_changed();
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
