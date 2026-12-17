//! Apply the timeline's actor poses, animation weights, lighting and visibility to the drawings.

use crate::conversation::cutscene::playing::{face_moves_head, line_text};
use crate::conversation::cutscene::sounds::{hear_clips, stop_clip};
use crate::conversation::cutscene::{CHANGE_VISIBILITY, CutHidden, Playing};
use crate::conversation::dialogue::open_conversation::Dialogue;
use crate::creature::anim::sampling::layer_weight;
use crate::render::lights::{HeldRoom, HeldSubset};
use crate::render::vfx::lights::CutLight;
use crate::vector::ToGlam;
use bevy::ecs::component::Component;
use bevy::ecs::system::InMut;
use bevy::ecs::world::CommandQueue;
use bevy::prelude::*;

type ActorDrawing<'a> = (
    &'a mut Transform,
    Option<&'a mut AnimationPlayer>,
    Option<&'a mut crate::render::vfx::CutsceneVfxDrive>,
);

impl Playing {
    /// The objects bound to the cut's actors, in actor order.
    pub(crate) fn bound_object_ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.actors.iter().filter_map(|actor| actor.object)
    }
}

fn insert_if_changed<T: Component + PartialEq>(commands: &mut Commands, entity: Entity, value: T) {
    commands
        .entity(entity)
        .queue_silenced(move |mut entity: EntityWorldMut| {
            if entity.get::<T>().is_none_or(|current| *current != value) {
                entity.insert(value);
            }
        });
}

#[derive(Default)]
pub(super) struct DrawScratch {
    faces_begun: Vec<(usize, usize, u32, f32, bool)>,
    playing_now: Vec<(AnimationNodeIndex, f32, f32, f32)>,
    stale: Vec<AnimationNodeIndex>,
    set: Vec<(AnimationNodeIndex, f32, f32)>,
    vfx_clips: Vec<crate::render::vfx::CutsceneClipSample>,
}

pub(super) fn draw_step(
    (InMut(playing), InMut(later), In(sought)): (InMut<Playing>, InMut<CommandQueue>, In<bool>),
    commands: Commands,
    install: Res<crate::world::level::Install>,
    mut actors: Query<ActorDrawing>,
    mut dialogue: ResMut<Dialogue>,
    mut clip_sounds: MessageWriter<crate::audio::creature_sound::ClipSound>,
    mut scratch: Local<DrawScratch>,
) {
    let DrawScratch {
        faces_begun,
        playing_now,
        stale,
        set,
        vfx_clips,
    } = &mut *scratch;
    let mut commands = commands.rebound_to(later);
    // The face actions whose first run fell in this frame's runs (`ActionAnimateFace::Update` 0x007CE9A0, asked for by
    // `start_actions`), by actor: the latest of each. Each is marked begun (+0x60, 0x007CEA3E) only once its face plays
    // below: one that cannot play (no player or no animation, 0x007CEA1E and 0x007CEA3C) is asked again while its
    // window holds.
    faces_begun.clear();
    for &(i, n) in &playing.face_requests {
        let x = &playing.cut.actors[i].actions[n];
        faces_begun.retain(|b| b.0 != i || b.3 > x.start);
        if !faces_begun.iter().any(|b| b.0 == i) {
            faces_begun.push((i, n, line_text(x), x.start, face_moves_head(x)));
        }
    }
    // The light subset `SetModelPlace` (0x007CF450) set on the model, held by the figure until the cut lets it go.
    for acted in &playing.actors {
        if let (Some(entity), Some(held)) = (acted.entity, acted.subset.held) {
            insert_if_changed(&mut commands, entity, HeldSubset(held));
        }
        // The room `Actor::UpdateRoom` (0x007D06C0) gave the model of a figure of the cut's own, which nothing else
        // gives one.
        let own = acted.figure || acted.object.is_none();
        if let (Some(entity), Some(room), true) = (acted.entity, acted.room, own) {
            insert_if_changed(&mut commands, entity, HeldRoom(room));
        }
    }
    // Whether the cut's clips' sound events fire (the player's +0x11B, `CutscenePlayer::Load` 0x007E1910): the file's field
    // 5012 as the reader takes it, on for any byte but 0 and where the file has none.
    let fires = playing.cut.clip_events;
    for i in 0..playing.actors.len() {
        let Some(entity) = playing.actors[i].entity.filter(|_| playing.actors[i].prepared) else {
            continue;
        };
        let acted = &mut playing.actors[i];
        if sought {
            // Inferred (#169): the seek's `ResetActions` (0x007D0B20) runs each action's slot 0xC,
            // ActionPlayAnimation's unread; taken as starting its clips again, so that the jump's span fires none of
            // their sound events.
            acted.heard.clear();
        }
        let Ok((mut at, player, vfx_drive)) = actors.get_mut(entity) else {
            continue;
        };
        if playing.cut.actors[i]
            .actions
            .iter()
            .any(|x| x.kind.number() == CHANGE_VISIBILITY)
        {
            let hidden = acted.hidden;
            if hidden {
                commands.entity(entity).try_insert_if_new(CutHidden);
            } else {
                commands.entity(entity).try_remove::<CutHidden>();
            }
            // A figure has no script object for `show_active` to draw it by.
            if acted.figure {
                let visibility = if hidden {
                    Visibility::Hidden
                } else {
                    Visibility::Inherited
                };
                insert_if_changed(&mut commands, entity, visibility);
            }
        }
        // The actor's model's lights are marked priority when the model is set, and take the light actions' writes.
        insert_if_changed(&mut commands, entity, CutLight(acted.light));
        // A linked model is placed by its node (`drive_links`).
        if acted.link.is_none() {
            if let Some(translation) = acted.position.glam()
                && at.translation.to_array().map(f32::to_bits) != translation.to_array().map(f32::to_bits)
            {
                at.translation = translation;
            }
            if let Some(rotation) = acted.orientation.glam()
                && at.rotation.to_array().map(f32::to_bits) != rotation.to_array().map(f32::to_bits)
            {
                at.rotation = rotation;
            }
        }
        // A line's face the cut begins (ActionAnimateFace's first run, `Play(name, anim, 0, level, 0)` through the
        // player's slot 6): `PlayAnimation` stops whatever face it had first, whose pose eases out under the new one.
        if let Some(&(_, n, text, _, head_move)) = faces_begun.iter().find(|b| b.0 == i)
            && let Some(face) = crate::creature::face::named(&install.0, &format!("{text}_m"))
        {
            let level = i32::from(head_move);
            // A set without the animation still stops the face (PlayAnimation runs, its PlayAnim fails): not begun.
            let played = face.is_some();
            commands.entity(entity).queue_silenced(move |mut e: EntityWorldMut| {
                crate::creature::face::play_animation(&mut e, face, level);
            });
            if played {
                playing.started.insert((i, n));
            }
        }
        // A seek leaves the face where it is: the action's seek path (`SeekAnimation` 0x00850BB0, called at 0x007CEAA9)
        // acts only in the player's state 5 (0x007CEA56), which `CutscenePlayer::Update` (0x007E3D30) enters only with
        // the +0x99 bit 4, set by none of the player's writers (the constructor, `Start`, `Skip`, `SetBlockingLoad`).
        // Drive VFX channels on cutscene effect actors from their live `PlayAnimation` tracks (even when the model
        // has no skeleton or Bevy `AnimationPlayer`).
        if let Some(mut vfx_drive) = vfx_drive
            && !playing.actors[i].vfx_clips.is_empty()
        {
            let live = playing.weights(i);
            let acted = &mut playing.actors[i];
            if !acted.bursts.is_empty() {
                vfx_drive.bursts.append(&mut acted.bursts);
            }
            vfx_clips.clear();
            for &(n, weight, clip_time) in &live {
                if weight > 0.0
                    && let Some(clip) = acted.vfx_clips.get(&n)
                {
                    vfx_clips.push(crate::render::vfx::CutsceneClipSample {
                        file: clip.file.clone(),
                        time: clip_time,
                        weight,
                    });
                }
            }
            if vfx_drive.clips != *vfx_clips {
                vfx_drive.clips.clone_from(vfx_clips);
            }
        }
        let Some(mut player) = player else { continue };
        let acted = &mut playing.actors[i];
        if acted.clips.is_empty() && acted.pose.is_none() && acted.entering.is_none() && acted.transition.is_none() {
            continue;
        }
        let live = playing.weights(i);
        let acted = &mut playing.actors[i];
        // The pose machinery takes what the weights leave, overlays not counted (+0x4E4, 0x007D62A3). Each clip is
        // played at the weight Bevy takes for its list's (an override clip's share of the pose:
        // `layer_weight`).
        playing_now.clear();
        let mut total = 0.0;
        let mut has_additive = false;
        for &(n, weight, clip_time) in &live {
            if let Some(clip) = acted.clips.get(&n) {
                if !clip.overlay() {
                    total += weight;
                }
                if clip.sampling == paragon_core::animation::clip_set::Sampling::Additive {
                    has_additive = true;
                }
                playing_now.push((clip.node, layer_weight(clip.sampling, weight), clip_time, clip.length));
            }
        }
        // `UpdateFollowerAniHack` (0x007D6140) for an actor with a pose (+0x450): the entering clip, the transition
        // clip and the loop as core's step says
        // ([`paragon_core::conversation::cutscene::follower_ani_hack::follower_pose_step`]); a clip of no weight is
        // left unplayed. The loop's time goes to the creature's participant record (+0xC, 0x007D6601), where the next
        // line's actor takes it up.
        if playing.cut.actors[i].pose.is_some() {
            let step = paragon_core::conversation::cutscene::follower_ani_hack::follower_pose_step(
                playing.player.time(),
                &acted.state.pose,
                total,
            );
            let (enter, transition, idle) = match step {
                paragon_core::conversation::cutscene::follower_ani_hack::PoseStep::Before { enter } => {
                    (Some(enter), None, None)
                }
                paragon_core::conversation::cutscene::follower_ani_hack::PoseStep::Crossfade { enter, transition } => {
                    (enter, Some(transition), None)
                }
                paragon_core::conversation::cutscene::follower_ani_hack::PoseStep::Idle { idle } => {
                    (None, None, Some(idle))
                }
            };
            for (clip, played) in [
                (acted.entering, enter),
                (acted.transition, transition),
                (acted.pose, idle),
            ] {
                if let (Some(clip), Some((weight, time))) = (clip, played)
                    && weight > 0.0
                {
                    playing_now.push((clip.node, weight, time, clip.length));
                }
            }
            if let (Some((_, time)), Some(object)) = (idle, acted.object)
                && let Some(record) = dialogue
                    .bypass_change_detection()
                    .participants_mut()
                    .and_then(|p| p.pose_record(object))
                && record.time.to_bits() != time.to_bits()
            {
                record.time = time;
                dialogue.set_changed();
            }
        }
        if has_additive && let Some(baseline) = acted.rest_baseline {
            playing_now.push((baseline, crate::creature::anim::REST_BASELINE_WEIGHT, 0.0, 1.0));
        }
        stale.extend(
            player
                .playing_animations()
                .map(|(node, _)| *node)
                .filter(|node| !playing_now.iter().any(|played| played.0 == *node)),
        );
        for node in stale.drain(..) {
            // A clip of the cut's no longer covering the time is removed (`RemoveAnimationsNotCovering` 0x007D6080 ->
            // `RemoveAnimation` 0x007CE290): stopped through the creature's animation set ([`stop_clip`]); any other
            // node the player has is only stopped.
            match acted.stop_names.get(&node) {
                Some(name) => commands.queue(stop_clip(entity, name, node)),
                None => {
                    player.stop(node);
                }
            }
        }
        set.clear();
        for &(node, weight, clip_time, length) in playing_now.iter() {
            // The clip's play position as the tree keeps it (`Entry::SetTime` 0x00813670): its last pose at its length,
            // wrapping past it.
            let seek = paragon_core::animation::clip_time::seek_time(clip_time, length);
            if !player.is_playing_animation(node) {
                player.play(node);
            }
            if let Some(active) = player.animation(node)
                && (active.weight().to_bits() != weight.to_bits()
                    || active.speed().to_bits() != 0.0_f32.to_bits()
                    || active.seek_time().to_bits() != seek.to_bits()
                    || active.last_seek_time().map(f32::to_bits) != Some(seek.to_bits()))
                && let Some(active) = player.animation_mut(node)
            {
                active.set_weight(weight).set_speed(0.0).set_seek_time(seek);
            }
            set.push((node, weight, seek));
        }
        let animating = !live.is_empty();
        let mapped = acted.object.is_some();
        if acted.sounds.is_empty()
            || acted.heard.is_empty()
            || !animating
            || !paragon_core::conversation::cutscene::actor::dispatch_mapped_sounds(mapped, fires)
        {
            acted.heard.clear();
            acted.heard.extend(set.iter().map(|&(node, _, time)| (node, time)));
        } else {
            clip_sounds.write_batch(hear_clips(
                entity,
                mapped,
                fires,
                animating,
                &acted.sounds,
                set,
                &mut acted.heard,
            ));
        }
    }
}
