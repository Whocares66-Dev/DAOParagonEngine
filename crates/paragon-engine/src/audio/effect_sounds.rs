//! The visual effects' sounds (DAOLib dev/AUDIO.md Q9): the sound of each phase an effect enters, played at the effect,
//! the duration's as one voice that follows it. The effects themselves are render/vfx's.

use crate::render::vfx::playing::VisualEffect;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::gui::GameMode;
use paragon_core::rendering::visual_effect::phases::{Phase, PhaseSound, plays_phase_sound};

/// The sounds of the effects playing (#30; DAOLib dev/AUDIO.md Q9, lib-agent-2's reading of
/// `CCVisualEffect` 0x007EA220): each phase an effect enters plays its row's sound if it has one,
/// the impact's and the cessation's as one-shots at the effect, the duration's as one instance
/// that follows the effect and stops at the next phase or when the effect is gone. Each takes its
/// row's volume and pitch: the impact's and the cessation's through `ForScript_PlaySound`'s block
/// (0x005BC7F0, flags 3 at 0x007EA36C and 0x007EA4D1), the duration's by `SetVolume` and
/// `SetPitchOffset` on its own instance (0x007EA406, 0x007EA41C).
#[derive(Resource, Default)]
pub(crate) struct EffectSounds {
    /// By effect: the phase last sounded and the duration's voice.
    seen: HashMap<Entity, (Option<Phase>, Vec<crate::audio::mixer::VoiceId>)>,
}

pub(crate) fn effect_sounds(
    mut sounds: ResMut<EffectSounds>,
    mut mixer: ResMut<crate::audio::mixer::Mixer>,
    listener: Res<crate::audio::mixer::Listener>,
    effects: Query<(Entity, &VisualEffect)>,
    globals: Query<&GlobalTransform>,
    mode: Res<State<paragon_core::gui::GameMode>>,
) {
    if mixer.off {
        return;
    }
    let loading = *mode.get() == GameMode::Loading;
    for (entity, effect) in &effects {
        let (seen, voice) = sounds.seen.entry(entity).or_insert((None, Vec::new()));
        // The effect's position, or with x and y both 0 its model's animated one (0x007EA2C9-0x007EA2E6): the root's is
        // both.
        let at = globals
            .get(effect.root)
            .map_or(Vec3::ZERO, |g| crate::coords::to_game(g.translation()));
        for &v in voice.iter() {
            mixer.set_at(v, at);
        }
        // An unstarted effect has entered no phase (SetPhase 0x007EAB50 sounds a phase as it sets it). A phase already
        // sounded, and any in the Loading mode, sound nothing and leave the duration's instance playing; any other
        // change stops it first (core's `plays_phase_sound`, 0x007EA220). The phase is the effect's whether or not it
        // sounded.
        let phase = effect.life.phase();
        if phase == Phase::Unstarted {
            continue;
        }
        let plays = plays_phase_sound(*seen, phase, loading);
        *seen = Some(phase);
        if !plays {
            continue;
        }
        for v in voice.drain(..) {
            mixer.stop_event(v);
        }
        // Which sound, and none for a phase whose clip the tree lacks, is core's (`EffectLife::sound`).
        let Some(sound) = effect.life.sound() else {
            continue;
        };
        let row = &effect.asset.row;
        // The impact's and the cessation's are `ForScript_PlaySound(name, &position, 0, &params)` with the flags 3 and
        // the row's volume and pitch (0x007EA36C, 0x007EA4D1): an instance of no one's, at the place of the call,
        // played out. The duration's is the effect's own instance (+0x458), given its row's volume and pitch by
        // `SetVolume` and `SetPitchOffset` after its Resolve (0x007EA406, 0x007EA41C), kept and stopped at the next
        // phase.
        let (path, what, (volume, pitch)) = match sound {
            PhaseSound::Impact => (
                row.sound_impact.trim(),
                "spell impact",
                (row.sound_impact_volume, row.sound_impact_pitch),
            ),
            PhaseSound::Duration => (
                row.sound_duration.trim(),
                "spell duration",
                (row.sound_duration_volume, row.sound_duration_pitch),
            ),
            PhaseSound::Cessation => (
                row.sound_cessation.trim(),
                "spell cessation",
                (row.sound_cessation_volume, row.sound_cessation_pitch),
            ),
        };
        if path.is_empty() {
            continue;
        }
        let started = crate::audio::creature_sound::start_event(
            &mut mixer,
            &listener,
            path,
            at,
            true,
            sound.follows_the_effect(),
            if sound.follows_the_effect() {
                crate::audio::mixer::EventOwner::Caller
            } else {
                crate::audio::mixer::EventOwner::Manager
            },
            false,
            &[],
            what,
        );
        // The volume and pitch are the entry's floats (0x007E9D00..0x007E9DE0). Where paragon-assets's `load_row` gives
        // `None` they are 0 here; the exe's entry, reused from the cache's queue (0x004E1140), keeps an earlier row's.
        let params = paragon_core::audio::event_properties::SoundPlayParams {
            volume: Some(volume.unwrap_or(0.0)),
            pitch_offset: Some(pitch.unwrap_or(0.0)),
        };
        mixer.apply_play_params(&started, &params);
        if sound.follows_the_effect() {
            *voice = started;
        }
    }
    // An effect gone stops its duration.
    sounds.seen.retain(|e, (_, voice)| {
        let gone = effects.get(*e).is_err();
        if gone {
            for v in voice.drain(..) {
                mixer.stop_event(v);
            }
        }
        !gone
    });
}
