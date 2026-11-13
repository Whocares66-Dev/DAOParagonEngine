//! The camera's near fade (#151), read in the exe (GOG 1.05) for this.
//!
//! What touches the camera fades (SceneCameraManager's 0x006C4130, each update after the camera is placed): every
//! object it has faded is first given a target of 1 (0x006C3C80(1, -1)); then, unless the game mode is a
//! conversation, a cutscene or the fly camera (4, 5, 6), the scene's OverlapSphere (0x00648C00 over PhysicsScene slot
//! 12, 0x0082E980) is asked for the shapes within 0.25 m of the camera's place (+0x70) under mask 2, the .phy's
//! Creatures flag a creature's body capsules carry (DAOLib dev/COLLISION.md section 1, dev/COMBAT.md), and each
//! shape's object is given a target of 0.05 (0x00C038E8). Each object's alpha (its +0x194, the last given its model)
//! then moves toward its target at 5 a second (0x00C038EC) and is written to the object (+0x190, 0x00695060), whose
//! model takes it as its opacity (0x00695080 -> the model's slot 8); an object back at 1 leaves the list. The step is
//! the rig's: `CameraRig::Update` 0x006C4C60 passes `FadeNearbyObjects` its dt capped at the manager's step (0.15 s),
//! the game-mode controller's, which a pause does not stop (the frame's clock, as the explore camera's), so the fade goes
//! on in a pause. Inferred: only creatures are met (a placeable's .phy shapes carry the Placeables flag, not Creatures). Drawn as the corpse's fade is (scripting/death.rs's `fade_part`):
//! mml_fOpacityMultiplier on the character materials, blended.

use super::Scene;
use crate::creature::body_shapes::{BodyShapes, body_shapes};
use crate::render::material_fade::{CameraFaded, FadeAssets, FadeMode};
use crate::render::render_path::PathMaterials;
use bevy::math::Affine3A;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::camera::MANAGER_STEP;
use std::sync::Arc;

/// The near fade's sphere about the camera, its alpha and its speed a second (its mask is the bodies', body_shapes.rs).
const NEAR_RADIUS: f32 = 0.25;
const NEAR_ALPHA: f32 = 0.05;
const NEAR_SPEED: f32 = 5.0;

/// The objects the near fade holds: each creature's alpha and target, by its entity.
#[derive(Resource, Default)]
pub struct NearFade {
    alphas: HashMap<Entity, (f32, f32)>,
}

impl NearFade {
    /// `CameraRig::IsFadedObject` (0x006C37A0): whether the rig holds the object in its fade list (`this + 0xA8`, a map from
    /// object id; an entry leaves it when its alpha is back at 1, as `fade_near` removes it). The cursor's pick passes over
    /// such an object (`GameModeExplore::PickUnderCursor` 0x0070EAA0, the call at 0x0070EBF4).
    pub fn is_faded_object(&self, entity: Entity) -> bool {
        self.alphas.contains_key(&entity)
    }

    /// `CameraRig::SetNearFadeTarget` (0x006C3C80): the target the object's alpha moves toward, written in the rig's fade
    /// list (`this + 0xA8`, by 0x005007F0, which adds the object when the list has not got it). With no object (the exe's
    /// id of -1) every object the list holds is given the target, and none is added. An object added starts from the
    /// alpha it has, 1 (the exe keeps the alpha on the object, +0x194; here it is beside the target).
    pub fn set_near_fade_target(&mut self, target: f32, object: Option<Entity>) {
        match object {
            Some(entity) => self.alphas.entry(entity).or_insert((1.0, 1.0)).1 = target,
            None => {
                for held in self.alphas.values_mut() {
                    held.1 = target;
                }
            }
        }
    }
}

/// Whether a posed body overlaps the camera sphere (0x006C4130 over 0x0082E980), through CPU PhysX (#306).
/// The body pose supplied by DAOLib uses the old SDK's local-y capsule convention.
fn within(shape: &daolib_sys::PhysicsShape, at: Affine3A, point: Vec3, reach: f32) -> bool {
    let scale = at.matrix3.y_axis.length();
    let geometry = match shape.kind {
        daolib_sys::ShapeKind::Capsule => {
            let a = at.transform_point3(Vec3::new(0.0, -shape.height * 0.5, 0.0));
            let b = at.transform_point3(Vec3::new(0.0, shape.height * 0.5, 0.0));
            daolib_sys::Geometry::Capsule {
                a: a.to_array(),
                b: b.to_array(),
                radius: shape.radius * scale,
            }
        }
        daolib_sys::ShapeKind::Sphere => daolib_sys::Geometry::Sphere {
            centre: Vec3::from(at.translation).to_array(),
            radius: shape.radius * scale,
        },
        daolib_sys::ShapeKind::Box => {
            let (scale, rotation, centre) = at.to_scale_rotation_translation();
            daolib_sys::Geometry::Box {
                centre: centre.to_array(),
                rotation: rotation.to_array(),
                half_extents: (Vec3::from_array(shape.dimensions) * scale.abs()).to_array(),
            }
        }
        daolib_sys::ShapeKind::Other => return false,
    };
    geometry.overlaps_sphere(point.to_array(), reach)
}

/// 0x006C4130: the creatures within 0.25 m of the camera faded to 0.05, the rest back to 1, at 5 a second.
#[allow(clippy::too_many_arguments)]
pub(super) fn fade_near(
    mut commands: Commands,
    time: Res<Time<Real>>,
    game: Res<crate::camera::GameCamera>,
    install: Res<crate::world::level::Install>,
    scene: Scene,
    mut near: ResMut<NearFade>,
    mut read: Local<HashMap<String, Arc<Vec<daolib_sys::PhysicsShape>>>>,
    objects: Query<&crate::scripting::ScriptObject>,
    figures: Query<(Entity, &crate::creature::figure::FigureOf, Option<&BodyShapes>)>,
    roots: Query<&GlobalTransform, With<crate::world::level::LevelRoot>>,
    globals: Query<&GlobalTransform>,
    children: Query<&Children>,
    parts: Query<&crate::creature::model_parts::PhysicsPart>,
    names: Query<&Name>,
    mut meshes: Query<(&mut PathMaterials, Option<&CameraFaded>)>,
    mut assets: FadeAssets,
) {
    near.set_near_fade_target(1.0, None);
    let eye = game.eye_and_focus().map(|(eye, _)| eye);
    if let Some(eye) = eye
        && !scene.on()
        && let Ok(root) = roots.single()
    {
        let to_level = root.affine().inverse();
        for (figure, of, shapes) in &figures {
            let entity = of.0;
            if !objects.contains(entity) {
                continue;
            }
            let Some(shapes) = shapes else {
                // A figure with no parts is given none, so it is not looked at again.
                let bound = body_shapes(&install.0, &mut read, figure, &children, &parts, &names).unwrap_or_default();
                commands.entity(figure).try_insert(BodyShapes(bound));
                continue;
            };
            let touched = shapes.0.iter().any(|(node, local, shape)| {
                globals
                    .get(*node)
                    .is_ok_and(|g| within(shape, to_level * g.affine() * *local, eye, NEAR_RADIUS))
            });
            if touched {
                near.set_near_fade_target(NEAR_ALPHA, Some(entity));
            }
        }
    }
    let step = NEAR_SPEED * time.delta_secs().min(MANAGER_STEP);
    let mut done = Vec::new();
    for (&entity, (alpha, target)) in near.alphas.iter_mut() {
        // A corpse's own fade (scripting/death.rs's `fade_corpses`) takes its materials: the camera's lets go of them.
        let decaying = objects.get(entity).ok().is_none_or(|o| {
            scene.world.0.get(o.0).is_none() || paragon_core::corpse_fade(&scene.world.0, o.0).is_some()
        });
        if decaying {
            for part in children.iter_descendants(entity) {
                if meshes.get(part).is_ok_and(|(_, f)| f.is_some()) {
                    commands.entity(part).try_remove::<CameraFaded>();
                }
            }
            done.push(entity);
            continue;
        }
        let was = *alpha;
        *alpha = if *alpha < *target {
            (*alpha + step).min(*target)
        } else {
            (*alpha - step).max(*target)
        };
        if *alpha != was || *alpha >= 1.0 {
            for part in children.iter_descendants(entity) {
                if let Ok((mut materials, faded)) = meshes.get_mut(part) {
                    assets.set(&mut commands, part, &mut materials, faded, *alpha, FadeMode::Model);
                }
            }
        }
        if *alpha >= 1.0 {
            done.push(entity);
        }
    }
    for entity in done {
        near.alphas.remove(&entity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(index: u32) -> Entity {
        Entity::from_raw_u32(index).unwrap()
    }

    /// A list holding the objects given, each with its (alpha, target).
    fn holding(held: &[(u32, (f32, f32))]) -> NearFade {
        let mut near = NearFade::default();
        for &(index, pair) in held {
            near.alphas.insert(object(index), pair);
        }
        near
    }

    #[test]
    fn a_held_object_is_given_the_target_and_keeps_its_alpha() {
        let mut near = holding(&[(3, (0.5, 1.0))]);
        near.set_near_fade_target(0.25, Some(object(3)));
        assert_eq!(near.alphas[&object(3)], (0.5, 0.25));
        assert_eq!(near.alphas.len(), 1);
    }

    #[test]
    fn an_object_not_held_is_added_with_the_target_at_alpha_one() {
        let mut near = NearFade::default();
        assert!(!near.is_faded_object(object(3)));
        near.set_near_fade_target(0.25, Some(object(3)));
        assert!(near.is_faded_object(object(3)));
        assert_eq!(near.alphas[&object(3)], (1.0, 0.25));
    }

    #[test]
    fn a_target_for_one_object_leaves_the_others() {
        let mut near = holding(&[(3, (0.5, 1.0)), (4, (0.75, 0.5))]);
        near.set_near_fade_target(0.25, Some(object(3)));
        assert_eq!(near.alphas[&object(4)], (0.75, 0.5));
        near.set_near_fade_target(0.125, Some(object(9)));
        assert_eq!(near.alphas[&object(3)], (0.5, 0.25));
        assert_eq!(near.alphas[&object(4)], (0.75, 0.5));
    }

    #[test]
    fn with_no_object_every_held_object_is_given_the_target() {
        let mut near = holding(&[(3, (0.5, 0.25)), (4, (0.75, 0.5)), (5, (1.0, 1.0))]);
        near.set_near_fade_target(0.125, None);
        assert_eq!(near.alphas[&object(3)], (0.5, 0.125));
        assert_eq!(near.alphas[&object(4)], (0.75, 0.125));
        assert_eq!(near.alphas[&object(5)], (1.0, 0.125));
    }

    #[test]
    fn with_no_object_none_is_added() {
        let mut near = NearFade::default();
        near.set_near_fade_target(0.125, None);
        assert!(near.alphas.is_empty());
        let mut near = holding(&[(3, (0.5, 0.25)), (4, (0.75, 0.5))]);
        near.set_near_fade_target(0.125, None);
        assert_eq!(near.alphas.len(), 2);
        assert!(near.is_faded_object(object(3)) && near.is_faded_object(object(4)));
    }

    /// `CameraRig::FadeNearbyObjects` (0x006C4130): all back to 1 (0x006C416A), then what touches the camera to 0.05
    /// (0x006C41F8), so only an object no longer touching is left heading back to 1.
    #[test]
    fn the_reset_then_the_near_target_leaves_only_the_touching_object_fading() {
        let mut near = holding(&[(3, (0.5, NEAR_ALPHA)), (4, (0.75, NEAR_ALPHA))]);
        near.set_near_fade_target(1.0, None);
        near.set_near_fade_target(NEAR_ALPHA, Some(object(4)));
        near.set_near_fade_target(NEAR_ALPHA, Some(object(5)));
        assert_eq!(near.alphas[&object(3)], (0.5, 1.0));
        assert_eq!(near.alphas[&object(4)], (0.75, NEAR_ALPHA));
        assert_eq!(near.alphas[&object(5)], (1.0, NEAR_ALPHA));
    }
}

#[cfg(test)]
mod geometry_tests {
    use super::*;

    /// Fixture: a creature's entity index.
    const CREATURE: u32 = 7;

    #[test]
    fn an_object_is_faded_while_the_rig_holds_it() {
        let mut near = NearFade::default();
        let creature = Entity::from_raw_u32(CREATURE).unwrap();
        assert!(!near.is_faded_object(creature));
        near.alphas.insert(creature, (1.0, NEAR_ALPHA));
        assert!(near.is_faded_object(creature));
        near.alphas.remove(&creature);
        assert!(!near.is_faded_object(creature));
    }
    use crate::creature::body_shapes::BODY_MASK;

    fn shape(kind: daolib_sys::ShapeKind) -> daolib_sys::PhysicsShape {
        daolib_sys::PhysicsShape {
            node: "Chest".into(),
            kind,
            position: [0.0; 3],
            rotation: Quat::IDENTITY.to_array(),
            dimensions: [1.0, 0.5, 0.25],
            radius: 0.4,
            height: 2.0,
            allow_emitter_spawn: false,
            volume: 0.0,
            mask: BODY_MASK,
        }
    }

    #[test]
    fn camera_overlap_follows_a_scaled_and_turned_body_capsule() {
        let capsule = shape(daolib_sys::ShapeKind::Capsule);
        let at = Affine3A::from_scale_rotation_translation(
            Vec3::splat(2.0),
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
            Vec3::new(3.0, 2.0, 1.0),
        );
        assert!(within(&capsule, at, Vec3::new(5.0, 3.0, 1.0), NEAR_RADIUS));
        assert!(!within(&capsule, at, Vec3::new(5.0, 3.1, 1.0), NEAR_RADIUS));
        assert!(within(&capsule, at, Vec3::new(6.0, 2.0, 1.0), NEAR_RADIUS));
        assert!(!within(&capsule, at, Vec3::new(6.1, 2.0, 1.0), NEAR_RADIUS));
    }

    #[test]
    fn camera_overlap_uses_scaled_box_and_sphere_solids() {
        let at = Affine3A::from_scale_rotation_translation(
            Vec3::new(2.0, 1.0, 0.5),
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
            Vec3::new(3.0, 2.0, 1.0),
        );
        let box_shape = shape(daolib_sys::ShapeKind::Box);
        assert!(within(&box_shape, at, Vec3::new(3.7, 2.0, 1.0), NEAR_RADIUS));
        assert!(!within(&box_shape, at, Vec3::new(3.8, 2.0, 1.0), NEAR_RADIUS));
        assert!(within(&box_shape, at, Vec3::new(3.0, 2.0, 1.0), NEAR_RADIUS));
        let sphere = shape(daolib_sys::ShapeKind::Sphere);
        assert!(within(&sphere, at, Vec3::new(3.6, 2.0, 1.0), NEAR_RADIUS));
        assert!(!within(&sphere, at, Vec3::new(3.7, 2.0, 1.0), NEAR_RADIUS));
        assert!(!within(
            &shape(daolib_sys::ShapeKind::Other),
            at,
            Vec3::new(3.0, 2.0, 1.0),
            NEAR_RADIUS
        ));
    }
}
