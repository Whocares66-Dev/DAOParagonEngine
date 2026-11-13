//! The voices of the game's sound (#30), apart from conversation voice (audio.rs): a voice is a
//! wave of a bank, loaded in the background, played with a gain Paragon sets every frame (fades,
//! distance to the listener, pan), looped or once, from a point in the wave.
//!
//! Library: Bevy's own audio (bevy_audio over rodio and cpal), as for the voices. What FMOD gave
//! the game beyond a sink per sound (a voice's volume, fades, 3-D, the music's markers) is done
//! here, in the voice's source: [`ClipDecoder`] reads two atomics Paragon writes each frame (the
//! left and right gains), smoothing them over 15 ms, so a fade or a pan never clicks and rodio's
//! spatial sink (which attenuates by inverse square, not by FMOD's rolloff or a project's envelope
//! over distance) is not used. A mixer crate (kira) would add buses and effects; what the game
//! needs of them (ducking is ducking.rs's), and the voice's gain is the
//! one place they will go.
//!
//! The state of every voice is in [`Mixer`], not in components, so a voice's owner (the music, an
//! ambient sound) asks it by the id `play` gave: whether it still sounds, where it is. A voice's
//! time is Paragon's clock (the frames' `dt`), not the sink's, so a machine without an audio
//! device runs the music and the ambience as one with.
//!
//! The listener is where the game puts FMOD's (DAOLib dev/AUDIO.md, "The listener"): between the
//! controlled creature and the camera, 0.17 of the way to the camera (sound_settings row 17).

use crate::audio::audio_device::AddDeviceAudio;
use crate::audio::occlusion::OcclusionState;
use crate::audio::reverb::{BusOut, NO_SEND, ReverbBuses, ReverbInstance, ReverbPresets, SendTap};
use crate::audio::soundbank::EventRef;
use crate::audio::soundbank::{PcmData, SoundBank, Wave};
use bevy::audio::{ChannelCount, Decodable, SampleRate, Source};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, futures_lite::future};
use daolib_sys::FevEnvelope;
use paragon_core::GameMode;
use paragon_core::audio::scale_after_cutscene;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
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
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            gain: Default::default(),
            wet: Default::default(),
            send: AtomicU32::new(NO_SEND),
            paused: AtomicBool::new(false),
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
    pub envelope: Option<FevEnvelope>,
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
    /// The distance the rolloff runs out at: the max distance, widened by the scale for a custom rolloff
    /// (`ApplyMaxDistanceScale` 0x005B6AF0 sets the content's property to scale x max and answers whether that took, 0x005B6B13;
    /// without a content, 0x005B6AF7, it does nothing).
    pub fn reach(&self) -> f32 {
        if self.custom_rolloff {
            self.max * self.scale
        } else {
            self.max
        }
    }

    /// The listener's offset to the sound, as FMOD takes it: the position itself when it is head-relative (the occlusion test's
    /// start distance is the position's length then, 0x005B7273).
    pub fn offset(&self, listener: &Listener) -> Vec3 {
        if self.relative { self.at } else { self.at - listener.at }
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
    /// Starts on a marker of another voice's timeline (the music's switch from `main` to `combat`):
    /// where that voice will be 0.4 s on, snapped forward to a sync point of this wave within 15 s,
    /// with the silence until the other voice gets there.
    pub sync: Option<VoiceId>,
    /// A music voice: the music volume's, not the effects'.
    pub music: bool,
    /// The FMOD category of its event, lower case (`music`, `ambient`, `footsteps`), whose duck it takes.
    pub category: String,
    /// The event's fade-out in seconds, which stopping it runs (`Event::stop(e, false)`); at least 34 ms (`Load`
    /// 0x005BAB36 raises every event's to it, `sound_settings` row 5).
    pub fade_out: f32,
    /// The event's path and the reverb preset of the place it plays at (the instance's +0x54 and the content's +0x70, set by
    /// `SetReverbPresetName` 0x005B69A0; empty for none): the reverb it sends to is [`paragon_core::audio::reverb_send`]'s.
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
            sync: None,
            music: false,
            category: String::new(),
            fade_out: MIN_FADE_OUT,
            reverb_path: String::new(),
            reverb_preset: String::new(),
        }
    }
}

/// The old voice's lead before a voice on a marker starts, and how far on a marker is looked for (the
/// exe's constants, 0x005C4E79: 400 ms and 15 s).
const SYNC_LEAD: f32 = 0.4;
const SYNC_WINDOW: f32 = 15.0;

/// A voice's id, from [`Mixer::play`].
pub type VoiceId = u64;

struct Live {
    entity: Entity,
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
}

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
    /// The voices of the ambient VO categories counted at the end of the last frame (the manager's +0x58, recounted by
    /// 0x005BD880 each frame), which the start of another is judged against ([`Mixer::refuses_ambient_vo`]).
    pub ambient_vo: usize,
    /// The sound settings table's rows the mixer applies.
    pub settings: SoundSettings,
    /// The three reverb instances' buses, which every voice's wet send goes to (reverb.rs).
    pub buses: Arc<ReverbBuses>,
    /// The categories the backend holds paused (`EventCategory::setPaused`, asked by 0x005C1A70), lower case: a voice of one
    /// does not move on, whether it began before the pause or after.
    paused_categories: std::collections::HashSet<String>,
    /// The game's pause flag as the last frame saw it, for the edge `SetPaused` (0x005D6740) acts on.
    game_paused: bool,
    /// The manager's game mode (+0x5C), as `SoundManager::Update` 0x005BD880 is given it each frame.
    pub mode: GameMode,
}

/// The categories an event's `#pause:<category>[,...]` parameters name, the first field of each, once each
/// (`ParseEventParameters`: added once to the instance's list at +0x88; DAOLib dev/AUDIO.md).
pub fn pause_orders(event: &EventRef) -> Vec<String> {
    pause_names(event.event().parameters.iter().map(|p| p.name.as_str()))
}

fn pause_names<'a>(parameters: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in parameters {
        if let Some(order) = name.strip_prefix("#pause:") {
            let category = order.split(',').next().unwrap_or("").trim();
            if !category.is_empty() && !out.iter().any(|c| c == category) {
                out.push(category.to_owned());
            }
        }
    }
    out
}

/// The least fade-out of any event (`sound_settings` row 5, "force minimum fadeout", hard-coded as 34 ms in `Load`).
pub const MIN_FADE_OUT: f32 = 0.034;

/// The categories whose voices `sound_settings` row 1 limits (the manager's recount; lower case).
const AMBIENT_VO: [&str; 3] = ["voambient", "voambient_ss", "crambient_ss"];

/// The sound settings the manager reads from `sound_settings.gda` (table 273, column `Value`) at its start: `Settings::Load`
/// 0x005B5F20 reads rows 0, 1, 9, 14, 15, 17 and 20 into the manager's +0x28 block and no others (DAOLib dev/AUDIO.md section
/// 4: rows 2 to 4 and 7 to 9 are marked "NOT IMPLEMENTED" and never read). Those this mixer uses are kept; a row the table
/// lacks is none, as no setting.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SoundSettings {
    /// Row 0, "Stealth Ducking" (the manager's +0x28): a stealthed creature's footsteps and movement foley, in dB
    /// (`SetStealthEnabled` 0x006A2400 sets the creature's four movement emitters' volume to it).
    pub stealth_db: Option<f32>,
    /// Row 1, "Max ambient Soundset VO playback" (+0x34, as an int by `ftol`): the resolver (0x005BA66C..0x005BA691) applies it
    /// only when it is 0 or more.
    pub ambient_vo_limit: Option<usize>,
    /// `internal_soundsettings.gda` (table 274) row 1, "Virtual Channels" (+0x44, read by the same loader): the event system's
    /// maxchannels at `EventSystem::init`, FMOD's bound on the sounds playing at once.
    pub virtual_channels: Option<usize>,
    /// Row 14, "Sound radius multiplier for conversations" (+0x2C): what a cutscene's sound's max distance is widened by
    /// (`SoundEventInstance::Start` 0x005BAC80, [`paragon_core::audio::cutscene_start`]).
    pub conversation_scale: Option<f32>,
    /// Row 17 (+0x38): the share of the way from the controlled creature to the camera the listener stands
    /// (`SoundManager::SetListenerPosition` 0x005B6390, DAOLib dev/AUDIO.md, "The sound manager's forwarders").
    pub listener_blend: Option<f32>,
}

impl SoundSettings {
    /// The rows' `Value`s (`stealth_row`, `vo_row`) as the loader takes them.
    pub fn from_values(
        stealth_row: Option<f64>,
        vo_row: Option<f64>,
        virtual_channels_row: Option<f64>,
        conversation_row: Option<f64>,
        listener_row: Option<f64>,
    ) -> Self {
        Self {
            listener_blend: listener_row.map(|v| v as f32),
            conversation_scale: conversation_row.map(|v| v as f32),
            virtual_channels: virtual_channels_row.and_then(|v| usize::try_from(v as i64).ok()),
            stealth_db: stealth_row.map(|v| v as f32),
            ambient_vo_limit: vo_row.map(|v| v as i32).and_then(|n| usize::try_from(n).ok()),
        }
    }

    /// The settings of an install's `sound_settings` table.
    pub fn read(install: &daolib_sys::Index) -> Self {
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
        Self::from_values(value(0), value(1), channels, value(14), value(17))
    }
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
            game_paused: false,
            mode: GameMode::default(),
        }
    }

    /// `SoundManager::SetCategoryPaused` (0x005B7540): with the backend up (+0x90, 0x005B7583) the category is held or let go.
    /// The exe does it twice: the backend's category (`EventCategory::setPaused`, 0x005B7684, 0x005C1A70) always, and, for the
    /// names `ambient` (0x005B75A7), `vfxamb_combat` (0x005B75B7) and those starting `VO` (0x005B75BB), each of its instances
    /// whose category is the name (0x005B763C: `Pause` or `Resume`, 0x005B7645). Both reach the voices of that name, so the
    /// gate's effect cannot be heard here: one set of held names gives what is heard, looked up per voice instead of walking
    /// the instances. A voice sounds while its category is not in the set, whether it began before the pause or after.
    ///
    /// A pause reaches the category's children (`paragon_core::audio::parent_category`): a voice is held by its category's own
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
    /// (0x005B930F: `SetCategoryPaused(category, false)`), the list is then cleared with the instance.
    fn end_voice(&mut self, id: VoiceId) {
        if let Some(entry) = self.voices.remove(&id) {
            for category in entry.pauses {
                self.set_category_paused(&category, false);
            }
        }
    }

    /// Where a voice is, in ms, as `GetChannelGroupPositionMs` (0x005BF2C0) answers for an event's channel group: the position of
    /// the first channel that gives one (`paragon_core::audio::channel_group_position_ms`). A voice here is the one channel of
    /// its group, so its own position is the answer, with no group built (a loop's wrapped); none before it sounds, as a group
    /// with no channel yet gives none.
    pub fn position_ms(&self, id: VoiceId) -> Option<u32> {
        let State::Live(l) = &self.voices.get(&id)?.state else {
            return None;
        };
        let at = (l.age + l.start - l.lead).max(0.0);
        let at = if l.seconds > 0.0 { at % l.seconds } else { at };
        // `Channel::getPosition(.., FMOD_TIMEUNIT_MS)` (0x005BF2FE) answers milliseconds.
        Some(Duration::from_secs_f32(at).as_millis() as u32)
    }

    /// Whether a category is held: paused itself or under a paused parent.
    #[cfg(test)]
    fn category_held(&self, category: &str) -> bool {
        paragon_core::audio::category_is_paused(category, |c| self.paused_categories.contains(c))
    }

    /// Whether the voice's category is held (tests).
    #[cfg(test)]
    fn is_held(&self, id: VoiceId) -> bool {
        self.voices
            .get(&id)
            .is_some_and(|e| self.category_held(&e.spec.category))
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

    /// Whether the event is refused at its start: a voice event (its path holds `/VO/`, `CContent_FMOD` slot +0xAC
    /// 0x005C32D0) of the ambient VO categories while `others` (barks outside the mixer) and the voices counted last frame
    /// have reached row 1's limit (the resolver, 0x005BA66C..0x005BA691; silently). The slot's global flag [0x00C32510]
    /// is FMOD being up. The count is of those three categories alone (the recount zeroes it at 0x005BD8EE and adds a voice of
    /// exactly those names that is playing at 0x005BDBC1).
    pub fn refuses_ambient_vo(&self, path: &str, category: &str, others: usize) -> bool {
        path.contains("/VO/")
            && AMBIENT_VO.iter().any(|c| c.eq_ignore_ascii_case(category))
            && self.ambient_vo_full(others)
    }

    /// Whether the ambient VO playing (the voices counted last frame and `others`) has reached row 1's limit.
    pub fn ambient_vo_full(&self, others: usize) -> bool {
        self.settings
            .ambient_vo_limit
            .is_some_and(|limit| self.ambient_vo + others >= limit)
    }

    /// Every sounding spatial voice with its occlusion and the gain it has before distance and occlusion: its volume, its
    /// fade, its category's options volume and duck (occlusion.rs).
    pub fn each_spatial(&mut self, volumes: &Volumes, mut f: impl FnMut(&Spatial, &mut OcclusionState, f32)) {
        for e in self.voices.values_mut() {
            if let (State::Live(l), Some(s)) = (&e.state, &e.spec.spatial) {
                let category = volumes.of(e.spec.music, &e.spec.category)
                    * paragon_core::audio::duck_gain(&e.spec.category, &self.ducks); // the gain SetCategory stores, 0x005B6224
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
            },
        );
        id
    }

    /// Whether the voice has not ended (loading or sounding).
    pub fn alive(&self, id: VoiceId) -> bool {
        self.voices.contains_key(&id)
    }

    /// `SoundEventInstance::SetPlaybackPositionMs` (0x005B6600): the event set `ms` into its own timeline (its content's
    /// slot 0x28, FMOD's position). It is asked of a voice the call before has just started, still loading: it starts there,
    /// the silence before its wave used up first, then into the wave. A voice already sounding is not moved.
    pub fn set_playback_position_ms(&mut self, id: VoiceId, ms: u64) {
        let Some(e) = self.voices.get_mut(&id) else { return };
        if let State::Loading(_) = e.state {
            let secs = Duration::from_millis(ms).as_secs_f32();
            let into_lead = secs.min(e.spec.lead);
            e.spec.lead -= into_lead;
            e.spec.start += secs - into_lead;
        }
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
        let fade = self.voices.get(&id).map(|e| e.spec.fade_out);
        if let Some(fade) = fade {
            self.fade_out(id, fade);
        }
    }

    /// Ends the voice at once.
    pub fn stop(&mut self, id: VoiceId) {
        self.fade_out(id, 0.0);
    }

    /// Scales a voice's gain by decibels (`SoundEventInstance::SetVolume` 0x005B9450: the gain of the dB, `DecibelsToGain`
    /// 0x005B6110, so never above 1).
    pub fn add_decibels(&mut self, id: VoiceId, db: f32) {
        if let Some(e) = self.voices.get_mut(&id) {
            e.spec.gain *= paragon_core::audio::decibels_to_gain(db);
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

/// The level a voice's distance gives it: its own curve over the distance, or FMOD's rolloff.
fn rolloff(s: &Spatial, d: f32) -> f32 {
    let max = s.reach();
    if let Some(env) = &s.envelope {
        if d >= max {
            0.0
        } else {
            env.at(d / max.max(f32::EPSILON))
        }
    } else if d >= max {
        0.0
    } else if d <= s.min.max(1e-3) {
        1.0
    } else {
        s.min.max(1e-3) / d
    }
}

/// A voice's audibility, what `Event::getInfo` answers the occlusion test with (0x005B72F9): its gain before distance, the
/// rolloff at its distance and what its occlusion lets through; 0 beyond its reach or fully occluded. This mixer's design:
/// FMOD's own is closed.
pub fn audibility(s: &Spatial, listener: &Listener, gain: f32, occlusion: f32) -> f32 {
    gain * rolloff(s, s.offset(listener).length()) * (1.0 - occlusion)
}

/// The left and right gains of a voice heard from `at`, and its distance.
pub fn spatial_gains(listener: &Listener, s: &Spatial) -> (f32, f32, f32) {
    let to = s.offset(listener);
    let d = to.length();
    let level = rolloff(s, d);
    // Pan by the side the voice is on, less as it comes near (a voice at the listener is centred).
    let flat = Vec3::new(to.x, to.y, 0.0);
    let side = if flat.length() > 1e-3 {
        (flat.normalize().dot(listener.right) * (flat.length() / 2.0).min(1.0)).clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let angle = (side * 0.7 + 1.0) * std::f32::consts::FRAC_PI_4;
    let (l, r) = (
        angle.cos() * std::f32::consts::SQRT_2,
        angle.sin() * std::f32::consts::SQRT_2,
    );
    (level * l, level * r, d)
}

pub struct MixerPlugin;

impl Plugin for MixerPlugin {
    fn build(&self, app: &mut App) {
        app.add_device_audio::<Clip>()
            .init_resource::<Listener>()
            .insert_resource(Volumes::from_options(&crate::ui::options::load()))
            .init_resource::<ReverbPresets>()
            .add_systems(PreUpdate, track_mode)
            .add_systems(
                PostUpdate,
                (place_listener, drive.in_set(DriveSet), reverb_buses).chain(),
            );
    }
}

/// The manager's mode (+0x5C) for the frame: what `SoundManager::Update` 0x005BD880 is given. The two callers of
/// `SetCategoryPaused` outside the sound events are taken from the same two facts: `CClientExoApp::SetPaused` (0x005D6740) as
/// the game's pause flag changes, with the mode it is then in, and `GameModePartyPicker::Enter` and `Leave` (0x0076CF40,
/// 0x0076BEC0) as the mode switches to and from the picker (`paragon_core::audio`).
fn track_mode(world: Option<Res<crate::scripting::ScriptWorld>>, mut mixer: ResMut<Mixer>) {
    let Some(world) = world else { return };
    let (from, to) = (mixer.mode, world.0.interface.game_mode);
    mixer.mode = to;
    let orders = [
        paragon_core::audio::party_picker_categories(from, to),
        (world.0.paused() != mixer.game_paused)
            .then(|| paragon_core::audio::set_paused_categories(world.0.paused(), to))
            .flatten(),
    ];
    mixer.game_paused = world.0.paused();
    for (categories, paused) in orders.into_iter().flatten() {
        for category in categories {
            mixer.set_category_paused(category, paused);
        }
    }
}

/// The system that sets every voice's gain for the frame, which the occlusion's pass runs before.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct DriveSet;

/// The categories the options' voice volume sets (ApplyVolumeOptions 0x005BC2F0; the table at 0x00BF9820 and the two named
/// after it), in lower case as a voice's is. The function names every category of `audio_categories.fev` that sits directly
/// under `master` (the effects' footsteps, movement, gui, combat, vfx, placeables, ambient, vfxambient, unducked, cutscene,
/// amb_oneshots and dog_main, and the music's through the music controller; the file holds no other), and the three
/// categories beneath those ([`paragon_core::audio::parent_category`]) take the volume of the one they sit under, as
/// FMOD's category volumes multiply down the tree.
const VOICE_CATEGORIES: [&str; 6] = [
    "voconversation",
    "voambient",
    "voambient_ss",
    "vonarration",
    "crambient_ss",
    "hespith_duck",
];

/// A slider's gain (0x005B61B0, 0x005B6110): above 9.99 0 dB, below 0.01 -60 dB, else (10 - x) x -3 dB; that dB's gain
/// (`paragon_core::audio::decibels_to_gain`), which at or below 0.001 (-60 dB) is silence.
fn slider_gain(x: f32) -> f32 {
    let db = if x > 9.99 {
        0.0
    } else if x < 0.01 {
        -60.0
    } else {
        (10.0 - x) * -3.0
    };
    paragon_core::audio::decibels_to_gain(db)
}

/// The options' volumes (`AudioOptions`): each category's gain, -60 dB (silence) where its sounds are disabled.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Volumes {
    pub effects: f32,
    pub music: f32,
    pub dialog: f32,
}

impl Default for Volumes {
    fn default() -> Self {
        Self {
            effects: 1.0,
            music: 1.0,
            dialog: 1.0,
        }
    }
}

impl Volumes {
    pub fn from_options(o: &crate::ui::options::Options) -> Self {
        let gain = |disabled: &str, volume: &str| {
            if o.number(disabled) != 0.0 || o.number("AudioOptions.SoundDisabled") != 0.0 {
                0.0
            } else {
                slider_gain(o.number(volume))
            }
        };
        Self {
            effects: gain("AudioOptions.SFXDisabled", "AudioOptions.SoundFXVolume"),
            music: gain("AudioOptions.MusicDisabled", "AudioOptions.MusicVolume"),
            dialog: gain("AudioOptions.DialogDisabled", "AudioOptions.DialogVolume"),
        }
    }

    /// The gain of a voice of a category: the music's its own, a spoken one's the dialogue's, the rest the effects'.
    fn of(&self, music: bool, category: &str) -> f32 {
        if music {
            self.music
        } else if VOICE_CATEGORIES.contains(&paragon_core::audio::parent_category(category).unwrap_or(category)) {
            self.dialog
        } else {
            self.effects
        }
    }
}

/// FMOD's listener, placed as `CClientExoApp::UpdateSoundListener` (0x005D6610) and a playing cut place it
/// ([`paragon_core::audio::update_sound_listener`]): outside a conversation or a cutscene 0.17 of the way (sound_settings row 17)
/// from the controlled creature's place 1.8 m up to the camera; in one, where a cut plays, its camera actor's place and
/// orientation (`CutscenePlayer::Step` 0x007DD4C0: `SoundManager::SetListenerPosition(camera position, null)` at 0x007DD717,
/// `SetListenerOrientationFromQuat` after it), else the game camera's (`CutscenePlayer::Update`, 0x007E3DAC), and with no cut
/// left where it was.
fn place_listener(
    cutscenes: Option<Res<crate::conversation::cutscene::Cutscenes>>,
    world: Res<crate::scripting::ScriptWorld>,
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
    let mode = world.0.interface.game_mode;
    let place = paragon_core::audio::update_sound_listener(
        mode,
        cam_at.map(|v| v.to_array()),
        player.single().ok().map(|p| to_game(p.translation()).to_array()),
        playing.and(cam_at).map(|v| v.to_array()),
        mixer.settings.listener_blend,
    );
    let paragon_core::audio::ListenerPlace::At(at) = place else {
        return;
    };
    // The orientation is the camera's where the position is (0x005D6701), not in a load, the start menu or no mode.
    use paragon_core::GameMode;
    if let Some(cam) = cam.filter(|_| !matches!(mode, GameMode::Loading | GameMode::Pregame | GameMode::Invalid)) {
        let right = to_game(cam.right().as_vec3());
        listener.right = Vec3::new(right.x, right.y, 0.0).try_normalize().unwrap_or(Vec3::X);
    }
    listener.at = Vec3::from_array(at);
    listener.placed = true;
}

/// Polls the loads, starts what has loaded, and sets every voice's gain for the frame.
fn drive(
    time: Res<Time<Real>>,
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
    // Where the live voices are, for a voice that starts on a marker of one.
    // The sync reads each voice's place as `GetChannelGroupPositionMs` gives it (0x005BF2C0), in ms, taken to seconds.
    let positions: std::collections::HashMap<VoiceId, f32> = mixer
        .voices
        .keys()
        .filter_map(|&id| {
            mixer
                .position_ms(id)
                .map(|ms| (id, Duration::from_millis(u64::from(ms)).as_secs_f32()))
        })
        .collect();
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
                    let (mut start, mut lead) = (spec.start, spec.lead);
                    if let Some(&p) = spec.sync.and_then(|o| positions.get(&o)) {
                        let target = p + SYNC_LEAD;
                        let marker = pcm
                            .markers
                            .iter()
                            .copied()
                            .find(|&m| m > target && m - target < SYNC_WINDOW)
                            .unwrap_or(target);
                        start = marker % pcm.seconds().max(0.001);
                        lead = (marker - p).max(0.0);
                    }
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
                        start,
                        lead,
                        controls,
                        seconds: pcm.seconds() / speed,
                        age: 0.0,
                        fade: if spec.fade_in > 0.0 { 0.0 } else { 1.0 },
                        target: if stopping { 0.0 } else { 1.0 },
                        rate: match entry.stop_after {
                            Some(s) if s > 0.0 => 1.0 / s,
                            Some(_) => f32::INFINITY,
                            None if spec.fade_in > 0.0 => 1.0 / spec.fade_in,
                            None => f32::INFINITY,
                        },
                        stopping,
                    });
                }
            }
        }
        let State::Live(live) = &mut entry.state else { continue };
        // A paused voice holds its time and its fade; one being stopped is not held (it ends).
        let held = paragon_core::audio::category_is_paused(&entry.spec.category, |c| paused_categories.contains(c))
            && !live.stopping;
        live.controls.set_paused(held);
        if !held {
            live.age += dt;
            live.fade = if live.fade < live.target {
                (live.fade + live.rate * dt).min(live.target)
            } else {
                (live.fade - live.rate * dt).max(live.target)
            };
        }
        let spec = &entry.spec;
        // The duck's gain per category as the backend's SetCategory holds it (0x005B6224).
        let duck = paragon_core::audio::duck_gain(&spec.category, &ducks); // 0x005B6224
        let category = volumes.of(spec.music, &spec.category) * duck;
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
        let length = live.seconds - (live.start / 2f32.powf(spec.pitch)).min(live.seconds) + live.lead;
        let done = !spec.looping && live.age >= length;
        if done || (live.stopping && live.fade <= 0.0) {
            commands.entity(live.entity).try_despawn();
            ended.push(id);
        }
    }
    for id in ended {
        mixer.end_voice(id);
    }
    // The manager's recount of the ambient VO voices (0x005BD880), for the next frame's starts.
    mixer.ambient_vo = mixer
        .voices
        .values()
        .filter(|e| AMBIENT_VO.contains(&e.spec.category.as_str()))
        .count();
}

/// The reverb instance a voice sends to ([`NO_SEND`] for none), by `ApplyReverbInstance` (0x005C1B40) and
/// `SetEventReverbInstance` (0x005BE6A0): core's [`reverb_send`](paragon_core::audio::reverb_send). The dry flag (+0xCC) is
/// set when the event's parent group is named `gui`, `music` or `master` (`Play`, compared as whole strings), and for a
/// voice of the music (whose events are made with their reverb wet at -60 dB, DAOLib dev/AUDIO.md, "Music": the same silence).
/// An event with `audio_cat` in its path keeps its authored sends (0x005C1B40 returns before `SetEventReverbInstance`): the
/// events of that project, `audio_categories.fev`, are the ducks and pauses of the categories and hold no wave to send, so
/// there is nothing to send here.
fn send_of(path: &str, preset: &str, music: bool, groups: &paragon_core::audio::ReverbGroups) -> u32 {
    use paragon_core::audio::{ReverbSend, reverb_send};
    let parent = path.rsplit('/').nth(1).unwrap_or("");
    let dry = music || matches!(parent, "gui" | "music" | "master");
    match reverb_send(path, preset, dry, groups) {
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
    mut started: Local<(bool, crate::audio::reverb::GroupProps)>,
) {
    if mixer.off {
        return;
    }
    if !started.0 {
        started.0 = true;
        if let Some(fev) = mixer.bank.project("master_reverb") {
            *presets = ReverbPresets::from_fev(&fev);
            info!("reverb: {} presets", fev.reverbs.len());
        } else {
            warn!("reverb: master_reverb.fev not found, every reverb is off");
        }
        for (i, instance) in mixer.buses.instances.iter().enumerate() {
            let clip = Clip {
                pcm: Arc::new(PcmData {
                    samples: Vec::new(),
                    rate: crate::audio::reverb::RATE as u32,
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
        instance.set_design(paragon_core::reverb::ReverbDesign::of(&p));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The settings loader's rows 0, 1, 14 and 17: the stealth volume, the conversation scale and the listener's share as
    /// read; the ambient VO limit as an int, applied only from 0 up; no row, no setting (so no limit).
    #[test]
    fn the_sound_settings_are_the_tables_rows() {
        /// Fixture: row 0's stealth volume, dB.
        const STEALTH_DB: f32 = -12.0;
        /// Fixture: row 1's ambient VO limit.
        const VO_LIMIT: usize = 5;
        /// Fixture: internal row 1's virtual channels.
        const CHANNELS: usize = 384;
        /// Fixture: row 14's conversation scale.
        const CONVERSATION: f32 = 1.8;
        /// Fixture: row 17's listener share.
        const LISTENER: f32 = 0.17;
        /// Fixture: a negative ambient VO limit, which sets none.
        const NO_LIMIT: f64 = -1.0;
        /// Fixture: a fractional ambient VO limit, and the int it is cut to.
        const FRACTIONAL: (f64, usize) = (4.9, 4);
        let s = SoundSettings::from_values(
            Some(f64::from(STEALTH_DB)),
            Some(VO_LIMIT as f64),
            Some(CHANNELS as f64),
            Some(f64::from(CONVERSATION)),
            Some(f64::from(LISTENER)),
        );
        assert_eq!(s.conversation_scale, Some(CONVERSATION));
        assert_eq!(s.listener_blend, Some(LISTENER));
        assert_eq!((s.stealth_db, s.ambient_vo_limit), (Some(STEALTH_DB), Some(VO_LIMIT)));
        assert_eq!(s.virtual_channels, Some(CHANNELS));
        assert_eq!(
            SoundSettings::from_values(None, Some(NO_LIMIT), None, None, None),
            SoundSettings::default()
        );
        assert_eq!(
            SoundSettings::from_values(None, Some(FRACTIONAL.0), None, None, None).ambient_vo_limit,
            Some(FRACTIONAL.1)
        );
    }

    #[test]
    fn a_slider_is_three_decibels_a_step_silent_at_its_foot() {
        assert_eq!(slider_gain(10.0), 1.0);
        assert_eq!(slider_gain(9.995), 1.0);
        assert!((slider_gain(5.0) - 10f32.powf(-0.75)).abs() < 1e-6);
        assert_eq!(slider_gain(0.0), 0.0);
        assert!((slider_gain(1.0) - 10f32.powf(-27.0 / 20.0)).abs() < 1e-6);
        assert!(slider_gain(0.01) > 0.0);
    }

    #[test]
    fn a_voice_takes_the_volume_of_its_category() {
        let v = Volumes {
            effects: 0.1,
            music: 0.2,
            dialog: 0.3,
        };
        assert_eq!(v.of(true, "music"), 0.2);
        assert_eq!(v.of(false, "voambient"), 0.3);
        assert_eq!(v.of(false, "hespith_duck"), 0.3);
        assert_eq!(v.of(false, "footsteps"), 0.1);
    }

    // ApplyVolumeOptions sets the voice volume on `CRambient_ss`; `rat_ambient` sits under it, so its voices take
    // that volume, while `vfxamb_combat` and `dog_ambient` take their parents' effects volume.
    #[test]
    fn apply_volume_options_reaches_the_categories_beneath_those_it_names() {
        let v = Volumes {
            effects: 1.0,
            music: 0.0,
            dialog: -1.0,
        };
        assert_eq!(v.of(false, "rat_ambient"), v.dialog);
        assert_eq!(v.of(false, "vfxamb_combat"), v.effects);
        assert_eq!(v.of(false, "dog_ambient"), v.effects);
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
        let mut g = paragon_core::audio::ReverbGroups::default();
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

    // SetCategoryPaused 0x005B7540: 0x005B7583 no backend does nothing; 0x005B75A7 ambient, 0x005B75B7 vfxamb_combat and
    // 0x005B75BB a name starting VO reach the manager's instances (0x005B75C9, 0x005B75DE, 0x005B75EC, 0x005B75FB, 0x005B760D
    // walk the list; 0x005B763C picks the instances of the name; 0x005B7645 pauses or resumes; 0x005B7669 ends the walk); the
    // backend's category is always asked.
    #[test]
    fn a_category_pause_holds_the_instances_it_reaches_and_the_backends_category() {
        let mut m = test_mixer();
        // 0x005B75C9 and 0x005B75DE: no instances to walk.
        m.set_category_paused("ambient", true);
        m.set_category_paused("ambient", false);
        let ambient = test_voice(&mut m, "ambient");
        let other = test_voice(&mut m, "voambient");
        let steps = test_voice(&mut m, "footsteps");
        // 0x005B75A7 and 0x005B763C: the instances of that category only; 0x005B7645: paused.
        m.set_category_paused("ambient", true);
        assert!(m.is_held(ambient) && !m.is_held(other) && !m.is_held(steps));
        // 0x005B75B7 and 0x005B75BB: vfxamb_combat and names with VO at their start reach instances.
        m.set_category_paused("VOambient", true);
        assert!(m.is_held(other));
        // The backend is always asked: footsteps reaches no instance, but the category is held (it holds voices begun later).
        m.set_category_paused("footsteps", true);
        assert!(m.is_held(steps));
        // 0x005B7645: resumed.
        m.set_category_paused("ambient", false);
        m.set_category_paused("VOambient", false);
        m.set_category_paused("footsteps", false);
        assert!(!m.is_held(ambient) && !m.is_held(other));
        assert!(m.paused_categories.is_empty());
        // 0x005B7583: with no backend nothing is done.
        m.off = true;
        m.set_category_paused("ambient", true);
        assert!(!m.is_held(ambient) && m.paused_categories.is_empty());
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

    /// An app that runs the mixer's frame over `m`, as the game does.
    fn driven(m: Mixer) -> App {
        let mut app = App::new();
        app.init_resource::<Time<Real>>()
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

    // ApplyMaxDistanceScale 0x005B6AF0: the scale widens a custom rolloff only; a head-relative position is the offset itself.
    // 0x005B6AF7: a voice with no event is not widened (the voice's spatial part is absent); 0x005B6B17: the call took here, as
    // the scale is read by the next rolloff.
    #[test]
    fn the_scale_widens_a_custom_rolloff_and_a_relative_position_is_the_offset() {
        let l = Listener {
            at: Vec3::new(100.0, 0.0, 0.0),
            right: Vec3::X,
            placed: true,
        };
        let mut s = Spatial {
            at: Vec3::new(105.0, 0.0, 0.0),
            min: 1.0,
            max: 10.0,
            envelope: None,
            occludable: true,
            scale: 1.8,
            custom_rolloff: false,
            relative: false,
        };
        assert_eq!(s.reach(), 10.0);
        s.custom_rolloff = true;
        assert!((s.reach() - 18.0).abs() < 1e-5);
        assert_eq!(s.offset(&l), Vec3::new(5.0, 0.0, 0.0));
        s.relative = true;
        assert_eq!(s.offset(&l), Vec3::new(105.0, 0.0, 0.0));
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

    #[test]
    fn a_voice_is_louder_near_and_silent_beyond_its_distance_and_panned_to_its_side() {
        let l = Listener {
            at: Vec3::ZERO,
            right: Vec3::X,
            placed: true,
        };
        let at = |x: f32| Spatial {
            at: Vec3::new(x, 0.0, 0.0),
            min: 1.0,
            max: 20.0,
            envelope: None,
            occludable: true,
            scale: 1.0,
            custom_rolloff: true,
            relative: false,
        };
        let (nl, nr, _) = spatial_gains(&l, &at(2.0));
        let (fl, fr, _) = spatial_gains(&l, &at(10.0));
        assert!(nr > fr && nr > nl);
        assert!(fl < nl);
        assert_eq!(spatial_gains(&l, &at(25.0)).0, 0.0);
    }
}
