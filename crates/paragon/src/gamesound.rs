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
            .init_resource::<InterfaceSounds>()
            .add_plugins(MixerPlugin);
        if off {
            info!("sound: PARAGON_SOUND=off");
            return;
        }
        app.add_plugins((MusicPlugin, AmbiencePlugin, crate::creature_sound::CreatureSoundPlugin))
            .add_systems(Update, (script_requests, voice_music, interface_sounds));
    }
}

/// The interface sounds the movies asked for (`PlayGUISound`: a row of `sound_gui` and a column),
/// taken by [`interface_sounds`] and played.
#[derive(Resource, Default, Clone)]
pub struct InterfaceSounds(Arc<std::sync::Mutex<Vec<(i32, String)>>>);

impl InterfaceSounds {
    #[cfg(feature = "gui")]
    pub fn push(&self, row: i32, column: &str) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push((row, column.to_owned()));
    }
}

/// The interface's sounds (DAOLib dev/AUDIO.md, "The interface's sounds", lib-agent-2's reading of
/// 0x00522C30): a negative row plays nothing; the cell of `sound_gui` at the row and the column
/// (the movies send `Click`), else row 0's (empty), is an FMOD event path played as it is, 2-D.
fn interface_sounds(
    sounds: Res<InterfaceSounds>,
    install: Res<crate::level::Install>,
    listener: Res<crate::mixer::Listener>,
    mut mixer: ResMut<Mixer>,
) {
    let _phase = daolib_sys::profile::phase("sys gamesound::interface_sounds");
    let taken = std::mem::take(&mut *sounds.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    for (row, column) in taken {
        if row < 0 {
            continue;
        }
        let cell = |row: i32| match install.0.table_cell("sound_gui.gda", row, &column) {
            Ok(daolib_sys::Cell::Text(t)) if !t.trim().is_empty() => Some(t.trim().to_owned()),
            _ => None,
        };
        let Some(path) = cell(row).or_else(|| cell(0)) else {
            debug!("interface sound {row} {column}: none");
            continue;
        };
        crate::creature_sound::play_event(&mut mixer, &listener, &path, listener.at, false, &[], "interface");
    }
}

/// A creature's sound set (its template's `SoundSet`, `ss_<name>`), a line of its entry chosen as the
/// backend does (DAOLib dev/AUDIO.md Q10, lib-agent-2's reading of 0x006B5740): the chance is the
/// override or `ss_types`' Probability; `sst_<set>` says how many lines the entry has and
/// `sse_<set>` row entry * 100 + i the talk-table string of line i; the voice is `<set>/VO/<strref>_m`.
/// The shuffle bag the engine draws from is a random pick here.
fn sound_set_line(
    install: &daolib_sys::Index,
    voices: &crate::audio::Voices,
    world: &paragon_script::World,
    creature: u32,
    entry: i32,
    probability: f32,
    female: bool,
) -> Option<crate::audio::VoiceClip> {
    let o = world.get(creature)?;
    let utc = daolib_sys::Gff3::parse(&install.read(&format!("{}.utc", o.resref)).ok()?).ok()?;
    let set = utc.text("SoundSet")?.trim().to_ascii_lowercase();
    if set.is_empty() {
        return None;
    }
    let chance = if probability > 0.0 {
        f64::from(probability)
    } else {
        install
            .table_number("ss_types.gda", entry, "Probability")
            .ok()
            .unwrap_or(1.0)
    };
    if f64::from(crate::soundbank::rand()) >= chance {
        return None;
    }
    let count = install.table_number(&format!("sst_{set}.gda"), entry, "Count").ok()? as i32;
    if count <= 0 {
        return None;
    }
    let pick = ((crate::soundbank::rand() * count as f32) as i32).min(count - 1);
    let strref = install
        .table_number(&format!("sse_{set}.gda"), entry * 100 + pick, "StrID")
        .ok()? as u32;
    voices.voice(&set, strref, female)
}

/// The events a script started, by their paths, for StopSound.
#[derive(Resource, Default)]
struct Started(Vec<(String, VoiceId)>);

/// A line's voice that holds a `#music:` order in its event's parameters changes the music when it
/// starts (DAOLib dev/AUDIO.md, "Music" section 6): `#music:<track>[,<n>[,<ms>]]`, n above 0
/// handing back to `main` when the track ends (unless the track is `main` or `combat`), ms the delay.
fn voice_music(mut speaks: MessageReader<Speak>, mixer: Res<Mixer>, mut music: MessageWriter<MusicCommand>) {
    let _phase = daolib_sys::profile::phase("sys gamesound::voice_music");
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
#[allow(clippy::too_many_arguments)]
fn script_requests(
    mut world: ResMut<ScriptWorld>,
    mut mixer: ResMut<Mixer>,
    mut started: ResMut<Started>,
    mut music: MessageWriter<MusicCommand>,
    install: Res<crate::level::Install>,
    voices: Res<crate::audio::Voices>,
    listener: Res<crate::mixer::Listener>,
    mut speak: MessageWriter<Speak>,
    creatures: Query<(Entity, &crate::scripting::ScriptObject, &GlobalTransform)>,
    barking: Query<&crate::audio::Speaking>,
) {
    let _phase = daolib_sys::profile::phase("sys gamesound::script_requests");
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
            SoundRequest::SoundSet {
                creature,
                entry,
                probability,
            } => {
                debug!("sound set: object {creature} entry {entry} probability {probability}");
                let Some((entity, _, at)) = creatures.iter().find(|(_, o, _)| o.0 == creature) else {
                    continue;
                };
                // A bark is heard within the 35 m its text shows in (dialogue.rs), and no more than
                // `sound_settings` row 1's 5 ambient voices play at once (AUDIO.md Q10).
                if listener.placed && crate::mixer::to_game(at.translation()).distance(listener.at) > 35.0 {
                    continue;
                }
                let live = barking
                    .iter()
                    .filter(|s| matches!(s.0, crate::audio::VoiceSlot::Bark(_)))
                    .count();
                if live >= 5 {
                    continue;
                }
                let female = world.0.get(creature).and_then(|o| o.state.get("gender")).copied() == Some(2);
                if let Some(clip) = sound_set_line(&install.0, &voices, &world.0, creature, entry, probability, female)
                {
                    info!("sound set: {creature} entry {entry}: {}", clip.name);
                    speak.write(Speak {
                        slot: crate::audio::VoiceSlot::Bark(entity),
                        clip,
                        speaker: Some(creature),
                    });
                } else {
                    debug!("sound set: object {creature} entry {entry}: no line");
                }
            }
            SoundRequest::MusicVolumeState { .. } | SoundRequest::StartObject(_) | SoundRequest::StopObject(_) => {}
        }
    }
}
