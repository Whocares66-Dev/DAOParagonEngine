//! The install's sound files read by paragon-formats (#565, stage 2): an FMOD event project (`.fev`) with its events
//! held by their paths, and a sample bank (`.fsb`) opened on its file, its headers read once and a sample's bytes read
//! from the file when asked (the music's bank is 310 MB).

use paragon_formats::bytes::ReadError;
use paragon_formats::{fev, fsb};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// An event of a project with its path: `bhm100_jowan/VO/36641_m`, the project's name, the groups from the top and the
/// event's own name.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectEvent {
    pub path: String,
    pub event: fev::Event,
}

/// An event project, its events listed with their paths in file order ([`fev::Project::events`]), so that one is held
/// by its index.
#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    pub project: fev::Project,
    pub events: Vec<ProjectEvent>,
}

/// What a sound definition takes where it names a template the project lacks: every value 0.
static NO_TEMPLATE: fev::Template = fev::Template {
    play_mode: 0,
    spawn_min: 0,
    spawn_max: 0,
    max_spawned: 0,
    volume: 0.0,
    unknown1: [0; 3],
    volume_randomization: 0.0,
    pitch: 0.0,
    unknown2: [0; 3],
    pitch_randomization: 0.0,
    position_randomization: 0.0,
};

impl From<fev::Project> for Project {
    fn from(project: fev::Project) -> Self {
        let events = project
            .events()
            .into_iter()
            .map(|e| ProjectEvent {
                path: e.path,
                event: e.event.clone(),
            })
            .collect();
        Self { project, events }
    }
}

impl Project {
    /// A project out of a `.fev`'s bytes ([`fev::Project::parse`]).
    pub fn parse(bytes: &[u8]) -> Result<Self, ReadError> {
        fev::Project::parse(bytes).map(Self::from)
    }

    /// The index of the event at a path, in any case of ASCII letters.
    pub fn position(&self, path: &str) -> Option<usize> {
        self.events.iter().position(|e| e.path.eq_ignore_ascii_case(path))
    }

    /// A sound definition's template, the one it names by index; every value 0 where the project has none of that
    /// index.
    pub fn template(&self, definition: &fev::SoundDefinition) -> &fev::Template {
        self.project
            .templates
            .get(definition.template as usize)
            .unwrap_or(&NO_TEMPLATE)
    }

    /// A top-level group's integer property (`CContentBank_FMOD::GetGroupProperty`: the group by name, then the
    /// property's value as [`property_word`] gives it); none where no top-level group of that name has the property, or
    /// it is a string.
    pub fn group_property(&self, group: &str, name: &str) -> Option<i32> {
        self.project
            .groups
            .iter()
            .filter(|g| g.name == group)
            .flat_map(|g| &g.properties)
            .find(|p| p.name == name)
            .and_then(|p| property_word(&p.value))
    }
}

/// A user property's value as a 32-bit word, as `CContent_FMOD::GetProperty` (slot +0x84) answers it: an integer as
/// itself, a float as its bits; none for a string.
pub fn property_word(value: &fev::PropertyValue) -> Option<i32> {
    match value {
        fev::PropertyValue::Integer(v) => Some(*v),
        fev::PropertyValue::Float(v) => Some(v.to_bits() as i32),
        fev::PropertyValue::Text(_) => None,
    }
}

/// An event's user property of that name as an integer ([`property_word`]); none where the event has none of the name.
pub fn event_property(event: &fev::Event, name: &str) -> Option<i32> {
    property_word(&event.property(name)?.value)
}

/// A sample bank opened on its file: its header and its samples' headers read, a sample's bytes read from the file
/// when asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Bank {
    path: PathBuf,
    pub bank: fsb::Bank,
}

impl Bank {
    /// A bank's headers, read from the start of its file: the bank's header, then as many bytes as it says the samples'
    /// headers take ([`fsb::headers_len`], at most the file's size).
    pub fn open(path: &Path) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        let mut headers = vec![0; fsb::HEADER_SIZE];
        file.read_exact(&mut headers)?;
        let len = fsb::headers_len(&headers)
            .map_err(invalid)?
            .min(usize::try_from(size).unwrap_or(usize::MAX));
        headers.resize(len, 0);
        file.read_exact(&mut headers[fsb::HEADER_SIZE..])?;
        let bank = fsb::Bank::parse_headers(&headers, size).map_err(invalid)?;
        Ok(Self {
            path: path.to_owned(),
            bank,
        })
    }

    /// The `.fsb` file path this bank was opened from.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The index of the sample of a name, in any case, with or without its extension ([`fsb::Bank::find`]).
    pub fn find(&self, name: &str) -> Option<usize> {
        let sample = self.bank.find(name)?;
        self.bank.samples.iter().position(|s| std::ptr::eq(s, sample))
    }

    /// A sample's bytes as stored (MPEG frames for the voice and the music), read from the file.
    pub fn read(&self, index: usize) -> io::Result<Vec<u8>> {
        let sample = self.sample(index)?;
        let mut file = File::open(&self.path)?;
        file.seek(SeekFrom::Start(sample.offset))?;
        let mut bytes = vec![0; sample.size as usize];
        file.read_exact(&mut bytes)?;
        Ok(bytes)
    }

    /// A sample of IMA ADPCM decoded to 16-bit PCM, channels interleaved ([`fsb::decode_ima`]).
    pub fn decode_ima(&self, index: usize) -> io::Result<Vec<i16>> {
        let sample = self.sample(index)?;
        fsb::decode_ima(&self.read(index)?, sample.frames, sample.channels).map_err(invalid)
    }

    fn sample(&self, index: usize) -> io::Result<&fsb::Sample> {
        self.bank
            .samples
            .get(index)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("no sample {index}")))
    }
}

/// A sample's length in seconds: its frames over its rate, a rate below 1 taken as 1.
pub fn seconds(sample: &fsb::Sample) -> f32 {
    sample.frames as f32 / sample.rate.max(1) as f32
}

/// A file's bytes that fail the format's reader, as an I/O error.
fn invalid(e: ReadError) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(name: &str, properties: Vec<fev::Property>) -> fev::Event {
        fev::Event {
            simple: true,
            name: name.into(),
            guid: [0; 16],
            volume: 1.0,
            pitch: 0.0,
            pitch_randomization: 0.0,
            volume_randomization: 0.0,
            priority: 0,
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
            parameters: Vec::new(),
            properties,
            unknown_tail: 1,
            category: String::new(),
        }
    }

    fn integer(name: &str, v: i32) -> fev::Property {
        fev::Property {
            name: name.into(),
            value: fev::PropertyValue::Integer(v),
        }
    }

    /// A project "p" of a group "VO" (with a property) holding a group "deep" with an event "one", and an event "two"
    /// of its own; one sound definition naming template 3, which the project lacks.
    fn project() -> Project {
        Project::from(fev::Project {
            version: fev::VERSION,
            unknown: [0; 2],
            name: "p".into(),
            banks: Vec::new(),
            categories: fev::Category {
                name: "master".into(),
                volume: 1.0,
                pitch: 0.0,
                unknown: [0; 2],
                children: Vec::new(),
            },
            groups: vec![fev::Group {
                name: "VO".into(),
                properties: vec![
                    integer("Disable2DAProbabilities", 1),
                    fev::Property {
                        name: "gain".into(),
                        value: fev::PropertyValue::Float(0.5),
                    },
                ],
                groups: vec![fev::Group {
                    name: "deep".into(),
                    properties: Vec::new(),
                    groups: Vec::new(),
                    events: vec![event("one", Vec::new())],
                }],
                events: vec![event("two", vec![integer("UseMaxPlaybacksFix", 1)])],
            }],
            templates: Vec::new(),
            definitions: vec![fev::SoundDefinition {
                name: "/d".into(),
                template: 3,
                entries: Vec::new(),
            }],
            reverbs: Vec::new(),
            trailer: Vec::new(),
        })
    }

    /// A project shall hold its events by their paths in the project's file order, and find one by its path in any
    /// case.
    #[test]
    fn a_projects_events_are_held_by_path_and_found_in_any_case() {
        let p = project();
        let paths: Vec<_> = p.events.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, ["p/VO/deep/one", "p/VO/two"]);
        assert_eq!(p.position("P/vo/TWO"), Some(1));
        assert_eq!(p.position("p/VO/three"), None);
    }

    /// A top-level group's property and an event's shall be the integer as itself and a float as its bits; a property
    /// the group or event lacks, or a group the project lacks, none.
    #[test]
    fn a_property_is_an_integer_or_a_floats_bits() {
        let p = project();
        assert_eq!(p.group_property("VO", "Disable2DAProbabilities"), Some(1));
        assert_eq!(p.group_property("VO", "gain"), Some(0x3f00_0000));
        assert_eq!(p.group_property("VO", "other"), None);
        assert_eq!(p.group_property("deep", "Disable2DAProbabilities"), None);
        assert_eq!(event_property(&p.events[1].event, "UseMaxPlaybacksFix"), Some(1));
        assert_eq!(event_property(&p.events[0].event, "UseMaxPlaybacksFix"), None);
        assert_eq!(property_word(&fev::PropertyValue::Text("x".into())), None);
    }

    /// A bank's file of one MPEG sample "a.wav" whose 32 bytes are 0 to 31.
    fn bank_file(path: &Path) {
        let mut b = Vec::new();
        b.extend(b"FSB4");
        b.extend(1u32.to_le_bytes()); // samples
        b.extend((fsb::SAMPLE_HEADER_SIZE as u32).to_le_bytes());
        b.extend(32u32.to_le_bytes()); // data
        b.extend(fsb::VERSION.to_le_bytes());
        b.extend(fsb::bank_mode::MPEG_PADDED.to_le_bytes());
        b.extend([0u8; 24]); // zero, then the hash
        let mut h = vec![0u8; fsb::SAMPLE_HEADER_SIZE];
        h[..2].copy_from_slice(&(fsb::SAMPLE_HEADER_SIZE as u16).to_le_bytes());
        h[2..7].copy_from_slice(b"a.wav");
        h[32..36].copy_from_slice(&100u32.to_le_bytes()); // frames
        h[36..40].copy_from_slice(&32u32.to_le_bytes()); // size
        h[48..52].copy_from_slice(&fsb::mode::MPEG.to_le_bytes());
        h[52..56].copy_from_slice(&50i32.to_le_bytes()); // rate
        h[62..64].copy_from_slice(&1u16.to_le_bytes()); // channels
        b.extend(h);
        b.extend(0u8..32);
        std::fs::write(path, b).unwrap();
    }

    /// A bank opened on its file shall find a sample by its name in any case without its extension, read the sample's
    /// bytes from where they lie in the file, and refuse a sample it does not have.
    #[test]
    fn a_bank_reads_a_samples_bytes_from_its_file() {
        let name = format!("paragon-sound-files-{}.fsb", std::process::id());
        let path = std::env::temp_dir().join(name);
        bank_file(&path);
        let bank = Bank::open(&path).unwrap();
        assert_eq!(bank.find("A"), Some(0));
        assert_eq!(bank.find("b"), None);
        assert_eq!(bank.read(0).unwrap(), (0u8..32).collect::<Vec<_>>());
        assert_eq!(seconds(&bank.bank.samples[0]), 2.0);
        assert!(bank.read(1).is_err());
        std::fs::remove_file(&path).unwrap();
    }

    /// A missing template supplies zeroes for the engine mixer’s playback mode, gain, pitch and repeat interval.
    #[test]
    fn missing_sound_template_supplies_zero_playback_settings() {
        let p = project();
        let template = p.template(&p.project.definitions[0]);
        assert_eq!((template.play_mode, template.volume, template.pitch), (0, 0.0, 0.0));
        assert_eq!(
            (template.spawn_min, template.spawn_max, template.max_spawned),
            (0, 0, 0)
        );
        assert_eq!(
            (
                template.volume_randomization,
                template.pitch_randomization,
                template.position_randomization
            ),
            (0.0, 0.0, 0.0)
        );
    }
}
