//! The visual effects' sounds (DAOLib dev/AUDIO.md Q9): the sound of each phase an effect enters, played at the effect,
//! the duration's as one voice that follows it. The effects themselves are render/vfx's.

use crate::audio::mixer::VoiceId;
use crate::render::vfx::playing::VisualEffect;
use bevy::ecs::{entity_disabling::Disabled, lifecycle::HookContext, world::DeferredWorld};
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
#[derive(Component, Default)]
#[component(on_discard = discard)]
pub(crate) struct EffectAudio {
    seen: Option<Phase>,
    duration: Option<VoiceId>,
}

/// Disposal can happen outside PostUpdate or with the mixer off. Deliver stops in the
/// same audio pass as before, after processing live effects.
#[derive(Resource, Default)]
pub(crate) struct DurationStops(Vec<VoiceId>);

fn discard(mut world: DeferredWorld, context: HookContext) {
    release(&mut world, context.entity);
}

pub(crate) fn release(world: &mut DeferredWorld, entity: Entity) {
    if let Some(mut audio) = world.get_mut::<EffectAudio>(entity) {
        let old = std::mem::take(&mut *audio);
        if let Some(id) = old.duration {
            world.resource_mut::<DurationStops>().0.push(id);
        }
    }
}

pub(crate) fn effect_sounds(
    mut stops: ResMut<DurationStops>,
    mut mixer: ResMut<crate::audio::mixer::Mixer>,
    listener: Res<crate::audio::mixer::Listener>,
    mut effects: Query<(&VisualEffect, &mut EffectAudio), Without<Disabled>>,
    mut disabled: Query<&mut EffectAudio, With<Disabled>>,
    globals: Query<&GlobalTransform>,
    mode: Res<State<paragon_core::gui::GameMode>>,
) {
    if mixer.off {
        return;
    }
    let loading = *mode.get() == GameMode::Loading;
    for (effect, mut audio) in &mut effects {
        let EffectAudio { seen, duration: voice } = &mut *audio;
        // The effect's position, or with x and y both 0 its model's animated one (0x007EA2C9-0x007EA2E6): the root's is
        // both.
        let at = globals
            .get(effect.root)
            .map_or(Vec3::ZERO, |g| crate::coords::to_game(g.translation()));
        if let Some(v) = *voice {
            mixer.place_event(v, at, None);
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
        if let Some(v) = voice.take() {
            mixer.stop_event(v, false);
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
            *voice = started.first().copied();
        }
    }
    for mut audio in &mut disabled {
        audio.seen = None;
        stops.0.extend(audio.duration.take());
    }
    for id in stops.0.drain(..) {
        mixer.stop_event(id, false);
    }
}

/// A resolvable one-wave event for testing mixer ownership without an installed game.
#[cfg(test)]
pub(super) fn cache_test_sound(mixer: &crate::audio::mixer::Mixer) {
    use paragon_formats::fev;
    let mut event = crate::audio::mixer::tests::event_named("fixture/loop", &[]);
    let project = std::sync::Arc::make_mut(&mut event.fev);
    let e = &mut project.events[0].event;
    e.max_playbacks = 16;
    e.layers.push(fev::Layer {
        flags: 0,
        priority: 0,
        parameter: -1,
        envelopes: vec![],
        instances: vec![fev::Instance {
            definition: 0,
            start: 0.0,
            length: 1.0,
            loop_mode: 0,
            unknown1: 0,
            loop_count: -1,
            unknown2: [0; 4],
            unknown3: [1.0, -1.0, -1.0],
            fade_in_curve: 0,
            fade_out_curve: 0,
        }],
    });
    project.project.definitions.push(fev::SoundDefinition {
        name: "loop".into(),
        template: 0,
        entries: vec![fev::Entry {
            weight: 1,
            sound: fev::Sound::Wave {
                file: "loop.wav".into(),
                bank: "loop".into(),
                sample_index: 0,
                length_ms: 1000,
            },
        }],
    });

    mixer.bank.cache_test_project("fixture", event.fev);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::mixer::{Listener, Mixer, tests::test_mixer};
    use crate::render::vfx::asset::EffectAsset;
    use paragon_core::rendering::visual_effect::phases::{EffectLife, TreeClips};

    fn effect() -> VisualEffect {
        let mut asset = EffectAsset::default();
        asset.row.sound_impact = "fixture/loop".into();
        asset.row.sound_duration = "fixture/loop".into();
        asset.row.sound_cessation = "fixture/loop".into();
        let life = EffectLife::placed(TreeClips::new([false, true, true, true]), default(), true);
        VisualEffect::new(asset.into(), life, Entity::PLACEHOLDER, Entity::PLACEHOLDER)
    }

    fn sounding() -> (App, Entity, VoiceId) {
        let mixer = test_mixer();
        cache_test_sound(&mixer);
        let mut app = App::new();
        app.insert_resource(mixer)
            .insert_resource(State::new(GameMode::Explore))
            .init_resource::<DurationStops>()
            .init_resource::<Listener>()
            .add_systems(PostUpdate, effect_sounds);
        let entity = app.world_mut().spawn(effect()).id();
        app.update();
        assert_eq!(app.world().get::<EffectAudio>(entity).unwrap().seen, None);
        for phase in [Phase::Impact, Phase::Duration] {
            assert_eq!(
                app.world_mut()
                    .get_mut::<VisualEffect>(entity)
                    .unwrap()
                    .life
                    .advance()
                    .to,
                phase
            );
            app.update();
            app.update();
        }
        let audio = app.world().get::<EffectAudio>(entity).unwrap();
        assert_eq!(audio.duration, Some(2), "each phase starts only once");
        (app, entity, 2)
    }

    #[test]
    fn disposal_queues_each_duration_once_even_with_mixer_off() {
        for replace in [false, true] {
            let (mut app, entity, id) = sounding();
            app.world_mut().resource_mut::<Mixer>().off = true;
            if replace {
                app.world_mut().entity_mut(entity).insert(effect());
                assert_eq!(app.world().get::<EffectAudio>(entity).unwrap().seen, None);
            }
            app.world_mut().despawn(entity);
            app.update();
            assert_eq!(app.world().resource::<DurationStops>().0, [id]);
            app.world_mut().resource_mut::<Mixer>().off = false;
            app.update();
            assert!(app.world().resource::<DurationStops>().0.is_empty());
            let mixer = app.world().resource::<Mixer>();
            assert!(mixer.is_stopping(id));
            assert!(mixer.alive(1) && !mixer.is_stopping(1));
        }
    }

    #[test]
    fn loading_observes_the_phase_without_stopping_or_replaying() {
        let (mut app, entity, id) = sounding();
        app.insert_resource(State::new(GameMode::Loading));
        app.world_mut().get_mut::<VisualEffect>(entity).unwrap().life.advance();
        app.update();
        app.insert_resource(State::new(GameMode::Explore));
        app.update();
        assert_eq!(
            app.world().get::<EffectAudio>(entity).unwrap().seen,
            Some(Phase::Cessation)
        );
        assert!(!app.world().resource::<Mixer>().is_stopping(id));
        assert!(!app.world().resource::<Mixer>().alive(3));
        app.world_mut().get_mut::<VisualEffect>(entity).unwrap().life.advance();
        app.update();
        assert!(app.world().resource::<Mixer>().is_stopping(id));
        assert!(app.world().get::<EffectAudio>(entity).unwrap().duration.is_none());
    }

    #[test]
    fn cessation_stops_duration_and_both_one_shots_outlive_the_effect() {
        let (mut app, entity, id) = sounding();
        app.world_mut().get_mut::<VisualEffect>(entity).unwrap().life.advance();
        app.update();
        app.world_mut().despawn(entity);
        assert!(app.world().resource::<DurationStops>().0.is_empty());
        let mixer = app.world().resource::<Mixer>();
        assert!(mixer.is_stopping(id));
        for one_shot in [1, 3] {
            assert!(mixer.alive(one_shot) && !mixer.is_stopping(one_shot));
        }
    }
}
