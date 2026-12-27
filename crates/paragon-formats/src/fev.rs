//! An FMOD Designer event project (`.fev`), read whole from its bytes: the wave banks it plays from, the category tree,
//! the event groups and their events with every fixed property, layer, parameter, envelope and user property, the sound
//! definitions with their templates and entries, and (in `master_reverb.fev`) the reverb presets.
//!
//! The format is FEV1, FMOD Designer 4.x's, in two versions: 0x003A0000, every project the game ships, and 0x00340000,
//! every project of the mods examined (the game plays both). No specification exists. The layout here is the one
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
//!
//! Version 0x00340000 ([`TOOLSET_VERSION`]) differs in three fields and nothing else: its event has no GUID and no
//! [`Event::unknown24`] (its fixed properties are 128 bytes), and its envelope no [`Envelope::unknown2`]. Read from
//! one, those fields hold zeros, 10000 (what every event of the game has) and 0 (what every envelope of the game has);
//! what FMOD itself puts there is inferred, `fmod_event.dll`'s loader not having been read (#169). Every other part
//! reads alike: 24 projects of 8 mods read to their ends, each with the 8 bytes of trailer the game's have; and in four
//! of the eight projects of Qwinn's Fixpack, which replace the game's of the same names (`alistair_main`,
//! `morrigan_main`, `den_herren`, `ntb100cr_sarel`), the event `VOambient` reads equal to the game's field for field
//! but for its cone angles and its list of voice lines, the other template events differing only in such tuning
//! (distances, envelope points, an envelope more or another). xoreos' reader, which has no GUID and no 10000 word,
//! follows this layout.

mod cursor;
mod event;
mod sound;
#[cfg(test)]
mod tests;

use self::event::read_group;
use self::sound::{read_definition, read_reverb, read_template};
use crate::bytes::{Cursor, ReadError};

pub use self::event::{Envelope, EnvelopePoint, Event, Group, Instance, Layer, Parameter, Property, PropertyValue};
pub use self::sound::{Entry, Reverb, Sound, SoundDefinition, Template};

/// The version every project of the game has.
pub const VERSION: u32 = 0x003A_0000;

/// The version of mods' projects, as the toolset writes them: [`VERSION`]'s layout less three fields (see the module's
/// doc). A version other than these two is refused.
pub const TOOLSET_VERSION: u32 = 0x0034_0000;

/// What a project's version says of its layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layout {
    /// [`VERSION`].
    Game,
    /// [`TOOLSET_VERSION`]: no event GUID, no [`Event::unknown24`], no [`Envelope::unknown2`].
    Toolset,
}

/// How deep categories and groups may nest. The game's nest a few deep; a file that goes deeper than this is not one,
/// and the reader stops instead of following it down the stack.
const MAX_DEPTH: usize = 64;

/// A wave bank the project's sound definitions name.
#[derive(Clone, Debug, PartialEq, Eq)]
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
    pub children: Vec<Self>,
}

impl Category {
    /// The node of that name in this subtree, this one included.
    pub fn find(&self, name: &str) -> Option<&Self> {
        if self.name == name {
            return Some(self);
        }
        self.children.iter().find_map(|child| child.find(name))
    }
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
    /// [`VERSION`] or [`TOOLSET_VERSION`].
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
    /// [`VERSION`] and [`TOOLSET_VERSION`], and a file cut short or whose counts ask for more than it holds.
    pub fn parse(bytes: &[u8]) -> Result<Self, ReadError> {
        let mut input = Cursor::new(bytes);
        if !bytes.starts_with(b"FEV1") {
            return Err(input.err("the FEV1 magic"));
        }
        input.take(4, "the FEV1 magic")?;
        let version = input.u32("the version")?;
        let layout = match version {
            VERSION => Layout::Game,
            TOOLSET_VERSION => Layout::Toolset,
            _ => {
                return Err(ReadError {
                    at: 4,
                    what: "an FEV1 version this reads (0x003A0000 or 0x00340000)",
                });
            }
        };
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
        let groups = input.list(12, "the group count", |input| read_group(input, layout, 0))?;
        let templates = input.list(60, "the template count", read_template)?;
        let definitions = input.list(12, "the sound definition count", read_definition)?;
        let reverbs = input.list(4 + 56 + 76, "the reverb count", read_reverb)?;
        let trailer = input.rest().to_vec();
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
        let mut path = self.name.clone();
        for group in &self.groups {
            collect_events(group, &mut path, &mut out);
        }
        out
    }

    /// The event at that path, compared as written.
    pub fn event(&self, path: &str) -> Option<&Event> {
        let path = path.strip_prefix(&self.name)?.strip_prefix('/')?;
        self.groups.iter().find_map(|group| find_event(group, path))
    }

    /// The sound definition of that name.
    pub fn definition(&self, name: &str) -> Option<&SoundDefinition> {
        self.definitions.iter().find(|d| d.name == name)
    }
}

fn collect_events<'a>(group: &'a Group, path: &mut String, out: &mut Vec<EventPath<'a>>) {
    let parent_len = path.len();
    path.push('/');
    path.push_str(&group.name);
    for sub in &group.groups {
        collect_events(sub, path, out);
    }
    for event in &group.events {
        out.push(EventPath {
            path: [path.as_str(), "/", &event.name].concat(),
            event,
        });
    }
    path.truncate(parent_len);
}

fn find_event<'a>(group: &'a Group, path: &str) -> Option<&'a Event> {
    let path = path.strip_prefix(&group.name)?.strip_prefix('/')?;
    group
        .groups
        .iter()
        .find_map(|child| find_event(child, path))
        .or_else(|| group.events.iter().find(|event| event.name == path))
}

fn read_category(input: &mut Cursor<'_>, depth: usize) -> Result<Category, ReadError> {
    let name = input.string("a category's name")?;
    let volume = input.f32("a category's volume")?;
    let pitch = input.f32("a category's pitch")?;
    let unknown = input.u32s("a category's unknown words")?;
    let at = input.position();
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
