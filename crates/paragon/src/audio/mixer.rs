//! The voices of the game's sound (#30), apart from conversation voice (audio.rs): a voice is a
//! wave of a bank, loaded in the background, played with a gain Paragon sets every frame (fades,
//! distance to the listener, pan), looped or once, from a point in the wave.
//!
//! Library: Bevy's own audio (bevy_audio over rodio and cpal), as for the voices. What FMOD gave
//! the game beyond a sink per sound (a voice's volume, fades, 3-D, the music's markers) is done
//! here, in the voice's source: [`ClipDecoder`] reads two atomics Paragon writes each frame (the
//! left and right gains), smoothing them over 15 ms, so a fade or a pan never clicks and rodio's
//! spatial sink (which attenuates by inverse square, not by FMOD's rolloff or a project's envelope
//! over distance) is not used. The buses and effect the game's reverb needs are reverb.rs's (a voice
//! writes its wet signal into its instance's ring), and ducking is ducking.rs's, which reaches a voice
//! through its gain.
//!
//! The state of every voice is in [`Mixer`], not in components, so a voice's owner (the music, an
//! ambient sound) asks it by the id `play` gave: whether it still sounds, where it is. A voice's
//! time is Paragon's clock (the frames' `dt`), not the sink's, so a machine without an audio
//! device runs the music and the ambience as one with.
//!
//! The listener is where the game puts FMOD's (DAOLib dev/AUDIO.md, "The listener"): between the
//! controlled creature and the camera, 0.17 of the way to the camera (sound_settings row 17).

use crate::audio::audio_device::AddDeviceAudio;
use crate::audio::reverb::{BusOut, NO_SEND, ReverbBuses, ReverbInstance, ReverbPresets, SendTap};
use crate::audio::soundbank::EventRef;
use crate::audio::soundbank::{PcmData, SoundBank, Wave, envelope_value};
use crate::vector::{ToCore, ToGlam};
use bevy::audio::{ChannelCount, Decodable, SampleRate, Source};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, futures_lite::future};
use paragon_core::audio::ducking::CategoryDucking;
use paragon_core::audio::mixer::SoundSettings;
use paragon_core::audio::mixer::pause_names;
use paragon_core::audio::mixer::voice_category_gain;
use paragon_core::audio::occlusion::OcclusionState;
use paragon_core::audio::sound_manager::scale_after_cutscene;
use paragon_core::audio::voice;
use paragon_core::gui::GameMode;
use paragon_data::tables::Tables;
use paragon_formats::fev;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

/// The gains a voice's source reads each few hundred samples.
#[derive(Debug)]
pub struct Controls {
    gain: [AtomicU32; 2],
    /// The gains of the wet send (the voice's volume and 3-D gain without the occlusion, which lowers the dry alone),
    /// and the reverb instance it goes to ([`NO_SEND`] for none).
    wet: [AtomicU32; 2],
    send: AtomicU32,
    /// The voice is held where it is (`Event::setPaused`): its source plays silence and does not move on.
    paused: AtomicBool,
    /// A place to move to, in frames, plus one (0 for none): `SetChannelGroupPositionMs` (0x005BF470).
    seek: AtomicU64,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            gain: Default::default(),
            wet: Default::default(),
            send: AtomicU32::new(NO_SEND),
            paused: AtomicBool::new(false),
            seek: AtomicU64::new(0),
        }
    }
}

impl Controls {
    fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    fn seek_to(&self, frame: usize) {
        self.seek.store(frame as u64 + 1, Ordering::Relaxed);
    }

    fn take_seek(&self) -> Option<usize> {
        match self.seek.swap(0, Ordering::Relaxed) {
            0 => None,
            frame => Some((frame - 1) as usize),
        }
    }

    fn set_wet(&self, left: f32, right: f32, send: u32) {
        self.wet[0].store(left.to_bits(), Ordering::Relaxed);
        self.wet[1].store(right.to_bits(), Ordering::Relaxed);
        self.send.store(send, Ordering::Relaxed);
    }

    fn get_wet(&self) -> ([f32; 2], u32) {
        (
            [
                f32::from_bits(self.wet[0].load(Ordering::Relaxed)),
                f32::from_bits(self.wet[1].load(Ordering::Relaxed)),
            ],
            self.send.load(Ordering::Relaxed),
        )
    }

    fn set(&self, left: f32, right: f32) {
        self.gain[0].store(left.to_bits(), Ordering::Relaxed);
        self.gain[1].store(right.to_bits(), Ordering::Relaxed);
    }

    fn get(&self) -> [f32; 2] {
        [
            f32::from_bits(self.gain[0].load(Ordering::Relaxed)),
            f32::from_bits(self.gain[1].load(Ordering::Relaxed)),
        ]
    }
}

/// A wave to play: the asset a voice's entity carries.
#[derive(Asset, TypePath, Clone)]
pub struct Clip {
    pcm: Arc<PcmData>,
    controls: Arc<Controls>,
    /// Where in the wave it starts, in frames, and the silence before it (to start on a marker).
    start: usize,
    lead: usize,
    looping: bool,
    /// The reverb buses its wet send goes to, and the speed it plays at (reverb.rs); none without.
    tap: Option<(Arc<ReverbBuses>, f32)>,
    /// Not a wave: this reverb instance's output (reverb.rs), which never ends.
    bus: Option<Arc<ReverbInstance>>,
}

/// [`Clip`] played: stereo out of any channels, each side times its gain.
pub struct ClipDecoder {
    clip: Clip,
    frame: usize,
    lead: usize,
    phase: u8,
    pair: [f32; 2],
    current: [f32; 2],
    target: [f32; 2],
    since: u32,
    ramp: f32,
    tap: Option<SendTap>,
    wet: [f32; 2],
    wet_target: [f32; 2],
    send: u32,
    out: Option<BusOut>,
    paused: bool,
}

impl ClipDecoder {
    fn new(clip: &Clip) -> Self {
        let ramp = 1.0 / (clip.pcm.rate.max(1) as f32 * 0.015);
        let target = clip.controls.get();
        Self {
            clip: clip.clone(),
            frame: clip.start,
            lead: clip.lead,
            phase: 0,
            pair: [0.0; 2],
            current: target,
            target,
            since: 0,
            ramp,
            tap: clip
                .tap
                .as_ref()
                .map(|(b, speed)| SendTap::new(b.clone(), clip.pcm.rate as f32, *speed)),
            wet: [0.0; 2],
            wet_target: [0.0; 2],
            send: NO_SEND,
            out: clip.bus.clone().map(BusOut::new),
            paused: false,
        }
    }

    fn next_pair(&mut self) -> Option<[f32; 2]> {
        if self.lead > 0 {
            self.lead -= 1;
            return Some([0.0; 2]);
        }
        let frames = self.clip.pcm.frames();
        if frames == 0 {
            return None;
        }
        if self.frame >= frames {
            if !self.clip.looping {
                return None;
            }
            self.frame = 0;
        }
        let ch = usize::from(self.clip.pcm.channels.max(1));
        let at = self.frame * ch;
        let s = &self.clip.pcm.samples;
        let scale = 1.0 / f32::from(i16::MAX);
        let left = f32::from(s[at]) * scale;
        let right = if ch > 1 { f32::from(s[at + 1]) * scale } else { left };
        self.frame += 1;
        Some([left, right])
    }
}

impl Iterator for ClipDecoder {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if let Some(out) = &mut self.out {
            return Some(out.next_sample());
        }
        if self.phase == 0 {
            if self.since == 0 {
                self.target = self.clip.controls.get();
                (self.wet_target, self.send) = self.clip.controls.get_wet();
                self.paused = self.clip.controls.is_paused();
                if let Some(frame) = self.clip.controls.take_seek() {
                    (self.frame, self.lead) = (frame, 0);
                }
            }
            // A paused voice holds its place and sounds nothing.
            self.pair = if self.paused { [0.0; 2] } else { self.next_pair()? };
            self.since = (self.since + 1) % 256;
            for i in 0..2 {
                self.current[i] += (self.target[i] - self.current[i]) * self.ramp.min(1.0);
                self.wet[i] += (self.wet_target[i] - self.wet[i]) * self.ramp.min(1.0);
            }
            if let Some(tap) = &mut self.tap {
                tap.push(self.send, [self.pair[0] * self.wet[0], self.pair[1] * self.wet[1]]);
            }
        }
        let side = usize::from(self.phase);
        self.phase = 1 - self.phase;
        Some(self.pair[side] * self.current[side])
    }
}

impl Source for ClipDecoder {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::new(2).unwrap_or(ChannelCount::MIN)
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(self.clip.pcm.rate.max(1)).unwrap_or(SampleRate::MIN)
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

impl Decodable for Clip {
    type Decoder = ClipDecoder;

    fn decoder(&self) -> ClipDecoder {
        ClipDecoder::new(self)
    }
}

/// Where a voice is heard from (the game's space, Z up), with the distances FMOD rolls it off by.
#[derive(Clone, Debug)]
pub struct Spatial {
    pub at: Vec3,
    pub min: f32,
    pub max: f32,
    /// The event's own curve of volume over distance (x the distance over `max`); FMOD's
    /// rolloff (1 within `min`, `min` over the distance beyond) where it has none.
    pub envelope: Option<fev::Envelope>,
    /// Whether the occlusion test applies (the instance's +0xBD: a sound object's `Occludable`; set for every event but
    /// the conversation and narration voices, which `Load` 0x005BAB98 clears).
    pub occludable: bool,
    /// The instance's max-distance scale (+0x34): 1.0, or `sound_settings` row 14 while a cutscene's sound is widened
    /// (`SoundEventInstance::Start` 0x005BAC80, undone by `SoundManager::Update` 0x005BD970).
    pub scale: f32,
    /// The event's rolloff is its own curve (the mode's 0x04000000), the only kind `ApplyMaxDistanceScale` (0x005B6AF0)
    /// widens: the scale times the max distance is then what the curve is laid along.
    pub custom_rolloff: bool,
    /// The position is already relative to the listener (the instance's +0x1C, the mode's head-relative 0x40000).
    pub relative: bool,
}

impl Spatial {
    /// The distance the rolloff runs out at ([`voice::rolloff_reach`], `ApplyMaxDistanceScale` 0x005B6AF0).
    pub fn reach(&self) -> f32 {
        voice::rolloff_reach(self.max, self.scale, self.custom_rolloff)
    }

    /// The listener's offset to the sound, as FMOD takes it ([`voice::listener_offset`]).
    pub fn offset(&self, listener: &Listener) -> Vec3 {
        voice::listener_offset(self.at.core(), listener.at.core(), self.relative).glam()
    }
}

/// What to play.
#[derive(Clone, Debug)]
pub struct VoiceSpec {
    /// The event or file it is for, for the log.
    pub label: String,
    pub wave: Wave,
    pub gain: f32,
    /// Octaves.
    pub pitch: f32,
    pub looping: bool,
    pub fade_in: f32,
    /// Where in the wave it starts, in seconds, and the silence before it.
    pub start: f32,
    pub lead: f32,
    pub spatial: Option<Spatial>,
    /// A music voice: the music volume's, not the effects'.
    pub music: bool,
    /// The FMOD category of its event, lower case (`music`, `ambient`, `footsteps`), whose duck it takes.
    pub category: String,
    /// The event's fade-out in seconds, which stopping it runs (`Event::stop(e, false)`); at least 34 ms
    /// (`CContent_FMOD::LoadEvent` 0x005C3390 raises every event's to it, `sound_settings` row 5).
    pub fade_out: f32,
    /// The event's path and the reverb preset of the place it plays at (the instance's +0x54 and the content's +0x70, set by
    /// `SetReverbPresetName` 0x005B69A0; empty for none): the reverb it sends to is [`paragon_core::audio::reverb_groups::reverb_send`]'s.
    pub reverb_path: String,
    pub reverb_preset: String,
}

impl VoiceSpec {
    pub fn new(label: impl Into<String>, wave: Wave, gain: f32) -> Self {
        Self {
            label: label.into(),
            wave,
            gain,
            pitch: 0.0,
            looping: false,
            fade_in: 0.0,
            start: 0.0,
            lead: 0.0,
            spatial: None,
            music: false,
            category: String::new(),
            fade_out: paragon_core::audio::event::fade_out_seconds(0),
            reverb_path: String::new(),
            reverb_preset: String::new(),
        }
    }
}

/// A voice's id, from [`Mixer::play`].
pub type VoiceId = u64;

struct Live {
    entity: Entity,
    /// The wave, whose markers are the sound's sync points.
    pcm: Arc<PcmData>,
    start: f32,
    lead: f32,
    controls: Arc<Controls>,
    seconds: f32,
    age: f32,
    fade: f32,
    target: f32,
    rate: f32,
    stopping: bool,
}

enum State {
    Loading(Task<Result<Arc<PcmData>, String>>),
    Live(Live),
}

struct Entry {
    spec: VoiceSpec,
    occlusion: OcclusionState,
    /// The categories the event pauses while it sounds (its `#pause:` orders, the instance's +0x88), given back as it ends.
    pauses: Vec<String>,
    state: State,
    /// A fade asked for while it loaded.
    stop_after: Option<f32>,
    /// The name of the event instance the voice plays (`SoundEventInstance::GetEventPath` 0x005B6860), set as the event
    /// starts ([`Mixer::on_start`]); none for a voice of no event.
    event: Option<String>,
    /// The event instance the voice is of, by the instance's first voice ([`Mixer::on_start`]); its own id for a voice of
    /// no event. The manager counts instances (`SoundManager::Update` 0x005BD880), and an event of several parts is one.
    instance: VoiceId,
    /// Held by its owner (`Event::setPaused`), apart from its category's pause.
    paused: bool,
    /// Its owner's volume on it (the theme's fade of its track, `CMusicThemeContent_FMOD::SetVolume` 0x005BFFC0).
    volume: f32,
    /// The category its instance's start counted for the category ducking ([`CategoryDucking`]), as the project spells
    /// it; set on the instance's first voice only.
    counted: Option<String>,
    /// The playback limit its instance is registered under (its event's `UseMaxPlaybacksFix`), on the instance's first
    /// voice only.
    limit: Option<PlaybackLimit>,
    /// Stopped by the playback limits and still wanted: silent and held until the limits start it again.
    limited: bool,
}

/// An instance registered for its event's playback limit (`SoundEventInstance::Resolve` 0x005BA530: the user property
/// `UseMaxPlaybacksFix` equal to 1 puts it, by the path it was asked by, in the manager's map at +0xB8).
struct PlaybackLimit {
    path: String,
    max_playbacks: i32,
    max_distance: f32,
}

/// The event's user property that registers its instances for the playback limits (the string `Resolve` 0x005BA530 asks).
const USE_MAX_PLAYBACKS_FIX: &str = "UseMaxPlaybacksFix";

/// Every voice, and the sound files they come from.
#[derive(Resource)]
pub struct Mixer {
    pub bank: Arc<SoundBank>,
    next: VoiceId,
    voices: BTreeMap<VoiceId, Entry>,
    /// PARAGON_SOUND=off: nothing is played.
    pub off: bool,
    /// The ducks on the categories now (ducking.rs), by lower-case name: the gain a category's voices are given.
    pub ducks: std::collections::HashMap<String, f32>,
    /// The event instances of the ambient VO categories counted at the end of the last frame (the manager's +0x58,
    /// recounted by 0x005BD880 each frame, [`voice::update_ambient_vo_count`]), which the start of another is judged
    /// against ([`Mixer::refuses_ambient_vo`]).
    pub ambient_vo: usize,
    /// The sound settings table's rows the mixer applies.
    pub settings: SoundSettings,
    /// The three reverb instances' buses, which every voice's wet send goes to (reverb.rs).
    pub buses: Arc<ReverbBuses>,
    /// The categories the backend holds paused (`EventCategory::setPaused`, asked by 0x005C1A70), lower case: a voice of one
    /// does not move on, whether it began before the pause or after.
    paused_categories: std::collections::HashSet<String>,
    /// The manager's game mode (+0x5C), as `SoundManager::Update` 0x005BD880 is given it each frame.
    pub mode: GameMode,
    /// The events started as instances ([`Mixer::on_start`]) that have `#duck:` orders, each by its first voice, which stands
    /// for the instance: their ducks run while it sounds (ducking.rs).
    ducking: Vec<(VoiceId, EventRef)>,
    /// The tracks the events started since the last frame hand the music controller ([`Mixer::on_start`],
    /// `paragon_core::audio::event::start_track`), taken by gamesound.rs.
    music: Vec<paragon_core::audio::event::MusicOrder>,
    /// The category ducking events and each category's count of sounds started (the manager's +0xF4), loaded once from the
    /// `audio_categories` project.
    pub category_ducking: CategoryDucking,
}

/// Whether an event has a `#duck:` order among its parameter names (`ParseEventParameters` 0x005B9750 finds the prefix
/// anywhere in a name, `paragon_core::audio::mixer::order_rest`).
fn has_duck_orders(event: &EventRef) -> bool {
    event
        .event()
        .parameters
        .iter()
        .any(|p| paragon_core::audio::mixer::order_rest(&p.name, paragon_core::audio::mixer::DUCK_PREFIX).is_some())
}

/// The categories an event's `#pause:<category>[,...]` parameters name, the first field of each, once each
/// (`ParseEventParameters`: added once to the instance's list at +0x88; DAOLib dev/AUDIO.md).
pub fn pause_orders(event: &EventRef) -> Vec<String> {
    pause_names(event.event().parameters.iter().map(|p| p.name.as_str()))
}

/// The settings of an install's `sound_settings` table ([`SoundSettings`]).
pub fn read_sound_settings(install: &daolib_sys::Index) -> SoundSettings {
    // Settings::Load 0x005B5F20 reads sound_settings (table 273, rows 0 and 1 here).
    const TABLE: i32 = 273;
    // 0x005B5F20's second table.
    const INTERNAL_TABLE: i32 = 274;
    let value = |row: i32| {
        install
            .worksheet_cell(TABLE, row, "Value")
            .ok()
            .and_then(|c| c.number())
    };
    // Row 1, the virtual channels (0x005B5F20).
    let channels = install
        .worksheet_cell(INTERNAL_TABLE, 1, "Value")
        .ok()
        .and_then(|c| c.number());
    // Row 14 into +0x2C and row 17 into +0x38 (`SoundManager::LoadSoundSettings` 0x005B5F20).
    SoundSettings::from_values(value(0), value(1), channels, value(14), value(17))
}

impl Mixer {
    pub fn new(bank: Arc<SoundBank>) -> Self {
        let off = std::env::var("PARAGON_SOUND").is_ok_and(|v| v == "off");
        Self {
            bank,
            next: 1,
            voices: BTreeMap::new(),
            off,
            ducks: Default::default(),
            ambient_vo: 0,
            settings: SoundSettings::default(),
            buses: Arc::default(),
            paused_categories: Default::default(),
            mode: GameMode::default(),
            ducking: Vec::new(),
            music: Vec::new(),
            category_ducking: CategoryDucking::default(),
        }
    }

    /// The tracks the events started since the last call hand the music, in their starts' order.
    pub fn take_music_orders(&mut self) -> Vec<paragon_core::audio::event::MusicOrder> {
        std::mem::take(&mut self.music)
    }

    /// `SoundEventInstance::OnStart` (0x005B9170) for an event started on these voices, whatever started it (an effect, a
    /// creature, a sound object, a script, a cut, a line): its ducks (`SoundDuck::OnStart` for each `#duck:` order the instance
    /// holds, the walk 0x005B917A..0x005B91BF), which ducking.rs runs while the event's first voice sounds and lets hold and
    /// release once it ends (`OnStop` 0x005B9250 → `SoundDuck::OnStop`); then its pauses ([`Mixer::start_pauses`]). Each voice
    /// takes the instance's name, which [`Mixer::stop_sound`] compares ([`EventRef::event_path`]). A voice line played through a
    /// template first stops every other instance of the asked path (`StopByPath` 0x005BA100 in `Resolve`'s fallback,
    /// 0x005BA530), here where the instance starts, as each caller resolves and starts in one call.
    pub fn on_start(&mut self, voices: &[VoiceId], event: &EventRef) {
        if event.line.is_some() {
            self.stop_sound(&event.asked);
        }
        for v in voices {
            if let Some(e) = self.voices.get_mut(v) {
                e.event = Some(event.event_path());
                e.instance = voices[0];
            }
        }
        // `Resolve` registers the instance for its event's limit, and raises a 3-D event's fade-in to at least 100 ms
        // (0x005BAB36-0x005BAB5F): the event's own fade-in where it is longer, which FMOD plays in the exe.
        let e = event.event();
        if paragon_data::sound_files::event_property(e, USE_MAX_PLAYBACKS_FIX) == Some(1) {
            let three_d = e.mode & paragon_core::audio::event::MODE_3D != 0;
            let relative = e.mode & paragon_core::audio::event::MODE_HEAD_RELATIVE != 0;
            let fade_in =
                paragon_core::audio::playback_limits::limited_fade_in_ms(three_d, relative, e.fade_in_ms as i32);
            for v in voices {
                if let Some(entry) = self.voices.get_mut(v) {
                    entry.spec.fade_in = fade_in.max(0) as f32 / 1000.0;
                }
            }
            if let Some(first) = voices.first().and_then(|v| self.voices.get_mut(v)) {
                first.limit = Some(PlaybackLimit {
                    path: event.asked.clone(),
                    max_playbacks: e.max_playbacks as i32,
                    max_distance: e.max_distance,
                });
            }
        }
        // `SoundEventInstance::Start` raises its category's ducking count once the event plays (0x005BAE7E).
        let category = &event.event().category;
        if !category.is_empty()
            && let Some(first) = voices.first().and_then(|v| self.voices.get_mut(v))
        {
            first.counted = Some(category.clone());
            self.category_ducking.started(category);
        }
        if let Some(&first) = voices.first()
            && has_duck_orders(event)
        {
            self.ducking.push((first, event.clone()));
        }
        self.start_pauses(voices, event);
        // `SoundEventInstance::Start` (0x005BAC80): after `OnStart`, a non-empty track goes to `PlayTrack` (0x005BACD7..0x005BAD02),
        // whether or not the event then sounds.
        if let Some(order) =
            paragon_core::audio::event::start_track(event.event().parameters.iter().map(|p| p.name.as_str()))
        {
            self.music.push(order);
        }
    }

    /// The events whose ducks run ([`Mixer::on_start`]), each by its first voice, those whose voice has ended let go: their
    /// ducks are ducking.rs's to hold and release.
    pub fn ducking_events(&mut self) -> &[(VoiceId, EventRef)] {
        let voices = &self.voices;
        self.ducking.retain(|(v, _)| voices.contains_key(v));
        &self.ducking
    }

    /// `SoundManager::SetCategoryPaused` (0x005B7540): with the backend up (+0x90, 0x005B7583) the category is held or let go.
    /// The exe does it twice: the backend's category (`EventCategory::setPaused`, 0x005B7684, 0x005C1A70) always, and, for the
    /// names `ambient` (0x005B75A7), `vfxamb_combat` (0x005B75B7) and those starting `VO` (0x005B75BB), each of its instances
    /// whose category is the name (0x005B763C: `Pause` or `Resume`, 0x005B7645). Both reach the voices of that name, so the
    /// gate's effect cannot be heard here: one set of held names gives what is heard, looked up per voice instead of walking
    /// the instances. A voice sounds while its category is not in the set, whether it began before the pause or after.
    ///
    /// A pause reaches the category's children (`paragon_core::audio::categories::parent_category`): a voice is held by its category's own
    /// pause or its parent's, as a channel group is beneath its parent's.
    pub fn set_category_paused(&mut self, category: &str, paused: bool) {
        if self.off {
            return;
        }
        let lower = category.to_ascii_lowercase();
        if paused {
            self.paused_categories.insert(lower);
        } else {
            self.paused_categories.remove(&lower);
        }
    }

    /// `SoundEventInstance::OnStart` (0x005B9170), the `#pause:` half: each of the event's categories is paused as it starts
    /// (0x005B9235: `SetCategoryPaused(category, true)`), and given back as its instance ends (`OnStop` 0x005B9250, from
    /// 0x005BD880's sweep). The event's first voice stands for its instance.
    pub fn start_pauses(&mut self, voices: &[VoiceId], event: &EventRef) {
        self.begin_pauses(voices, pause_orders(event));
    }

    fn begin_pauses(&mut self, voices: &[VoiceId], categories: Vec<String>) {
        let Some(entry) = voices.first().and_then(|v| self.voices.get_mut(v)) else {
            return;
        };
        entry.pauses.clone_from(&categories);
        for c in &categories {
            self.set_category_paused(c, true);
        }
    }

    /// A voice's instance ends: `SoundEventInstance::OnStop` (0x005B9250) resumes each category its event paused
    /// (0x005B930F: `SetCategoryPaused(category, false)`), the list is then cleared with the instance. The sweep
    /// (0x005BD880) gives an instance that ended by itself `OnStop` only where its length is known and above 0; an
    /// instance here has a wave, so a length. The game's `#pause:` orders are all on `audio_categories`' `OnGamePause` and
    /// `OnGameloading`, which hold no wave (length 0) and are let go by their stop alone.
    fn end_voice(&mut self, id: VoiceId) {
        if let Some(entry) = self.voices.remove(&id) {
            for category in entry.pauses {
                self.set_category_paused(&category, false);
            }
            // The instance's deletion stops it (`~SoundEventInstance` 0x005BA350 calls `Stop`), which lowers the count.
            if let Some(category) = entry.counted {
                self.category_ducking.stopped(&category);
            }
        }
    }

    /// A stop asked of an instance (`SoundEventInstance::Stop` 0x005B9330) lowers its category's ducking count
    /// (0x005B93D0), whether it still plays or not.
    fn count_stop(&mut self, id: VoiceId) {
        if let Some(category) = self.voices.get(&id).and_then(|e| e.counted.clone()) {
            self.category_ducking.stopped(&category);
        }
    }

    /// Holds or lets go one voice (`Event::setPaused`), apart from its category's pause.
    pub fn set_paused(&mut self, id: VoiceId, paused: bool) {
        if let Some(e) = self.voices.get_mut(&id) {
            e.paused = paused;
        }
    }

    /// The owner's volume on a voice (a factor of its gain).
    pub fn set_volume(&mut self, id: VoiceId, volume: f32) {
        if let Some(e) = self.voices.get_mut(&id) {
            e.volume = volume;
        }
    }

    /// Whether the voice's wave is still loading (FMOD's `FMOD_EVENT_STATE_LOADING` for the event it plays).
    pub fn is_loading(&self, id: VoiceId) -> bool {
        self.voices
            .get(&id)
            .is_some_and(|e| matches!(e.state, State::Loading(_)))
    }

    /// Whether the voice has its channel (loaded and not ended; FMOD's `CHANNELSACTIVE`), held or not.
    pub fn is_sounding(&self, id: VoiceId) -> bool {
        self.voices.get(&id).is_some_and(|e| matches!(e.state, State::Live(_)))
    }

    /// Moves a voice to a place in its wave, ms (`SetChannelGroupPositionMs` 0x005BF470): one still loading starts there.
    pub fn set_position_ms(&mut self, id: VoiceId, ms: u32) {
        let Some(e) = self.voices.get_mut(&id) else { return };
        let secs = Duration::from_millis(u64::from(ms)).as_secs_f32();
        match &mut e.state {
            State::Loading(_) => (e.spec.start, e.spec.lead) = (secs, 0.0),
            State::Live(l) => {
                let at = secs % l.pcm.seconds().max(0.001);
                l.controls.seek_to((at * l.pcm.rate.max(1) as f32) as usize);
                (l.start, l.lead, l.age) = (at, 0.0, 0.0);
            }
        }
    }

    /// `SoundManager::UpdatePlaybackLimits` (0x005BBFF0), once a frame: each event's registered instances, by the path
    /// they were asked by, ordered by distance to the listener ([`paragon_core::audio::playback_limits::update_playback_limits`]);
    /// an instance past the limit is stopped and stays wanted (silent, held), one within it that is silent is started again
    /// from its start. Each stop and start moves its category's ducking count as the instance's own do (0x005B93D0,
    /// 0x005BAE7E).
    fn update_playback_limits(&mut self, listener: Vec3) {
        let mut groups: BTreeMap<&str, Vec<paragon_core::audio::playback_limits::LimitedVoice>> = BTreeMap::new();
        for (&id, e) in &self.voices {
            let Some(limit) = &e.limit else { continue };
            groups
                .entry(limit.path.as_str())
                .or_default()
                .push(paragon_core::audio::playback_limits::LimitedVoice {
                    key: id,
                    at: e.spec.spatial.as_ref().map_or(Vec3::ZERO, |s| s.at).core(),
                    max_distance: limit.max_distance,
                    max_playbacks: limit.max_playbacks,
                    playing: !e.limited,
                    valid: true,
                    stopped: match &e.state {
                        State::Loading(_) => e.stop_after.is_some(),
                        State::Live(l) => l.stopping,
                    },
                });
        }
        let mut orders = Vec::new();
        for mut group in groups.into_values() {
            for order in paragon_core::audio::playback_limits::update_playback_limits(&mut group, listener.core()) {
                orders.push(match order {
                    paragon_core::audio::playback_limits::LimitOrder::Stop(i) => (group[i].key, true),
                    paragon_core::audio::playback_limits::LimitOrder::Start(i) => (group[i].key, false),
                });
            }
        }
        for (instance, stop) in orders {
            if stop {
                self.count_stop(instance);
            } else if let Some(category) = self.voices.get(&instance).and_then(|e| e.counted.clone()) {
                self.category_ducking.started(&category);
            }
            for e in self.voices.values_mut().filter(|e| e.instance == instance) {
                e.limited = stop;
                if let State::Live(l) = &mut e.state {
                    if stop {
                        l.target = 0.0;
                        l.rate = voice::fade_rate(Some(e.spec.fade_out), 0.0);
                    } else {
                        l.controls.seek_to((e.spec.start * l.pcm.rate.max(1) as f32) as usize);
                        (l.start, l.lead, l.age, l.fade, l.target) = (e.spec.start, 0.0, 0.0, 0.0, 1.0);
                        l.rate = voice::fade_rate(None, e.spec.fade_in);
                    }
                }
            }
        }
    }

    /// The sync points of the voice's wave, ms, in order (`CollectSyncPoints` 0x005C47D0); none before it has loaded.
    pub fn sync_points_ms(&self, id: VoiceId) -> Vec<u32> {
        let Some(State::Live(l)) = self.voices.get(&id).map(|e| &e.state) else {
            return Vec::new();
        };
        l.pcm
            .markers
            .iter()
            .map(|m| Duration::from_secs_f32(m.max(0.0)).as_millis() as u32)
            .collect()
    }

    /// Where a voice is, in ms, as `GetChannelGroupPositionMs` (0x005BF2C0) answers for an event's channel group: the position of
    /// the first channel that gives one (`paragon_core::audio::sound_manager::channel_group_position_ms`). A voice here is the one channel of
    /// its group, so its own position is the answer, with no group built (a loop's wrapped); none before it sounds, as a group
    /// with no channel yet gives none.
    pub fn position_ms(&self, id: VoiceId) -> Option<u32> {
        let State::Live(l) = &self.voices.get(&id)?.state else {
            return None;
        };
        Some(paragon_core::audio::mixer::voice_position_ms(
            l.age, l.start, l.lead, l.seconds,
        ))
    }

    /// Whether a category is held: paused itself or under a paused parent.
    #[cfg(test)]
    fn category_held(&self, category: &str) -> bool {
        paragon_core::audio::categories::category_is_paused(category, |c| self.paused_categories.contains(c))
    }

    /// Whether the voice's category is held (tests).
    #[cfg(test)]
    fn is_held(&self, id: VoiceId) -> bool {
        self.voices
            .get(&id)
            .is_some_and(|e| self.category_held(&e.spec.category))
    }

    /// Whether the voice has been asked to stop (tests): a fade-out kept for its load, or one under way.
    #[cfg(test)]
    pub(crate) fn is_stopping(&self, id: VoiceId) -> bool {
        self.voices.get(&id).is_some_and(|e| match &e.state {
            State::Loading(_) => e.stop_after.is_some(),
            State::Live(l) => l.stopping,
        })
    }

    /// The place a voice is heard from and the reverb preset it was given (tests).
    #[cfg(test)]
    pub(crate) fn place_and_preset(&self, id: VoiceId) -> Option<(Option<Vec3>, String)> {
        let e = self.voices.get(&id)?;
        Some((e.spec.spatial.as_ref().map(|s| s.at), e.spec.reverb_preset.clone()))
    }

    /// `SoundManager::Update`'s restore (0x005BD970): once the mode is neither a conversation nor a cutscene, a voice left
    /// widened by its start goes back to the scale 1.0, and `ApplyMaxDistanceScale` (0x005B6AF0) is run again, which here is
    /// [`Spatial::reach`] reading the scale.
    fn restore_scales(&mut self) {
        let mode = self.mode;
        for s in self.voices.values_mut().filter_map(|e| e.spec.spatial.as_mut()) {
            if let Some(scale) = scale_after_cutscene(mode, s.scale) {
                s.scale = scale;
            }
        }
    }

    /// Whether the event is refused at its start ([`voice::refuses_ambient_vo`], the resolver, 0x005BA66C): a voice event
    /// of its own path ([`EventRef::own_category`]) of the ambient VO categories while the instances counted last frame have
    /// reached row 1's limit.
    pub fn refuses_ambient_vo(&self, event: &EventRef) -> bool {
        let full = voice::ambient_vo_full(self.settings.ambient_vo_limit, self.ambient_vo);
        voice::refuses_ambient_vo(&event.asked, event.own_category(), full)
    }

    /// Every sounding spatial voice with its occlusion and the gain it has before distance and occlusion: its volume, its
    /// fade, its category's options volume and duck (occlusion.rs).
    pub fn each_spatial(&mut self, volumes: &Volumes, mut f: impl FnMut(&Spatial, &mut OcclusionState, f32)) {
        for e in self.voices.values_mut() {
            if let (State::Live(l), Some(s)) = (&e.state, &e.spec.spatial) {
                let category = volumes.of(e.spec.music, &e.spec.category)
                    * paragon_core::audio::categories::duck_gain(&e.spec.category, &self.ducks); // the gain SetCategory stores, 0x005B6224
                f(s, &mut e.occlusion, e.spec.gain * l.fade * category);
            }
        }
    }

    /// Starts a voice: its wave loads in the background and it sounds once loaded.
    pub fn play(&mut self, spec: VoiceSpec) -> VoiceId {
        let id = self.next;
        self.next += 1;
        if self.off {
            return id;
        }
        let bank = self.bank.clone();
        let wave = spec.wave.clone();
        let task = AsyncComputeTaskPool::get().spawn(async move { bank.load(&wave) });
        self.voices.insert(
            id,
            Entry {
                spec,
                occlusion: OcclusionState::default(),
                pauses: Vec::new(),
                state: State::Loading(task),
                stop_after: None,
                event: None,
                instance: id,
                paused: false,
                volume: 1.0,
                counted: None,
                limit: None,
                limited: false,
            },
        );
        id
    }

    /// Whether the voice has not ended (loading or sounding).
    pub fn alive(&self, id: VoiceId) -> bool {
        self.voices.contains_key(&id)
    }

    /// Fades the voice out over `secs` and ends it.
    pub fn fade_out(&mut self, id: VoiceId, secs: f32) {
        let Some(e) = self.voices.get_mut(&id) else { return };
        match &mut e.state {
            State::Live(l) => {
                l.target = 0.0;
                l.rate = if secs > 0.0 { 1.0 / secs } else { f32::INFINITY };
                l.stopping = true;
            }
            State::Loading(_) => e.stop_after = Some(secs),
        }
    }

    /// Stops the voice as the game stops an event: by its own fade-out (`Event::stop(e, false)`).
    pub fn stop_event(&mut self, id: VoiceId) {
        self.count_stop(id);
        let fade = self.voices.get(&id).map(|e| e.spec.fade_out);
        if let Some(fade) = fade {
            self.fade_out(id, fade);
        }
    }

    /// `ScriptBackend::ForScript_StopSound` (0x005BA100): every instance the manager holds (+0xAC), whoever started it, whose
    /// name is the one asked ([`paragon_core::audio::music_ducks::stop_sound_matches`]) is stopped with its fade (`Stop(false)`, 0x005BA1D9:
    /// [`Mixer::stop_event`]).
    pub fn stop_sound(&mut self, name: &str) {
        let ids: Vec<VoiceId> = self
            .voices
            .iter()
            .filter(|(_, e)| {
                e.event
                    .as_deref()
                    .is_some_and(|ev| paragon_core::audio::music_ducks::stop_sound_matches(ev, name))
            })
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.stop_event(id);
        }
    }

    /// Ends the voice at once.
    pub fn stop(&mut self, id: VoiceId) {
        self.count_stop(id);
        self.fade_out(id, 0.0);
    }

    /// Scales a voice's gain by decibels (`SoundEventInstance::SetVolume` 0x005B9450: the gain of the dB, `DecibelsToGain`
    /// 0x005B6110, so never above 1).
    pub fn add_decibels(&mut self, id: VoiceId, db: f32) {
        if let Some(e) = self.voices.get_mut(&id) {
            e.spec.gain *= paragon_core::audio::event_properties::decibels_to_gain(db);
        }
    }

    /// `ForScript_PlaySound`'s settings (0x005BC7F0, [`paragon_core::audio::event_properties::SoundPlayParams`]) on the voices of the
    /// instance just started: the volume's gain on each one's, the pitch offset added to each one's pitch. The pitch is
    /// taken when a voice's wave is loaded, so this is for voices not yet sounding, as the exe sets both before `Start`.
    pub fn apply_play_params(
        &mut self,
        ids: &[VoiceId],
        params: &paragon_core::audio::event_properties::SoundPlayParams,
    ) {
        for id in ids {
            if let Some(e) = self.voices.get_mut(id) {
                e.spec.gain *= params.gain();
                e.spec.pitch += params.pitch();
            }
        }
    }

    /// A footstep's or a foley's voice, of a movement slot: whether it is tested for occlusion is
    /// [`paragon_core::audio::occlusion::play_movement_sound_instance`]'s (`PlayMovementSoundInstance` 0x006AA940, the instance's +0xBD),
    /// by whether its creature is the controlled one and its event's category. A voice heard as it is has no occlusion test.
    pub fn set_movement_instance_occludable(&mut self, id: VoiceId, controlled: bool) {
        if let Some(e) = self.voices.get_mut(&id)
            && let Some(s) = e.spec.spatial.as_mut()
        {
            s.occludable = paragon_core::audio::occlusion::play_movement_sound_instance(controlled, &e.spec.category);
        }
    }

    /// Moves a voice that is heard from a place.
    pub fn set_at(&mut self, id: VoiceId, at: Vec3) {
        if let Some(Entry {
            spec: VoiceSpec { spatial: Some(s), .. },
            ..
        }) = self.voices.get_mut(&id)
        {
            s.at = at;
        }
    }

    /// `SoundEventInstance::SetReverbPresetName` (0x005B69A0): the instance keeps the name (+0x54) and hands it to its content
    /// (slot +0x8C), whose send follows it from the next frame ([`paragon_core::audio::reverb_groups::reverb_send`]).
    pub fn set_reverb_preset_name(&mut self, id: VoiceId, name: &str) {
        if let Some(e) = self.voices.get_mut(&id) {
            name.clone_into(&mut e.spec.reverb_preset);
        }
    }
}

/// The listener in the game's space: where FMOD's is, and which way is right.
#[derive(Resource, Clone, Copy, Debug)]
pub struct Listener {
    pub at: Vec3,
    pub right: Vec3,
    /// Whether something has placed it yet.
    pub placed: bool,
}

impl Default for Listener {
    fn default() -> Self {
        Self {
            at: Vec3::ZERO,
            right: Vec3::X,
            placed: false,
        }
    }
}

/// A point of Bevy's space in the game's (the level's root is turned -90 degrees about X).
pub fn to_game(p: Vec3) -> Vec3 {
    crate::coords::to_game(p)
}

/// The level a voice's distance gives it ([`voice::rolloff`]): its own curve over the distance, or FMOD's rolloff.
fn rolloff(s: &Spatial, d: f32) -> f32 {
    let curve = s.envelope.as_ref().map(|e| move |x: f32| envelope_value(e, x));
    voice::rolloff(s.reach(), s.min, curve.as_ref().map(|c| c as &dyn Fn(f32) -> f32), d)
}

/// A voice's audibility, what `Event::getInfo` answers the occlusion test with (0x005B72F9, [`voice::audibility`]).
pub fn audibility(s: &Spatial, listener: &Listener, gain: f32, occlusion: f32) -> f32 {
    voice::audibility(gain, rolloff(s, s.offset(listener).length()), occlusion)
}

/// The left and right gains of a voice heard from `at`, and its distance ([`voice::pan_gains`] at its rolloff).
pub fn spatial_gains(listener: &Listener, s: &Spatial) -> (f32, f32, f32) {
    let to = s.offset(listener);
    let d = to.length();
    let level = rolloff(s, d);
    let (l, r) = voice::pan_gains(to.core(), listener.right.core());
    (level * l, level * r, d)
}

pub struct MixerPlugin;

/// The picker's enter and leave on the categories ([`picker_categories`]), in `StateTransition` after the mode's enter
/// hooks, as the switch is published (crate::modes).
fn add_mode_hooks(app: &mut App) {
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
/// `SetCategoryPaused` outside the sound events is taken from the frame's facts too: `CClientExoApp::SetPaused` (0x005D6740) as
/// the game's pause flag changes, with the mode it is then in (its duck too: `paragon_core::audio::ducking::Ducking::set_paused`).
/// The other is the switch's ([`picker_categories`]).
fn track_mode(
    controller: Option<Res<paragon_core::game_modes::game_mode_controller::GameModeController>>,
    clock: Option<Res<paragon_core::world::state::timer::WorldClock>>,
    mut mixer: ResMut<Mixer>,
    ducking: Option<ResMut<crate::audio::ducking::Ducking>>,
) {
    let (Some(controller), Some(clock)) = (controller, clock) else {
        return;
    };
    let mode = controller.mode();
    mixer.mode = mode;
    if let Some((categories, paused)) = ducking.and_then(|mut d| d.0.set_paused(clock.paused(), mode)) {
        for category in categories {
            mixer.set_category_paused(category, paused);
        }
    }
}

/// `GameModePartyPicker::Enter` and `Leave` (0x0076CF40, 0x0076BEC0) on the categories, for each switch as it is published
/// (crate::modes): the picker's enter holds them and its leave lets them go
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

/// The options' volumes (`AudioOptions`): each category's gain, -60 dB (silence) where its sounds are disabled.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Volumes {
    pub effects: f32,
    pub music: f32,
    pub dialog: f32,
    /// Whether a movie's sound is on ([`paragon_core::video::movie_player::sound_enabled`]): the sound effects' switch and
    /// slider alone.
    pub movie_sound: bool,
}

impl Default for Volumes {
    fn default() -> Self {
        Self {
            effects: 1.0,
            music: 1.0,
            dialog: 1.0,
            movie_sound: true,
        }
    }
}

impl Volumes {
    pub fn from_options(o: &paragon_core::gui::panels::options::Options) -> Self {
        let gain = |disabled: &str, volume: &str| {
            voice::options_gain(
                o.number(disabled) != 0.0,
                o.number("AudioOptions.SoundDisabled") != 0.0,
                o.number(volume),
            )
        };
        Self {
            effects: gain("AudioOptions.SFXDisabled", "AudioOptions.SoundFXVolume"),
            music: gain("AudioOptions.MusicDisabled", "AudioOptions.MusicVolume"),
            dialog: gain("AudioOptions.DialogDisabled", "AudioOptions.DialogVolume"),
            movie_sound: paragon_core::video::movie_player::sound_enabled(
                o.number("AudioOptions.SFXDisabled") != 0.0,
                o.number("AudioOptions.SoundFXVolume"),
            ),
        }
    }

    /// The gain of a voice of a category: the music's its own, a spoken one's the dialogue's, the rest the effects'
    /// ([`voice_category_gain`]).
    fn of(&self, music: bool, category: &str) -> f32 {
        voice_category_gain(music, category, self.music, self.dialog, self.effects)
    }
}

/// FMOD's listener, placed as `CClientExoApp::UpdateSoundListener` (0x005D6610) and a playing cut place it
/// ([`paragon_core::audio::listener::update_sound_listener`]): outside a conversation or a cutscene 0.17 of the way (sound_settings row 17)
/// from the controlled creature's place 1.8 m up to the camera; in one, where a cut plays, its camera actor's place and
/// orientation (`CutscenePlayer::Step` 0x007DD4C0: `SoundManager::SetListenerPosition(camera position, null)` at 0x007DD717,
/// `SetListenerOrientationFromQuat` after it), else the game camera's (`CutscenePlayer::Update`, 0x007E3DAC), and with no cut
/// left where it was.
fn place_listener(
    cutscenes: Option<Res<crate::conversation::cutscene::Cutscenes>>,
    mode: Res<bevy::state::state::State<paragon_core::gui::GameMode>>,
    mixer: Res<Mixer>,
    mut listener: ResMut<Listener>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    player: Query<&GlobalTransform, With<crate::movement::follow::Controlled>>,
) {
    let _phase = daolib_sys::profile::phase("sys mixer::place_listener");
    let playing = cutscenes.as_ref().and_then(|c| c.playing.as_ref());
    if let Some((eye, turn, _)) = playing.and_then(|p| p.camera) {
        listener.at = eye;
        listener.right = (turn * Vec3::X)
            .truncate()
            .try_normalize()
            .map_or(Vec3::X, |r| r.extend(0.0));
        listener.placed = true;
        return;
    }
    let cam = cameras.iter().next();
    let cam_at = cam.map(|c| to_game(c.translation()));
    let mode = *mode.get();
    let place = paragon_core::audio::listener::update_sound_listener(
        mode,
        cam_at.core(),
        player.single().ok().map(|p| to_game(p.translation()).core()),
        playing.and(cam_at).core(),
        mixer.settings.listener_blend,
    );
    let paragon_core::audio::listener::ListenerPlace::At(at) = place else {
        return;
    };
    // The orientation is the camera's where the position is (0x005D6701), not in a load, the start menu or no mode.
    use paragon_core::gui::GameMode;
    if let Some(cam) = cam.filter(|_| !matches!(mode, GameMode::Loading | GameMode::Pregame | GameMode::Invalid)) {
        let right = to_game(cam.right().as_vec3());
        listener.right = Vec3::new(right.x, right.y, 0.0).try_normalize().unwrap_or(Vec3::X);
    }
    listener.at = at.glam();
    listener.placed = true;
}

/// Polls the loads, starts what has loaded, and sets every voice's gain for the frame.
///
/// It is the mixer's share of `SoundManager::Update` (0x005BD880), whose walk over the manager's instances (+0xAC) is, per
/// instance: the cutscene's wider reach undone once the mode is neither 4 nor 5 ([`Mixer::restore_scales`], 0x005BD970);
/// for one that plays (`IsPlaying(1)`, 0x005BD9DD) the ambient VO count (the end of this system,
/// [`voice::update_ambient_vo_count`]) and its volume and pitch set again from its category's and its own
/// (`ApplyVolumeAndPitch` 0x005B6630, the gains computed here each frame); for one that does not, `OnStop` (0x005BDA0C,
/// [`Mixer::end_voice`], as the voice ends). The rest of the function is other systems': the mode ([`track_mode`]), the
/// ducks (ducking.rs, 0x005BD8DE), the occlusion (occlusion.rs: the cache's reset 0x005BD8E9, `SmoothOcclusion` 0x005BD952,
/// `TestOcclusion` 0x005BDBEB), the playback limits (0x005BDC26), the emitters' places handed to their sounds
/// (creature_sound.rs, 0x005BDC7B) and the music's controller (music.rs, 0x005BDC98).
///
/// A voice still loading is counted as playing: the exe's start is FMOD's own and answers `IsPlaying` at once
/// (`Start` 0x005BAEB9 asks it), the load's delay is this mixer's.
///
/// Left:
/// - The `cutscene` parameter set back to 0.0 with the reach (`SetParameter`, 0x005BD993..0x005BD9BB), and the stop of an
///   instance the manager owns (+0xBE, set by `PinProject` 0x005BAF30) once it has played 3 s past the end of its `time`
///   parameter's range (+0x20, `Resolve` 0x005BAA4A; the range's end is the info's +0xC, `getRange` at 0x005BF7E4;
///   0x005BDB2F..0x005BDB6A). Both act on a parameter FMOD moves while the event plays; this mixer picks an event's parts
///   from its parameters once, at its start, runs no `time`, and a voice ends with its wave.
/// - The owned instance's deletion (0x005BDA13..0x005BDB23): one that no longer plays is deleted once it has played and
///   been started (+0xC and +0x8 at 0 or more), or 2 s after a start that never played (0x00AE1998), unless its `time`
///   has not run out, a duck of its is not done (state 4) or it still holds a paused category. A voice here is its
///   instance and is let go as it ends, for every owner; what the exe keeps the object for is not heard (the ducks hold and
///   release after it, ducking.rs), and the 2 s are FMOD's load, which this mixer's own stands for.
/// - The backend's own update (the manager's +0x90, slot +0xC, 0x005BDCB3): FMOD's.
fn drive(
    time: Res<Time<crate::frame::Frame>>,
    listener: Res<Listener>,
    volumes: Res<Volumes>,
    reverb: Option<Res<crate::audio::ambience::ListenerReverbState>>,
    mut mixer: ResMut<Mixer>,
    mut commands: Commands,
    mut clips: ResMut<Assets<Clip>>,
) {
    let _phase = daolib_sys::profile::phase("sys mixer::drive");
    let buses = mixer.buses.clone();
    let dt = time.delta_secs();
    let mut ended = Vec::new();
    let ids: Vec<VoiceId> = mixer.voices.keys().copied().collect();
    let ducks = mixer.ducks.clone();
    let paused_categories = mixer.paused_categories.clone();
    mixer.restore_scales();
    for id in ids {
        let Some(entry) = mixer.voices.get_mut(&id) else {
            continue;
        };
        if let State::Loading(task) = &mut entry.state {
            let Some(done) = block_on(future::poll_once(task)) else {
                continue;
            };
            match done {
                Err(e) => {
                    warn!("sound {}: {e}", entry.spec.label);
                    ended.push(id);
                    continue;
                }
                Ok(pcm) => {
                    let spec = &entry.spec;
                    let controls = Arc::new(Controls::default());
                    controls.set(0.0, 0.0);
                    let rate = pcm.rate.max(1) as f32;
                    let (start, lead) = (spec.start, spec.lead);
                    let clip = Clip {
                        pcm: pcm.clone(),
                        controls: controls.clone(),
                        start: (start * rate) as usize,
                        lead: (lead * rate) as usize,
                        looping: spec.looping,
                        tap: Some((buses.clone(), 2f32.powf(spec.pitch))),
                        bus: None,
                    };
                    let speed = 2f32.powf(spec.pitch);
                    let entity = commands
                        .spawn((
                            Name::new(format!("sound {}", spec.label)),
                            AudioPlayer::<Clip>(clips.add(clip)),
                            PlaybackSettings::ONCE.with_speed(speed),
                        ))
                        .id();
                    info!(
                        "sound: {} ({}#{}, {:.1} s{})",
                        spec.label,
                        spec.wave.bank,
                        spec.wave.index,
                        pcm.seconds(),
                        if spec.looping { ", looped" } else { "" }
                    );
                    let stopping = entry.stop_after.is_some();
                    entry.state = State::Live(Live {
                        entity,
                        pcm: pcm.clone(),
                        start,
                        lead,
                        controls,
                        seconds: pcm.seconds() / speed,
                        age: 0.0,
                        fade: if spec.fade_in > 0.0 { 0.0 } else { 1.0 },
                        target: if stopping { 0.0 } else { 1.0 },
                        rate: voice::fade_rate(entry.stop_after, spec.fade_in),
                        stopping,
                    });
                }
            }
        }
        let State::Live(live) = &mut entry.state else { continue };
        // A paused voice holds its time and its fade; one being stopped is not held (it ends).
        let held = (entry.paused
            || (entry.limited && live.fade <= 0.0)
            || paragon_core::audio::categories::category_is_paused(&entry.spec.category, |c| {
                paused_categories.contains(c)
            }))
            && !live.stopping;
        live.controls.set_paused(held);
        if !held {
            live.age += dt;
            live.fade = voice::fade_step(live.fade, live.target, live.rate, dt);
        }
        let spec = &entry.spec;
        // The duck's gain per category as the backend's SetCategory holds it (0x005B6224).
        let duck = paragon_core::audio::categories::duck_gain(&spec.category, &ducks); // 0x005B6224
        let category = volumes.of(spec.music, &spec.category) * duck * entry.volume;
        let (mut left, mut right) = (spec.gain * live.fade * category, spec.gain * live.fade * category);
        let (mut wet_left, mut wet_right) = (left, right);
        if let Some(s) = &spec.spatial {
            let (l, r, _) = spatial_gains(&listener, s);
            // FMOD's dry gain under a direct occlusion (INFERRED, occlusion.rs); the reverb occlusion is always 0.
            let open = 1.0 - entry.occlusion.applied();
            left *= l * open;
            right *= r * open;
            wet_left *= l;
            wet_right *= r;
        }
        live.controls.set(left, right);
        let send = reverb.as_ref().map_or(NO_SEND, |r| {
            send_of(&spec.reverb_path, &spec.reverb_preset, spec.music, &r.groups)
        });
        live.controls.set_wet(wet_left, wet_right, send);
        let length = voice::voice_seconds(live.seconds, live.start, 2f32.powf(spec.pitch), live.lead);
        let done = !spec.looping && live.age >= length;
        if done || (live.stopping && live.fade <= 0.0) {
            commands.entity(live.entity).try_despawn();
            ended.push(id);
        }
    }
    for id in ended {
        mixer.end_voice(id);
    }
    mixer.update_playback_limits(listener.at);
    // The manager's recount of the ambient VO instances (0x005BD8EE..0x005BDBC1), for the next frame's starts. Without a
    // backend (the `JZ` at 0x005BD8CB; here the mixer off) the count is left as it was.
    if mixer.off {
        return;
    }
    mixer.ambient_vo =
        voice::update_ambient_vo_count(mixer.voices.values().map(|e| (e.spec.category.as_str(), e.instance)));
}

/// The reverb instance a voice sends to ([`NO_SEND`] for none), by `ApplyReverbInstance` (0x005C1B40) and
/// `SetEventReverbInstance` (0x005BE6A0): core's [`reverb_send`](paragon_core::audio::reverb_groups::reverb_send) with its dry flag
/// ([`paragon_core::audio::reverb_groups::reverb_dry`]).
/// An event with `audio_cat` in its path keeps its authored sends (0x005C1B40 returns before `SetEventReverbInstance`): the
/// events of that project, `audio_categories.fev`, are the ducks and pauses of the categories and hold no wave to send, so
/// there is nothing to send here.
fn send_of(path: &str, preset: &str, music: bool, groups: &paragon_core::audio::reverb_groups::ReverbGroups) -> u32 {
    use paragon_core::audio::reverb_groups::ReverbSend;
    use paragon_core::audio::reverb_groups::reverb_send;
    match reverb_send(
        path,
        preset,
        paragon_core::audio::reverb_groups::reverb_dry(path, music),
        groups,
    ) {
        ReverbSend::Instance(i) => u32::from(i),
        ReverbSend::Authored | ReverbSend::Dry => NO_SEND,
    }
}

/// The reverb buses: starts their outputs once, reads the presets of `master_reverb.fev` once, and each frame gives every
/// instance the design of the preset its group holds, faded as the exe fades it (reverb.rs, [`GroupProps`]).
fn reverb_buses(
    mixer: ResMut<Mixer>,
    reverb: Option<Res<crate::audio::ambience::ListenerReverbState>>,
    mut presets: ResMut<ReverbPresets>,
    mut clips: ResMut<Assets<Clip>>,
    mut commands: Commands,
    mut started: Local<(bool, paragon_core::audio::reverb::GroupProps)>,
) {
    if mixer.off {
        return;
    }
    if !started.0 {
        started.0 = true;
        if let Some(fev) = mixer.bank.project("master_reverb") {
            *presets = ReverbPresets::from_fev(&fev);
            info!("reverb: {} presets", fev.project.reverbs.len());
        } else {
            warn!("reverb: master_reverb.fev not found, every reverb is off");
        }
        for (i, instance) in mixer.buses.instances.iter().enumerate() {
            let clip = Clip {
                pcm: Arc::new(PcmData {
                    samples: Vec::new(),
                    rate: paragon_core::audio::reverb::RATE as u32,
                    channels: 2,
                    markers: Vec::new(),
                }),
                controls: Arc::new(Controls::default()),
                start: 0,
                lead: 0,
                looping: false,
                tap: None,
                bus: Some(instance.clone()),
            };
            commands.spawn((
                Name::new(format!("reverb instance {i}")),
                AudioPlayer::<Clip>(clips.add(clip)),
                PlaybackSettings::ONCE,
            ));
        }
    }
    let Some(reverb) = reverb else { return };
    let props = started.1.step(&reverb.groups, &presets);
    for (instance, p) in mixer.buses.instances.iter().zip(props) {
        instance.set_design(paragon_core::audio::reverb::ReverbDesign::of(&p));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wave of no samples, for a voice made live by hand.
    fn silent_pcm() -> Arc<PcmData> {
        Arc::new(PcmData {
            samples: Vec::new(),
            rate: 100,
            channels: 1,
            markers: Vec::new(),
        })
    }

    fn clip(samples: Vec<i16>, channels: u16, start: usize, lead: usize, looping: bool) -> Clip {
        let controls = Arc::new(Controls::default());
        controls.set(1.0, 0.5);
        Clip {
            pcm: Arc::new(PcmData {
                samples,
                rate: 100,
                channels,
                markers: vec![],
            }),
            controls,
            start,
            lead,
            looping,
            tap: None,
            bus: None,
        }
    }

    #[test]
    fn an_event_sends_to_the_listeners_reverb_unless_its_group_is_gui_music_or_master() {
        let mut g = paragon_core::audio::reverb_groups::ReverbGroups::default();
        g.set_reverb("hall", 0.0);
        g.set_reverb_presets(&["hall".into(), "cave".into(), "".into()]);
        // No preset of its own: group 1, FMOD instance 0.
        assert_eq!(send_of("bhm100/amb/wind", "", false, &g), 0);
        // A preset a group holds: that group's instance (group 2 holds "cave" after the listener's "hall"... by name).
        assert_eq!(send_of("bhm100/amb/drip", "cave", false, &g), 1);
        // A preset no group holds falls back to the listener's.
        assert_eq!(send_of("bhm100/amb/drip", "nowhere", false, &g), 0);
        // gui, music and master are dry; so is the music's voice.
        assert_eq!(send_of("glo_gui/gui/click", "", false, &g), NO_SEND);
        assert_eq!(send_of("x/music/theme", "", false, &g), NO_SEND);
        assert_eq!(send_of("x/master/y", "", false, &g), NO_SEND);
        assert_eq!(send_of("a/b/c", "", true, &g), NO_SEND);
        // audio_cat keeps its authored sends: none of ours.
        assert_eq!(send_of("audio_cat/duck", "", false, &g), NO_SEND);
    }

    fn test_mixer() -> Mixer {
        AsyncComputeTaskPool::get_or_init(Default::default);
        let mut m = Mixer::new(Arc::new(SoundBank::new(std::path::Path::new("."))));
        m.off = false;
        m
    }

    fn test_voice(m: &mut Mixer, category: &str) -> VoiceId {
        let mut spec = VoiceSpec::new(
            "test",
            Wave {
                bank: "none".into(),
                index: 0,
            },
            1.0,
        );
        spec.category = category.into();
        m.play(spec)
    }

    /// `GameModePartyPicker::Enter` (0x0076CF40) shall hold `ambient` and `vfxamb_combat` (0x0076CFD5, 0x0076D00B) as the switch
    /// enters the picker, and its `Leave` (0x0076BEC0) let them go (0x0076C0B8, 0x0076C0F0) as the switch leaves it, at the
    /// switch; a switch between other modes shall touch neither.
    #[test]
    fn the_pickers_enter_and_leave_hold_and_release_its_categories_at_the_switch() {
        let mut m = test_mixer();
        let ambient = test_voice(&mut m, "ambient");
        let combat = test_voice(&mut m, "vfxamb_combat");
        let mut app = App::new();
        crate::scripting::rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.insert_resource(m).add_plugins(crate::modes::ModesPlugin);
        add_mode_hooks(&mut app);
        app.update();
        let held = |app: &App| {
            let m = app.world().resource::<Mixer>();
            (m.is_held(ambient), m.is_held(combat))
        };
        assert_eq!(held(&app), (false, false));
        crate::modes::enter_for_test(app.world_mut(), GameMode::Gui);
        assert_eq!(held(&app), (false, false), "another mode's switch");
        crate::modes::enter_for_test(app.world_mut(), GameMode::PartyPicker);
        assert_eq!(held(&app), (true, true), "the picker's enter");
        crate::modes::enter_for_test(app.world_mut(), GameMode::Explore);
        assert_eq!(held(&app), (false, false), "the picker's leave");
    }

    /// `ForScript_PlaySound` 0x005BC7F0 sets the block's volume (0x005BC8AC) and pitch offset (0x005BC8BF) on its new
    /// instance before `Start` (0x005BC8FC): each voice of the instance, not yet sounding, takes the gain on its own and
    /// the offset added to its own pitch; a voice of another instance is untouched.
    #[test]
    fn for_script_play_sound_settings_reach_only_the_new_instances_voices_before_they_sound() {
        let mut m = test_mixer();
        let a = test_voice(&mut m, "ambient");
        let b = test_voice(&mut m, "ambient");
        let other = test_voice(&mut m, "ambient");
        m.voices.get_mut(&b).unwrap().spec.gain = 0.5;
        m.voices.get_mut(&b).unwrap().spec.pitch = 0.25;
        let params = paragon_core::audio::event_properties::SoundPlayParams {
            volume: Some(-6.0),
            pitch_offset: Some(0.5),
        };
        m.apply_play_params(&[a, b], &params);
        let gain = paragon_core::audio::event_properties::decibels_to_gain(-6.0);
        assert!(matches!(m.voices[&a].state, State::Loading(_)));
        assert_eq!((m.voices[&a].spec.gain, m.voices[&a].spec.pitch), (gain, 0.5));
        assert_eq!((m.voices[&b].spec.gain, m.voices[&b].spec.pitch), (0.5 * gain, 0.75));
        assert_eq!((m.voices[&other].spec.gain, m.voices[&other].spec.pitch), (1.0, 0.0));
    }

    /// A block of no flags (the null block of every caller but `PlayPhaseSound`) leaves the voices as the event made them.
    #[test]
    fn for_script_play_sound_without_settings_leaves_the_voices_as_they_are() {
        let mut m = test_mixer();
        let a = test_voice(&mut m, "ambient");
        m.apply_play_params(&[a], &paragon_core::audio::event_properties::SoundPlayParams::default());
        assert_eq!((m.voices[&a].spec.gain, m.voices[&a].spec.pitch), (1.0, 0.0));
    }

    // SetCategoryPaused 0x005B7540, 0x005B7684: the backend's category is paused whatever the name, one the instance walk
    // never reaches (footsteps is neither ambient, vfxamb_combat nor VO…, 0x005B75BB) included.
    #[test]
    fn set_category_paused_0x005b7540_holds_the_backends_category_for_any_name() {
        let mut m = test_mixer();
        let steps = test_voice(&mut m, "footsteps");
        m.set_category_paused("footsteps", true);
        assert!(m.is_held(steps));
    }

    // 0x005B7684: the category itself is held (the backend's), so a voice of it begun after the pause is held too, until resumed.
    #[test]
    fn set_category_paused_0x005b7540_holds_voices_begun_after_the_pause() {
        let mut m = test_mixer();
        m.set_category_paused("footsteps", true);
        let later = test_voice(&mut m, "footsteps");
        assert!(m.is_held(later));
        m.set_category_paused("footsteps", false);
        assert!(!m.is_held(later));
    }

    // 0x005B75A7 ambient, 0x005B75B7 vfxamb_combat and 0x005B75BB a name with VO at its start: the instances of that category
    // (0x005B763C) are paused (0x005B6670) in the same call, and resumed (0x005B6690) by the call that lets it go. The callers'
    // names: the party picker's (0x0076CFD5, 0x0076D00B) and the pause's speech (0x005D687B..0x005D68E3).
    #[test]
    fn set_category_paused_0x005b7540_holds_the_walked_names_instances_at_once() {
        let mut m = test_mixer();
        let names = paragon_core::audio::categories::PARTY_PICKER_CATEGORIES
            .iter()
            .chain(paragon_core::audio::categories::PAUSE_SPEECH_CATEGORIES.iter());
        for name in names {
            let v = test_voice(&mut m, &name.to_ascii_lowercase());
            m.set_category_paused(name, true);
            assert!(m.is_held(v), "{name}: held by the call");
            m.set_category_paused(name, false);
            assert!(!m.is_held(v), "{name}: let go by the call");
        }
    }

    // 0x005B763C: an instance whose category is another name is not touched; the backend's category holds its children
    // (vfxamb_combat under vfxambient, `parent_category`), not its siblings or its parent.
    #[test]
    fn set_category_paused_0x005b7540_holds_the_named_category_and_its_children_only() {
        let mut m = test_mixer();
        let ambient = test_voice(&mut m, "ambient");
        let speech = test_voice(&mut m, "voambient");
        let steps = test_voice(&mut m, "footsteps");
        m.set_category_paused("ambient", true);
        assert!(m.is_held(ambient) && !m.is_held(speech) && !m.is_held(steps));
        let parent = test_voice(&mut m, "vfxambient");
        let child = test_voice(&mut m, "vfxamb_combat");
        m.set_category_paused("vfxambient", true);
        assert!(
            m.is_held(parent) && m.is_held(child),
            "the parent's pause holds its child"
        );
        m.set_category_paused("vfxambient", false);
        m.set_category_paused("vfxamb_combat", true);
        assert!(
            m.is_held(child) && !m.is_held(parent),
            "the child's pause does not hold its parent"
        );
    }

    // 0x005B7583: with no backend (+0x90 null; here the mixer off) nothing is paused.
    #[test]
    fn set_category_paused_0x005b7540_with_no_backend_does_nothing() {
        let mut m = test_mixer();
        let ambient = test_voice(&mut m, "ambient");
        m.off = true;
        m.set_category_paused("ambient", true);
        assert!(!m.is_held(ambient));
        assert!(m.paused_categories.is_empty());
    }

    // 0x005B7684 with false, and 0x005B6690 for the walked names: a voice held since before the call sounds again, and the
    // other categories held stay held.
    #[test]
    fn set_category_paused_0x005b7540_resuming_lets_the_held_voices_go() {
        let mut m = test_mixer();
        let ambient = test_voice(&mut m, "ambient");
        let steps = test_voice(&mut m, "footsteps");
        m.set_category_paused("ambient", true);
        m.set_category_paused("footsteps", true);
        m.set_category_paused("ambient", false);
        assert!(!m.is_held(ambient));
        assert!(m.is_held(steps), "another category's pause stands");
        m.set_category_paused("footsteps", false);
        assert!(!m.is_held(steps));
        assert!(m.paused_categories.is_empty());
    }

    // OnStart 0x005B9170 pauses each category of its #pause: orders; OnStop 0x005B9250 resumes them and clears the list.
    // OnStart: 0x005B917A and 0x005B918F (the duck list, none or empty: the pauses follow), 0x005B9196 and 0x005B91A5 (the
    // walk's bounds, Rust's slices), 0x005B91BF (the next duck); then 0x005B91C9 and 0x005B91EE (no categories: return),
    // 0x005B91FB and 0x005B921A (bounds), 0x005B9242 (the next category). OnStop: the same at 0x005B925A, 0x005B926F,
    // 0x005B9276, 0x005B9285, 0x005B929F (ducks) and 0x005B92AF, 0x005B92D1, 0x005B92DB, 0x005B92F7, 0x005B931C (categories).
    // The ducks' half is ducking.rs's, where a duck restarts per envelope; an event with no `#pause:` order has no category
    // to walk and starts and ends with nothing paused.
    #[test]
    fn an_event_pauses_its_categories_as_it_starts_and_gives_them_back_as_it_ends() {
        let names = [
            "music_state",
            "#pause:movement",
            "#pause:VOambient_ss, 33,0,33,-6",
            "#pause:movement",
            "#duck:music,1,1,1,-6",
        ];
        let orders = pause_names(names.into_iter());
        assert_eq!(orders, ["movement", "VOambient_ss"], "once each, the first field");
        let mut m = test_mixer();
        let quiet = test_voice(&mut m, "voambient_ss");
        let event_voice = test_voice(&mut m, "cutscene");
        m.begin_pauses(&[event_voice], orders);
        assert!(
            m.is_held(quiet),
            "0x005B9235: SetCategoryPaused(category, true) for each"
        );
        assert!(m.paused_categories.contains("movement"));
        m.end_voice(event_voice);
        assert!(!m.is_held(quiet), "0x005B930F: resumed as the instance stops");
        assert!(m.paused_categories.is_empty());
        assert!(!m.alive(event_voice));
        // No orders: no category is walked.
        let plain = test_voice(&mut m, "cutscene");
        m.begin_pauses(&[plain], Vec::new());
        assert!(m.paused_categories.is_empty());
        m.end_voice(plain);
        assert!(m.paused_categories.is_empty());
    }

    /// An event of no layers whose parameters are named `names`, in a project of its own.
    fn event_named(path: &str, names: &[&str]) -> EventRef {
        let event = fev::Event {
            simple: true,
            name: path.rsplit('/').next().unwrap_or(path).into(),
            guid: [0; 16],
            volume: 1.0,
            pitch: 0.0,
            pitch_randomization: 0.0,
            volume_randomization: 0.0,
            unknown16: 0,
            max_playbacks: 1,
            unknown24: 0,
            mode: 0,
            min_distance: 1.0,
            max_distance: 10.0,
            flags2: 0,
            speakers: [0.0; 8],
            cone_inside: 360.0,
            cone_outside: 360.0,
            cone_outside_volume: 1.0,
            max_playbacks_behaviour: 0,
            doppler: 0.0,
            reverb_dry: 0.0,
            reverb_wet: 0.0,
            spread: 0.0,
            fade_in_ms: 0,
            fade_out_ms: 0,
            spawn_intensity: 0.0,
            spawn_intensity_randomization: 0.0,
            pan_level: 0.0,
            position_randomization: 0,
            layers: Vec::new(),
            parameters: names
                .iter()
                .map(|n| fev::Parameter {
                    name: (*n).into(),
                    velocity: 0.0,
                    min: 0.0,
                    max: 1.0,
                    flags: 0,
                    seek_speed: 0.0,
                    unknown: [0; 2],
                })
                .collect(),
            properties: Vec::new(),
            unknown_tail: 1,
            category: "cutscene".into(),
        };
        let project = fev::Project {
            version: fev::VERSION,
            unknown: [0; 2],
            name: "test".into(),
            banks: Vec::new(),
            categories: fev::Category {
                name: "master".into(),
                volume: 1.0,
                pitch: 0.0,
                unknown: [0; 2],
                children: Vec::new(),
            },
            groups: Vec::new(),
            templates: Vec::new(),
            definitions: Vec::new(),
            reverbs: Vec::new(),
            trailer: Vec::new(),
        };
        EventRef {
            fev: Arc::new(paragon_data::sound_files::Project {
                project,
                events: vec![paragon_data::sound_files::ProjectEvent {
                    path: path.into(),
                    event,
                }],
            }),
            index: 0,
            asked: path.into(),
            line: None,
        }
    }

    // OnStart 0x005B9170, 0x005B917A..0x005B91BF: every `#duck:` order of the instance starts as it does (SoundDuck::OnStart
    // 0x005B6240), its ducks run while it sounds, the first voice standing for the instance.
    #[test]
    fn on_start_0x005b9170_starts_the_events_ducks() {
        let mut m = test_mixer();
        let event = event_named(
            "x/vo/1_m",
            &["#duck:music,500,0,2000,-6", "#duck:ambient,500,0,2000,-3"],
        );
        let (a, b) = (
            test_voice(&mut m, "voconversation"),
            test_voice(&mut m, "voconversation"),
        );
        m.on_start(&[a, b], &event);
        let running: Vec<VoiceId> = m.ducking_events().iter().map(|(v, _)| *v).collect();
        assert_eq!(running, [a]);
        assert_eq!(
            m.ducking_events()[0].1.event().parameters.len(),
            2,
            "both orders, the event's own"
        );
    }

    // 0x005B91C1..0x005B9242: each category of the event's `#pause:` orders is paused (SetCategoryPaused(name, true)).
    #[test]
    fn on_start_0x005b9170_pauses_each_category_its_orders_name() {
        let mut m = test_mixer();
        let event = event_named("x/cs/score", &["#pause:movement", "volume", "#pause:VOambient,1,2"]);
        let steps = test_voice(&mut m, "movement");
        let speech = test_voice(&mut m, "voambient");
        let other = test_voice(&mut m, "footsteps");
        let v = test_voice(&mut m, "cutscene");
        m.on_start(&[v], &event);
        assert!(m.is_held(steps) && m.is_held(speech));
        assert!(!m.is_held(other), "a category no order names plays on");
    }

    // The list at +0x8C holds each name once (ParseEventParameters' FindOrAppend), so OnStart pauses a twice-named category
    // once, and OnStop gives it back once.
    #[test]
    fn on_start_0x005b9170_pauses_a_category_named_twice_once() {
        let event = event_named("x/cs/score", &["#pause:movement", "#pause:movement,1"]);
        assert_eq!(pause_orders(&event), ["movement"]);
        let mut m = test_mixer();
        let v = test_voice(&mut m, "cutscene");
        m.on_start(&[v], &event);
        m.end_voice(v);
        assert!(m.paused_categories.is_empty());
    }

    // 0x005B918F and 0x005B91EE: an event with no orders walks two empty lists: no duck started, no category paused.
    #[test]
    fn on_start_0x005b9170_with_no_orders_changes_nothing() {
        let mut m = test_mixer();
        let event = event_named("glo_gui/gui/click", &["volume", "#music:"]);
        let v = test_voice(&mut m, "gui");
        m.on_start(&[v], &event);
        assert!(m.ducking_events().is_empty());
        assert!(m.paused_categories.is_empty());
    }

    // SoundEventInstance::Start 0x005BACD2..0x005BAD02: OnStart (the ducks, the pauses), then a non-empty track to PlayTrack,
    // whoever started the event and with no voice sounding (an event out of earshot, a cut's switch event of no sound).
    #[test]
    fn a_start_runs_its_pauses_and_hands_its_track_with_or_without_a_voice() {
        let mut m = test_mixer();
        let switch = event_named("music/cutscene/switch", &["#pause:movement", "#music:stinger,1,500"]);
        m.on_start(&[], &switch);
        let orders = m.take_music_orders();
        assert_eq!(orders.len(), 1);
        assert_eq!((orders[0].track.as_str(), orders[0].return_to_main), ("stinger", true));
        assert!(m.take_music_orders().is_empty(), "each start hands its track once");
        let v = test_voice(&mut m, "cutscene");
        m.on_start(&[v], &switch);
        assert!(
            m.paused_categories.contains("movement"),
            "OnStart's pauses (0x005BACD2)"
        );
        assert_eq!(m.take_music_orders().len(), 1);
        // No order, or an empty track (0x005BACDE): nothing handed.
        let plain = event_named("glo_gui/gui/click", &["#music:", "volume"]);
        m.on_start(&[], &plain);
        assert!(m.take_music_orders().is_empty());
    }

    // ForScript_StopSound 0x005BA100: every voice of the event's instances, whoever started them, is stopped by its own fade
    // (`Stop(false)`, PUSH 0x0 at 0x005BA1D7), not at once; another event's voice and a voice of no event play on.
    #[test]
    fn stop_sound_fades_every_voice_of_the_event_and_no_other() {
        /// Fixture: the voices' own fade-out, seconds.
        const FADE: f32 = 0.5;
        let mut m = test_mixer();
        let event = event_named("glo_gui/gui/click", &[]);
        let other = event_named("glo_gui/gui/hover", &[]);
        let (a, b) = (test_voice(&mut m, "gui"), test_voice(&mut m, "gui"));
        m.on_start(&[a], &event);
        m.on_start(&[b], &event);
        let c = test_voice(&mut m, "gui");
        m.on_start(&[c], &other);
        let bare = test_voice(&mut m, "gui");
        for id in [a, b, c, bare] {
            m.voices.get_mut(&id).unwrap().spec.fade_out = FADE;
        }
        m.stop_sound("glo_gui/gui/click");
        assert_eq!(m.voices[&a].stop_after, Some(FADE), "by its fade, not at once");
        assert_eq!(m.voices[&b].stop_after, Some(FADE), "every instance, not the first");
        assert_eq!(m.voices[&c].stop_after, None);
        assert_eq!(m.voices[&bare].stop_after, None);
        m.stop_sound("GLO_GUI/gui/hover");
        assert_eq!(m.voices[&c].stop_after, None, "another case stops nothing (0x005BA1B0)");
    }

    // 0x005BA19B: the name compared is the instance's GetEventPath (0x005B6860), the path as it was asked, not the bank's
    // path: the asked string stops it, the bank's spelling does not.
    #[test]
    fn stop_sound_compares_the_name_the_event_was_asked_by() {
        let mut m = test_mixer();
        let mut event = event_named("glo_gui/gui/click", &[]);
        event.asked = "GLO_GUI/Gui/click".into();
        let v = test_voice(&mut m, "gui");
        m.on_start(&[v], &event);
        m.stop_sound("glo_gui/gui/click");
        assert!(
            m.voices[&v].stop_after.is_none(),
            "the bank's spelling is not the instance's name"
        );
        m.stop_sound("GLO_GUI/Gui/click");
        assert!(m.voices[&v].stop_after.is_some());
    }

    // Resolve 0x005BA530's fallback: a line played through a template first stops every instance named as the asked path
    // (StopByPath 0x005BA100), and its own voices go by GetEventPath 0x005B6860, the template's folder as loaded and the
    // line's name; another line's instance plays on.
    #[test]
    fn a_template_line_stops_the_asked_paths_instances_and_goes_by_its_own_name() {
        let mut m = test_mixer();
        let mut line = event_named("bank/VO/VOconversation", &[]);
        line.asked = "bank/vo/1_m".into();
        line.line = Some(paragon_core::audio::sound_manager::TemplateLine {
            template: "bank/vo/VOconversation".into(),
            index: 0,
            line: "1_m".into(),
        });
        let earlier = test_voice(&mut m, "voconversation");
        m.on_start(&[earlier], &line);
        assert_eq!(m.voices[&earlier].event.as_deref(), Some("bank/vo/1_m"));
        let other = test_voice(&mut m, "voconversation");
        m.on_start(&[other], &event_named("bank/vo/2_m", &[]));
        let now = test_voice(&mut m, "voconversation");
        m.on_start(&[now], &line);
        assert!(m.voices[&earlier].stop_after.is_some(), "the line's earlier instance");
        assert!(m.voices[&now].stop_after.is_none(), "not the one starting");
        assert!(m.voices[&other].stop_after.is_none(), "another line's");
        // The line asked by its own path, `VO` and all, is not the template instance's name: nothing stops.
        line.asked = "bank/VO/1_m".into();
        let again = test_voice(&mut m, "voconversation");
        m.on_start(&[again], &line);
        assert!(m.voices[&now].stop_after.is_none());
    }

    // SoundEventInstance::OnStart 0x005B9170: every instance's start walks its ducks (0x005B917A..0x005B91BF, SoundDuck::OnStart)
    // and then its pauses, whoever started it; OnStop 0x005B9250 lets the ducks go on to hold and release. So an event's
    // `#duck:` orders run while its first voice sounds, from any start, and an event with none has nothing to run.
    #[test]
    fn every_event_started_runs_its_ducks_while_its_voice_sounds() {
        let mut m = test_mixer();
        let ducks = event_named(
            "arl100cs_sunset/score",
            &["#duck:music,1000,0,1000,-60", "#pause:movement"],
        );
        let plain = event_named("glo_gui/gui/click", &["music_state"]);
        let a = test_voice(&mut m, "cutscene");
        let b = test_voice(&mut m, "cutscene");
        m.on_start(&[a, b], &ducks);
        let c = test_voice(&mut m, "gui");
        m.on_start(&[c], &plain);
        let running: Vec<VoiceId> = m.ducking_events().iter().map(|(v, _)| *v).collect();
        assert_eq!(
            running,
            [a],
            "the first voice stands for the instance; an event with no order adds none"
        );
        assert!(
            m.paused_categories.contains("movement"),
            "the pauses follow the ducks (0x005B91C9)"
        );
        m.end_voice(a);
        assert!(
            m.ducking_events().is_empty(),
            "the voice ended: its ducks are let go to release"
        );
        assert!(m.paused_categories.is_empty());
        // Nothing started: no instance, no ducks.
        m.on_start(&[], &ducks);
        assert!(m.ducking_events().is_empty());
    }

    // TestOcclusion 0x005B72E8: an event that is not there has no occlusion test; here only a voice that sounds is visited. And
    // the start's distance 0x005B7273 is the position itself for a head-relative voice (`Spatial::offset`, tested above).
    #[test]
    fn only_a_sounding_spatial_voice_is_visited_by_the_occlusion_pass() {
        let mut m = test_mixer();
        let id = test_voice(&mut m, "vfx");
        m.voices.get_mut(&id).unwrap().spec.spatial = Some(Spatial {
            at: Vec3::ZERO,
            min: 1.0,
            max: 10.0,
            envelope: None,
            occludable: true,
            scale: 1.0,
            custom_rolloff: true,
            relative: false,
        });
        let mut seen = 0;
        m.each_spatial(&Volumes::default(), |_, _, _| seen += 1);
        assert_eq!(seen, 0, "still loading: no event to test (0x005B72E8)");
        let live = State::Live(Live {
            entity: World::new().spawn_empty().id(),
            pcm: silent_pcm(),
            start: 0.0,
            lead: 0.0,
            controls: Arc::new(Controls::default()),
            seconds: 4.0,
            age: 0.0,
            fade: 0.5,
            target: 1.0,
            rate: 1.0,
            stopping: false,
        });
        m.voices.get_mut(&id).unwrap().state = live;
        m.each_spatial(&Volumes::default(), |_, _, gain| {
            seen += 1;
            assert_eq!(gain, 0.5, "the volume times the fade");
        });
        assert_eq!(seen, 1);
    }

    // SoundEventInstance::Start 0x005BAC80: 0x005BACB7 and 0x005BAD27: an event that does not load starts nothing;
    // 0x005BACDE and 0x005BACEC: a music order of the event goes to the music controller (gamesound.rs's `#music:` orders, which
    // `PlayTrack` refuses without a theme); 0x005BAE2A: this mixer's play always takes the voice; 0x005BAE5C and 0x005BAE90 (the
    // category's count of instances), 0x005BAEBD (the length of the event) and 0x005BAEEC (the result) have no part in what is
    // heard here.
    #[test]
    fn a_voice_event_that_does_not_exist_starts_nothing() {
        let mut m = test_mixer();
        let l = Listener::default();
        assert!(crate::audio::creature_sound::start_voice(&mut m, &l, "none/VO/1_m", Vec3::ZERO, "").is_none());
        m.off = true;
        assert!(crate::audio::creature_sound::start_voice(&mut m, &l, "none/VO/1_m", Vec3::ZERO, "").is_none());
    }

    // SetReverbPresetName 0x005B69A0, 0x005B69AC: the name is assigned to the instance's +0x54, replacing the one it had; an
    // empty name (PlayVoice's caller with none, 0x00A5DB7A) replaces it with empty.
    #[test]
    fn set_reverb_preset_name_0x005b69a0_the_instance_keeps_the_name_given() {
        let mut m = test_mixer();
        let v = test_voice(&mut m, "voconversation");
        m.set_reverb_preset_name(v, "cave");
        assert_eq!(m.voices[&v].spec.reverb_preset, "cave");
        m.set_reverb_preset_name(v, "hall");
        assert_eq!(m.voices[&v].spec.reverb_preset, "hall", "replaced, not kept");
        m.set_reverb_preset_name(v, "");
        assert_eq!(m.voices[&v].spec.reverb_preset, "", "an empty name empties it");
    }

    // 0x005B69C3: the name goes to the content (slot +0x8C, its +0x70), the preset its reverb send is chosen by
    // (ApplyReverbInstance 0x005C1B40, core's reverb_send): after the call the send is the group holding the new name's.
    #[test]
    fn set_reverb_preset_name_0x005b69a0_the_send_follows_the_new_name() {
        use paragon_core::audio::reverb_groups::ReverbGroups;
        use paragon_core::audio::reverb_groups::ReverbSend;
        use paragon_core::audio::reverb_groups::reverb_dry;
        use paragon_core::audio::reverb_groups::reverb_send;
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["hall".into(), "cave".into(), "".into()]);
        let mut m = test_mixer();
        let v = test_voice(&mut m, "ambient");
        m.voices.get_mut(&v).unwrap().spec.reverb_path = "bhm100/amb/drip".into();
        let send = |m: &Mixer| {
            let s = &m.voices[&v].spec;
            reverb_send(
                &s.reverb_path,
                &s.reverb_preset,
                reverb_dry(&s.reverb_path, s.music),
                &g,
            )
        };
        m.set_reverb_preset_name(v, "cave");
        assert_eq!(send(&m), ReverbSend::Instance(1), "group 2 holds cave");
        m.set_reverb_preset_name(v, "");
        assert_eq!(send(&m), ReverbSend::Instance(0), "no preset of its own: group 1");
    }

    // The call names one instance (ECX at 0x005B69A6): another instance keeps its own preset.
    #[test]
    fn set_reverb_preset_name_0x005b69a0_only_the_instance_called_on_changes() {
        let mut m = test_mixer();
        let (given, other) = (
            test_voice(&mut m, "voconversation"),
            test_voice(&mut m, "voconversation"),
        );
        m.set_reverb_preset_name(other, "hall");
        m.set_reverb_preset_name(given, "cave");
        assert_eq!(m.voices[&given].spec.reverb_preset, "cave");
        assert_eq!(m.voices[&other].spec.reverb_preset, "hall");
    }

    /// An app that runs the mixer's frame over `m`, as the game does.
    fn driven(m: Mixer) -> App {
        let mut app = App::new();
        app.init_resource::<Time<crate::frame::Frame>>()
            .init_resource::<Listener>()
            .init_resource::<Volumes>()
            .init_resource::<Assets<Clip>>()
            .insert_resource(m)
            .add_systems(Update, drive);
        app
    }

    // SoundEventInstance::IsPlaying 0x005B6560..0x005B6564, 0x005B6570: an instance with no content (+0x70 null) answers false
    // and asks nothing. Here the instance without content is an id that holds no voice of the mixer.
    #[test]
    fn an_instance_with_no_content_is_not_playing() {
        let mut m = test_mixer();
        assert!(!m.alive(0), "nothing was started");
        // A start that takes no voice (sound off) gives its instance no content.
        m.off = true;
        let silent = test_voice(&mut m, "vfx");
        assert!(!m.alive(silent), "0x005B6570: XOR AL, AL");
        m.off = false;
        let started = test_voice(&mut m, "vfx");
        assert!(!m.alive(silent), "another instance's content is not its own");
        assert!(!m.alive(started + 1), "an id not given yet");
    }

    // SoundEventInstance::IsPlaying 0x005B6566..0x005B656E: an instance with content answers what its content's slot +0x10
    // says, unchanged: true while its event plays, false once it has ended; each instance for its own content alone. The
    // event here ends as the mixer's frame finds its wave does not load (the bank is not there).
    #[test]
    fn an_instance_with_content_plays_until_its_event_ends() {
        let mut m = test_mixer();
        let id = test_voice(&mut m, "vfx");
        assert!(m.alive(id), "started: the event plays");
        let mut app = driven(m);
        for _ in 0..5000 {
            app.update();
            if !app.world().resource::<Mixer>().alive(id) {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(
            !app.world().resource::<Mixer>().alive(id),
            "ended: the event no longer plays"
        );
        let other = test_voice(&mut app.world_mut().resource_mut::<Mixer>(), "vfx");
        let m = app.world().resource::<Mixer>();
        assert!(m.alive(other), "each instance answers for its own event");
        assert!(!m.alive(id), "and the ended one stays ended");
    }

    // GetChannelGroupPositionMs 0x005BF2C0 for this mixer's one-channel group; none before the voice sounds (no channel).
    #[test]
    fn a_voice_answers_its_position_in_ms_wrapped_in_its_wave() {
        let mut m = test_mixer();
        let id = test_voice(&mut m, "music");
        assert_eq!(m.position_ms(id), None);
        let live = |age| {
            State::Live(Live {
                entity: World::new().spawn_empty().id(),
                pcm: silent_pcm(),
                start: 1.0,
                lead: 0.0,
                controls: Arc::new(Controls::default()),
                seconds: 4.0,
                age,
                fade: 1.0,
                target: 1.0,
                rate: 1.0,
                stopping: false,
            })
        };
        m.voices.get_mut(&id).unwrap().state = live(0.5);
        assert_eq!(m.position_ms(id), Some(1500));
        m.voices.get_mut(&id).unwrap().state = live(3.5);
        assert_eq!(m.position_ms(id), Some(500), "wrapped");
    }

    // SoundManager::Update 0x005BD970: out of a conversation or cutscene a widened sound goes back to the scale 1.
    #[test]
    fn a_widened_sound_goes_back_to_its_own_reach_after_the_conversation() {
        let mut m = test_mixer();
        let id = test_voice(&mut m, "vfx");
        m.voices.get_mut(&id).unwrap().spec.spatial = Some(Spatial {
            at: Vec3::ZERO,
            min: 1.0,
            max: 10.0,
            envelope: None,
            occludable: true,
            scale: 1.8,
            custom_rolloff: true,
            relative: false,
        });
        let reach = |m: &Mixer| m.voices[&id].spec.spatial.as_ref().unwrap().reach();
        m.mode = GameMode::Dialog;
        m.restore_scales();
        assert!((reach(&m) - 18.0).abs() < 1e-5);
        m.mode = GameMode::Explore;
        m.restore_scales();
        assert_eq!(reach(&m), 10.0);
    }

    /// A voice of `category` that sounds, its entity made in the app's own world, with `seconds` of wave left to play.
    fn sounding_in(app: &mut App, category: &str, seconds: f32) -> VoiceId {
        let entity = app.world_mut().spawn_empty().id();
        let mut m = app.world_mut().resource_mut::<Mixer>();
        let id = test_voice(&mut m, category);
        m.voices.get_mut(&id).unwrap().state = State::Live(Live {
            entity,
            pcm: silent_pcm(),
            start: 0.0,
            lead: 0.0,
            controls: Arc::new(Controls::default()),
            seconds,
            age: 0.0,
            fade: 1.0,
            target: 1.0,
            rate: f32::INFINITY,
            stopping: false,
        });
        id
    }

    /// The gains the frame gave a sounding voice.
    fn gains(app: &App, id: VoiceId) -> [f32; 2] {
        live(app.world().resource::<Mixer>(), id).controls.get()
    }

    // SoundManager::Update 0x005BD8BB..0x005BD8C8: the manager's mode (+0x5C) is the one each call is given, whatever it was.
    #[test]
    fn update_0x005bd880_takes_the_mode_each_frame_gives() {
        let mut app = App::new();
        crate::scripting::rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.insert_resource(test_mixer()).add_systems(Update, track_mode);
        for mode in [GameMode::Dialog, GameMode::Cutscene, GameMode::Explore] {
            crate::scripting::rules::rules_mut(app.world_mut())
                .game_mode_controller_mut()
                .set_mode_for_test(mode);
            app.update();
            assert_eq!(app.world().resource::<Mixer>().mode, mode);
        }
    }

    // SoundManager::Update 0x005BD8DE: the ducks are updated before the instances are walked, so a duck that stands as the
    // call begins is in the volume the walk applies in that same call (0x005BDBF2).
    #[test]
    fn update_0x005bd880_the_frames_ducks_reach_the_instances_it_walks() {
        let mut app = driven(test_mixer());
        let ducked = sounding_in(&mut app, "vfx", 60.0);
        let other = sounding_in(&mut app, "ambient", 60.0);
        app.world_mut().resource_mut::<Mixer>().ducks.insert("vfx".into(), 0.25);
        app.update();
        assert_eq!(gains(&app, ducked), [0.25, 0.25]);
        assert_eq!(
            gains(&app, other),
            [1.0, 1.0],
            "another category's instance is not ducked"
        );
    }

    // SoundManager::Update 0x005BDBF2: a playing instance has its volume applied again each call (ApplyVolumeAndPitch
    // 0x005C3D10: its category's volume times its own), so a change to either is heard from the next call.
    #[test]
    fn update_0x005bd880_applies_a_playing_instances_volume_again_each_frame() {
        let mut app = driven(test_mixer());
        let id = sounding_in(&mut app, "vfx", 60.0);
        app.update();
        assert_eq!(gains(&app, id), [1.0, 1.0]);
        let mut m = app.world_mut().resource_mut::<Mixer>();
        m.voices.get_mut(&id).unwrap().spec.gain = 0.5;
        m.ducks.insert("vfx".into(), 0.5);
        app.update();
        assert_eq!(gains(&app, id), [0.25, 0.25], "its own volume times its category's");
        app.world_mut().resource_mut::<Mixer>().ducks.clear();
        app.update();
        assert_eq!(gains(&app, id), [0.5, 0.5]);
    }

    // SoundManager::Update 0x005BD8EE..0x005BDBC1: the count is zeroed and raised by one per playing instance of VOambient,
    // VOambient_ss or CRambient_ss: an event of two sounds is one instance, an instance of another category is none.
    #[test]
    fn update_0x005bd880_recounts_the_ambient_vo_by_instance() {
        let mut app = driven(test_mixer());
        let (a, b) = (
            sounding_in(&mut app, voice::AMBIENT_VO[0], 60.0),
            sounding_in(&mut app, voice::AMBIENT_VO[0], 60.0),
        );
        sounding_in(&mut app, voice::AMBIENT_VO[1], 60.0);
        sounding_in(&mut app, "voconversation", 60.0);
        // Its wave is over: the walk finds it no longer playing.
        let ended = sounding_in(&mut app, voice::AMBIENT_VO[2], 0.0);
        let mut m = app.world_mut().resource_mut::<Mixer>();
        m.on_start(&[a, b], &event_named("ss_test/VO/1_m", &[]));
        m.ambient_vo = 9;
        app.update();
        let m = app.world().resource::<Mixer>();
        assert!(!m.alive(ended));
        assert_eq!(
            m.ambient_vo, 2,
            "from 0: the event of two sounds once and the lone voice, not the one that stopped or another category's"
        );
    }

    // SoundManager::Update 0x005BD9E4..0x005BDA0C: an instance found no longer playing gets OnStop (0x005B9250): the
    // categories it paused are resumed and its ducks are let go; one that still plays keeps its pauses.
    #[test]
    fn update_0x005bd880_an_instance_that_stopped_playing_gets_on_stop() {
        let mut app = driven(test_mixer());
        let ending = sounding_in(&mut app, "cutscene", 0.0);
        let playing = sounding_in(&mut app, "cutscene", 60.0);
        let mut m = app.world_mut().resource_mut::<Mixer>();
        m.on_start(
            &[ending],
            &event_named("test/ending", &["#pause:movement", "#duck:music,1,1,1,-6"]),
        );
        m.on_start(&[playing], &event_named("test/playing", &["#pause:ambient"]));
        assert_eq!(m.ducking_events().len(), 1);
        app.update();
        let mut m = app.world_mut().resource_mut::<Mixer>();
        assert!(!m.alive(ending));
        assert!(!m.category_held("movement"), "0x005B930F: resumed by OnStop");
        assert!(m.ducking_events().is_empty(), "its ducks are told the instance stopped");
        assert!(m.alive(playing));
        assert!(m.category_held("ambient"), "a playing instance gets no OnStop");
    }

    // SoundManager::Update 0x005BD8CB: without a backend (+0x90 null; here the mixer off) no instance is walked and the
    // ambient VO count is left as it was.
    #[test]
    fn update_0x005bd880_without_a_backend_walks_nothing() {
        let mut m = test_mixer();
        m.off = true;
        m.ambient_vo = 2;
        let mut app = driven(m);
        app.update();
        assert_eq!(app.world().resource::<Mixer>().ambient_vo, 2);
    }

    // A paused voice sounds nothing and keeps its place.
    #[test]
    fn a_paused_clip_plays_silence_and_does_not_move_on() {
        let c = clip(vec![i16::MAX; 8], 1, 0, 0, false);
        c.controls.set_paused(true);
        let mut d = c.decoder();
        let out: Vec<f32> = (&mut d).take(6).collect();
        assert!(out.iter().all(|s| *s == 0.0));
        assert_eq!(d.frame, 0);
    }

    #[test]
    fn a_mono_clip_plays_to_both_sides_by_their_gains_and_ends() {
        let c = clip(vec![i16::MAX, i16::MAX], 1, 0, 0, false);
        let out: Vec<f32> = c.decoder().collect();
        assert_eq!(out.len(), 4);
        assert!((out[0] - 1.0).abs() < 1e-3 && (out[1] - 0.5).abs() < 1e-3);
    }

    #[test]
    fn a_clip_starts_where_asked_after_its_lead_and_a_loop_wraps() {
        let c = clip(vec![0, 0, i16::MAX, i16::MAX], 2, 1, 2, true);
        let out: Vec<f32> = c.decoder().take(10).collect();
        // Two frames of silence, then frame 1, then frame 0 again.
        assert!(out[..4].iter().all(|s| *s == 0.0));
        assert!(out[4] > 0.9 && out[5] > 0.4);
        assert_eq!(out[6], 0.0);
    }

    // PlayMovementSoundInstance 0x006AA940: the controlled creature's footstep is refused only its occlusion test (+0xBD); it
    // stays heard from its place (the body's emitter), and another creature's stays occludable.
    #[test]
    fn the_controlled_creatures_movement_sound_stays_3d_and_is_only_not_occluded() {
        let mut m = test_mixer();
        let spatial = |at| Spatial {
            at,
            min: 1.0,
            max: 10.0,
            envelope: None,
            occludable: true,
            scale: 1.0,
            custom_rolloff: true,
            relative: false,
        };
        let mine = test_voice(&mut m, "footsteps");
        let theirs = test_voice(&mut m, "footsteps");
        let flat = test_voice(&mut m, "footsteps");
        m.voices.get_mut(&mine).unwrap().spec.spatial = Some(spatial(Vec3::new(1.0, 2.0, 0.9)));
        m.voices.get_mut(&theirs).unwrap().spec.spatial = Some(spatial(Vec3::new(5.0, 2.0, 0.9)));
        m.set_movement_instance_occludable(mine, true);
        m.set_movement_instance_occludable(theirs, false);
        m.set_movement_instance_occludable(flat, true);
        let s = m.voices[&mine].spec.spatial.as_ref().expect("still 3-D");
        assert!(!s.occludable);
        assert_eq!(s.at, Vec3::new(1.0, 2.0, 0.9), "at the body's emitter");
        assert!(m.voices[&theirs].spec.spatial.as_ref().unwrap().occludable);
        assert!(
            m.voices[&flat].spec.spatial.is_none(),
            "an event heard as it is is not made 3-D"
        );
    }

    use crate::audio::creature_sound::CLIP_RELEASE_FADE;

    /// A sounding voice at full gain, its own fade-out `own` seconds.
    fn sounding_voice(m: &mut Mixer, own: f32) -> VoiceId {
        let id = test_voice(m, "vfx");
        let e = m.voices.get_mut(&id).unwrap();
        e.spec.fade_out = own;
        e.state = State::Live(Live {
            entity: World::new().spawn_empty().id(),
            pcm: silent_pcm(),
            start: 0.0,
            lead: 0.0,
            controls: Arc::new(Controls::default()),
            seconds: 60.0,
            age: 0.0,
            fade: 1.0,
            target: 1.0,
            rate: f32::INFINITY,
            stopping: false,
        });
        id
    }

    fn live(m: &Mixer, id: VoiceId) -> &Live {
        match &m.voices[&id].state {
            State::Live(l) => l,
            State::Loading(_) => panic!("loading"),
        }
    }

    // StopEvent 0x005BE650: property 0x25 set to 0x190 ms (0x005BE671), then Event::stop(event, false) (0x005BE681): the
    // event fades to silence over 400 ms and then ends.
    #[test]
    fn an_event_stopped_by_stop_event_fades_out_over_400_ms_and_then_ends() {
        assert_eq!(CLIP_RELEASE_FADE, 0.4, "0x190 ms");
        let mut m = test_mixer();
        let id = sounding_voice(&mut m, 2.0);
        m.fade_out(id, CLIP_RELEASE_FADE);
        let l = live(&m, id);
        assert!(l.stopping && l.target == 0.0);
        let half = voice::fade_step(l.fade, l.target, l.rate, 0.2);
        assert!((half - 0.5).abs() < 1e-5, "halfway down at 200 ms: {half}");
        let gone = voice::fade_step(half, l.target, l.rate, 0.2);
        assert_eq!(
            gone, 0.0,
            "silent at 400 ms, when the mixer's frame ends it (fade <= 0 while stopping)"
        );
    }

    // StopEvent sets property 0x25 before the stop: the 400 ms replaces the fade-out the event was loaded with (at least
    // MIN_FADE_OUT_MS), which a plain Event::stop (Mixer::stop_event) would run.
    #[test]
    fn stop_events_400_ms_replaces_the_events_own_fade_out() {
        let mut m = test_mixer();
        let own = paragon_core::audio::event::fade_out_seconds(paragon_core::audio::event::MIN_FADE_OUT_MS);
        let released = sounding_voice(&mut m, own);
        let plain = sounding_voice(&mut m, own);
        m.fade_out(released, CLIP_RELEASE_FADE);
        m.stop_event(plain);
        assert!((live(&m, released).rate - 1.0 / CLIP_RELEASE_FADE).abs() < 1e-4);
        assert!(
            (live(&m, plain).rate - 1.0 / own).abs() < 1e-2,
            "the plain stop keeps the event's own"
        );
        let slow = sounding_voice(&mut m, 3.0);
        m.fade_out(slow, CLIP_RELEASE_FADE);
        assert!(
            (live(&m, slow).rate - 1.0 / CLIP_RELEASE_FADE).abs() < 1e-4,
            "a longer own fade-out is not used either"
        );
    }

    // An event still loading when StopEvent reaches it is stopped all the same: the 400 ms is kept for its start, which
    // begins it fading out at that rate.
    #[test]
    fn an_event_still_loading_is_stopped_with_the_400_ms_fade() {
        let mut m = test_mixer();
        let id = test_voice(&mut m, "vfx");
        assert!(matches!(m.voices[&id].state, State::Loading(_)));
        m.fade_out(id, CLIP_RELEASE_FADE);
        assert!(m.is_stopping(id));
        assert_eq!(m.voices[&id].stop_after, Some(CLIP_RELEASE_FADE));
        assert!((voice::fade_rate(m.voices[&id].stop_after, 0.0) - 1.0 / CLIP_RELEASE_FADE).abs() < 1e-4);
    }

    // ForScript_StopSoundObject 0x007C1FF0 stops the object's event with Stop(false) (PUSH 0x0 at 0x007C1FFC): the voice
    // the app stops for it (`Mixer::stop_event`) fades out by its own fade-out, not at once.
    #[test]
    fn stop_sound_object_0x007c1ff0_fades_the_event_by_its_own_fade_out() {
        /// Fixture: the voice's own fade-out, seconds.
        const FADE: f32 = 0.75;
        let mut m = test_mixer();
        let id = sounding_voice(&mut m, FADE);
        m.stop_event(id);
        assert!(m.is_stopping(id) && m.alive(id), "fading, not cut");
        assert!((live(&m, id).rate - 1.0 / FADE).abs() < 1e-2);
    }

    // StopEvent 0x005BE655: a null event (an id holding no voice) is not touched and nothing is stopped.
    #[test]
    fn stop_event_on_no_event_stops_nothing() {
        let mut m = test_mixer();
        let other = sounding_voice(&mut m, 1.0);
        m.fade_out(other + 1, CLIP_RELEASE_FADE);
        m.fade_out(0, CLIP_RELEASE_FADE);
        assert!(!m.alive(other + 1) && !m.alive(0));
        assert!(!m.is_stopping(other), "another event plays on");
        assert_eq!(m.voices.len(), 1);
    }

    /// `SoundManager::UnregisterInstance` (0x005B7AC0, CALL 0x005B7AD6): the ended instance leaves the manager's list (+0xA8)
    /// and the others stay. Nothing asked of it afterwards reaches it: a stop asked of the ended one stops nothing, and the
    /// others play on.
    #[test]
    fn unregister_instance_0x005b7ac0_takes_the_ended_instance_off_the_managers_list() {
        let mut m = test_mixer();
        let [a, b, c] = std::array::from_fn(|_| test_voice(&mut m, "gui"));
        m.end_voice(b);
        assert!(!m.alive(b));
        assert!(m.alive(a) && m.alive(c));
        assert_eq!(m.voices.len(), 2);
        assert!(m.place_and_preset(b).is_none());
        m.stop(b);
        assert!(!m.is_stopping(b) && !m.is_stopping(a) && !m.is_stopping(c));
    }
}
