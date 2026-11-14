//! The visual effects' sounds (DAOLib dev/AUDIO.md Q9): the sound of each phase an effect enters, played at the effect,
//! the duration's as one voice that follows it. The effects themselves are render/vfx's.

use paragon_core::visual_effect::{CESSATION, DONE, DURATION, IMPACT};
use crate::render::vfx::playing::VisualEffect;
use crate::scripting::ScriptWorld;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::GameMode;

/// The sounds of the effects playing (#30; DAOLib dev/AUDIO.md Q9, lib-agent-2's reading of
/// `CCVisualEffect` 0x007EA220): each phase an effect enters plays its row's sound if it has one,
/// the impact's and the cessation's as one-shots at the effect, the duration's as one instance
/// that follows the effect and stops at the next phase or when the effect is gone. The volume and
/// pitch columns are 0 in every row but one, so they are not read.
#[derive(Resource, Default)]
pub(crate) struct EffectSounds {
    /// By effect: the phase last sounded and the duration's voice.
    seen: HashMap<Entity, (usize, Vec<crate::audio::mixer::VoiceId>)>,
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
    let loading = world.0.interface.game_mode == GameMode::Loading;
    for (entity, effect) in &effects {
        let (seen, voice) = sounds.seen.entry(entity).or_insert((usize::MAX, Vec::new()));
        // The effect's position, or with x and y both 0 its model's animated one (0x007EA2C9-0x007EA2E6): the root's is both.
        let at = globals
            .get(effect.root)
            .map_or(Vec3::ZERO, |g| crate::audio::mixer::to_game(g.translation()));
        for &v in voice.iter() {
            mixer.set_at(v, at);
        }
        // An unstarted effect has entered no phase (`VisualEffect::hold`: SetPhase 0x007EAB50 sounds a phase as it sets it).
        if effect.hold || *seen == effect.phase {
            continue;
        }
        *seen = effect.phase;
        // Every change stops the duration's instance first (0x007EA220).
        for v in voice.drain(..) {
            mixer.stop_event(v);
        }
        // None in the Loading mode (0x007EA26F), none for a phase whose clip the tree lacks (SetPhase 0x007EAB50: an
        // effect with no clips at all keeps a duration only here).
        if loading || effect.phase >= DONE || effect.asset.phases[effect.phase].is_none() {
            continue;
        }
        let row = &effect.asset.row;
        let (path, what) = match effect.phase {
            IMPACT => (row.sound_impact.trim(), "spell impact"),
            DURATION => (row.sound_duration.trim(), "spell duration"),
            CESSATION => (row.sound_cessation.trim(), "spell cessation"),
            _ => continue,
        };
        if path.is_empty() {
            continue;
        }
        *voice = crate::audio::creature_sound::start_event(
            &mut mixer,
            &listener,
            path,
            at,
            true,
            effect.phase == DURATION,
            false,
            &[],
            what,
        );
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
