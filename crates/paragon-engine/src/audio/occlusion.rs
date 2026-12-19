//! A sound behind geometry (#371; DAOLib dev/AUDIO.md, Q5 "Occlusion", the manager's 0x005B7220 and 0x005B6EB0, and
//! `SoundOcclusionCache::Query` 0x00A2C700).
//!
//! FMOD's geometry is not used: the engine casts a ray from the listener to the event itself (`World::CollectRayHits`
//! 0x00648BD0 under mask 0x1024, every shape met) and folds the shapes' factors into a direct occlusion in 0 to 1,
//! which it smooths at 1.2 per second and hands to FMOD (`Event::set3DOcclusion`). The reverb occlusion it also hands
//! is never written, so it is always 0.
//!
//! FMOD turns the direct occlusion into a dry gain and, as the event system is started with software occlusion
//! (`EventSystem::init` flags 0x88 at 0x005C54B0; 0x08 read as `FMOD_INIT_SOFTWARE_OCCLUSION` from FMOD Ex's header by
//! memory), a low-pass. The exact FMOD curves are closed: this mixer applies dry gain `1 - occlusion` together with a
//! dry-only exponential one-pole low-pass (`paragon_core::audio::voice::occlusion_lowpass_hz`, combined with gentle
//! distance air absorption `air_absorption_lowpass_hz`) after the wet reverb send, so direct sound behind walls is
//! muffled while reverb wet sends bleed around rooms un-occluded (`set3DOcclusion(direct, 0)`).
//!
//! The query's cache of eight rays is not kept: the sound manager's update empties it each pass (`Invalidate`
//! 0x00A2C560), so it only spares casting a ray already cast in the pass, and the answer is the same (a `left` row of
//! dev/ledger_notes.csv, 0x00A2C7A4).

use crate::audio::mixer::{Listener, Mixer, Spatial};
use crate::vector::ToCore;
use crate::world::level::Install;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::audio::occlusion::Occluder;
use paragon_core::audio::occlusion::OcclusionState;
use paragon_core::audio::occlusion::ROLL_MODULUS;
use paragon_core::audio::occlusion::TestInputs;
use paragon_core::audio::occlusion::Verdict;
use paragon_core::audio::occlusion::direct_occlusion;
use paragon_core::audio::occlusion::occluder_reach;
use paragon_core::audio::occlusion::occlusion_passes_gates as passes_gates;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object_table::Objects;
use paragon_data::tables::Tables;

pub(crate) fn register(app: &mut App) {
    app.add_systems(
        PostUpdate,
        occlude
            .after(crate::camera::CameraFadeSystems)
            .after(crate::audio::effect_sounds::effect_sounds)
            .before(crate::audio::mixer::DriveSet),
    );
}

/// A placeable's `OcclusionFactor`, none for an appearance without the column.
fn placeable_factor(install: &paragon_assets::Index, factors: &mut HashMap<i32, f32>, appearance: i32) -> f32 {
    *factors.entry(appearance).or_insert_with(|| {
        paragon_data::placeable_types::cell(install, appearance, "OcclusionFactor")
            .and_then(|c| c.number())
            .map_or(0.0, |f| f as f32)
    })
}

/// A surface's `LowOcclusionFactor` (`sound_geometry_mat_types`, table 156, hash 0xAE2B65F5), none where its row is not
/// read.
fn surface_factor(install: &paragon_assets::Index, rows: &mut HashMap<i32, Option<f32>>, row: i32) -> Option<f32> {
    *rows.entry(row).or_insert_with(|| {
        install
            .table_number("sound_geometry_mat_types.gda", row, "LowOcclusionFactor")
            .ok()
            .map(|f| f as f32)
    })
}

/// Tests every occludable sound against the listener and moves its occlusion (the manager's per-frame pass, 0x005BD880:
/// each live instance is smoothed, 0x005B6EB0, then tested, 0x005B7220).
///
/// A sound is tested when its voice is spatial and its event says `Occludable` (a sound object's field; every other
/// event but the conversation and narration voices, which `Load` 0x005BAB98 clears), the mode is not the party
/// picker's (0x005B724C), and `SoundManager::occlusionEnabled` (+0x55, from `!DebugOptions.DisableSoundOcclusion`) is
/// enabled. Instances that are not playing past their start test (`!IsPlaying(1)` at 0x005BD9DD: still loading,
/// paused, category-held, or playback-limited) skip `TestOcclusion(false)` and re-arm `occlusionSnap` (0x005BD9EC).
///
/// The ray runs from the sound to the listener, as `Query` is called (0x00A2C852: from = the sound's position).
///
/// The event's audibility (`Event::getInfo`) is FMOD's closed and not reachable: this mixer's is the voice's volume,
/// fade and category gain times its rolloff at the distance times what the occlusion lets through, 0 once it is beyond
/// its reach or fully occluded. That is this mixer's design, not the exe's.
pub(crate) fn occlude(
    (time, sound_dt): (
        Res<Time<crate::frame::Frame>>,
        Option<Res<crate::audio::mixer::SoundFrameDt>>,
    ),
    listener: Res<Listener>,
    objects: Res<Objects>,
    models: Query<&ModelState>,
    mode: Res<State<paragon_core::gui::GameMode>>,
    install: Res<Install>,
    volumes: Res<crate::audio::mixer::Volumes>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut mixer: ResMut<Mixer>,
    mut random: ResMut<paragon_core::random::Randoms>,
    mut factors: Local<HashMap<i32, f32>>,
    mut surfaces: Local<HashMap<i32, Option<f32>>>,
    mut last_install: Local<Option<(usize, u64)>>,
) {
    let _phase = paragon_assets::profile::phase("sys occlusion::occlude");
    let current_install = (
        std::sync::Arc::as_ptr(&install.0) as usize,
        install.0.overlay_generation(),
    );
    if last_install.replace(current_install) != Some(current_install) {
        factors.clear();
        surfaces.clear();
    }
    if !listener.placed {
        return;
    }
    let dt = crate::audio::mixer::SoundFrameDt::delta_secs(sound_dt.as_deref(), &time);
    let mode = *mode.get();
    let occlusion_enabled = mixer.occlusion_enabled;
    mixer.each_spatial_occlusion(
        &volumes,
        |spec: &Spatial, state: &mut OcclusionState, gain: f32, playing: bool| {
            state.smooth_occlusion(dt);
            let at_start = state.take_start();
            if !at_start && !playing {
                state.arm_snap();
                return;
            }
            if !passes_gates(occlusion_enabled, spec.occludable, mode, true) {
                return;
            }
            let offset = spec.offset(&listener);
            let inputs = TestInputs {
                start_distance: offset.length(),
                max: spec.max,
                audibility: crate::audio::mixer::audibility(spec, &listener, gain, state.applied()),
                occlusion: state.applied(),
                ray_length: spec.at.distance(listener.at),
            };
            // `rand() % 100` (0x005B7378, 0x005B737D), the C runtime's stream, drawn only past the other gates.
            let roll = || (random.crt_rand() % ROLL_MODULUS as u32) as i32;
            let direct = match state.test_occlusion(at_start, &inputs, roll) {
                Verdict::Return => return,
                Verdict::Clear => 0.0,
                Verdict::Query => {
                    // `Query` casts from the sound to the listener (0x00A2C852: `World::CollectRayHits` from its first
                    // argument, the sound's position, to its second, the listener's, as 0x005B7220 passes them).
                    let hits = ground
                        .as_deref()
                        .map_or_else(Vec::new, |g| g.sound_ray(spec.at.to_array(), listener.at.to_array()));
                    let kinds: Vec<Occluder> = hits
                        .iter()
                        .map(|(hit, owner)| match hit.bits0 {
                            b if b & 0x4 != 0 => Occluder::Placeable(
                                owner
                                    .and_then(|id| models.get(objects.entity(id)?).ok())
                                    .map_or(0.0, |o| placeable_factor(&install.0, &mut factors, o.appearance)),
                            ),
                            b if b & 0x1000 != 0 => Occluder::Tree { angle: hit.edge_angle },
                            b if b & 0x20 != 0 => Occluder::Static {
                                reach: occluder_reach(Vec3::from_array(hit.point).core()),
                                angle: hit.edge_angle,
                                low: surface_factor(&install.0, &mut surfaces, hit.sound),
                            },
                            _ => Occluder::Other,
                        })
                        .collect();
                    direct_occlusion(&kinds)
                }
            };
            state.store(direct);
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::mixer::{EventOwner, Volumes, tests::test_mixer};
    use paragon_core::audio::event::MODE_3D;
    use paragon_core::gui::GameMode;
    use paragon_core::random::Randoms;
    use std::sync::Arc;

    fn layered_event(distance: f32) -> App {
        let mut mixer = test_mixer();
        crate::audio::mixer::tests::cache_test_sound(&mixer);
        let mut project = mixer.bank.project("fixture").unwrap();
        let event = &mut Arc::make_mut(&mut project).events[0].event;
        event.mode = MODE_3D;
        event.max_distance = 10.0;
        event.layers.push(event.layers[0].clone());
        mixer.bank.cache_test_project("fixture", project);
        let listener = Listener {
            placed: true,
            ..default()
        };
        let voices = crate::audio::creature_sound::start_event(
            &mut mixer,
            &listener,
            crate::audio::creature_sound::StartEvent {
                path: "fixture/loop",
                at: Vec3::X * distance,
                attenuated: true,
                keep: true,
                owner: EventOwner::Manager,
                cutscene_scale: false,
                values: &[],
                what: "test",
            },
        );
        assert_eq!(voices.len(), 2);
        let index = paragon_assets::Index::build(&std::env::temp_dir().join("paragon-occlusion"), None, None).unwrap();
        let mut app = App::new();
        app.insert_resource(Install(Arc::new(index)))
            .insert_resource(mixer)
            .insert_resource(listener)
            .insert_resource(State::new(GameMode::Explore))
            .init_resource::<Time<crate::frame::Frame>>()
            .init_resource::<Objects>()
            .init_resource::<Volumes>()
            .init_resource::<Randoms>()
            .add_systems(PostUpdate, occlude);
        app
    }

    // GetEventProperties 0x005BE8E0 and Resolve 0x005BA530 retain the maximum for every rolloff.
    // TestOcclusion 0x005B7220 skips the initial ray past 1.25 times that maximum.
    #[test]
    fn log_event_uses_authored_occlusion_max() {
        let mut app = layered_event(15.0);
        app.update();
        assert_eq!(*app.world().resource::<Randoms>(), Randoms::default());
        let listener = *app.world().resource::<Listener>();
        let mut maxima = vec![];
        app.world_mut()
            .resource_mut::<Mixer>()
            .each_spatial(&Volumes::default(), |s, _, _| {
                assert!(crate::audio::mixer::audibility(s, &listener, 1.0, 0.0) > 0.0);
                maxima.push(s.max);
            });
        assert_eq!(maxima, [10.0]);
    }

    // TestOcclusion 0x005B7220 draws rand() only for a nontrivial ray, once per instance (0x005BD880).
    #[test]
    fn layered_event_draws_once_after_the_ray_length_gate() {
        for distance in [0.0, 12.5] {
            let mut app = layered_event(distance);
            let mut expected = Randoms::default();
            if distance == 12.5 {
                expected.crt_rand();
            }
            let mut wave_rng = app.world().resource::<Mixer>().rng.clone();
            app.update();
            assert_eq!(*app.world().resource::<Randoms>(), expected);
            assert_eq!(
                app.world_mut().resource_mut::<Mixer>().rng.next_f32(),
                wave_rng.next_f32()
            );
        }
    }

    // SoundManager::Update (0x005BD880): voices still loading after frame 1 skip TestOcclusion(false) and re-arm
    // occlusionSnap; DebugOptions.DisableSoundOcclusion (0x00404260) disables the occlusion pass altogether.
    #[test]
    fn occlude_skips_non_playing_past_start_and_respects_disable_flag() {
        let mut app = layered_event(5.0);
        // Frame 1 runs the start test (`at_start == true`) and draws once.
        app.update();
        let after_first = *app.world().resource::<Randoms>();
        assert_ne!(after_first, Randoms::default());
        // Frame 2: voice is still loading (`!playing`, `!at_start`), so TestOcclusion(false) is skipped and snap is
        // re-armed without advancing the CRT stream.
        app.update();
        assert_eq!(*app.world().resource::<Randoms>(), after_first);
        // Verify snap was re-armed: storing a value applies immediately.
        app.world_mut()
            .resource_mut::<Mixer>()
            .each_spatial(&Volumes::default(), |_, state, _| {
                state.store(0.6);
                assert_eq!(state.applied(), 0.6);
            });

        // With `occlusion_enabled == false`, even frame 1 skips TestOcclusion without drawing RNG.
        let mut disabled = layered_event(5.0);
        disabled.world_mut().resource_mut::<Mixer>().occlusion_enabled = false;
        disabled.update();
        assert_eq!(*disabled.world().resource::<Randoms>(), Randoms::default());
    }
}
