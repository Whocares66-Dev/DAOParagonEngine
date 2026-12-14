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
/// event but the conversation and narration voices, which `Load` 0x005BAB98 clears), and the mode is not the party
/// picker's (0x005B724C). `DisableSoundOcclusion` (the manager's +0x55) is not an option of Paragon's, so occlusion is
/// on.
///
/// The ray runs from the sound to the listener, as `Query` is called (0x00A2C852: from = the sound's position).
///
/// The event's audibility (`Event::getInfo`) is FMOD's closed and not reachable: this mixer's is the voice's volume,
/// fade and category gain times its rolloff at the distance times what the occlusion lets through, 0 once it is beyond
/// its reach or fully occluded. That is this mixer's design, not the exe's.
fn occlude(
    time: Res<Time<crate::frame::Frame>>,
    listener: Res<Listener>,
    objects: Res<Objects>,
    models: Query<&ModelState>,
    mode: Res<State<paragon_core::gui::GameMode>>,
    install: Res<Install>,
    volumes: Res<crate::audio::mixer::Volumes>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut mixer: ResMut<Mixer>,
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
    let dt = time.delta_secs();
    let mode = *mode.get();
    mixer.each_spatial(
        &volumes,
        |spec: &Spatial, state: &mut OcclusionState, gain: f32, rng| {
            state.smooth_occlusion(dt);
            let at_start = state.take_start();
            // DisableSoundOcclusion is no option of Paragon's: the manager's switch is on. The voice is spatial.
            if !passes_gates(true, spec.occludable, mode, true) {
                return;
            }
            let offset = spec.offset(&listener);
            let inputs = TestInputs {
                start_distance: offset.length(),
                max: spec.max,
                audibility: crate::audio::mixer::audibility(spec, &listener, gain, state.applied()),
                occlusion: state.applied(),
                ray_length: spec.at.distance(listener.at),
                // `rand() % 100` (0x005B7378, 0x005B737D), the draw spread over 0 to the modulus.
                roll: (rng.next_f32() * ROLL_MODULUS as f32) as i32,
            };
            let direct = match state.test_occlusion(at_start, &inputs) {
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
