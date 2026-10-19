//! The game's sound beyond the voice of conversations (#30): the mixer, the music, the ambience,
//! and the scripts' sound requests (PlaySound, StopSound, SetMusicIntensity; DAOLib
//! dev/script_commands/sounds.md). dev/AUDIO.md is the plan.
//!
//! PARAGON_SOUND=off plays none of it (the voice of conversations is PARAGON_VOICE's).

use crate::ambience::AmbiencePlugin;
use crate::audio::Speak;
use crate::mixer::{Mixer, MixerPlugin, Spatial, VoiceId, VoiceSpec};
use crate::music::{MusicCommand, MusicPlugin};
use crate::scripting::ScriptWorld;
use crate::soundbank::{Repeat, SoundBank, parts};
use bevy::prelude::*;
use paragon_script::SoundRequest;
use std::path::PathBuf;
use std::sync::Arc;

pub struct GameSoundPlugin(pub PathBuf);

impl Plugin for GameSoundPlugin {
    fn build(&self, app: &mut App) {
        let mixer = Mixer::new(Arc::new(SoundBank::new(&self.0)));
        let off = mixer.off;
        app.insert_resource(mixer)
            .add_message::<crate::creature_sound::ClipSound>()
            .init_resource::<Started>()
            .add_plugins(MixerPlugin);
        if off {
            info!("sound: PARAGON_SOUND=off");
            return;
        }
        app.add_plugins((MusicPlugin, AmbiencePlugin, crate::creature_sound::CreatureSoundPlugin))
            .add_systems(Update, (script_requests, voice_music));
    }
}

/// The events a script started, by their paths, for StopSound.
#[derive(Resource, Default)]
struct Started(Vec<(String, VoiceId)>);

/// A line's voice that holds a `#music:` order in its event's parameters changes the music when it
/// starts (DAOLib dev/AUDIO.md, "Music" section 6): `#music:<track>[,<n>[,<ms>]]`, n above 0
/// handing back to `main` when the track ends (unless the track is `main` or `combat`), ms the delay.
fn voice_music(mut speaks: MessageReader<Speak>, mixer: Res<Mixer>, mut music: MessageWriter<MusicCommand>) {
    for s in speaks.read() {
        let name = s.clip.name.trim_end_matches(".wav");
        let Some((bank, line)) = name.split_once('/') else {
            continue;
        };
        let Some(event) = mixer.bank.event(&format!("{bank}/VO/{line}")) else {
            continue;
        };
        for p in &event.event().parameters {
            let Some(order) = p.name.strip_prefix("#music:") else {
                continue;
            };
            let fields: Vec<&str> = order.split(',').map(str::trim).collect();
            let track = fields[0].to_owned();
            let n: i32 = fields.get(1).and_then(|f| f.parse().ok()).unwrap_or(0);
            let ms: f32 = fields.get(2).and_then(|f| f.parse().ok()).unwrap_or(0.0);
            let plain = track.eq_ignore_ascii_case("main") || track.eq_ignore_ascii_case("combat");
            info!("music: line {name} orders the track {track}");
            music.write(MusicCommand::Track {
                name: track,
                return_to_main: n > 0 && !plain,
                delay: ms / 1000.0,
            });
        }
    }
}

/// What the scripts asked of the sound since the last frame.
fn script_requests(
    mut world: ResMut<ScriptWorld>,
    mut mixer: ResMut<Mixer>,
    mut started: ResMut<Started>,
    mut music: MessageWriter<MusicCommand>,
) {
    started.0.retain(|(_, v)| mixer.alive(*v));
    if world.0.interface.sounds.is_empty() {
        return;
    }
    for request in std::mem::take(&mut world.0.interface.sounds) {
        match request {
            SoundRequest::Play { event, position, .. } => {
                let Some(e) = mixer.bank.event(&event) else {
                    debug!("PlaySound: no event {event}");
                    continue;
                };
                let max = e.event().max_distance;
                for part in parts(&e, &[]) {
                    let Some(i) = part.pick(None) else { continue };
                    let (wave, _, file) = &part.entries[i];
                    let mut spec = VoiceSpec::new(format!("script {event} [{file}]"), wave.clone(), part.gain);
                    spec.pitch = part.pitch;
                    spec.looping = part.repeat == Repeat::Loop;
                    spec.spatial = Some(Spatial {
                        at: Vec3::from_array(position),
                        min: e.event().min_distance,
                        max,
                        envelope: part.distance_envelope().cloned(),
                    });
                    let id = mixer.play(spec);
                    started.0.push((event.clone(), id));
                }
            }
            SoundRequest::Stop { event } => {
                for (path, v) in &started.0 {
                    if path.eq_ignore_ascii_case(&event) {
                        mixer.fade_out(*v, 0.1);
                    }
                }
            }
            SoundRequest::MusicIntensity(n) => {
                music.write(MusicCommand::State(n as i32));
            }
            // The sound objects the scripts start and stop, and the music region states they set
            // by tag, are not tied to the area's objects yet.
            SoundRequest::MusicVolumeState { .. }
            | SoundRequest::StartObject(_)
            | SoundRequest::StopObject(_)
            | SoundRequest::SoundSet { .. } => {}
        }
    }
}
