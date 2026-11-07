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
pub(crate) mod effect_sounds;
pub(crate) mod gamesound;
pub(crate) mod mixer;
pub(crate) mod music;
pub(crate) mod occlusion;
pub(crate) mod reverb;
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
        .collect::<Vec<_>>();
        // The add-ins' own banks (the GOG install keeps its DLC as plain files: Shale's `shale_new.fsb` is in
        // `Addins\dao_prc_cp_2\module\audio\vo\en-us\vo`): searched after the base game's. INFERRED: every installed add-in's
        // folder, enabled or not (AddIns.xml's order is not read here); a bank's name is the speaker's, so a clash is rare.
        let mut addins: Vec<PathBuf> = std::fs::read_dir(game.join("Addins"))
            .into_iter()
            .flatten()
            .flatten()
            .flat_map(|e| {
                [r"module\audio\vo\en-us\vo", r"core\audio\vo\en-us\vo"]
                    .into_iter()
                    .map(move |f| e.path().join(f))
            })
            .filter(|f| f.is_dir())
            .collect();
        addins.sort();
        let mut folders = folders;
        folders.extend(addins);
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

/// How long after a line cut's speak-line action starts its voice is heard when the speaker has no face to start it: a
/// measured delay, not a read one (#169). With a face the voice starts when the face's own time passes 0 (creature/face.rs: `FacialAnimationPlayer::Update`
/// 0x00850FB0 starts it as `FxActorInstance::Tick` 0x00A0BAF0 first says not begun; 126 lines of 36400..36700 lead by 0.255 to
/// 0.302 s, median 0.272, plus a frame: this constant's measured 0.291 was that, not FMOD opening the stream). What a line with
/// no face does is unread. The measurement: the start of ActionSpeakLine's update (0x007CF840) to
/// SoundEventInstance::IsPlaying(1) (0x005B6560) going true was 288 to 322 ms, median 291, over 17 lines of Wynne's
/// conversation in the running game (Lyna/Slot_10, the line probe on DAOLib 73729eb; #361). The voice then sounds its whole
/// length, and LineFinished (0x0068CC60, from 0x007CFC69) comes within a frame or two of its end.
pub const VOICE_START_UP: f32 = 0.291;

/// Plays a voice in its slot, the slot's voice before it stopped.
#[derive(Message, Clone, Debug)]
pub struct Speak {
    pub slot: VoiceSlot,
    pub clip: VoiceClip,
    /// The script object that speaks it, whose face moves with it (face.rs), where it has one. A voice with a speaker waits for
    /// its speaker's face to start it ([`StartVoice`]), as `FacialAnimationPlayer::Update` 0x00850FB0 starts the voice it has
    /// attached; one with none is heard at once or after `after`.
    pub speaker: Option<u32>,
    /// Seconds until it is heard where no face starts it: the slot's voice stops now, the sound after this. `VOICE_START_UP`
    /// for a line cut's, 0 for the others.
    pub after: f32,
}

/// The face player starts the voice parked for a slot (`SoundEventInstance::Start` from `Update` 0x00850FB0, on the face's first
/// tick that is past local time 0), or, with `faceless`, no face was made for it and it goes by its own `after`.
#[derive(Message, Clone, Copy, Debug)]
pub struct StartVoice {
    pub slot: VoiceSlot,
    pub faceless: bool,
}

/// A looping face finished and begins again: its voice is stopped (`SoundEventInstance::Stop`, 0x008511D2) and is started once more
/// by the face's next first tick past time 0.
#[derive(Message, Clone, Copy, Debug)]
pub struct RestartVoice(pub VoiceSlot);

/// A voice began to sound in its slot, `seconds` long.
#[derive(Message, Clone, Copy, Debug)]
pub struct VoiceBegan {
    pub slot: VoiceSlot,
    pub seconds: f32,
}

/// Stops the voice of a slot.
#[derive(Message, Clone, Copy, Debug)]
pub struct Hush(pub VoiceSlot);

/// The face of the speaker whose voice of a slot is stopped is reset at once, not eased to rest over 2 s (`FacialAnimationPlayer::
/// CancelFadeOut` 0x0084E790, which `AnimBase::StopVoice` 0x00A5D360 calls after `StopAnimation` when its cancelFade is set): written
/// with the `Hush` or the `Speak` that stops the voice.
#[derive(Message, Clone, Copy, Debug)]
pub struct CancelFadeOut(pub VoiceSlot);

/// A voice playing, its slot's.
#[derive(Component)]
pub struct Speaking(pub VoiceSlot);

/// The clip a voice plays (`<bank>/<strref>_m.wav`), whose event's `#duck:` orders duck while it sounds (ducking.rs).
#[derive(Component, Clone, Debug)]
pub struct SpokenClip(pub String);

/// A voice played by the mixer as its event (`<bank>/VO/<strref>_m`), 3-D at its speaker where the event is: its voices, and
/// the script object whose emitter it follows.
#[derive(Component, Clone, Debug)]
pub struct MixerVoice {
    pub voices: Vec<crate::audio::mixer::VoiceId>,
    pub speaker: Option<u32>,
}

/// The voice event of a clip, `<bank>/VO/<line>` for the clip `<bank>/<line>.wav`.
fn voice_event_path(clip: &str) -> Option<String> {
    let (bank, line) = clip.trim_end_matches(".wav").split_once('/')?;
    Some(format!("{bank}/VO/{line}"))
}

pub struct SoundPlugin;

impl Plugin for SoundPlugin {
    fn build(&self, app: &mut App) {
        app.add_device_audio::<Pcm>()
            .add_message::<Speak>()
            .add_message::<Hush>()
            .add_message::<CancelFadeOut>()
            .add_message::<StartVoice>()
            .add_message::<RestartVoice>()
            .add_message::<VoiceBegan>()
            .add_systems(
                PostUpdate,
                (
                    speak,
                    hush_orphans,
                    follow_speakers.before(crate::audio::mixer::DriveSet),
                    reap_mixer_voices.after(crate::audio::mixer::DriveSet),
                ),
            );
    }
}

pub(crate) fn speak(
    mut commands: Commands,
    mut hushes: MessageReader<Hush>,
    mut speaks: MessageReader<Speak>,
    (mut starts, mut restarts, mut began): (
        MessageReader<StartVoice>,
        MessageReader<RestartVoice>,
        MessageWriter<VoiceBegan>,
    ),
    (mut parked, mut sounding): (Local<Vec<Speak>>, Local<Vec<Speak>>),
    playing: Query<(Entity, &Speaking, Option<&MixerVoice>)>,
    mut encoded: ResMut<Assets<AudioSource>>,
    mut pcm: ResMut<Assets<Pcm>>,
    volumes: Option<Res<crate::audio::mixer::Volumes>>,
    mut mixer: Option<ResMut<crate::audio::mixer::Mixer>>,
    listener: Option<Res<crate::audio::mixer::Listener>>,
    speakers: Query<(&crate::scripting::ScriptObject, &GlobalTransform)>,
    time: Res<Time>,
    mut waiting: Local<Vec<(f32, Speak)>>,
) {
    let _phase = daolib_sys::profile::phase("sys audio::speak");
    let dialog = volumes.map_or(1.0, |v| v.dialog);
    // The voices of each slot, those spawned this frame too (not yet in the query).
    let mut voices: Vec<(VoiceSlot, Entity, Vec<crate::audio::mixer::VoiceId>)> = playing
        .iter()
        .map(|(e, s, m)| (s.0, e, m.map(|m| m.voices.clone()).unwrap_or_default()))
        .collect();
    // A voice stopped is stopped as its event is (`StopVO` 0x00A5D360 deletes the content, which stops the event by its own
    // fade-out): the mixer's voices of it fade out, the others end with their entity.
    let stop = |slot: VoiceSlot,
                voices: &mut Vec<(VoiceSlot, Entity, Vec<crate::audio::mixer::VoiceId>)>,
                commands: &mut Commands,
                mixer: &mut Option<ResMut<crate::audio::mixer::Mixer>>| {
        voices.retain(|(s, e, ids)| {
            if *s == slot {
                commands.entity(*e).despawn();
                if let Some(mixer) = mixer.as_mut() {
                    for &v in ids {
                        mixer.stop_event(v);
                    }
                }
            }
            *s != slot
        });
    };
    for Hush(slot) in hushes.read() {
        stop(*slot, &mut voices, &mut commands, &mut mixer);
        waiting.retain(|(_, w)| w.slot != *slot);
        parked.retain(|p| p.slot != *slot);
        sounding.retain(|p| p.slot != *slot);
    }
    let now = time.elapsed_secs();
    // What has stopped sounding is not restarted.
    sounding.retain(|p| voices.iter().any(|(s, ..)| *s == p.slot));
    let mut due = Vec::new();
    for s in speaks.read() {
        stop(s.slot, &mut voices, &mut commands, &mut mixer);
        waiting.retain(|(_, w)| w.slot != s.slot);
        parked.retain(|p| p.slot != s.slot);
        sounding.retain(|p| p.slot != s.slot);
        if s.speaker.is_some() {
            parked.push(s.clone());
        } else if s.after > 0.0 {
            waiting.push((now + s.after, s.clone()));
        } else {
            due.push(s.clone());
        }
    }
    for RestartVoice(slot) in restarts.read() {
        stop(*slot, &mut voices, &mut commands, &mut mixer);
        if let Some(i) = sounding.iter().position(|p| p.slot == *slot) {
            parked.push(sounding.remove(i));
        }
    }
    for start in starts.read() {
        if let Some(i) = parked.iter().position(|p| p.slot == start.slot) {
            let s = parked.remove(i);
            if start.faceless && s.after > 0.0 {
                waiting.push((now + s.after, s));
            } else {
                due.push(s);
            }
        }
    }
    let heard = take_due(&mut waiting, now);
    for s in due.iter().chain(&heard) {
        debug!("voice {} ({:.2} s)", s.clip.name, s.clip.seconds);
        began.write(VoiceBegan {
            slot: s.slot,
            seconds: s.clip.seconds,
        });
        sounding.retain(|p| p.slot != s.slot);
        sounding.push(s.clone());
        // The line's event, played by the mixer: 3-D at its speaker where the event is, with the event's volume and category.
        // A line with no event of its name (the tone, a bank the projects lack) is played as a sound apart.
        if let (Some(mixer), Some(listener), Some(path)) =
            (mixer.as_mut(), listener.as_ref(), voice_event_path(&s.clip.name))
        {
            let at = s
                .speaker
                .and_then(|o| speakers.iter().find(|(so, _)| so.0 == o))
                .map_or(listener.at, |(_, g)| {
                    emitter_at(crate::audio::mixer::to_game(g.translation()))
                });
            if let Some(ids) = crate::audio::creature_sound::start_voice(mixer, listener, &path, at) {
                let entity = commands.spawn((
                    Speaking(s.slot),
                    SpokenClip(s.clip.name.clone()),
                    MixerVoice {
                        voices: ids.clone(),
                        speaker: s.speaker,
                    },
                ));
                voices.push((s.slot, entity.id(), ids));
                continue;
            }
        }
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
        voices.push((s.slot, entity.id(), Vec::new()));
    }
}

/// Where a speaker's voice is heard from: its position plus (0, 0, 1.8) (`PlayVO` 0x00A5DC05).
fn emitter_at(position: Vec3) -> Vec3 {
    position + Vec3::Z * crate::audio::creature_sound::VOICE_EMITTER_HEIGHT
}

/// The emitter follows its speaker: `AnimBase`'s position setters (0x00A5CD50, 0x00A5CDF0) store the object's position plus
/// 1.8 in z into the emitter whenever it changes.
fn follow_speakers(
    voices: Query<&MixerVoice>,
    speakers: Query<(&crate::scripting::ScriptObject, &GlobalTransform)>,
    mixer: Option<ResMut<crate::audio::mixer::Mixer>>,
) {
    let Some(mut mixer) = mixer else { return };
    for voice in &voices {
        let Some(object) = voice.speaker else { continue };
        let Some((_, g)) = speakers.iter().find(|(so, _)| so.0 == object) else {
            continue;
        };
        let at = emitter_at(crate::audio::mixer::to_game(g.translation()));
        for &v in &voice.voices {
            mixer.set_at(v, at);
        }
    }
}

/// A voice of the mixer that has ended ends its entity, as the sink's end does a voice of the other kind.
fn reap_mixer_voices(
    mut commands: Commands,
    voices: Query<(Entity, &MixerVoice)>,
    mixer: Option<Res<crate::audio::mixer::Mixer>>,
) {
    let Some(mixer) = mixer else { return };
    for (e, v) in &voices {
        if v.voices.iter().all(|id| !mixer.alive(*id)) {
            commands.entity(e).despawn();
        }
    }
}

/// The waiting voices whose time has come, taken from the list.
fn take_due(waiting: &mut Vec<(f32, Speak)>, now: f32) -> Vec<Speak> {
    let mut due = Vec::new();
    waiting.retain(|(at, s)| {
        let ready = *at <= now;
        if ready {
            due.push(s.clone());
        }
        !ready
    });
    due
}

/// A bark's voice outlives no bark: stopped once its entity is gone.
fn hush_orphans(
    mut commands: Commands,
    playing: Query<(Entity, &Speaking, Option<&MixerVoice>)>,
    alive: Query<()>,
    mixer: Option<ResMut<crate::audio::mixer::Mixer>>,
) {
    let _phase = daolib_sys::profile::phase("sys audio::hush_orphans");
    let mut mixer = mixer;
    for (e, s, m) in &playing {
        if let VoiceSlot::Bark(owner) = s.0
            && alive.get(owner).is_err()
        {
            commands.entity(e).despawn();
            if let (Some(mixer), Some(m)) = (mixer.as_mut(), m) {
                for &v in &m.voices {
                    mixer.stop_event(v);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A voice waiting for its start-up delay is heard when its time comes, and not before; the others go on waiting.
    #[test]
    fn a_waiting_voice_comes_at_its_time() {
        let speak = |name: &str| Speak {
            slot: VoiceSlot::Conversation,
            clip: VoiceClip {
                name: name.into(),
                seconds: 1.0,
                sound: Sound::Encoded(Arc::from(Vec::new())),
            },
            speaker: None,
            after: VOICE_START_UP,
        };
        let mut waiting = vec![(1.0, speak("a")), (2.0, speak("b"))];
        assert!(take_due(&mut waiting, 0.9).is_empty());
        let due = take_due(&mut waiting, 1.0);
        assert_eq!(due.iter().map(|s| s.clip.name.as_str()).collect::<Vec<_>>(), ["a"]);
        assert_eq!(waiting.len(), 1);
    }

    // PlayVO 0x00A5DA60 plays the event `<bank>/VO/<strref>_m` of a clip `<bank>/<strref>_m.wav`.
    #[test]
    fn a_clips_voice_event_is_its_banks_vo_group() {
        assert_eq!(
            voice_event_path("bhm100_jowan/36451_m.wav").as_deref(),
            Some("bhm100_jowan/VO/36451_m")
        );
        assert_eq!(voice_event_path("36667_m (tone)"), None);
    }

    // PlayVO 0x00A5DC05: the emitter is 1.8 m above the speaker (the double at 0x00AFEBA0), in the game's z.
    #[test]
    fn a_voices_emitter_sits_1_8_metres_above_its_speaker() {
        assert_eq!(emitter_at(Vec3::new(1.0, 2.0, 3.0)), Vec3::new(1.0, 2.0, 4.8));
    }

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
