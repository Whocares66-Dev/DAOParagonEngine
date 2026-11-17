//! The visual effects' sounds (DAOLib dev/AUDIO.md Q9): the sound of each phase an effect enters, played at the effect,
//! the duration's as one voice that follows it. The effects themselves are render/vfx's.

use crate::render::vfx::playing::VisualEffect;
use crate::scripting::ScriptWorld;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::gui::GameMode;
use paragon_core::rendering::visual_effect::phases::{Phase, PhaseSound};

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
    world: Res<ScriptWorld>,
) {
    if mixer.off {
        return;
    }
    let loading = world.0.game_mode_controller.mode() == GameMode::Loading;
    for (entity, effect) in &effects {
        let (seen, voice) = sounds.seen.entry(entity).or_insert((None, Vec::new()));
        // The effect's position, or with x and y both 0 its model's animated one (0x007EA2C9-0x007EA2E6): the root's is both.
        let at = globals
            .get(effect.root)
            .map_or(Vec3::ZERO, |g| crate::audio::mixer::to_game(g.translation()));
        for &v in voice.iter() {
            mixer.set_at(v, at);
        }
        // An unstarted effect has entered no phase (SetPhase 0x007EAB50 sounds a phase as it sets it), and a phase
        // already sounded is not sounded again (0x007EA220).
        let phase = effect.life.phase();
        if phase == Phase::Unstarted || *seen == Some(phase) {
            continue;
        }
        *seen = Some(phase);
        // Every change stops the duration's instance first (0x007EA220).
        for v in voice.drain(..) {
            mixer.stop_event(v);
        }
        // None in the Loading mode (0x007EA26F); which sound, and none for a phase whose clip the tree lacks, is core's
        // (`EffectLife::sound`).
        let Some(sound) = effect.life.sound().filter(|_| !loading) else {
            continue;
        };
        let row = &effect.asset.row;
        // The impact's and the cessation's are `ForScript_PlaySound(name, &position, 0, &params)` with the flags 3 and the
        // row's volume and pitch (0x007EA36C, 0x007EA4D1): an instance of no one's, at the place of the call, played out.
        // The duration's is the effect's own instance (+0x458), given its row's volume and pitch by `SetVolume` and
        // `SetPitchOffset` after its Resolve (0x007EA406, 0x007EA41C), kept and stopped at the next phase.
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
            false,
            &[],
            what,
        );
        // The volume and pitch are the entry's floats (0x007E9D00..0x007E9DE0). Where daolib-sys's `load_row` gives `None`
        // they are 0 here; the exe's entry, reused from the cache's queue (0x004E1140), keeps an earlier row's.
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
    let gone: Vec<Entity> = sounds
        .seen
        .keys()
        .copied()
        .filter(|e| effects.get(*e).is_err())
        .collect();
    for e in gone {
        for v in sounds.seen.remove(&e).map(|(_, v)| v).unwrap_or_default() {
            mixer.stop_event(v);
        }
    }
}
