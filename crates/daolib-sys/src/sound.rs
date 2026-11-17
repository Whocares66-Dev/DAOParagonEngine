//! FMOD's files through the shim (DAOParagonEngine #30): event projects (`.fev`, core's
//! `fev::ProjectOf`) and sample banks (`.fsb`, core's `fsb::Bank`), and what an area places for
//! sound. The projects are copied into plain Rust values at parse; a bank stays a handle on its file,
//! for its samples are read when asked (the music's bank is 310 MB).

use crate::{Error, Result, last_error, text};
use std::ffi::{CString, c_char};
use std::path::Path;

mod ffi {
    use super::c_char;
    use crate::ffi::Opaque;

    pub type Fev = Opaque;
    pub type Fsb = Opaque;

    #[repr(C)]
    #[derive(Default)]
    pub struct dl_sound_object {
        pub at: [f32; 3],
        pub turn: [f32; 4],
        pub active: i32,
        pub volume: f32,
        pub pitch: f32,
        pub fade_in: i32,
        pub fade_out: i32,
        pub max_distance_mult: f32,
        pub cone_inside: f32,
        pub cone_outside: f32,
        pub cone_volume: f32,
        pub present: i32,
        pub priority: i32,
        pub occludable: i32,
        pub object_id: i32,
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct dl_area_music_trigger {
        pub enter_state: i32,
        pub enter_delay_ms: i32,
        pub exit_state: i32,
        pub exit_delay_ms: i32,
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct dl_fev_event_info {
        pub volume: f32,
        pub pitch: f32,
        pub pitch_randomization: f32,
        pub volume_randomization: f32,
        pub max_playbacks: u32,
        pub mode: u32,
        pub min_distance: f32,
        pub max_distance: f32,
        pub cone_inside: f32,
        pub cone_outside: f32,
        pub cone_outside_volume: f32,
        pub fade_in_ms: u32,
        pub fade_out_ms: u32,
        pub pan_level: f32,
        pub simple: u32,
        pub layers: u32,
        pub parameters: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct dl_fev_instance_info {
        pub sound_definition: u32,
        pub start: f32,
        pub length: f32,
        pub loop_mode: u32,
        pub loop_count: i32,
        pub unknown1: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct dl_fev_definition_info {
        pub entries: u32,
        pub play_mode: u32,
        pub volume: f32,
        pub pitch: f32,
        pub volume_randomization: f32,
        pub pitch_randomization: f32,
        pub spawn_min: u32,
        pub spawn_max: u32,
        pub max_spawned: u32,
        pub unknown1: [u32; 3],
        pub unknown2: [u32; 3],
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct dl_fev_reverb_info {
        pub room: i32,
        pub room_hf: i32,
        pub reflections: i32,
        pub reverb: i32,
        pub room_lf: i32,
        pub room_rolloff: f32,
        pub decay_time: f32,
        pub decay_hf_ratio: f32,
        pub reflect_delay: f32,
        pub reverb_delay: f32,
        pub diffusion: f32,
        pub density: f32,
        pub hf_reference: f32,
        pub lf_reference: f32,
    }

    #[repr(C)]
    pub struct dl_fev_group_property_info {
        pub group: *const c_char,
        pub name: *const c_char,
        pub kind: u32,
        pub integer: i32,
        pub real: f32,
        pub text: *const c_char,
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct dl_fev_entry_info {
        pub kind: u32,
        pub weight: u32,
        pub sample_index: u32,
        pub length_ms: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct dl_fsb_sample_info {
        pub frames: u32,
        pub size: u32,
        pub rate: i32,
        pub channels: u32,
        pub mode: u32,
        pub codec: u32,
        pub loop_start: u32,
        pub loop_end: u32,
        pub min_distance: f32,
        pub max_distance: f32,
        pub sync_points: u32,
    }

    unsafe extern "C" {
        pub fn dl_area_music_preset(area: *const crate::ffi::Area) -> *const c_char;
        pub fn dl_area_reverb_preset(area: *const crate::ffi::Area) -> *const c_char;
        pub fn dl_area_sound_count(area: *const crate::ffi::Area) -> u32;
        pub fn dl_area_sound(area: *const crate::ffi::Area, at: u32, out: *mut dl_sound_object) -> i32;
        pub fn dl_area_sound_event(area: *const crate::ffi::Area, at: u32) -> *const c_char;
        pub fn dl_area_sound_tag(area: *const crate::ffi::Area, at: u32) -> *const c_char;
        pub fn dl_area_trigger_sound_count(area: *const crate::ffi::Area, trigger: u32) -> u32;
        pub fn dl_area_trigger_sound(
            area: *const crate::ffi::Area,
            trigger: u32,
            at: u32,
            out: *mut dl_sound_object,
        ) -> i32;
        pub fn dl_area_trigger_sound_event(area: *const crate::ffi::Area, trigger: u32, at: u32) -> *const c_char;
        pub fn dl_area_trigger_reverb(area: *const crate::ffi::Area, trigger: u32) -> *const c_char;
        pub fn dl_area_trigger_music(
            area: *const crate::ffi::Area,
            trigger: u32,
            out: *mut dl_area_music_trigger,
        ) -> i32;

        pub fn dl_fev_parse(data: *const u8, len: usize) -> *mut Fev;
        pub fn dl_fev_free(fev: *mut Fev);
        pub fn dl_fev_name(fev: *const Fev) -> *const c_char;
        pub fn dl_fev_bank_count(fev: *const Fev) -> u32;
        pub fn dl_fev_bank_name(fev: *const Fev, at: u32) -> *const c_char;
        pub fn dl_fev_event_count(fev: *const Fev) -> u32;
        pub fn dl_fev_event_path(fev: *const Fev, at: u32) -> *const c_char;
        pub fn dl_fev_event_category(fev: *const Fev, at: u32) -> *const c_char;
        pub fn dl_fev_event(fev: *const Fev, at: u32, out: *mut dl_fev_event_info) -> i32;
        pub fn dl_fev_parameter(
            fev: *const Fev,
            at: u32,
            parameter: u32,
            min: *mut f32,
            max: *mut f32,
        ) -> *const c_char;
        pub fn dl_fev_layer(fev: *const Fev, at: u32, layer: u32, parameter: *mut i32, instances: *mut u32) -> i32;
        pub fn dl_fev_instance(
            fev: *const Fev,
            at: u32,
            layer: u32,
            instance: u32,
            out: *mut dl_fev_instance_info,
        ) -> i32;
        pub fn dl_fev_envelope_count(fev: *const Fev, at: u32, layer: u32) -> u32;
        pub fn dl_fev_envelope(
            fev: *const Fev,
            at: u32,
            layer: u32,
            envelope: u32,
            parameter: *mut i32,
            points: *mut u32,
            flags: *mut u32,
        ) -> *const c_char;
        pub fn dl_fev_envelope_point(
            fev: *const Fev,
            at: u32,
            layer: u32,
            envelope: u32,
            point: u32,
            x: *mut f32,
            y: *mut f32,
            curve: *mut u32,
        ) -> i32;
        pub fn dl_fev_definition_count(fev: *const Fev) -> u32;
        pub fn dl_fev_definition(fev: *const Fev, at: u32, out: *mut dl_fev_definition_info) -> i32;
        pub fn dl_fev_definition_name(fev: *const Fev, at: u32) -> *const c_char;
        pub fn dl_fev_group_property_count(fev: *const Fev) -> u32;
        pub fn dl_fev_group_property(fev: *const Fev, at: u32, out: *mut dl_fev_group_property_info) -> i32;
        pub fn dl_fev_event_property_count(fev: *const Fev, at: u32) -> u32;
        pub fn dl_fev_event_property(
            fev: *const Fev,
            at: u32,
            property: u32,
            out: *mut dl_fev_group_property_info,
        ) -> i32;
        pub fn dl_fev_entry(fev: *const Fev, definition: u32, entry: u32, out: *mut dl_fev_entry_info) -> i32;
        pub fn dl_fev_entry_bank(fev: *const Fev, definition: u32, entry: u32) -> *const c_char;
        pub fn dl_fev_entry_file(fev: *const Fev, definition: u32, entry: u32) -> *const c_char;
        pub fn dl_fev_reverb_count(fev: *const Fev) -> u32;
        pub fn dl_fev_reverb_name(fev: *const Fev, at: u32) -> *const c_char;
        pub fn dl_fev_reverb(fev: *const Fev, at: u32, out: *mut dl_fev_reverb_info) -> i32;

        pub fn dl_fsb_open(path: *const c_char) -> *mut Fsb;
        pub fn dl_fsb_free(bank: *mut Fsb);
        pub fn dl_fsb_count(bank: *const Fsb) -> u32;
        pub fn dl_fsb_find(bank: *const Fsb, name: *const c_char) -> i32;
        pub fn dl_fsb_name(bank: *const Fsb, at: u32) -> *const c_char;
        pub fn dl_fsb_sample(bank: *const Fsb, at: u32, out: *mut dl_fsb_sample_info) -> i32;
        pub fn dl_fsb_sync_point(bank: *const Fsb, at: u32, point: u32) -> u32;
        pub fn dl_fsb_read(bank: *const Fsb, at: u32, out: *mut u8, capacity: usize) -> i64;
        pub fn dl_fsb_decode_ima(bank: *const Fsb, at: u32, out: *mut i16, capacity_samples: usize) -> i64;
    }
}

pub(crate) use ffi::{dl_area_music_trigger, dl_sound_object};

/// A sound an area places (a `SoundList` entry): an event by its path, where, and how the engine
/// changes the event's own properties (see DAOLib dev/AUDIO.md, "Q5").
#[derive(Clone, Debug, Default)]
pub struct AreaSound {
    /// Its object id: the SoundList entry's ObjectId of a `.are` or the ObjectID a save gave it, as `CCArea::ReadSoundList`
    /// (0x0067DA40) hands it to `CCSoundObject::CCSoundObject` (and so `CCObject`); 0 for an entry of a
    /// `.are` without one (-1 goes on to `CGameObject`'s constructor, which makes the id; the audio host holds no id counter),
    /// and for a sounds region's objects.
    pub id: u32,
    pub event: String,
    pub tag: String,
    pub at: [f32; 3],
    pub turn: [f32; 4],
    pub active: bool,
    /// Decibels, 0 or less.
    pub volume: f32,
    pub pitch: f32,
    pub fade_in_ms: i32,
    pub fade_out_ms: i32,
    pub max_distance_mult: f32,
    pub cone_inside: f32,
    pub cone_outside: f32,
    pub cone_volume: f32,
    /// Which of the four fields above the struct holds (bit 0 `MaxDistanceMult`, 1 `ConeInside`, 2 `ConeOutside`,
    /// 3 `ConeVolume`); the others are 0, as the engine reads them (0x007C21C0).
    pub present: u8,
    pub priority: i32,
    pub occludable: bool,
}

impl AreaSound {
    /// An object id as `ReadSoundList` reads it (`ReadFieldDWORD` default 0xFFFFFFFF, 0x0067DBF2): the id of an entry that has
    /// one, 0 for -1.
    pub(crate) fn id_of(object_id: i32) -> u32 {
        u32::try_from(object_id).unwrap_or(0)
    }

    pub(crate) fn from_raw(event: String, tag: String, o: &dl_sound_object) -> Self {
        Self {
            id: 0,
            event,
            tag,
            at: o.at,
            turn: o.turn,
            active: o.active != 0,
            volume: o.volume,
            pitch: o.pitch,
            fade_in_ms: o.fade_in,
            fade_out_ms: o.fade_out,
            max_distance_mult: o.max_distance_mult,
            cone_inside: o.cone_inside,
            cone_outside: o.cone_outside,
            cone_volume: o.cone_volume,
            present: o.present as u8,
            priority: o.priority,
            occludable: o.occludable != 0,
        }
    }
}

/// A music region's states: the `music_state` set as the party enters and leaves it, after delays.
#[derive(Clone, Copy, Debug, Default)]
pub struct MusicRegion {
    pub enter_state: i32,
    pub enter_delay_ms: i32,
    pub exit_state: i32,
    pub exit_delay_ms: i32,
}

impl From<dl_area_music_trigger> for MusicRegion {
    fn from(m: dl_area_music_trigger) -> Self {
        Self {
            enter_state: m.enter_state,
            enter_delay_ms: m.enter_delay_ms,
            exit_state: m.exit_state,
            exit_delay_ms: m.exit_delay_ms,
        }
    }
}

/// What an area says of its sound: the `.are` fields, read out of the handle as it is parsed.
pub(crate) struct AreaAudio {
    pub music_preset: String,
    pub reverb_preset: String,
    pub sounds: Vec<AreaSound>,
}

pub(crate) fn area_audio(raw: *const crate::ffi::Area) -> AreaAudio {
    let sounds = (0..unsafe { ffi::dl_area_sound_count(raw) })
        .filter_map(|i| {
            let mut o = dl_sound_object::default();
            (unsafe { ffi::dl_area_sound(raw, i, &mut o) } != 0).then(|| AreaSound {
                id: AreaSound::id_of(o.object_id),
                ..AreaSound::from_raw(
                    text(unsafe { ffi::dl_area_sound_event(raw, i) }),
                    text(unsafe { ffi::dl_area_sound_tag(raw, i) }),
                    &o,
                )
            })
        })
        .collect();
    AreaAudio {
        music_preset: text(unsafe { ffi::dl_area_music_preset(raw) }),
        reverb_preset: text(unsafe { ffi::dl_area_reverb_preset(raw) }),
        sounds,
    }
}

/// A trigger's sound: its reverb preset, its sounds and its music states.
pub(crate) fn trigger_audio(raw: *const crate::ffi::Area, trigger: u32) -> (String, Vec<AreaSound>, MusicRegion) {
    let sounds = (0..unsafe { ffi::dl_area_trigger_sound_count(raw, trigger) })
        .filter_map(|i| {
            let mut o = dl_sound_object::default();
            (unsafe { ffi::dl_area_trigger_sound(raw, trigger, i, &mut o) } != 0).then(|| {
                AreaSound::from_raw(
                    text(unsafe { ffi::dl_area_trigger_sound_event(raw, trigger, i) }),
                    String::new(),
                    &o,
                )
            })
        })
        .collect();
    let mut m = dl_area_music_trigger::default();
    unsafe { ffi::dl_area_trigger_music(raw, trigger, &mut m) };
    (
        text(unsafe { ffi::dl_area_trigger_reverb(raw, trigger) }),
        sounds,
        m.into(),
    )
}

/// An event's parameter.
#[derive(Clone, Debug)]
pub struct FevParameter {
    pub name: String,
    pub min: f32,
    pub max: f32,
}

/// A sound definition played along a layer's parameter: from `start` to `start + length`, fractions
/// of the parameter's range.
#[derive(Clone, Copy, Debug)]
pub struct FevInstance {
    pub definition: u32,
    pub start: f32,
    pub length: f32,
    pub loop_mode: u32,
    /// -1 without a limit.
    pub loop_count: i32,
    /// 0, 1 or 2: the loop mode as far as read (see `looping`).
    pub mode: u32,
}

/// A curve over a parameter: the event's volume when `dsp` is empty, else the named effect's (a
/// lowpass's cutoff).
#[derive(Clone, Debug)]
pub struct FevEnvelope {
    pub parameter: Option<usize>,
    pub dsp: String,
    /// The file's flags word: 0x204, 0x404, 0xC, 0x2004.
    pub flags: u32,
    /// (x in the parameter's units, y, the curve's shape toward the next point).
    pub points: Vec<(f32, f32, u32)>,
}

impl FevEnvelope {
    /// The curve at x, linear between its points and held beyond the first and last.
    pub fn at(&self, x: f32) -> f32 {
        let Some(first) = self.points.first() else { return 1.0 };
        if x <= first.0 {
            return first.1;
        }
        for w in self.points.windows(2) {
            if x <= w[1].0 {
                let span = (w[1].0 - w[0].0).max(1e-9);
                return w[0].1 + (w[1].1 - w[0].1) * (x - w[0].0) / span;
            }
        }
        self.points.last().map_or(1.0, |p| p.1)
    }
}

#[derive(Clone, Debug)]
pub struct FevLayer {
    /// The controlling parameter, an index into the event's; none for no parameter.
    pub parameter: Option<usize>,
    pub instances: Vec<FevInstance>,
    pub envelopes: Vec<FevEnvelope>,
}

/// An event: its fixed properties (volume linear, pitch in octaves, distances in metres), its
/// parameters and its layers.
#[derive(Clone, Debug)]
pub struct FevEvent {
    pub path: String,
    pub category: String,
    pub volume: f32,
    pub pitch: f32,
    pub pitch_randomization: f32,
    pub volume_randomization: f32,
    pub max_playbacks: u32,
    /// FMOD_MODE bits.
    pub mode: u32,
    pub min_distance: f32,
    pub max_distance: f32,
    pub cone_inside: f32,
    pub cone_outside: f32,
    pub cone_outside_volume: f32,
    pub fade_in_ms: u32,
    pub fade_out_ms: u32,
    pub simple: bool,
    pub parameters: Vec<FevParameter>,
    pub layers: Vec<FevLayer>,
    /// The event's user properties, by name, in file order.
    pub properties: Vec<(String, FevPropertyValue)>,
}

impl FevEvent {
    /// A user property as an integer (`CContent_FMOD::GetProperty`, slot +0x84: the value as a 32-bit word, which a
    /// float gives as its bits); None where the event has none of the name, or it is a string.
    pub fn property_integer(&self, name: &str) -> Option<i32> {
        match &self.properties.iter().find(|(n, _)| n == name)?.1 {
            FevPropertyValue::Integer(v) => Some(*v),
            FevPropertyValue::Float(v) => Some(v.to_bits() as i32),
            FevPropertyValue::Text(_) => None,
        }
    }
}

/// A sound definition's entry: a wave of a bank by its sample's index, or an oscillator or a silence.
#[derive(Clone, Debug)]
pub struct FevEntry {
    /// 0 wave, 1 oscillator, 2 silence.
    pub kind: u32,
    pub weight: u32,
    pub bank: String,
    pub file: String,
    pub sample_index: u32,
    pub length_ms: u32,
}

#[derive(Clone, Debug)]
pub struct FevDefinition {
    pub name: String,
    /// 0 sequential, 1 random, 2 random no repeat, 3 sequential no repeat, 4 shuffle, 5 programmer.
    pub play_mode: u32,
    pub volume: f32,
    pub pitch: f32,
    pub volume_randomization: f32,
    pub pitch_randomization: f32,
    /// The spawn time in ms (a one-shot definition repeats at random between the two), and the most
    /// sounds it has playing; the template's other words as the file has them.
    pub spawn_min: u32,
    pub spawn_max: u32,
    pub max_spawned: u32,
    pub unknown: [u32; 6],
    pub entries: Vec<FevEntry>,
}

/// An event project (`.fev`), read whole: it is small (the biggest, music.fev, is some 600 kB).
#[derive(Clone, Debug)]
pub struct Fev {
    pub name: String,
    pub banks: Vec<String>,
    pub events: Vec<FevEvent>,
    pub definitions: Vec<FevDefinition>,
    /// The reverb presets (`master_reverb.fev` alone has any).
    pub reverbs: Vec<FevReverb>,
    /// The user properties of the project's top-level groups, in file order (core's `fev::Group::properties`).
    pub group_properties: Vec<FevGroupProperty>,
}

/// A user property of a project's top-level event group: the group's name, the property's, and its value.
#[derive(Clone, Debug, PartialEq)]
pub struct FevGroupProperty {
    pub group: String,
    pub name: String,
    pub value: FevPropertyValue,
}

/// A user property's value, of the three types core's `fev::Property` has.
#[derive(Clone, Debug, PartialEq)]
pub enum FevPropertyValue {
    Integer(i32),
    Float(f32),
    Text(String),
}

/// A reverb preset of `master_reverb.fev`, as the file has it: levels in millibels, times in seconds, diffusion and
/// density in percent, references in Hz.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FevReverb {
    pub name: String,
    pub room: i32,
    pub room_hf: i32,
    pub room_rolloff: f32,
    pub decay_time: f32,
    pub decay_hf_ratio: f32,
    pub reflections: i32,
    pub reflect_delay: f32,
    pub reverb: i32,
    pub reverb_delay: f32,
    pub diffusion: f32,
    pub density: f32,
    pub hf_reference: f32,
    pub room_lf: i32,
    pub lf_reference: f32,
}

/// A user property's value by its type, core's `fev::Property::type`.
fn property_value(info: &ffi::dl_fev_group_property_info) -> FevPropertyValue {
    match info.kind {
        0 => FevPropertyValue::Integer(info.integer),
        1 => FevPropertyValue::Float(info.real),
        _ => FevPropertyValue::Text(text(info.text)),
    }
}

/// The user properties of event `at`, by name, in file order.
fn event_properties(raw: *const ffi::Fev, at: u32) -> Vec<(String, FevPropertyValue)> {
    (0..unsafe { ffi::dl_fev_event_property_count(raw, at) })
        .filter_map(|i| {
            let mut p = ffi::dl_fev_group_property_info {
                group: std::ptr::null(),
                name: std::ptr::null(),
                kind: 0,
                integer: 0,
                real: 0.0,
                text: std::ptr::null(),
            };
            (unsafe { ffi::dl_fev_event_property(raw, at, i, &mut p) } != 0).then(|| (text(p.name), property_value(&p)))
        })
        .collect()
}

impl Fev {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let raw = unsafe { ffi::dl_fev_parse(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            return Err(last_error());
        }
        let banks = (0..unsafe { ffi::dl_fev_bank_count(raw) })
            .map(|i| text(unsafe { ffi::dl_fev_bank_name(raw, i) }))
            .collect();
        let events = (0..unsafe { ffi::dl_fev_event_count(raw) })
            .filter_map(|i| {
                let mut e = ffi::dl_fev_event_info::default();
                if unsafe { ffi::dl_fev_event(raw, i, &mut e) } == 0 {
                    return None;
                }
                let parameters = (0..e.parameters)
                    .map(|p| {
                        let (mut min, mut max) = (0f32, 0f32);
                        let name = text(unsafe { ffi::dl_fev_parameter(raw, i, p, &mut min, &mut max) });
                        FevParameter { name, min, max }
                    })
                    .collect();
                let layers = (0..e.layers)
                    .filter_map(|l| {
                        let (mut parameter, mut count) = (-1i32, 0u32);
                        if unsafe { ffi::dl_fev_layer(raw, i, l, &mut parameter, &mut count) } == 0 {
                            return None;
                        }
                        let instances = (0..count)
                            .filter_map(|k| {
                                let mut n = ffi::dl_fev_instance_info::default();
                                (unsafe { ffi::dl_fev_instance(raw, i, l, k, &mut n) } != 0).then_some(FevInstance {
                                    definition: n.sound_definition,
                                    start: n.start,
                                    length: n.length,
                                    loop_mode: n.loop_mode,
                                    loop_count: n.loop_count,
                                    mode: n.unknown1,
                                })
                            })
                            .collect();
                        let envelopes = (0..unsafe { ffi::dl_fev_envelope_count(raw, i, l) })
                            .map(|n| {
                                let (mut parameter, mut count, mut flags) = (-1i32, 0u32, 0u32);
                                let dsp = text(unsafe {
                                    ffi::dl_fev_envelope(raw, i, l, n, &mut parameter, &mut count, &mut flags)
                                });
                                let points = (0..count)
                                    .filter_map(|k| {
                                        let (mut x, mut y, mut curve) = (0f32, 0f32, 0u32);
                                        (unsafe {
                                            ffi::dl_fev_envelope_point(raw, i, l, n, k, &mut x, &mut y, &mut curve)
                                        } != 0)
                                            .then_some((x, y, curve))
                                    })
                                    .collect();
                                FevEnvelope {
                                    parameter: usize::try_from(parameter).ok(),
                                    dsp,
                                    flags,
                                    points,
                                }
                            })
                            .collect();
                        Some(FevLayer {
                            parameter: usize::try_from(parameter).ok(),
                            instances,
                            envelopes,
                        })
                    })
                    .collect();
                Some(FevEvent {
                    path: text(unsafe { ffi::dl_fev_event_path(raw, i) }),
                    category: text(unsafe { ffi::dl_fev_event_category(raw, i) }),
                    volume: e.volume,
                    pitch: e.pitch,
                    pitch_randomization: e.pitch_randomization,
                    volume_randomization: e.volume_randomization,
                    max_playbacks: e.max_playbacks,
                    mode: e.mode,
                    min_distance: e.min_distance,
                    max_distance: e.max_distance,
                    cone_inside: e.cone_inside,
                    cone_outside: e.cone_outside,
                    cone_outside_volume: e.cone_outside_volume,
                    fade_in_ms: e.fade_in_ms,
                    fade_out_ms: e.fade_out_ms,
                    simple: e.simple != 0,
                    parameters,
                    layers,
                    properties: event_properties(raw, i),
                })
            })
            .collect();
        let definitions = (0..unsafe { ffi::dl_fev_definition_count(raw) })
            .filter_map(|d| {
                let mut info = ffi::dl_fev_definition_info::default();
                if unsafe { ffi::dl_fev_definition(raw, d, &mut info) } == 0 {
                    return None;
                }
                let entries = (0..info.entries)
                    .filter_map(|k| {
                        let mut n = ffi::dl_fev_entry_info::default();
                        (unsafe { ffi::dl_fev_entry(raw, d, k, &mut n) } != 0).then(|| FevEntry {
                            kind: n.kind,
                            weight: n.weight,
                            bank: text(unsafe { ffi::dl_fev_entry_bank(raw, d, k) }),
                            file: text(unsafe { ffi::dl_fev_entry_file(raw, d, k) }),
                            sample_index: n.sample_index,
                            length_ms: n.length_ms,
                        })
                    })
                    .collect();
                Some(FevDefinition {
                    name: text(unsafe { ffi::dl_fev_definition_name(raw, d) }),
                    play_mode: info.play_mode,
                    volume: info.volume,
                    pitch: info.pitch,
                    volume_randomization: info.volume_randomization,
                    pitch_randomization: info.pitch_randomization,
                    spawn_min: info.spawn_min,
                    spawn_max: info.spawn_max,
                    max_spawned: info.max_spawned,
                    unknown: [
                        info.unknown1[0],
                        info.unknown1[1],
                        info.unknown1[2],
                        info.unknown2[0],
                        info.unknown2[1],
                        info.unknown2[2],
                    ],
                    entries,
                })
            })
            .collect();
        let reverbs = (0..unsafe { ffi::dl_fev_reverb_count(raw) })
            .filter_map(|i| {
                let mut r = ffi::dl_fev_reverb_info::default();
                (unsafe { ffi::dl_fev_reverb(raw, i, &mut r) } != 0).then(|| FevReverb {
                    name: text(unsafe { ffi::dl_fev_reverb_name(raw, i) }),
                    room: r.room,
                    room_hf: r.room_hf,
                    room_rolloff: r.room_rolloff,
                    decay_time: r.decay_time,
                    decay_hf_ratio: r.decay_hf_ratio,
                    reflections: r.reflections,
                    reflect_delay: r.reflect_delay,
                    reverb: r.reverb,
                    reverb_delay: r.reverb_delay,
                    diffusion: r.diffusion,
                    density: r.density,
                    hf_reference: r.hf_reference,
                    room_lf: r.room_lf,
                    lf_reference: r.lf_reference,
                })
            })
            .collect();
        let group_properties = (0..unsafe { ffi::dl_fev_group_property_count(raw) })
            .filter_map(|i| {
                let mut p = ffi::dl_fev_group_property_info {
                    group: std::ptr::null(),
                    name: std::ptr::null(),
                    kind: 0,
                    integer: 0,
                    real: 0.0,
                    text: std::ptr::null(),
                };
                (unsafe { ffi::dl_fev_group_property(raw, i, &mut p) } != 0).then(|| FevGroupProperty {
                    group: text(p.group),
                    name: text(p.name),
                    value: property_value(&p),
                })
            })
            .collect();
        let fev = Self {
            name: text(unsafe { ffi::dl_fev_name(raw) }),
            banks,
            events,
            definitions,
            reverbs,
            group_properties,
        };
        unsafe { ffi::dl_fev_free(raw) };
        Ok(fev)
    }

    /// A top-level group's integer property (`CContentBank_FMOD::GetGroupProperty`: `getGroup` by name, then
    /// the property's value as a 32-bit word, which a float property gives as its bits); None if the group or the
    /// property is not there, or the property is a string.
    pub fn get_group_property(&self, group: &str, name: &str) -> Option<i32> {
        let p = self
            .group_properties
            .iter()
            .find(|p| p.group == group && p.name == name)?;
        match p.value {
            FevPropertyValue::Integer(v) => Some(v),
            FevPropertyValue::Float(v) => Some(v.to_bits() as i32),
            FevPropertyValue::Text(_) => None,
        }
    }

    /// The event at a path (the project's name, groups, the event's), in any case.
    pub fn event(&self, path: &str) -> Option<&FevEvent> {
        self.events.iter().find(|e| e.path.eq_ignore_ascii_case(path))
    }
}

/// How a sample's bytes are coded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Pcm8,
    Pcm16,
    ImaAdpcm,
    /// MPEG layer III, frames as stored.
    Mpeg,
    Other,
}

/// A sample of a bank: its name as stored, its length in frames, its rate, channels, codec and
/// sync points (in frames).
#[derive(Clone, Debug)]
pub struct FsbSample {
    pub name: String,
    pub frames: u32,
    pub size: u32,
    pub rate: u32,
    pub channels: u32,
    pub codec: Codec,
    pub mode: u32,
    pub sync_points: Vec<u32>,
}

impl FsbSample {
    pub fn seconds(&self) -> f32 {
        self.frames as f32 / self.rate.max(1) as f32
    }
}

/// A sample bank (`.fsb`) opened on its file: the samples' headers in memory, their bytes read when asked.
pub struct Fsb {
    raw: *mut ffi::Fsb,
    pub samples: Vec<FsbSample>,
}

// The handle is immutable once made; the core reads a sample with its own file stream.
unsafe impl Send for Fsb {}
unsafe impl Sync for Fsb {}

impl Drop for Fsb {
    fn drop(&mut self) {
        unsafe { ffi::dl_fsb_free(self.raw) }
    }
}

impl Fsb {
    pub fn open(path: &Path) -> Result<Self> {
        let p = CString::new(path.to_string_lossy().into_owned()).map_err(|_| Error("a path with a NUL".into()))?;
        let raw = unsafe { ffi::dl_fsb_open(p.as_ptr()) };
        if raw.is_null() {
            return Err(last_error());
        }
        let samples = (0..unsafe { ffi::dl_fsb_count(raw) })
            .filter_map(|i| {
                let mut s = ffi::dl_fsb_sample_info::default();
                if unsafe { ffi::dl_fsb_sample(raw, i, &mut s) } == 0 {
                    return None;
                }
                Some(FsbSample {
                    name: text(unsafe { ffi::dl_fsb_name(raw, i) }),
                    frames: s.frames,
                    size: s.size,
                    rate: s.rate.max(0) as u32,
                    channels: s.channels,
                    codec: match s.codec {
                        0 => Codec::Pcm8,
                        1 => Codec::Pcm16,
                        2 => Codec::ImaAdpcm,
                        3 => Codec::Mpeg,
                        _ => Codec::Other,
                    },
                    mode: s.mode,
                    sync_points: (0..s.sync_points)
                        .map(|k| unsafe { ffi::dl_fsb_sync_point(raw, i, k) })
                        .collect(),
                })
            })
            .collect();
        Ok(Self { raw, samples })
    }

    /// The index of a sample by its name, in any case, with or without ".wav".
    pub fn find(&self, name: &str) -> Option<usize> {
        let c = CString::new(name).ok()?;
        usize::try_from(unsafe { ffi::dl_fsb_find(self.raw, c.as_ptr()) }).ok()
    }

    /// A sample's bytes as stored (MPEG frames for the voice and the music).
    pub fn read(&self, index: usize) -> Result<Vec<u8>> {
        let at = index as u32;
        let size = unsafe { ffi::dl_fsb_read(self.raw, at, std::ptr::null_mut(), 0) };
        if size < 0 {
            return Err(Error(format!("no sample {index}")));
        }
        let mut out = vec![0u8; size as usize];
        let n = unsafe { ffi::dl_fsb_read(self.raw, at, out.as_mut_ptr(), out.len()) };
        if n < 0 {
            return Err(last_error());
        }
        out.truncate(n as usize);
        Ok(out)
    }

    /// A sample of IMA ADPCM decoded to 16-bit PCM, channels interleaved.
    pub fn decode_ima(&self, index: usize) -> Result<Vec<i16>> {
        let s = self
            .samples
            .get(index)
            .ok_or_else(|| Error(format!("no sample {index}")))?;
        let mut out = vec![0i16; s.frames as usize * s.channels.max(1) as usize];
        let frames = unsafe { ffi::dl_fsb_decode_ima(self.raw, index as u32, out.as_mut_ptr(), out.len()) };
        if frames < 0 {
            return Err(last_error());
        }
        out.truncate(frames as usize * s.channels.max(1) as usize);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::{AreaSound, dl_sound_object};

    /// `CCSoundObject::ReadFields` (0x007C21C0): each field of the struct lands in the object as read: Volume, Pitch,
    /// MaxDistanceMult and the cones as floats, FadeIn, FadeOut and Priority as ints, the Sound string as the event.
    #[test]
    fn a_sound_objects_fields_are_kept_as_the_struct_gives_them() {
        let raw = dl_sound_object {
            active: 1,
            volume: -6.0,
            pitch: 0.5,
            fade_in: 250,
            fade_out: 1500,
            max_distance_mult: 2.0,
            cone_inside: 30.0,
            cone_outside: 90.0,
            cone_volume: -12.0,
            present: 0b1111,
            priority: 3,
            occludable: 1,
            ..Default::default()
        };
        let s = AreaSound::from_raw("amb/birds".into(), "birds".into(), &raw);
        assert_eq!(s.event, "amb/birds");
        assert_eq!(s.tag, "birds");
        assert!(s.active);
        assert_eq!((s.volume, s.pitch), (-6.0, 0.5));
        assert_eq!((s.fade_in_ms, s.fade_out_ms), (250, 1500));
        assert_eq!(s.max_distance_mult, 2.0);
        assert_eq!((s.cone_inside, s.cone_outside, s.cone_volume), (30.0, 90.0, -12.0));
        assert_eq!(s.present, 0b1111);
        assert_eq!(s.priority, 3);
        assert!(s.occludable);
    }

    /// Active and Occludable are ints whose any nonzero value is true (`TEST EAX,EAX; SETNZ` at 0x007C2219 and
    /// 0x007C239E); 0 is false.
    #[test]
    fn active_and_occludable_are_any_nonzero_int() {
        let on = AreaSound::from_raw(
            String::new(),
            String::new(),
            &dl_sound_object {
                active: 7,
                occludable: -1,
                ..Default::default()
            },
        );
        assert!(on.active && on.occludable);
        let off = AreaSound::from_raw(String::new(), String::new(), &dl_sound_object::default());
        assert!(!off.active && !off.occludable);
    }

    /// A struct without the fields reads every number as 0 (the defaults pushed at 0x007C2288-0x007C2384: FLDZ for the
    /// floats, 0 for the ints), Occludable false over the constructor's 1, and the Sound string empty (0x007C2226): no
    /// event, nothing present.
    #[test]
    fn a_struct_without_the_fields_reads_them_as_zero() {
        let s = AreaSound::from_raw(
            String::new(),
            String::new(),
            &dl_sound_object {
                active: 1,
                ..Default::default()
            },
        );
        assert!(s.event.is_empty());
        assert_eq!((s.volume, s.pitch, s.max_distance_mult), (0.0, 0.0, 0.0));
        assert_eq!((s.cone_inside, s.cone_outside, s.cone_volume), (0.0, 0.0, 0.0));
        assert_eq!((s.fade_in_ms, s.fade_out_ms, s.priority), (0, 0, 0));
        assert_eq!(s.present, 0);
        assert!(!s.occludable);
    }

    /// An area's sound object takes the id its SoundList entry carries (`CCArea::ReadSoundList` 0x0067DA40 passes `ObjectId` to the
    /// object's constructor), so a new game's objects keep their ids; an entry without one (core's -1) has none to give.
    #[test]
    fn a_sound_object_keeps_the_id_its_entry_carries() {
        assert_eq!(AreaSound::id_of(7), 7);
        assert_eq!(AreaSound::id_of(-1), 0);
    }
}
