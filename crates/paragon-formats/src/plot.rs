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
//! A GFF4 ([`crate::gff4`]) of type `"PLTS"`. Its top struct holds the plots in a list (PlotPlots, 13016); the exe
//! reads every plot of the list by its index (`Plots::GetPlotStruct` 0x0075C1B0, and `PlotManager`'s load registers
//! each one's GUID), where DAOLib reads the first alone. The game's files hold one plot each.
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

pub(crate) mod struct_list;

use struct_list::StructList;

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
    elements(file, &root, PLOTS, |s| plot_of(file, &s))
}

fn plot_of(file: &gff4::File<'_>, s: &gff4::Struct<'_>) -> Plot {
    let bytes = file.bytes();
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
        flags: elements(file, s, FLAGS, |f| flag_of(file, &f)),
    }
}

fn flag_of(file: &gff4::File<'_>, s: &gff4::Struct<'_>) -> Flag {
    let bytes = file.bytes();
    Flag {
        id: slot_word(bytes, s, FLAG_ID).map(|w| w as i32),
        name: s.string(FLAG_NAME),
        reward: slot_word(bytes, s, FLAG_REWARD).map(|w| w as i32),
        journal: LocalisedString::of(s, FLAG_JOURNAL),
        ends_plot: slot_byte(bytes, s, FLAG_ENDS_PLOT),
        multi_reward: slot_byte(bytes, s, FLAG_MULTI_REWARD),
        area_location_tag: s.string(FLAG_AREA_LOCATION_TAG),
        offer_id: s.string(FLAG_OFFER_ID),
        assists: elements(file, s, ASSISTS, |a| Assist {
            tag: a.string(ASSIST_TAG),
            advances_plot: slot_byte(bytes, &a, ASSIST_ADVANCES),
        }),
    }
}

/// A list's elements each read by `read`, in order; an element that is no struct read as `T::default()`. Empty where
/// the struct has no such list.
fn elements<T: Default>(
    file: &gff4::File<'_>,
    s: &gff4::Struct<'_>,
    label: u32,
    read: impl Fn(gff4::Struct<'_>) -> T,
) -> Vec<T> {
    StructList::of(file, s, label).map_or_else(Vec::new, |list| {
        list.iter()
            .map(|element| element.map_or_else(T::default, &read))
            .collect()
    })
}

#[cfg(test)]
pub(crate) mod tests;
