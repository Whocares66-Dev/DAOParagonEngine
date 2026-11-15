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
use crate::creature::body_shapes::{BODY_MASK, BodyShapes, body_shapes};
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

/// `Physics::PhysicsScene::OverlapSphere` (0x0082E980): the shapes the sphere meets, as `hits`, and whether there was
/// any. The list is emptied first (0x0082EA49); then every shape whose groups have a bit of `mask` (the filter pushed
/// at 0x0082EA4E-0x0082EA64: both constants the mask, the three ops AND) and whose solid the sphere meets, tested on
/// the shape itself (0x0082EA8C-0x0082EAA9), gives one hit carrying its actor's object (the hit's +0x28, 0x0081C970),
/// so an object is named once for each of its shapes met (the loop at 0x0082EAE0).
///
/// Left: the exe's scene holds the level's and the placeables' shapes too, and a body's convex or mesh shape; here
/// only the posed bodies given are asked (`shapes`: each with its object and its pose), for those others live behind
/// the native collision scene, which has no sphere overlap that names what it met. A hit's mask, owner, room id and
/// sound material (+0x20, +0x24, +0x34, +0x38) are read by no caller (0x006C4130 reads the +0x28 alone) and are not
/// kept.
pub fn overlap_sphere<'a, O>(
    hits: &mut Vec<O>,
    shapes: impl IntoIterator<Item = (O, &'a daolib_sys::PhysicsShape, Affine3A)>,
    centre: Vec3,
    radius: f32,
    mask: u32,
) -> bool {
    hits.clear();
    for (object, shape, at) in shapes {
        if shape.mask & mask != 0 && within(shape, at, centre, radius) {
            hits.push(object);
        }
    }
    !hits.is_empty()
}

/// 0x006C4130: the creatures within 0.25 m of the camera faded to 0.05, the rest back to 1, at 5 a second.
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
        let mut bodies = Vec::new();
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
            for (node, local, shape) in &shapes.0 {
                if let Ok(g) = globals.get(*node) {
                    bodies.push((entity, shape, to_level * g.affine() * *local));
                }
            }
        }
        let mut hits = Vec::new();
        overlap_sphere(&mut hits, bodies, eye, NEAR_RADIUS, BODY_MASK);
        for entity in hits {
            near.set_near_fade_target(NEAR_ALPHA, Some(entity));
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

    /// A body shape of the kind given under the groups given: radius 0.4, a capsule's cylinder 2 long, a box's
    /// half-extents (1, 0.5, 0.25).
    fn body(kind: daolib_sys::ShapeKind, mask: u32) -> daolib_sys::PhysicsShape {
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
            mask,
        }
    }

    /// The exe's query is exact on the shape (its last argument 1 at 0x0082EA8C), not on its bounds: a capsule turned
    /// an eighth about z is met beside its spine and not in the empty corner of its bounding box.
    #[test]
    fn a_shape_is_hit_where_the_sphere_meets_its_posed_solid_and_not_within_its_bounds_alone() {
        let capsule = body(daolib_sys::ShapeKind::Capsule, 2);
        let at = Affine3A::from_rotation_z(std::f32::consts::FRAC_PI_4);
        let mut hits = Vec::new();
        // The spine runs from (0.707, -0.707, 0) to (-0.707, 0.707, 0); the bounds reach 1.107 on x and y.
        assert!(overlap_sphere(
            &mut hits,
            [(7, &capsule, at)],
            Vec3::new(0.4, 0.4, 0.0),
            0.25,
            2
        ));
        assert_eq!(hits, [7]);
        assert!(!overlap_sphere(
            &mut hits,
            [(7, &capsule, at)],
            Vec3::new(0.9, 0.9, 0.0),
            0.25,
            2
        ));
        // Along the spine past its end: 0.4 of the cap and 0.25 of the sphere reach 1.65 from the centre.
        let along = Vec3::new(-1.0, 1.0, 0.0).normalize();
        assert!(overlap_sphere(&mut hits, [(7, &capsule, at)], along * 1.6, 0.25, 2));
        assert!(!overlap_sphere(&mut hits, [(7, &capsule, at)], along * 1.7, 0.25, 2));
    }

    /// The filter of 0x0082EA4E-0x0082EA64: a shape is met only when its groups have a bit of the mask.
    #[test]
    fn only_a_shape_with_a_bit_of_the_mask_is_hit() {
        let at = Affine3A::IDENTITY;
        let creature = body(daolib_sys::ShapeKind::Sphere, 0x0100_0002);
        let placeable = body(daolib_sys::ShapeKind::Sphere, 0x4);
        let every = body(daolib_sys::ShapeKind::Sphere, u32::MAX);
        let mut hits = Vec::new();
        let all = [(1, &creature, at), (2, &placeable, at), (3, &every, at)];
        assert!(overlap_sphere(&mut hits, all, Vec3::ZERO, 0.25, 2));
        assert_eq!(hits, [1, 3]);
        assert!(overlap_sphere(&mut hits, all, Vec3::ZERO, 0.25, 0x4));
        assert_eq!(hits, [2, 3]);
        assert!(!overlap_sphere(&mut hits, [(2, &placeable, at)], Vec3::ZERO, 0.25, 2));
        assert!(!overlap_sphere(&mut hits, all, Vec3::ZERO, 0.25, 0));
    }

    /// Each hit carries its shape's actor's object id (+0x28, 0x0082EB77): the object touched is named, no other.
    #[test]
    fn a_hit_names_the_object_of_the_shape_met() {
        let sphere = body(daolib_sys::ShapeKind::Sphere, 2);
        let near_one = Affine3A::from_translation(Vec3::new(0.5, 0.0, 0.0));
        let far_one = Affine3A::from_translation(Vec3::new(5.0, 0.0, 0.0));
        let both = [(11, &sphere, far_one), (12, &sphere, near_one)];
        let mut hits = Vec::new();
        assert!(overlap_sphere(&mut hits, both, Vec3::ZERO, 0.25, 2));
        assert_eq!(hits, [12]);
        assert!(overlap_sphere(&mut hits, both, Vec3::new(5.5, 0.0, 0.0), 0.25, 2));
        assert_eq!(hits, [11]);
    }

    /// The loop at 0x0082EAE0 pushes a hit for every shape met: two shapes of one object give its id twice, and the
    /// caller's target for it (0x006C41F8) is the same however often it is given.
    #[test]
    fn each_shape_met_gives_a_hit_so_an_object_is_named_once_a_shape() {
        let capsule = body(daolib_sys::ShapeKind::Capsule, 2);
        let cube = body(daolib_sys::ShapeKind::Box, 2);
        let sphere = body(daolib_sys::ShapeKind::Sphere, 2);
        let at = Affine3A::IDENTITY;
        let away = Affine3A::from_translation(Vec3::new(0.0, 0.0, 9.0));
        let mut hits = Vec::new();
        let shapes = [(4, &capsule, at), (4, &cube, at), (4, &sphere, away), (5, &sphere, at)];
        assert!(overlap_sphere(&mut hits, shapes, Vec3::ZERO, 0.25, 2));
        assert_eq!(hits, [4, 4, 5]);
        let mut near = NearFade::default();
        for hit in hits {
            near.set_near_fade_target(NEAR_ALPHA, Some(object(hit)));
        }
        assert_eq!(near.alphas.len(), 2);
        assert_eq!(near.alphas[&object(4)], (1.0, NEAR_ALPHA));
        assert_eq!(near.alphas[&object(5)], (1.0, NEAR_ALPHA));
    }

    /// The list is cleared before the query (0x0082EA49) and the answer is whether it holds any hit
    /// (0x0082EBBC-0x0082EBDC).
    #[test]
    fn nothing_met_empties_the_list_and_answers_false() {
        let sphere = body(daolib_sys::ShapeKind::Sphere, 2);
        let at = Affine3A::IDENTITY;
        let mut hits = vec![99];
        assert!(!overlap_sphere(
            &mut hits,
            [(1, &sphere, at)],
            Vec3::new(0.0, 0.0, 3.0),
            0.25,
            2
        ));
        assert!(hits.is_empty());
        let mut hits = vec![99];
        assert!(overlap_sphere(&mut hits, [(1, &sphere, at)], Vec3::ZERO, 0.25, 2));
        assert_eq!(hits, [1]);
        let none: [(u32, &daolib_sys::PhysicsShape, Affine3A); 0] = [];
        assert!(!overlap_sphere(&mut hits, none, Vec3::ZERO, 0.25, 2));
        assert!(hits.is_empty());
    }

    /// `World::OverlapSphere` (0x00648C00) hands the scene's query (slot +0x30, 0x0082E980) the caller's own list,
    /// centre, radius and mask unchanged (0x00648C09-0x00648C29): from 0x006C4130's 0.25 m about the eye under mask 2,
    /// only a creature's body within reach is met, and only it is given the near target.
    #[test]
    fn the_query_takes_the_callers_list_centre_radius_and_mask_unchanged() {
        let creature = body(daolib_sys::ShapeKind::Sphere, BODY_MASK);
        let placeable = body(daolib_sys::ShapeKind::Sphere, 0x4);
        let eye = Vec3::new(10.0, 0.0, 0.0);
        // The sphere's surface 0.4 from its centre: 0.6 away is within 0.25 of it, 0.7 is not.
        let touching = Affine3A::from_translation(eye + Vec3::new(0.6, 0.0, 0.0));
        let beyond = Affine3A::from_translation(eye - Vec3::new(0.7, 0.0, 0.0));
        let mut hits = Vec::new();
        overlap_sphere(
            &mut hits,
            [
                (1, &creature, touching),
                (2, &placeable, touching),
                (3, &creature, beyond),
            ],
            eye,
            NEAR_RADIUS,
            BODY_MASK,
        );
        assert_eq!(hits, [1]);
        let mut near = NearFade::default();
        near.set_near_fade_target(1.0, None);
        for hit in hits {
            near.set_near_fade_target(NEAR_ALPHA, Some(object(hit)));
        }
        assert!(near.is_faded_object(object(1)));
        assert!(!near.is_faded_object(object(2)) && !near.is_faded_object(object(3)));
        assert_eq!(near.alphas[&object(1)], (1.0, NEAR_ALPHA));
    }

    /// With no current scene (0x00648B30 returning 0) the call returns at once (JZ 0x00648C2B): nothing is queried and
    /// the caller's list, built fresh by 0x006C4130, holds no hit, so after the reset to 1 every held object heads back
    /// to 1 and none is added.
    #[test]
    fn with_no_scene_nothing_is_met_and_every_held_object_heads_back_to_one() {
        let mut near = holding(&[(3, (0.5, NEAR_ALPHA)), (4, (NEAR_ALPHA, NEAR_ALPHA))]);
        near.set_near_fade_target(1.0, None);
        let hits: Vec<u32> = Vec::new();
        for hit in hits {
            near.set_near_fade_target(NEAR_ALPHA, Some(object(hit)));
        }
        assert_eq!(near.alphas.len(), 2);
        assert_eq!(near.alphas[&object(3)], (0.5, 1.0));
        assert_eq!(near.alphas[&object(4)], (NEAR_ALPHA, 1.0));
    }

    /// The wrapper returns nothing (RET 0x10, the query's bool dropped): the caller's targets come from the list alone,
    /// once for each hit it holds, whatever the query answered.
    #[test]
    fn the_targets_come_from_the_list_and_not_from_the_querys_answer() {
        let sphere = body(daolib_sys::ShapeKind::Sphere, BODY_MASK);
        let at = Affine3A::IDENTITY;
        let mut hits = Vec::new();
        let met = overlap_sphere(
            &mut hits,
            [(6, &sphere, at), (6, &sphere, at)],
            Vec3::ZERO,
            NEAR_RADIUS,
            BODY_MASK,
        );
        assert!(met);
        assert_eq!(hits, [6, 6]);
        let mut near = NearFade::default();
        for hit in hits.drain(..) {
            near.set_near_fade_target(NEAR_ALPHA, Some(object(hit)));
        }
        assert_eq!(near.alphas.len(), 1);
        assert_eq!(near.alphas[&object(6)], (1.0, NEAR_ALPHA));
        let away = Affine3A::from_translation(Vec3::new(0.0, 5.0, 0.0));
        let met = overlap_sphere(&mut hits, [(7, &sphere, away)], Vec3::ZERO, NEAR_RADIUS, BODY_MASK);
        assert!(!met && hits.is_empty());
        for hit in hits {
            near.set_near_fade_target(NEAR_ALPHA, Some(object(hit)));
        }
        assert!(!near.is_faded_object(object(7)));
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
