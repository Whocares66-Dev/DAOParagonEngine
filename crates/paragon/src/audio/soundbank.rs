//! The game's sound as files (#30): FMOD event projects (`.fev`) and the sample banks (`.fsb`)
//! they play from, found in the install, read by paragon-formats (`fev` and `fsb`, through
//! paragon-data's `sound_files`), and an event turned into what to play.
//!
//! Where FMOD finds a project or a bank: by its bare name, in the folders of the resource
//! manager's order, the first holding it (DAOLib dev/AUDIO.md, Q6 section 1): the campaign's
//! `modules\single player\audio\sound`, then the core's `packages\core\audio\sound`.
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

use bevy::audio::{AudioSource, Decodable, Source};
use paragon_core::audio::event::Repeat;
use paragon_core::audio::event::{envelope_at, instance_plays, parameter_fraction, pick_entry};
use paragon_data::sound_files::{Bank, Project};
use paragon_formats::{fev, fsb};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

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

/// A uniform random number in [0, 1): xorshift, one stream for all sound.
pub fn rand() -> f32 {
    static STATE: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);
    let mut x = STATE.load(Ordering::Relaxed);
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    STATE.store(x, Ordering::Relaxed);
    ((x >> 40) as f32) / (1u64 << 24) as f32
}

/// An event of a project.
#[derive(Clone, Debug)]
pub struct EventRef {
    pub fev: Arc<Project>,
    pub index: usize,
    /// The path the event was asked by, as it was asked (the content's +0x1C, `CContent_FMOD::LoadEvent` 0x005C3390).
    pub asked: String,
}

impl EventRef {
    pub fn event(&self) -> &fev::Event {
        &self.fev.events[self.index].event
    }

    pub fn path(&self) -> &str {
        &self.fev.events[self.index].path
    }

    /// The name an instance of the event goes by (`SoundEventInstance::GetProjectName` 0x005B6860, core's
    /// `get_project_name`): the path it was asked by, ending in the event's own name as the project holds it.
    pub fn project_name(&self) -> String {
        let path = self.path();
        let name = path.rsplit('/').next().unwrap_or(path);
        paragon_core::audio::music_ducks::get_project_name(&self.asked, name)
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
    /// The event's, the definition's and the layer's own volume, multiplied (linear).
    pub gain: f32,
    /// The definition's pitch plus the event's, in octaves.
    pub pitch: f32,
    pub repeat: Repeat,
}

impl Part {
    /// The entry to play, not `last` where the play mode says so and there is a choice; its index
    /// among the entries ([`pick_entry`]).
    pub fn pick(&self, last: Option<usize>) -> Option<usize> {
        let weights: Vec<u32> = self.entries.iter().map(|e| e.1).collect();
        pick_entry(self.play_mode, &weights, last, rand)
    }

    /// The envelope over the distance from the listener (flags 0xC): x the distance over the
    /// event's farthest, y the volume; none where the layer has none.
    pub fn distance_envelope(&self) -> Option<&fev::Envelope> {
        self.event().layers[self.layer]
            .envelopes
            .iter()
            .find(|e| e.flags & 0xF == 0xC)
    }

    fn event(&self) -> &fev::Event {
        self.event.event()
    }
}

/// An envelope's curve at `x` ([`envelope_at`] over its points).
pub fn envelope_value(envelope: &fev::Envelope, x: f32) -> f32 {
    envelope_at(envelope.points.iter().map(|p| (p.x, p.y)), x)
}

/// The parts an event plays with its parameters at the values given (a parameter not given is at
/// its minimum). A layer with no parameter plays all its instances.
pub fn parts(event: &EventRef, values: &[(&str, f32)]) -> Vec<Part> {
    let e = event.event();
    let mut out = Vec::new();
    for (li, layer) in e.layers.iter().enumerate() {
        let param = layer.parameter_index().and_then(|p| e.parameters.get(p));
        let value = param.map(|p| {
            values
                .iter()
                .find(|(n, _)| p.name.eq_ignore_ascii_case(n))
                .map_or(p.min, |v| v.1)
        });
        for (ii, inst) in layer.instances.iter().enumerate() {
            if let (Some(p), Some(v)) = (param, value)
                && !instance_plays(p.min, p.max, inst.start, inst.length, v)
            {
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
            // The layer's own volume: a constant envelope (flags 0x204), or over the parameter's
            // range when it has two points.
            let layer_volume = layer
                .envelopes
                .iter()
                .find(|en| en.flags & 0xFFF == 0x204)
                .map_or(1.0, |en| {
                    let x = param
                        .zip(value)
                        .map_or(0.0, |(p, v)| parameter_fraction(p.min, p.max, v));
                    envelope_value(en, x)
                });
            out.push(Part {
                event: event.clone(),
                layer: li,
                instance: ii,
                entries,
                play_mode: template.play_mode,
                gain: e.volume * template.volume.max(0.0) * layer_volume,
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

/// The install's sound files and what was read of them.
pub struct SoundBank {
    folders: Vec<PathBuf>,
    projects: Mutex<HashMap<String, Option<Arc<Project>>>>,
    banks: Mutex<HashMap<String, Option<Arc<Bank>>>>,
    small: Mutex<HashMap<Wave, Arc<PcmData>>>,
}

impl SoundBank {
    pub fn new(game: &Path) -> Self {
        let voice = daolib_sys::voice();
        let folders = [
            r"modules\single player\audio\sound".to_owned(),
            r"packages\core\audio\sound".to_owned(),
            // The voice projects (a line's event holds its `#music:` order), in the voice's language (the aliases
            // CAMP_AUDIO_VO 0x00410916 and AUDIO_VO 0x0041058A).
            format!(r"modules\single player\audio\vo\{voice}\vo"),
            format!(r"packages\core\audio\vo\{voice}\vo"),
        ]
        .iter()
        .map(|f| game.join(f))
        .filter(|f| f.is_dir())
        .collect();
        Self {
            folders,
            projects: Mutex::default(),
            banks: Mutex::default(),
            small: Mutex::default(),
        }
    }

    fn find(&self, file: &str) -> Option<PathBuf> {
        self.folders.iter().map(|f| f.join(file)).find(|p| p.is_file())
    }

    /// An event project by its name, read once.
    pub fn project(&self, name: &str) -> Option<Arc<Project>> {
        let _phase = daolib_sys::profile::phase("soundbank project");
        let key = name.to_ascii_lowercase();
        let mut projects = self.projects.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        projects
            .entry(key.clone())
            .or_insert_with(|| {
                let path = self.find(&format!("{key}.fev"))?;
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
        let _phase = daolib_sys::profile::phase("soundbank bank");
        let key = name.to_ascii_lowercase();
        let mut banks = self.banks.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        banks
            .entry(key.clone())
            .or_insert_with(|| {
                let path = self.find(&format!("{key}.fsb"))?;
                Bank::open(&path)
                    .map_err(|e| bevy::log::warn!("{}: {e}", path.display()))
                    .ok()
                    .map(Arc::new)
            })
            .clone()
    }

    /// An event by its path (`global_amb_glo/fire_emitter/amb_ext_smfire_lp`): its project is the
    /// first segment.
    pub fn event(&self, path: &str) -> Option<EventRef> {
        let asked = path;
        let path = path.replace('\\', "/");
        let project = path.split('/').next()?;
        let fev = self.project(project)?;
        let index = fev.position(&path)?;
        Some(EventRef {
            fev,
            index,
            asked: asked.to_owned(),
        })
    }

    /// A wave decoded. IMA ADPCM and PCM are kept (they are short); MPEG, the music's, is not.
    pub fn load(&self, wave: &Wave) -> Result<Arc<PcmData>, String> {
        let _phase = daolib_sys::profile::phase("soundbank load (decode)");
        if let Some(p) = self
            .small
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(wave)
        {
            return Ok(p.clone());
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
                let (samples, rate, channels) = decode_mpeg(bytes)?;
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
        if keep {
            self.small
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(wave.clone(), pcm.clone());
        }
        Ok(pcm)
    }
}

/// MPEG layer III frames decoded (rodio's decoder, symphonia under it) to 16-bit samples.
pub fn decode_mpeg(bytes: Vec<u8>) -> Result<(Vec<i16>, u32, u16), String> {
    let _phase = daolib_sys::profile::phase("decode_mpeg");
    let decoder = AudioSource { bytes: bytes.into() }.decoder();
    let (rate, channels) = (decoder.sample_rate().get(), decoder.channels().get());
    let samples = decoder
        .map(|s| (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16)
        .collect();
    Ok((samples, rate, channels))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> Option<PathBuf> {
        let game = std::env::var("PARAGON_GAME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"));
        game.join("bin_ship").exists().then_some(game)
    }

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
}
