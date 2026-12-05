//! An FMOD Designer event project (`.fev`), read whole from its bytes: the wave banks it plays from, the category tree,
//! the event groups and their events with every fixed property, layer, parameter, envelope and user property, the sound
//! definitions with their templates and entries, and (in `master_reverb.fev`) the reverb presets.
//!
//! The format is FEV1, version 0x003A0000, FMOD Designer 4.x's. No specification exists. The layout here is the one
//! DAOLib's reader worked out from the bytes of the install's 9,020 projects, every one read to its end (DAOLib
//! `src/dao/core/Fev.cpp` and `dev/AUDIO.md`, "Projects"; xoreos' `fmodeventfile.cpp` has the header, the banks, the
//! categories, the groups and an event's fixed properties, and stops at the layers). What is not understood is kept as
//! the file has it, in fields named `unknown*`.
//!
//! Every number is little-endian. A string is a `u32` length that counts its NUL, then that many bytes; the text ends
//! at the first NUL. Where the file puts what:
//!
//! | Part | Layout |
//! |---|---|
//! | header | `FEV1`, `u32` version, two unknown `u32`, the project's name |
//! | banks | `u32` count, then each: `u32` flags, `u32` unknown, name |
//! | categories | one root (`master`): name, `f32` volume, `f32` pitch, two unknown `u32`, `u32` child count, the children |
//! | groups | `u32` count, then each: name, user properties, `u32` subgroup count, `u32` event count, the subgroups, the events |
//! | templates | `u32` count, then each 60 bytes (see [`Template`]) |
//! | definitions | `u32` count, then each: name, `u32` template index, `u32` entry count, the entries |
//! | reverbs | `u32` count (0 in all but `master_reverb.fev`), then each: name, 14 values, 76 unknown bytes |
//! | trailer | what is left: 8 bytes in 9,019 of the 9,020 projects |
//!
//! An event is `u32` type (8 complex, 16 simple), name, a 16-byte GUID, the fixed properties ([`Event`]'s fields in
//! file order from `volume` to `position_randomization`, 132 bytes), a `u32` layer count, and then by type: a complex
//! event's layers, `u32` parameter count and parameters, and user properties; a simple event's one instance (its layer
//! count is 1 and it has no layer header, no parameters and no user properties). Both end with a `u32` and the name of
//! the category the event is mixed under.

use crate::bytes::{self, ReadError};

/// The version every project of the game has; another is refused.
pub const VERSION: u32 = 0x003A_0000;

/// An event's type word for an event with layers, parameters and user properties.
const COMPLEX_EVENT: u32 = 8;
/// An event's type word for an event of one sound: one instance and nothing else.
const SIMPLE_EVENT: u32 = 16;

/// How deep categories and groups may nest. The game's nest a few deep; a file that goes deeper than this is not one,
/// and the reader stops instead of following it down the stack.
const MAX_DEPTH: usize = 64;

/// An instance's size in the file, by which a layer's instance count is checked against what is left.
const INSTANCE_SIZE: usize = 58;

/// A wave bank the project's sound definitions name.
#[derive(Clone, Debug, PartialEq)]
pub struct Bank {
    /// 0x80 stream from disk, 0x200 load into memory.
    pub flags: u32,
    /// 1, 2 or 4.
    pub unknown: u32,
    /// The `.fsb` without its extension.
    pub name: String,
}

/// A node of the category tree: a bus whose volume the events in it are mixed under.
#[derive(Clone, Debug, PartialEq)]
pub struct Category {
    pub name: String,
    /// Linear.
    pub volume: f32,
    pub pitch: f32,
    pub unknown: [u32; 2],
    pub children: Vec<Category>,
}

impl Category {
    /// The node of that name in this subtree, this one included.
    pub fn find(&self, name: &str) -> Option<&Category> {
        if self.name == name {
            return Some(self);
        }
        self.children.iter().find_map(|child| child.find(name))
    }
}

/// A user property's value, of the three types the file has (type word 0, 1 and 2).
#[derive(Clone, Debug, PartialEq)]
pub enum PropertyValue {
    Integer(i32),
    Float(f32),
    Text(String),
}

/// A user property of a group or an event.
#[derive(Clone, Debug, PartialEq)]
pub struct Property {
    pub name: String,
    pub value: PropertyValue,
}

/// A sound definition played in a layer, from where of the controlling parameter's range to where.
#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    /// An index into [`Project::definitions`].
    pub definition: u16,
    /// Fractions of the parameter's range: the instance plays from `min + start * (max - min)` for `length` of it.
    pub start: f32,
    pub length: f32,
    /// 0 or 1.
    pub loop_mode: u32,
    /// 0, 1 or 2: the loop behaviour by its values (one shot, loop and cut off, loop and play to the end).
    pub unknown1: u32,
    /// -1 for no limit.
    pub loop_count: i32,
    pub unknown2: [u32; 4],
    /// 1, -1, -1.
    pub unknown3: [f32; 3],
    pub fade_in_curve: u32,
    pub fade_out_curve: u32,
}

/// A point of an envelope.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnvelopePoint {
    /// Where along the parameter, as a fraction of its range (0 to 1 in every shipped envelope).
    pub x: f32,
    pub y: f32,
    /// The shape of the curve to the next point: 1 a straight line (202,246 of the install's 204,102 points); 2, 4 and
    /// 8 are not understood.
    pub curve: u32,
}

/// A curve over a parameter that drives a DSP effect, or the layer's volume or pitch when it names none.
#[derive(Clone, Debug, PartialEq)]
pub struct Envelope {
    /// An index into the event's parameters as the file has it; negative for none ([`Envelope::parameter_index`]).
    pub parameter: i32,
    /// `""`, `"FMOD Lowpass Simple"`, `"FMOD Echo"`.
    pub dsp: String,
    pub unknown1: u32,
    /// What the curve drives: 0x204 the layer's volume and 0xC a 3-D rolloff by what the shipped events use them for;
    /// 0x104, 0x14, 0x2004, 0x84, 0x44 and 0x404 are not understood.
    pub flags: u32,
    pub unknown2: u32,
    pub points: Vec<EnvelopePoint>,
    pub unknown3: [u32; 2],
}

impl Envelope {
    /// The parameter the curve runs over, as an index into the event's parameters; none for a negative word.
    pub fn parameter_index(&self) -> Option<usize> {
        usize::try_from(self.parameter).ok()
    }
}

/// A layer of a complex event: sounds laid along a parameter, and the envelopes over it.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub flags: u16,
    pub priority: i16,
    /// The controlling parameter as the file has it, an index into the event's; negative for none
    /// ([`Layer::parameter_index`]).
    pub parameter: i16,
    pub instances: Vec<Instance>,
    pub envelopes: Vec<Envelope>,
}

impl Layer {
    /// The controlling parameter as an index into the event's parameters; none for a negative word.
    pub fn parameter_index(&self) -> Option<usize> {
        usize::try_from(self.parameter).ok()
    }
}

/// An event's parameter. A name that starts with `#` carries one of the game's own orders: see [`directive_of`].
#[derive(Clone, Debug, PartialEq)]
pub struct Parameter {
    pub name: String,
    /// How fast it moves by itself: the share of its range it covers in a second; 0 for one only the game moves.
    pub velocity: f32,
    pub min: f32,
    pub max: f32,
    /// 3 on an event's first parameter and 2 on the rest; bit 8 on the 401 parameters that start again at their
    /// range's end (each of which has a velocity).
    pub flags: u32,
    /// How fast it goes to a value set on it, in the velocity's measure; 0 for at once.
    pub seek_speed: f32,
    pub unknown: [u32; 2],
}

/// An event: something the game starts by its path.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// Type 16: one instance, and no layer header, parameters or user properties. Otherwise type 8.
    pub simple: bool,
    pub name: String,
    pub guid: [u8; 16],
    /// Linear.
    pub volume: f32,
    /// Octaves.
    pub pitch: f32,
    pub pitch_randomization: f32,
    pub volume_randomization: f32,
    /// 41 in nearly every event; 128, 20 or 0 in some.
    pub unknown16: u32,
    /// 1 mostly.
    pub max_playbacks: u32,
    /// 10000.
    pub unknown24: u32,
    /// FMOD_MODE bits; 0x00180008 on every music event.
    pub mode: u32,
    /// 3-D, metres.
    pub min_distance: f32,
    pub max_distance: f32,
    /// 0x00080000 on every simple event and the ducking events, 0 on looping music.
    pub flags2: u32,
    /// Left, right, centre, LFE, left rear, right rear, left side, right side.
    pub speakers: [f32; 8],
    /// Degrees.
    pub cone_inside: f32,
    pub cone_outside: f32,
    pub cone_outside_volume: f32,
    pub max_playbacks_behaviour: u32,
    pub doppler: f32,
    pub reverb_dry: f32,
    pub reverb_wet: f32,
    pub spread: f32,
    pub fade_in_ms: u32,
    pub fade_out_ms: u32,
    pub spawn_intensity: f32,
    pub spawn_intensity_randomization: f32,
    /// 3-D.
    pub pan_level: f32,
    pub position_randomization: u32,
    /// A simple event has one, with one instance and no controlling parameter.
    pub layers: Vec<Layer>,
    pub parameters: Vec<Parameter>,
    pub properties: Vec<Property>,
    /// 1.
    pub unknown_tail: u32,
    /// The category it is mixed under, by name.
    pub category: String,
}

impl Event {
    /// The user property of that name.
    pub fn property(&self, name: &str) -> Option<&Property> {
        self.properties.iter().find(|p| p.name == name)
    }
}

/// An event group: a folder of events, and of groups, in a path.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub name: String,
    pub properties: Vec<Property>,
    pub groups: Vec<Group>,
    pub events: Vec<Event>,
}

/// A set of sound-definition properties, which definitions name by index (xoreos' layout, which the bytes agree with).
#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    /// 0 sequential, 1 random, 2 random no repeat, 3 sequential no repeat, 4 shuffle, 5 programmer.
    pub play_mode: u32,
    /// Milliseconds: a one-shot definition repeats at random between the two.
    pub spawn_min: u32,
    pub spawn_max: u32,
    pub max_spawned: u32,
    pub volume: f32,
    pub unknown1: [u32; 3],
    pub volume_randomization: f32,
    pub pitch: f32,
    pub unknown2: [u32; 3],
    pub pitch_randomization: f32,
    /// 3-D.
    pub position_randomization: f32,
}

/// What a sound definition's entry plays (entry type 0, 1 and 2).
#[derive(Clone, Debug, PartialEq)]
pub enum Sound {
    /// A wave of a bank.
    Wave {
        /// `"ingame_music/DA_m_fade_a1.wav"`.
        file: String,
        /// The bank's name, one of [`Project::banks`].
        bank: String,
        /// The sample's index in the bank's `.fsb`.
        sample_index: u32,
        length_ms: u32,
    },
    Oscillator {
        /// The shape.
        oscillator: u32,
        frequency: f32,
    },
    Silence,
}

/// A sound definition's entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub weight: u32,
    pub sound: Sound,
}

/// A sound definition: the sounds an instance picks from, by its template's play mode.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundDefinition {
    /// `"/music_ingame/DA_music_fade_a"`.
    pub name: String,
    /// An index into [`Project::templates`].
    pub template: u32,
    pub entries: Vec<Entry>,
}

/// A reverb preset of `master_reverb.fev`, in xoreos' layout, which the bytes agree with: levels in millibels, times in
/// seconds, diffusion and density in percent, references in Hz.
#[derive(Clone, Debug, PartialEq)]
pub struct Reverb {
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
    /// The 76 bytes after the fourteen values.
    pub unknown: [u32; 19],
}

/// An event with its path.
#[derive(Clone, Debug, PartialEq)]
pub struct EventPath<'a> {
    /// `"bhm100_jowan/VO/36641_m"`: the project's name, the groups from the top, the event's name.
    pub path: String,
    pub event: &'a Event,
}

/// An event project.
#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    /// [`VERSION`].
    pub version: u32,
    pub unknown: [u32; 2],
    pub name: String,
    pub banks: Vec<Bank>,
    /// The root of the category tree, `master`.
    pub categories: Category,
    pub groups: Vec<Group>,
    pub templates: Vec<Template>,
    pub definitions: Vec<SoundDefinition>,
    pub reverbs: Vec<Reverb>,
    /// What follows the reverbs.
    pub trailer: Vec<u8>,
}

impl Project {
    /// A project out of a `.fev`'s bytes. Refused: bytes that do not start with `FEV1`, a version other than
    /// [`VERSION`], and a file cut short or whose counts ask for more than it holds.
    pub fn parse(bytes: &[u8]) -> Result<Self, ReadError> {
        let mut input = Cursor { bytes, at: 0 };
        if bytes::slice(bytes, 0, 4, "the FEV1 magic")? != b"FEV1" {
            return Err(ReadError {
                at: 0,
                what: "the FEV1 magic",
            });
        }
        input.at = 4;
        let version = input.u32("the version")?;
        if version != VERSION {
            return Err(ReadError {
                at: 4,
                what: "an FEV1 version this reads (0x003A0000)",
            });
        }
        let unknown = input.u32s("the header's unknown words")?;
        let name = input.string("the project's name")?;
        let banks = input.list(12, "the bank count", |input| {
            Ok(Bank {
                flags: input.u32("a bank's flags")?,
                unknown: input.u32("a bank's unknown word")?,
                name: input.string("a bank's name")?,
            })
        })?;
        let categories = read_category(&mut input, 0)?;
        let groups = input.list(12, "the group count", |input| read_group(input, 0))?;
        let templates = input.list(60, "the template count", read_template)?;
        let definitions = input.list(12, "the sound definition count", read_definition)?;
        let reverbs = input.list(4 + 56 + 76, "the reverb count", read_reverb)?;
        let trailer = bytes.get(input.at..).unwrap_or_default().to_vec();
        Ok(Self {
            version,
            unknown,
            name,
            banks,
            categories,
            groups,
            templates,
            definitions,
            reverbs,
            trailer,
        })
    }

    /// Every event with its path, in file order: the top groups in turn, a group's subgroups before its own events.
    pub fn events(&self) -> Vec<EventPath<'_>> {
        let mut out = Vec::new();
        for group in &self.groups {
            collect_events(group, &self.name, &mut out);
        }
        out
    }

    /// The event at that path, compared as written.
    pub fn event(&self, path: &str) -> Option<&Event> {
        self.events().into_iter().find(|e| e.path == path).map(|e| e.event)
    }

    /// The sound definition of that name.
    pub fn definition(&self, name: &str) -> Option<&SoundDefinition> {
        self.definitions.iter().find(|d| d.name == name)
    }
}

fn collect_events<'a>(group: &'a Group, parent: &str, out: &mut Vec<EventPath<'a>>) {
    let path = format!("{parent}/{}", group.name);
    for sub in &group.groups {
        collect_events(sub, &path, out);
    }
    for event in &group.events {
        out.push(EventPath {
            path: format!("{path}/{}", event.name),
            event,
        });
    }
}

/// An order to the game that a parameter's name carries: `#duck:ambient,1000,66,2000,-4` is kind `duck` and the fields
/// `ambient` to `-4`. The kinds in use are `duck`, `pause` and `music`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Directive {
    pub kind: String,
    pub fields: Vec<String>,
}

/// The order a parameter's name carries: a name that starts with `#` and has a `:`, the kind between them and the
/// fields after, cut at commas, each trimmed of spaces and tabs. A name with nothing after the colon has one empty
/// field.
pub fn directive_of(parameter_name: &str) -> Option<Directive> {
    let (kind, rest) = parameter_name.strip_prefix('#')?.split_once(':')?;
    let trim = |text: &str| text.trim_matches([' ', '\t']).to_owned();
    Some(Directive {
        kind: trim(kind),
        fields: rest.split(',').map(trim).collect(),
    })
}

/// A place in the file, moved on by each read.
struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.at)
    }

    fn u16(&mut self, what: &'static str) -> Result<u16, ReadError> {
        let value = bytes::u16_at(self.bytes, self.at, what)?;
        self.at += 2;
        Ok(value)
    }

    fn i16(&mut self, what: &'static str) -> Result<i16, ReadError> {
        let value = bytes::i16_at(self.bytes, self.at, what)?;
        self.at += 2;
        Ok(value)
    }

    fn u32(&mut self, what: &'static str) -> Result<u32, ReadError> {
        let value = bytes::u32_at(self.bytes, self.at, what)?;
        self.at += 4;
        Ok(value)
    }

    fn i32(&mut self, what: &'static str) -> Result<i32, ReadError> {
        let value = bytes::i32_at(self.bytes, self.at, what)?;
        self.at += 4;
        Ok(value)
    }

    fn f32(&mut self, what: &'static str) -> Result<f32, ReadError> {
        let value = bytes::f32_at(self.bytes, self.at, what)?;
        self.at += 4;
        Ok(value)
    }

    fn u32s<const N: usize>(&mut self, what: &'static str) -> Result<[u32; N], ReadError> {
        let mut out = [0; N];
        for value in &mut out {
            *value = self.u32(what)?;
        }
        Ok(out)
    }

    fn f32s<const N: usize>(&mut self, what: &'static str) -> Result<[f32; N], ReadError> {
        let mut out = [0.0; N];
        for value in &mut out {
            *value = self.f32(what)?;
        }
        Ok(out)
    }

    /// A count of things each at least `each` bytes long, which what is left of the file must be able to hold: a count
    /// a damaged file gives is refused before anything is allocated for it.
    fn count(&mut self, each: usize, what: &'static str) -> Result<usize, ReadError> {
        let at = self.at;
        let count = self.u32(what)? as usize;
        if count > self.remaining() / each {
            return Err(ReadError { at, what });
        }
        Ok(count)
    }

    /// A counted list: the count ([`Cursor::count`]), then that many of what `read` reads.
    fn list<T>(
        &mut self,
        each: usize,
        what: &'static str,
        mut read: impl FnMut(&mut Self) -> Result<T, ReadError>,
    ) -> Result<Vec<T>, ReadError> {
        let count = self.count(each, what)?;
        (0..count).map(|_| read(&mut *self)).collect()
    }

    /// A string: a length that counts the NUL, then the bytes, the text ending at the first NUL. Bytes that are not
    /// UTF-8 (none in the game's projects, whose names are ASCII) become U+FFFD.
    fn string(&mut self, what: &'static str) -> Result<String, ReadError> {
        let length = self.count(1, what)?;
        let raw = bytes::slice(self.bytes, self.at, length, what)?;
        self.at += length;
        let text = raw.split(|&b| b == 0).next().unwrap_or_default();
        Ok(String::from_utf8_lossy(text).into_owned())
    }
}

fn read_category(input: &mut Cursor<'_>, depth: usize) -> Result<Category, ReadError> {
    let name = input.string("a category's name")?;
    let volume = input.f32("a category's volume")?;
    let pitch = input.f32("a category's pitch")?;
    let unknown = input.u32s("a category's unknown words")?;
    let at = input.at;
    let children = input.count(24, "a category's child count")?;
    if depth > MAX_DEPTH {
        return Err(ReadError {
            at,
            what: "categories nested no deeper than 64",
        });
    }
    let children = (0..children)
        .map(|_| read_category(input, depth + 1))
        .collect::<Result<_, _>>()?;
    Ok(Category {
        name,
        volume,
        pitch,
        unknown,
        children,
    })
}

fn read_properties(input: &mut Cursor<'_>) -> Result<Vec<Property>, ReadError> {
    input.list(12, "a user property count", |input| {
        let name = input.string("a user property's name")?;
        let at = input.at;
        let value = match input.u32("a user property's type")? {
            0 => PropertyValue::Integer(input.i32("a user property's integer")?),
            1 => PropertyValue::Float(input.f32("a user property's float")?),
            2 => PropertyValue::Text(input.string("a user property's text")?),
            _ => {
                return Err(ReadError {
                    at,
                    what: "a user property's type (0, 1 or 2)",
                });
            }
        };
        Ok(Property { name, value })
    })
}

fn read_instance(input: &mut Cursor<'_>) -> Result<Instance, ReadError> {
    Ok(Instance {
        definition: input.u16("an instance's sound definition")?,
        start: input.f32("an instance's start")?,
        length: input.f32("an instance's length")?,
        loop_mode: input.u32("an instance's loop mode")?,
        unknown1: input.u32("an instance's unknown word")?,
        loop_count: input.i32("an instance's loop count")?,
        unknown2: input.u32s("an instance's unknown words")?,
        unknown3: input.f32s("an instance's unknown floats")?,
        fade_in_curve: input.u32("an instance's fade-in curve")?,
        fade_out_curve: input.u32("an instance's fade-out curve")?,
    })
}

fn read_envelope(input: &mut Cursor<'_>) -> Result<Envelope, ReadError> {
    Ok(Envelope {
        parameter: input.i32("an envelope's parameter")?,
        dsp: input.string("an envelope's effect name")?,
        unknown1: input.u32("an envelope's unknown word")?,
        flags: input.u32("an envelope's flags")?,
        unknown2: input.u32("an envelope's unknown word")?,
        points: input.list(12, "an envelope's point count", |input| {
            Ok(EnvelopePoint {
                x: input.f32("an envelope point's x")?,
                y: input.f32("an envelope point's y")?,
                curve: input.u32("an envelope point's curve")?,
            })
        })?,
        unknown3: input.u32s("an envelope's unknown words")?,
    })
}

fn read_layer(input: &mut Cursor<'_>) -> Result<Layer, ReadError> {
    let flags = input.u16("a layer's flags")?;
    let priority = input.i16("a layer's priority")?;
    let parameter = input.i16("a layer's parameter")?;
    let at = input.at;
    let instances = usize::from(input.u16("a layer's instance count")?);
    let envelopes = usize::from(input.u16("a layer's envelope count")?);
    if instances > input.remaining() / INSTANCE_SIZE {
        return Err(ReadError {
            at,
            what: "a layer's instance count",
        });
    }
    let instances = (0..instances).map(|_| read_instance(input)).collect::<Result<_, _>>()?;
    let envelopes = (0..envelopes).map(|_| read_envelope(input)).collect::<Result<_, _>>()?;
    Ok(Layer {
        flags,
        priority,
        parameter,
        instances,
        envelopes,
    })
}

fn read_parameter(input: &mut Cursor<'_>) -> Result<Parameter, ReadError> {
    Ok(Parameter {
        name: input.string("a parameter's name")?,
        velocity: input.f32("a parameter's velocity")?,
        min: input.f32("a parameter's least")?,
        max: input.f32("a parameter's most")?,
        flags: input.u32("a parameter's flags")?,
        seek_speed: input.f32("a parameter's seek speed")?,
        unknown: input.u32s("a parameter's unknown words")?,
    })
}

fn read_event(input: &mut Cursor<'_>) -> Result<Event, ReadError> {
    let type_at = input.at;
    let kind = input.u32("an event's type")?;
    let name = input.string("an event's name")?;
    let mut guid = [0; 16];
    guid.copy_from_slice(bytes::slice(input.bytes, input.at, 16, "an event's GUID")?);
    input.at += 16;
    let what = "an event's fixed properties";
    let volume = input.f32(what)?;
    let pitch = input.f32(what)?;
    let pitch_randomization = input.f32(what)?;
    let volume_randomization = input.f32(what)?;
    let unknown16 = input.u32(what)?;
    let max_playbacks = input.u32(what)?;
    let unknown24 = input.u32(what)?;
    let mode = input.u32(what)?;
    let min_distance = input.f32(what)?;
    let max_distance = input.f32(what)?;
    let flags2 = input.u32(what)?;
    let speakers = input.f32s(what)?;
    let cone_inside = input.f32(what)?;
    let cone_outside = input.f32(what)?;
    let cone_outside_volume = input.f32(what)?;
    let max_playbacks_behaviour = input.u32(what)?;
    let doppler = input.f32(what)?;
    let reverb_dry = input.f32(what)?;
    let reverb_wet = input.f32(what)?;
    let spread = input.f32(what)?;
    let fade_in_ms = input.u32(what)?;
    let fade_out_ms = input.u32(what)?;
    let spawn_intensity = input.f32(what)?;
    let spawn_intensity_randomization = input.f32(what)?;
    let pan_level = input.f32(what)?;
    let position_randomization = input.u32(what)?;
    let layers_at = input.at;
    let layer_count = input.u32("an event's layer count")? as usize;
    let (simple, layers, parameters, properties) = match kind {
        COMPLEX_EVENT => {
            // A layer's header alone is 10 bytes.
            if layer_count > input.remaining() / 10 {
                return Err(ReadError {
                    at: layers_at,
                    what: "an event's layer count",
                });
            }
            let layers = (0..layer_count).map(|_| read_layer(input)).collect::<Result<_, _>>()?;
            let parameters = input.list(32, "an event's parameter count", read_parameter)?;
            (false, layers, parameters, read_properties(input)?)
        }
        SIMPLE_EVENT if layer_count == 1 => {
            let layer = Layer {
                flags: 0,
                priority: 0,
                parameter: -1,
                instances: vec![read_instance(input)?],
                envelopes: Vec::new(),
            };
            (true, vec![layer], Vec::new(), Vec::new())
        }
        SIMPLE_EVENT => {
            return Err(ReadError {
                at: layers_at,
                what: "a simple event's layer count (1)",
            });
        }
        _ => {
            return Err(ReadError {
                at: type_at,
                what: "an event's type (8 or 16)",
            });
        }
    };
    Ok(Event {
        simple,
        name,
        guid,
        volume,
        pitch,
        pitch_randomization,
        volume_randomization,
        unknown16,
        max_playbacks,
        unknown24,
        mode,
        min_distance,
        max_distance,
        flags2,
        speakers,
        cone_inside,
        cone_outside,
        cone_outside_volume,
        max_playbacks_behaviour,
        doppler,
        reverb_dry,
        reverb_wet,
        spread,
        fade_in_ms,
        fade_out_ms,
        spawn_intensity,
        spawn_intensity_randomization,
        pan_level,
        position_randomization,
        layers,
        parameters,
        properties,
        unknown_tail: input.u32("an event's last word")?,
        category: input.string("an event's category")?,
    })
}

fn read_group(input: &mut Cursor<'_>, depth: usize) -> Result<Group, ReadError> {
    let name = input.string("a group's name")?;
    let properties = read_properties(input)?;
    let at = input.at;
    let subgroups = input.u32("a group's subgroup count")? as usize;
    let events = input.u32("a group's event count")? as usize;
    // Each of them is more than a byte, so together they cannot outnumber the bytes left.
    if depth > MAX_DEPTH || subgroups.saturating_add(events) > input.remaining() {
        return Err(ReadError {
            at,
            what: "a group's counts",
        });
    }
    let groups = (0..subgroups)
        .map(|_| read_group(input, depth + 1))
        .collect::<Result<_, _>>()?;
    let events = (0..events).map(|_| read_event(input)).collect::<Result<_, _>>()?;
    Ok(Group {
        name,
        properties,
        groups,
        events,
    })
}

fn read_template(input: &mut Cursor<'_>) -> Result<Template, ReadError> {
    let what = "a sound definition template";
    Ok(Template {
        play_mode: input.u32(what)?,
        spawn_min: input.u32(what)?,
        spawn_max: input.u32(what)?,
        max_spawned: input.u32(what)?,
        volume: input.f32(what)?,
        unknown1: input.u32s(what)?,
        volume_randomization: input.f32(what)?,
        pitch: input.f32(what)?,
        unknown2: input.u32s(what)?,
        pitch_randomization: input.f32(what)?,
        position_randomization: input.f32(what)?,
    })
}

fn read_definition(input: &mut Cursor<'_>) -> Result<SoundDefinition, ReadError> {
    Ok(SoundDefinition {
        name: input.string("a sound definition's name")?,
        template: input.u32("a sound definition's template")?,
        entries: input.list(8, "a sound definition's entry count", |input| {
            let at = input.at;
            let kind = input.u32("an entry's type")?;
            let weight = input.u32("an entry's weight")?;
            let sound = match kind {
                0 => Sound::Wave {
                    file: input.string("a wave's file")?,
                    bank: input.string("a wave's bank")?,
                    sample_index: input.u32("a wave's sample index")?,
                    length_ms: input.u32("a wave's length")?,
                },
                1 => Sound::Oscillator {
                    oscillator: input.u32("an oscillator's shape")?,
                    frequency: input.f32("an oscillator's frequency")?,
                },
                2 => Sound::Silence,
                _ => {
                    return Err(ReadError {
                        at,
                        what: "an entry's type (0, 1 or 2)",
                    });
                }
            };
            Ok(Entry { weight, sound })
        })?,
    })
}

fn read_reverb(input: &mut Cursor<'_>) -> Result<Reverb, ReadError> {
    let what = "a reverb preset";
    Ok(Reverb {
        name: input.string("a reverb preset's name")?,
        room: input.i32(what)?,
        room_hf: input.i32(what)?,
        room_rolloff: input.f32(what)?,
        decay_time: input.f32(what)?,
        decay_hf_ratio: input.f32(what)?,
        reflections: input.i32(what)?,
        reflect_delay: input.f32(what)?,
        reverb: input.i32(what)?,
        reverb_delay: input.f32(what)?,
        diffusion: input.f32(what)?,
        density: input.f32(what)?,
        hf_reference: input.f32(what)?,
        room_lf: input.i32(what)?,
        lf_reference: input.f32(what)?,
        unknown: input.u32s(what)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A project's bytes, built field by field.
    #[derive(Default)]
    struct Build(Vec<u8>);

    impl Build {
        fn u16(mut self, v: u16) -> Self {
            self.0.extend(v.to_le_bytes());
            self
        }
        fn i16(mut self, v: i16) -> Self {
            self.0.extend(v.to_le_bytes());
            self
        }
        fn u32(mut self, v: u32) -> Self {
            self.0.extend(v.to_le_bytes());
            self
        }
        fn i32(mut self, v: i32) -> Self {
            self.0.extend(v.to_le_bytes());
            self
        }
        fn f32(mut self, v: f32) -> Self {
            self.0.extend(v.to_le_bytes());
            self
        }
        fn zeros(mut self, n: usize) -> Self {
            self.0.extend(std::iter::repeat_n(0u8, n));
            self
        }
        /// A string as the file has one: its length with the NUL, the bytes, the NUL.
        fn text(mut self, s: &str) -> Self {
            self.0.extend((s.len() as u32 + 1).to_le_bytes());
            self.0.extend(s.as_bytes());
            self.0.push(0);
            self
        }
        fn raw(mut self, bytes: &[u8]) -> Self {
            self.0.extend(bytes);
            self
        }
        /// The header, one bank and the root category with no children.
        fn head(name: &str) -> Self {
            Self::default()
                .raw(b"FEV1")
                .u32(VERSION)
                .u32(20)
                .u32(21)
                .text(name)
                .u32(1) // banks
                .u32(0x80)
                .u32(2)
                .text("music_bank")
                .text("master")
                .f32(1.0)
                .f32(0.0)
                .u32(0)
                .u32(0)
                .u32(0) // children
        }
        /// An instance's 58 bytes: definition 3, from 0.25 for 0.5 of the range, looping without limit.
        fn instance(self) -> Self {
            self.u16(3)
                .f32(0.25)
                .f32(0.5)
                .u32(1)
                .u32(2)
                .i32(-1)
                .zeros(16)
                .f32(1.0)
                .f32(-1.0)
                .f32(-1.0)
                .u32(4)
                .u32(5)
        }
        /// An event up to its layer count: type, name, GUID and the 132 bytes of fixed properties, with a volume of
        /// 0.5, fades of 100 and 200 ms and 3 playbacks at most.
        fn event_head(self, kind: u32, name: &str, layers: u32) -> Self {
            self.u32(kind)
                .text(name)
                .raw(&[7; 16])
                .f32(0.5) // volume
                .zeros(12)
                .u32(41)
                .u32(3) // max playbacks
                .u32(10000)
                .u32(0x10) // mode
                .f32(1.0)
                .f32(40.0)
                .u32(0)
                .zeros(32) // speakers
                .zeros(12) // cone
                .zeros(20) // max playbacks behaviour to spread
                .u32(100)
                .u32(200)
                .zeros(16)
                .u32(layers)
        }
        /// The parts after the groups, all empty.
        fn tail(self) -> Vec<u8> {
            self.u32(0).u32(0).u32(0).raw(b"comp\0\0\0\0").0
        }
    }

    /// A project of one group "VO" (with a user property), holding a subgroup "deep" with one simple event and one
    /// complex event of its own.
    fn sample() -> Vec<u8> {
        Build::head("proj")
            .u32(1) // groups
            .text("VO")
            .u32(1) // properties
            .text("Disable2DAProbabilities")
            .u32(0)
            .i32(1)
            .u32(1) // subgroups
            .u32(1) // events
            // the subgroup
            .text("deep")
            .u32(0)
            .u32(0)
            .u32(1)
            .event_head(SIMPLE_EVENT, "one", 1)
            .instance()
            .u32(1)
            .text("VOambient")
            // the group's own event
            .event_head(COMPLEX_EVENT, "two", 1)
            .u16(9) // layer flags
            .i16(-2) // priority
            .i16(0) // parameter
            .u16(1) // instances
            .u16(1) // envelopes
            .instance()
            .i32(0) // envelope's parameter
            .text("FMOD Lowpass Simple")
            .u32(11)
            .u32(0x204)
            .u32(12)
            .u32(2) // points
            .f32(0.0)
            .f32(1.0)
            .u32(1)
            .f32(1.0)
            .f32(0.25)
            .u32(2)
            .u32(13)
            .u32(14)
            .u32(2) // parameters
            .text("time")
            .f32(0.2)
            .f32(0.0)
            .f32(5.0)
            .u32(3)
            .f32(0.5)
            .u32(15)
            .u32(16)
            .text("#music: bhm_mage_end , 1")
            .zeros(28)
            .u32(3) // properties
            .text("UseMaxPlaybacksFix")
            .u32(0)
            .i32(1)
            .text("gain")
            .u32(1)
            .f32(0.75)
            .text("note")
            .u32(2)
            .text("hello")
            .u32(1)
            .text("music")
            .tail()
    }

    /// A project shall give its name, its banks and its category tree as the file has them, and every event with the
    /// path made of the project's name, its groups from the top and its own name, a group's subgroups before the
    /// group's own events.
    #[test]
    fn a_project_gives_its_banks_categories_and_events_by_path_in_file_order() {
        let project = Project::parse(&sample()).unwrap();
        assert_eq!((project.name.as_str(), project.unknown), ("proj", [20, 21]));
        assert_eq!(
            project.banks,
            [Bank {
                flags: 0x80,
                unknown: 2,
                name: "music_bank".into()
            }]
        );
        assert_eq!(
            (project.categories.name.as_str(), project.categories.volume),
            ("master", 1.0)
        );
        assert!(project.categories.find("master").is_some() && project.categories.find("vo").is_none());
        let paths: Vec<_> = project.events().into_iter().map(|e| e.path).collect();
        assert_eq!(paths, ["proj/VO/deep/one", "proj/VO/two"]);
        assert_eq!(project.event("proj/VO/two").map(|e| e.category.as_str()), Some("music"));
        assert_eq!(project.event("proj/vo/two"), None);
        assert_eq!(project.trailer, b"comp\0\0\0\0");
    }

    /// A simple event shall be read as one layer of one instance with no controlling parameter, no parameters and no
    /// user properties; its fixed properties, its last word and its category are read as a complex event's are.
    #[test]
    fn a_simple_event_is_one_layer_of_one_instance() {
        let project = Project::parse(&sample()).unwrap();
        let one = project.event("proj/VO/deep/one").unwrap();
        assert!(one.simple);
        assert_eq!(
            (one.volume, one.max_playbacks, one.fade_in_ms, one.fade_out_ms),
            (0.5, 3, 100, 200)
        );
        assert_eq!((one.min_distance, one.max_distance, one.mode), (1.0, 40.0, 0x10));
        assert_eq!(one.guid, [7; 16]);
        assert_eq!(one.layers.len(), 1);
        assert_eq!(one.layers[0].parameter_index(), None);
        let instance = &one.layers[0].instances[0];
        assert_eq!((instance.definition, instance.start, instance.length), (3, 0.25, 0.5));
        assert_eq!((instance.loop_mode, instance.unknown1, instance.loop_count), (1, 2, -1));
        assert_eq!(
            (instance.unknown3, instance.fade_in_curve, instance.fade_out_curve),
            ([1.0, -1.0, -1.0], 4, 5)
        );
        assert!(one.parameters.is_empty() && one.properties.is_empty());
        assert_eq!((one.unknown_tail, one.category.as_str()), (1, "VOambient"));
    }

    /// A complex event's parameter shall be read whole: its name, its velocity, its range, its flags and its seek
    /// speed; and a layer's envelope whole: the parameter it runs over, the effect it drives, its flags and each
    /// point's place, value and curve shape.
    #[test]
    fn a_complex_events_parameters_and_envelopes_are_read_whole() {
        let project = Project::parse(&sample()).unwrap();
        let two = project.event("proj/VO/two").unwrap();
        assert!(!two.simple);
        let time = &two.parameters[0];
        assert_eq!(
            (time.name.as_str(), time.velocity, time.min, time.max),
            ("time", 0.2, 0.0, 5.0)
        );
        assert_eq!((time.flags, time.seek_speed, time.unknown), (3, 0.5, [15, 16]));
        let layer = &two.layers[0];
        assert_eq!((layer.flags, layer.priority, layer.parameter_index()), (9, -2, Some(0)));
        let envelope = &layer.envelopes[0];
        assert_eq!(
            (envelope.parameter_index(), envelope.dsp.as_str()),
            (Some(0), "FMOD Lowpass Simple")
        );
        assert_eq!(
            (envelope.unknown1, envelope.flags, envelope.unknown2, envelope.unknown3),
            (11, 0x204, 12, [13, 14])
        );
        assert_eq!(
            envelope.points,
            [
                EnvelopePoint {
                    x: 0.0,
                    y: 1.0,
                    curve: 1
                },
                EnvelopePoint {
                    x: 1.0,
                    y: 0.25,
                    curve: 2
                }
            ]
        );
    }

    /// A user property shall be an integer, a float or a text by its type word, on a group and on an event alike, and
    /// be found on its event by its name as written.
    #[test]
    fn a_user_property_is_an_integer_a_float_or_a_text_by_its_type() {
        let project = Project::parse(&sample()).unwrap();
        assert_eq!(
            project.groups[0].properties,
            [Property {
                name: "Disable2DAProbabilities".into(),
                value: PropertyValue::Integer(1)
            }]
        );
        let two = project.event("proj/VO/two").unwrap();
        assert_eq!(
            two.property("UseMaxPlaybacksFix").map(|p| &p.value),
            Some(&PropertyValue::Integer(1))
        );
        assert_eq!(
            two.property("gain").map(|p| &p.value),
            Some(&PropertyValue::Float(0.75))
        );
        assert_eq!(
            two.property("note").map(|p| &p.value),
            Some(&PropertyValue::Text("hello".into()))
        );
        assert_eq!(two.property("usemaxplaybacksfix"), None);
    }

    /// A sound definition shall name its template by index and hold its entries, each a wave of a bank by the sample's
    /// index there, an oscillator or a silence by its type word; and a reverb preset its name and fourteen values.
    #[test]
    fn definitions_templates_and_reverbs_follow_the_groups() {
        let bytes = Build::head("p")
            .u32(0) // groups
            .u32(1) // templates
            .u32(5)
            .u32(100)
            .u32(200)
            .u32(2)
            .f32(0.5)
            .zeros(12)
            .f32(0.1)
            .f32(-1.0)
            .zeros(12)
            .f32(0.2)
            .f32(3.0)
            .u32(1) // definitions
            .text("/vo/line")
            .u32(0)
            .u32(3)
            .u32(0)
            .u32(100)
            .text("vo/36641_m.wav")
            .text("music_bank")
            .u32(7)
            .u32(1500)
            .u32(1)
            .u32(50)
            .u32(2)
            .f32(440.0)
            .u32(2)
            .u32(25)
            .u32(1) // reverbs
            .text("DA_parking_lot")
            .i32(-1000)
            .i32(-200)
            .f32(0.0)
            .f32(1.5)
            .f32(0.8)
            .i32(-300)
            .f32(0.01)
            .i32(-400)
            .f32(0.02)
            .f32(100.0)
            .f32(90.0)
            .f32(5000.0)
            .i32(-50)
            .f32(250.0)
            .zeros(76)
            .0;
        let project = Project::parse(&bytes).unwrap();
        let template = &project.templates[0];
        assert_eq!(
            (
                template.play_mode,
                template.spawn_min,
                template.spawn_max,
                template.max_spawned
            ),
            (5, 100, 200, 2)
        );
        assert_eq!(
            (template.volume, template.volume_randomization, template.pitch),
            (0.5, 0.1, -1.0)
        );
        assert_eq!(
            (template.pitch_randomization, template.position_randomization),
            (0.2, 3.0)
        );
        let definition = project.definition("/vo/line").unwrap();
        assert_eq!(definition.template, 0);
        assert_eq!(
            definition.entries,
            [
                Entry {
                    weight: 100,
                    sound: Sound::Wave {
                        file: "vo/36641_m.wav".into(),
                        bank: "music_bank".into(),
                        sample_index: 7,
                        length_ms: 1500
                    }
                },
                Entry {
                    weight: 50,
                    sound: Sound::Oscillator {
                        oscillator: 2,
                        frequency: 440.0
                    }
                },
                Entry {
                    weight: 25,
                    sound: Sound::Silence
                },
            ]
        );
        let reverb = &project.reverbs[0];
        assert_eq!(
            (reverb.name.as_str(), reverb.room, reverb.room_hf, reverb.decay_time),
            ("DA_parking_lot", -1000, -200, 1.5)
        );
        assert_eq!(
            (reverb.reflections, reverb.reverb, reverb.room_lf, reverb.lf_reference),
            (-300, -400, -50, 250.0)
        );
        assert!(project.trailer.is_empty());
    }

    /// Bytes that are not an FEV1 project of the version the game has shall be refused, and so shall a project cut
    /// short anywhere, with an error and never a panic.
    #[test]
    fn what_is_not_a_whole_fev1_project_is_refused() {
        let whole = sample();
        assert_eq!(Project::parse(b"FEV2....").unwrap_err().at, 0);
        assert_eq!(Project::parse(b"FE").unwrap_err().what, "the FEV1 magic");
        let mut other = whole.clone();
        other[4..8].copy_from_slice(&0x0040_0000u32.to_le_bytes());
        assert_eq!(Project::parse(&other).unwrap_err().at, 4);
        // The last eight bytes are the trailer, which may be any length; every cut before them falls inside a part.
        for cut in 0..whole.len() - 8 {
            assert!(Project::parse(&whole[..cut]).is_err(), "cut at {cut}");
        }
    }

    /// A count that asks for more than the rest of the file could hold shall be refused where it is read, before
    /// anything is made for it: a bank count, a string's length, a layer's instance count, a group's counts.
    #[test]
    fn a_count_the_file_cannot_hold_is_refused() {
        let banks = Build::default()
            .raw(b"FEV1")
            .u32(VERSION)
            .u32(0)
            .u32(0)
            .text("p")
            .u32(u32::MAX)
            .zeros(64)
            .0;
        assert_eq!(Project::parse(&banks).unwrap_err().what, "the bank count");
        let name = Build::default()
            .raw(b"FEV1")
            .u32(VERSION)
            .u32(0)
            .u32(0)
            .u32(u32::MAX)
            .zeros(64)
            .0;
        assert_eq!(Project::parse(&name).unwrap_err().what, "the project's name");
        let layer = Build::head("p")
            .u32(1)
            .text("g")
            .u32(0)
            .u32(0)
            .u32(1)
            .event_head(COMPLEX_EVENT, "e", 1)
            .u16(0)
            .i16(0)
            .i16(-1)
            .u16(u16::MAX)
            .u16(0)
            .zeros(64)
            .0;
        assert_eq!(Project::parse(&layer).unwrap_err().what, "a layer's instance count");
        let group = Build::head("p")
            .u32(1)
            .text("g")
            .u32(0)
            .u32(u32::MAX)
            .u32(u32::MAX)
            .zeros(64)
            .0;
        assert_eq!(Project::parse(&group).unwrap_err().what, "a group's counts");
    }

    /// An event of a type other than 8 or 16, a simple event with a layer count other than 1, and a user property or
    /// an entry of a type other than 0, 1 or 2 shall be refused.
    #[test]
    fn an_unknown_type_word_is_refused() {
        let event = |kind, layers| {
            Build::head("p")
                .u32(1)
                .text("g")
                .u32(0)
                .u32(0)
                .u32(1)
                .event_head(kind, "e", layers)
                .zeros(128)
                .0
        };
        assert_eq!(
            Project::parse(&event(4, 1)).unwrap_err().what,
            "an event's type (8 or 16)"
        );
        assert_eq!(
            Project::parse(&event(SIMPLE_EVENT, 2)).unwrap_err().what,
            "a simple event's layer count (1)"
        );
        let property = Build::head("p").u32(1).text("g").u32(1).text("n").u32(3).zeros(64).0;
        assert_eq!(
            Project::parse(&property).unwrap_err().what,
            "a user property's type (0, 1 or 2)"
        );
        let entry = Build::head("p")
            .u32(0)
            .u32(0)
            .u32(1)
            .text("d")
            .u32(0)
            .u32(1)
            .u32(9)
            .u32(1)
            .zeros(64)
            .0;
        assert_eq!(Project::parse(&entry).unwrap_err().what, "an entry's type (0, 1 or 2)");
    }

    /// A parameter name that starts with `#` and has a colon shall be an order to the game: its kind between the two,
    /// its fields after the colon cut at commas, each trimmed of spaces and tabs; any other name is none.
    #[test]
    fn a_parameter_name_with_a_hash_and_a_colon_is_an_order() {
        assert_eq!(
            directive_of("#duck:ambient,1000,66,2000,-4"),
            Some(Directive {
                kind: "duck".into(),
                fields: ["ambient", "1000", "66", "2000", "-4"].map(String::from).to_vec()
            })
        );
        assert_eq!(
            directive_of("#music: bhm_mage_end ,\t1"),
            Some(Directive {
                kind: "music".into(),
                fields: vec!["bhm_mage_end".into(), "1".into()]
            })
        );
        assert_eq!(
            directive_of("#pause:"),
            Some(Directive {
                kind: "pause".into(),
                fields: vec![String::new()]
            })
        );
        assert_eq!(directive_of("time"), None);
        assert_eq!(directive_of("#nocolon"), None);
        assert_eq!(directive_of(""), None);
    }
}
