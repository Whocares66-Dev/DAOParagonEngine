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

/// Drops a lost stream and its sinks, and opens the default output again when it is time.
fn reopen_output(
    mut output: ResMut<AudioOutput>,
    time: Res<Time<Real>>,
    sinks: Query<Entity, With<AudioSink>>,
    mut commands: Commands,
) {
    if output.lost.swap(false, Ordering::Relaxed) {
        info!("audio device lost: reopening the default output");
        output.stream = None;
        output.wait = 0.0;
        for entity in &sinks {
            commands.entity(entity).remove::<AudioSink>();
        }
    }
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

fn play_queued<T: Asset + Decodable>(
    output: Res<AudioOutput>,
    sources: Res<Assets<T>>,
    global_volume: Res<GlobalVolume>,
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
        let decoder = source.decoder();
        let looping = matches!(settings.mode, PlaybackMode::Loop);
        match (settings.start_position, settings.duration, looping) {
            (Some(from), Some(len), true) => {
                sink.append(decoder.skip_duration(from).take_duration(len).repeat_infinite())
            }
            (Some(from), None, true) => sink.append(decoder.skip_duration(from).repeat_infinite()),
            (None, Some(len), true) => sink.append(decoder.take_duration(len).repeat_infinite()),
            (None, None, true) => sink.append(decoder.repeat_infinite()),
            (Some(from), Some(len), false) => sink.append(decoder.skip_duration(from).take_duration(len)),
            (Some(from), None, false) => sink.append(decoder.skip_duration(from)),
            (None, Some(len), false) => sink.append(decoder.take_duration(len)),
            (None, None, false) => sink.append(decoder),
        }
        let mut sink = AudioSink::new(sink);
        if settings.muted {
            sink.mute();
        }
        sink.set_speed(settings.speed);
        sink.set_volume(settings.volume * global_volume.volume);
        if settings.paused {
            sink.pause();
        }
        let mut entity = commands.entity(entity);
        entity.insert(sink);
        match settings.mode {
            PlaybackMode::Despawn => {
                entity.insert(DespawnWhenDone);
            }
            PlaybackMode::Remove => {
                entity.insert(RemoveWhenDone);
            }
            _ => {}
        }
    }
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

/// The plugin, and [`AddDeviceAudio`] to register a source type with it.
pub struct AudioDevicePlugin;

impl Plugin for AudioDevicePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GlobalVolume>()
            .init_resource::<AudioOutput>()
            .add_device_audio::<bevy::audio::AudioSource>()
            .add_systems(PostUpdate, reopen_output.before(PlaySet));
    }
}

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
struct PlaySet;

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

    /// A lost device drops every sink (so each sound plays again on the new stream) and clears the flag.
    #[test]
    fn a_lost_device_drops_the_sinks_and_reopens() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.insert_resource(AudioOutput {
            stream: None,
            lost: Arc::new(AtomicBool::new(false)),
            wait: 100.0,
        });
        app.add_systems(PostUpdate, reopen_output);
        let (player, _queue) = Player::new();
        let entity = app.world_mut().spawn(AudioSink::new(player)).id();
        app.update();
        assert!(app.world().get::<AudioSink>(entity).is_some(), "no loss, no change");
        app.world().resource::<AudioOutput>().report_lost();
        app.update();
        assert!(app.world().get::<AudioSink>(entity).is_none());
        assert!(!app.world().resource::<AudioOutput>().lost.load(Ordering::Relaxed));
    }
}
