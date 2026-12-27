use super::{Cursor, MAX_DEPTH, VERSION_ENVELOPE_UNKNOWN2, VERSION_EVENT_GUID, VERSION_EVENT_UNKNOWN24};
use crate::bytes::ReadError;

/// An event's type word for an event with layers, parameters and user properties.
pub(super) const COMPLEX_EVENT: u32 = 8;
/// An event's type word for an event of one sound: one instance and nothing else.
pub(super) const SIMPLE_EVENT: u32 = 16;

/// An instance's size in the file, by which a layer's instance count is checked against what is left.
const INSTANCE_SIZE: usize = 58;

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
    /// What the curve drives (bitflags in `fmod_event.dll` 0x10017AE4..0x10017C0E & 0x100142A6..0x100147F2):
    /// bit 0x04 is active; 0x0008 Volume (`0x000C` 3-D rolloff), 0x0010 Pitch (`0x0014`), 0x0020 Pan,
    /// 0x0040 Time offset (`0x0044`), 0x0080 Surround pan (`0x0084`), 0x0100 3D Speaker spread (`0x0104`),
    /// 0x0200 Reverb Level (`0x0204`), 0x0400 3D Pan Level (`0x0404`), 0x0800 Reverb Balance,
    /// 0x1000 Spawn Intensity (`0x1004`), and 0x2000 Occlusion (`0x2004`).
    pub flags: u32,
    /// 0 in every project of the game; absent below `0x00390000` (`fmod_event.dll` `0x10017c80`), and 0 read from one.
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

/// An event's parameter. A name that starts with `#` carries one of the game's own orders (paragon-audio's ducking
/// reads them).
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
    /// Zeros below `0x003A0000` (`fmod_event.dll` `0x1000c0cf`).
    pub guid: [u8; 16],
    /// Linear.
    pub volume: f32,
    /// Raw FMOD pitch units (`FMOD_EVENT_PITCHUNITS_RAW`: `1.0 = 4.0` octaves; `fmod_event.dll` `0x1000f850`,
    /// `0x10011b7f..0x10011bad`; `CContent_FMOD::ApplyVolumeAndPitch` `0x005C3D10`).
    pub pitch: f32,
    pub pitch_randomization: f32,
    pub volume_randomization: f32,
    /// FMOD_EVENTPROPERTY_PRIORITY (11, fmod_event.dll 0x1000FAA6), lower numbers first.
    /// The shipped VOnarration uses 0 and ambient loops reach 230.
    pub priority: u32,
    /// 1 mostly.
    pub max_playbacks: u32,
    /// 10000 in every event of the game; absent below `0x00380000` (`fmod_event.dll` `0x1000c27f`), where FMOD
    /// initializes it to `0x2710` (`10000`, `0x1000c2b3`).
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
    /// The category path stored in the FEV file (e.g. `"vfxambient/vfxamb_combat"`). Call [`Self::category_name`]
    /// for the leaf name returned by FMOD's `EventCategory::getInfo`.
    pub category: String,
}

impl Event {
    /// The user property of that name.
    pub fn property(&self, name: &str) -> Option<&Property> {
        self.properties.iter().find(|p| p.name == name)
    }

    /// Leaf category name returned by FMOD's `EventCategory::getInfo` (`CContent_FMOD::LoadEvent` `0x005C3390`,
    /// `DAODecomp/src/Audio/CContent_FMOD.cpp:2647`): strips any parent path prefix (`parent/child` -> `child`).
    pub fn category_name(&self) -> &str {
        self.category.rsplit('/').next().unwrap_or(&self.category)
    }
}

/// An event group: a folder of events, and of groups, in a path.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub name: String,
    pub properties: Vec<Property>,
    pub groups: Vec<Self>,
    pub events: Vec<Event>,
}

fn read_properties(input: &mut Cursor<'_>) -> Result<Vec<Property>, ReadError> {
    input.list(12, "a user property count", |input| {
        let name = input.string("a user property's name")?;
        let at = input.position();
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

fn read_envelope(input: &mut Cursor<'_>, version: u32) -> Result<Envelope, ReadError> {
    Ok(Envelope {
        parameter: input.i32("an envelope's parameter")?,
        dsp: input.string("an envelope's effect name")?,
        unknown1: input.u32("an envelope's unknown word")?,
        flags: input.u32("an envelope's flags")?,
        unknown2: if version >= VERSION_ENVELOPE_UNKNOWN2 {
            input.u32("an envelope's unknown word")?
        } else {
            0
        },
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

fn read_layer(input: &mut Cursor<'_>, version: u32) -> Result<Layer, ReadError> {
    let flags = input.u16("a layer's flags")?;
    let priority = input.i16("a layer's priority")?;
    let parameter = input.i16("a layer's parameter")?;
    let at = input.position();
    let instances = usize::from(input.u16("a layer's instance count")?);
    let envelopes = usize::from(input.u16("a layer's envelope count")?);
    if instances > input.remaining() / INSTANCE_SIZE {
        return Err(ReadError {
            at,
            what: "a layer's instance count",
        });
    }
    let instances = (0..instances).map(|_| read_instance(input)).collect::<Result<_, _>>()?;
    let envelopes = (0..envelopes)
        .map(|_| read_envelope(input, version))
        .collect::<Result<_, _>>()?;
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

fn read_event(input: &mut Cursor<'_>, version: u32) -> Result<Event, ReadError> {
    let type_at = input.position();
    let kind = input.u32("an event's type")?;
    let name = input.string("an event's name")?;
    let mut guid = [0; 16];
    if version >= VERSION_EVENT_GUID {
        guid.copy_from_slice(input.take(16, "an event's GUID")?);
    }
    let what = "an event's fixed properties";
    let volume = input.f32(what)?;
    let pitch = input.f32(what)?;
    let pitch_randomization = input.f32(what)?;
    let volume_randomization = input.f32(what)?;
    let priority = input.u32(what)?;
    let max_playbacks = input.u32(what)?;
    let unknown24 = if version >= VERSION_EVENT_UNKNOWN24 {
        input.u32(what)?
    } else {
        10000
    };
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
    let layers_at = input.position();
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
            let layers = (0..layer_count)
                .map(|_| read_layer(input, version))
                .collect::<Result<_, _>>()?;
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
        priority,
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

pub(super) fn read_group(input: &mut Cursor<'_>, version: u32, depth: usize) -> Result<Group, ReadError> {
    let name = input.string("a group's name")?;
    let properties = read_properties(input)?;
    let at = input.position();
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
        .map(|_| read_group(input, version, depth + 1))
        .collect::<Result<_, _>>()?;
    let events = (0..events)
        .map(|_| read_event(input, version))
        .collect::<Result<_, _>>()?;
    Ok(Group {
        name,
        properties,
        groups,
        events,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event_with_category(category: &str) -> Event {
        Event {
            simple: true,
            name: "test".into(),
            guid: [0; 16],
            volume: 1.0,
            pitch: 0.0,
            pitch_randomization: 0.0,
            volume_randomization: 0.0,
            priority: 128,
            max_playbacks: 1,
            unknown24: 10000,
            mode: 0,
            min_distance: 1.0,
            max_distance: 10.0,
            flags2: 0,
            speakers: [1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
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
            parameters: Vec::new(),
            properties: Vec::new(),
            unknown_tail: 1,
            category: category.into(),
        }
    }

    /// `CContent_FMOD::LoadEvent` (`0x005C3390`, `DAODecomp/src/Audio/CContent_FMOD.cpp:2647`):
    /// `EventCategory::getInfo` returns the leaf category name, stripping any FEV parent path prefix.
    #[test]
    fn category_name_returns_leaf_for_child_category_paths() {
        assert_eq!(
            event_with_category("vfxambient/vfxamb_combat").category_name(),
            "vfxamb_combat"
        );
        assert_eq!(
            event_with_category("dog_main/dog_ambient").category_name(),
            "dog_ambient"
        );
        assert_eq!(
            event_with_category("CRambient_ss/rat_ambient").category_name(),
            "rat_ambient"
        );
        assert_eq!(event_with_category("ambient").category_name(), "ambient");
        assert_eq!(event_with_category("").category_name(), "");
    }
}
