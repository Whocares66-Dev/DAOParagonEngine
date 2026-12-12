//! An object's model as the scene has it (paragon_core's `Scene`, the band pass's show and hide, LodManager
//! 0x006184E0), a creature's and a placeable's alike: its clips do not run while it is out of the scene
//! (`CCObject::SetVisible` 0x0069A950 takes the model out, and the animations of the scene's objects are the ones
//! advanced, so the events of its clips, a placeable's sound among them, are not raised), its model fades over the half
//! second before it goes (`CCObject::UpdateFade` 0x00695A90 gives `ApplyFade` 0x00695060 the alpha, which the model
//! takes as its opacity, `AnimBase::ApplyModelOpacity` 0x00A61280: mml_fOpacityMultiplier on the character materials,
//! blended, as a corpse's fade is drawn; a placeable's, which also has a door's open alpha, is `world/doors.rs`'s
//! `fade_placeables`), and it is not drawn at nothing (`show_active`, commands.rs, reads `in_scene`). Nothing here
//! decides whether it is in the scene: that is the script world's, read each frame.

use super::objects::{Drawing, Draws};
use crate::render::material_fade::{FadeAssets, FadeMode};
use crate::render::render_path::PathMaterials;
use crate::world::doors::PlaceableRest;
use bevy::animation::AnimationPlayer;
use bevy::animation::graph::AnimationNodeIndex;
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use paragon_core::game::combat::CreatureData;
use paragon_core::world::ActiveModule;
use paragon_core::world::state::{object::Object, object_table::ObjectId};

/// On an object whose model the scene has faded: the alpha last written to its parts, which are given back their own
/// materials when it is 1 again.
#[derive(Component)]
pub(crate) struct SceneFaded(f32);

/// On an object out of the scene: the clips of it that were running when it left (or began, out of it) and are paused,
/// where each stood.
#[derive(Component, Default)]
pub(crate) struct SceneHeld(HashSet<AnimationNodeIndex>);

/// Pauses a player's running clips, noting each: a clip does not advance out of the scene, and a paused one raises no
/// event (Bevy's `animate_targets` skips a paused animation's events), where seeking it back each frame would raise
/// again those between the held time and the frame's step.
fn hold(player: &mut AnimationPlayer, held: &mut HashSet<AnimationNodeIndex>) {
    held.retain(|node| player.is_playing_animation(*node));
    for (node, active) in player.playing_animations_mut() {
        if !active.is_paused() {
            active.pause();
            held.insert(*node);
        }
    }
}

/// Lets go the clips `hold` paused: they run on from where they stood.
fn release(player: &mut AnimationPlayer, held: &HashSet<AnimationNodeIndex>) {
    for node in held {
        if let Some(active) = player.animation_mut(*node) {
            active.resume();
        }
    }
}

/// What the scene has of each drawn object now ([`scene_states`]): whether it is in the scene, and the alpha its model
/// is drawn at where its materials are the scene's (none for an object gone or a corpse fading, whose fade is
/// `fade_corpses`').
pub(super) struct SceneState {
    entity: Entity,
    in_scene: bool,
    alpha: Option<f32>,
}

/// [`scene_model`]'s reading of the rules.
pub(super) fn scene_states(
    world: &World,
    module: Option<Res<ActiveModule>>,
    drawings: Query<(Entity, Option<&Draws>), Drawing>,
    objects: Query<(&ObjectId, Has<Object>, Option<&CreatureData>)>,
) -> Vec<SceneState> {
    if module.is_none() {
        return Vec::new();
    }
    let script = paragon_core::world::World::from_ecs(world);
    drawings
        .iter()
        .map(|(entity, draws)| {
            let Some((&ObjectId(id), exists, creature)) = draws.and_then(|draws| objects.get(draws.0).ok()) else {
                return SceneState {
                    entity,
                    in_scene: true,
                    alpha: None,
                };
            };
            // The corpse fade owns the materials while its alpha is stored.
            let alpha = (exists && creature.is_none_or(|creature| creature.decay.fade.is_none()))
                .then(|| paragon_core::world::objects::scene::draw_alpha(script, id));
            SceneState {
                entity,
                in_scene: paragon_core::world::objects::scene::in_scene(script, id),
                alpha,
            }
        })
        .collect()
}

pub(super) fn scene_model(
    In(states): In<Vec<SceneState>>,
    mut commands: Commands,
    mut creatures: Query<(
        Option<&mut AnimationPlayer>,
        Option<&mut SceneHeld>,
        Option<&SceneFaded>,
        Has<PlaceableRest>,
    )>,
    children: Query<&Children>,
    mut meshes: Query<&mut PathMaterials>,
    mut assets: FadeAssets,
) {
    for SceneState {
        entity,
        in_scene,
        alpha,
    } in states
    {
        let Ok((player, held, faded, placeable)) = creatures.get_mut(entity) else {
            continue;
        };
        match (in_scene, held) {
            (false, Some(mut held)) => {
                if let Some(mut player) = player {
                    hold(&mut player, &mut held.0);
                }
            }
            (false, None) => {
                commands.entity(entity).try_insert(SceneHeld::default());
            }
            (true, Some(held)) => {
                if let Some(mut player) = player {
                    release(&mut player, &held.0);
                }
                commands.entity(entity).try_remove::<SceneHeld>();
            }
            (true, None) => {}
        }
        // A placeable's materials are `fade_placeables`', which has a door's open alpha in the same write.
        if placeable {
            continue;
        }
        // Out-of-scene entities are already hidden by `show_active` (`Visibility::Hidden`). Skip cloning
        // materials at alpha 0.0 and release any prior fade override so distant/inactive creatures do not hold
        // thousands of cloned `DaoCharacter` assets and `CameraFaded`/`FadeoutObject` components.
        if !in_scene {
            if faded.is_some() {
                for part in children.iter_descendants(entity) {
                    if let Ok(mut materials) = meshes.get_mut(part) {
                        assets.set(&mut commands, part, &mut materials, 1.0, FadeMode::Model);
                    }
                }
                commands.entity(entity).try_remove::<SceneFaded>();
            }
            continue;
        }
        let Some(alpha) = alpha else { continue };
        let last = faded.map(|f| f.0);
        if !paragon_core::game::performing::scene_fade_needs_write(alpha, last) {
            continue;
        }
        for part in children.iter_descendants(entity) {
            if let Ok(mut materials) = meshes.get_mut(part) {
                assets.set(&mut commands, part, &mut materials, alpha, FadeMode::Model);
            }
        }
        if alpha >= 1.0 {
            commands.entity(entity).try_remove::<SceneFaded>();
        } else {
            commands.entity(entity).try_insert(SceneFaded(alpha));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A clip does not advance, and raises no event, while its object is out of the scene
    /// (`CCObject::DispatchAnimationEvents` 0x0069A600 and the scene manager's group: only the scene's objects'
    /// animations are advanced; a placeable's door sound is such an event, `CCPlaceable::OnAnimationEvent` 0x0074C360),
    /// including one begun out of it; the object back, they run on from where they stood.
    #[test]
    fn a_clip_stands_still_while_its_object_is_out_of_the_scene_and_runs_on_when_it_is_back() {
        let node = AnimationNodeIndex::new(1);
        let mut player = AnimationPlayer::default();
        player.play(node).seek_to(0.5);
        let mut held = HashSet::new();
        hold(&mut player, &mut held);
        assert!(player.animation(node).unwrap().is_paused());
        // A clip begun out of the scene is held too.
        let other = AnimationNodeIndex::new(2);
        player.play(other);
        hold(&mut player, &mut held);
        assert!(player.animation(other).unwrap().is_paused());
        // Back in the scene both run on, from where they stood.
        release(&mut player, &held);
        assert!(!player.animation(node).unwrap().is_paused() && !player.animation(other).unwrap().is_paused());
        assert_eq!(player.animation(node).unwrap().seek_time(), 0.5);
    }

    #[test]
    fn out_of_scene_creatures_do_not_clone_materials_and_release_fade_overrides() {
        use crate::render::material::{character::DaoCharacter, character::DaoCharacterParams, static_mesh::DaoStatic};
        use crate::render::material_fade::CameraFaded;
        use crate::render::render_path::Vanilla;
        use crate::render::shadow::FadeoutObject;
        use crate::render::state::Draw;
        use bevy::ecs::system::RunSystemOnce;

        let mut world = World::new();
        world.init_resource::<Assets<DaoStatic>>();
        let mut chars = Assets::<DaoCharacter>::default();
        let original = chars.add(DaoCharacter {
            origin: None,
            params: DaoCharacterParams::default(),
            decal: default(),
            tint_mask: default(),
            normal_map: default(),
            specular_mask: default(),
            noise: default(),
            reflection: default(),
            emissive: default(),
            emotions_mask0: default(),
            emotions_mask1: default(),
            emotions_normal: default(),
            age_normal: default(),
            brow_stubble: default(),
            brow_stubble_normal: default(),
            gore: default(),
            remote_decal: default(),
            state: Draw::opaque(),
            order: 0.0,
            orders: default(),
            after_opaque: false,
        });
        world.insert_resource(chars);

        let part = world
            .spawn(PathMaterials {
                vanilla: Vanilla::Character(original.clone()),
                override_state: None,
                instance: None,
            })
            .id();
        let creature = world.spawn_empty().add_child(part).id();

        // Spawning out of the scene at alpha 0.0 must not clone DaoCharacter or tag CameraFaded/FadeoutObject.
        world
            .run_system_once_with(
                scene_model,
                vec![SceneState {
                    entity: creature,
                    in_scene: false,
                    alpha: Some(0.0),
                }],
            )
            .unwrap();
        assert_eq!(world.resource::<Assets<DaoCharacter>>().len(), 1);
        assert!(world.get::<SceneFaded>(creature).is_none());
        assert!(world.get::<CameraFaded>(part).is_none());
        assert!(world.get::<FadeoutObject>(part).is_none());

        // Entering the scene at partial fade clones the material and applies FadeMode::Model.
        world
            .run_system_once_with(
                scene_model,
                vec![SceneState {
                    entity: creature,
                    in_scene: true,
                    alpha: Some(0.5),
                }],
            )
            .unwrap();
        assert_eq!(world.resource::<Assets<DaoCharacter>>().len(), 2);
        assert!(world.get::<SceneFaded>(creature).is_some());
        assert!(world.get::<CameraFaded>(part).is_some());
        assert!(world.get::<FadeoutObject>(part).is_some());

        // Leaving the scene again restores the original handle and drops the temporary clone.
        world
            .run_system_once_with(
                scene_model,
                vec![SceneState {
                    entity: creature,
                    in_scene: false,
                    alpha: Some(0.0),
                }],
            )
            .unwrap();
        assert!(world.get::<SceneFaded>(creature).is_none());
        assert!(world.get::<CameraFaded>(part).is_none());
        assert!(world.get::<FadeoutObject>(part).is_none());
        assert!(matches!(
            &world.get::<PathMaterials>(part).unwrap().vanilla,
            Vanilla::Character(h) if h == &original
        ));
    }
}
