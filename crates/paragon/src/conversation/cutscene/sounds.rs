//! The cutscene's sounds: its clips heard and stopped.

use crate::conversation::cutscene::{Acted, Clip};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// `EC::Cutscene::Actor::RemoveAnimation` (0x007CE290) of a clip the cut put on an actor's model, `name` the clip's
/// tree node: stopped by the animation set, `AnimBase::StopAnimation` (0x00A606B0; the mapped creature's, through its
/// holder's slot 0x60, CALL at 0x007CE2CD; an actor's own set's, at 0x007CE31E): its root motion reset where it holds
/// the clip, the clip stopped, the sounds it kept let go ([`crate::creature::clipset::stop_animation`]). An actor with
/// no creature has neither root motion nor kept sounds (only a mapped creature's clip sounds are dispatched,
/// [`hear_clips`]), so for it only the stop acts. The stop is a command, queued where the caller's other writes to the
/// app are, and passed by where the entity is gone.
pub(super) fn stop_clip(
    entity: Entity,
    name: &str,
    node: AnimationNodeIndex,
) -> impl FnOnce(&mut World) + Send + 'static {
    let name = name.to_owned();
    move |world: &mut World| {
        if let Ok(mut e) = world.get_entity_mut(entity) {
            crate::creature::clipset::stop_animation(&mut e, &name, node);
        }
    }
}

/// A clip made for `acted`, with the sound events of its `file` kept where the actor drives an area's creature: only a
/// mapped creature's are dispatched ([`hear_clips`]).
pub(super) fn with_sounds(
    acted: &mut Acted,
    install: &paragon_assets::Index,
    clip: Option<Clip>,
    file: &str,
) -> Option<Clip> {
    if let Some(clip) = clip
        && acted.object.is_some()
    {
        acted
            .sounds
            .entry(clip.node)
            .or_insert_with(|| crate::audio::creature_sound::ClipSounds::read(install, file));
    }
    clip
}

/// The sound events an actor's clips passed in this update, as the cut's `ActionPlayAnimation::Update` (0x007DB400) has
/// them heard: each clip's time set (`SetAnimationTime` 0x007CE1B0) fires the events between its last time and its new
/// one into the animation manager's list, and the update then dispatches that list's sounds alone for a mapped creature
/// (`DispatchMappedCreatureAnimationSounds` 0x007CE560 into `CCObject::DispatchAnimationEvents(soundOnly)` 0x0069A600,
/// whose `CCCreature::OnAnimationEvent` 0x006C0BF0 plays `PlayAnimationEventSound` and returns: core's
/// `cutscene::dispatch_mapped_sounds`). An update with no animation action live dispatches nothing, and the frame's
/// events not taken are dropped (`ClientAIMaster::Update` 0x0064A2D0's `ClearEvents`). `mapped` is whether the actor
/// drives an area's creature, `fires` the player's +0x11B (`SetAnimationTime` 0x007CE1B0 passes it to the seek; the
/// cut's file sets it, field 5012 as paragon-formats reads it), `sounds` its clips' sound events, `playing` each clip
/// set now: its node, its weight and its time within the clip; `heard` is updated to those times, a clip not set now
/// dropped. A clip of no weight passes its events unheard (`ModelAnimationTree::Seek` 0x00813B00 fires only for an
/// entry with `currentWeight > 0`).
pub(super) fn hear_clips(
    entity: Entity,
    mapped: bool,
    fires: bool,
    animating: bool,
    sounds: &HashMap<AnimationNodeIndex, crate::audio::creature_sound::ClipSounds>,
    playing: &[(AnimationNodeIndex, f32, f32)],
    heard: &mut HashMap<AnimationNodeIndex, f32>,
) -> Vec<crate::audio::creature_sound::ClipSound> {
    let dispatching = animating && paragon_core::conversation::cutscene::actor::dispatch_mapped_sounds(mapped, fires);
    // A node set twice (two actions of one clip) is at the time and weight set last, as the player has it.
    let set: HashMap<AnimationNodeIndex, (f32, f32)> = playing
        .iter()
        .map(|&(node, weight, time)| (node, (weight, time)))
        .collect();
    let mut out = Vec::new();
    if dispatching {
        for (node, &(weight, time)) in set.iter().filter(|(_, (weight, _))| *weight > 0.0) {
            if let (Some(sounds), Some(&from)) = (sounds.get(node), heard.get(node)) {
                out.extend(sounds.crossed(from, time).map(|e| sounds.sound(entity, e, weight)));
            }
        }
    }
    *heard = set.into_iter().map(|(node, (_, time))| (node, time)).collect();
    out
}

#[cfg(test)]
mod tests {
    use crate::conversation::cutscene::tests_support::blank_cut;
    use paragon_formats::cutscene::Cutscene;

    use super::*;

    /// A cut's clip sounds are heard as `ActionPlayAnimation::Update` (0x007DB400) has them: only for an actor that
    /// drives an area's creature (`DispatchMappedCreatureAnimationSounds` 0x007CE560), only from an update with an
    /// animation action live, never on a clip's first update (`AddAnimation` 0x007CDF30 fires none; the later
    /// `SetAnimationTime` 0x007CE1B0 does), and a clip not set in an update starts again.
    #[test]
    fn a_mapped_creatures_clips_sound_from_their_second_update_while_an_animation_plays() {
        use crate::audio::creature_sound::ClipSounds;
        let node = AnimationNodeIndex::new(1);
        let step = paragon_assets::ClipEvent {
            time: 0.5,
            id: 9,
            text: "step".into(),
            ..Default::default()
        };
        let mut sounds = HashMap::default();
        sounds.insert(node, ClipSounds::new("clip".into(), vec![step]));
        let entity = Entity::PLACEHOLDER;
        let set = |time: f32| [(node, 1.0f32, time)];
        let was = |time: f32| -> HashMap<AnimationNodeIndex, f32> { [(node, time)].into_iter().collect() };

        let mut heard = HashMap::default();
        assert!(
            hear_clips(entity, true, true, true, &sounds, &set(0.6), &mut heard).is_empty(),
            "added: none fired"
        );
        assert_eq!(heard, was(0.6));
        let mut heard = was(0.4);
        let raised = hear_clips(entity, true, true, true, &sounds, &set(0.6), &mut heard);
        assert_eq!(raised.len(), 1);
        assert_eq!(
            (raised[0].entity, raised[0].id, raised[0].text.as_str()),
            (entity, 9, "step")
        );

        let mut heard = was(0.4);
        assert!(
            hear_clips(entity, false, true, true, &sounds, &set(0.6), &mut heard).is_empty(),
            "a figure"
        );
        let mut heard = was(0.4);
        assert!(
            hear_clips(entity, true, true, false, &sounds, &set(0.6), &mut heard).is_empty(),
            "no animation live"
        );
        assert_eq!(heard, was(0.6), "its events are dropped, its time moved on");
        let mut heard = was(0.4);
        assert!(
            hear_clips(entity, true, true, true, &sounds, &[(node, 0.0, 0.6)], &mut heard).is_empty(),
            "a clip of no weight (Seek 0x00813B00: currentWeight > 0)"
        );
        assert_eq!(heard, was(0.6), "its time moved on");
        let mut heard = was(0.4);
        assert_eq!(
            hear_clips(entity, true, true, true, &sounds, &[(node, 0.001, 0.6)], &mut heard).len(),
            1,
            "a clip of any weight above 0, under 0.01 too"
        );

        hear_clips(entity, true, true, true, &sounds, &[], &mut heard);
        assert!(heard.is_empty(), "a clip not set starts again");
    }

    /// `CutscenePlayer::Load` (0x007E1910) stores the cut's field 5012 in the player's +0x11B (0x007E20E1), which
    /// `SetAnimationTime` (0x007CE1B0) passes to the seek: a cut whose file writes 0 there has a mapped creature's clip
    /// pass its events unheard, its time still moved on; one without the field (the reader's flag set, as the blank cut
    /// has it) hears them.
    #[test]
    fn load_0x007e1910_a_cut_whose_file_stops_clip_events_hears_none() {
        use crate::audio::creature_sound::ClipSounds;
        let node = AnimationNodeIndex::new(1);
        let step = paragon_assets::ClipEvent {
            time: 0.5,
            id: 9,
            text: "step".into(),
            ..Default::default()
        };
        let mut sounds = HashMap::default();
        sounds.insert(node, ClipSounds::new("clip".into(), vec![step]));
        let entity = Entity::PLACEHOLDER;
        let was = |time: f32| -> HashMap<AnimationNodeIndex, f32> { [(node, time)].into_iter().collect() };
        let hear = |cut: &Cutscene| {
            let fires = cut.clip_events;
            let mut heard = was(0.4);
            let raised = hear_clips(entity, true, fires, true, &sounds, &[(node, 1.0, 0.6)], &mut heard);
            (raised.len(), heard)
        };

        let silent = Cutscene {
            clip_events: false,
            ..blank_cut()
        };
        assert_eq!(hear(&silent), (0, was(0.6)));
        assert_eq!(hear(&blank_cut()), (1, was(0.6)));
    }
}
