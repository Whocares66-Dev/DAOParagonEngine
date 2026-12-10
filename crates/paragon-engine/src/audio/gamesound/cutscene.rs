//! Cutscene sound actions (ACSP) tracked against their actors' emitters.

use crate::audio::mixer::{Mixer, VoiceId};
use crate::conversation::cutscene::CutsceneSound;
use bevy::prelude::*;
use std::collections::HashMap;

/// ACSP instances by actor and action. Two actions can play the same path on one actor.
#[derive(Resource, Default)]
pub(super) struct CutsceneVoices(HashMap<(usize, usize), Vec<VoiceId>>);

pub(super) fn cutscene_sounds(
    mut asked: MessageReader<crate::conversation::cutscene::CutsceneSound>,
    mut mixer: ResMut<Mixer>,
    listener: Res<crate::audio::mixer::Listener>,
    mut kept: ResMut<CutsceneVoices>,
    cutscenes: Res<crate::conversation::cutscene::Cutscenes>,
) {
    let _phase = paragon_assets::profile::phase("sys gamesound::cutscene_sounds");
    kept.0.retain(|_, ids| ids.iter().any(|&v| mixer.alive(v)));
    if let Some(playing) = &cutscenes.playing {
        for (&(actor, _), ids) in &kept.0 {
            for &v in ids {
                mixer.set_at(v, playing.emitter_position(actor));
            }
        }
    }
    for a in asked.read() {
        match a {
            CutsceneSound::Curves { actor, action, values } => {
                if let Some(id) = kept.0.get(&(*actor, *action)).and_then(|ids| ids.first()) {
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
                    path,
                    at,
                    true,
                    true,
                    crate::audio::mixer::EventOwner::Cutscene,
                    true,
                    &[],
                    "cutscene",
                );
                if !voices.is_empty() {
                    kept.0.insert((*actor, *action), voices);
                }
            }
            // `ForScript_PlaySound(path, 0, 0, 0)` (0x005BC7F0): no place, so 2-D at the listener, not the cut's to
            // stop.
            crate::conversation::cutscene::CutsceneSound::Engine { path } => {
                crate::audio::creature_sound::start_event(
                    &mut mixer,
                    &listener,
                    path,
                    listener.at,
                    false,
                    false,
                    crate::audio::mixer::EventOwner::Manager,
                    false,
                    &[],
                    "cutscene",
                );
            }
            CutsceneSound::StopAll | CutsceneSound::Release { stop: true } => {
                for id in kept.0.drain().flat_map(|(_, ids)| ids) {
                    mixer.stop_event(id);
                }
            }
            CutsceneSound::Release { stop: false } => {
                for (_, ids) in kept.0.drain() {
                    mixer.pin_event(ids[0]);
                }
            }
        }
    }
}
