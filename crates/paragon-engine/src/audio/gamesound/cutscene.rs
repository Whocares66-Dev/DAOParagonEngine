//! Cutscene sound actions (ACSP) tracked against their actors' emitters.

use crate::audio::mixer::{Mixer, VoiceId};
use crate::audio::soundbank::parts;
use bevy::prelude::*;
use paragon_core::audio::event::Repeat;

/// The voices of the cutscenes' sound actions still sounding, whether each loops, and the actor whose emitter holds it:
/// a seek stops them all, the cut's release stops them where its +0x1B4 is set, and the cut's end the loops. Each
/// follows its actor's emitter (`SoundEmitter::FlushTransformToInstances` 0x005B7710).
#[derive(Resource, Default)]
pub(super) struct CutsceneVoices(Vec<(VoiceId, bool, usize)>);

/// A cutscene's sound actions (cutscene.rs, ACSP): the event played as the cut started it (0x005BAC80 with the
/// cutscene's scale 1), 3-D at its actor where the event is 3-D, its `#music:` order given to the music (the cuts'
/// switch events, `music/cutscene/arl220_connor_intro_swt`, have no sound of their own), played out to its end; a loop
/// is let go with its cut (core's `action_sound_destructor`, 0x007D91A0, says why). The start's cutscene
/// block is the event's (`start_event`: the `cutscene` parameter at 1 and `sound_settings` row 14's widening of the
/// custom rolloff, 0x005BAC80); it begins at the event's beginning however late in its action it starts
/// (`ActionSound::Update` 0x007D3100 seeks it, `SetPlaybackPositionMs` at 0x007D32B7, only in the player's state 5,
/// never entered). Its `#duck:` and `#pause:` orders are its start's (`Mixer::on_start`, 0x005B9170).
///
/// A cut's pause does not reach its sounds: `ActionSound::SetPaused` (0x007CD2F0) pauses or resumes the instance, but
/// nothing calls the actions' `SetPaused` (the player's slot 4; DAOLib dev/CUTSCENES.md finds no caller, and
/// `GameModeCutscene` has no pause handler), and a cut's clock is the frame's, which plays on through the game's pause.
///
/// Not done: the action's curves on the event's parameters (`ActionSound::Update` 0x007D3100: each curve i with
/// vertices sets the event's parameter i to (value + 100) / 100, clamped to the parameter's range): the mixer chooses
/// an event's parts and their volumes once, at its start, and has no parameter that moves while it plays.
pub(super) fn cutscene_sounds(
    mut asked: MessageReader<crate::conversation::cutscene::CutsceneSound>,
    mut mixer: ResMut<Mixer>,
    listener: Res<crate::audio::mixer::Listener>,
    mut kept: ResMut<CutsceneVoices>,
    cutscenes: Res<crate::conversation::cutscene::Cutscenes>,
) {
    let _phase = paragon_assets::profile::phase("sys gamesound::cutscene_sounds");
    if !kept.0.is_empty() {
        if kept.0.iter().any(|(v, _, _)| !mixer.alive(*v)) {
            kept.0.retain(|(v, _, _)| mixer.alive(*v));
        }
        if let Some(playing) = &cutscenes.playing {
            for &(v, _, actor) in &kept.0 {
                mixer.set_at(v, playing.emitter_position(actor));
            }
        } else if kept.0.iter().any(|&(_, looping, _)| looping) {
            kept.0.retain(|&(v, looping, _)| {
                if looping {
                    mixer.stop_event(v);
                }
                !looping
            });
        }
    }
    for a in asked.read() {
        match a {
            crate::conversation::cutscene::CutsceneSound::Play { path, actor } => {
                let mut looping = false;
                let event = mixer.bank.event(path);
                if let Some(event) = &event {
                    looping = parts(event, &[]).iter().any(|p| p.repeat == Repeat::Loop);
                }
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
                    true,
                    &[],
                    "cutscene",
                );
                if !voices.is_empty() {
                    kept.0.extend(voices.into_iter().map(|v| (v, looping, *actor)));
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
                    false,
                    &[],
                    "cutscene",
                );
            }
            crate::conversation::cutscene::CutsceneSound::StopAll => {
                if !kept.0.is_empty() {
                    for (v, _, _) in kept.0.drain(..) {
                        mixer.stop_event(v);
                    }
                }
            }
            // The cut let go (each `ActionSound`'s destructor, 0x007D91A0): stopped where the player's +0x1B4 is set,
            // else left to play out, the cut's no more: a later cut does not move, seek or stop them.
            crate::conversation::cutscene::CutsceneSound::Release { stop } => {
                if !kept.0.is_empty() {
                    let stopped = paragon_core::conversation::cutscene::actions::action_sound_destructor(
                        &mut kept.0,
                        *stop,
                        |&(_, looping, _)| looping,
                    );
                    for (v, _, _) in stopped {
                        // `~SoundEventInstance` (CALL 0x007D9220) stops it by `Stop(this, 0)`: the event's own fade
                        // (0x005BA350).
                        mixer.stop_event(v);
                    }
                }
            }
        }
    }
}
