//! Journal, quest, codex, and map pin views.

use super::text::flag;

/// A world map pin (`WorldMap.PrimaryMap.Locations.<n>.*`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PinView {
    pub name: String,
    pub tooltip: String,
    pub tag: String,
    pub area: String,
    pub kind: i32,
    /// 1 not active, 2 active, 3 greyed out, 4 unlockable, 5 completed, 6 destroyed.
    pub state: i32,
    pub x: i32,
    pub y: i32,
    /// `RecentlyActivated` (`MapLocation` +0x1A8, a bool attribute the constructor 0x007F7AE0 names): the pin's first
    /// activation not yet shown. The world map's movie flashes the pin while it is set and writes it back clear.
    pub recently_activated: bool,
}

/// A quest as the journal lists it (`Journal.PlotList.<n>.*`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuestView {
    pub resref: String,
    pub parent: String,
    pub group: String,
    pub name: String,
    pub description: String,
    pub completed: bool,
    pub updated: bool,
    /// `AreaTag` (the entry's +0x100, `JournalEntry` 0x006EBD60): the area the quest sends the player to, which the
    /// area and world maps read of the active quest (`Journal.ActivePlot.AreaTag`) to mark it.
    pub area: String,
    /// `OfferId` (the entry's +0x180).
    pub offer_id: String,
}

/// A quest group (`Journal.PlotGroups.<n>.*`), a plot of the group type: the journal's own record
/// (`PlotGroup::PlotGroup` 0x006EC420 names ResRef, Name, the two Expanded flags and Priority).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GroupView {
    pub resref: String,
    pub name: String,
    /// `Priority`, an unsigned 16-bit attribute: its text is the number as `Convert::Uint16ToString` (0x006F4E40) gives
    /// it, so a group no quest was yet filed under reads 65535.
    pub priority: u16,
    /// `ExpandedInCurrentQuests` and `ExpandedInCompletedQuests`: whether the journal shows the group open in each
    /// list, which the movie writes as the player opens and closes it and a save keeps (0x408F, 0x4090).
    pub expanded_in_current: bool,
    pub expanded_in_completed: bool,
}

/// A codex entry (`...CodexList.<n>.*`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CodexView {
    pub resref: String,
    pub name: String,
    pub locked: bool,
    pub updated: bool,
    pub index: i32,
    pub descriptions: Vec<String>,
}

/// A codex group (`Journal.CodexGroups.<n>.*`), a row of plottypes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CodexGroupView {
    pub group: i32,
    pub name: String,
    pub entries: Vec<CodexView>,
}

/// What the journal screen reads (`Journal.*`), made while it is up.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JournalView {
    pub plots: Vec<QuestView>,
    pub completed: Vec<QuestView>,
    pub groups: Vec<GroupView>,
    pub codex: Vec<CodexGroupView>,
    /// `ActivePlot` is read by both maps independently of the Journal's list.
    pub active: Option<QuestView>,
    /// The conversation history (`Journal.Conversations`), the journal's records as it keeps them (`World`'s
    /// `journal.conversations`, newest first): each line its speaker's name id, its text's id and whether it is the
    /// player's.
    pub conversations: Vec<Vec<[u32; 3]>>,
}

impl QuestView {
    pub fn field(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["ResRef"] => Some(self.resref.clone()),
            ["ParentPlot"] => Some(self.parent.clone()),
            ["PlotGroup"] => Some(self.group.clone()),
            ["Name" | "Title"] => Some(self.name.clone()),
            ["Description"] => Some(self.description.clone()),
            ["Completed"] => Some(flag(self.completed)),
            ["Updated"] => Some(flag(self.updated)),
            ["AreaTag"] => Some(self.area.clone()),
            ["OfferId"] => Some(self.offer_id.clone()),
            _ => None,
        }
    }
}
