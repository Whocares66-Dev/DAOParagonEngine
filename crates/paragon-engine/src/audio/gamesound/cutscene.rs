//! Cutscene sound actions (ACSP) and spoken lines (ASLN) tracked against their actors' emitters.

use crate::audio::mixer::{Mixer, VoiceId};
use crate::audio::{CutsceneVoiceActor, MixerVoice};
use crate::conversation::cutscene::CutsceneSound;
use bevy::prelude::*;
use std::collections::HashMap;

/// ACSP instances by actor and action. Two actions can play the same path on one actor.
#[derive(Resource, Default)]
pub(super) struct CutsceneVoices(pub(super) HashMap<(usize, usize), VoiceId>);

pub(super) fn cutscene_sounds(
    mut asked: MessageReader<crate::conversation::cutscene::CutsceneSound>,
    mut mixer: ResMut<Mixer>,
    listener: Res<crate::audio::mixer::Listener>,
    mut kept: ResMut<CutsceneVoices>,
    cutscenes: Res<crate::conversation::cutscene::Cutscenes>,
    mut voices: Query<(&MixerVoice, &mut CutsceneVoiceActor)>,
    mut voice_queue: Option<ResMut<crate::audio::VoiceQueue>>,
) {
    let _phase = paragon_assets::profile::phase("sys gamesound::cutscene_sounds");
    kept.0.retain(|_, id| mixer.alive(*id));
    for a in asked.read() {
        match a {
            CutsceneSound::Curves { actor, action, values } => {
                if let Some(id) = kept.0.get(&(*actor, *action)) {
                    mixer.set_cut_curves(*id, values);
                }
            }
            CutsceneSound::Play { path, actor, action } => {
                // The instance is attached to the actor's emitter (`AttachInstance` at 0x007DA7C1), which is at the
                // origin until the actor is placed.
                let at = cutscenes
                    .playing
                    .as_ref()
                    .map_or(Vec3::ZERO, |p| p.emitter_position(*actor));
                let voices = crate::audio::creature_sound::start_event(
                    &mut mixer,
                    &listener,
                    crate::audio::creature_sound::StartEvent {
                        path,
                        at,
                        attenuated: true,
                        keep: true,
                        owner: crate::audio::mixer::EventOwner::Cutscene,
                        cutscene_scale: true,
                        values: &[],
                        what: "cutscene",
                    },
                );
                if let Some(&id) = voices.first() {
                    kept.0.insert((*actor, *action), id);
                }
            }
            // `ForScript_PlaySound(path, 0, 0, 0)` (0x005BC7F0): no place, so 2-D at the listener, not the cut's to
            // stop.
            crate::conversation::cutscene::CutsceneSound::Engine { path } => {
                crate::audio::creature_sound::play_event(
                    &mut mixer,
                    &listener,
                    path,
                    listener.at,
                    false,
                    &[],
                    "cutscene",
                );
            }
            // A seek's `ActionSound::Stop` (0x007CD2D0) is `Stop(1)`, at once; the destructor's delete
            // (`~SoundEventInstance` 0x005BA350) is `Stop(false)`, by the event's fade.
            CutsceneSound::StopAll => {
                for (_, id) in kept.0.drain() {
                    mixer.stop_event(id, true);
                }
            }
            CutsceneSound::Release { stop } => {
                for (_, id) in kept.0.drain() {
                    if *stop {
                        mixer.stop_event(id, false);
                    } else {
                        mixer.pin_event(id);
                    }
                }
                // Each spoken line's voice is the manager's from here, to play out (`~ActionSpeakLine` 0x007D9760:
                // `PinProject(true)`), or freed where the cut was skipped to its end (`Hush`, release.rs).
                // `SoundEmitter::~SoundEmitter` (0x005B9490) unregisters `actor->soundEmitter`: detach any
                // tailing or pending cutscene line voice so it never follows the next cutscene's actor of
                // the same index.
                for (voice, mut cut_actor) in &mut voices {
                    if cut_actor.0.take().is_some()
                        && !*stop
                        && let Some(&id) = voice.voices.first()
                    {
                        mixer.pin_event(id);
                    }
                }
                if let Some(queue) = voice_queue.as_deref_mut() {
                    queue.detach_cutscene_voices();
                }
            }
        }
    }
    if let Some(playing) = &cutscenes.playing {
        // `SoundEmitter::FlushTransformToInstances` (0x005B7710): the actor's emitter's place and facing,
        // shared by `ACSP` (`ActionSound` 0x007DA7C1) and `ASLN` (`ActionSpeakLine` 0x007DC0D0).
        for (&(actor, _), &id) in &kept.0 {
            mixer.place_event(id, playing.emitter_position(actor), playing.emitter_facing(actor));
        }
        for (voice, cut_actor) in &voices {
            if let (Some(actor), Some(&id)) = (cut_actor.0, voice.voices.first()) {
                mixer.place_event(id, playing.emitter_position(actor), playing.emitter_facing(actor));
            }
        }
    }
}
