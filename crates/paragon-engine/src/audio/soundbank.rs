//! The game's sound as files (#30): FMOD event projects (`.fev`) and the sample banks (`.fsb`)
//! they play from, found in the install, read by paragon-formats (`fev` and `fsb`, through
//! paragon-data's `sound_files`), and an event turned into what to play.
//!
//! FMOD opens loose files by bare name. The active install index selects the same source
//! for playback and for the sample lengths used to time conversation lines.
//!
//! What an event plays, as read from the projects (DAOLib dev/AUDIO.md, section 2, and Paragon's
//! reading of the instances' words, below): a complex event has layers; a layer lays sound
//! definitions along a parameter (`music_state`, `walk/run`, `(distance)`), each over a fraction of
//! the parameter's range; where the parameter's value falls in an instance's range, the
//! definition plays one of its entries (a wave of a bank by its index). The volumes multiply: the
//! event's, the definition's, the layer's own envelope, and the envelope over distance.
//!
//! How an instance repeats (lib-agent, read in fmod_event.dll and BioWare's FMOD notes; DAOLib
//! dev/PARAGON_AUDIO.md, "The answers"): the instance's loop mode (`fev::Instance::unknown1`) is 0 for a
//! loop cut off at its stop, 2 for a loop that plays to its end at its stop, and 1 for a one-shot,
//! the only mode that spawns: it starts the definition's waves again at random between the
//! definition's spawn times (ms) whenever the most is above 0, and its `loop_mode` chains the next
//! spawn without a gap (the main music's seamless loop). Observed, not read: a one-shot spawning
//! between 1 and 1 ms plays once (jowan_mage, mage_end, beraht). Simple events (stingers) play once.

use paragon_assets::Index;
use paragon_core::audio::event::Repeat;
use paragon_core::audio::event::{envelope_curve_at, instance_plays, pick_entry};
use paragon_core::audio::playback_limits::USE_MAX_PLAYBACKS_FIX;
use paragon_core::audio::sound_manager::{ALL_LINES_LIST, TemplateLine, resolve_voice_template};
use paragon_data::sound_files::{Bank, Project};
use paragon_formats::{fev, fsb};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Decoded sound: 16-bit samples, channels interleaved.
#[derive(Debug)]
pub struct PcmData {
    pub samples: Vec<i16>,
    pub rate: u32,
    pub channels: u16,
    /// The sample's sync points (the music's markers), in seconds.
    pub markers: Vec<f32>,
}

impl PcmData {
    pub fn frames(&self) -> usize {
        self.samples.len() / usize::from(self.channels.max(1))
    }

    pub fn seconds(&self) -> f32 {
        self.frames() as f32 / self.rate.max(1) as f32
    }
}

/// A wave: a sample of a bank.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Wave {
    pub bank: String,
    pub index: u32,
}

/// Xorshift PRNG stream owned by [`crate::audio::mixer::Mixer`] for sound selection, spawn waits, and occlusion rolls.
#[derive(Clone, Debug)]
pub struct AudioRng(u64);

impl Default for AudioRng {
    fn default() -> Self {
        Self(0x9E37_79B9_7F4A_7C15)
    }
}

impl AudioRng {
    /// A uniform random number in `[0, 1)`.
    pub fn next_f32(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        ((x >> 40) as f32) / (1u64 << 24) as f32
    }
}

/// An event of a project, as `SoundEventInstance::Resolve` (0x005BA530) found it.
#[derive(Clone)]
pub struct EventRef {
    pub fev: Arc<Project>,
    pub index: usize,
    /// The path the event was asked by, as it was asked: the content's +0x1C (`CContent_FMOD::LoadEvent` 0x005C3390)
    /// for an event of its own, and for any event the key its instances are limited by (`Resolve`'s name, 0x005BAB36).
    pub asked: String,
    /// The voice line found in a template where the path has no event of its own (`Resolve`'s fallback,
    /// [`paragon_core::audio::sound_manager::resolve_voice_template`]): the event is the template, which plays the
    /// line's entry; none for an event of its own.
    pub line: Option<TemplateLine>,
    /// The install index whose `.fev` defined this event's sample indices, so playing or respawning this event after
    /// a campaign switch still reads from the matching `.fsb` bank (e.g. `core/music.fev` sample 125 vs a DLC's
    /// smaller `music_bank_strm_new.fsb`). `None` for synthetic test events.
    pub(crate) source: Option<Arc<Index>>,
}

impl std::fmt::Debug for EventRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventRef")
            .field("fev", &self.fev)
            .field("index", &self.index)
            .field("asked", &self.asked)
            .field("line", &self.line)
            .field("has_source", &self.source.is_some())
            .finish()
    }
}

impl EventRef {
    /// Returns the [`SoundBank`] paired with the `.fev` that produced this event, reusing `fallback` when both point
    /// to the same install index.
    pub(crate) fn bank_or(&self, fallback: &Arc<SoundBank>) -> Arc<SoundBank> {
        match &self.source {
            Some(index) if !fallback.shares_index(index) => Arc::new(SoundBank::from_install(index.clone())),
            _ => fallback.clone(),
        }
    }

    pub fn event(&self) -> &fev::Event {
        &self.fev.events[self.index].event
    }

    pub fn path(&self) -> &str {
        &self.fev.events[self.index].path
    }

    /// The path the content loaded the event by (+0x1C): the template's for a line found in one, else the asked one.
    pub fn loaded(&self) -> &str {
        self.line.as_ref().map_or(&self.asked, |l| &l.template)
    }

    /// The name an instance of the event goes by (`SoundEventInstance::GetEventPath` 0x005B6860, core's
    /// [`get_event_path`](paragon_core::audio::music_ducks::get_event_path)): the loaded path, a template's line by its
    /// own name in the template's folder.
    pub fn event_path(&self) -> String {
        paragon_core::audio::music_ducks::get_event_path(self.loaded(), self.line.as_ref().map(|l| l.line.as_str()))
    }

    /// The event's own leaf category name where it is the asked path's own event, what `IsAmbientVO` (0x005C32D0)
    /// reads before the resolve: none for a template's line, whose path loads no event (`GetEventFromSystem`
    /// 0x005C1C20 fails).
    pub fn own_category(&self) -> Option<&str> {
        self.line.is_none().then(|| self.event().category_name())
    }
}

/// What one instance of one layer plays, for the parameters given.
#[derive(Clone, Debug)]
pub struct Part {
    pub event: EventRef,
    pub layer: usize,
    pub instance: usize,
    /// The definition's entries (waves; oscillators and silences are left out) with their weights.
    pub entries: Vec<(Wave, u32, String)>,
    pub play_mode: u32,
    /// The event's and the definition's volumes, multiplied (linear).
    pub gain: f32,
    /// The definition's pitch plus the event's, in raw FMOD pitch units (`FMOD_EVENT_PITCHUNITS_RAW`: `1.0 = 4.0`
    /// octaves; `fmod_event.dll` `0x1000f850`, `0x1002eb1e..0x1002eb71`).
    pub pitch: f32,
    pub repeat: Repeat,
}

impl Part {
    /// The entry to play, not `last` where the play mode says so and there is a choice; a template's line's own entry
    /// where the definition is programmer selected; its index among the entries ([`pick_entry`]).
    pub fn pick(&self, last: Option<usize>, rng: &mut AudioRng) -> Option<usize> {
        let weights: Vec<u32> = self.entries.iter().map(|e| e.1).collect();
        let selected = self.event.line.as_ref().map(|l| l.index);
        pick_entry(self.play_mode, &weights, last, selected, || rng.next_f32())
    }

    /// The envelope over the distance from the listener (flags `0x0008` Volume, `0x000C` with active bit):
    /// x the distance over the event's farthest, y the volume; none where the layer has none.
    pub fn distance_envelope(&self) -> Option<&fev::Envelope> {
        self.event().layers[self.layer]
            .envelopes
            .iter()
            .find(|env| env.flags == 0xc && self.is_distance_curve(env))
    }

    pub fn is_distance_curve(&self, env: &fev::Envelope) -> bool {
        self.event()
            .parameters
            .get(curve_parameter(env))
            .is_some_and(|p| distance_parameter(&p.name))
    }

    fn event(&self) -> &fev::Event {
        self.event.event()
    }

    /// The sound-definition template authored for this part's instance, if present.
    pub fn template(&self) -> Option<&fev::Template> {
        let inst = self.event().layers.get(self.layer)?.instances.get(self.instance)?;
        let def = self.event.fev.project.definitions.get(usize::from(inst.definition))?;
        Some(self.event.fev.template(def))
    }
}

impl EventRef {
    /// Effective 3-D maximum rolloff distance (metres) for this event.
    ///
    /// In FMOD Designer, 34 shipped events across `glo_fly_plc.fev` and `vfx_spells.fev` (including
    /// bear traps, tripwires, pressure plates, and pendulum blades) use `MODE_CUSTOM_ROLLOFF` with a
    /// parameter named `"Distance"` (`max = 20..75 m`) while leaving the event header's `max_distance`
    /// at its default `1.0`. Reading `max_distance` alone caused every such event to be dropped as
    /// out-of-earshot whenever the listener stood > 1 m away (which is always true for ground traps).
    pub fn effective_max_distance(&self) -> f32 {
        let e = self.event();
        if e.mode & paragon_core::audio::event::MODE_CUSTOM_ROLLOFF != 0 {
            if let Some(p) = e.parameters.iter().find(|p| distance_parameter(&p.name)) {
                if p.max > 0.0 {
                    return e.max_distance.max(p.max);
                }
            } else if e.max_distance <= 1.0 {
                return f32::MAX;
            }
        }
        e.max_distance
    }

    /// `CContent_FMOD::GetEventProperties` (0x005BE8E0) of the event's instance as `LoadEvent` (0x005C3390) and
    /// `Resolve` (0x005BA530) leave it ([`EventProperties::resolved`]): its own fades, distances and cones, the maximum
    /// the effective one ([`Self::effective_max_distance`]), registered for the playback limits where the event's user
    /// property `UseMaxPlaybacksFix` is 1.
    pub fn properties(&self) -> paragon_core::audio::event_properties::EventProperties {
        use paragon_core::audio::event::{MODE_3D, MODE_CUSTOM_ROLLOFF, MODE_HEAD_RELATIVE};
        let e = self.event();
        let limited = paragon_data::sound_files::event_property(e, USE_MAX_PLAYBACKS_FIX) == Some(1);
        paragon_core::audio::event_properties::EventProperties {
            volume: 1.0,
            pitch: 0.0,
            fade_in_ms: e.fade_in_ms as i32,
            fade_out_ms: e.fade_out_ms as i32,
            min_distance: e.min_distance,
            max_distance: self.effective_max_distance(),
            cone_inside: e.cone_inside,
            cone_outside: e.cone_outside,
            cone_outside_volume: e.cone_outside_volume,
            custom_rolloff: e.mode & MODE_CUSTOM_ROLLOFF != 0,
        }
        .resolved(limited, e.mode & MODE_3D != 0, e.mode & MODE_HEAD_RELATIVE != 0)
    }
}

/// The first word after the points selects the input parameter. On tent_mv_quick
/// the volume and pitch reference time (2) even on the walk/run (1) layer.
pub(super) fn curve_parameter(env: &fev::Envelope) -> usize {
    env.parameter_index().unwrap_or(env.unknown3[0] as usize)
}

pub(super) fn distance_parameter(name: &str) -> bool {
    name.eq_ignore_ascii_case("(distance)") || name.eq_ignore_ascii_case("distance")
}

/// An envelope's curve at `x` ([`envelope_curve_at`] using each point's authored FMOD curve type).
pub fn envelope_value(envelope: &fev::Envelope, x: f32) -> f32 {
    envelope_curve_at(envelope.points.iter().map(|p| (p.x, p.y, p.curve)), x)
}

/// The parts an event plays with its parameters at the values given (a parameter not given is at
/// its minimum). A layer with no parameter plays all its instances.
pub fn parts(event: &EventRef, values: &[(&str, f32)]) -> Vec<Part> {
    collect_parts(event, |layer, inst| {
        let Some(p) = layer.parameter_index().and_then(|i| event.event().parameters.get(i)) else {
            return true;
        };
        let value = values
            .iter()
            .find(|(name, _)| {
                p.name.eq_ignore_ascii_case(name) || (distance_parameter(name) && distance_parameter(&p.name))
            })
            .map_or(p.min, |v| v.1);
        let value = if p.min <= p.max {
            value.clamp(p.min, p.max)
        } else {
            value
        };
        instance_plays(p.min, p.max, inst.start, inst.length, value)
    })
}

pub(super) fn collect_parts(
    event: &EventRef,
    mut include: impl FnMut(&fev::Layer, &fev::Instance) -> bool,
) -> Vec<Part> {
    let e = event.event();
    let mut out = Vec::new();
    for (li, layer) in e.layers.iter().enumerate() {
        for (ii, inst) in layer.instances.iter().enumerate() {
            if !include(layer, inst) {
                continue;
            }
            let Some(def) = event.fev.project.definitions.get(usize::from(inst.definition)) else {
                continue;
            };
            let template = event.fev.template(def);
            let entries: Vec<(Wave, u32, String)> = def
                .entries
                .iter()
                .filter_map(|en| match &en.sound {
                    fev::Sound::Wave {
                        file,
                        bank,
                        sample_index,
                        ..
                    } => Some((
                        Wave {
                            bank: bank.clone(),
                            index: *sample_index,
                        },
                        en.weight,
                        file.clone(),
                    )),
                    fev::Sound::Oscillator { .. } | fev::Sound::Silence => None,
                })
                .collect();
            // Flag 0x0204 is FMOD's Reverb Level (wet send, `fmod_event.dll` 0x10017BAD / 0x10014687),
            // applied to the wet send by the mixer.
            out.push(Part {
                event: event.clone(),
                layer: li,
                instance: ii,
                entries,
                play_mode: template.play_mode,
                gain: e.volume * template.volume.max(0.0),
                pitch: e.pitch + template.pitch,
                repeat: Repeat::of(
                    e.simple,
                    inst.unknown1,
                    inst.loop_mode,
                    template.spawn_min,
                    template.spawn_max,
                ),
            });
        }
    }
    out
}

/// Largest decoded PCM wave kept in [`BankCache::small`] (512 KiB: short SFX/footsteps/UI clicks stay cached, while
/// multi-second ambient loops are dropped once their playing voices end).
const MAX_CACHED_WAVE_BYTES: usize = 512 * 1024;
/// Total decoded PCM bytes kept across [`BankCache::small`], scaled with system RAM (`ram / 512`, `16 MiB – 128 MiB`).
const MIN_SMALL_CACHE_BYTES: usize = 16 * 1024 * 1024;
const DEFAULT_SMALL_CACHE_BYTES: usize = 32 * 1024 * 1024;
const MAX_SMALL_CACHE_BYTES: usize = 128 * 1024 * 1024;

/// The runtime uses the world's index. Standalone callers and the plugin before startup
/// can also open a game directory, indexing it only if a bank is actually requested.
pub struct SoundBank {
    source: SourceIndex,
}

enum SourceIndex {
    Installed(Arc<Index>),
    Standalone {
        game: PathBuf,
        campaign: String,
        index: OnceLock<Option<Arc<Index>>>,
    },
}

/// Kept by Index so overlay changes invalidate decoded samples, headers and negative lookups together.
struct BankCache {
    projects: Mutex<HashMap<String, Option<Arc<Project>>>>,
    banks: Mutex<HashMap<String, Option<Arc<Bank>>>>,
    small: Mutex<paragon_assets::cache::LruCache<Wave, Arc<PcmData>>>,
}

impl Default for BankCache {
    fn default() -> Self {
        Self {
            projects: Mutex::default(),
            banks: Mutex::default(),
            small: Mutex::new(paragon_assets::cache::LruCache::with_budget(
                usize::MAX,
                paragon_assets::cache::ram_budget(
                    512,
                    MIN_SMALL_CACHE_BYTES,
                    DEFAULT_SMALL_CACHE_BYTES,
                    MAX_SMALL_CACHE_BYTES,
                ),
            )),
        }
    }
}

impl SoundBank {
    pub fn new(game: &Path) -> Self {
        Self::for_campaign(game, &paragon_assets::campaign(), &[])
    }

    // The index resolves the campaign's mounted packages from its winning CIF.
    pub(crate) fn for_campaign(game: &Path, campaign: &str, _packages: &[String]) -> Self {
        Self {
            source: SourceIndex::Standalone {
                game: game.to_owned(),
                campaign: campaign.to_owned(),
                index: OnceLock::new(),
            },
        }
    }

    pub(crate) fn from_install(index: Arc<Index>) -> Self {
        Self {
            source: SourceIndex::Installed(index),
        }
    }

    fn index(&self) -> Option<&Index> {
        match &self.source {
            SourceIndex::Installed(index) => Some(index),
            SourceIndex::Standalone { game, campaign, index } => index
                .get_or_init(|| {
                    let docs = paragon_assets::profile_folder().filter(|dir| dir.is_dir());
                    Index::build_for_campaign(game, docs.as_deref(), None, campaign)
                        .map(Arc::new)
                        .map_err(|e| bevy::log::warn!("audio index: {e}"))
                        .ok()
                })
                .as_deref(),
        }
    }

    fn index_arc(&self) -> Option<Arc<Index>> {
        let _ = self.index()?;
        match &self.source {
            SourceIndex::Installed(index) => Some(index.clone()),
            SourceIndex::Standalone { index, .. } => index.get().and_then(Clone::clone),
        }
    }

    pub(crate) fn shares_index(&self, other: &Arc<Index>) -> bool {
        match &self.source {
            SourceIndex::Installed(index) => Arc::ptr_eq(index, other),
            SourceIndex::Standalone { index, .. } => index
                .get()
                .and_then(Option::as_ref)
                .is_some_and(|i| Arc::ptr_eq(i, other)),
        }
    }

    /// An event project by its name, read once.
    pub fn project(&self, name: &str) -> Option<Arc<Project>> {
        let _phase = paragon_assets::profile::phase("soundbank project");
        let key = name.to_ascii_lowercase();
        let index = self.index()?;
        let cache = index.kept(BankCache::default);
        let mut projects = cache.projects.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        projects
            .entry(key.clone())
            .or_insert_with(|| {
                let path = index.file(&format!("{key}.fev"))?;
                let bytes = std::fs::read(&path).ok()?;
                Project::parse(&bytes)
                    .map_err(|e| bevy::log::warn!("{}: {e}", path.display()))
                    .ok()
                    .map(Arc::new)
            })
            .clone()
    }

    /// A sample bank by its name, its headers read once.
    pub fn bank(&self, name: &str) -> Option<Arc<Bank>> {
        let _phase = paragon_assets::profile::phase("soundbank bank");
        let key = name.to_ascii_lowercase();
        let index = self.index()?;
        let cache = index.kept(BankCache::default);
        let mut banks = cache.banks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        banks
            .entry(key.clone())
            .or_insert_with(|| {
                let path = index.file(&format!("{key}.fsb"))?;
                Bank::open(&path)
                    .map_err(|e| bevy::log::warn!("{}: {e}", path.display()))
                    .ok()
                    .map(Arc::new)
            })
            .clone()
    }

    /// An event by its path (`global_amb_glo/fire_emitter/amb_ext_smfire_lp`), as `SoundEventInstance::Resolve`
    /// (0x005BA530) finds it: its project is the first segment; the event of that path, else, for a voice line, the
    /// template of its folder that lists it ([`resolve_voice_template`]). Its being found is
    /// `SoundManager::EventExists` (0x005BBBD0).
    pub fn event(&self, path: &str) -> Option<EventRef> {
        let asked = path;
        let path = path.replace('\\', "/");
        let project = path.split('/').next()?;
        let fev = self.project(project)?;
        let (index, line) = if let Some(index) = fev.position(&path) {
            (index, None)
        } else {
            let line = resolve_voice_template(asked, |template| {
                let event = &fev.events[fev.position(template)?].event;
                match &event.property(ALL_LINES_LIST)?.value {
                    fev::PropertyValue::Text(list) => Some(list.as_str()),
                    fev::PropertyValue::Integer(_) | fev::PropertyValue::Float(_) => None,
                }
            })?;
            (fev.position(&line.template)?, Some(line))
        };
        Some(EventRef {
            fev,
            index,
            asked: asked.to_owned(),
            line,
            source: self.index_arc(),
        })
    }

    /// A wave decoded. IMA ADPCM and PCM are kept (they are short); MPEG, the music's, is not.
    pub fn load(&self, wave: &Wave) -> Result<Arc<PcmData>, String> {
        let _phase = paragon_assets::profile::phase("soundbank load (decode)");
        let cache = self.index().ok_or("no audio index")?.kept(BankCache::default);
        if let Some(p) = cache
            .small
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(wave)
            .cloned()
        {
            return Ok(p);
        }
        let bank = self.bank(&wave.bank).ok_or_else(|| format!("no bank {}", wave.bank))?;
        let index = wave.index as usize;
        let sample = bank
            .bank
            .samples
            .get(index)
            .ok_or_else(|| format!("{}: no sample {index}", wave.bank))?;
        let markers: Vec<f32> = sample
            .sync_points
            .iter()
            .map(|&f| f as f32 / sample.rate.max(1) as f32)
            .collect();
        // The rate in Hz; a negative one, which no bank of the game has, is 0.
        let rate = sample.rate.max(0) as u32;
        let (samples, rate, channels, keep) = match sample.codec {
            fsb::Codec::ImaAdpcm => (
                bank.decode_ima(index).map_err(|e| e.to_string())?,
                rate,
                sample.channels,
                true,
            ),
            fsb::Codec::Pcm16 => {
                let bytes = bank.read(index).map_err(|e| e.to_string())?;
                (
                    bytes
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|b| i16::from_le_bytes(*b))
                        .collect(),
                    rate,
                    sample.channels,
                    true,
                )
            }
            fsb::Codec::Mpeg => {
                let bytes = bank.read(index).map_err(|e| e.to_string())?;
                let (samples, rate, channels) = decode_mpeg(bytes);
                (samples, rate, channels, false)
            }
            _ => return Err(format!("{}#{index}: a codec not read ({:?})", wave.bank, sample.codec)),
        };
        let pcm = Arc::new(PcmData {
            samples,
            rate,
            channels,
            markers,
        });
        let wave_bytes = pcm.samples.len() * std::mem::size_of::<i16>();
        if keep && wave_bytes <= MAX_CACHED_WAVE_BYTES {
            cache
                .small
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(wave.clone(), pcm.clone(), wave_bytes);
        }
        Ok(pcm)
    }

    /// Opens a wave for live playback: short IMA ADPCM / PCM16 waves decode once into the small LRU cache, while MPEG
    /// tracks (music, VO, long streams) stream incrementally from the `.fsb` file into a bounded ring buffer.
    pub fn open_wave(
        &self,
        wave: &Wave,
        start_secs: f32,
        looping: bool,
    ) -> Result<super::mpeg_stream::WaveAudio, String> {
        let _phase = paragon_assets::profile::phase("soundbank open_wave");
        let cache = self.index().ok_or("no audio index")?.kept(BankCache::default);
        if let Some(p) = cache
            .small
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(wave)
            .cloned()
        {
            return Ok(super::mpeg_stream::WaveAudio::Pcm(p));
        }
        let bank = self.bank(&wave.bank).ok_or_else(|| format!("no bank {}", wave.bank))?;
        let index = wave.index as usize;
        let sample = bank
            .bank
            .samples
            .get(index)
            .ok_or_else(|| format!("{}: no sample {index}", wave.bank))?;
        if sample.codec == fsb::Codec::Mpeg {
            let markers: Vec<f32> = sample
                .sync_points
                .iter()
                .map(|&f| f as f32 / sample.rate.max(1) as f32)
                .collect();
            return super::mpeg_stream::open_mpeg_stream(super::mpeg_stream::MpegSource {
                path: bank.path(),
                offset: sample.offset,
                size: u64::from(sample.size),
                frames: sample.frames as usize,
                rate: sample.rate.max(0) as u32,
                channels: sample.channels.max(1),
                markers,
                start_secs,
                looping,
            });
        }
        self.load(wave).map(super::mpeg_stream::WaveAudio::Pcm)
    }
}

impl super::VoiceSource for SoundBank {
    fn voice(&self, bank: &str, strref: u32, female: bool) -> Option<super::VoiceClip> {
        if bank.is_empty() || strref == u32::MAX {
            return None;
        }
        // `BuildVoiceOverName` (0x007F2B70) asks `SoundManager::EventExists` (0x005BBBD0), not the sample bank.
        let chosen = paragon_core::conversation::voice::build_voice_over_name(bank, strref, female, |event| {
            self.event(event).is_some()
        });
        self.voice_clip(bank, chosen, false)
    }
}

impl SoundBank {
    pub(super) fn voice_clip(
        &self,
        bank: &str,
        chosen: super::VoiceOverName,
        sound_set: bool,
    ) -> Option<super::VoiceClip> {
        let event = self.event(&chosen.event).map(Arc::new);
        let seconds = self
            .bank(bank)
            .and_then(|samples| samples.bank.find(&chosen.line).map(paragon_data::sound_files::seconds));
        // Dialogue timing can be read from an isolated sample. A monster's sound set
        // can instead have only an event, which picks its own wave at playback.
        if seconds.is_none() && (!sound_set || event.is_none()) {
            return None;
        }
        Some(super::VoiceClip {
            line: chosen.line,
            event,
            seconds: seconds.unwrap_or_default(),
            tone: None,
        })
    }
}

/// MPEG layer III frames decoded directly with `symphonia` to interleaved 16-bit PCM samples.
pub fn decode_mpeg(bytes: Vec<u8>) -> (Vec<i16>, u32, u16) {
    let _phase = paragon_assets::profile::phase("decode_mpeg");
    super::mpeg_stream::decode_mpeg_all(bytes)
}

#[cfg(test)]
impl SoundBank {
    pub(crate) fn cache_test_project(&self, name: &str, project: Arc<Project>) {
        self.index()
            .unwrap()
            .kept(BankCache::default)
            .projects
            .lock()
            .unwrap()
            .insert(name.into(), Some(project));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_support::game;

    #[test]
    fn the_mage_origin_main_plays_the_tower_piece_in_state_3_and_nothing_in_state_0() {
        let Some(game) = game() else { return };
        let bank = SoundBank::new(&game);
        let main = bank.event("music/Mage Origin/main").expect("the theme's main");
        let tower = parts(&main, &[("music_state", 3.0)]);
        assert_eq!(tower.len(), 1);
        assert_eq!(tower[0].entries.len(), 5);
        assert!(parts(&main, &[("music_state", 0.0)]).is_empty());
        let fade = parts(&main, &[("music_state", 1.0)]);
        assert_eq!(fade.len(), 1);
        assert_eq!(fade[0].entries.len(), 6);
        // The tower's piece is a one-shot whose loop mode chains each spawn to the last without a gap
        // (lib-agent, DAOLib dev/PARAGON_AUDIO.md "The answers": main's seamless loop), its spawn
        // times (200 to 270 s) not waited out.
        assert_eq!(tower[0].repeat, Repeat::Loop);
        let death = bank.event("music/Mage Origin/Death").expect("death");
        assert_eq!(parts(&death, &[("music_state", 3.0)])[0].repeat, Repeat::Once);
    }

    #[test]
    fn an_ambient_one_shot_spawns_and_a_fire_loops() {
        let Some(game) = game() else { return };
        let bank = SoundBank::new(&game);
        let door = bank
            .event("global_amb_glo/interior_ambience/3d_areaeffect/amb_door_opclose")
            .expect("door");
        let p = parts(&door, &[]);
        assert!(matches!(
            p[0].repeat,
            Repeat::Spawn {
                min_ms: 5000,
                max_ms: 50000
            }
        ));
        let fire = bank
            .event("global_amb_glo/fire_emitter/amb_ext_smfire_lp")
            .expect("fire");
        assert!(parts(&fire, &[]).iter().all(|p| p.repeat == Repeat::Loop));
    }

    /// `SoundEventInstance::Resolve` 0x005BA530 over the install: Jowan's line 36667_m has no event of its own and
    /// plays through `bhm100_jowan`'s VOconversation template (the first of the table at 0x00BF9820), at its place in
    /// the list, its entry the line's own wave; 36451_m has an event of its own; Alistair's bark 179932_m, of a
    /// companion's set with no per-line events, plays through `ss_alistair`'s VOambient_ss, a 3-D event the ambient
    /// limit never refuses by its path.
    #[test]
    fn a_voice_line_without_its_own_event_plays_through_its_projects_template() {
        let Some(game) = game() else { return };
        let bank = SoundBank::new(&game);
        let line = bank.event("bhm100_jowan/VO/36667_m").expect("Jowan's line");
        let found = line.line.clone().expect("through a template");
        assert_eq!(
            (found.template.as_str(), found.index),
            ("bhm100_jowan/vo/VOconversation", 202)
        );
        assert!(
            line.path()
                .rsplit('/')
                .next()
                .unwrap()
                .eq_ignore_ascii_case("VOconversation")
        );
        assert_eq!(line.event().category, "VOconversation");
        assert_eq!(line.event_path(), "bhm100_jowan/vo/36667_m");
        let mut rng = AudioRng::default();
        let played: Vec<String> = parts(&line, &[("(distance)", 0.0)])
            .iter()
            .filter_map(|p| Some(p.entries[p.pick(None, &mut rng)?].2.clone()))
            .collect();
        assert!(
            !played.is_empty() && played.iter().all(|f| *f == "36667_m.wav"),
            "{played:?}"
        );
        let own = bank.event("bhm100_jowan/VO/36451_m").expect("a line of its own event");
        assert!(own.line.is_none());
        assert!(own.own_category().is_some());
        let bark = bank.event("ss_alistair/VO/179932_m").expect("Alistair's bark");
        assert_eq!(
            bark.line.as_ref().map(|l| (l.template.as_str(), l.index)),
            Some(("ss_alistair/vo/VOambient_ss", 0))
        );
        assert_eq!(bark.event().category, "VOambient_ss");
        assert_ne!(bark.event().mode & paragon_core::audio::event::MODE_3D, 0);
        assert_eq!(bark.own_category(), None);
        assert!(bank.event("bhm100_jowan/VO/1_m").is_none(), "a line no template lists");
    }

    #[test]
    fn a_music_wave_decodes_to_stereo_48k_and_an_ambience_wave_to_pcm() {
        let Some(game) = game() else { return };
        let bank = SoundBank::new(&game);
        let main = bank.event("music/Mage Origin/main").expect("main");
        let part = &parts(&main, &[("music_state", 3.0)])[0];
        let pcm = bank.load(&part.entries[0].0).expect("the tower piece");
        assert_eq!((pcm.rate, pcm.channels), (48_000, 2));
        assert!((pcm.seconds() - 123.0).abs() < 2.0, "{} s", pcm.seconds());
        let fire = bank
            .event("global_amb_glo/fire_emitter/amb_ext_smfire_lp")
            .expect("fire");
        let wave = &parts(&fire, &[])[0].entries[0].0;
        let pcm = bank.load(wave).expect("fire");
        assert!(pcm.seconds() > 5.0 && pcm.samples.iter().any(|&s| s.abs() > 100));
    }

    #[test]
    fn a_music_wave_streams_incrementally_matching_full_decode() {
        let Some(game) = game() else { return };
        let bank = SoundBank::new(&game);
        let main = bank.event("music/Mage Origin/main").expect("main");
        let wave = &parts(&main, &[("music_state", 3.0)])[0].entries[0].0;
        let full = bank.load(wave).expect("full decode");
        let opened = bank.open_wave(wave, 0.0, false).expect("streamed open");
        let super::super::mpeg_stream::WaveAudio::Stream(handle) = opened else {
            panic!("expected long music track to open as bounded MpegStream, not full-RAM Pcm");
        };
        assert_eq!((handle.rate(), handle.channels()), (full.rate, full.channels));
        // Drain the first 16,384 stereo frames (~340 ms) from the bounded stream and compare bit-exact with full decode.
        let want_samples = 16_384 * usize::from(handle.channels());
        let mut streamed = Vec::with_capacity(want_samples);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while streamed.len() < want_samples {
            assert!(
                std::time::Instant::now() < deadline,
                "MPEG stream timed out at {} / {want_samples} samples",
                streamed.len()
            );
            let rem = want_samples - streamed.len();
            let _ = handle.drain(&mut streamed, rem);
            if streamed.len() < want_samples {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
        assert_eq!(&streamed[..want_samples], &full.samples[..want_samples]);
    }

    #[test]
    fn reverb_level_envelope_does_not_attenuate_dry_gain() {
        let Some(game) = game() else { return };
        let bank = SoundBank::new(&game);
        for (path, params) in [
            ("glo_gui/gui/gui_close_book", &[][..]),
            ("bhm100_jowan/VO/36667_m", &[("(distance)", 0.0)][..]),
            ("glo_fly_mv/cloth_armor/smll_move", &[("(distance)", 0.0)][..]),
        ] {
            let ev = bank.event(path).unwrap_or_else(|| panic!("missing {path}"));
            let ps = parts(&ev, params);
            assert!(!ps.is_empty(), "{path} has parts");
            for p in &ps {
                let def = &ev.fev.project.definitions
                    [usize::from(ev.event().layers[p.layer].instances[p.instance].definition)];
                let expected = ev.event().volume * ev.fev.template(def).volume.max(0.0);
                assert!(
                    (p.gain - expected).abs() < 1e-6,
                    "{path}: gain {} must match event * template {}",
                    p.gain,
                    expected
                );
                assert!(p.gain > 0.0, "{path} must not be muted by 0x204 reverb level");
                assert!(
                    ev.event().layers[p.layer]
                        .envelopes
                        .iter()
                        .any(|env| env.flags == 0x204),
                    "{path} carries a 0x204 Reverb Level envelope"
                );
            }
        }
    }

    #[test]
    fn custom_rolloff_distance_parameter_max_overrides_default_one_meter_header() {
        let Some(game) = game() else { return };
        let bank = SoundBank::new(&game);
        for path in [
            "glo_fly_plc/placeables/trap_steel_claw/trap_steel_claw_use",
            "glo_fly_plc/placeables/trap_wood_claw/trap_wood_claw_use",
            "glo_fly_plc/placeables/trap_wood_claw/trap_hinge",
        ] {
            let ev = bank.event(path).unwrap_or_else(|| panic!("missing {path}"));
            assert!(
                ev.effective_max_distance() >= 20.0,
                "{path}: expected Distance parameter max (>= 20 m), got {}",
                ev.effective_max_distance()
            );
            assert!(
                !parts(&ev, &[("(distance)", 3.0)]).is_empty(),
                "{path} must resolve audible parts at 3 m listener distance"
            );
        }
    }

    #[test]
    fn offers_audio_banks_and_vo_projects_resolve() {
        let Some(game) = game() else { return };
        let bank = SoundBank::new(&game);
        let voices = crate::audio::InstallVoices::new(&game);
        // Bann Loren's Lands (Offers/dao_prc_ocp_1) ambience & voice bank,
        // Sulcher's Pass (Offers/dao_prc_ocp_2) Felix voice bank,
        // Warden's Keep offer (Offers/dao_prc_onrx_1) Levi Dryden voice bank.
        if game
            .join("Offers/dao_prc_ocp_1/module/audio/sound/offer_prc_kcc.fev")
            .is_file()
        {
            assert!(
                bank.event("offer_prc_kcc/area_load_sound/amb_ext_strgcry_sgl")
                    .is_some(),
                "Offer SFX bank offer_prc_kcc must resolve"
            );
            assert!(
                bank.project("kco000_elric").is_some(),
                "Offer VO project kco000_elric must resolve"
            );
        }
        if game
            .join("Offers/dao_prc_ocp_2/module/audio/vo/en-us/vo/shale100_felix.fev")
            .is_file()
        {
            assert!(
                bank.project("shale100_felix").is_some(),
                "Offer VO project shale100_felix must resolve"
            );
            assert!(
                bank.event("shale100_felix/VO/393009_m").is_some(),
                "Offer VO event shale100_felix/VO/393009_m must resolve"
            );
            assert!(
                crate::audio::VoiceSource::voice(&voices, "shale100_felix", 393009, false).is_some(),
                "Offer VO clip shale100_felix/393009_m.wav must resolve through InstallVoices"
            );
        }
        if game
            .join("Offers/dao_prc_onrx_1/module/audio/vo/en-us/vo/spo000_levi.fev")
            .is_file()
        {
            assert!(
                bank.project("spo000_levi").is_some(),
                "Offer VO project spo000_levi must resolve"
            );
        }
    }

    #[test]
    fn event_ref_bank_or_stays_bound_to_its_source_index_after_campaign_switch() {
        let index_a = Arc::new(Index::build(&std::env::temp_dir().join("paragon-event-bank-a"), None, None).unwrap());
        let index_b = Arc::new(Index::build(&std::env::temp_dir().join("paragon-event-bank-b"), None, None).unwrap());
        let bank_a = Arc::new(SoundBank::from_install(index_a.clone()));
        let bank_b = Arc::new(SoundBank::from_install(index_b));
        let event = EventRef {
            fev: Arc::new(Project {
                project: fev::Project {
                    version: fev::VERSION,
                    unknown: [0; 2],
                    name: "music".into(),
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
                },
                events: Vec::new(),
            }),
            index: 0,
            asked: "music/_menu/main".into(),
            line: None,
            source: Some(index_a.clone()),
        };
        assert!(
            Arc::ptr_eq(&event.bank_or(&bank_a), &bank_a),
            "same index reuses the caller's SoundBank without allocating"
        );
        let rebound = event.bank_or(&bank_b);
        assert!(
            rebound.shares_index(&index_a),
            "switched campaign must keep resolving sample indices against the FEV's original index"
        );
    }
}
