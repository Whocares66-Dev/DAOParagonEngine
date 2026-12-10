//! Bevy scheduling, game-mode hooks, and the mixer frame update.

use super::bus::reverb_buses;
use super::limits::LimitScratch;
use super::spatial::place_listener;
use super::voice::State;
use super::{Clip, Listener, Mixer, VoiceId, Volumes};
use crate::audio::audio_device::AddDeviceAudio;
use crate::audio::reverb::ReverbPresets;
use bevy::prelude::*;
use bevy::tasks::{block_on, futures_lite::future};
use paragon_core::audio::voice;
use paragon_core::gui::GameMode;
use std::collections::HashSet;

pub struct MixerPlugin;

/// The picker's enter and leave on the categories ([`picker_categories`]), in `StateTransition` after the mode's enter
/// hooks, as the switch is published (crate::modes).
pub(super) fn add_mode_hooks(app: &mut App) {
    app.add_systems(
        StateTransition,
        picker_categories
            .in_set(bevy::state::state::StateTransitionSystems::EnterSchedules)
            .after(EnterSchedules::<GameMode>::default()),
    );
}

impl Plugin for MixerPlugin {
    fn build(&self, app: &mut App) {
        add_mode_hooks(app);
        app.add_device_audio::<Clip>()
            .init_resource::<Listener>()
            .insert_resource(Volumes::from_options(&crate::ui::options::load()))
            .init_resource::<ReverbPresets>()
            .add_systems(PreUpdate, track_mode)
            .add_systems(
                PostUpdate,
                (
                    place_listener,
                    crate::audio::ambience::listener_reverb,
                    drive.in_set(DriveSet),
                    reverb_buses,
                )
                    .chain()
                    // The listener takes the camera's and the controlled creature's places once the frame's transforms
                    // are propagated: where this frame is drawn from, not a frame behind, nor the origin for a creature
                    // drawn this frame (crate::transforms). Nothing before the propagation reads what the mixer does.
                    .after(TransformSystems::Propagate),
            );
    }
}

/// The manager's mode (+0x5C) for the frame: what `SoundManager::Update` 0x005BD880 is given. One of the two callers of
/// `SetCategoryPaused` outside the sound events is taken from the frame's facts too: `CClientExoApp::SetPaused`
/// (0x005D6740) as the game's pause flag changes, with the mode it is then in (its duck too:
/// `paragon_core::audio::ducking::Ducking::set_paused`). The other is the switch's ([`picker_categories`]).
pub(super) fn track_mode(
    controller: Option<Res<paragon_core::game_modes::game_mode_controller::GameModeController>>,
    clock: Option<Res<paragon_core::world::state::timer::WorldClock>>,
    mut mixer: ResMut<Mixer>,
    ducking: Option<ResMut<crate::audio::ducking::Ducking>>,
) {
    let (Some(controller), Some(clock)) = (controller, clock) else {
        return;
    };
    let mode = controller.mode();
    if mixer.mode != mode {
        mixer.mode = mode;
    }
    if let Some((categories, paused)) = ducking.and_then(|mut d| d.0.set_paused(clock.paused(), mode)) {
        for category in categories {
            mixer.set_category_paused(category, paused);
        }
    }
}

/// `GameModePartyPicker::Enter` and `Leave` (0x0076CF40, 0x0076BEC0) on the categories, for each switch as it is
/// published (crate::modes): the picker's enter holds them and its leave lets them go
/// (`paragon_core::audio::categories::party_picker_categories`).
fn picker_categories(mut switches: MessageReader<StateTransitionEvent<GameMode>>, mut mixer: ResMut<Mixer>) {
    for switch in switches.read() {
        let (Some(left), Some(entered)) = (switch.exited, switch.entered) else {
            continue;
        };
        if let Some((categories, paused)) = paragon_core::audio::categories::party_picker_categories(left, entered) {
            for category in categories {
                mixer.set_category_paused(category, paused);
            }
        }
    }
}

/// The system that sets every voice's gain for the frame, which the occlusion's pass runs before.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct DriveSet;

#[derive(Default)]
pub(super) struct DriveScratch {
    ended: Vec<VoiceId>,
    ambient_vo: HashSet<VoiceId>,
    limits: LimitScratch,
}

/// Polls the loads, starts what has loaded, and sets every voice's gain for the frame.
///
/// It is the mixer's share of `SoundManager::Update` (0x005BD880), whose walk over the manager's instances (+0xAC) is,
/// per instance: the cutscene's wider reach undone once the mode is neither 4 nor 5 ([`Mixer::restore_scales`],
/// 0x005BD970); for one that plays (`IsPlaying(1)`, 0x005BD9DD) the ambient VO count (the end of this system,
/// [`voice::update_ambient_vo_count`]) and its volume and pitch set again from its category's and its own
/// (`ApplyVolumeAndPitch` 0x005B6630, the gains computed here each frame); for one that does not, `OnStop` (0x005BDA0C,
/// [`Mixer::end_voice`], as the voice ends). The rest of the function is other systems': the mode ([`track_mode`]), the
/// ducks (ducking.rs, 0x005BD8DE), the occlusion (occlusion.rs: the cache's reset 0x005BD8E9, `SmoothOcclusion`
/// 0x005BD952, `TestOcclusion` 0x005BDBEB), the playback limits (0x005BDC26), the emitters' places handed to their
/// sounds (creature_sound.rs, 0x005BDC7B) and the music's controller (music.rs, 0x005BDC98).
///
/// A voice still loading is counted as playing: the exe's start is FMOD's own and answers `IsPlaying` at once
/// (`Start` 0x005BAEB9 asks it), the load's delay is this mixer's.
///
/// Left:
/// - The `cutscene` parameter set back to 0.0 with the reach (`SetParameter`, 0x005BD993..0x005BD9BB), and the stop of
///   an instance the manager owns (+0xBE, set by `PinProject` 0x005BAF30) once it has played 3 s past the end of its
///   `time` parameter's range (+0x20, `Resolve` 0x005BAA4A; the range's end is the info's +0xC, `getRange` at
///   0x005BF7E4; 0x005BDB2F..0x005BDB6A). Both act on a parameter FMOD moves while the event plays; this mixer picks an
///   event's parts from its parameters once, at its start, runs no `time`, and a voice ends with its wave.
/// - The owned instance's deletion (0x005BDA13..0x005BDB23): one that no longer plays is deleted once it has played and
///   been started (+0xC and +0x8 at 0 or more), or 2 s after a start that never played (0x00AE1998), unless its `time`
///   has not run out, a duck of its is not done (state 4) or it still holds a paused category. A voice here is its
///   instance and is let go as it ends, for every owner; what the exe keeps the object for is not heard (the ducks hold
///   and release after it, ducking.rs), and the 2 s are FMOD's load, which this mixer's own stands for.
/// - The backend's own update (the manager's +0x90, slot +0xC, 0x005BDCB3): FMOD's.
pub(super) fn drive(
    time: Res<Time<crate::frame::Frame>>,
    listener: Res<Listener>,
    volumes: Res<Volumes>,
    reverb: Option<Res<crate::audio::ambience::ListenerReverbState>>,
    mut mixer: ResMut<Mixer>,
    mut commands: Commands,
    mut clips: ResMut<Assets<Clip>>,
    mut scratch: Local<DriveScratch>,
) {
    let _phase = paragon_assets::profile::phase("sys mixer::drive");
    if mixer.voices.is_empty() {
        if !mixer.off && mixer.ambient_vo != 0 {
            mixer.ambient_vo = 0;
        }
        return;
    }
    let dt = time.delta_secs();
    let groups = reverb.as_deref().map(|r| &r.groups);
    let DriveScratch {
        ended,
        ambient_vo,
        limits,
    } = &mut *scratch;
    mixer.restore_scales();
    let Mixer {
        voices,
        ducks,
        category_volumes,
        paused_categories,
        buses,
        ..
    } = &mut *mixer;
    for (&id, entry) in voices.iter_mut() {
        if let State::Loading(task) = &mut entry.state {
            let Some(done) = block_on(future::poll_once(task)) else {
                continue;
            };
            if !entry.finish_loading(done, buses, &mut commands, &mut clips) {
                ended.push(id);
                continue;
            }
        }
        if let Some(entity) = entry.step_live(
            dt,
            &listener,
            &volumes,
            ducks,
            category_volumes,
            paused_categories,
            groups,
        ) {
            commands.entity(entity).try_despawn();
            ended.push(id);
        }
    }
    for id in ended.drain(..) {
        mixer.end_voice(id);
    }
    mixer.update_playback_limits(listener.at, limits);
    // The manager's recount of the ambient VO instances (0x005BD8EE..0x005BDBC1), for the next frame's starts. Without
    // a backend (the `JZ` at 0x005BD8CB; here the mixer off) the count is left as it was.
    if mixer.off {
        return;
    }
    ambient_vo.clear();
    ambient_vo.extend(mixer.voices.values().filter_map(|e| {
        voice::AMBIENT_VO
            .iter()
            .any(|category| category.eq_ignore_ascii_case(&e.spec.category))
            .then_some(e.instance)
    }));
    mixer.ambient_vo = ambient_vo.len();
}
