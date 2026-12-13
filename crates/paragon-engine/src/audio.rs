//! Sound (#30): the plumbing Paragon plays the game's sound through, and the first of it, the
//! voice of conversation lines. dev/AUDIO.md is the plan; DAOLib dev/PARAGON_AUDIO.md what core is
//! asked to read.
//!
//! The game plays everything through FMOD Ex events (`.fev` projects over `.fsb` sample banks). A
//! line's voice is the event `<bank>/VO/<strref>_m` of its conversation's voice bank, or `_f` when
//! the party leader is female and that event exists (0x007F2B70); the face is `<strref>_m.fxe` or `_f`, as the event.
//! Most lines have no event of their own and are played by the template of their project that lists them (`Resolve`
//! 0x005BA530: VOconversation, VOambient, VOambient_ss, VOnarration). The event is played by the mixer as `PlayVO`
//! (0x00A5DA60) plays it, 3-D at its speaker with the event's volume, category and rolloff ([`speak`],
//! `creature_sound::start_voice`; the `#music:` order of the line's event is gamesound.rs's).
//!
//! The test tone, which no event plays, is played apart by Bevy's audio (bevy_audio over rodio) as samples made in
//! code, [`Pcm`]. A line's time comes from its sample's length in the bank, not from the sound playing, so a machine
//! without an audio device times lines as one with does.
//!
//! PARAGON_VOICE chooses where voice comes from: the install's banks unless it says `off` (none:
//! every line as one without voice) or `tone` (a tone of 1.5 s for every line, for trying the
//! plumbing without the game's banks).

use crate::vector::{ToCore, ToGlam};
pub mod ambience;
pub mod audio_device;
pub mod creature_sound;
pub mod ducking;
pub mod effect_sounds;
pub mod gamesound;
pub mod mixer;
pub mod music;
pub mod occlusion;
pub mod reverb;
pub mod soundbank;

use crate::audio::audio_device::AddDeviceAudio;
use bevy::audio::{ChannelCount, Decodable, SampleRate, Source};
use bevy::prelude::*;
use paragon_core::audio::voice_play::voice_event_path;
use paragon_data::sound_files::Bank;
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

/// A line's voice, found: its sample's name and its length (the line is played as its event, by the mixer); the test
/// tone has its samples, played apart.
#[derive(Clone, Debug)]
pub struct VoiceClip {
    pub name: String,
    pub seconds: f32,
    /// PARAGON_VOICE=tone's samples, which no event plays; none for a line of the install's banks.
    pub tone: Option<Pcm>,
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
            tone: Some(self.0.clone()),
        })
    }
}

/// The folders of the install's voice projects and banks (`<bank>.fev`, `<bank>.fsb`), prioritizing the active
/// `campaign` and its mounted `packages` (e.g. `core_ep1` for Awakening) ahead of base `single player`,
/// `packages/core`, and other installed add-ins.
pub(crate) fn voice_folders_for_campaign(game: &Path, campaign: &str, packages: &[String]) -> Vec<PathBuf> {
    let voice = paragon_assets::voice();
    let mut folders: Vec<PathBuf> = Vec::new();
    let mut push_unique = |path: PathBuf| {
        if path.is_dir() && !folders.contains(&path) {
            folders.push(path);
        }
    };
    let camp = campaign.trim();
    let is_base = camp.is_empty() || camp.eq_ignore_ascii_case("single player");
    if !is_base {
        let lower = camp.to_ascii_lowercase();
        for rel in [
            format!("Addins/{lower}/module/audio/vo/{voice}/vo"),
            format!("Addins/{lower}/core/audio/vo/{voice}/vo"),
            format!("modules/{lower}/audio/vo/{voice}/vo"),
        ] {
            push_unique(game.join(rel));
        }
    }
    for pkg in packages {
        push_unique(game.join(format!("packages/{}/audio/vo/{voice}/vo", pkg.to_ascii_lowercase())));
    }
    for rel in [
        format!("modules/single player/audio/vo/{voice}/vo"),
        format!("packages/core/audio/vo/{voice}/vo"),
    ] {
        push_unique(game.join(rel));
    }
    let in_addin = [
        format!("module/audio/vo/{voice}/vo"),
        format!("core/audio/vo/{voice}/vo"),
    ];
    for root in ["Addins", "Offers"] {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(game.join(root))
            .into_iter()
            .flatten()
            .flatten()
            .flat_map(|e| in_addin.iter().map(move |f| e.path().join(f)))
            .filter(|f| f.is_dir())
            .collect();
        entries.sort();
        for path in entries {
            push_unique(path);
        }
    }
    folders
}

/// The install's VO banks (paragon-formats' reader) in [`voice_folders_for_campaign`], each opened once: a line's
/// sample found by its name, for its length.
pub struct InstallVoices {
    folders: Vec<PathBuf>,
    banks: Mutex<HashMap<String, Option<Arc<Bank>>>>,
}

impl InstallVoices {
    pub fn new(game: &Path) -> Self {
        Self::for_campaign(game, &paragon_assets::campaign(), &[])
    }

    pub(crate) fn for_campaign(game: &Path, campaign: &str, packages: &[String]) -> Self {
        Self {
            folders: voice_folders_for_campaign(game, campaign, packages),
            banks: Mutex::default(),
        }
    }

    fn bank(&self, folder: &Path, name: &str) -> Option<Arc<Bank>> {
        let lower = name.to_ascii_lowercase();
        let key = format!("{}|{lower}", folder.display());
        let mut banks = self.banks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        banks
            .entry(key)
            .or_insert_with(|| {
                let lower_path = folder.join(format!("{lower}.fsb"));
                let path = if lower_path.exists() {
                    lower_path
                } else {
                    let exact = folder.join(format!("{name}.fsb"));
                    if !exact.exists() {
                        return None;
                    }
                    exact
                };
                Bank::open(&path)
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
        // `BuildVoiceOverName` (core's `build_voice_over_name`): the `_f` line where the leader is female and the bank
        // has its event, which is its sample here (`<line>.wav`, the event path's last part); else `_m`, not looked
        // for.
        let sample_of = |line: &str| format!("{line}.wav");
        let has = |name: &str| {
            self.folders
                .iter()
                .any(|f| self.bank(f, bank).is_some_and(|b| b.find(name).is_some()))
        };
        let chosen = paragon_core::conversation::voice::build_voice_over_name(bank, strref, female, |event| {
            has(&sample_of(event.rsplit('/').next().unwrap_or(event)))
        });
        let name = sample_of(&chosen.line);
        self.folders.iter().find_map(|folder| {
            let b = self.bank(folder, bank)?;
            let sample = &b.bank.samples[b.find(&name)?];
            Some(VoiceClip {
                name: format!("{bank}/{name}"),
                seconds: paragon_data::sound_files::seconds(sample),
                tone: None,
            })
        })
    }
}

/// The voice source in use.
#[derive(Resource, Clone)]
pub struct Voices(pub Arc<dyn VoiceSource>);

impl Voices {
    /// As PARAGON_VOICE says: `off`, `tone`, else the install's banks.
    pub fn from_env(game: &Path) -> Self {
        Self::new(
            game,
            crate::settings::Voice::parse(std::env::var("PARAGON_VOICE").ok().as_deref()),
        )
    }

    pub(crate) fn new(game: &Path, voice: crate::settings::Voice) -> Self {
        Self::for_campaign(game, voice, &paragon_assets::campaign(), &[])
    }

    pub(crate) fn for_campaign(
        game: &Path,
        voice: crate::settings::Voice,
        campaign: &str,
        packages: &[String],
    ) -> Self {
        use crate::settings::Voice;
        match voice {
            Voice::Off => Self(Arc::new(Silent)),
            Voice::Tone => Self(Arc::new(Tone(Pcm::tone(330.0, 1.5, 24_000)))),
            Voice::Install => Self(Arc::new(InstallVoices::for_campaign(game, campaign, packages))),
        }
    }

    pub fn voice(&self, bank: &str, strref: u32, female: bool) -> Option<VoiceClip> {
        self.0.voice(bank, strref, female)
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
    /// The script object that speaks it, whose face moves with it (face.rs), where it has one. A voice with a speaker
    /// waits for its speaker's face to start it ([`StartVoice`]), as `FacialAnimationPlayer::Update` 0x00850FB0 starts
    /// the voice it has attached; one with none is heard at once (`PlayVoice` 0x00A5DA60 starts it in its own call,
    /// 0x00A5DCFB, as does a cut line's first run, 0x007CF9E9, with no face).
    pub speaker: Option<u32>,
    /// The reverb preset its event is given (`SoundEventInstance::SetReverbPresetName` 0x005B69A0), empty for none: a
    /// cut's line sets the one of its actor's place at its start (`ActionSpeakLine::Update`, CALL 0x007CF913).
    pub reverb: String,
    /// `AnimBase::PlayVoice`'s keepPrevious (0x00A5DA60) where the voice is one it makes: a conversation's line clear
    /// (0x0068E8EF), a sound set's and an ambient line's set (0x0069FF40, 0x006FE6F6). None for a cut's line, which
    /// `ActionSpeakLine::Update` (0x007CF840) starts itself and which stops no other instance of its event.
    pub keep_previous: Option<bool>,
}

/// The face player starts the voice parked for a slot (`SoundEventInstance::Start` from `Update` 0x00850FB0, on the
/// face's first tick that is past local time 0), or, where no face was made for it, `PlayVoice`'s own `Start`
/// (0x00A5DCFB) at once.
#[derive(Message, Clone, Copy, Debug)]
pub struct StartVoice {
    pub slot: VoiceSlot,
}

/// A looping face finished and begins again: its voice is stopped (`SoundEventInstance::Stop`, 0x008511D2) and is
/// started once more by the face's next first tick past time 0.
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

/// The face of the speaker whose voice of a slot is stopped is reset at once, not eased to rest over 2 s
/// (`FacialAnimationPlayer:: CancelFadeOut` 0x0084E790, which `AnimBase::StopVoice` 0x00A5D360 calls after
/// `StopAnimation` when its cancelFade is set): written with the `Hush` or the `Speak` that stops the voice.
#[derive(Message, Clone, Copy, Debug)]
pub struct CancelFadeOut(pub VoiceSlot);

/// A voice playing, its slot's.
#[derive(Component)]
pub struct Speaking(pub VoiceSlot);

/// The script object currently speaking a voice entity, used to enforce one voice per speaking model across
/// sound-set cries, ambient barks, and conversation dialogue without interrupting other actors.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceSpeaker(pub u32);

/// A voice played by the mixer as its event (`<bank>/VO/<strref>_m`), 3-D at its speaker where the event is: its
/// voices, and the script object whose emitter it follows.
#[derive(Component, Clone, Debug)]
pub struct MixerVoice {
    pub voices: Vec<crate::audio::mixer::VoiceId>,
    pub speaker: Option<u32>,
    /// Whether it was put at the listener, its speaker's model's voice-at-listener byte set
    /// ([`paragon_core::game_modes::chargen::gui_paperdoll::paper_creature_voice_at_listener`]): it then follows no one
    /// ([`paragon_core::audio::voice_play::voice_follows_model`]).
    pub at_listener: bool,
}

pub(crate) fn register_sound(app: &mut App) {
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
                // The speakers' places are read once the frame's transforms are propagated: a speaker drawn, moved
                // or put in its place this frame is heard where it stands (crate::transforms), not at the origin or
                // a frame behind; the mixer's drive, after it, hears the voices placed.
                paper_creature
                    .pipe(speak)
                    .in_set(SpeakSet)
                    .after(TransformSystems::Propagate),
                hush_orphans,
                follow_speakers
                    .before(crate::audio::mixer::DriveSet)
                    .after(TransformSystems::Propagate),
                reap_mixer_voices.after(crate::audio::mixer::DriveSet),
            ),
        );
}

/// The paper creature, the hero (gui.rs's `GUI.TestSoundSet`), while character creation's paperdoll has its figure
/// made: read from the rules' world for [`speak`].
fn paper_creature(
    hero: Option<Res<paragon_core::world::ActiveHero>>,
    paper: Query<(), With<crate::world::level::figures::Paperdoll>>,
) -> Option<u32> {
    hero.filter(|_| !paper.is_empty()).map(|hero| hero.0)
}

/// [`speak`] with the paper creature it is piped from, which the faces' clips begin before: a piped system is named by
/// a set, as a system with an input or an output is no set of its own.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct SpeakSet;

/// Persistent and per-frame scratch buffers for [`speak`], avoiding per-frame heap allocations.
#[derive(Default)]
pub(crate) struct SpeakScratch {
    parked: Vec<Speak>,
    sounding: Vec<Speak>,
    due: Vec<Speak>,
    stopped: Vec<Entity>,
}

impl SpeakScratch {
    fn clear(&mut self) {
        self.parked.clear();
        self.sounding.clear();
        self.due.clear();
        self.stopped.clear();
    }
}

pub(crate) fn speak(
    In(paper_creature): In<Option<u32>>,
    mut commands: Commands,
    mut hushes: MessageReader<Hush>,
    mut speaks: MessageReader<Speak>,
    (mut starts, mut restarts, mut began): (
        MessageReader<StartVoice>,
        MessageReader<RestartVoice>,
        MessageWriter<VoiceBegan>,
    ),
    mut state: Local<SpeakScratch>,
    playing: Query<(Entity, &Speaking, Option<&VoiceSpeaker>, Option<&MixerVoice>)>,
    mut pcm: ResMut<Assets<Pcm>>,
    volumes: Option<Res<crate::audio::mixer::Volumes>>,
    mut mixer: Option<ResMut<crate::audio::mixer::Mixer>>,
    listener: Option<Res<crate::audio::mixer::Listener>>,
    speakers: Query<&GlobalTransform>,
    objects: crate::scripting::ObjectDrawings,
    #[cfg(feature = "gui")] stage: Query<(Entity, &crate::ui::picker_stage::PickerClone)>,
    (rules_replaced, alive, faces): (
        Option<Res<crate::scripting::rules::RulesReplaced>>,
        Query<()>,
        Query<(), With<crate::creature::face::FacePlay>>,
    ),
) {
    let _phase = paragon_assets::profile::phase("sys audio::speak");
    let speaker_entity = |who: u32| -> Option<Entity> {
        #[cfg(feature = "gui")]
        if let Some((e, _)) = stage.iter().find(|(_, c)| c.0 == who) {
            return Some(e);
        }
        objects.entity(who)
    };
    let state = &mut *state;
    if rules_replaced.as_ref().is_some_and(DetectChanges::is_changed) {
        state.clear();
    }
    if !state.parked.is_empty() {
        state.parked.retain(|p| {
            if let VoiceSlot::Bark(owner) = p.slot
                && alive.get(owner).is_err()
            {
                return false;
            }
            if let Some(speaker) = p.speaker
                && speaker_entity(speaker).is_none_or(|e| !faces.contains(e))
            {
                return false;
            }
            true
        });
    }
    if hushes.is_empty() && speaks.is_empty() && restarts.is_empty() && starts.is_empty() {
        if !state.sounding.is_empty() {
            state
                .sounding
                .retain(|p| playing.iter().any(|(_, s, _, _)| s.0 == p.slot));
        }
        return;
    }
    let dialog = volumes.map_or(1.0, |v| v.dialog);
    state.stopped.clear();
    state.due.clear();
    // A voice stopped is stopped as its event is (`StopVO` 0x00A5D360 deletes the content, which stops the event by its
    // own fade-out): the mixer's voices of it fade out, the others end with their entity.
    let stop_where = |matches: &dyn Fn(&Speaking, Option<&VoiceSpeaker>) -> bool,
                      stopped: &mut Vec<Entity>,
                      commands: &mut Commands,
                      mixer: &mut Option<ResMut<crate::audio::mixer::Mixer>>| {
        for (e, s, speaker, m) in &playing {
            if !stopped.contains(&e) && matches(s, speaker) {
                stopped.push(e);
                // A bark's voice may be gone already, its bark ended this frame (`hush_orphans`).
                commands.entity(e).try_despawn();
                if let (Some(mixer), Some(m)) = (mixer.as_mut(), m) {
                    for &v in &m.voices {
                        mixer.stop_event(v);
                    }
                }
            }
        }
    };
    let same_voice = |slot: VoiceSlot, speaker: Option<u32>, s: &Speaking, active_speaker: Option<&VoiceSpeaker>| {
        s.0 == slot || speaker.is_some_and(|who| active_speaker == Some(&VoiceSpeaker(who)))
    };
    for Hush(slot) in hushes.read() {
        let slot = *slot;
        stop_where(&|s, _| s.0 == slot, &mut state.stopped, &mut commands, &mut mixer);
        state.parked.retain(|p| p.slot != slot);
        state.sounding.retain(|p| p.slot != slot);
    }
    // What has stopped sounding is not restarted.
    if !state.sounding.is_empty() {
        state.sounding.retain(|p| {
            playing
                .iter()
                .any(|(e, s, _, _)| !state.stopped.contains(&e) && s.0 == p.slot)
        });
    }
    for s in speaks.read() {
        let matches_request = |other_slot: VoiceSlot, other_speaker: Option<u32>| {
            other_slot == s.slot || s.speaker.is_some_and(|who| other_speaker == Some(who))
        };
        let previous_playing = playing.iter().any(|(e, active_slot, active_speaker, _)| {
            !state.stopped.contains(&e) && same_voice(s.slot, s.speaker, active_slot, active_speaker)
        }) || state.parked.iter().any(|p| matches_request(p.slot, p.speaker))
            || state.due.iter().any(|p| matches_request(p.slot, p.speaker));
        // `PlayVoice` 0x00A5DA60 checks the speaking model's active voice across all slots: when `keep_previous` is
        // set, an active voice refuses the new one without stopping anything; when not keeping, the speaker's (and
        // slot's) previous voice and any matching event instances are stopped before the new voice starts.
        if let Some(keep_previous) = s.keep_previous {
            let path = voice_event_path(&s.clip.name);
            let resolves = match (mixer.as_deref(), path.as_deref()) {
                (Some(mixer), Some(path)) => mixer.bank.event(path).is_some_and(|e| !mixer.refuses_ambient_vo(&e)),
                _ => true,
            };
            let order = paragon_core::audio::voice_play::play_voice(keep_previous, previous_playing, resolves);
            if order.stop_previous {
                stop_where(
                    &|active_slot, active_speaker| same_voice(s.slot, s.speaker, active_slot, active_speaker),
                    &mut state.stopped,
                    &mut commands,
                    &mut mixer,
                );
                state.parked.retain(|p| !matches_request(p.slot, p.speaker));
                state.sounding.retain(|p| !matches_request(p.slot, p.speaker));
                state.due.retain(|p| !matches_request(p.slot, p.speaker));
                if let (Some(mixer), Some(path)) = (mixer.as_mut(), path.as_deref()) {
                    mixer.stop_sound(path);
                }
            }
            if !order.start {
                continue;
            }
        } else {
            stop_where(
                &|active_slot, active_speaker| same_voice(s.slot, s.speaker, active_slot, active_speaker),
                &mut state.stopped,
                &mut commands,
                &mut mixer,
            );
            state.parked.retain(|p| !matches_request(p.slot, p.speaker));
            state.sounding.retain(|p| !matches_request(p.slot, p.speaker));
            state.due.retain(|p| !matches_request(p.slot, p.speaker));
        }
        if s.speaker.is_some() {
            state.parked.push(s.clone());
        } else {
            state.due.push(s.clone());
        }
    }
    for RestartVoice(slot) in restarts.read() {
        let slot = *slot;
        stop_where(&|s, _| s.0 == slot, &mut state.stopped, &mut commands, &mut mixer);
        if let Some(i) = state.sounding.iter().position(|p| p.slot == slot) {
            state.parked.push(state.sounding.remove(i));
        }
    }
    for start in starts.read() {
        if let Some(i) = state.parked.iter().position(|p| p.slot == start.slot) {
            state.due.push(state.parked.remove(i));
        }
    }
    for s in state.due.drain(..) {
        debug!("voice {} ({:.2} s)", s.clip.name, s.clip.seconds);
        began.write(VoiceBegan {
            slot: s.slot,
            seconds: s.clip.seconds,
        });
        state.sounding.retain(|p| p.slot != s.slot);
        // The line's event, its own or its project's template that lists it, played by the mixer: 3-D at its speaker
        // where the event is, with the event's volume and category. A line whose event does not resolve is not heard
        // (`PlayVoice` starts nothing, 0x00A5DB1E); the test tone, which no event plays, is played apart.
        if let (Some(mixer), Some(listener), Some(path)) =
            (mixer.as_mut(), listener.as_ref(), voice_event_path(&s.clip.name))
        {
            // `PlayVoice` 0x00A5DA60 places the emitter at `GetPosition` (0x00A5D9B0) + (0, 0, 1.8); a speaker with no
            // model gives (0, 0, 0), so its voice is 3-D at (0, 0, 1.8). The paper creature's model has its
            // `voiceAtListener` byte (+0x1A8) set (`CommandApplyMorph::Execute` 0x007C1390 at 0x007C1492), so its voice
            // is at the listener.
            let at_listener = paragon_core::game_modes::chargen::gui_paperdoll::paper_creature_voice_at_listener(
                s.speaker,
                paper_creature,
            );
            let position = s
                .speaker
                .and_then(|o| speakers.get(speaker_entity(o)?).ok())
                .map_or(Vec3::ZERO, |g| crate::coords::to_game(g.translation()));
            let at =
                paragon_core::audio::voice_play::play_voice_emitter(position.core(), at_listener, listener.at.core())
                    .glam();
            // `PlayVoice`, from a line, a sound set's voice (CALL 0x0069FF54) or an ambient line (CALL 0x006FE71B).
            let started = crate::audio::creature_sound::start_voice(mixer, listener, &path, at, &s.reverb); // CALL 0x0068E916
            if let Some(ids) = started {
                let mut entity = commands.spawn((
                    Speaking(s.slot),
                    MixerVoice {
                        voices: ids,
                        speaker: s.speaker,
                        at_listener,
                    },
                ));
                if let Some(who) = s.speaker {
                    entity.insert(VoiceSpeaker(who));
                }
                state.sounding.push(s);
                continue;
            }
        }
        if let Some(tone) = &s.clip.tone {
            let mut entity = commands.spawn((
                Speaking(s.slot),
                PlaybackSettings::DESPAWN.with_volume(bevy::audio::Volume::Linear(dialog)),
                AudioPlayer::<Pcm>(pcm.add(tone.clone())),
            ));
            if let Some(who) = s.speaker {
                entity.insert(VoiceSpeaker(who));
            }
        }
        state.sounding.push(s);
    }
}

/// The emitter follows its speaker: `AnimBase`'s position setters (0x00A5CD50, 0x00A5CDF0) store the object's position
/// plus 1.8 in z into the emitter whenever it changes.
fn follow_speakers(
    voices: Query<&MixerVoice>,
    speakers: Query<&GlobalTransform>,
    objects: crate::scripting::ObjectDrawings,
    #[cfg(feature = "gui")] stage: Query<(Entity, &crate::ui::picker_stage::PickerClone)>,
    mixer: Option<ResMut<crate::audio::mixer::Mixer>>,
) {
    let Some(mut mixer) = mixer else { return };
    for voice in &voices {
        // But for a voice put at the listener (the +0x1A8 test at 0x00A5CD85).
        if !paragon_core::audio::voice_play::voice_follows_model(voice.at_listener) {
            continue;
        }
        let Some(object) = voice.speaker else { continue };
        #[cfg(feature = "gui")]
        let target = stage
            .iter()
            .find(|(_, c)| c.0 == object)
            .map(|(e, _)| e)
            .or_else(|| objects.entity(object));
        #[cfg(not(feature = "gui"))]
        let target = objects.entity(object);
        let Some(g) = target.and_then(|e| speakers.get(e).ok()) else {
            continue;
        };
        // Its position plus (0, 0, 1.8), as `PlayVO` places it (0x00A5DC05).
        let at = paragon_core::audio::voice_play::emitter_at(crate::coords::to_game(g.translation()).core()).glam();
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

/// A bark's voice outlives no bark: stopped once its entity is gone.
fn hush_orphans(
    mut commands: Commands,
    playing: Query<(Entity, &Speaking, Option<&MixerVoice>)>,
    alive: Query<()>,
    mut mixer: Option<ResMut<crate::audio::mixer::Mixer>>,
) {
    let _phase = paragon_assets::profile::phase("sys audio::hush_orphans");
    for (e, s, m) in &playing {
        if let VoiceSlot::Bark(owner) = s.0
            && alive.get(owner).is_err()
        {
            // Its bark's end may have hushed it this frame too (`speak`).
            commands.entity(e).try_despawn();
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
    /// Jowan's first line found by its name, and the wave its event plays (through its project's VOconversation
    /// template, `Resolve` 0x005BA530) decoded to as many samples as its header says.
    #[test]
    fn a_line_of_the_mage_origin_decodes_from_its_bank() {
        let Some(game) = crate::test_support::game() else {
            return;
        };
        let voices = InstallVoices::new(&game);
        let clip = voices.voice("bhm100_jowan", 36667, false).expect("Jowan's line 0");
        assert_eq!(clip.name, "bhm100_jowan/36667_m.wav");
        assert!(clip.tone.is_none(), "played as its event, not apart");
        let bank = crate::audio::soundbank::SoundBank::new(&game);
        let path = paragon_core::audio::voice_play::voice_event_path(&clip.name).expect("a voice event");
        let event = bank.event(&path).expect("the line's event");
        let part = &crate::audio::soundbank::parts(&event, &[("(distance)", 0.0)])[0];
        let mut rng = crate::audio::soundbank::AudioRng::default();
        let pcm = bank
            .load(&part.entries[part.pick(None, &mut rng).expect("its entry")].0)
            .expect("decoded");
        assert_eq!((pcm.rate, pcm.channels), (24_000, 1));
        let decoded = pcm.seconds();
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

    #[test]
    fn switching_between_bark_and_dialogue_keeps_one_voice_per_speaker_without_interrupting_other_actors() {
        const ACTOR_A: u32 = 101;
        const ACTOR_B: u32 = 202;
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.init_resource::<Assets<Pcm>>()
            .add_message::<Speak>()
            .add_message::<Hush>()
            .add_message::<StartVoice>()
            .add_message::<RestartVoice>()
            .add_message::<VoiceBegan>()
            .add_systems(Update, paper_creature.pipe(speak));

        let clip = |name: &str| VoiceClip {
            name: name.to_owned(),
            seconds: 1.5,
            tone: Some(Pcm::tone(330.0, 1.5, 24_000)),
        };
        let bark_a = app.world_mut().spawn_empty().id();
        let bark_b = app.world_mut().spawn_empty().id();
        let bark_a2 = app.world_mut().spawn_empty().id();

        // 1. Both actors start barks simultaneously.
        app.world_mut().write_message(Speak {
            slot: VoiceSlot::Bark(bark_a),
            clip: clip("bank/1_m.wav"),
            speaker: Some(ACTOR_A),
            reverb: String::new(),
            keep_previous: Some(true),
        });
        app.world_mut().write_message(StartVoice {
            slot: VoiceSlot::Bark(bark_a),
        });
        app.world_mut().write_message(Speak {
            slot: VoiceSlot::Bark(bark_b),
            clip: clip("bank/2_m.wav"),
            speaker: Some(ACTOR_B),
            reverb: String::new(),
            keep_previous: Some(true),
        });
        app.world_mut().write_message(StartVoice {
            slot: VoiceSlot::Bark(bark_b),
        });
        app.update();

        let active = |app: &mut App| -> Vec<(VoiceSlot, Option<u32>)> {
            let mut q = app.world_mut().query::<(&Speaking, Option<&VoiceSpeaker>)>();
            q.iter(app.world()).map(|(s, sp)| (s.0, sp.map(|v| v.0))).collect()
        };
        let voices = active(&mut app);
        assert_eq!(voices.len(), 2);
        assert!(voices.contains(&(VoiceSlot::Bark(bark_a), Some(ACTOR_A))));
        assert!(voices.contains(&(VoiceSlot::Bark(bark_b), Some(ACTOR_B))));

        // 2. Actor A switches from its bark to a conversation line: Actor A's bark is interrupted,
        //    while Actor B's bark keeps playing.
        app.world_mut().write_message(Speak {
            slot: VoiceSlot::Conversation,
            clip: clip("bank/3_m.wav"),
            speaker: Some(ACTOR_A),
            reverb: String::new(),
            keep_previous: Some(false),
        });
        app.world_mut().write_message(StartVoice {
            slot: VoiceSlot::Conversation,
        });
        app.update();

        let voices = active(&mut app);
        assert_eq!(voices.len(), 2, "each actor has exactly one voice: {voices:?}");
        assert!(voices.contains(&(VoiceSlot::Conversation, Some(ACTOR_A))));
        assert!(voices.contains(&(VoiceSlot::Bark(bark_b), Some(ACTOR_B))));
        assert!(!voices.contains(&(VoiceSlot::Bark(bark_a), Some(ACTOR_A))));

        // 3. While Actor A speaks in dialogue, an ambient bark with keep_previous=true for Actor A
        //    is refused instead of starting a second voice on Actor A.
        app.world_mut().write_message(Speak {
            slot: VoiceSlot::Bark(bark_a2),
            clip: clip("bank/4_m.wav"),
            speaker: Some(ACTOR_A),
            reverb: String::new(),
            keep_previous: Some(true),
        });
        app.world_mut().write_message(StartVoice {
            slot: VoiceSlot::Bark(bark_a2),
        });
        app.update();

        let voices = active(&mut app);
        assert_eq!(voices.len(), 2, "refused bark must not add a second voice: {voices:?}");
        assert!(voices.contains(&(VoiceSlot::Conversation, Some(ACTOR_A))));
        assert!(voices.contains(&(VoiceSlot::Bark(bark_b), Some(ACTOR_B))));
    }

    #[test]
    fn despawned_or_unfaced_parked_bark_and_rules_replaced_do_not_mute_future_barks() {
        const ACTOR_A: u32 = 101;
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.init_resource::<Assets<Pcm>>()
            .init_resource::<crate::scripting::rules::RulesReplaced>()
            .add_message::<Speak>()
            .add_message::<Hush>()
            .add_message::<StartVoice>()
            .add_message::<RestartVoice>()
            .add_message::<VoiceBegan>()
            .add_systems(Update, paper_creature.pipe(speak));

        let clip = |name: &str| VoiceClip {
            name: name.to_owned(),
            seconds: 1.5,
            tone: Some(Pcm::tone(330.0, 1.5, 24_000)),
        };
        let active_slots = |app: &mut App| -> Vec<VoiceSlot> {
            let mut q = app.world_mut().query::<&Speaking>();
            q.iter(app.world()).map(|s| s.0).collect()
        };

        // 1. Park a bark in pre-roll (no StartVoice), despawn its owner entity, then run an idle frame
        //    (early-return path with zero messages). The stale parked entry must be pruned so a subsequent
        //    keep_previous=true bark for the same speaker is not permanently muted.
        let dead_bark = app.world_mut().spawn_empty().id();
        app.world_mut().write_message(Speak {
            slot: VoiceSlot::Bark(dead_bark),
            clip: clip("bank/1_m.wav"),
            speaker: Some(ACTOR_A),
            reverb: String::new(),
            keep_previous: Some(true),
        });
        app.update();
        assert!(active_slots(&mut app).is_empty());

        app.world_mut().despawn(dead_bark);
        app.update();

        let next_bark = app.world_mut().spawn_empty().id();
        app.world_mut().write_message(Speak {
            slot: VoiceSlot::Bark(next_bark),
            clip: clip("bank/2_m.wav"),
            speaker: Some(ACTOR_A),
            reverb: String::new(),
            keep_previous: Some(true),
        });
        app.world_mut().write_message(StartVoice {
            slot: VoiceSlot::Bark(next_bark),
        });
        app.update();
        assert_eq!(active_slots(&mut app), [VoiceSlot::Bark(next_bark)]);

        // 2. RulesReplaced clears any parked entry on save reload / module unload.
        app.world_mut().write_message(Hush(VoiceSlot::Bark(next_bark)));
        app.update();
        assert!(active_slots(&mut app).is_empty());

        let pre_reload_bark = app.world_mut().spawn_empty().id();
        app.world_mut().write_message(Speak {
            slot: VoiceSlot::Bark(pre_reload_bark),
            clip: clip("bank/3_m.wav"),
            speaker: Some(ACTOR_A),
            reverb: String::new(),
            keep_previous: Some(true),
        });
        app.update();

        app.world_mut()
            .resource_mut::<crate::scripting::rules::RulesReplaced>()
            .0 += 1;
        let post_reload_bark = app.world_mut().spawn_empty().id();
        app.world_mut().write_message(Speak {
            slot: VoiceSlot::Bark(post_reload_bark),
            clip: clip("bank/4_m.wav"),
            speaker: Some(ACTOR_A),
            reverb: String::new(),
            keep_previous: Some(true),
        });
        app.world_mut().write_message(StartVoice {
            slot: VoiceSlot::Bark(post_reload_bark),
        });
        app.update();
        assert_eq!(active_slots(&mut app), [VoiceSlot::Bark(post_reload_bark)]);
    }
}
