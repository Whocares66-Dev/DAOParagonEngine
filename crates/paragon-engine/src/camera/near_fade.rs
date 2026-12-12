//! The camera's near fade (#151), read in the exe (GOG 1.05) for this.
//!
//! What touches the camera fades (SceneCameraManager's 0x006C4130, each update after the camera is placed): every
//! object it has faded is first given a target of 1 (0x006C3C80(1, -1)); then, unless the game mode is a conversation,
//! a cutscene or the fly camera (4, 5, 6), the scene's OverlapSphere (0x00648C00 over PhysicsScene slot 12, 0x0082E980)
//! is asked for the shapes within 0.25 m of the camera's place (+0x70) under mask 2, the .phy's Creatures flag a
//! creature's body capsules carry (DAOLib dev/COLLISION.md section 1, dev/COMBAT.md), and each shape's object is given
//! a target of 0.05 (0x00C038E8). Each object's alpha (its +0x194, the last given its model) then moves toward its
//! target at 5 a second (0x00C038EC) and is written to the object (+0x190, 0x00695060), whose model takes it as its
//! opacity (0x00695080 -> the model's slot 8); an object back at 1 leaves the list. That alpha is the script world's
//! object's own fade, the one a hide's and a show's fade move (core's `camera::near_fade::get_object_fade` and
//! `set_object_fade`), so nothing is drawn here. The step is the rig's: `CameraRig::Update` 0x006C4C60 passes
//! `FadeNearbyObjects` its dt capped at the manager's step (0.15 s), the game-mode controller's, which a pause does not
//! stop (the frame's clock, as the explore camera's), so the fade goes on in a pause. Inferred: only creatures are met
//! (a placeable's .phy shapes carry the Placeables flag, not Creatures). Drawn with the object's fade
//! (scripting/scene_model.rs: mml_fOpacityMultiplier on the character materials, blended), in the next frame's update,
//! as the exe's object applies its stored fade in its own update after the camera's (`CCObject::ApplyFade` 0x00695080).

use crate::creature::body_shapes::{BodyShapes, body_shapes, point_segment_dist_sq};
use crate::scripting::Draws;
use bevy::ecs::system::SystemParam;
use bevy::math::Affine3A;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::camera::MANAGER_STEP;
use paragon_core::camera::near_fade::{NEAR_FADE_ALPHA, NEAR_FADE_MASK, NEAR_FADE_RADIUS, NEAR_FADE_RATE};
use paragon_core::world::resources::VisibleOrder;
use paragon_core::world::state::object::{Object, model_state::ModelState};
use paragon_core::world::state::object_table::Objects;
use std::sync::Arc;

/// The rig's fade list (`paragon_core::camera::near_fade::NearFade`, where its rules are: `CameraRig::IsFadedObject`
/// 0x006C37A0, `SetNearFadeTarget` 0x006C3C80, `FadeNearbyObjects` 0x006C4130), with each creature's entity as its key.
#[derive(Resource, Default, Deref, DerefMut)]
pub struct NearFade {
    #[deref]
    list: paragon_core::camera::near_fade::NearFade<Entity>,
    hits: Vec<Entity>,
}

/// Conservative bounding radius (m) around a figure's root before testing individual bone shapes against the camera
/// sphere. Covers large bosses/creatures while culling distant figures in O(1).
const FIGURE_NEAR_BOUND: f32 = 6.0;

/// Analytic overlap test of a posed body shape against the camera sphere `(point, reach)` (0x006C4130 over 0x0082E980).
/// The body pose supplied by DAOLib uses the old SDK's local-y capsule convention.
fn within(shape: &paragon_assets::PhysicsShape, at: Affine3A, point: Vec3, reach: f32) -> bool {
    if !point.is_finite() || !reach.is_finite() || reach < 0.0 {
        return false;
    }
    let scale = at.matrix3.y_axis.length();
    match shape.kind {
        paragon_assets::ShapeKind::Capsule => {
            let radius = shape.radius * scale;
            if !radius.is_finite() || radius <= 0.0 {
                return false;
            }
            let a = at.transform_point3(Vec3::new(0.0, -shape.height * 0.5, 0.0));
            let b = at.transform_point3(Vec3::new(0.0, shape.height * 0.5, 0.0));
            let sum = radius + reach;
            point_segment_dist_sq(point, a, b) <= sum * sum
        }
        paragon_assets::ShapeKind::Sphere => {
            let radius = shape.radius * scale;
            if !radius.is_finite() || radius <= 0.0 {
                return false;
            }
            let centre = Vec3::from(at.translation);
            let sum = radius + reach;
            centre.distance_squared(point) <= sum * sum
        }
        paragon_assets::ShapeKind::Box => {
            let (scale, rotation, centre) = at.to_scale_rotation_translation();
            let half = Vec3::from_array(shape.dimensions) * scale.abs();
            if !half.is_finite() || half.min_element() <= 0.0 || !rotation.is_finite() || !centre.is_finite() {
                return false;
            }
            let local = rotation.inverse() * (point - centre);
            let clamped = local.clamp(-half, half);
            (local - clamped).length_squared() <= reach * reach
        }
        paragon_assets::ShapeKind::Other => false,
    }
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
    shapes: impl IntoIterator<Item = (O, &'a paragon_assets::PhysicsShape, Affine3A)>,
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

/// `CameraRig::FadeNearbyObjects` (0x006C4130), the rule core's (`NearFade::fade_nearby_objects`): the creatures within
/// 0.25 m of the camera faded to 0.05, the rest back to 1, at 5 a second. Here: the game mode, the rig's step (the
/// frame's, capped at the manager's, as `CameraRig::Update` 0x006C4C60 passes it), the sphere's query over the posed
/// bodies about the camera's eye (none while the camera is off or no level stands, as `World::OverlapSphere`
/// 0x00648C00 meets nothing with no scene), and each alpha read off and written to the creature's object in the script
/// world (`CameraRig::GetObjectFade` 0x006C2550, `SetObjectFade` 0x006C2520; an entity with no object reads 1 and is
/// written nowhere, as an id with no object).
///
/// Left: a corpse's fade is still its own alpha (core's `CorpseDecay::fade`, drawn by scripting/death.rs's
/// `fade_corpses`, which takes the materials): while it runs the object's fade written here is not drawn.
///
/// New body parts are deferred until the end of the pass, so they are read on the next frame. Fade writes use
/// the core scene API so its fade and visibility order are updated together.
pub(super) fn fade_near(
    mut shapes: NearShapes,
    pass: NearPass,
    object_table: Option<Res<Objects>>,
    mode: Res<State<paragon_core::gui::GameMode>>,
    near: Option<ResMut<NearFade>>,
    mut object_fades: Query<(&Object, &mut ModelState)>,
    visible: Option<ResMut<VisibleOrder>>,
    mut read: Local<HashMap<String, Arc<Vec<paragon_assets::PhysicsShape>>>>,
    mut fades: Local<Vec<(Entity, Option<u32>, f32)>>,
) {
    let (Some(table), Some(install), Some(mut state), Some(mut visible)) =
        (object_table, &shapes.install, near, visible)
    else {
        return;
    };
    // A figure with no parts is given none, so it is not looked at again.
    for figure in &shapes.unbound {
        let bound = body_shapes(
            &install.0,
            &mut read,
            figure,
            &shapes.children,
            &shapes.parts,
            &shapes.names,
        )
        .unwrap_or_default();
        shapes.commands.entity(figure).try_insert(BodyShapes(bound));
    }
    let (Some(time), Some(game)) = (&pass.time, &pass.game) else {
        return;
    };
    let mode = *mode.get();
    state.hits.clear();
    if !matches!(
        mode,
        paragon_core::gui::GameMode::FlyCam
            | paragon_core::gui::GameMode::Dialog
            | paragon_core::gui::GameMode::Cutscene
    ) && let (Some((eye, _)), Ok(root)) = (game.eye_and_focus(), pass.roots.single())
    {
        let to_level = root.affine().inverse();
        let globals = &pass.globals;
        let max_root_dist_sq = (FIGURE_NEAR_BOUND + NEAR_FADE_RADIUS) * (FIGURE_NEAR_BOUND + NEAR_FADE_RADIUS);
        let bodies = pass
            .figures
            .iter()
            .filter(move |(figure, _, shapes)| {
                !shapes.0.is_empty()
                    && globals.get(*figure).ok().is_none_or(|g| {
                        to_level.transform_point3(g.translation()).distance_squared(eye) <= max_root_dist_sq
                    })
            })
            .flat_map(move |(_, of, shapes)| {
                shapes.0.iter().filter_map(move |(node, local, shape)| {
                    if shape.mask & NEAR_FADE_MASK == 0 {
                        return None;
                    }
                    let global = globals.get(*node).ok()?;
                    Some((of.0, shape, to_level * global.affine() * *local))
                })
            });
        overlap_sphere(&mut state.hits, bodies, eye, NEAR_FADE_RADIUS, NEAR_FADE_MASK);
    }
    if state.targets.is_empty() && state.hits.is_empty() {
        return;
    }
    let NearFade { list, hits } = &mut *state;
    list.set_near_fade_target(1.0, None);
    for &entity in hits.iter() {
        list.set_near_fade_target(NEAR_FADE_ALPHA, Some(entity));
    }

    let step = time.delta_secs().min(MANAGER_STEP) * NEAR_FADE_RATE;
    // Read all starting alphas before writing, since multiple figures can draw the same object.
    fades.extend(state.targets.iter().map(|(&entity, &target)| {
        let id = pass.drawings.get(entity).ok().and_then(|draws| draws.id_in(&pass.ids));
        let was = id
            .and_then(|id| table.entity(id))
            .and_then(|e| object_fades.get(e).ok())
            .filter(|(object, _)| object.kind.is_object())
            .map_or(1.0, |(_, model)| model.scene.alpha());
        let alpha = if was > target {
            let down = was - step;
            if down > target { down } else { target }
        } else {
            let up = was + step;
            if up < target { up } else { target }
        };
        (entity, id, alpha)
    }));
    for (entity, id, alpha) in fades.drain(..) {
        if alpha == 1.0 {
            state.targets.remove(&entity);
        }
        if let Some(id) = id
            && let Some(entity) = table.entity(id)
            && let Ok((object, mut model)) = object_fades.get_mut(entity)
            && object.kind.is_object()
            && model.scene.in_scene()
            && model.scene.alpha() != alpha
            && let Some(listed) = model.scene.set_alpha(alpha)
        {
            visible.set_listed(id, listed);
        }
    }
}

/// What the near fade gives the figures that have no parts yet: the install's physics shapes, found under each figure.
#[derive(SystemParam)]
pub(super) struct NearShapes<'w, 's> {
    commands: Commands<'w, 's>,
    install: Option<Res<'w, crate::world::level::Install>>,
    unbound: Query<'w, 's, Entity, (With<crate::creature::figure::FigureOf>, Without<BodyShapes>)>,
    children: Query<'w, 's, &'static Children>,
    parts: Query<'w, 's, &'static crate::creature::model_parts::PhysicsPart>,
    names: Query<'w, 's, &'static Name>,
}

/// What the near fade's pass reads: the clock, the camera, the figures' parts posed, the level's root, the objects.
#[derive(SystemParam)]
pub(super) struct NearPass<'w, 's> {
    drawings: Query<'w, 's, &'static Draws>,
    ids: Query<'w, 's, &'static paragon_core::world::state::object_table::ObjectId>,
    time: Option<Res<'w, Time<Real>>>,
    game: Option<Res<'w, crate::camera::GameCamera>>,
    figures: Query<'w, 's, (Entity, &'static crate::creature::figure::FigureOf, &'static BodyShapes)>,
    roots: Query<'w, 's, &'static GlobalTransform, With<crate::world::level::LevelRoot>>,
    globals: Query<'w, 's, &'static GlobalTransform>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creature::body_shapes::BODY_MASK;
    use paragon_core::camera::near_fade::{NEAR_FADE_ALPHA as NEAR_ALPHA, NEAR_FADE_RADIUS as NEAR_RADIUS};

    fn object(index: u32) -> Entity {
        Entity::from_raw_u32(index).unwrap()
    }

    /// A list holding the objects given, each with its target.
    fn holding(held: &[(u32, f32)]) -> NearFade {
        let mut near = NearFade::default();
        for &(index, target) in held {
            near.targets.insert(object(index), target);
        }
        near
    }

    #[test]
    fn a_held_object_is_given_the_target() {
        let mut near = holding(&[(3, 1.0)]);
        near.set_near_fade_target(0.25, Some(object(3)));
        assert_eq!(near.targets[&object(3)], 0.25);
        assert_eq!(near.targets.len(), 1);
    }

    #[test]
    fn an_object_not_held_is_added_with_the_target() {
        let mut near = NearFade::default();
        assert!(!near.is_faded_object(object(3)));
        near.set_near_fade_target(0.25, Some(object(3)));
        assert!(near.is_faded_object(object(3)));
        assert_eq!(near.targets[&object(3)], 0.25);
    }

    #[test]
    fn a_target_for_one_object_leaves_the_others() {
        let mut near = holding(&[(3, 1.0), (4, 0.5)]);
        near.set_near_fade_target(0.25, Some(object(3)));
        assert_eq!(near.targets[&object(4)], 0.5);
        near.set_near_fade_target(0.125, Some(object(9)));
        assert_eq!(near.targets[&object(3)], 0.25);
        assert_eq!(near.targets[&object(4)], 0.5);
    }

    #[test]
    fn with_no_object_every_held_object_is_given_the_target() {
        let mut near = holding(&[(3, 0.25), (4, 0.5), (5, 1.0)]);
        near.set_near_fade_target(0.125, None);
        assert_eq!(near.targets[&object(3)], 0.125);
        assert_eq!(near.targets[&object(4)], 0.125);
        assert_eq!(near.targets[&object(5)], 0.125);
    }

    #[test]
    fn with_no_object_none_is_added() {
        let mut near = NearFade::default();
        near.set_near_fade_target(0.125, None);
        assert!(near.targets.is_empty());
        let mut near = holding(&[(3, 0.25), (4, 0.5)]);
        near.set_near_fade_target(0.125, None);
        assert_eq!(near.targets.len(), 2);
        assert!(near.is_faded_object(object(3)) && near.is_faded_object(object(4)));
    }

    /// `CameraRig::FadeNearbyObjects` (0x006C4130): all back to 1 (0x006C416A), then what touches the camera to 0.05
    /// (0x006C41F8), so only an object no longer touching is left heading back to 1.
    #[test]
    fn the_reset_then_the_near_target_leaves_only_the_touching_object_fading() {
        let mut near = holding(&[(3, NEAR_ALPHA), (4, NEAR_ALPHA)]);
        near.set_near_fade_target(1.0, None);
        near.set_near_fade_target(NEAR_ALPHA, Some(object(4)));
        near.set_near_fade_target(NEAR_ALPHA, Some(object(5)));
        assert_eq!(near.targets[&object(3)], 1.0);
        assert_eq!(near.targets[&object(4)], NEAR_ALPHA);
        assert_eq!(near.targets[&object(5)], NEAR_ALPHA);
    }

    /// A body shape of the kind given under the groups given: radius 0.4, a capsule's cylinder 2 long, a box's
    /// half-extents (1, 0.5, 0.25).
    fn body(kind: paragon_assets::ShapeKind, mask: u32) -> paragon_assets::PhysicsShape {
        paragon_assets::PhysicsShape {
            name: String::new(),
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
        let capsule = body(paragon_assets::ShapeKind::Capsule, 2);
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
        let creature = body(paragon_assets::ShapeKind::Sphere, 0x0100_0002);
        let placeable = body(paragon_assets::ShapeKind::Sphere, 0x4);
        let every = body(paragon_assets::ShapeKind::Sphere, u32::MAX);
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
        let sphere = body(paragon_assets::ShapeKind::Sphere, 2);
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
        let capsule = body(paragon_assets::ShapeKind::Capsule, 2);
        let cube = body(paragon_assets::ShapeKind::Box, 2);
        let sphere = body(paragon_assets::ShapeKind::Sphere, 2);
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
        assert_eq!(near.targets.len(), 2);
        assert_eq!(near.targets[&object(4)], NEAR_ALPHA);
        assert_eq!(near.targets[&object(5)], NEAR_ALPHA);
    }

    /// The list is cleared before the query (0x0082EA49) and the answer is whether it holds any hit
    /// (0x0082EBBC-0x0082EBDC).
    #[test]
    fn nothing_met_empties_the_list_and_answers_false() {
        let sphere = body(paragon_assets::ShapeKind::Sphere, 2);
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
        let none: [(u32, &paragon_assets::PhysicsShape, Affine3A); 0] = [];
        assert!(!overlap_sphere(&mut hits, none, Vec3::ZERO, 0.25, 2));
        assert!(hits.is_empty());
    }

    /// `World::OverlapSphere` (0x00648C00) hands the scene's query (slot +0x30, 0x0082E980) the caller's own list,
    /// centre, radius and mask unchanged (0x00648C09-0x00648C29): from 0x006C4130's 0.25 m about the eye under mask 2,
    /// only a creature's body within reach is met, and only it is given the near target.
    #[test]
    fn the_query_takes_the_callers_list_centre_radius_and_mask_unchanged() {
        let creature = body(paragon_assets::ShapeKind::Sphere, BODY_MASK);
        let placeable = body(paragon_assets::ShapeKind::Sphere, 0x4);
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
        assert_eq!(near.targets[&object(1)], NEAR_ALPHA);
    }

    /// With no current scene (0x00648B30 returning 0) the call returns at once (JZ 0x00648C2B): nothing is queried and
    /// the caller's list, built fresh by 0x006C4130, holds no hit, so after the reset to 1 every held object heads back
    /// to 1 and none is added.
    #[test]
    fn with_no_scene_nothing_is_met_and_every_held_object_heads_back_to_one() {
        let mut near = holding(&[(3, NEAR_ALPHA), (4, NEAR_ALPHA)]);
        near.set_near_fade_target(1.0, None);
        let hits: Vec<u32> = Vec::new();
        for hit in hits {
            near.set_near_fade_target(NEAR_ALPHA, Some(object(hit)));
        }
        assert_eq!(near.targets.len(), 2);
        assert_eq!(near.targets[&object(3)], 1.0);
        assert_eq!(near.targets[&object(4)], 1.0);
    }

    /// The wrapper returns nothing (RET 0x10, the query's bool dropped): the caller's targets come from the list alone,
    /// once for each hit it holds, whatever the query answered.
    #[test]
    fn the_targets_come_from_the_list_and_not_from_the_querys_answer() {
        let sphere = body(paragon_assets::ShapeKind::Sphere, BODY_MASK);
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
        assert_eq!(near.targets.len(), 1);
        assert_eq!(near.targets[&object(6)], NEAR_ALPHA);
        let away = Affine3A::from_translation(Vec3::new(0.0, 5.0, 0.0));
        let met = overlap_sphere(&mut hits, [(7, &sphere, away)], Vec3::ZERO, NEAR_RADIUS, BODY_MASK);
        assert!(!met && hits.is_empty());
        for hit in hits {
            near.set_near_fade_target(NEAR_ALPHA, Some(object(hit)));
        }
        assert!(!near.is_faded_object(object(7)));
    }

    #[test]
    fn an_object_is_faded_while_the_rig_holds_it() {
        let mut near = NearFade::default();
        let creature = object(7);
        assert!(!near.is_faded_object(creature));
        near.targets.insert(creature, NEAR_ALPHA);
        assert!(near.is_faded_object(creature));
        near.targets.remove(&creature);
        assert!(!near.is_faded_object(creature));
    }

    #[test]
    fn camera_overlap_follows_a_scaled_and_turned_body_capsule() {
        let capsule = body(paragon_assets::ShapeKind::Capsule, BODY_MASK);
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
        let box_shape = body(paragon_assets::ShapeKind::Box, BODY_MASK);
        assert!(within(&box_shape, at, Vec3::new(3.7, 2.0, 1.0), NEAR_RADIUS));
        assert!(!within(&box_shape, at, Vec3::new(3.8, 2.0, 1.0), NEAR_RADIUS));
        assert!(within(&box_shape, at, Vec3::new(3.0, 2.0, 1.0), NEAR_RADIUS));
        let sphere = body(paragon_assets::ShapeKind::Sphere, BODY_MASK);
        assert!(within(&sphere, at, Vec3::new(3.6, 2.0, 1.0), NEAR_RADIUS));
        assert!(!within(&sphere, at, Vec3::new(3.7, 2.0, 1.0), NEAR_RADIUS));
        assert!(!within(
            &body(paragon_assets::ShapeKind::Other, BODY_MASK),
            at,
            Vec3::new(3.0, 2.0, 1.0),
            NEAR_RADIUS
        ));
    }
}
