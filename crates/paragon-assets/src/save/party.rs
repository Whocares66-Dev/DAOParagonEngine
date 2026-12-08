use super::{SavedCreature, SavedItem};

/// The plot manager's flags of one plot: its GUID and the four words of 32 flags.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SavedPlot {
    pub guid: String,
    pub words: [u32; 4],
}

/// The picker's status of a save that has none: PP_GUI_STATUS_USE, the engine's default (DAOLib Savegame.h).
fn picker_default() -> i32 {
    2
}

/// The party (`PRTY`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedParty {
    pub id: u32,
    /// The members of the pool other than the hero.
    pub pool: Vec<SavedCreature>,
    /// The one backpack, the plot items and the purse (copper).
    pub backpack: Vec<SavedItem>,
    pub plot_items: Vec<SavedItem>,
    pub money: i32,
    /// MaxItems (16226) of the backpack's list, None where the record has none (0x007CA990, as the placeable's).
    pub max_items: Option<i32>,
    pub recipes: Vec<i32>,
    pub selected: u32,
    pub leader: u32,
    pub approval: Vec<(i32, i32)>,
    /// Each approval record's description (APRV's Desc), a string reference, by follower id; a record without one is
    /// absent.
    #[serde(default)]
    pub approval_desc: Vec<(i32, u32)>,
    /// The party picker's status, the scripts' PP_GUI_STATUS (PRTY field 16274: 0 no use, 1 read only, 2 use), which
    /// the HUD's Change Party button reads; 2 where a save has none (the engine's default, DAOLib Savegame.h).
    #[serde(default = "picker_default")]
    pub picker_gui_status: i32,
    /// HoldPositions (16293) and RunInDriveMode (16294), None where the save lacks the field (`CCParty::Load`
    /// 0x00637D50 leaves the party's value then).
    #[serde(default)]
    pub hold_positions: Option<bool>,
    #[serde(default)]
    pub run_in_drive_mode: Option<bool>,
    /// The party's QuickbarLocked (16292) and AutoLevelDefault (16291), which `CCParty::Load` (0x00637D50) takes as
    /// true only for the byte 1, and only where the field is present.
    #[serde(default)]
    pub quickbar_locked: Option<bool>,
    #[serde(default)]
    pub auto_level_default: Option<bool>,
    /// The backpack's sort (SavegamePartyBackpackSort 16299: 0 by type, 1 by name, 2 newest first), 0 where absent.
    #[serde(default)]
    pub backpack_sort: i32,
    /// The quick bar's expansion (SavegameQbarExpansionValue 16310, the party's QuickbarExpandValue): the pixels its
    /// handle is dragged past the 14 slots, 0 where absent.
    #[serde(default)]
    pub quickbar_expand: f32,
    /// The stored items (SavegamePartyItemStorageList 16288, CCParty +0x434), by item id.
    #[serde(default)]
    pub stored_items: Vec<SavedStoredItem>,
    /// The ids of the items newly acquired (SavegamePartyNewItemList 16290: the backpack's and the plot items' with
    /// item +0x620 set, `CCParty::WriteToSave` 0x006343A0).
    #[serde(default)]
    pub new_items: Vec<u32>,
    pub plots: Vec<SavedPlot>,
    pub seen_lines: Vec<u32>,
    /// The journal's unread codex entries (SavegameJournalUnreadCodexList 16521, PLMR field 0x4089), as the plot
    /// manager writes them (0x0075CE00): wide strings, kept as the save has them.
    #[serde(default)]
    pub unread_codex: Vec<String>,
}

/// An item the party took from a member or from its backpack (`StoreFollowerInventory`, `StorePartyInventory`) and
/// where it goes back: a `PTIT` of 16288 (item 16284, owner 16285, slot 16286, weapon set 16287).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SavedStoredItem {
    pub item: u32,
    pub owner: u32,
    pub slot: u32,
    pub weapon_set: u32,
}
