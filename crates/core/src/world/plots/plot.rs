//! A plot as its `.plo` file has it: the record the game's story state is kept against. A plot has a GUID, a template
//! resref, a name, a script, an entry type (a row of `plottypes`) and a list of flags; each flag a name, a reward, a
//! journal text, whether it ends the plot, an area tag, an offer and the objects it points the map to. Nothing here
//! changes while the game runs: the plot manager (manager.rs) holds these records and, beside each, the party's stored
//! flags.
//!
//! A flag of 0 to 127 is stored, a bit of the plot's four words; one of 128 and up is defined: no bit is kept for it,
//! the plot's script answers it (`Plots::GetStoredFlag` 0x0075BC70, `PlotManager::GetPlotFlag` 0x0075EA60).
//!
//! It stands for the exe's `Plots` (27 static readers of one field each over a `.plo` image, 0x0075BC40..0x0075CA80)
//! and `plottypes`' two tests (`Plots::IsCodexType` 0x0075BCB0, `Plots::IsTutorialType` 0x0075BCF0).

use crate::world::game::Data;

/// The first defined flag: one below it is stored, one at or above it is the plot script's (`cmp ebx, 0x7f` / `jle` at
/// 0x0075EB5A in the read, 0x0075F944 in the set).
pub const FIRST_DEFINED: i32 = 128;

/// The entry type of a quest: its flags file journal entries (`SetPlotFlag` 0x0075FE23).
pub const QUEST_TYPE: i32 = 1;
/// The entry type of a story plot: its flags give the story text when the plot is the journal's story plot
/// (0x0075FBB7).
pub const STORY_TYPE: i32 = 2;
/// The entry type of a Chanter's board quest: a quest, except for the flag its `jobboardplots` row makes visible
/// (0x0075FCD1).
pub const JOB_BOARD_TYPE: i32 = 12;
/// The entry type of a quest heading: a group of the journal (`Plots::IsPlotGroupType` 0x0075BCA0, `type == 14`).
pub const PLOT_GROUP_TYPE: i32 = 14;

/// The `plottypes` table's m2da_base number (`GdaStore::FindTable(0x6C)`).
pub const PLOT_TYPES: i32 = 108;

/// The plot resources' extension: what `LoadPlotResources` (0x0075DB80) lists (L"PLO") and appends to a plot's resref
/// before comparing it with a resource's name (L".plo", 0x0075DE9A).
pub const PLOT_RESOURCE_EXTENSION: &str = ".plo";

/// A plot as its file has it.
#[derive(Clone, Debug, Default)]
pub struct PlotData {
    /// 32 hex digits, as the file spells it: the scripts' `plt_*` constants and the conversations name a plot by it.
    pub guid: String,
    /// "aoa100pt_darkspawn_gens"; the file is plt_<resref>.plo.
    pub resref: String,
    /// Its name in the talk table (the journal's), `u32::MAX` for none.
    pub name: u32,
    /// The script that answers its events ("plot_core").
    pub script: String,
    /// Its PlotEntryType (`Plots::GetPlotEntryType` 0x0075C510): a row of plottypes ([`QUEST_TYPE`], [`STORY_TYPE`],
    /// [`JOB_BOARD_TYPE`], [`PLOT_GROUP_TYPE`]; the codex and tutorial types are the table's to say). A plot script
    /// hears it as int 5.
    pub entry_type: i32,
    /// The parent plot's resref ("mnp_plot_group" for a quest under a group), "" for none (`Plots::GetParentPlot`
    /// 0x0075C890).
    pub parent: String,
    /// Its PlotPriority: 0 and 1 raise the banner where the journal or codex first shows the plot.
    pub priority: i32,
    /// Its PlotAllowPausing (13023): a tutorial's popup may pause the game.
    pub allow_pausing: bool,
    /// Flags 0 to 127 as the file sets them: the party's start for this plot.
    pub stored: [u32; 4],
    pub flags: Vec<PlotFlagData>,
}

/// One of a plot's flags as its file lists it.
#[derive(Clone, Debug, Default)]
pub struct PlotFlagData {
    pub id: i32,
    /// The scripts' constant for it, "AOA_DARKSPAWN_GENS_STARTED".
    pub name: String,
    /// A row of the rewards table, 0 for none.
    pub reward: i32,
    /// Its journal text in the talk table, `u32::MAX` for none.
    pub journal: u32,
    /// Whether setting it ends the plot (its quest is done).
    pub ends_plot: bool,
    /// Its PlotAssistList (13019): the tags of the objects the map points to, with whether reaching one advances the
    /// plot (`Plots::GetFlagAssistAdvancesPlot` 0x0075CA20).
    pub assists: Vec<(String, bool)>,
    /// Its PlotFlagAreaLocationTag (13018, `Plots::GetFlagAreaLocationTag` 0x0075C6C0): the tag of the area the flag
    /// sends the player to, "" for none. The journal entry the flag files keeps it.
    pub area_location_tag: String,
    /// Its PlotFlagOfferID (13024, `Plots::GetFlagOfferID` 0x0075C830), "" for none: the offer the journal entry the
    /// flag files keeps.
    pub offer_id: String,
}

impl PlotData {
    /// The flag of that id as the file lists it, the first of two with one id (`Plots::FindFlagStruct` 0x0075C250):
    /// none for a flag the plot does not list, which a set never stores.
    pub fn flag(&self, id: i32) -> Option<&PlotFlagData> {
        self.flags.iter().find(|f| f.id == id)
    }

    /// Whether the plot is a quest heading.
    pub fn is_group(&self) -> bool {
        self.entry_type == PLOT_GROUP_TYPE
    }
}

/// One `.plo` resource as the host lists it: its name ("plt_aoa100pt_darkspawn_gens.plo") and the plot it holds. The
/// name decides which of two files of one GUID the manager keeps
/// ([`crate::world::plots::manager::PlotManager::load_plot_resources`]).
#[derive(Clone, Debug)]
pub struct PlotFile {
    pub resource: String,
    pub plot: std::sync::Arc<PlotData>,
}

/// What a flag is to its plot: kept as a bit, or answered by the plot's script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlagKind {
    /// 127 and below (negative ids included, as the exe's signed compare takes them): a bit of the plot's words.
    Stored,
    /// 128 and up: nothing is kept; the script answers a read, and a plot script hears it as int 4 = 1.
    Defined,
}

impl FlagKind {
    pub fn of(flag: i32) -> Self {
        if flag >= FIRST_DEFINED {
            Self::Defined
        } else {
            Self::Stored
        }
    }
}

/// A plot's stored flags for the party: flag n is bit n mod 32 of word n div 32 (`Plots::GetStoredFlag` 0x0075BC70,
/// `Plots::SetStoredFlag` 0x0075BC40). The four words are what a save keeps for the plot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StoredFlags(pub [u32; 4]);

impl StoredFlags {
    /// Whether the flag is set; false for any flag outside 0 to 127 (the read takes the word index unsigned and answers
    /// false past word 3).
    pub fn get(&self, flag: i32) -> bool {
        Self::bit(flag).is_some_and(|(word, bit)| self.0[word] & bit != 0)
    }

    /// The flag's bit set or cleared; nothing for a flag outside 0 to 127, which has no bit.
    pub fn set(&mut self, flag: i32, value: bool) {
        if let Some((word, bit)) = Self::bit(flag) {
            if value {
                self.0[word] |= bit;
            } else {
                self.0[word] &= !bit;
            }
        }
    }

    fn bit(flag: i32) -> Option<(usize, u32)> {
        (0..FIRST_DEFINED)
            .contains(&flag)
            .then(|| ((flag / 32) as usize, 1u32 << (flag % 32)))
    }
}

/// Whether plots of this entry type are codex articles (`Plots::IsCodexType` 0x0075BCB0: plottypes' IsCodex cell
/// non-zero).
pub fn is_codex_type(data: Option<&dyn Data>, entry_type: i32) -> bool {
    plot_type_cell_set(data, "IsCodex", entry_type)
}

/// Whether plots of this entry type are tutorial pages (`Plots::IsTutorialType` 0x0075BCF0: plottypes' IsTutorial cell
/// non-zero).
pub fn is_tutorial_type(data: Option<&dyn Data>, entry_type: i32) -> bool {
    plot_type_cell_set(data, "IsTutorial", entry_type)
}

/// Whether the entry type's plottypes cell of `column` is non-zero; false where the host has no such cell.
fn plot_type_cell_set(data: Option<&dyn Data>, column: &str, entry_type: i32) -> bool {
    data.and_then(|d| d.m2da_int(PLOT_TYPES, column, entry_type, ""))
        .is_some_and(|n| n != 0)
}
