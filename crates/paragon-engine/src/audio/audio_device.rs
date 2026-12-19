//! The audio output, kept alive across device changes (#221).
//!
//! Bevy's `AudioPlugin` opens the default output once and keeps the stream in a private resource; when
//! the device goes (a headset unplugged, a remote desktop session ending, the machine waking) rodio only
//! logs "audio stream error" and the stream stays dead for the rest of the run, every sound after it silent.
//! This plugin takes the plugin's place (main.rs disables Bevy's): it plays the queued [`AudioPlayer`]s as
//! Bevy's `play_queued_audio_system` and `cleanup_finished_audio` do (bevy_audio 0.20, audio_output.rs; MIT or
//! Apache-2.0, the non-spatial part only, Paragon's spatial sound being its own mixer's), and when the stream's
//! error callback reports the device gone it drops the stream, reopens the default output (retrying every
//! couple of seconds while there is none) and drops every [`AudioSink`], which Bevy's own contract plays again
//! from the start on the new stream: the music, the ambience and a voice restart, the game goes on.

use bevy::audio::{
    AudioPlayer, AudioSink, AudioSinkPlayback, Decodable, GlobalVolume, PlaybackMode, PlaybackSettings, Source,
};
use bevy::prelude::*;
use rodio::cpal::StreamError;
use rodio::{DeviceSinkBuilder, MixerDeviceSink, Player};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Seconds between attempts to open an output while there is none.
const RETRY: f32 = 2.0;

/// Marks a one-shot sound's entity to be despawned when it ends.
#[derive(Component)]
struct DespawnWhenDone;

/// Marks a one-shot sound's entity to lose its audio components when it ends.
#[derive(Component)]
struct RemoveWhenDone;

/// The open output, and whether its stream has said the device is gone.
#[derive(Resource)]
pub struct AudioOutput {
    stream: Option<MixerDeviceSink>,
    lost: Arc<AtomicBool>,
    /// Real seconds until the next attempt to open an output, when there is none.
    wait: f32,
}

impl Default for AudioOutput {
    fn default() -> Self {
        let lost = Arc::new(AtomicBool::new(false));
        let stream = open(&lost);
        Self {
            stream,
            lost,
            wait: RETRY,
        }
    }
}

impl AudioOutput {
    /// The open output's channels (2 while there is none).
    pub fn channels(&self) -> u16 {
        self.stream.as_ref().map_or(2, |s| s.config().channel_count().get())
    }

    /// Whether an audio output stream is currently open and able to consume queued sounds.
    pub fn available(&self) -> bool {
        self.stream.is_some()
    }

    /// An offline output with no hardware audio stream, for deterministic unit tests.
    #[cfg(test)]
    pub(crate) fn headless() -> Self {
        Self {
            stream: None,
            lost: Arc::new(AtomicBool::new(false)),
            wait: 100.0,
        }
    }

    /// Reports the device gone, as the stream's error callback does.
    #[cfg(test)]
    fn report_lost(&self) {
        self.lost.store(true, Ordering::Relaxed);
    }
}

fn open(lost: &Arc<AtomicBool>) -> Option<MixerDeviceSink> {
    let flag = lost.clone();
    let callback = move |err: StreamError| match err {
        StreamError::DeviceNotAvailable | StreamError::StreamInvalidated => {
            warn!("audio stream error: {err}; the output will be reopened");
            flag.store(true, Ordering::Relaxed);
        }
        // A glitch, not a loss.
        _ => debug!("audio stream error: {err}"),
    };
    match DeviceSinkBuilder::from_default_device()
        .map(|b| b.with_error_callback(callback))
        .and_then(|b| b.open_sink_or_fallback())
    {
        Ok(mut sink) => {
            sink.log_on_drop(false);
            Some(sink)
        }
        Err(err) => {
            warn!("no audio device found: {err}");
            None
        }
    }
}

/// Drops a lost stream and its sinks, clears any buffered reverb ring audio so stale pre-loss sound never replays on
/// reconnect, and lets each sound (including the reverb output buses) start cleanly on the stream [`reopen_output`]
/// opens next.
fn drop_lost_output(
    mut output: ResMut<AudioOutput>,
    mixer: Option<Res<crate::audio::mixer::Mixer>>,
    sinks: Query<Entity, With<AudioSink>>,
    mut commands: Commands,
) {
    if output.lost.swap(false, Ordering::Relaxed) {
        info!("audio device lost: reopening the default output");
        output.stream = None;
        output.wait = 0.0;
        if let Some(mixer) = mixer {
            mixer.buses.clear_rings();
        }
        for entity in &sinks {
            commands.entity(entity).remove::<AudioSink>();
        }
    }
}

/// Opens the default output again when there is none and it is time.
fn reopen_output(mut output: ResMut<AudioOutput>, time: Res<Time<Real>>) {
    if output.stream.is_some() {
        return;
    }
    output.wait -= time.delta_secs();
    if output.wait > 0.0 {
        return;
    }
    output.wait = RETRY;
    let lost = output.lost.clone();
    output.stream = open(&lost);
    if output.stream.is_some() {
        info!("audio output reopened");
    }
}

/// Configures a fresh rodio [`Player`] before appending audio so a sound started while muted or unfocused
/// never leaks audible samples to the audio thread before [`apply_focus`] sees its [`AudioSink`].
fn configure_player(player: &Player, settings: &PlaybackSettings, global_volume: GlobalVolume, active: bool) {
    let muted = silenced(settings.muted, active);
    let volume = settings.volume * global_volume.volume;
    player.set_speed(settings.speed);
    player.set_volume(if muted { 0.0 } else { volume.to_linear() });
    if settings.paused {
        player.pause();
    }
}

/// Wraps a configured [`Player`] in a Bevy [`AudioSink`], recording the unmuted target volume so a later
/// focus gain restores the intended gain without ever unmuting while unfocused.
fn wrap_configured_sink(
    player: Player,
    settings: &PlaybackSettings,
    global_volume: GlobalVolume,
    active: bool,
) -> AudioSink {
    let muted = silenced(settings.muted, active);
    let volume = settings.volume * global_volume.volume;
    let mut sink = AudioSink::new(player);
    if muted {
        sink.mute();
        sink.set_volume(volume);
    }
    sink
}

fn play_queued<T: Asset + Decodable>(
    output: Res<AudioOutput>,
    sources: Res<Assets<T>>,
    global_volume: Res<GlobalVolume>,
    active: Res<AppActive>,
    queued: Query<(Entity, &AudioPlayer<T>, &PlaybackSettings), Without<AudioSink>>,
    mut commands: Commands,
) {
    let Some(stream) = output.stream.as_ref() else {
        return;
    };
    for (entity, player, settings) in &queued {
        let Some(source) = sources.get(&player.0) else {
            continue;
        };
        let sink = Player::connect_new(stream.mixer());
        configure_player(&sink, settings, *global_volume, active.0);
        let decoder = source.decoder();
        let looping = matches!(settings.mode, PlaybackMode::Loop);
        match (settings.start_position, settings.duration, looping) {
            (Some(from), Some(len), true) => {
                sink.append(decoder.skip_duration(from).take_duration(len).repeat_infinite());
            }
            (Some(from), None, true) => sink.append(decoder.skip_duration(from).repeat_infinite()),
            (None, Some(len), true) => sink.append(decoder.take_duration(len).repeat_infinite()),
            (None, None, true) => sink.append(decoder.repeat_infinite()),
            (Some(from), Some(len), false) => sink.append(decoder.skip_duration(from).take_duration(len)),
            (Some(from), None, false) => sink.append(decoder.skip_duration(from)),
            (None, Some(len), false) => sink.append(decoder.take_duration(len)),
            (None, None, false) => sink.append(decoder),
        }
        let sink = wrap_configured_sink(sink, settings, *global_volume, active.0);
        start_sink(commands.entity(entity), sink, settings.mode);
    }
}

/// Gives a queued sound its sink and the mark its playback mode asks for, in one insert, unless its entity is gone by
/// the time the insert is made: a load can despawn it in the frame its sound starts (#570), and the sound is then
/// dropped unheard with its entity, as the failed insert dropped it before, but with nothing logged.
fn start_sink(mut entity: EntityCommands, sink: AudioSink, mode: PlaybackMode) {
    match mode {
        PlaybackMode::Despawn => entity.try_insert((sink, DespawnWhenDone)),
        PlaybackMode::Remove => entity.try_insert((sink, RemoveWhenDone)),
        PlaybackMode::Once | PlaybackMode::Loop => entity.try_insert(sink),
    };
}

fn cleanup_finished<T: Asset + Decodable>(
    finished: Query<(Entity, &AudioSink, Has<DespawnWhenDone>, Has<RemoveWhenDone>), With<AudioPlayer<T>>>,
    mut commands: Commands,
) {
    for (entity, sink, despawn, remove) in &finished {
        if !sink.empty() {
            continue;
        }
        if despawn {
            commands.entity(entity).despawn();
        } else if remove {
            commands
                .entity(entity)
                .remove::<(AudioPlayer<T>, AudioSink, PlaybackSettings, RemoveWhenDone)>();
        }
    }
}

/// Whether the application is the foreground one: the one source of truth for it. Vanilla keeps it as the platform's
/// +0x61 byte (set by WM_ACTIVATEAPP, 0x00414B4E and 0x00414B65, `Eclipse::PlatformWin32::OnWindowMessage` 0x00414970
/// case 0x1C, read by `IsWindowActive` 0x004169A0); here the window's focus, which Bevy reports.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppActive(pub bool);

impl Default for AppActive {
    fn default() -> Self {
        Self(true)
    }
}

/// Whether a sound is silent: its own mute, or the application not being the foreground one. Vanilla's whole game
/// goes on when inactive (EclipseGame::Update 0x00412EB0 and PumpMessages 0x004147B0 read no active flag; the only
/// handling of focus is the cursor's clip and release, vfunctions 11, 12 and 14 of the platform's vtable
/// 0x00AE076C), and its sound stops because FMOD plays through DirectSound (CContentRenderer_FMOD::Init 0x005C54B0
/// sets output type 6), whose buffers sound only for the focused window: the sounds keep their place meanwhile
/// (INFERRED from DirectSound's focus rule, #169). So a sink is muted, not paused: it goes on and is heard again at
/// the point it has reached.
pub fn silenced(own_mute: bool, active: bool) -> bool {
    own_mute || !active
}

/// Takes the window's focus into [`AppActive`].
fn track_focus(mut events: MessageReader<bevy::window::WindowFocused>, mut active: ResMut<AppActive>) {
    for e in events.read() {
        if active.0 != e.focused {
            active.0 = e.focused;
        }
    }
}

/// Mutes every sound while the application is inactive and gives each back its own mute when it is active again.
fn apply_focus(active: Res<AppActive>, mut sinks: Query<(&mut AudioSink, &PlaybackSettings)>) {
    for (mut sink, settings) in &mut sinks {
        let want = silenced(settings.muted, active.0);
        if sink.is_muted() != want {
            if want {
                sink.mute();
            } else {
                sink.unmute();
            }
        }
    }
}

/// The plugin, and [`AddDeviceAudio`] to register a source type with it.
pub struct AudioDevicePlugin;

impl Plugin for AudioDevicePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GlobalVolume>()
            .init_resource::<AudioOutput>()
            .init_resource::<AppActive>()
            .add_systems(PreUpdate, track_focus)
            .add_systems(PostUpdate, apply_focus.after(PlaySet))
            .add_device_audio::<bevy::audio::AudioSource>()
            .add_systems(PostUpdate, (drop_lost_output, reopen_output).chain().before(PlaySet));
    }
}

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct PlaySet;

/// `App::add_audio_source` for [`AudioDevicePlugin`].
pub trait AddDeviceAudio {
    fn add_device_audio<T: Asset + Decodable>(&mut self) -> &mut Self;
}

impl AddDeviceAudio for App {
    fn add_device_audio<T: Asset + Decodable>(&mut self) -> &mut Self {
        self.init_asset::<T>().add_systems(
            PostUpdate,
            (play_queued::<T>, cleanup_finished::<T>).chain().in_set(PlaySet),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A focus loss silences every playing sound and a focus gain restores it, each to its own mute.
    #[test]
    fn inactive_silences_every_sound_and_active_restores_it() {
        assert!(!silenced(false, true));
        assert!(silenced(false, false));
        assert!(silenced(true, true), "its own mute stays");
        assert!(silenced(true, false));
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.init_resource::<AppActive>();
        app.add_systems(PostUpdate, apply_focus);
        let (player, _queue) = Player::new();
        let e = app
            .world_mut()
            .spawn((AudioSink::new(player), PlaybackSettings::default()))
            .id();
        app.update();
        assert!(!app.world().get::<AudioSink>(e).unwrap().is_muted());
        app.world_mut().resource_mut::<AppActive>().0 = false;
        app.update();
        assert!(app.world().get::<AudioSink>(e).unwrap().is_muted());
        app.world_mut().resource_mut::<AppActive>().0 = true;
        app.update();
        assert!(!app.world().get::<AudioSink>(e).unwrap().is_muted());
    }

    /// WM_ACTIVATEAPP sets the active byte +0x61 to wParam != 0 (0x00414B4E, 0x00414B65), the byte `IsWindowActive`
    /// (0x004169A0) answers: here the window's focus into [`AppActive`], each change taken, starting active.
    #[test]
    fn the_active_byte_follows_activation() {
        let mut app = App::new();
        app.add_message::<bevy::window::WindowFocused>()
            .init_resource::<AppActive>()
            .add_systems(Update, track_focus);
        assert_eq!(*app.world().resource::<AppActive>(), AppActive(true));
        let window = app.world_mut().spawn_empty().id();
        app.world_mut()
            .write_message(bevy::window::WindowFocused { window, focused: false });
        app.update();
        assert_eq!(*app.world().resource::<AppActive>(), AppActive(false));
        app.world_mut()
            .write_message(bevy::window::WindowFocused { window, focused: true });
        app.update();
        assert_eq!(*app.world().resource::<AppActive>(), AppActive(true));
    }

    /// A sound whose entity is despawned before its sink is given starts nothing and raises no error, whatever its
    /// playback mode (#570): the sink and its mark are not inserted on an entity that is gone.
    #[test]
    fn a_sound_whose_entity_is_gone_starts_nothing_and_raises_no_error() {
        let mut world = World::new();
        world.insert_resource(bevy::ecs::error::FallbackErrorHandler(bevy::ecs::error::panic));
        for mode in [
            PlaybackMode::Once,
            PlaybackMode::Loop,
            PlaybackMode::Despawn,
            PlaybackMode::Remove,
        ] {
            let entity = world.spawn_empty().id();
            let (player, _queue) = Player::new();
            let mut commands = world.commands();
            commands.entity(entity).despawn();
            start_sink(commands.entity(entity), AudioSink::new(player), mode);
            world.flush();
            assert!(world.get_entity(entity).is_err(), "{mode:?}");
        }
    }

    /// A lost device drops every sink (so each sound plays again on the new stream) and clears the flag. Only the drop
    /// is run: opening the output would open the machine's sound device.
    #[test]
    fn a_lost_device_drops_the_sinks() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.insert_resource(AudioOutput::headless());
        app.add_systems(PostUpdate, drop_lost_output);
        let (player, _queue) = Player::new();
        let entity = app.world_mut().spawn(AudioSink::new(player)).id();
        app.update();
        assert!(app.world().get::<AudioSink>(entity).is_some(), "no loss, no change");
        app.world().resource::<AudioOutput>().report_lost();
        app.update();
        assert!(app.world().get::<AudioSink>(entity).is_none());
        assert!(!app.world().resource::<AudioOutput>().lost.load(Ordering::Relaxed));
    }

    #[test]
    fn a_lost_device_clears_reverb_bus_rings_for_clean_reconnect() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        let mixer = crate::audio::mixer::tests::test_mixer();
        let inst = mixer.buses.instances[0].clone();
        inst.write(&[(16, [0.8, -0.8]), (17, [0.5, 0.5])]);
        app.insert_resource(mixer);
        app.insert_resource(AudioOutput::headless());
        app.add_systems(PostUpdate, drop_lost_output);
        app.world().resource::<AudioOutput>().report_lost();
        app.update();
        // Taking the next block from BusOut must yield silence (no stale pre-loss audio).
        let mut bus = crate::audio::reverb::BusOut::new(inst.clone());
        inst.set_design(paragon_core::audio::reverb::ReverbDesign::of(
            &paragon_core::audio::reverb::ReverbProps {
                room: 0,
                decay_time: 1.0,
                reflections: 0,
                reverb: 0,
                ..paragon_core::audio::reverb::ReverbProps::OFF
            },
        ));
        for _ in 0..256 {
            assert_eq!(bus.next_sample(), 0.0);
        }
    }

    /// A sound started while unfocused must be muted from sample 0 before `apply_focus` runs, and restore its
    /// configured volume once focus returns.
    #[test]
    fn queued_sound_while_unfocused_starts_silent_and_restores_volume_on_unmute() {
        let settings = PlaybackSettings {
            volume: bevy::audio::Volume::Linear(0.5),
            ..PlaybackSettings::ONCE
        };
        let global = GlobalVolume::new(bevy::audio::Volume::Linear(0.8));
        let (player, mut queue) = Player::new();
        configure_player(&player, &settings, global, false);
        player.append(rodio::buffer::SamplesBuffer::new(
            std::num::NonZero::new(1).unwrap(),
            std::num::NonZero::new(44_100).unwrap(),
            vec![1.0_f32; 512],
        ));
        assert_eq!(player.volume(), 0.0, "player must be silent before wrapping");
        assert_eq!(queue.next(), Some(0.0), "first pulled sample must be silent");

        let mut sink = wrap_configured_sink(player, &settings, global, false);
        assert!(sink.is_muted());
        assert_eq!(queue.next(), Some(0.0));

        sink.unmute();
        assert!(!sink.is_muted());
        assert!((sink.volume().to_linear() - 0.4).abs() < 1e-5);
        // Rodio applies volume changes via `periodic_access` (every 5 ms = 221 samples at 44.1 kHz).
        let unmuted_sample = (0..300).filter_map(|_| queue.next()).find(|s| (*s - 0.4).abs() < 1e-5);
        assert!(unmuted_sample.is_some(), "volume must reach 0.4 after unmute");
    }
}
