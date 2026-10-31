//! Sound (#30): the plumbing Paragon plays the game's sound through, and the first of it, the
//! voice of conversation lines. dev/AUDIO.md is the plan; DAOLib dev/PARAGON_AUDIO.md what core is
//! asked to read.
//!
//! The game plays everything through FMOD Ex events (`.fev` projects over `.fsb` sample banks). A
//! line's voice is the event `<bank>/VO/<strref>_m` of its conversation's voice bank, or `_f` when
//! the hero is female and that event exists (0x007F2B70); the face is `<strref>_m.fxe`. Here the
//! event is skipped: the sample of the same name (`<strref>_m.wav`) is taken from `<bank>.fsb`
//! through core's bank reader (the `#music:` order of the line's event is gamesound.rs's).
//!
//! Sounds are Bevy's (bevy_audio over rodio): the voice's MPEG frames as stored, decoded by rodio's
//! MP3 decoder (symphonia, MPL-2.0), and samples made in code as [`Pcm`]. A line's time comes from
//! its sample's length in the bank, not from the sound playing, so a machine without an audio
//! device times lines as one with does.
//!
//! PARAGON_VOICE chooses where voice comes from: the install's banks unless it says `off` (none:
//! every line as one without voice) or `tone` (a tone of 1.5 s for every line, for trying the
//! plumbing without the game's banks).

pub(crate) mod ambience;
pub(crate) mod audio_device;
pub(crate) mod creature_sound;
pub(crate) mod ducking;
pub(crate) mod gamesound;
pub(crate) mod mixer;
pub(crate) mod music;
pub(crate) mod soundbank;

use crate::audio::audio_device::AddDeviceAudio;
use bevy::audio::{ChannelCount, Decodable, SampleRate, Source};
use bevy::prelude::*;
use daolib_sys::{Codec, Fsb};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Samples decoded or made, interleaved, from -1 to 1.
#[derive(Asset, TypePath, Clone, Debug)]
pub struct Pcm {
    pub samples: Arc<[f32]>,
    pub rate: u32,
    pub channels: u16,
}

impl Pcm {
    /// A tone: a sine of `hz` for `seconds`, faded in and out over 20 ms so it does not click.
    pub fn tone(hz: f32, seconds: f32, rate: u32) -> Self {
        let n = (seconds * rate as f32) as usize;
        let fade = (0.02 * rate as f32).max(1.0);
        let samples = (0..n)
            .map(|i| {
                let t = i as f32 / rate as f32;
                let edge = (i as f32 / fade).min((n - i) as f32 / fade).min(1.0);
                0.25 * edge * (std::f32::consts::TAU * hz * t).sin()
            })
            .collect();
        Self {
            samples,
            rate,
            channels: 1,
        }
    }

    pub fn seconds(&self) -> f32 {
        self.samples.len() as f32 / (self.rate as f32 * f32::from(self.channels.max(1)))
    }
}

/// [`Pcm`] played: its samples in turn.
pub struct PcmDecoder {
    pcm: Pcm,
    at: usize,
}

impl Iterator for PcmDecoder {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        let s = self.pcm.samples.get(self.at).copied();
        self.at += 1;
        s
    }
}

impl Source for PcmDecoder {
    fn current_span_len(&self) -> Option<usize> {
        Some(self.pcm.samples.len().saturating_sub(self.at))
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::new(self.pcm.channels.max(1)).unwrap_or(ChannelCount::MIN)
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(self.pcm.rate.max(1)).unwrap_or(SampleRate::MIN)
    }

    fn total_duration(&self) -> Option<Duration> {
        Some(Duration::from_secs_f32(self.pcm.seconds()))
    }
}

impl Decodable for Pcm {
    type Decoder = PcmDecoder;

    fn decoder(&self) -> PcmDecoder {
        PcmDecoder {
            pcm: self.clone(),
            at: 0,
        }
    }
}

/// A sound to play: as the bank stores it (MPEG frames), or samples.
#[derive(Clone, Debug)]
pub enum Sound {
    Encoded(Arc<[u8]>),
    Pcm(Pcm),
}

/// A line's voice, found: its sample's name, its length, and its sound.
#[derive(Clone, Debug)]
pub struct VoiceClip {
    pub name: String,
    pub seconds: f32,
    pub sound: Sound,
}

/// Where a line's voice comes from: the line's string reference in its conversation's voice bank,
/// the female variant first when the hero is female.
pub trait VoiceSource: Send + Sync + 'static {
    fn voice(&self, bank: &str, strref: u32, female: bool) -> Option<VoiceClip>;
}

/// No voice at all: every line is one without (PARAGON_VOICE=off).
pub struct Silent;

impl VoiceSource for Silent {
    fn voice(&self, _bank: &str, _strref: u32, _female: bool) -> Option<VoiceClip> {
        None
    }
}

/// The same tone for every line of a bank (PARAGON_VOICE=tone): the plumbing tried without the
/// game's banks.
pub struct Tone(pub Pcm);

impl VoiceSource for Tone {
    fn voice(&self, bank: &str, strref: u32, _female: bool) -> Option<VoiceClip> {
        (!bank.is_empty() && strref != u32::MAX).then(|| VoiceClip {
            name: format!("{strref}_m (tone)"),
            seconds: self.0.seconds(),
            sound: Sound::Pcm(self.0.clone()),
        })
    }
}

/// The install's VO banks (core's reader): `<bank>.fsb` in the campaign's folder, then the
/// core's, for English, as the talk tables are read (dialogue.rs). Banks are opened once.
pub struct InstallVoices {
    folders: Vec<PathBuf>,
    banks: Mutex<HashMap<String, Option<Arc<Fsb>>>>,
}

impl InstallVoices {
    pub fn new(game: &Path) -> Self {
        let folders = [
            r"modules\single player\audio\vo\en-us\vo",
            r"packages\core\audio\vo\en-us\vo",
        ]
        .iter()
        .map(|f| game.join(f))
        .filter(|f| f.is_dir())
        .collect();
        Self {
            folders,
            banks: Mutex::default(),
        }
    }

    fn bank(&self, folder: &Path, name: &str) -> Option<Arc<Fsb>> {
        let key = format!("{}|{}", folder.display(), name.to_ascii_lowercase());
        let mut banks = self.banks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        banks
            .entry(key)
            .or_insert_with(|| {
                let path = folder.join(format!("{name}.fsb"));
                if !path.exists() {
                    return None;
                }
                Fsb::open(&path)
                    .map_err(|e| warn!("{}: {e}", path.display()))
                    .ok()
                    .map(Arc::new)
            })
            .clone()
    }
}

impl VoiceSource for InstallVoices {
    fn voice(&self, bank: &str, strref: u32, female: bool) -> Option<VoiceClip> {
        if bank.is_empty() || strref == u32::MAX {
            return None;
        }
        let names = if female {
            vec![format!("{strref}_f.wav"), format!("{strref}_m.wav")]
        } else {
            vec![format!("{strref}_m.wav")]
        };
        for name in &names {
            for folder in &self.folders {
                let Some(b) = self.bank(folder, bank) else { continue };
                let Some(index) = b.find(name) else { continue };
                let sample = &b.samples[index];
                if sample.codec != Codec::Mpeg {
                    warn!("{bank}/{name}: not MPEG audio ({:?}), left unplayed", sample.codec);
                    return None;
                }
                return match b.read(index) {
                    Ok(bytes) => Some(VoiceClip {
                        name: format!("{bank}/{name}"),
                        seconds: sample.seconds(),
                        sound: Sound::Encoded(bytes.into()),
                    }),
                    Err(e) => {
                        warn!("{bank}/{name}: {e}");
                        None
                    }
                };
            }
        }
        None
    }
}

/// The voice source in use.
#[derive(Resource, Clone)]
pub struct Voices(pub Arc<dyn VoiceSource>);

impl Voices {
    /// As PARAGON_VOICE says: `off`, `tone`, else the install's banks.
    pub fn from_env(game: &Path) -> Self {
        match std::env::var("PARAGON_VOICE").as_deref() {
            Ok("off") => Self(Arc::new(Silent)),
            Ok("tone") => Self(Arc::new(Tone(Pcm::tone(330.0, 1.5, 24_000)))),
            _ => Self(Arc::new(InstallVoices::new(game))),
        }
    }

    pub fn voice(&self, bank: &str, strref: u32, female: bool) -> Option<VoiceClip> {
        self.0.voice(bank, strref, female)
    }
}

/// How long a bark's line stays (lib-agent-2's reading of the ambient dialogue manager, DAOLib
/// dev/PLOTS.md, 0x006FE4A0): 7 s without its voice; with it, its voice's length but at least 2 s.
pub fn bark_seconds(voice: Option<f32>) -> f32 {
    match voice {
        Some(s) => s.max(2.0),
        None => 7.0,
    }
}

/// Who a voice belongs to: the conversation playing, or a bark (its entity). A slot holds one
/// voice; a new one replaces it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VoiceSlot {
    Conversation,
    /// A script cutscene's spoken lines (ASLN).
    Cutscene,
    Bark(Entity),
}

/// Plays a voice in its slot, the slot's voice before it stopped.
#[derive(Message, Clone, Debug)]
pub struct Speak {
    pub slot: VoiceSlot,
    pub clip: VoiceClip,
    /// The script object that speaks it, whose face moves with it (face.rs), where it has one.
    pub speaker: Option<u32>,
}

/// Stops the voice of a slot.
#[derive(Message, Clone, Copy, Debug)]
pub struct Hush(pub VoiceSlot);

/// A voice playing, its slot's.
#[derive(Component)]
pub struct Speaking(pub VoiceSlot);

/// The clip a voice plays (`<bank>/<strref>_m.wav`), whose event's `#duck:` orders duck while it sounds (ducking.rs).
#[derive(Component, Clone, Debug)]
pub struct SpokenClip(pub String);

pub struct SoundPlugin;

impl Plugin for SoundPlugin {
    fn build(&self, app: &mut App) {
        app.add_device_audio::<Pcm>()
            .add_message::<Speak>()
            .add_message::<Hush>()
            .add_systems(PostUpdate, (speak, hush_orphans));
    }
}

fn speak(
    mut commands: Commands,
    mut hushes: MessageReader<Hush>,
    mut speaks: MessageReader<Speak>,
    playing: Query<(Entity, &Speaking)>,
    mut encoded: ResMut<Assets<AudioSource>>,
    mut pcm: ResMut<Assets<Pcm>>,
    volumes: Option<Res<crate::audio::mixer::Volumes>>,
) {
    let _phase = daolib_sys::profile::phase("sys audio::speak");
    let dialog = volumes.map_or(1.0, |v| v.dialog);
    // The voices of each slot, those spawned this frame too (not yet in the query).
    let mut voices: Vec<(VoiceSlot, Entity)> = playing.iter().map(|(e, s)| (s.0, e)).collect();
    let stop = |slot: VoiceSlot, voices: &mut Vec<(VoiceSlot, Entity)>, commands: &mut Commands| {
        voices.retain(|&(s, e)| {
            if s == slot {
                commands.entity(e).despawn();
            }
            s != slot
        });
    };
    for Hush(slot) in hushes.read() {
        stop(*slot, &mut voices, &mut commands);
    }
    for s in speaks.read() {
        stop(s.slot, &mut voices, &mut commands);
        debug!("voice {} ({:.2} s)", s.clip.name, s.clip.seconds);
        let mut entity = commands.spawn((
            Speaking(s.slot),
            SpokenClip(s.clip.name.clone()),
            PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(dialog)),
        ));
        match &s.clip.sound {
            Sound::Encoded(bytes) => {
                entity.insert(AudioPlayer::<AudioSource>(
                    encoded.add(AudioSource { bytes: bytes.clone() }),
                ));
            }
            Sound::Pcm(p) => {
                entity.insert(AudioPlayer::<Pcm>(pcm.add(p.clone())));
            }
        }
        voices.push((s.slot, entity.id()));
    }
}

/// A bark's voice outlives no bark: stopped once its entity is gone.
fn hush_orphans(mut commands: Commands, playing: Query<(Entity, &Speaking)>, alive: Query<()>) {
    let _phase = daolib_sys::profile::phase("sys audio::hush_orphans");
    for (e, s) in &playing {
        if let VoiceSlot::Bark(owner) = s.0
            && alive.get(owner).is_err()
        {
            commands.entity(e).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bark_lasts_its_voice_but_two_seconds_at_least_and_seven_without() {
        assert_eq!(bark_seconds(None), 7.0);
        assert_eq!(bark_seconds(Some(0.8)), 2.0);
        assert_eq!(bark_seconds(Some(4.5)), 4.5);
    }

    #[test]
    fn a_tone_plays_as_long_as_it_says_and_starts_and_ends_quiet() {
        let tone = Pcm::tone(440.0, 1.5, 24_000);
        assert_eq!(tone.samples.len(), 36_000);
        assert!((tone.seconds() - 1.5).abs() < 1e-6);
        assert!(tone.samples[0].abs() < 1e-6);
        assert!(tone.samples.iter().all(|s| s.abs() <= 0.25));
        let played: Vec<f32> = tone.decoder().collect();
        assert_eq!(played.len(), tone.samples.len());
        assert_eq!(tone.decoder().total_duration(), Some(Duration::from_secs_f32(1.5)));
    }

    #[test]
    fn the_tone_voices_every_line_and_silence_none() {
        let tone = Tone(Pcm::tone(330.0, 1.5, 24_000));
        let clip = tone.voice("bhm100_jowan", 36667, false).unwrap();
        assert!((clip.seconds - 1.5).abs() < 1e-6);
        assert!(tone.voice("", 36667, false).is_none());
        assert!(tone.voice("bhm100_jowan", u32::MAX, false).is_none());
        assert!(Silent.voice("bhm100_jowan", 36667, false).is_none());
    }

    /// The game's own banks, where this machine has them (PARAGON_GAME names another install):
    /// Jowan's first line found by its name and decoded to as many samples as its header says.
    #[test]
    fn a_line_of_the_mage_origin_decodes_from_its_bank() {
        let game = std::env::var("PARAGON_GAME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"));
        if !game.join("bin_ship").exists() {
            return;
        }
        let voices = InstallVoices::new(&game);
        let clip = voices.voice("bhm100_jowan", 36667, false).expect("Jowan's line 0");
        assert_eq!(clip.name, "bhm100_jowan/36667_m.wav");
        let Sound::Encoded(bytes) = clip.sound else {
            panic!("not encoded")
        };
        let source = AudioSource { bytes };
        let decoder = source.decoder();
        assert_eq!(decoder.sample_rate().get(), 24_000);
        assert_eq!(decoder.channels().get(), 1);
        let decoded = decoder.count() as f32 / 24_000.0;
        // MPEG frames of 576 samples: the decoded length within a few frames of the header's.
        assert!(
            (decoded - clip.seconds).abs() < 0.1,
            "{decoded} s against {} s",
            clip.seconds
        );
        // A female hero hears the male line where the bank has no female one.
        assert!(voices.voice("bhm100_jowan", 36667, true).is_some());
        assert!(voices.voice("bhm100_jowan", 1, false).is_none());
    }
}
