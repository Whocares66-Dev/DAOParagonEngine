//! The journal: what the player has been told of the story. The quests in progress and done, the parts of quests
//! waiting for their quest to be listed (the orphans), the quest headings (the groups), the active quest, the story
//! text, the objects the map points to for each plot (the destinations), the last conversations, and the codex
//! (codex.rs).
//!
//! The journal decides nothing about flags: a flag set TRUE tells it what changed (told.rs), and a load replays a save
//! through the same rules (saves.rs). What happens to a quest, in order:
//! 1. Its first flag with journal text files it ([`Journal::update_entry`]): at the end of the quests in progress,
//!    under its group if its parent is a heading, the active quest if there was none; then each orphan whose parent it
//!    is is filed after it. A part whose quest is not listed yet waits among the orphans ([`Journal::add_entry`]).
//! 2. A later flag with text, found by the quest's name, replaces its text and marks it updated.
//! 3. A flag that ends it completes it ([`Journal::complete_plot`]): a quest with no parent moves to the completed
//!    quests with every listed part under it; a part is only marked.
//!
//! It stands for the exe's `Journal` (0x1EC bytes at `CCModule+0x490`, made by `Journal::Journal` 0x006F6350) and its
//! `JournalEntry` (0x1A8) and `PlotGroup` (0xE4): `UpdateEntry` 0x006F5040, `AddEntry` 0x006F1CF0, `CompletePlot`
//! 0x006F5380, `CompletePlotGroup` 0x006F5DA0, `RemovePlot` 0x006EF5E0, `SetActivePlot` 0x006F4080,
//! `FindEntryIndexByName` 0x006EB9B0, `FindEntryIndexByResRef` 0x006EBA40, `IsInPlotList` 0x006EBB70,
//! `IsInCompletedPlots` 0x006EBBF0, `IsInPlotGroups` 0x006EBAC0, `AddPlotGroup` 0x006F1DF0,
//! `PlotGroup::AssignIdIfUnset` 0x006EB5C0, `AddPlotDestination` 0x006F6130, the destination's removal 0x006F58E0,
//! `SetStoryText` 0x006EAF40, `SetStoryPlot` 0x0064DBA0, the conversation records (`BeginConversationRecord`
//! 0x006F4A40, `AddConversationLine` 0x006F25E0, `AddPlayerConversationLine` 0x006F26B0) and `WriteToSave` 0x006ED770.
//! The shown lists the exe rebuilds from the destinations and the givers (`RebuildPlotDestinations` 0x006F20E0,
//! `RebuildPlotGivers` 0x006F1FE0) are made when the map asks (gui/panels/map.rs).

use crate::world::codex;
use crate::world::worldmap::NO_STRING;

/// The talk table's text of a string id: what a name compare and the completion event's name need.
pub type TalkText<'a> = &'a dyn Fn(u32) -> String;

/// A journal entry: one quest's line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JournalEntry {
    pub resref: String,
    /// The parent quest's resref, "" for none or when the parent is a heading (then it is the group).
    pub parent: String,
    /// The heading the quest is filed under, "" for none.
    pub group: String,
    pub completed: bool,
    /// The quest's name (a string id), none where the plot's name has no text: the entry is then named by its resref.
    pub title: Option<u32>,
    /// The text of the last flag set.
    pub text: Option<u32>,
    /// The name's and the text's own strings (each `LocString`'s literal), "" for none: what a save's entry carries
    /// beside the string ids (`Journal::ReadFromSave` 0x006F7290 reads each string whole) and the next save writes
    /// back (`Journal::WriteToSave` 0x006ED770). An entry with a name of its own is named by it (`EntryName`). An own
    /// string that is empty is not kept apart from none.
    pub title_string: String,
    pub text_string: String,
    /// Changed since the player last looked (the journal screen marks it). A save keeps it for the quests in progress
    /// only ([`Journal::write_to_save`]).
    pub updated: bool,
    /// The tag of the area the quest sends the player to, "" for none.
    pub area: String,
    /// The offer the entry keeps (`OfferId`, +0x180), "" for none.
    pub offer_id: String,
}

/// A quest heading of the journal: its resref, its name, and the values a save keeps of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlotGroup {
    pub resref: String,
    /// Its name's string id: the one `AddPlotGroup` was last given for it, [`NO_STRING`] for none (a save keeps no
    /// name).
    pub name: u32,
    /// Its order among the headings: [`PLOT_GROUP_UNSET`] until a quest is first filed under it, then the next number
    /// ([`Journal::assign_id_if_unset`]), or what a save gives it.
    pub priority: u16,
    pub open_in_current: bool,
    pub open_in_completed: bool,
}

/// A heading's Priority before one is given (`PlotGroup::PlotGroup` 0x006EC420 stores 0xFFFF), and the counter's start
/// (`g_plotGroupLastId` 0x00C04410 holds FF FF in the exe, and a load resets it to that, 0x006F7326).
pub const PLOT_GROUP_UNSET: u16 = 0xFFFF;

/// The name of the heading with no resref, the quests filed under no group: "Unsorted Quests" in the core's talk table,
/// the string `LoadPlotResources` (0x0075DB80) gives `AddPlotGroup("", ...)` after the last plot (0x0075E255).
pub const UNSORTED_QUESTS_NAME: u32 = 0x557F7;

/// How many conversations the journal keeps (Journal's constructor 0x006F6350 stores 0x19 at +0x1E8, 0x006F6577).
pub(crate) const JOURNAL_CONVERSATIONS: usize = 25;

impl PlotGroup {
    /// A new heading (`PlotGroup::PlotGroup` 0x006EC420): open in both lists, its Priority unset.
    pub fn new(resref: &str, name: u32) -> Self {
        Self {
            resref: resref.to_owned(),
            name,
            priority: PLOT_GROUP_UNSET,
            open_in_current: true,
            open_in_completed: true,
        }
    }
}

/// The journal.
#[derive(Clone, Debug)]
pub struct Journal {
    /// The quests in progress (`PlotList`), in the order filed.
    pub in_progress: Vec<JournalEntry>,
    /// The quests done (`CompletedPlots`), in the order completed.
    pub completed: Vec<JournalEntry>,
    /// The parts filed before their quest (the unbound list at +0x90): no screen shows them; a save keeps them.
    pub orphans: Vec<JournalEntry>,
    /// The quest headings (`PlotGroups`): every plot of the heading type, the heading "" and those a save names.
    pub groups: Vec<PlotGroup>,
    /// The resref of the active quest, a quest in progress or "" (`ActivePlot`; the map's pins are the active quest's).
    pub active_quest: String,
    /// The resref of the plot whose flags tell the story (`SetStoryPlot`, read by `Journal::GetStoryPlotResRef`
    /// 0x0075BC10), "" for none. A save does not keep it.
    pub story_plot: String,
    /// The story text: the journal text of the last flag set of the story plot, `u32::MAX` for none. A save's record
    /// shows it.
    pub story_text: u32,
    /// The story text's own string (the `LocString`'s literal at +0x1A4), "" for none: a save's, read and written with
    /// the string id (`Journal::ReadFromSave` 0x006F7290, `Journal::WriteToSave` 0x006ED770), and gone when a flag
    /// sets the story text anew ([`Journal::set_story_text`]).
    pub story_text_string: String,
    /// The plot destinations: for each tag the map points to, in the tags' order, the GUIDs of the plots that point
    /// there in the order they were added (`PlotDestinationMap` at +0x118).
    pub destinations: Vec<(String, Vec<String>)>,
    /// The conversations the journal remembers, the newest first, each its lines as `[speaker's name strref (0 for the
    /// player's), line strref, reply]`.
    pub conversations: Vec<Vec<[u32; 3]>>,
    /// The codex's groups and entries (world/codex.rs).
    pub codex: codex::Codex,
    /// The last Priority given a heading (`g_plotGroupLastId`). The exe keeps it for the process, so a new game after a
    /// load goes on from the loaded one's; here each journal starts it afresh. The headings keep the order they were
    /// first filed under either way, which is what the journal screen sorts by.
    pub plot_group_last_id: u16,
}

impl Default for Journal {
    fn default() -> Self {
        Self {
            in_progress: Vec::new(),
            completed: Vec::new(),
            orphans: Vec::new(),
            groups: Vec::new(),
            active_quest: String::new(),
            story_plot: String::new(),
            story_text: u32::MAX,
            story_text_string: String::new(),
            destinations: Vec::new(),
            conversations: Vec::new(),
            codex: codex::Codex::default(),
            plot_group_last_id: PLOT_GROUP_UNSET,
        }
    }
}

/// An entry's name as `LocString::operator==` (0x004D1F00) compares it: by string id where both have one with text,
/// else by text; a plot whose name has no text is named by its resref (`SetPlotFlag` makes the name a literal of it,
/// 0x0075FE83..0x0075FEAC). A name with a string of its own ([`JournalEntry::title_string`]) is a literal, compared
/// and read by that string whatever its id (`LocString::GetText` 0x004D1EB0 looks no literal up).
enum EntryName {
    Talk(u32),
    Literal(String),
}

impl EntryName {
    fn of(entry: &JournalEntry, text: TalkText) -> Self {
        if !entry.title_string.is_empty() {
            return Self::Literal(entry.title_string.clone());
        }
        match entry.title {
            Some(id) if !text(id).is_empty() => Self::Talk(id),
            _ => Self::Literal(entry.resref.clone()),
        }
    }

    fn text(self, text: TalkText) -> String {
        match self {
            Self::Talk(id) => text(id),
            Self::Literal(literal) => literal,
        }
    }

    fn same(self, other: Self, text: TalkText) -> bool {
        match (self, other) {
            (Self::Talk(a), Self::Talk(b)) => a == b,
            (a, b) => a.text(text) == b.text(text),
        }
    }
}

impl Journal {
    /// `Journal::UpdateEntry` (0x006F5040): a quest told of a flag with journal text, found by its name: nothing where
    /// the name is among the completed quests; the text replaced, its string id and its own string together, and the
    /// entry marked updated where it is in progress; else filed anew. So two plots that share a name share an entry, as
    /// in the game.
    pub fn update_entry(&mut self, entry: JournalEntry, text: TalkText) {
        if self.find_by_name(&self.completed, &entry, text).is_some() {
            return;
        }
        match self.find_by_name(&self.in_progress, &entry, text) {
            Some(at) => {
                let found = &mut self.in_progress[at];
                found.text = entry.text;
                found.text_string = entry.text_string;
                found.updated = true;
            }
            None => self.file_entry(entry, text),
        }
    }

    /// A part whose quest is not listed yet put among the orphans (`Journal::AddEntry` 0x006F1CF0): its resref, name,
    /// text, parent, area tag and offer; never a group, Completed or Updated (AddEntry sets those six alone). The name
    /// and the text are each a whole string, its id and its own string.
    pub fn add_entry(&mut self, entry: JournalEntry) {
        self.orphans.push(JournalEntry {
            resref: entry.resref,
            title: entry.title,
            text: entry.text,
            title_string: entry.title_string,
            text_string: entry.text_string,
            parent: entry.parent,
            area: entry.area,
            offer_id: entry.offer_id,
            ..Default::default()
        });
    }

    /// Part of `Journal::CompletePlot` (0x006F5380): the quest found by its resref exactly among the quests in
    /// progress; none found, nothing. It is marked Completed. A part (it has a parent) is only marked: it stays, and
    /// nothing is sent (0x006F541B). A quest with no parent moves to the end of the completed quests with every quest
    /// in progress whose chain of listed parents ends at it, in their order, each with Updated cleared; the active
    /// quest is cleared only when it is this quest itself (0x006F5652). Answers the quest's name text when it moved:
    /// the string the module's `EVENT_TYPE_PLOT_COMPLETED` carries, sent by the caller that asks for it.
    pub fn complete_plot(&mut self, resref: &str, text: TalkText) -> Option<String> {
        let at = Self::find_entry_index_by_resref(&self.in_progress, resref)?;
        self.in_progress[at].completed = true;
        if !self.in_progress[at].parent.is_empty() {
            return None;
        }
        let name = EntryName::of(&self.in_progress[at], text).text(text);
        let root = self.in_progress[at].resref.clone();
        let under_root: Vec<bool> = (0..self.in_progress.len())
            .map(|i| self.in_progress[self.root_of(i)].resref.eq_ignore_ascii_case(&root))
            .collect();
        let mut moving = under_root.into_iter();
        let (done, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.in_progress)
            .into_iter()
            .partition(|_| moving.next().unwrap_or(false));
        self.in_progress = rest;
        if self.active_quest == root {
            self.active_quest.clear();
        }
        self.completed
            .extend(done.into_iter().map(|e| JournalEntry { updated: false, ..e }));
        Some(name)
    }

    /// Whether `entry` is a sub-part whose parent quest is already listed in `completed`.
    pub(crate) fn is_completed_descendant(&self, entry: &JournalEntry) -> bool {
        !entry.parent.is_empty()
            && !self.has_group(&entry.parent)
            && self
                .completed
                .iter()
                .any(|e| e.resref.eq_ignore_ascii_case(&entry.parent))
    }

    /// Files a saved completed sub-part directly into `completed` (with `updated` cleared and its saved
    /// `completed` flag preserved) when its parent quest is already in `completed`.
    pub(crate) fn file_completed_entry(&mut self, entry: JournalEntry, text: TalkText) {
        if self.find_by_name(&self.completed, &entry, text).is_some() {
            return;
        }
        if let Some(at) = Self::find_entry_index_by_resref(&self.in_progress, &entry.resref) {
            self.in_progress.remove(at);
            if self.active_quest == entry.resref {
                self.active_quest.clear();
            }
        }
        self.completed.push(JournalEntry {
            updated: false,
            ..entry
        });
    }

    /// Moves a saved completed sub-part still in `in_progress` (for example whose parent was absent from the save)
    /// into `completed` with `updated` cleared.
    pub(crate) fn move_in_progress_to_completed(&mut self, resref: &str) {
        let Some(at) = Self::find_entry_index_by_resref(&self.in_progress, resref) else {
            return;
        };
        let entry = self.in_progress.remove(at);
        if self.active_quest == entry.resref {
            self.active_quest.clear();
        }
        self.completed.push(JournalEntry {
            updated: false,
            ..entry
        });
    }

    /// A quest taken out of the journal (`Journal::RemovePlot` 0x006EF5E0): the first entry of that resref, exactly,
    /// from each of the three lists; the active quest is not looked at. Answers whether any was there.
    pub fn remove_plot(&mut self, resref: &str) -> bool {
        let mut removed = false;
        for list in [&mut self.in_progress, &mut self.completed, &mut self.orphans] {
            if let Some(at) = Self::find_entry_index_by_resref(list, resref) {
                list.remove(at);
                removed = true;
            }
        }
        removed
    }

    /// The active quest set (`Journal::SetActivePlot` 0x006F4080): cleared, then the quest in progress of that resref,
    /// exactly, where there is one. The exe then rebuilds the map's pins, which here are made when the map asks.
    pub fn set_active_plot(&mut self, resref: &str) {
        self.active_quest.clear();
        if !resref.is_empty() && self.is_in_plot_list(resref) {
            self.active_quest = resref.to_owned();
        }
    }

    /// Whether a quest of that resref, exactly, is in progress (`Journal::IsInPlotList` 0x006EBB70).
    pub fn is_in_plot_list(&self, resref: &str) -> bool {
        Self::find_entry_index_by_resref(&self.in_progress, resref).is_some()
    }

    /// Whether a quest of that resref, exactly, is done (`Journal::IsInCompletedPlots` 0x006EBBF0).
    pub fn is_in_completed_plots(&self, resref: &str) -> bool {
        Self::find_entry_index_by_resref(&self.completed, resref).is_some()
    }

    /// The first entry of the list whose resref is the one given, exactly (`Journal::FindEntryIndexByResRef`
    /// 0x006EBA40).
    pub fn find_entry_index_by_resref(list: &[JournalEntry], resref: &str) -> Option<usize> {
        list.iter().position(|e| e.resref == resref)
    }

    /// Whether a name is one of the headings (`Journal::IsInPlotGroups` 0x006EBAC0, ignoring case).
    pub fn has_group(&self, name: &str) -> bool {
        self.groups.iter().any(|g| g.resref.eq_ignore_ascii_case(name))
    }

    /// A heading named (`Journal::AddPlotGroup` 0x006F1DF0): the heading of that resref, found ignoring case, given the
    /// name, or a new one appended.
    pub fn add_plot_group(&mut self, resref: &str, name: u32) -> &mut PlotGroup {
        let at = if let Some(at) = self.groups.iter().position(|g| g.resref.eq_ignore_ascii_case(resref)) {
            self.groups[at].name = name;
            at
        } else {
            self.groups.push(PlotGroup::new(resref, name));
            self.groups.len() - 1
        };
        &mut self.groups[at]
    }

    /// A heading numbered when a quest is first filed under it (`PlotGroup::AssignIdIfUnset` 0x006EB5C0): a heading
    /// whose Priority is unset takes the counter plus 1, as a 16-bit number (0x006EB5DB), so the first heading filed
    /// under is 0.
    pub fn assign_id_if_unset(&mut self, group: &str) {
        let Some(g) = self.groups.iter_mut().find(|g| g.resref.eq_ignore_ascii_case(group)) else {
            return;
        };
        if g.priority == PLOT_GROUP_UNSET {
            self.plot_group_last_id = self.plot_group_last_id.wrapping_add(1);
            g.priority = self.plot_group_last_id;
        }
    }

    /// One heading of a save (`Journal::ReadFromSave` 0x006F7290): added with no name, its Priority and open flags set,
    /// and the counter raised to its Priority when the counter is unset or below it (0x006F7461..0x006F748F).
    pub fn read_plot_group_from_save(
        &mut self,
        resref: &str,
        priority: u16,
        open_in_current: bool,
        open_in_completed: bool,
    ) {
        let group = self.add_plot_group(resref, NO_STRING);
        group.priority = priority;
        group.open_in_current = open_in_current;
        group.open_in_completed = open_in_completed;
        let last = self.plot_group_last_id;
        if last == PLOT_GROUP_UNSET || (priority != PLOT_GROUP_UNSET && priority > last) {
            self.plot_group_last_id = priority;
        }
    }

    /// A plot points the map at a tag (`Journal::AddPlotDestination` 0x006F6130): its GUID pushed under the tag, even
    /// where the tag holds it already; a new tag takes its place in the tags' order (code unit by code unit, case kept,
    /// as the map's `lower_bound` 0x006EE3E0 compares). An empty tag adds nothing.
    pub fn add_plot_destination(&mut self, tag: &str, guid: &str) {
        if tag.is_empty() {
            return;
        }
        if let Some(at) = self.destinations.iter().position(|(t, _)| t == tag) {
            self.destinations[at].1.push(guid.to_owned());
        } else {
            let place = self
                .destinations
                .partition_point(|(t, _)| t.encode_utf16().lt(tag.encode_utf16()));
            self.destinations.insert(place, (tag.to_owned(), vec![guid.to_owned()]));
        }
    }

    /// A plot stops pointing the map at a tag (0x006F58E0): every copy of its GUID taken from the tag, and a tag left
    /// with none leaves the map. The exe then clears the destination byte of the tag's objects
    /// (`CCObject::SetPlotDestination` 0x0069F1E0); here an object is a destination by its tag being in the map, so the
    /// tag's leaving is the clearing.
    pub fn remove_plot_destination(&mut self, tag: &str, guid: &str) {
        if let Some(at) = self.destinations.iter().position(|(t, _)| t == tag) {
            self.destinations[at].1.retain(|g| g != guid);
            if self.destinations[at].1.is_empty() {
                self.destinations.remove(at);
            }
        }
    }

    /// The story text set anew, as `Journal::SetStoryText` (0x006EAF40) assigns the `LocString` it is given whole. The
    /// string is a talk-table one here (a plot flag's journal text, the one string the story plot's flags give it), so
    /// the own string a save left goes with the id it came with.
    pub fn set_story_text(&mut self, strref: u32) {
        self.story_text = strref;
        self.story_text_string.clear();
    }

    /// A save's conversation records (newest first) replayed (`Journal::ReadFromSave` 0x006F7290, 0x006F7FCF on): from
    /// the oldest, a record with no lines skipped, so a load keeps at most 25 and none empty.
    pub fn read_conversations_from_save(&mut self, records: &[Vec<[u32; 3]>]) {
        for record in records.iter().rev().filter(|r| !r.is_empty()) {
            self.begin_conversation();
            for &[speaker, text, reply] in record {
                if reply != 0 {
                    self.add_player_line(text);
                } else {
                    self.add_conversation_line(speaker, text);
                }
            }
        }
    }

    /// A conversation begins (`Journal::BeginConversationRecord` 0x006F4A40): a new record at the front, the oldest let
    /// go past 25.
    pub fn begin_conversation(&mut self) {
        self.conversations.insert(0, Vec::new());
        self.conversations.truncate(JOURNAL_CONVERSATIONS);
    }

    /// A line shown (`Journal::AddConversationLine` 0x006F25E0): the speaker's name strref and the line's, added to the
    /// newest record. Nothing is added with no record.
    pub fn add_conversation_line(&mut self, speaker: u32, text: u32) {
        if let Some(record) = self.conversations.first_mut() {
            record.push([speaker, text, 0]);
        }
    }

    /// A reply taken (`Journal::AddPlayerConversationLine` 0x006F26B0): the player's line, speaker 0 and the reply flag
    /// set.
    pub fn add_player_line(&mut self, text: u32) {
        if let Some(record) = self.conversations.first_mut() {
            record.push([0, text, 1]);
        }
    }

    /// The three quest lists as a save writes them (`Journal::WriteToSave` 0x006ED770), each in its order: the quests
    /// in progress with each entry's Updated and offer, the completed quests and the orphans without them.
    pub fn write_to_save(&self) -> [Vec<JournalWritten<'_>>; 3] {
        fn bare(list: &[JournalEntry]) -> Vec<JournalWritten<'_>> {
            list.iter()
                .map(|entry| JournalWritten {
                    entry,
                    updated: None,
                    offer_id: None,
                })
                .collect()
        }
        let in_progress = self
            .in_progress
            .iter()
            .map(|entry| JournalWritten {
                entry,
                updated: Some(entry.updated),
                offer_id: Some(entry.offer_id.as_str()),
            })
            .collect();
        [in_progress, bare(&self.completed), bare(&self.orphans)]
    }

    /// The new-entry branch of `UpdateEntry`: a parent that is a heading becomes the entry's group, numbered if it has
    /// no number; any other parent stays its parent. The entry is appended to the quests in progress, made the active
    /// quest if there is none, and then each orphan whose parent is this resref (ignoring case, 0x006F52A5) is filed
    /// through `UpdateEntry` itself (its group "", Completed 0, Updated 1) and only then taken off the orphans; the
    /// sweep's index does not move after a removal (0x006F5350), so an orphan that moved up during a nested sweep is
    /// passed by, as in the exe.
    fn file_entry(&mut self, mut entry: JournalEntry, text: TalkText) {
        if !entry.parent.is_empty() && self.has_group(&entry.parent) {
            entry.group = std::mem::take(&mut entry.parent);
            self.assign_id_if_unset(&entry.group);
        }
        let resref = entry.resref.clone();
        self.in_progress.push(entry);
        if self.active_quest.is_empty() {
            self.set_active_plot(&resref);
        }
        let mut at = 0;
        while at < self.orphans.len() {
            if !self.orphans[at].parent.eq_ignore_ascii_case(&resref) {
                at += 1;
                continue;
            }
            let part = self.orphans[at].clone();
            self.update_entry(
                JournalEntry {
                    group: String::new(),
                    completed: false,
                    updated: true,
                    ..part.clone()
                },
                text,
            );
            if let Some(i) = self.orphans.iter().position(|e| *e == part) {
                self.orphans.remove(i);
            }
        }
    }

    /// The first entry of the list of the same name (`Journal::FindEntryIndexByName` 0x006EB9B0), from the front.
    #[expect(
        clippy::unused_self,
        reason = "Journal::FindEntryIndexByName is the journal's member in the exe, its this unread there too"
    )]
    fn find_by_name(&self, list: &[JournalEntry], entry: &JournalEntry, text: TalkText) -> Option<usize> {
        list.iter()
            .position(|e| EntryName::of(e, text).same(EntryName::of(entry, text), text))
    }

    /// The entry at the top of an entry's chain of parents in progress (each found by resref, exactly). The exe's walk
    /// has no bound; this one stops after as many steps as there are entries, so a list that names an entry its own
    /// ancestor cannot hang the game.
    fn root_of(&self, mut at: usize) -> usize {
        for _ in 0..self.in_progress.len() {
            match Self::find_entry_index_by_resref(&self.in_progress, &self.in_progress[at].parent) {
                Some(parent) => at = parent,
                None => break,
            }
        }
        at
    }
}

/// A journal entry as `Journal::WriteToSave` (0x006ED770) writes it: the fields every list writes, and the two only the
/// quests in progress write, Updated (0x409C) and the offer (0x409D): `None` in the other two lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalWritten<'a> {
    pub entry: &'a JournalEntry,
    pub updated: Option<bool>,
    pub offer_id: Option<&'a str>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A talk table with one string, id 7.
    fn talk(id: u32) -> String {
        if id == 7 { "Seven".to_owned() } else { String::new() }
    }

    /// Each quest in progress: its resref, its text's id and own string, and whether it is marked updated.
    fn told(journal: &Journal) -> Vec<(&str, Option<u32>, &str, bool)> {
        journal
            .in_progress
            .iter()
            .map(|e| (e.resref.as_str(), e.text, e.text_string.as_str(), e.updated))
            .collect()
    }

    fn named(resref: &str, title: Option<u32>, title_string: &str) -> JournalEntry {
        JournalEntry {
            resref: resref.into(),
            title,
            title_string: title_string.into(),
            ..Default::default()
        }
    }

    /// `LocString::operator==` (0x004D1F00) compares two names by their text where either is a literal, and
    /// `LocString::GetText` (0x004D1EB0) gives a literal its own string: an entry whose name has a string of its own
    /// is found by that string, by another literal of it and by a talk-table name of the same text, and not by its
    /// resref. `Journal::UpdateEntry` (0x006F5040) then replaces the found entry's text whole, the string id and the
    /// own string together.
    #[test]
    fn an_entry_named_by_a_string_of_its_own_is_found_by_it_and_takes_the_new_text_whole() {
        let mut journal = Journal::default();
        journal.update_entry(
            JournalEntry {
                text: Some(1),
                text_string: "first told".into(),
                ..named("a", None, "Seven")
            },
            &talk,
        );
        // Another plot whose name is the same literal shares the entry.
        journal.update_entry(
            JournalEntry {
                text: Some(2),
                text_string: "told again".into(),
                ..named("b", None, "Seven")
            },
            &talk,
        );
        assert_eq!(told(&journal), [("a", Some(2), "told again", true)]);
        // So does one named by the talk-table string of that text; its text has no string of its own.
        journal.update_entry(
            JournalEntry {
                text: Some(3),
                ..named("c", Some(7), "")
            },
            &talk,
        );
        assert_eq!(told(&journal), [("a", Some(3), "", true)]);
        // The literal names the entry, not its resref: a plot whose name is the text "a" is another quest.
        journal.update_entry(named("d", None, "a"), &talk);
        assert_eq!(journal.in_progress.len(), 2);
        // The name the completion event carries is the literal.
        assert_eq!(journal.complete_plot("a", &talk).as_deref(), Some("Seven"));
        assert_eq!(journal.completed[0].title_string, "Seven");
    }

    /// `Journal::AddEntry` (0x006F1CF0) keeps the name and the text of a part that waits for its quest as whole
    /// strings, each id with the string of its own, and no group, Completed or Updated.
    #[test]
    fn a_waiting_part_keeps_its_name_and_text_whole() {
        let mut journal = Journal::default();
        journal.add_entry(JournalEntry {
            parent: "quest".into(),
            group: "group".into(),
            completed: true,
            updated: true,
            text: Some(9),
            text_string: "own text".into(),
            ..named("part", Some(7), "own name")
        });
        assert_eq!(
            journal.orphans,
            [JournalEntry {
                parent: "quest".into(),
                text: Some(9),
                text_string: "own text".into(),
                ..named("part", Some(7), "own name")
            }]
        );
    }

    /// `Journal::SetStoryText` (0x006EAF40) assigns the story text whole: a flag's talk-table string leaves nothing of
    /// the own string a save's story text came with.
    #[test]
    fn a_story_text_set_anew_drops_the_string_of_its_own() {
        let mut journal = Journal {
            story_text: 11,
            story_text_string: "a save's own".into(),
            ..Default::default()
        };
        journal.set_story_text(12);
        assert_eq!((journal.story_text, journal.story_text_string.as_str()), (12, ""));
    }
}
