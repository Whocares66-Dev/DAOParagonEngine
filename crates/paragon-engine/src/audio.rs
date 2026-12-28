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
use paragon_core::audio::voice_play::VoiceOverName;
use std::path::Path;
use std::sync::Arc;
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

/// The face uses the unsigned line name. The mixer uses the event selected with the signed
/// string reference, including a template's selected line. A standalone sample can supply timing
/// without a project, and a sound-set event can play without a matching sample.
#[derive(Clone, Debug)]
pub struct VoiceClip {
    pub line: String,
    pub event: Option<Arc<soundbank::EventRef>>,
    pub seconds: f32,
    /// PARAGON_VOICE=tone's samples, which no event plays; none for a line of the install's banks.
    pub tone: Option<Pcm>,
}

/// Where a line's voice comes from: the line's string reference in its conversation's voice bank,
/// the female variant first when the hero is female.
pub trait VoiceSource: Send + Sync + 'static {
    fn voice(&self, bank: &str, strref: u32, female: bool) -> Option<VoiceClip>;

    /// Monster cries can select any wave from an event. They use the mixer's project even
    /// when the dialogue voice bank is disabled.
    fn sound_set_voice(&self, bank: &soundbank::SoundBank, set: &str, name: VoiceOverName) -> Option<VoiceClip> {
        bank.voice_clip(set, name, true)
    }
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
        (!bank.is_empty() && strref != u32::MAX).then(|| self.clip(format!("{strref}_m")))
    }

    fn sound_set_voice(&self, _: &soundbank::SoundBank, _: &str, name: VoiceOverName) -> Option<VoiceClip> {
        Some(self.clip(name.line))
    }
}

impl Tone {
    fn clip(&self, line: String) -> VoiceClip {
        VoiceClip {
            line,
            event: None,
            seconds: self.0.seconds(),
            tone: Some(self.0.clone()),
        }
    }
}

/// Standalone dialogue timing uses the same campaign index and bank lookup as playback.
pub use soundbank::SoundBank as InstallVoices;

/// The voice source in use.
#[derive(Resource, Clone)]
pub struct Voices(pub Arc<dyn VoiceSource>);

impl Voices {
    /// Default test tone `(hz, seconds, rate)` for `PARAGON_VOICE=tone`.
    const TEST_TONE: (f32, f32, u32) = (330.0, 1.5, 24_000);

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

    fn of(voice: crate::settings::Voice, install: impl FnOnce() -> InstallVoices) -> Self {
        use crate::settings::Voice;
        match voice {
            Voice::Off => Self(Arc::new(Silent)),
            Voice::Tone => {
                let (hz, seconds, rate) = Self::TEST_TONE;
                Self(Arc::new(Tone(Pcm::tone(hz, seconds, rate))))
            }
            Voice::Install => Self(Arc::new(install())),
        }
    }

    pub(crate) fn from_install(voice: crate::settings::Voice, index: Arc<paragon_assets::Index>) -> Self {
        Self::of(voice, || InstallVoices::from_install(index))
    }

    pub(crate) fn for_campaign(
        game: &Path,
        voice: crate::settings::Voice,
        campaign: &str,
        packages: &[String],
    ) -> Self {
        Self::of(voice, || InstallVoices::for_campaign(game, campaign, packages))
    }

    pub fn voice(&self, bank: &str, strref: u32, female: bool) -> Option<VoiceClip> {
        self.0.voice(bank, strref, female)
    }
}

/// Who a voice belongs to: the conversation playing, a cutscene actor's spoken line (keyed by actor index so
/// overlapping `ActionSpeakLine` speakers play concurrently, `DAODecomp/src/Conversation/Cutscene.cpp:1660-1772`),
/// or a bark (its entity). A slot holds one voice; a new one replaces it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VoiceSlot {
    Conversation,
    /// A script cutscene's spoken lines (ASLN), keyed by actor index.
    Cutscene(usize),
    /// A dialogue line cut's spoken lines (ASLN), keyed by actor index.
    LineCut(usize),
    Bark(Entity),
}

impl VoiceSlot {
    /// The voice slot for a cutscene actor's spoken line (`ActionSpeakLine::Update` `0x007CF840`).
    pub fn cutscene_actor(is_line_cut: bool, actor: usize) -> Self {
        if is_line_cut {
            Self::LineCut(actor)
        } else {
            Self::Cutscene(actor)
        }
    }

    /// The cutscene actor index for a script cutscene or dialogue line-cut voice slot.
    pub fn cutscene_actor_index(self) -> Option<usize> {
        match self {
            Self::Cutscene(actor) | Self::LineCut(actor) => Some(actor),
            Self::Conversation | Self::Bark(_) => None,
        }
    }

    /// Whether this slot belongs to a script cutscene's spoken line.
    pub fn is_cutscene(self) -> bool {
        matches!(self, Self::Cutscene(_))
    }

    /// Whether this slot belongs to a dialogue line cut's spoken line.
    pub fn is_line_cut(self) -> bool {
        matches!(self, Self::LineCut(_))
    }

    /// The slot reported on [`VoiceBegan`]: dialogue mode tracks line-cut voice timing under [`Self::Conversation`].
    fn began_slot(self) -> Self {
        match self {
            Self::LineCut(_) => Self::Conversation,
            other => other,
        }
    }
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
    /// The bone level its face plays at (`FacialAnimationPlayer::PlayAnimation` 0x0084EEF0's fourth argument, +0x80):
    /// [`Speak::VOICE_LEVEL`] from `PlayVoice`, a cut line's `faHeadMove` from `ActionSpeakLine::Update` (0x007CF840).
    pub face_level: i32,
    /// The drawing whose face player takes the voice where the caller holds it: a cut's actor
    /// (`Actor::GetFacialAnimationPlayer`, asked by `ActionSpeakLine::Update` 0x007CF840 of the actor's own model,
    /// mapped to a script object or a figure of the cut's). None where the face is the `speaker`'s drawing.
    pub actor_entity: Option<Entity>,
    /// Initial transform of the cutscene actor's `soundEmitter` (`ActionSpeakLine::ActionSpeakLine` 0x007DC0D0,
    /// `Actor::SetModelPlace` 0x007CF450, `Actor::SetOrientation` 0x007CDDE0), paired with the actor index in
    /// [`VoiceSlot::cutscene_actor_index`]. None for `AnimBase::PlayVoice` voices.
    pub cut_emitter: Option<CutsceneLineEmitter>,
}

impl Speak {
    /// The level `PlayVoice` (0x00A5DA60) plays a line's face at: 0, every bound bone.
    pub const VOICE_LEVEL: i32 = 0;

    /// Whether a face player may hold the voice until its first tick: it names a drawing or a script object.
    pub fn has_face_owner(&self) -> bool {
        self.actor_entity.is_some() || self.speaker.is_some()
    }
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

/// `AnimBase::PlayVoice`'s (0x00A5DA60) answer to a voice asked by a [`Speak`]: `started` true where it let the voice
/// through, whose speaker's face is begun with it ([`crate::creature::face`]) and a bark's line of which keeps 2
/// seconds (`CAmbientDialogManager::PlayLine` 0x006FE4A0); false where it refused it (the speaker still voicing with
/// keepPrevious, or the event not resolved).
#[derive(Message, Clone, Debug)]
pub struct VoiceAnswered {
    pub speak: Speak,
    pub started: bool,
    /// Stop the previous face even when the replacement failed to resolve (0x00A5DAD0).
    pub stopped_previous: bool,
    /// The speaker's `HasVoice` (0x00A5C9D0) after the call: the voice started, or one it still gives.
    pub has_voice: bool,
}

/// A voice began to sound in its slot, `seconds` long.
#[derive(Message, Clone, Copy, Debug)]
pub struct VoiceBegan {
    pub slot: VoiceSlot,
    pub speaker: Option<u32>,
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

/// Initial emitter transform for a cutscene actor's spoken [`Speak`]
/// (`ActionSpeakLine::ActionSpeakLine` 0x007DC0D0 attaches `voiceEvent` to `actor->soundEmitter`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CutsceneLineEmitter {
    pub position: Vec3,
    pub facing: Option<Vec3>,
}

/// Marks a mixer voice entity whose 3-D position and facing are driven by a cutscene actor's
/// `EC::Cutscene::Actor::soundEmitter` (`ActionSpeakLine::ActionSpeakLine` 0x007DC0D0,
/// `SoundEmitter::FlushTransformToInstances` 0x005B7710), rather than `AnimBase::voiceEmitter`.
/// Cleared to `None` on cutscene release (`SoundEmitter::~SoundEmitter` 0x005B9490) so a tailing
/// line neither follows the next cutscene's actor nor falls back to [`follow_speakers`].
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CutsceneVoiceActor(pub Option<usize>);

/// IsVoicePlaying (0x00A5C9EC) and PlayVoice (0x00A5DABE) ask IsPlaying(1):
/// the event needs an active channel (0x005C05CE). A tone has its own player.
fn voice_playing(voice: Option<&MixerVoice>, mixer: &mixer::Mixer) -> bool {
    voice.is_none_or(|v| v.voices.iter().any(|&id| mixer.is_sounding(id)))
}

pub(crate) fn register_sound(app: &mut App) {
    app.add_device_audio::<Pcm>()
        .add_message::<Speak>()
        .add_message::<Hush>()
        .add_message::<CancelFadeOut>()
        .add_message::<StartVoice>()
        .add_message::<RestartVoice>()
        .add_message::<VoiceBegan>()
        .add_message::<VoiceAnswered>()
        .init_resource::<VoiceQueue>()
        .add_systems(
            PostUpdate,
            (
                // `PlayVoice`'s answer first, then the faces it begins (creature/face.rs), then the voices sounded.
                // The speakers' places are read once the frame's transforms are propagated: a speaker drawn, moved
                // or put in its place this frame is heard where it stands (crate::transforms), not at the origin or
                // a frame behind; the mixer's drive, after it, hears the voices placed.
                speak.in_set(VoiceDecideSet).before(TransformSystems::Propagate),
                paper_creature
                    .pipe(sound_voices)
                    .in_set(SpeakSet)
                    .after(VoiceDecideSet)
                    .after(TransformSystems::Propagate)
                    .after(crate::audio::effect_sounds::effect_sounds)
                    .before(crate::audio::occlusion::occlude)
                    .before(crate::audio::mixer::DriveSet),
                (hush_orphans, follow_speakers)
                    .chain()
                    .after(SpeakSet)
                    .after(TransformSystems::Propagate)
                    .before(crate::audio::occlusion::occlude)
                    .before(crate::audio::mixer::DriveSet),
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

/// [`speak`], `PlayVoice`'s decision, which the faces begin after and [`SpeakSet`]'s sounding follows.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct VoiceDecideSet;

/// Persistent and inter-system voice queue shared between [`speak`] (`VoiceDecideSet`) and
/// [`sound_voices`] (`SpeakSet`): voices parked waiting on a face, due to start this frame,
/// currently sounding, and cutscene slots detached on release.
#[derive(Resource, Default)]
pub(crate) struct VoiceQueue {
    parked: Vec<Speak>,
    sounding: Vec<Speak>,
    due: Vec<Speak>,
    /// Cutscene voice slots currently in `parked`/`due`/`sounding` whose cutscene was already
    /// released (`CutsceneSound::Release` or `Cutscenes::playing == None`), so when they start
    /// (or restart) they stay stationary at their initial `cut_emitter` with
    /// `CutsceneVoiceActor(None)` instead of attaching to a later cutscene's actor.
    detached_cutscene: Vec<VoiceSlot>,
}

fn mark_cutscene_detached(detached: &mut Vec<VoiceSlot>, slot: VoiceSlot) {
    if !detached.contains(&slot) {
        detached.push(slot);
    }
}

impl VoiceQueue {
    /// A resolved model voice attached to the face before its first audible frame.
    pub(crate) fn waiting(&self, speaker: u32) -> bool {
        self.parked.iter().any(|p| p.speaker == Some(speaker))
    }

    /// Whether any script-cutscene line voice is parked waiting for its face's first tick.
    pub(crate) fn has_parked_cutscene(&self) -> bool {
        self.parked.iter().any(|p| p.slot.is_cutscene())
    }

    /// Marks every cutscene line voice already tracked in [`VoiceQueue`] (`parked`, `due`, `sounding`)
    /// as detached from its cutscene (`CutsceneSound::Release`), so a delayed voice waiting on its face
    /// or restarting never attaches to a subsequent cutscene's actor of the same index.
    pub(crate) fn detach_cutscene_voices(&mut self) {
        for p in self.parked.iter().chain(&self.due).chain(&self.sounding) {
            if p.slot.cutscene_actor_index().is_some() && p.cut_emitter.is_some() {
                mark_cutscene_detached(&mut self.detached_cutscene, p.slot);
            }
        }
    }

    fn prune_detached_cutscene(&mut self) {
        if self.detached_cutscene.is_empty() {
            return;
        }
        let parked = &self.parked;
        let due = &self.due;
        let sounding = &self.sounding;
        self.detached_cutscene
            .retain(|slot| parked.iter().chain(due).chain(sounding).any(|p| p.slot == *slot));
    }

    fn clear(&mut self) {
        self.parked.clear();
        self.sounding.clear();
        self.due.clear();
        self.detached_cutscene.clear();
    }
}

fn stop_voice_entity(
    entity: Entity,
    voice: Option<&MixerVoice>,
    commands: &mut Commands,
    mixer: &mut Option<ResMut<crate::audio::mixer::Mixer>>,
) {
    commands.entity(entity).try_despawn();
    if let (Some(mixer), Some(&id)) = (mixer.as_mut(), voice.and_then(|m| m.voices.first())) {
        mixer.stop_event(id, false);
    }
}

/// A voice stopped is stopped as its event is (`StopVO` 0x00A5D360 deletes the content, which stops the event by its own
/// fade-out): the mixer's voices of it fade out, the others end with their entity.
fn stop_where(
    playing: &Query<(Entity, &Speaking, Option<&VoiceSpeaker>, Option<&MixerVoice>)>,
    matches: &dyn Fn(&Speaking, Option<&VoiceSpeaker>) -> bool,
    stopped: &mut Vec<Entity>,
    commands: &mut Commands,
    mixer: &mut Option<ResMut<crate::audio::mixer::Mixer>>,
) {
    for (e, s, speaker, m) in playing {
        if !stopped.contains(&e) && matches(s, speaker) {
            stopped.push(e);
            // A bark's voice may be gone already, its bark ended this frame (`hush_orphans`).
            stop_voice_entity(e, m, commands, mixer);
        }
    }
}

/// The entity a speaking object's voice is placed at and its face found on: the party picker's stage clone where one
/// stands for it, else its drawing.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct SpeakerEntities<'w, 's> {
    objects: crate::scripting::ObjectDrawings<'w, 's>,
    #[cfg(feature = "gui")]
    stage: Query<'w, 's, (Entity, &'static crate::ui::picker_stage::PickerClone)>,
}

impl SpeakerEntities<'_, '_> {
    pub(crate) fn entity(&self, who: u32) -> Option<Entity> {
        #[cfg(feature = "gui")]
        if let Some((e, _)) = self.stage.iter().find(|(_, c)| c.0 == who) {
            return Some(e);
        }
        self.objects.entity(who)
    }

    /// The drawing whose face player holds a voice until its first tick: the one its caller names
    /// ([`Speak::actor_entity`]), else its speaker's.
    pub(crate) fn face_owner(&self, speak: &Speak) -> Option<Entity> {
        speak
            .actor_entity
            .or_else(|| speak.speaker.and_then(|who| self.entity(who)))
    }
}

pub(crate) fn speak(
    mut commands: Commands,
    mut hushes: MessageReader<Hush>,
    mut stops: MessageReader<paragon_core::animation::play::StopVoice>,
    mut speaks: MessageReader<Speak>,
    mut answered: MessageWriter<VoiceAnswered>,
    mut state: ResMut<VoiceQueue>,
    mut stopped: Local<Vec<Entity>>,
    playing: Query<(Entity, &Speaking, Option<&VoiceSpeaker>, Option<&MixerVoice>)>,
    mut mixer: Option<ResMut<crate::audio::mixer::Mixer>>,
    speakers: SpeakerEntities,
    (rules_replaced, cutscenes, alive, faces): (
        Option<Res<crate::scripting::rules::RulesReplaced>>,
        Option<Res<crate::conversation::cutscene::Cutscenes>>,
        Query<()>,
        Query<(), With<crate::creature::face::FacePlay>>,
    ),
) {
    let _phase = paragon_assets::profile::phase("sys audio::speak");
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
            !(p.has_face_owner() && speakers.face_owner(p).is_none_or(|e| !faces.contains(e)))
        });
    }
    stopped.clear();
    state.due.clear();
    if hushes.is_empty() && speaks.is_empty() && stops.is_empty() {
        if !state.sounding.is_empty() {
            state
                .sounding
                .retain(|p| playing.iter().any(|(_, s, _, _)| s.0 == p.slot));
        }
        state.prune_detached_cutscene();
        return;
    }
    for Hush(slot) in hushes.read() {
        let slot = *slot;
        stop_where(&playing, &|s, _| s.0 == slot, &mut stopped, &mut commands, &mut mixer);
        state.parked.retain(|p| p.slot != slot);
        state.sounding.retain(|p| p.slot != slot);
    }
    // `AnimBase::StopVoice` (0x00A5D360) asked of an object: whatever voice it gives, of any slot.
    for stop in stops.read() {
        let who = VoiceSpeaker(stop.object);
        stop_where(
            &playing,
            &|_, speaker| speaker == Some(&who),
            &mut stopped,
            &mut commands,
            &mut mixer,
        );
        let other = |p: &Speak| p.speaker != Some(stop.object);
        state.parked.retain(other);
        state.sounding.retain(other);
    }
    // What has stopped sounding is not restarted.
    if !state.sounding.is_empty() {
        state.sounding.retain(|p| {
            playing
                .iter()
                .any(|(e, s, _, _)| !stopped.contains(&e) && s.0 == p.slot)
        });
    }
    for s in speaks.read() {
        let matches_request = |other_slot: VoiceSlot, other_speaker: Option<u32>| {
            other_slot == s.slot || s.speaker.is_some_and(|who| other_speaker == Some(who))
        };
        let same_voice =
            |slot: &Speaking, speaker: Option<&VoiceSpeaker>| matches_request(slot.0, speaker.map(|speaker| speaker.0));
        let pending = |p: &Speak| matches_request(p.slot, p.speaker);
        // A face waiting to start, or a wave still loading, counts for HasVoice
        // but has no active channel to block a keeping request.
        let active = playing
            .iter()
            .find(|(e, slot, speaker, _)| !stopped.contains(e) && same_voice(slot, *speaker));
        let previous = active.is_some() || state.parked.iter().chain(&state.due).any(pending);
        let sounding =
            active.is_some_and(|(_, _, _, voice)| mixer.as_deref().is_none_or(|mixer| voice_playing(voice, mixer)));
        let event = s.clip.event.as_deref();
        let order = if let Some(keep_previous) = s.keep_previous {
            // Resolve checks the previous frame's ambient count (0x005BA68E), including
            // any sound-set voice a forced request just stopped.
            let resolves = mixer.as_deref().is_none_or(|mixer| {
                s.clip.tone.is_some() || event.is_some_and(|e| creature_sound::event_allowed(mixer, e, "voice"))
            });
            paragon_core::audio::voice_play::play_voice(keep_previous, sounding, resolves)
        } else {
            // A cut's ActionSpeakLine owns its slot and never calls StopByPath.
            paragon_core::audio::voice_play::PlayVoice {
                stop_previous: true,
                start: true,
            }
        };
        if order.stop_previous {
            stop_where(&playing, &same_voice, &mut stopped, &mut commands, &mut mixer);
            state.parked.retain(|p| !pending(p));
            state.sounding.retain(|p| !pending(p));
            state.due.retain(|p| !pending(p));
            if s.keep_previous.is_some()
                && let (Some(mixer), Some(event)) = (mixer.as_mut(), event)
            {
                mixer.stop_sound(&event.asked);
            }
        }
        answered.write(VoiceAnswered {
            speak: s.clone(),
            started: order.start,
            stopped_previous: order.stop_previous,
            has_voice: order.start || (previous && !order.stop_previous),
        });
        if !order.start {
            continue;
        }
        state.detached_cutscene.retain(|&slot| slot != s.slot);
        if s.slot.cutscene_actor_index().is_some()
            && s.cut_emitter.is_some()
            && cutscenes.as_deref().is_some_and(|c| c.playing.is_none())
        {
            mark_cutscene_detached(&mut state.detached_cutscene, s.slot);
        }
        if s.has_face_owner() {
            state.parked.push(s.clone());
        } else {
            state.due.push(s.clone());
        }
    }
    state.prune_detached_cutscene();
}

/// The voices `speak` let through, sounded: a face's restart stops its voice to start it again, a face's start (or
/// `PlayVoice`'s own, where no face plays) makes a parked voice due, and each due voice starts in the mixer, after the
/// faces have begun ([`crate::creature::face`]) in the frame `speak` decided them.
pub(crate) fn sound_voices(
    In(paper_creature): In<Option<u32>>,
    mut commands: Commands,
    (mut starts, mut restarts, mut began): (
        MessageReader<StartVoice>,
        MessageReader<RestartVoice>,
        MessageWriter<VoiceBegan>,
    ),
    mut state: ResMut<VoiceQueue>,
    mut stopped: Local<Vec<Entity>>,
    playing: Query<(Entity, &Speaking, Option<&VoiceSpeaker>, Option<&MixerVoice>)>,
    (mut pcm, volumes, mut mixer, listener, cutscenes): (
        ResMut<Assets<Pcm>>,
        Option<Res<crate::audio::mixer::Volumes>>,
        Option<ResMut<crate::audio::mixer::Mixer>>,
        Option<Res<crate::audio::mixer::Listener>>,
        Option<Res<crate::conversation::cutscene::Cutscenes>>,
    ),
    positions: Query<&GlobalTransform>,
    speakers: SpeakerEntities,
) {
    let state = &mut *state;
    stopped.clear();
    let dialog = volumes.map_or(1.0, |v| v.dialog);
    let speaker_entity = |who: u32| speakers.entity(who);
    for RestartVoice(slot) in restarts.read() {
        let slot = *slot;
        stop_where(&playing, &|s, _| s.0 == slot, &mut stopped, &mut commands, &mut mixer);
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
        debug!("voice {} ({:.2} s)", s.clip.line, s.clip.seconds);
        began.write(VoiceBegan {
            slot: s.slot.began_slot(),
            speaker: s.speaker,
            seconds: s.clip.seconds,
        });
        state.sounding.retain(|p| p.slot != s.slot);
        // The line's event, its own or its project's template that lists it, played by the mixer: 3-D at its speaker
        // where the event is, with the event's volume and category. A line whose event does not resolve is not heard
        // (`PlayVoice` starts nothing, 0x00A5DB1E); the test tone, which no event plays, is played apart.
        if let (Some(mixer), Some(listener)) = (mixer.as_mut(), listener.as_ref()) {
            let cut_emitter = s.slot.cutscene_actor_index().zip(s.cut_emitter);
            let detached = cut_emitter.is_some()
                && (state.detached_cutscene.contains(&s.slot)
                    || cutscenes.as_deref().is_some_and(|c| c.playing.is_none()));
            let (at_listener, at, facing, cut_actor) = if let Some((actor, cut)) = cut_emitter {
                // `ActionSpeakLine::ActionSpeakLine` (0x007DC0D0) attaches `voiceEvent` to `actor->soundEmitter`
                // (`Actor::SetModelPlace` 0x007CF450, `Actor::SetOrientation` 0x007CDDE0), not `AnimBase::PlayVoice`.
                // If its cutscene was already released, stay stationary at its snapshotted initial transform with
                // `CutsceneVoiceActor(None)` so it never attaches to a subsequent cutscene's actor.
                if detached {
                    (false, cut.position, cut.facing, Some(None))
                } else {
                    let (at, facing) = cutscenes
                        .as_deref()
                        .and_then(|c| c.playing.as_ref())
                        .map_or((cut.position, cut.facing), |playing| {
                            (playing.emitter_position(actor), playing.emitter_facing(actor))
                        });
                    (false, at, facing, Some(Some(actor)))
                }
            } else {
                // `PlayVoice` 0x00A5DA60 places the emitter at `GetPosition` (0x00A5D9B0) + (0, 0, 1.8); a speaker with
                // no model gives (0, 0, 0), so its voice is 3-D at (0, 0, 1.8). The paper creature's model has its
                // `voiceAtListener` byte (+0x1A8) set (`CommandApplyMorph::Execute` 0x007C1390 at 0x007C1492), so its
                // voice is at the listener.
                let at_listener = paragon_core::game_modes::chargen::gui_paperdoll::paper_creature_voice_at_listener(
                    s.speaker,
                    paper_creature,
                );
                let position = s
                    .speaker
                    .and_then(|o| positions.get(speaker_entity(o)?).ok())
                    .map_or(Vec3::ZERO, |g| crate::coords::to_game(g.translation()));
                let at = paragon_core::audio::voice_play::play_voice_emitter(
                    position.core(),
                    at_listener,
                    listener.at.core(),
                )
                .glam();
                (at_listener, at, None, None)
            };
            // `PlayVoice`, from a line, a sound set's voice (CALL 0x0069FF54) or an ambient line (CALL 0x006FE71B).
            let started =
                crate::audio::creature_sound::start_voice(mixer, listener, s.clip.event.as_deref(), at, &s.reverb); // CALL 0x0068E916
            if let Some(ids) = started {
                let first = ids.first().copied();
                if let (Some(id), Some(facing)) = (first, facing) {
                    mixer.place_event(id, at, Some(facing));
                }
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
                if let Some(actor) = cut_actor {
                    entity.insert(CutsceneVoiceActor(actor));
                }
                if detached {
                    mark_cutscene_detached(&mut state.detached_cutscene, s.slot);
                    // Its cut let it go before it sounded: the manager's, as `~ActionSpeakLine` (0x007D9760) leaves it.
                    if let Some(id) = first {
                        mixer.pin_event(id);
                    }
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
/// plus 1.8 in z into the emitter whenever it changes. Cutscene spoken lines (`CutsceneVoiceActor`) are attached to
/// `EC::Cutscene::Actor::soundEmitter` (`ActionSpeakLine::ActionSpeakLine` 0x007DC0D0) and updated by
/// `gamesound::cutscene::cutscene_sounds`.
fn follow_speakers(
    voices: Query<&MixerVoice, Without<CutsceneVoiceActor>>,
    positions: Query<&GlobalTransform>,
    speakers: SpeakerEntities,
    mixer: Option<ResMut<crate::audio::mixer::Mixer>>,
) {
    let Some(mut mixer) = mixer else { return };
    for voice in &voices {
        // But for a voice put at the listener (the +0x1A8 test at 0x00A5CD85).
        if !paragon_core::audio::voice_play::voice_follows_model(voice.at_listener) {
            continue;
        }
        let Some(object) = voice.speaker else { continue };
        let Some(g) = speakers.entity(object).and_then(|e| positions.get(e).ok()) else {
            continue;
        };
        // Its position plus (0, 0, 1.8), as `PlayVO` places it (0x00A5DC05), and its facing the model's +Y axis
        // (`AnimBase::SetOrientation` 0x00A5CCC0 → `SetFromRotation` 0x007CD400), which the emitter flushes to its
        // instances with its place (`FlushTransformToInstances` 0x005B7710).
        let at = paragon_core::audio::voice_play::emitter_at(crate::coords::to_game(g.translation()).core()).glam();
        let facing = crate::coords::to_game(g.rotation() * Vec3::Y);
        if let Some(&id) = voice.voices.first() {
            mixer.place_event(id, at, Some(facing));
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
            stop_voice_entity(e, m, &mut commands, &mut mixer);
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
        assert_eq!(clip.line, "36667_m");
        assert!(clip.tone.is_none(), "played as its event, not apart");
        let bank = crate::audio::soundbank::SoundBank::new(&game);
        let event = clip.event.as_deref().expect("the line's event");
        assert_eq!(event.asked, "bhm100_jowan/VO/36667_m");
        let part = &crate::audio::soundbank::parts(event, &[("(distance)", 0.0)])[0];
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
            .add_message::<VoiceAnswered>()
            .init_resource::<VoiceQueue>()
            .add_systems(Update, (speak, paper_creature.pipe(sound_voices)).chain());

        let clip = |name: &str| VoiceClip {
            line: name.to_owned(),
            event: None,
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
            face_level: Speak::VOICE_LEVEL,
            actor_entity: None,
            cut_emitter: None,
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
            face_level: Speak::VOICE_LEVEL,
            actor_entity: None,
            cut_emitter: None,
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
            face_level: Speak::VOICE_LEVEL,
            actor_entity: None,
            cut_emitter: None,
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
            face_level: Speak::VOICE_LEVEL,
            actor_entity: None,
            cut_emitter: None,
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

    /// `AnimBase::StopVoice` (0x00A5D360) asked of an object stops the voice it gives, whatever its slot, and leaves
    /// another speaker's.
    #[test]
    fn a_stop_asked_of_a_speaker_stops_its_voice_of_any_slot() {
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.init_resource::<Assets<Pcm>>()
            .add_message::<Speak>()
            .add_message::<Hush>()
            .add_message::<VoiceAnswered>()
            .init_resource::<VoiceQueue>()
            .add_systems(Update, speak);
        let cry = app
            .world_mut()
            .spawn((Speaking(VoiceSlot::Cutscene(0)), VoiceSpeaker(7)))
            .id();
        let other = app
            .world_mut()
            .spawn((Speaking(VoiceSlot::Conversation), VoiceSpeaker(8)))
            .id();
        app.world_mut().write_message(paragon_core::animation::play::StopVoice {
            object: 7,
            cancel_fade: false,
        });
        app.update();
        assert!(app.world().get_entity(cry).is_err());
        assert!(app.world().get_entity(other).is_ok());
    }

    /// `ActionSpeakLine::Update` (0x007CF840) hands the line's voice to the actor's own face player
    /// (`PlayAnimation(set, group, sound, faHeadMove, false)`), mapped to a script object or not: a cut line that names
    /// its actor's drawing is held for that face's first tick, and one with no drawing and no speaker starts in the
    /// same call (`voiceEvent->Start`).
    #[test]
    fn a_cut_line_naming_its_actors_drawing_waits_for_the_face_and_one_with_none_starts_at_once() {
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.init_resource::<Assets<Pcm>>()
            .add_message::<Speak>()
            .add_message::<Hush>()
            .add_message::<StartVoice>()
            .add_message::<RestartVoice>()
            .add_message::<VoiceBegan>()
            .add_message::<VoiceAnswered>()
            .init_resource::<VoiceQueue>()
            .add_systems(Update, (speak, paper_creature.pipe(sound_voices)).chain());
        let line = |actor_entity: Option<Entity>| Speak {
            slot: VoiceSlot::Cutscene(0),
            clip: VoiceClip {
                line: "bank/1_m.wav".to_owned(),
                event: None,
                seconds: 1.5,
                tone: Some(Pcm::tone(330.0, 1.5, 24_000)),
            },
            speaker: None,
            reverb: String::new(),
            keep_previous: None,
            face_level: 1,
            actor_entity,
            cut_emitter: None,
        };
        let sounding = |app: &mut App| app.world_mut().query::<&Speaking>().iter(app.world()).count();

        let figure = app.world_mut().spawn_empty().id();
        app.world_mut().write_message(line(Some(figure)));
        app.update();
        assert_eq!(sounding(&mut app), 0, "held for the figure's face");
        let answers: Vec<(i32, Option<Entity>)> = app
            .world_mut()
            .resource_mut::<Messages<VoiceAnswered>>()
            .drain()
            .map(|a| (a.speak.face_level, a.speak.actor_entity))
            .collect();
        assert_eq!(answers, [(1, Some(figure))], "asked at the line's level on the figure");
        // No face was put on the figure: the voice it held is dropped with it.
        app.world_mut().write_message(StartVoice {
            slot: VoiceSlot::Cutscene(0),
        });
        app.update();
        assert_eq!(sounding(&mut app), 0);
        // The face's first tick in the frame the line is asked starts it.
        app.world_mut().write_message(line(Some(figure)));
        app.world_mut().write_message(StartVoice {
            slot: VoiceSlot::Cutscene(0),
        });
        app.update();
        assert_eq!(sounding(&mut app), 1);

        app.world_mut().write_message(Hush(VoiceSlot::Cutscene(0)));
        app.update();
        app.world_mut().write_message(line(None));
        app.update();
        assert_eq!(sounding(&mut app), 1, "no face player to hold it");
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
            .add_message::<VoiceAnswered>()
            .init_resource::<VoiceQueue>()
            .add_systems(Update, (speak, paper_creature.pipe(sound_voices)).chain());

        let clip = |name: &str| VoiceClip {
            line: name.to_owned(),
            event: None,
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
            face_level: Speak::VOICE_LEVEL,
            actor_entity: None,
            cut_emitter: None,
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
            face_level: Speak::VOICE_LEVEL,
            actor_entity: None,
            cut_emitter: None,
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
            face_level: Speak::VOICE_LEVEL,
            actor_entity: None,
            cut_emitter: None,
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
            face_level: Speak::VOICE_LEVEL,
            actor_entity: None,
            cut_emitter: None,
        });
        app.world_mut().write_message(StartVoice {
            slot: VoiceSlot::Bark(post_reload_bark),
        });
        app.update();
        assert_eq!(active_slots(&mut app), [VoiceSlot::Bark(post_reload_bark)]);
    }

    /// `ActionSpeakLine::ActionSpeakLine` (0x007DC0D0) attaches `voiceEvent` to `actor->soundEmitter`
    /// (`Actor::SetModelPlace` 0x007CF450, `Actor::SetOrientation` 0x007CDDE0), not `AnimBase::PlayVoice`
    /// (0x00A5DA60): an unmapped cutscene line (`speaker: None`) starts at its actor's emitter position and
    /// facing instead of `(0, 0, 1.8)`, and a mapped actor's cutscene line is not overwritten by
    /// `follow_speakers` with `AnimBase`'s `+ 1.8` lift.
    #[test]
    fn cutscene_line_starts_at_actor_emitter_and_bypasses_follow_speakers() {
        use crate::audio::mixer::{
            Listener, Mixer, Volumes,
            tests::{loop_event, test_mixer},
        };
        use paragon_core::audio::event::{MODE_3D, MODE_CUSTOM_ROLLOFF};
        use paragon_core::audio::voice;

        let voice_event = |path: &str| {
            let mut event = loop_event(path);
            let e = &mut Arc::make_mut(&mut event.fev).events[0].event;
            e.mode = MODE_3D | MODE_CUSTOM_ROLLOFF;
            e.cone_inside = 30.0;
            e.cone_outside = 60.0;
            e.cone_outside_volume = 0.0;
            Arc::new(event)
        };

        let mut app = App::new();
        let rules = paragon_core::world::World::default();
        let mapped_creature = rules.hero();
        crate::scripting::rules::rules_into(app.world_mut(), rules);
        app.init_resource::<Assets<Pcm>>()
            .insert_resource(test_mixer())
            .init_resource::<Listener>()
            .add_message::<Speak>()
            .add_message::<Hush>()
            .add_message::<StartVoice>()
            .add_message::<RestartVoice>()
            .add_message::<VoiceBegan>()
            .add_message::<VoiceAnswered>()
            .init_resource::<VoiceQueue>()
            .add_systems(
                Update,
                (speak, paper_creature.pipe(sound_voices), follow_speakers).chain(),
            );

        let spatial_voices = |app: &mut App| -> Vec<(Vec3, paragon_core::math::Vec3)> {
            let mut out = Vec::new();
            app.world_mut()
                .resource_mut::<Mixer>()
                .each_spatial(&Volumes::default(), |s, _, _| {
                    out.push((s.at, s.cone.direction));
                });
            out
        };

        // 1. Unmapped cutscene actor (`speaker: None`, no drawing) starts at its emitter, not (0, 0, 1.8).
        let unmapped_pos = Vec3::new(100.0, 200.0, 5.0);
        let unmapped_facing = Vec3::NEG_X;
        app.world_mut().write_message(Speak {
            slot: VoiceSlot::Cutscene(2),
            clip: VoiceClip {
                line: "100_m".into(),
                event: Some(voice_event("cut/VO/100_m")),
                seconds: 2.0,
                tone: None,
            },
            speaker: None,
            reverb: String::new(),
            keep_previous: None,
            face_level: Speak::VOICE_LEVEL,
            actor_entity: None,
            cut_emitter: Some(CutsceneLineEmitter {
                position: unmapped_pos,
                facing: Some(unmapped_facing),
            }),
        });
        app.update();

        let voices = spatial_voices(&mut app);
        assert_eq!(voices.len(), 1);
        assert!(
            voices[0].0.abs_diff_eq(unmapped_pos, 1e-4),
            "expected {unmapped_pos}, got {}",
            voices[0].0
        );
        assert!(
            (voices[0].1.glam() - voice::cone_direction(unmapped_facing.core()).glam()).length() < 1e-4,
            "expected facing {unmapped_facing}, got {:?}",
            voices[0].1
        );
        let cut_actors: Vec<Option<usize>> = app
            .world_mut()
            .query::<&CutsceneVoiceActor>()
            .iter(app.world())
            .map(|c| c.0)
            .collect();
        assert_eq!(cut_actors, [Some(2)]);

        // 2. Mapped cutscene actor (`speaker: Some`) keeps its cutscene emitter height (0.9) and is skipped by
        //    `follow_speakers` instead of being lifted by `AnimBase`'s 1.8 m.
        let body_pos = Vec3::new(10.0, 20.0, 3.0);
        let cut_emitter_pos = body_pos + Vec3::Z * 0.9;
        crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            mapped_creature,
            GlobalTransform::from_translation(crate::coords::to_bevy(body_pos)),
        );
        app.world_mut().write_message(Hush(VoiceSlot::Cutscene(2)));
        app.world_mut().write_message(Speak {
            slot: VoiceSlot::LineCut(0),
            clip: VoiceClip {
                line: "101_m".into(),
                event: Some(voice_event("cut/VO/101_m")),
                seconds: 2.0,
                tone: None,
            },
            speaker: Some(mapped_creature),
            reverb: String::new(),
            keep_previous: None,
            face_level: Speak::VOICE_LEVEL,
            actor_entity: None,
            cut_emitter: Some(CutsceneLineEmitter {
                position: cut_emitter_pos,
                facing: Some(Vec3::X),
            }),
        });
        app.world_mut().write_message(StartVoice {
            slot: VoiceSlot::LineCut(0),
        });
        app.update();

        let voices = spatial_voices(&mut app);
        assert!(
            voices.iter().any(|(at, _)| at.abs_diff_eq(cut_emitter_pos, 1e-4)),
            "expected mapped cut line at {cut_emitter_pos}, got {voices:?}"
        );
        assert!(
            !voices
                .iter()
                .any(|(at, _)| at.abs_diff_eq(body_pos + Vec3::Z * 1.8, 1e-4)),
            "follow_speakers must not overwrite CutsceneVoiceActor with +1.8m: {voices:?}"
        );
    }
}

#[test]
fn standalone_voice_follows_campaign_bank_precedence() {
    use paragon_formats::fsb;
    use std::fs;

    let game = std::env::temp_dir().join(format!("paragon-standalone-vo-{}", std::process::id()));
    let voice = paragon_assets::voice();
    for (folder, seconds) in [
        (format!("packages/core/audio/vo/{voice}/vo"), 1u32),
        (format!("AddIns/unrelated/module/audio/vo/{voice}/vo"), 2),
        ("packages/core/override/voices".into(), 3),
    ] {
        let mut bank = b"FSB4".to_vec();
        for word in [
            1,
            fsb::SAMPLE_HEADER_SIZE as u32,
            32,
            fsb::VERSION,
            fsb::bank_mode::MPEG_PADDED,
        ] {
            bank.extend(word.to_le_bytes());
        }
        bank.extend([0; 24]);
        let mut sample = [0u8; fsb::SAMPLE_HEADER_SIZE];
        sample[..2].copy_from_slice(&(fsb::SAMPLE_HEADER_SIZE as u16).to_le_bytes());
        sample[2..9].copy_from_slice(b"7_m.wav");
        sample[32..36].copy_from_slice(&(seconds * 100).to_le_bytes());
        sample[36..40].copy_from_slice(&32u32.to_le_bytes());
        sample[48..52].copy_from_slice(&fsb::mode::MPEG.to_le_bytes());
        sample[52..56].copy_from_slice(&100i32.to_le_bytes());
        sample[62..64].copy_from_slice(&1u16.to_le_bytes());
        bank.extend(sample);
        bank.extend([0; 32]);
        fs::create_dir_all(game.join(&folder)).unwrap();
        fs::write(
            game.join(folder)
                .join(if seconds == 3 { "PrObEvO.FsB" } else { "probevo.fsb" }),
            bank,
        )
        .unwrap();
    }
    let campaign = "Single Player";
    let canonical = soundbank::SoundBank::for_campaign(&game, campaign, &[]);
    let standalone = InstallVoices::for_campaign(&game, campaign, &[]);
    let duration = |source: &dyn VoiceSource| source.voice("probevo", 7, false).map(|clip| clip.seconds);
    let expected = duration(&canonical);
    let actual = duration(&standalone);
    fs::remove_dir_all(game).unwrap();
    assert_eq!(expected, Some(3.0));
    assert_eq!(actual, expected);
}
