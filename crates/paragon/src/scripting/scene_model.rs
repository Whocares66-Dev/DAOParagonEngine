//! A creature's model as the scene has it (paragon_script's `Scene`, the band pass's show and hide, LodManager 0x006184E0):
//! its clip does not run while it is out of the scene (`CCObject::SetVisible` 0x0069A950 takes the model out, and the
//! animations of the scene's objects are the ones advanced), its model fades over the half second before it goes
//! (`CCObject::UpdateFade` 0x00695A90 gives `ApplyFade` 0x00695060 the alpha, which the model takes as its opacity,
//! `AnimBase::ApplyModelOpacity` 0x00A61280: mml_fOpacityMultiplier on the character materials, blended, as a corpse's
//! fade is drawn), and it is not drawn at nothing (`show_active`, commands.rs, reads `in_scene`). Nothing here decides
//! whether it is in the scene: that is the script world's, read each frame.

use super::{ScriptObject, ScriptWorld};
use crate::render::material_fade::{CameraFaded, FadeAssets, FadeMode};
use crate::render::render_path::PathMaterials;
use bevy::animation::AnimationPlayer;
use bevy::animation::graph::AnimationNodeIndex;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// On a creature whose model the scene has faded: the alpha last written to its parts, which are given back their own
/// materials when it is 1 again.
#[derive(Component)]
pub(crate) struct SceneFaded(f32);

/// On a creature out of the scene: where each of its clips stood when it left (or began, out of it), which they are held
/// at.
#[derive(Component, Default)]
pub(crate) struct SceneHeld(HashMap<AnimationNodeIndex, f32>);

/// Holds a player's clips where `held` has them, noting any it has not: a clip does not advance out of the scene.
fn hold(player: &mut AnimationPlayer, held: &mut HashMap<AnimationNodeIndex, f32>) {
    held.retain(|node, _| player.is_playing_animation(*node));
    for (node, active) in player.playing_animations_mut() {
        let at = *held.entry(*node).or_insert_with(|| active.seek_time());
        active.seek_to(at);
    }
}

#[allow(clippy::type_complexity)]
pub(super) fn scene_model(
    mut commands: Commands,
    world: Res<ScriptWorld>,
    mut creatures: Query<(
        Entity,
        &ScriptObject,
        Option<&mut AnimationPlayer>,
        Option<&mut SceneHeld>,
        Option<&SceneFaded>,
    )>,
    children: Query<&Children>,
    mut meshes: Query<(&mut PathMaterials, Option<&CameraFaded>)>,
    mut assets: FadeAssets,
) {
    for (entity, object, player, held, faded) in &mut creatures {
        let (o, in_scene) = (object.0, paragon_script::in_scene(&world.0, object.0));
        match (in_scene, held) {
            (false, Some(mut held)) => {
                if let Some(mut player) = player {
                    hold(&mut player, &mut held.0);
                }
            }
            (false, None) => {
                commands.entity(entity).try_insert(SceneHeld::default());
            }
            (true, Some(_)) => {
                commands.entity(entity).try_remove::<SceneHeld>();
            }
            (true, None) => {}
        }
        // A corpse's own fade (death.rs's `fade_corpses`) has its materials, as the camera's near fade lets it.
        if world.0.get(o).is_none_or(|c| c.creature.decay.fade.is_some()) {
            continue;
        }
        let alpha = paragon_script::scene_alpha(&world.0, o);
        let last = faded.map(|f| f.0);
        if alpha >= 1.0 && last.is_none() || last == Some(alpha) {
            continue;
        }
        for part in children.iter_descendants(entity) {
            if let Ok((mut materials, camera_faded)) = meshes.get_mut(part) {
                assets.set(
                    &mut commands,
                    part,
                    &mut materials,
                    camera_faded,
                    alpha,
                    FadeMode::Model,
                );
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

    /// A clip does not advance while its creature is out of the scene: it is held where it was when the creature left,
    /// whatever the frames do to it, and (the creature back) runs on from there (`CCObject::DispatchAnimationEvents`
    /// 0x0069A600 and the scene manager's group: only the scene's objects' animations are advanced).
    #[test]
    fn a_clip_is_held_where_it_was_while_its_creature_is_out_of_the_scene() {
        let node = AnimationNodeIndex::new(1);
        let mut player = AnimationPlayer::default();
        player.play(node).seek_to(0.5);
        let mut held = HashMap::new();
        hold(&mut player, &mut held);
        // The frame's advance moves it on; the next hold puts it back.
        player.animation_mut(node).unwrap().seek_to(0.9);
        hold(&mut player, &mut held);
        assert_eq!(player.animation(node).unwrap().seek_time(), 0.5);
        // A clip begun out of the scene is held where it began.
        let other = AnimationNodeIndex::new(2);
        player.play(other);
        hold(&mut player, &mut held);
        player.animation_mut(other).unwrap().seek_to(0.3);
        hold(&mut player, &mut held);
        assert_eq!(player.animation(other).unwrap().seek_time(), 0.0);
    }
}
