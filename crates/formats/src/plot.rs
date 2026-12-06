//! A plot (`.plo`, the file `plt_<resref>.plo`): its GUID, which a conversation's plot checks name it by, its script,
//! its four words of stored state and its flags, each with its name, journal text, reward and map assists.
//!
//! Sources: the game's files (1,199 `.plo` of the install's readable archives, every one GFF `V4.0`); DAOLib's reading
//! (`src/dao/core/Plot.cpp`, `Plot.h` at daa5266, and its `dev/PLOTS.md`); and the exe's own readers, which this
//! follows where they differ: the `Plots` accessors (DAODecomp `src/Game/Plots.cpp`, 0x0075C1B0 to 0x0075CA80) and
//! `PlotManager`'s load of a plot file (`src/Game/PlotManager.cpp`, the loop over `PlotCount`).
//!
//! # The file
//!
//! A GFF4 ([`crate::gff4`]) of type `"PLTS"`. Its top struct holds the plots in a list (PlotPlots, 13016); the exe reads
//! every plot of the list by its index (`Plots::GetPlotStruct` 0x0075C1B0, and `PlotManager`'s load registers each
//! one's GUID), where DAOLib reads the first alone. The game's files hold one plot each.
//!
//! A plot's fields:
//!
//! | Label | Name | Type | What |
//! |---|---|---|---|
//! | 3 | TemplateResRef | String | the plot's resref, `"aoa100pt_darkspawn_gens"` |
//! | 13007 | PlotGuid | String | 32 hex digits |
//! | 13008 | PlotName | TlkString | its name |
//! | 13009 | PlotScript | String | `"plot_core"`, or the plot's own |
//! | 13010 | PlotPriority | S32 | |
//! | 13011 to 13014 | PlotFlags1 to 4 | U32 | flags 0 to 127 as the file sets them: flag n is bit n % 32 of word n / 32 |
//! | 13015 | PlotJournalImage | String | |
//! | 13017 | PlotParentPlot | String | the parent plot's resref |
//! | 13022 | PlotEntryType | S32 | a row of the journal's entry types (codex, plot group, quest) |
//! | 13023 | PlotAllowPausing | U8 | |
//! | 13025 | PlotParentPlotGuid | String | |
//! | 13000 | PlotFlags | list | the flags |
//!
//! A flag's: PlotFlagID (13001, S32), PlotFlagName (13002, String, the scripts' constant), PlotFlagReward (13003,
//! S32), PlotFlagJournal (13004, TlkString), PlotFlagEndsPlot (13005, U8, 255 for set), PlotFlagMultiReward (13006,
//! U8), PlotFlagAreaLocationTag (13018, String), PlotFlagOfferID (13024, String) and its PlotAssistList (13019), each
//! assist a PlotAssistTag (13020, String) and PlotAssistAdvancesPlot (13021, U8).
//!
//! # Reading
//!
//! The exe reads a number by its field's slot whatever the field's type (`Gff4::StructReader::ReadDword` and
//! `ReadByte`, 0x004EBFC0), so a number here is the slot's word or byte ([`slot_word`], [`slot_byte`]): on the game's
//! files, where every field has the type above, that is the typed value. A string and a talk-table string are read by
//! their type. A field the struct lacks is `None`, and each field's doc gives what the exe takes for it then.

use crate::bytes::{self, ReadError};
use crate::gff4;

const FLAGS: u32 = 13000;
const FLAG_ID: u32 = 13001;
const FLAG_NAME: u32 = 13002;
const FLAG_REWARD: u32 = 13003;
const FLAG_JOURNAL: u32 = 13004;
const FLAG_ENDS_PLOT: u32 = 13005;
const FLAG_MULTI_REWARD: u32 = 13006;
const GUID: u32 = 13007;
const NAME: u32 = 13008;
const SCRIPT: u32 = 13009;
const PRIORITY: u32 = 13010;
/// PlotFlags1; PlotFlags2 to 4 follow it.
const STORED: u32 = 13011;
const JOURNAL_IMAGE: u32 = 13015;
const PLOTS: u32 = 13016;
const PARENT: u32 = 13017;
const FLAG_AREA_LOCATION_TAG: u32 = 13018;
const ASSISTS: u32 = 13019;
const ASSIST_TAG: u32 = 13020;
const ASSIST_ADVANCES: u32 = 13021;
const ENTRY_TYPE: u32 = 13022;
const ALLOW_PAUSING: u32 = 13023;
const FLAG_OFFER_ID: u32 = 13024;
const PARENT_GUID: u32 = 13025;
/// TemplateResRef, the label every GFF4 resource names itself by.
const TEMPLATE_RES_REF: u32 = 3;

/// The words of stored state a plot has (PlotFlags1 to 4).
pub const STORED_WORDS: usize = 4;
/// The bits of one word of stored state.
const BITS_A_WORD: i32 = 32;
/// The first defined flag's number: a flag below it is stored in the plot's state, one at or above it is the plot
/// script's to answer (the engine takes a flag of 128 or more for a defined one by its number alone, 0x0075EB5A).
pub const FIRST_DEFINED: i32 = BITS_A_WORD * STORED_WORDS as i32;

/// A number field's slot as a 32-bit word whatever the field's type, as `Gff4::StructReader::ReadDword` reads it (the
/// field found by its label, the four bytes at the struct's place plus the field's offset). None where the struct has
/// no such field or the slot lies outside the bytes. Shared with the conversations' reader, whose fields the exe reads
/// the same way.
pub(crate) fn slot_word(bytes: &[u8], s: &gff4::Struct<'_>, label: u32) -> Option<u32> {
    let at = s.offset().checked_add(s.field(label)?.offset as usize)?;
    bytes::u32_at(bytes, at, "GFF4 slot").ok()
}

/// A number field's slot's first byte whatever the field's type, as `Gff4::StructReader::ReadByte` (0x004EBFC0)
/// reads it. None as for [`slot_word`].
pub(crate) fn slot_byte(bytes: &[u8], s: &gff4::Struct<'_>, label: u32) -> Option<u8> {
    let at = s.offset().checked_add(s.field(label)?.offset as usize)?;
    bytes::u8_at(bytes, at, "GFF4 slot").ok()
}

/// A talk-table string as the exe reads one (`LocalisedString::ReadGFF4` 0x0075BD30): its string id, and a text of
/// its own where the field's second word is not 0 (none of the game's plots or conversations has one).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocalisedString {
    /// The string's id in the talk tables, [`gff4::NULL`] for none.
    pub strref: u32,
    /// The field's own text; empty where it has none.
    pub text: String,
}

impl LocalisedString {
    /// A talk-table string field of a struct; None where the struct has no such field or it is of another type.
    pub(crate) fn of(s: &gff4::Struct<'_>, label: u32) -> Option<Self> {
        Some(Self {
            strref: s.tlk(label)?.strref,
            text: s.tlk_text(label).unwrap_or_default(),
        })
    }
}

/// An object that marks the way to a flag's place on the map.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Assist {
    /// PlotAssistTag: the object's tag. The exe takes "" for none (`Plots::GetFlagAssistTag` 0x0075C980).
    pub tag: Option<String>,
    /// PlotAssistAdvancesPlot: 255 where reaching the object advances the plot. The exe takes 0 for none and tests it
    /// against 0 (`Plots::GetFlagAssistAdvancesPlot` 0x0075CA20).
    pub advances_plot: Option<u8>,
}

/// A plot's flag.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Flag {
    /// PlotFlagID: 0 to 127 for a stored flag, [`FIRST_DEFINED`] and up for a defined one. The exe takes 0 for a flag
    /// without one (`Plots::FindFlagStruct` 0x0075C250, `GetFlagIdByIndex` 0x0075CA80).
    pub id: Option<i32>,
    /// PlotFlagName, `"AOA_DARKSPAWN_GENS_STARTED"`. The exe takes "" (`Plots::GetFlagName` 0x0075C600).
    pub name: Option<String>,
    /// PlotFlagReward, a row of the rewards table. The exe takes 0 (`Plots::GetFlagReward` 0x0075C660).
    pub reward: Option<i32>,
    /// PlotFlagJournal: its journal entry's text. The exe takes an empty string, id [`gff4::NULL`]
    /// (`Plots::GetFlagJournalText` 0x0075C720).
    pub journal: Option<LocalisedString>,
    /// PlotFlagEndsPlot: 255 for a flag that ends the plot. The exe takes 0 and tests it against 0
    /// (`Plots::GetFlagEndsPlot` 0x0075C7D0).
    pub ends_plot: Option<u8>,
    /// PlotFlagMultiReward. Read by DAOLib; no reader of it was found among the exe's `Plots` accessors.
    pub multi_reward: Option<u8>,
    /// PlotFlagAreaLocationTag. The exe takes "" (`Plots::GetFlagAreaLocationTag` 0x0075C6C0).
    pub area_location_tag: Option<String>,
    /// PlotFlagOfferID. The exe takes "" (`Plots::GetFlagOfferID` 0x0075C830).
    pub offer_id: Option<String>,
    /// PlotAssistList, in the file's order; empty where the flag has none (`Plots::GetFlagAssistCount` 0x0075C920).
    pub assists: Vec<Assist>,
}

impl Flag {
    /// Whether the plot's script computes the flag rather than the plot storing it: its number is
    /// [`FIRST_DEFINED`] or more.
    pub fn defined(&self) -> bool {
        self.id.unwrap_or(0) >= FIRST_DEFINED
    }
}

/// One plot of a plot file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plot {
    /// TemplateResRef, `"aoa100pt_darkspawn_gens"`. The exe takes a null string (`Plots::GetPlotTemplateResRef`
    /// 0x0075C3E0).
    pub resref: Option<String>,
    /// PlotGuid, 32 hex digits. The exe takes a null string (`Plots::GetPlotGuid` 0x0075C390).
    pub guid: Option<String>,
    /// PlotName. The exe takes an empty string, id [`gff4::NULL`] (`Plots::GetPlotName` 0x0075C430).
    pub name: Option<LocalisedString>,
    /// PlotScript. The exe takes a null string (`Plots::GetPlotScript` 0x0075C4C0).
    pub script: Option<String>,
    /// PlotPriority. The exe takes 0 (`Plots::GetPlotPriority` 0x0075C560).
    pub priority: Option<i32>,
    /// PlotFlags1 to 4: flags 0 to 127 as the file sets them. The exe takes 0 for a word the plot lacks
    /// (`PlotManager`'s load, `PlotWord(image, index, 0x32d3..0x32d6, 0)`).
    pub stored: [Option<u32>; STORED_WORDS],
    /// PlotJournalImage. Read by DAOLib; no reader of it was found among the exe's `Plots` accessors.
    pub journal_image: Option<String>,
    /// PlotParentPlot, the parent plot's resref. The exe takes "" (`Plots::GetParentPlot` 0x0075C890).
    pub parent: Option<String>,
    /// PlotParentPlotGuid. Read by DAOLib; no reader of it was found among the exe's `Plots` accessors.
    pub parent_guid: Option<String>,
    /// PlotEntryType, as the exe reads it: an unsigned word, 0 where absent (`Plots::GetPlotEntryType` 0x0075C510).
    pub entry_type: Option<u32>,
    /// PlotAllowPausing. The exe takes 0 and tests it against 0 (`Plots::GetPlotAllowPausing` 0x0075C5B0).
    pub allow_pausing: Option<u8>,
    /// PlotFlags, in the file's order. An element that is no struct is a flag of no fields, as the exe's reader of a
    /// list element gives a struct with no data there.
    pub flags: Vec<Flag>,
}

impl Plot {
    /// The first flag of a number, as `Plots::FindFlagStruct` (0x0075C250) finds it: a flag without an id counts as
    /// flag 0. None for none.
    pub fn flag(&self, id: i32) -> Option<&Flag> {
        self.flags.iter().find(|f| f.id.unwrap_or(0) == id)
    }

    /// Whether a stored flag (0 to 127) is set in the file's state: bit `id % 32` of word `id / 32`, a word the plot
    /// lacks counting as 0. False for a defined flag and one below 0.
    pub fn stored(&self, id: i32) -> bool {
        if !(0..FIRST_DEFINED).contains(&id) {
            return false;
        }
        let word = self.stored[(id / BITS_A_WORD) as usize].unwrap_or(0);
        (word >> (id % BITS_A_WORD)) & 1 != 0
    }
}

/// The plots of a plot file, in the file's order: every one the PlotPlots list holds, as the exe reads them. An error
/// for bytes that are no GFF4 and for a GFF4 of another type than `"PLTS"`; no plots for a file whose list is missing
/// or empty.
pub fn plots(bytes: &[u8]) -> Result<Vec<Plot>, ReadError> {
    let file = gff4::File::parse(bytes)?;
    if file.file_type() != "PLTS" {
        return Err(ReadError {
            at: 12,
            what: "a GFF4 of another type than PLTS",
        });
    }
    Ok(plots_of(&file))
}

/// The plots of a GFF4 already parsed, whatever its type.
pub fn plots_of(file: &gff4::File<'_>) -> Vec<Plot> {
    let Some(root) = file.root() else {
        return Vec::new();
    };
    let Some(list) = root.list(PLOTS) else {
        return Vec::new();
    };
    list.iter()
        .map(|element| match element {
            Some(gff4::Value::Struct(s)) => plot_of(file.bytes(), &s),
            _ => Plot::default(),
        })
        .collect()
}

fn plot_of(bytes: &[u8], s: &gff4::Struct<'_>) -> Plot {
    let word = |label| slot_word(bytes, s, label);
    Plot {
        resref: s.string(TEMPLATE_RES_REF),
        guid: s.string(GUID),
        name: LocalisedString::of(s, NAME),
        script: s.string(SCRIPT),
        priority: word(PRIORITY).map(|w| w as i32),
        stored: std::array::from_fn(|i| word(STORED + i as u32)),
        journal_image: s.string(JOURNAL_IMAGE),
        parent: s.string(PARENT),
        parent_guid: s.string(PARENT_GUID),
        entry_type: word(ENTRY_TYPE),
        allow_pausing: slot_byte(bytes, s, ALLOW_PAUSING),
        flags: elements(s, FLAGS, |f| flag_of(bytes, f)),
    }
}

fn flag_of(bytes: &[u8], s: &gff4::Struct<'_>) -> Flag {
    Flag {
        id: slot_word(bytes, s, FLAG_ID).map(|w| w as i32),
        name: s.string(FLAG_NAME),
        reward: slot_word(bytes, s, FLAG_REWARD).map(|w| w as i32),
        journal: LocalisedString::of(s, FLAG_JOURNAL),
        ends_plot: slot_byte(bytes, s, FLAG_ENDS_PLOT),
        multi_reward: slot_byte(bytes, s, FLAG_MULTI_REWARD),
        area_location_tag: s.string(FLAG_AREA_LOCATION_TAG),
        offer_id: s.string(FLAG_OFFER_ID),
        assists: elements(s, ASSISTS, |a| Assist {
            tag: a.string(ASSIST_TAG),
            advances_plot: slot_byte(bytes, a, ASSIST_ADVANCES),
        }),
    }
}

/// A list's elements each read by `read`, in order; an element that is no struct read as `T::default()`. Empty where
/// the struct has no such list.
fn elements<T: Default>(s: &gff4::Struct<'_>, label: u32, read: impl Fn(&gff4::Struct<'_>) -> T) -> Vec<T> {
    s.list(label).map_or_else(Vec::new, |list| {
        list.iter()
            .map(|element| match element {
                Some(gff4::Value::Struct(e)) => read(&e),
                _ => T::default(),
            })
            .collect()
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::gff4::{GENERIC, LIST, REFERENCE, STRUCT, Type};

    /// A GFF4 V4.0 for the PC made in a test: templates whose fields are laid one after another, each its slot's size,
    /// and structs added to the data one after another, the first the top struct. Shared with the conversations'
    /// tests.
    pub(crate) struct Builder {
        file_type: [u8; 4],
        type_version: [u8; 4],
        templates: Vec<([u8; 4], Vec<(u32, u16, u16, u32)>, u32)>,
        data: Vec<u8>,
    }

    /// A struct added to a [`Builder`]: its template and its data offset.
    #[derive(Clone, Copy)]
    pub(crate) struct At {
        template: usize,
        pub(crate) offset: u32,
    }

    pub(crate) const U8: u16 = Type::U8 as u16;
    pub(crate) const S32: u16 = Type::S32 as u16;
    pub(crate) const U32: u16 = Type::U32 as u16;
    pub(crate) const STRING: u16 = Type::String as u16;
    pub(crate) const TLK: u16 = Type::TlkString as u16;
    /// A list of structs of a template held by reference: (the template, these flags).
    pub(crate) const STRUCT_REFS: u16 = LIST | STRUCT | REFERENCE;
    /// A list whose elements name their own templates, each held by reference.
    pub(crate) const GENERIC_REFS: u16 = LIST | REFERENCE;

    impl Builder {
        pub(crate) fn new(file_type: &[u8; 4], type_version: &[u8; 4]) -> Self {
            Self {
                file_type: *file_type,
                type_version: *type_version,
                templates: Vec::new(),
                data: Vec::new(),
            }
        }

        /// Adds a template of fields (label, type or template, flags) and gives its index.
        pub(crate) fn template(&mut self, label: &[u8; 4], fields: &[(u32, u16, u16)]) -> u16 {
            let mut offset = 0;
            let mut laid = Vec::new();
            for &(field, kind, flags) in fields {
                laid.push((field, kind, flags, offset));
                offset += if flags & (LIST | REFERENCE) != 0 && !(kind == GENERIC && flags & LIST == 0) {
                    4
                } else if kind == GENERIC {
                    8
                } else {
                    gff4::primitive_size(kind) as u32
                };
            }
            self.templates.push((*label, laid, offset));
            (self.templates.len() - 1) as u16
        }

        /// Adds a struct of a template, every byte 0.
        pub(crate) fn add(&mut self, template: u16) -> At {
            let offset = self.data.len() as u32;
            let size = self.templates[template as usize].2 as usize;
            self.data.resize(self.data.len() + size, 0);
            At {
                template: template as usize,
                offset,
            }
        }

        fn slot(&self, at: At, label: u32) -> usize {
            let field = self.templates[at.template]
                .1
                .iter()
                .find(|f| f.0 == label)
                .expect("a field");
            (at.offset + field.3) as usize
        }

        fn put(&mut self, at: usize, bytes: &[u8]) {
            self.data[at..at + bytes.len()].copy_from_slice(bytes);
        }

        pub(crate) fn u8(&mut self, at: At, label: u32, value: u8) {
            let slot = self.slot(at, label);
            self.put(slot, &[value]);
        }

        pub(crate) fn u32(&mut self, at: At, label: u32, value: u32) {
            let slot = self.slot(at, label);
            self.put(slot, &value.to_le_bytes());
        }

        /// Floats laid one after another from a field's slot: a float, a vector or a quaternion.
        pub(crate) fn floats(&mut self, at: At, label: u32, values: &[f32]) {
            let slot = self.slot(at, label);
            let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
            self.put(slot, &bytes);
        }

        /// A string's units appended to the data; its data offset, for a slot or a list of strings.
        pub(crate) fn text(&mut self, text: &str) -> u32 {
            let offset = self.data.len() as u32;
            let units: Vec<u16> = text.encode_utf16().collect();
            self.data.extend_from_slice(&(units.len() as u32).to_le_bytes());
            for unit in units {
                self.data.extend_from_slice(&unit.to_le_bytes());
            }
            offset
        }

        /// A string's units appended to the data and the slot pointed at them.
        pub(crate) fn string(&mut self, at: At, label: u32, text: &str) {
            let offset = self.text(text);
            self.u32(at, label, offset);
        }

        /// A talk-table string: its id and no text of its own.
        pub(crate) fn tlk(&mut self, at: At, label: u32, strref: u32) {
            let slot = self.slot(at, label);
            self.put(slot, &strref.to_le_bytes());
            self.put(slot + 4, &0u32.to_le_bytes());
        }

        /// A list of words (numbers, or struct references) appended to the data and the slot pointed at it.
        pub(crate) fn list(&mut self, at: At, label: u32, words: &[u32]) {
            let offset = self.data.len() as u32;
            self.data.extend_from_slice(&(words.len() as u32).to_le_bytes());
            for word in words {
                self.data.extend_from_slice(&word.to_le_bytes());
            }
            self.u32(at, label, offset);
        }

        /// A generic list of structs by reference, each element its template and its offset.
        pub(crate) fn generic_list(&mut self, at: At, label: u32, elements: &[At]) {
            let words: Vec<u32> = elements
                .iter()
                .flat_map(|e| [e.template as u32 | (u32::from(STRUCT) << 16), e.offset])
                .collect();
            let offset = self.data.len() as u32;
            self.data.extend_from_slice(&(elements.len() as u32).to_le_bytes());
            for word in words {
                self.data.extend_from_slice(&word.to_le_bytes());
            }
            self.u32(at, label, offset);
        }

        /// A word appended to the data: its data offset, for a reference to it.
        pub(crate) fn data_word(&mut self, word: u32) -> u32 {
            let offset = self.data.len() as u32;
            self.data.extend_from_slice(&word.to_le_bytes());
            offset
        }

        /// A list of `count` structs of a template held in place, appended to the data and the slot pointed at it,
        /// every byte of each 0: the structs.
        pub(crate) fn inline_list(&mut self, at: At, label: u32, template: u16, count: u32) -> Vec<At> {
            let offset = self.data.len() as u32;
            self.data.extend_from_slice(&count.to_le_bytes());
            let structs = (0..count).map(|_| self.add(template)).collect();
            self.u32(at, label, offset);
            structs
        }

        /// A generic field's eight bytes: its value's type and flags word, then its value or the value's data offset.
        pub(crate) fn generic_value(&mut self, at: At, label: u32, type_word: u32, word: u32) {
            let slot = self.slot(at, label);
            self.put(slot, &type_word.to_le_bytes());
            self.put(slot + 4, &word.to_le_bytes());
        }

        /// A generic field by reference holding a struct.
        pub(crate) fn generic(&mut self, at: At, label: u32, to: At) {
            let slot = self.slot(at, label);
            self.put(slot, &(to.template as u32 | (u32::from(STRUCT) << 16)).to_le_bytes());
            self.put(slot + 4, &to.offset.to_le_bytes());
        }

        pub(crate) fn bytes(&self) -> Vec<u8> {
            const HEADER: usize = 28;
            const TEMPLATE: usize = 16;
            const FIELD: usize = 12;
            let mut fields_at = HEADER + self.templates.len() * TEMPLATE;
            let field_count: usize = self.templates.iter().map(|t| t.1.len()).sum();
            let data_at = fields_at + field_count * FIELD;
            let mut out = Vec::new();
            out.extend_from_slice(b"GFF V4.0PC  ");
            out.extend_from_slice(&self.file_type);
            out.extend_from_slice(&self.type_version);
            out.extend_from_slice(&(self.templates.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data_at as u32).to_le_bytes());
            for (label, fields, size) in &self.templates {
                out.extend_from_slice(label);
                out.extend_from_slice(&(fields.len() as u32).to_le_bytes());
                out.extend_from_slice(&(fields_at as u32).to_le_bytes());
                out.extend_from_slice(&size.to_le_bytes());
                fields_at += fields.len() * FIELD;
            }
            for (_, fields, _) in &self.templates {
                for (label, kind, flags, offset) in fields {
                    out.extend_from_slice(&label.to_le_bytes());
                    out.extend_from_slice(&(u32::from(*kind) | (u32::from(*flags) << 16)).to_le_bytes());
                    out.extend_from_slice(&offset.to_le_bytes());
                }
            }
            out.extend_from_slice(&self.data);
            out
        }
    }

    /// The templates of a plot file: the top struct, a plot, a flag and an assist.
    fn shapes(b: &mut Builder) -> (u16, u16, u16, u16) {
        // Templates refer to one another by index: the top is 0, the plot 1, the flag 2, the assist 3.
        let top = b.template(b"PLTS", &[(PLOTS, 1, STRUCT_REFS)]);
        let plot = b.template(
            b"PLOT",
            &[
                (TEMPLATE_RES_REF, STRING, 0),
                (GUID, STRING, 0),
                (NAME, TLK, 0),
                (SCRIPT, STRING, 0),
                (PRIORITY, S32, 0),
                (STORED, U32, 0),
                (STORED + 1, U32, 0),
                (STORED + 2, U32, 0),
                (STORED + 3, U32, 0),
                (PARENT, STRING, 0),
                (ENTRY_TYPE, S32, 0),
                (ALLOW_PAUSING, U8, 0),
                (FLAGS, 2, STRUCT_REFS),
            ],
        );
        let flag = b.template(
            b"FLAG",
            &[
                (FLAG_ID, S32, 0),
                (FLAG_NAME, STRING, 0),
                (FLAG_REWARD, S32, 0),
                (FLAG_JOURNAL, TLK, 0),
                (FLAG_ENDS_PLOT, U8, 0),
                (ASSISTS, 3, STRUCT_REFS),
            ],
        );
        let assist = b.template(b"ASST", &[(ASSIST_TAG, STRING, 0), (ASSIST_ADVANCES, U8, 0)]);
        (top, plot, flag, assist)
    }

    /// A plot file of one plot, its stored state, two flags (one stored and set, one defined) and an assist.
    fn one_plot() -> Vec<u8> {
        let mut b = Builder::new(b"PLTS", b"V1.0");
        let (top, plot, flag, assist) = shapes(&mut b);
        let root = b.add(top);
        let p = b.add(plot);
        let stored = b.add(flag);
        let defined = b.add(flag);
        let mark = b.add(assist);
        b.list(root, PLOTS, &[p.offset]);
        b.string(p, TEMPLATE_RES_REF, "aoa100pt_gens");
        b.string(p, GUID, "7F0D8B7B630644D3BB8DC50023550AB7");
        b.tlk(p, NAME, 1234);
        b.string(p, SCRIPT, "plot_core");
        b.u32(p, PRIORITY, 3);
        b.u32(p, STORED, 1 << 5);
        b.u32(p, STORED + 1, 1);
        b.string(p, PARENT, "");
        b.u32(p, ENTRY_TYPE, 2);
        b.u8(p, ALLOW_PAUSING, 1);
        b.list(p, FLAGS, &[stored.offset, defined.offset]);
        b.u32(stored, FLAG_ID, 5);
        b.string(stored, FLAG_NAME, "AOA_GENS_STARTED");
        b.u32(stored, FLAG_REWARD, 7);
        b.tlk(stored, FLAG_JOURNAL, 99);
        b.u8(stored, FLAG_ENDS_PLOT, 0);
        b.list(stored, ASSISTS, &[mark.offset]);
        b.string(mark, ASSIST_TAG, "ao_mark");
        b.u8(mark, ASSIST_ADVANCES, 255);
        b.u32(defined, FLAG_ID, 256);
        b.string(defined, FLAG_NAME, "AOA_GENS_DONE");
        b.u8(defined, FLAG_ENDS_PLOT, 255);
        b.list(defined, ASSISTS, &[]);
        b.bytes()
    }

    /// A plot shall give its resref, GUID, name, script, priority, parent, entry type and pausing as the file has
    /// them, and each flag its number, name, reward, journal text, whether it ends the plot, and its assists.
    #[test]
    fn a_plot_and_its_flags_are_read_as_the_file_has_them() {
        let read = plots(&one_plot()).unwrap();
        assert_eq!(read.len(), 1);
        let p = &read[0];
        assert_eq!(p.resref.as_deref(), Some("aoa100pt_gens"));
        assert_eq!(p.guid.as_deref(), Some("7F0D8B7B630644D3BB8DC50023550AB7"));
        assert_eq!(p.name.as_ref().map(|n| (n.strref, n.text.as_str())), Some((1234, "")));
        assert_eq!(
            (
                p.script.as_deref(),
                p.priority,
                p.parent.as_deref(),
                p.entry_type,
                p.allow_pausing
            ),
            (Some("plot_core"), Some(3), Some(""), Some(2), Some(1))
        );
        let flag = p.flag(5).unwrap();
        assert_eq!(
            (
                flag.name.as_deref(),
                flag.reward,
                flag.ends_plot,
                flag.journal.as_ref().map(|j| j.strref)
            ),
            (Some("AOA_GENS_STARTED"), Some(7), Some(0), Some(99))
        );
        assert_eq!(
            flag.assists,
            [Assist {
                tag: Some("ao_mark".into()),
                advances_plot: Some(255)
            }]
        );
        assert_eq!(p.flag(256).and_then(|f| f.ends_plot), Some(255));
        assert!(p.flag(6).is_none());
    }

    /// A field the file lacks shall be none, apart from a field that is there and holds 0: a plot without a journal
    /// image, a parent GUID or a multi-reward flag has none of them.
    #[test]
    fn a_field_the_file_lacks_is_none_and_a_zero_is_kept() {
        let read = plots(&one_plot()).unwrap();
        let p = &read[0];
        assert_eq!((p.journal_image.as_deref(), p.parent_guid.as_deref()), (None, None));
        let flag = p.flag(5).unwrap();
        assert_eq!(
            (flag.multi_reward, flag.ends_plot, flag.area_location_tag.as_deref()),
            (None, Some(0), None)
        );
        assert_eq!(p.stored, [Some(1 << 5), Some(1), Some(0), Some(0)]);
    }

    /// Stored flag n shall be bit n % 32 of word n / 32, and a defined flag (128 and up) or one below 0 shall never be
    /// stored; a flag is defined by its number alone.
    #[test]
    fn a_stored_flag_is_its_bit_of_the_state_and_a_defined_one_is_never_stored() {
        let read = plots(&one_plot()).unwrap();
        let p = &read[0];
        assert!(p.stored(5) && p.stored(32));
        assert!(!p.stored(4) && !p.stored(33) && !p.stored(-1) && !p.stored(FIRST_DEFINED));
        assert!(p.flag(256).unwrap().defined() && !p.flag(5).unwrap().defined());
        let lacking = Plot::default();
        assert!(!lacking.stored(0));
    }

    /// Every plot of the list shall be read, as the exe reads them by index, and a flag without a number shall be
    /// found as flag 0, as the exe's search finds it.
    #[test]
    fn every_plot_of_the_list_is_read_and_a_flag_without_a_number_is_flag_zero() {
        // The top's plots are a generic list, so its two plots may be of two templates: the second's flags are of a
        // template without a number.
        let mut b = Builder::new(b"PLTS", b"V1.0");
        let top = b.template(b"PLTS", &[(PLOTS, GENERIC, GENERIC_REFS)]);
        let plain = b.template(b"PLOT", &[(GUID, STRING, 0)]);
        let bare = b.template(b"FLAG", &[(FLAG_NAME, STRING, 0)]);
        let with_flags = b.template(b"PLOT", &[(GUID, STRING, 0), (FLAGS, bare, STRUCT_REFS)]);
        let root = b.add(top);
        let first = b.add(plain);
        let second = b.add(with_flags);
        let flag = b.add(bare);
        b.generic_list(root, PLOTS, &[first, second]);
        b.string(first, GUID, "A");
        b.string(second, GUID, "B");
        b.list(second, FLAGS, &[flag.offset]);
        b.string(flag, FLAG_NAME, "NO_NUMBER");
        let read = plots(&b.bytes()).unwrap();
        assert_eq!(
            read.iter().map(|p| p.guid.as_deref()).collect::<Vec<_>>(),
            [Some("A"), Some("B")]
        );
        assert!(read[0].flags.is_empty());
        assert_eq!(read[1].flags.len(), 1);
        assert_eq!(read[1].flags[0].id, None);
        assert_eq!(read[1].flag(0).and_then(|f| f.name.as_deref()), Some("NO_NUMBER"));
    }

    /// A number shall be read by its slot whatever the field's type, as the exe reads it: a flag number written as a
    /// U32 reads as the S32 it is taken for.
    #[test]
    fn a_number_is_read_by_its_slot_whatever_its_type() {
        let mut b = Builder::new(b"PLTS", b"V1.0");
        let top = b.template(b"PLTS", &[(PLOTS, 1, STRUCT_REFS)]);
        let plot = b.template(b"PLOT", &[(PRIORITY, U32, 0), (ALLOW_PAUSING, S32, 0)]);
        let root = b.add(top);
        let p = b.add(plot);
        b.list(root, PLOTS, &[p.offset]);
        b.u32(p, PRIORITY, u32::MAX);
        b.u32(p, ALLOW_PAUSING, 0x0102);
        let read = plots(&b.bytes()).unwrap();
        assert_eq!((read[0].priority, read[0].allow_pausing), (Some(-1), Some(2)));
    }

    /// The reader shall refuse, with an error and no panic, bytes that are no GFF4 and a GFF4 of another type; a file
    /// cut short anywhere shall be refused or read without panicking; and a plot list that runs past the bytes shall
    /// give no plots.
    #[test]
    fn another_type_or_a_file_cut_short_is_refused_and_nothing_panics() {
        let good = one_plot();
        assert!(plots(b"GFF V3.2UTC ").is_err());
        let mut other = good.clone();
        other[12..16].copy_from_slice(b"CONV");
        assert_eq!(plots(&other).err().map(|e| e.at), Some(12));
        for cut in 0..good.len() {
            let _ = plots(&good[..cut]);
        }
        let mut b = Builder::new(b"PLTS", b"V1.0");
        let top = b.template(b"PLTS", &[(PLOTS, 1, STRUCT_REFS)]);
        b.template(b"PLOT", &[(GUID, STRING, 0)]);
        let root = b.add(top);
        b.list(root, PLOTS, &[]);
        let mut bytes = b.bytes();
        // The list's count, the data's last word, made a million.
        let at = bytes.len() - 4;
        bytes[at..].copy_from_slice(&1_000_000u32.to_le_bytes());
        assert_eq!(plots(&bytes).map(|p| p.len()), Ok(0));
    }
}
