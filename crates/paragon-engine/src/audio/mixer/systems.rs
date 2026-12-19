//! Bevy scheduling, game-mode hooks, and the mixer frame update.

use super::bus::reverb_buses;
use super::limits::LimitScratch;
use super::spatial::place_listener;
use super::voice::{State, Step};
use super::{Clip, Listener, Mixer, VoiceId, Volumes};
use crate::audio::audio_device::AddDeviceAudio;
use crate::audio::reverb::ReverbPresets;
use bevy::prelude::*;
use bevy::tasks::{block_on, futures_lite::future};
use paragon_core::audio::voice;
use paragon_core::gui::GameMode;
use std::collections::BTreeMap;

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

/// Pre-`FrameStep` frame delta shared across all `SoundManager::Update` (0x005BD880) counterparts (`duck`,
/// `drive_music`, `occlude`, `listener_reverb`, `drive`), so audio systems split across `Update` and `PostUpdate`
/// advance by the identical `FrameUpdate` delta.
#[derive(Resource, Default, Clone, Copy, Debug)]
pub(crate) struct SoundFrameDt(pub(super) Option<f32>);

impl SoundFrameDt {
    /// Returns the snapshotted pre-`FrameStep` delta when available, falling back to `time.delta_secs()` in
    /// standalone tests where `ModeUpdateSet` has not run.
    pub(crate) fn delta_secs(dt: Option<&Self>, time: &Time<crate::frame::Frame>) -> f32 {
        dt.and_then(|s| s.0).unwrap_or_else(|| time.delta_secs())
    }
}

fn snapshot_sound_dt(time: Res<Time<crate::frame::Frame>>, mut dt: ResMut<SoundFrameDt>) {
    dt.0 = Some(time.delta_secs());
}

pub(crate) fn register(app: &mut App) {
    add_mode_hooks(app);
    let options =
        crate::ui::options::load_from(crate::settings::Settings::in_world(app.world()).options_file.as_deref());
    // `EclipseGame::InitializeSound` (0x00404260) gives the options to `SoundManager` once, at the start.
    if let Some(mut mixer) = app.world_mut().get_resource_mut::<Mixer>() {
        mixer.force_stereo = options.number("AudioOptions.UseStereoSound") != 0.0;
        mixer.occlusion_enabled = options.number("DebugOptions.DisableSoundOcclusion") == 0.0;
    }
    app.add_device_audio::<Clip>()
        .init_resource::<Listener>()
        .init_resource::<SoundFrameDt>()
        .insert_resource(Volumes::from_options(&options))
        .init_resource::<ReverbPresets>()
        .add_observer(pause_audio)
        // Sample the accepted pause and published switch before the sound systems following WorldPassSet.
        .add_systems(
            Update,
            (
                track_mode
                    .after(crate::scripting::world_pass::world_frame)
                    .in_set(crate::frame::WorldPassSet),
                // Before `duck`, the first of the manager's parts to read it (the music's follow `duck`), so each reads
                // this frame's delta and none the last frame's.
                snapshot_sound_dt
                    .in_set(crate::frame::ModeUpdateSet)
                    .before(crate::audio::ducking::duck),
            ),
        )
        // `UpdateSoundListener` (0x005D6610) at the head of `FrameUpdate` (0x005D7560), before the controller's update
        // (the switch, the client pass, World_Update): the camera and the controlled creature where the last frame
        // left them.
        .add_systems(
            Update,
            place_listener
                .after(crate::frame::InputDispatchSet)
                .before(crate::frame::WorldPassSet),
        )
        .add_systems(
            PostUpdate,
            (
                crate::audio::ambience::listener_reverb,
                drive.in_set(DriveSet),
                reverb_buses,
            )
                .chain()
                .after(TransformSystems::Propagate)
                .before(crate::audio::audio_device::PlaySet),
        );
}

/// The manager's mode (+0x5C) for the frame: what `SoundManager::Update` 0x005BD880 is given.
pub(super) fn track_mode(
    controller: Option<Res<paragon_core::game_modes::game_mode_controller::GameModeController>>,
    mut mixer: ResMut<Mixer>,
) {
    if let Some(mode) = controller.map(|c| c.mode())
        && mixer.mode != mode
    {
        mixer.mode = mode;
    }
}

/// One of the two callers of `SetCategoryPaused` outside the sound events, `CClientExoApp::SetPaused` (0x005D6740), at
/// each change it makes, inside the call, with the mode it is made in: its duck's play or stop carried out on the
/// manager ([`crate::audio::ducking::carry_out`]) and the speech categories held or let go
/// (`paragon_core::audio::ducking::Ducking::pause_changed`). The other is the switch's ([`picker_categories`]).
pub(crate) fn pause_audio(
    change: On<paragon_core::world::state::timer::PauseChanged>,
    mixer: Option<ResMut<Mixer>>,
    (ducking, listener): (Option<ResMut<crate::audio::ducking::Ducking>>, Option<Res<Listener>>),
) {
    let (Some(mut mixer), Some(mut ducking), Some(listener)) = (mixer, ducking, listener) else {
        return;
    };
    let (sound, categories) = ducking.0.pause_changed(change.paused, change.mode);
    if let Some(sound) = sound {
        crate::audio::ducking::carry_out(&mut mixer, &listener, sound);
    }
    if let Some((categories, paused)) = categories {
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
    limits: LimitScratch,
    channels: Vec<paragon_core::audio::mixer::Channel>,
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
/// IsPlaying(true) (0x005C0590) requires active channels. A pending decode has none.
///
pub(super) fn drive(
    (time, sound_dt): (Res<Time<crate::frame::Frame>>, Option<Res<SoundFrameDt>>),
    listener: Res<Listener>,
    volumes: Res<Volumes>,
    reverb: Option<Res<crate::audio::ambience::ListenerReverbState>>,
    output: Option<Res<crate::audio::audio_device::AudioOutput>>,
    sinks: Query<&bevy::audio::AudioSink>,
    mut mixer: ResMut<Mixer>,
    mut commands: Commands,
    mut clips: ResMut<Assets<Clip>>,
    mut scratch: Local<DriveScratch>,
) {
    let _phase = paragon_assets::profile::phase("sys mixer::drive");
    if mixer.voices.is_empty() && mixer.timelines.is_empty() {
        if !mixer.off && mixer.ambient_vo != 0 {
            mixer.ambient_vo = 0;
        }
        return;
    }
    let dt = SoundFrameDt::delta_secs(sound_dt.as_deref(), &time);
    let groups = reverb.as_deref().map(|r| &r.groups);
    // The layout a voice started now plays out in (`CContentRenderer_FMOD::Init` 0x005C54B0's speaker mode).
    let speakers = voice::speaker_mode(
        output.map_or(2, |o| o.channels()),
        mixer.force_stereo,
        mixer.settings.limit_surround_51,
    );
    let DriveScratch {
        ended,
        limits,
        channels,
    } = &mut *scratch;
    channels.clear();
    mixer.restore_scales();
    mixer.step_events(dt, &listener, ended);
    for id in ended.drain(..) {
        mixer.end_voice(id);
    }
    let Mixer {
        voices,
        instances,
        ducks,
        pitches,
        category_volumes,
        paused_categories,
        categories,
        buses,
        settings,
        ..
    } = &mut *mixer;
    let frame = super::voice::CategoryFrame {
        ducks,
        pitches,
        volumes: category_volumes,
        paused: paused_categories,
        tree: categories,
    };
    // The instances are given at each call: the audibility pass below writes them between the two uses.
    let occlusion = |instances: &BTreeMap<VoiceId, super::events::Instance>, e: &super::voice::Entry| {
        if e.spec.spatial.is_some() {
            instances.get(&e.instance).map_or(0.0, |i| i.occlusion.applied())
        } else {
            0.0
        }
    };
    for (&id, entry) in voices.iter_mut() {
        if matches!(entry.state, State::Dormant) {
            continue;
        }
        let mut step_dt = dt;
        if let State::Loading(task) = &mut entry.state {
            let Some(done) = block_on(future::poll_once(task)) else {
                continue;
            };
            if !entry.finish_loading(done, buses, speakers, &mut commands, &mut clips) {
                ended.push(id);
                continue;
            }
            // Apply initial gain, pause, and routing on the spawn frame without advancing `age` or expiring short
            // sounds before the backend plays them.
            step_dt = 0.0;
        }
        let sink_empty = match &entry.state {
            State::Live(live) => sinks.get(live.entity).ok().map(bevy::audio::AudioSink::empty),
            State::Dormant | State::Loading(_) => None,
        };
        match entry.step_live(
            id,
            step_dt,
            occlusion(instances, entry),
            &listener,
            &volumes,
            &frame,
            sink_empty,
        ) {
            Step::Dormant => {}
            Step::Ended(entity) => {
                commands.entity(entity).try_despawn();
                ended.push(id);
            }
            Step::Playing(channel) => channels.push(channel),
        }
    }
    // Track per-instance live audibility for native FMOD `max_playbacks` stealing (`StealQuietest` /
    // `JustFailIfQuietest`). Only update instances that have at least one live channel this frame so newly
    // loading instances retain their start-time estimated audibility. `voices` is a `BTreeMap` and `play_fev`
    // reserves an event's layers consecutively, so `channels` is grouped contiguously by `entry.instance`.
    let mut prev_inst = None;
    for channel in &*channels {
        let inst_id = voices[&channel.id].instance;
        if let Some(inst) = instances.get_mut(&inst_id) {
            inst.last_audibility = if prev_inst == Some(inst_id) {
                inst.last_audibility.max(channel.audibility)
            } else {
                prev_inst = Some(inst_id);
                channel.audibility
            };
        }
    }
    let (mixed, silent, stolen) = settings.channels(channels);
    for channel in mixed {
        let entry = &voices[&channel.id];
        entry.mix(channel.gain, occlusion(instances, entry), &listener, groups);
    }
    for channel in silent {
        if let State::Live(live) = &voices[&channel.id].state {
            live.controls.set_virtual(true);
        }
    }
    // End stolen waves through the ordinary completion path so multi-part events retain their other layers.
    for channel in stolen {
        if let State::Live(live) = &voices[&channel.id].state {
            commands.entity(live.entity).try_despawn();
            ended.push(channel.id);
        }
    }
    for id in ended.drain(..) {
        let instance = mixer.voices[&id].instance;
        if mixer.timelines.contains_key(&instance) {
            mixer.voices.get_mut(&id).unwrap().state = State::Dormant;
        } else {
            mixer.end_voice(id);
        }
    }
    mixer.update_playback_limits(listener.at, limits);
    // The manager's recount of the ambient VO instances (0x005BD8EE..0x005BDBC1), for the next frame's starts. Without
    // a backend (the `JZ` at 0x005BD8CB; here the mixer off) the count is left as it was.
    if mixer.off {
        return;
    }
    // BTreeMap walks the IDs in reservation order. play_fev reserves each event's layers together.
    mixer.ambient_vo = voice::update_ambient_vo_count(
        mixer
            .voices
            .values()
            .filter_map(|e| matches!(e.state, State::Live(_)).then_some((e.spec.category.as_str(), e.instance))),
    );
}
