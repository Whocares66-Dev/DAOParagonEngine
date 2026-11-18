//! The journal: what the player has been told of the story. The quests in progress and done, the parts of quests waiting for
//! their quest to be listed (the orphans), the quest headings (the groups), the active quest, the story text, the objects the
//! map points to for each plot (the destinations), the last conversations, and the codex (codex.rs).
//!
//! The journal decides nothing about flags: a flag set TRUE tells it what changed (told.rs), and a load replays a save
//! through the same rules (saves.rs). What happens to a quest, in order:
//! 1. Its first flag with journal text files it ([`Journal::update_entry`]): at the end of the quests in progress, under its
//!    group if its parent is a heading, the active quest if there was none; then each orphan whose parent it is is filed
//!    after it. A part whose quest is not listed yet waits among the orphans ([`Journal::add_entry`]).
//! 2. A later flag with text, found by the quest's name, replaces its text and marks it updated.
//! 3. A flag that ends it completes it ([`Journal::complete_plot`]): a quest with no parent moves to the completed quests
//!    with every listed part under it; a part is only marked.
//!
//! It stands for the exe's `Journal` (0x1EC bytes at `CCModule+0x490`, made by `Journal::Journal` 0x006F6350) and its
//! `JournalEntry` (0x1A8) and `PlotGroup` (0xE4): `UpdateEntry` 0x006F5040, `AddEntry` 0x006F1CF0, `CompletePlot` 0x006F5380,
//! `CompletePlotGroup` 0x006F5DA0, `RemovePlot` 0x006EF5E0, `SetActivePlot` 0x006F4080, `FindEntryIndexByName` 0x006EB9B0,
//! `FindEntryIndexByResRef` 0x006EBA40, `IsInPlotList` 0x006EBB70, `IsInCompletedPlots` 0x006EBBF0, `IsInPlotGroups` 0x006EBAC0,
//! `AddPlotGroup` 0x006F1DF0, `PlotGroup::AssignIdIfUnset` 0x006EB5C0, `AddPlotDestination` 0x006F6130, the destination's
//! removal 0x006F58E0, `SetStoryText` 0x006EAF40, `SetStoryPlot` 0x0064DBA0, the conversation records
//! (`BeginConversationRecord` 0x006F4A40, `AddConversationLine` 0x006F25E0, `AddPlayerConversationLine` 0x006F26B0) and
//! `WriteToSave` 0x006ED770. The shown lists the exe rebuilds from the destinations and the givers (`RebuildPlotDestinations`
//! 0x006F20E0, `RebuildPlotGivers` 0x006F1FE0) are made when the map asks (gui/panels/map.rs).

use crate::world::codex;
use crate::world::worldmap::NO_STRING;

/// The talk table's text of a string id: what a name compare and the completion event's name need.
pub type TalkText<'a> = &'a dyn Fn(u32) -> String;

/// A journal entry: one quest's line.
#[derive(Clone, Debug, Default, PartialEq)]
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
    /// Changed since the player last looked (the journal screen marks it). A save keeps it for the quests in progress only
    /// ([`Journal::write_to_save`]).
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
    /// Its name's string id: the one `AddPlotGroup` was last given for it, [`NO_STRING`] for none (a save keeps no name).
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

/// The name of the heading with no resref, the quests filed under no group: "Unsorted Quests" in the core's talk table, the
/// string `LoadPlotResources` (0x0075DB80) gives `AddPlotGroup("", ...)` after the last plot (0x0075E255).
pub const UNSORTED_QUESTS_NAME: u32 = 0x557F7;

/// How many conversations the journal keeps (Journal's constructor 0x006F6350 stores 0x19 at +0x1E8, 0x006F6577).
const JOURNAL_CONVERSATIONS: usize = 25;

/// A new heading (`PlotGroup::PlotGroup` 0x006EC420): open in both lists, its Priority unset.
pub fn plot_group(resref: &str, name: u32) -> PlotGroup {
    PlotGroup {
        resref: resref.to_owned(),
        name,
        priority: PLOT_GROUP_UNSET,
        open_in_current: true,
        open_in_completed: true,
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
    /// The story text: the journal text of the last flag set of the story plot, `u32::MAX` for none. A save's record shows it.
    pub story_text: u32,
    /// The plot destinations: for each tag the map points to, in the tags' order, the GUIDs of the plots that point there in
    /// the order they were added (`PlotDestinationMap` at +0x118).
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
            destinations: Vec::new(),
            conversations: Vec::new(),
            codex: codex::Codex::default(),
            plot_group_last_id: PLOT_GROUP_UNSET,
        }
    }
}

/// An entry's name as `LocString::operator==` (0x004D1F00) compares it: by string id where both have one with text, else
/// by text; a plot whose name has no text is named by its resref (`SetPlotFlag` makes the name a literal of it,
/// 0x0075FE83..0x0075FEAC).
enum EntryName {
    Talk(u32),
    Literal(String),
}

impl EntryName {
    fn of(entry: &JournalEntry, text: TalkText) -> Self {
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
    /// A quest told of a flag with journal text (`Journal::UpdateEntry` 0x006F5040), found by its name: nothing where the
    /// name is among the completed quests; the text replaced and the entry marked updated where it is in progress; else
    /// filed anew. So two plots that share a name share an entry, as in the game.
    pub fn update_entry(&mut self, entry: JournalEntry, text: TalkText) {
        if self.find_by_name(&self.completed, &entry, text).is_some() {
            return;
        }
        match self.find_by_name(&self.in_progress, &entry, text) {
            Some(at) => {
                self.in_progress[at].text = entry.text;
                self.in_progress[at].updated = true;
            }
            None => self.file_entry(entry, text),
        }
    }

    /// A part whose quest is not listed yet put among the orphans (`Journal::AddEntry` 0x006F1CF0): its resref, name, text,
    /// parent, area tag and offer; never a group, Completed or Updated (AddEntry sets those six alone).
    pub fn add_entry(&mut self, entry: JournalEntry) {
        self.orphans.push(JournalEntry {
            resref: entry.resref,
            title: entry.title,
            text: entry.text,
            parent: entry.parent,
            area: entry.area,
            offer_id: entry.offer_id,
            ..Default::default()
        });
    }

    /// A quest completed (`Journal::CompletePlot` 0x006F5380), found by its resref exactly among the quests in progress; none
    /// found, nothing. It is marked Completed. A part (it has a parent) is only marked: it stays, and nothing is sent
    /// (0x006F541B). A quest with no parent moves to the end of the completed quests with every quest in progress whose chain
    /// of listed parents ends at it, in their order, each with Updated cleared; the active quest is cleared only when it is
    /// this quest itself (0x006F5652). Answers the quest's name text when it moved: the string the module's
    /// `EVENT_TYPE_PLOT_COMPLETED` carries, sent by the caller that asks for it.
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

    /// Every quest in progress filed under a heading completed (`Journal::CompletePlotGroup` 0x006F5DA0, the heading compared
    /// exactly), in the list's order. Answers the names of the quests that moved, for the events.
    pub fn complete_plot_group(&mut self, group: &str, text: TalkText) -> Vec<String> {
        let members: Vec<String> = self
            .in_progress
            .iter()
            .filter(|e| e.group == group)
            .map(|e| e.resref.clone())
            .collect();
        members
            .iter()
            .filter_map(|resref| self.complete_plot(resref, text))
            .collect()
    }

    /// A quest taken out of the journal (`Journal::RemovePlot` 0x006EF5E0): the first entry of that resref, exactly, from
    /// each of the three lists; the active quest is not looked at. Answers whether any was there.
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

    /// The active quest set (`Journal::SetActivePlot` 0x006F4080): cleared, then the quest in progress of that resref, exactly,
    /// where there is one. The exe then rebuilds the map's pins, which here are made when the map asks.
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

    /// The first entry of the list whose resref is the one given, exactly (`Journal::FindEntryIndexByResRef` 0x006EBA40).
    pub fn find_entry_index_by_resref(list: &[JournalEntry], resref: &str) -> Option<usize> {
        list.iter().position(|e| e.resref == resref)
    }

    /// Whether a name is one of the headings (`Journal::IsInPlotGroups` 0x006EBAC0, ignoring case).
    pub fn has_group(&self, name: &str) -> bool {
        self.groups.iter().any(|g| g.resref.eq_ignore_ascii_case(name))
    }

    /// A heading named (`Journal::AddPlotGroup` 0x006F1DF0): the heading of that resref, found ignoring case, given the name,
    /// or a new one appended.
    pub fn add_plot_group(&mut self, resref: &str, name: u32) -> &mut PlotGroup {
        let at = match self.groups.iter().position(|g| g.resref.eq_ignore_ascii_case(resref)) {
            Some(at) => {
                self.groups[at].name = name;
                at
            }
            None => {
                self.groups.push(plot_group(resref, name));
                self.groups.len() - 1
            }
        };
        &mut self.groups[at]
    }

    /// A heading numbered when a quest is first filed under it (`PlotGroup::AssignIdIfUnset` 0x006EB5C0): a heading whose
    /// Priority is unset takes the counter plus 1, as a 16-bit number (0x006EB5DB), so the first heading filed under is 0.
    pub fn assign_id_if_unset(&mut self, group: &str) {
        let Some(g) = self.groups.iter_mut().find(|g| g.resref.eq_ignore_ascii_case(group)) else {
            return;
        };
        if g.priority == PLOT_GROUP_UNSET {
            self.plot_group_last_id = self.plot_group_last_id.wrapping_add(1);
            g.priority = self.plot_group_last_id;
        }
    }

    /// One heading of a save (`Journal::ReadFromSave` 0x006F7290): added with no name, its Priority and open flags set, and
    /// the counter raised to its Priority when the counter is unset or below it (0x006F7461..0x006F748F).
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

    /// A plot points the map at a tag (`Journal::AddPlotDestination` 0x006F6130): its GUID pushed under the tag, even where
    /// the tag holds it already; a new tag takes its place in the tags' order (code unit by code unit, case kept, as the
    /// map's `lower_bound` 0x006EE3E0 compares). An empty tag adds nothing.
    pub fn add_plot_destination(&mut self, tag: &str, guid: &str) {
        if tag.is_empty() {
            return;
        }
        match self.destinations.iter().position(|(t, _)| t == tag) {
            Some(at) => self.destinations[at].1.push(guid.to_owned()),
            None => {
                let place = self
                    .destinations
                    .partition_point(|(t, _)| t.encode_utf16().lt(tag.encode_utf16()));
                self.destinations.insert(place, (tag.to_owned(), vec![guid.to_owned()]));
            }
        }
    }

    /// A plot stops pointing the map at a tag (0x006F58E0): every copy of its GUID taken from the tag, and a tag left with
    /// none leaves the map. The exe then clears the destination byte of the tag's objects (`CCObject::SetPlotDestination`
    /// 0x0069F1E0); here an object is a destination by its tag being in the map, so the tag's leaving is the clearing.
    pub fn remove_plot_destination(&mut self, tag: &str, guid: &str) {
        if let Some(at) = self.destinations.iter().position(|(t, _)| t == tag) {
            self.destinations[at].1.retain(|g| g != guid);
            if self.destinations[at].1.is_empty() {
                self.destinations.remove(at);
            }
        }
    }

    /// A save's conversation records (newest first) replayed (`Journal::ReadFromSave` 0x006F7290, 0x006F7FCF on): from the
    /// oldest, a record with no lines skipped, so a load keeps at most 25 and none empty.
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

    /// A conversation begins (`Journal::BeginConversationRecord` 0x006F4A40): a new record at the front, the oldest let go
    /// past 25.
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

    /// A reply taken (`Journal::AddPlayerConversationLine` 0x006F26B0): the player's line, speaker 0 and the reply flag set.
    pub fn add_player_line(&mut self, text: u32) {
        if let Some(record) = self.conversations.first_mut() {
            record.push([0, text, 1]);
        }
    }

    /// The three quest lists as a save writes them (`Journal::WriteToSave` 0x006ED770), each in its order: the quests in
    /// progress with each entry's Updated and offer, the completed quests and the orphans without them.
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

    /// The new-entry branch of `UpdateEntry`: a parent that is a heading becomes the entry's group, numbered if it has no
    /// number; any other parent stays its parent. The entry is appended to the quests in progress, made the active quest
    /// if there is none, and then each orphan whose parent is this resref (ignoring case, 0x006F52A5) is filed through
    /// `UpdateEntry` itself (its group "", Completed 0, Updated 1) and only then taken off the orphans; the sweep's index
    /// does not move after a removal (0x006F5350), so an orphan that moved up during a nested sweep is passed by, as in the
    /// exe.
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
    fn find_by_name(&self, list: &[JournalEntry], entry: &JournalEntry, text: TalkText) -> Option<usize> {
        list.iter()
            .position(|e| EntryName::of(e, text).same(EntryName::of(entry, text), text))
    }

    /// The entry at the top of an entry's chain of parents in progress (each found by resref, exactly). The exe's walk has
    /// no bound; this one stops after as many steps as there are entries, so a list that names an entry its own ancestor
    /// cannot hang the game.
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
#[derive(Clone, Debug, PartialEq)]
pub struct JournalWritten<'a> {
    pub entry: &'a JournalEntry,
    pub updated: Option<bool>,
    pub offer_id: Option<&'a str>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a plot group's resref, and a second one.
    const GROUP: &str = "cir_plot_group";

    const OTHER_GROUP: &str = "arl_plot_group";

    /// Fixture: the string ids of the two groups' names.
    const GROUP_NAME: u32 = 101;

    const OTHER_GROUP_NAME: u32 = 102;

    /// A quest filed under a group as SetPlotFlag passes it to `Journal::UpdateEntry` (0x006F5040): the group as its parent,
    /// which the new-entry branch makes its group (0x006F51ED) and numbers (0x006F5200).
    fn grouped(resref: &str, group: &str) -> crate::world::plots::journal::JournalEntry {
        crate::world::plots::journal::JournalEntry {
            resref: resref.into(),
            parent: group.into(),
            ..Default::default()
        }
    }

    /// `PlotGroup::AssignIdIfUnset` (0x006EB5C0, from `Journal::UpdateEntry` at 0x006F5200): a group made unset (0xFFFF, 0x006EC4D2) takes
    /// the next id when a quest is first filed under it, from `g_plotGroupLastId` (0xFFFF to start, so the first is 0), and keeps it.
    #[test]
    fn assign_id_if_unset_numbers_groups_in_the_order_first_filed() {
        let mut w = crate::world::World::default();
        w.journal.add_plot_group(GROUP, GROUP_NAME);
        w.journal.add_plot_group(OTHER_GROUP, OTHER_GROUP_NAME);
        assert_eq!(
            w.journal.groups[0].priority,
            crate::world::plots::journal::PLOT_GROUP_UNSET
        );
        let mut f = crate::scripting::commands::Functions::new(&mut w);
        f.update_entry(grouped("second_quest", OTHER_GROUP));
        f.update_entry(grouped("first_quest", GROUP));
        f.update_entry(grouped("third_quest", OTHER_GROUP));
        let ids: Vec<u16> = w.journal.groups.iter().map(|g| g.priority).collect();
        assert_eq!(ids, [1, 0]);
    }

    /// `PlotGroup::AssignIdIfUnset` (0x006EB5C0): a group whose Priority is set (not 0xFFFF, the `JNZ` at 0x006EB5D2) keeps it,
    /// and `g_plotGroupLastId` does not move.
    #[test]
    fn assign_id_if_unset_leaves_a_set_priority_and_the_counter_alone() {
        /// Fixture: a Priority already given the group.
        const GIVEN: u16 = 5;
        /// Fixture: the last id given before.
        const LAST: u16 = 9;
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.add_plot_group(GROUP, GROUP_NAME).priority = GIVEN;
        journal.plot_group_last_id = LAST;
        journal.assign_id_if_unset(GROUP);
        assert_eq!(journal.groups[0].priority, GIVEN);
        assert_eq!(journal.plot_group_last_id, LAST);
    }

    /// `PlotGroup::AssignIdIfUnset` (0x006EB5C0): the id is a word (`ADD AX,0x1` at 0x006EB5DB), so after 0xFFFE the next is 0xFFFF,
    /// the unset value itself: the group stays unset and the next call gives it 0.
    #[test]
    fn assign_id_if_unset_counts_in_a_word_through_the_unset_value() {
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.add_plot_group(GROUP, GROUP_NAME);
        journal.plot_group_last_id = crate::world::plots::journal::PLOT_GROUP_UNSET - 1;
        journal.assign_id_if_unset(GROUP);
        assert_eq!(
            journal.groups[0].priority,
            crate::world::plots::journal::PLOT_GROUP_UNSET
        );
        assert_eq!(
            journal.plot_group_last_id,
            crate::world::plots::journal::PLOT_GROUP_UNSET
        );
        journal.assign_id_if_unset(GROUP);
        assert_eq!(journal.groups[0].priority, 0);
    }

    /// `Journal::UpdateEntry` (0x006F5040) finds the entry's group ignoring case (`FindGroup` 0x006F13B0) before it calls
    /// `PlotGroup::AssignIdIfUnset` (0x006EB5C0) at 0x006F5200, so a quest whose group is written in another case still numbers it.
    #[test]
    fn assign_id_if_unset_reaches_the_group_filed_under_in_any_case() {
        let mut w = crate::world::World::default();
        w.journal.add_plot_group(GROUP, GROUP_NAME);
        let mut f = crate::scripting::commands::Functions::new(&mut w);
        f.update_entry(grouped("a_quest", &GROUP.to_ascii_uppercase()));
        assert_eq!(w.journal.groups[0].priority, 0);
    }

    /// `PlotGroup::PlotGroup` (0x006EC420): the resref attribute (+0x58) is built from the first argument as given (0x006EC481),
    /// its case kept.
    #[test]
    fn plot_group_keeps_the_resref_as_given() {
        assert_eq!(super::plot_group("Cir_Plot_Group", GROUP_NAME).resref, "Cir_Plot_Group");
    }

    /// `PlotGroup::PlotGroup` (0x006EC420): the Name attribute (+0x80) is built from the second argument (0x006EC498).
    #[test]
    fn plot_group_takes_the_name_given() {
        assert_eq!(super::plot_group(GROUP, GROUP_NAME).name, GROUP_NAME);
        assert_eq!(super::plot_group(GROUP, NO_STRING).name, NO_STRING);
    }

    /// `PlotGroup::PlotGroup` (0x006EC420): ExpandedInCurrentQuests (+0xB4) is built with 1 (0x006EC4A8).
    #[test]
    fn plot_group_starts_open_in_the_current_list() {
        assert!(super::plot_group(GROUP, GROUP_NAME).open_in_current);
    }

    /// `PlotGroup::PlotGroup` (0x006EC420): ExpandedInCompletedQuests (+0xC4) is built with 1 (0x006EC4BD).
    #[test]
    fn plot_group_starts_open_in_the_completed_list() {
        assert!(super::plot_group(GROUP, GROUP_NAME).open_in_completed);
    }

    /// `PlotGroup::PlotGroup` (0x006EC420): the Priority (+0xD4) is built with 0xFFFF (0x006EC4D2), unset.
    #[test]
    fn plot_group_starts_with_the_priority_unset() {
        assert_eq!(
            super::plot_group(GROUP, GROUP_NAME).priority,
            crate::world::plots::journal::PLOT_GROUP_UNSET
        );
    }

    /// `Journal::AddPlotGroup` (0x006F1DF0) makes a new group with `PlotGroup::PlotGroup` (0x006EC420): open in both lists and
    /// unset, which a save then writes.
    #[test]
    fn plot_group_is_what_add_plot_group_makes() {
        let mut journal = crate::world::plots::journal::Journal::default();
        let g = journal.add_plot_group(GROUP, GROUP_NAME).clone();
        assert_eq!(g, super::plot_group(GROUP, GROUP_NAME));
    }

    /// `Journal::ReadFromSave` (0x006F7290): the GROU list's priorities raise `g_plotGroupLastId` to the highest (0x006F7486; an unset
    /// one never does), so a group first filed after the load comes after every saved one.
    #[test]
    fn journal_read_from_save_raises_the_group_id_to_the_highest_saved() {
        /// Fixture: the priority a save gave the first group.
        const SAVED_HIGH: u16 = 7;
        /// Fixture: the priority a save gave the second group.
        const SAVED_LOW: u16 = 3;
        let mut w = crate::world::World::default();
        w.journal.read_plot_group_from_save(GROUP, SAVED_HIGH, false, true);
        w.journal.read_plot_group_from_save(OTHER_GROUP, SAVED_LOW, true, false);
        w.journal.read_plot_group_from_save(
            "unset_group",
            crate::world::plots::journal::PLOT_GROUP_UNSET,
            true,
            true,
        );
        assert_eq!(w.journal.plot_group_last_id, SAVED_HIGH);
        w.journal.add_plot_group("new_group", GROUP_NAME);
        let mut f = crate::scripting::commands::Functions::new(&mut w);
        f.update_entry(grouped("new_quest", "new_group"));
        let new = w.journal.groups.iter().find(|g| g.resref == "new_group").unwrap();
        assert_eq!(new.priority, SAVED_HIGH + 1);
    }

    /// `Journal::AddPlotGroup` (0x006F1DF0): a new group takes the name it is given (`PlotGroup::PlotGroup` 0x006EC420, +0x80), and
    /// one already there, found ignoring case (`FindGroup` 0x006F13B0), has its name set to the new one (slot 0x54 of +0x80 at
    /// 0x006F1EC1) and stays the one group.
    #[test]
    fn add_plot_group_names_a_new_group_and_renames_an_existing_one() {
        let mut journal = crate::world::plots::journal::Journal::default();
        assert_eq!(journal.add_plot_group(GROUP, GROUP_NAME).name, GROUP_NAME);
        assert_eq!(
            journal.add_plot_group(&GROUP.to_uppercase(), OTHER_GROUP_NAME).name,
            OTHER_GROUP_NAME
        );
        assert_eq!(journal.groups.len(), 1);
        assert_eq!(journal.groups[0].resref, GROUP);
        assert_eq!(journal.groups[0].name, OTHER_GROUP_NAME);
    }

    /// `Journal::AddPlotGroup` (0x006F1DF0): with no group of the resref (`FindGroup` null, 0x006F1E23), a new one is built
    /// (0x006F1E4A), appended at the end (push_back 0x006F1E88) and returned (0x006F1E96).
    #[test]
    fn add_plot_group_appends_and_returns_a_new_group() {
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.add_plot_group(GROUP, GROUP_NAME);
        let g = journal.add_plot_group(OTHER_GROUP, OTHER_GROUP_NAME).clone();
        assert_eq!(g, super::plot_group(OTHER_GROUP, OTHER_GROUP_NAME));
        assert_eq!(journal.groups.len(), 2);
        assert_eq!(journal.groups[1], g);
    }

    /// `Journal::AddPlotGroup` (0x006F1DF0): a group there is found ignoring case (`FindGroup` 0x006F13B0, `EqualsNoCase`), and
    /// that group is returned (0x006F1EC3), no second one added.
    #[test]
    fn add_plot_group_returns_the_group_found_ignoring_case() {
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.add_plot_group(GROUP, GROUP_NAME).priority = 3;
        let g = journal.add_plot_group(&GROUP.to_ascii_uppercase(), GROUP_NAME);
        assert_eq!(g.resref, GROUP);
        assert_eq!(g.priority, 3);
        assert_eq!(journal.groups.len(), 1);
    }

    /// `Journal::AddPlotGroup` (0x006F1DF0): a found group's Name is set (0x006F1EC1) even to the empty one a save's GROU list
    /// passes.
    #[test]
    fn add_plot_group_sets_an_empty_name_on_a_group_there() {
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.add_plot_group(GROUP, GROUP_NAME);
        assert_eq!(journal.add_plot_group(GROUP, NO_STRING).name, NO_STRING);
        assert_eq!(journal.groups[0].name, NO_STRING);
    }

    /// `Journal::AddPlotGroup` (0x006F1DF0): a found group only has its Name set (0x006F1EAD-0x006F1EC1); its Priority and open
    /// flags stay as they were.
    #[test]
    fn add_plot_group_keeps_a_found_groups_priority_and_flags() {
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.read_plot_group_from_save(GROUP, 4, false, false);
        journal.add_plot_group(GROUP, GROUP_NAME);
        let g = &journal.groups[0];
        assert_eq!(g.name, GROUP_NAME);
        assert_eq!(g.priority, 4);
        assert!(!g.open_in_current && !g.open_in_completed);
    }

    /// `Journal::AddPlotGroup` (0x006F1DF0): `FindGroup` (0x006F13B0) walks the list from the first, so only the group of the
    /// resref is renamed, the others untouched and the order kept.
    #[test]
    fn add_plot_group_renames_only_the_matching_group_in_place() {
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.add_plot_group(GROUP, GROUP_NAME);
        journal.add_plot_group(OTHER_GROUP, OTHER_GROUP_NAME);
        journal.add_plot_group(OTHER_GROUP, GROUP_NAME);
        let names: Vec<(&str, u32)> = journal.groups.iter().map(|g| (g.resref.as_str(), g.name)).collect();
        assert_eq!(names, [(GROUP, GROUP_NAME), (OTHER_GROUP, GROUP_NAME)]);
    }

    /// `Journal::AddConversationLine` (0x006F25E0): with no record (the list at +0x188 empty, 0x006F2614/0x006F2622) nothing is
    /// added and no record is made.
    #[test]
    fn add_conversation_line_adds_nothing_with_no_record() {
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.add_conversation_line(7, 8);
        assert!(journal.conversations.is_empty());
    }

    /// `Journal::AddConversationLine` (0x006F25E0): the line goes to the first record (0x006F267C), the newest
    /// (`BeginConversationRecord` 0x006F4A40 puts it at the front); the older one is untouched.
    #[test]
    fn add_conversation_line_adds_to_the_newest_record() {
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.begin_conversation();
        journal.add_conversation_line(1, 2);
        journal.begin_conversation();
        journal.add_conversation_line(3, 4);
        let expected: Vec<Vec<[u32; 3]>> = vec![vec![[3, 4, 0]], vec![[1, 2, 0]]];
        assert_eq!(journal.conversations, expected);
    }

    /// `Journal::AddConversationLine` (0x006F25E0): the line keeps the speaker's name strref and the line's as given, its
    /// Player flag 0 (`ConversationLine::ConversationLine` 0x006ECFE0, 0x006ED059).
    #[test]
    fn add_conversation_line_keeps_both_strrefs_and_no_player_flag() {
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.begin_conversation();
        journal.add_conversation_line(100_912, 12_194);
        journal.add_conversation_line(NO_STRING, 0);
        assert_eq!(journal.conversations[0], [[100_912u32, 12_194, 0], [NO_STRING, 0, 0]]);
    }

    /// `Journal::AddConversationLine` (0x006F25E0): lines are pushed at the end (0x006F2697), so a record keeps NPC lines and
    /// replies (`AddPlayerConversationLine` 0x006F26B0) in the order said.
    #[test]
    fn add_conversation_line_appends_in_the_order_said() {
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.begin_conversation();
        journal.add_conversation_line(5, 10);
        journal.add_player_line(11);
        journal.add_conversation_line(6, 12);
        assert_eq!(journal.conversations[0], [[5u32, 10, 0], [0, 11, 1], [6, 12, 0]]);
    }

    /// `Journal::AddPlayerConversationLine` (0x006F26B0): with no record (+0x188 empty, 0x006F26F2/0x006F2700) nothing is added
    /// and no record is made.
    #[test]
    fn add_player_conversation_line_adds_nothing_with_no_record() {
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.add_player_line(9);
        assert!(journal.conversations.is_empty());
    }

    /// `Journal::AddPlayerConversationLine` (0x006F26B0): the line goes at the end of the first record, the newest (0x006F27B1,
    /// push_back 0x006F27CC); the older one is untouched.
    #[test]
    fn add_player_conversation_line_appends_to_the_newest_record() {
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.begin_conversation();
        journal.add_conversation_line(1, 2);
        journal.begin_conversation();
        journal.add_conversation_line(3, 4);
        journal.add_player_line(5);
        let expected: Vec<Vec<[u32; 3]>> = vec![vec![[3, 4, 0], [0, 5, 1]], vec![[1, 2, 0]]];
        assert_eq!(journal.conversations, expected);
    }

    /// `Journal::AddPlayerConversationLine` (0x006F26B0): the line is `ConversationLine(line)` (0x006ED1C0): the line strref as
    /// given, Speaker 0 (0x006ED1F8) and Player 1 (0x006ED23D).
    #[test]
    fn add_player_conversation_line_is_speaker_0_with_the_player_flag() {
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.begin_conversation();
        journal.add_player_line(12_233);
        assert_eq!(journal.conversations[0], [[0u32, 12_233, 1]]);
    }

    /// `Journal::AddPlayerConversationLine` (0x006F26B0): the controlled creature's name it copies (0x006F271D-0x006F2760) never
    /// reaches the line (the constructor at 0x006F2785 takes the line strref alone), so every reply keeps Speaker 0, whatever
    /// speakers the NPC lines around it name.
    #[test]
    fn add_player_conversation_line_never_names_a_speaker() {
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.begin_conversation();
        journal.add_conversation_line(100_912, 1);
        journal.add_player_line(2);
        journal.add_conversation_line(100_913, 3);
        journal.add_player_line(4);
        let speakers: Vec<u32> = journal.conversations[0]
            .iter()
            .filter(|l| l[2] != 0)
            .map(|l| l[0])
            .collect();
        assert_eq!(speakers, [0, 0]);
    }

    /// `Journal::BeginConversationRecord` (0x006F4A40): a new empty record goes in at index 0 (InsertAt at 0x006F4AB0), the
    /// records there following it unchanged and in order.
    #[test]
    fn begin_conversation_record_puts_an_empty_record_first() {
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.begin_conversation();
        journal.add_conversation_line(1, 2);
        journal.begin_conversation();
        journal.add_conversation_line(3, 4);
        journal.begin_conversation();
        let expected: Vec<Vec<[u32; 3]>> = vec![vec![], vec![[3, 4, 0]], vec![[1, 2, 0]]];
        assert_eq!(journal.conversations, expected);
    }

    /// `Journal::Journal` (0x006F6350): every list starts empty (0x006F63AE to 0x006F6552), no plot is active (+0xD8 made 0 at
    /// 0x006F6465), no codex group without the table's rows, and the codex is not Updated (0x006F648A).
    #[test]
    fn journal_starts_empty() {
        let journal = crate::world::plots::journal::Journal::default();
        assert!(journal.in_progress.is_empty());
        assert!(journal.completed.is_empty());
        assert!(journal.orphans.is_empty());
        assert!(journal.groups.is_empty());
        assert!(journal.conversations.is_empty());
        assert!(journal.active_quest.is_empty());
        assert!(journal.codex.groups.is_empty());
        assert!(!journal.codex.updated);
    }

    /// `Journal::Journal` (0x006F6350) stores the conversations' cap 0x19 at +0x1E8 (0x006F6577).
    #[test]
    fn journal_caps_conversations_at_25() {
        let mut journal = crate::world::plots::journal::Journal::default();
        for i in 0..30 {
            journal.begin_conversation();
            journal.add_conversation_line(i, i);
        }
        assert_eq!(journal.conversations.len(), 25);
        assert_eq!(super::JOURNAL_CONVERSATIONS, 25);
    }

    /// `Journal::BeginConversationRecord` (0x006F4A40): past the cap (+0x1E8, 25 from 0x006F6350; `JBE` at 0x006F4AD9) the last
    /// record, the oldest, is dropped until the cap is held, so the newest 25 stay.
    #[test]
    fn begin_conversation_record_drops_the_oldest_past_the_cap() {
        let mut journal = crate::world::plots::journal::Journal::default();
        for i in 0..=super::JOURNAL_CONVERSATIONS as u32 {
            journal.begin_conversation();
            journal.add_conversation_line(i, i);
        }
        assert_eq!(journal.conversations.len(), super::JOURNAL_CONVERSATIONS);
        let newest = super::JOURNAL_CONVERSATIONS as u32;
        assert_eq!(journal.conversations[0], [[newest, newest, 0]]);
        assert_eq!(journal.conversations[super::JOURNAL_CONVERSATIONS - 1], [[1u32, 1, 0]]);
    }

    /// `Journal::BeginConversationRecord` (0x006F4A40): at the cap after the insert none is dropped (`JBE` at 0x006F4AD9 taken).
    #[test]
    fn begin_conversation_record_keeps_all_up_to_the_cap() {
        let mut journal = crate::world::plots::journal::Journal::default();
        for i in 0..super::JOURNAL_CONVERSATIONS as u32 {
            journal.begin_conversation();
            journal.add_conversation_line(i, i);
        }
        assert_eq!(journal.conversations.len(), super::JOURNAL_CONVERSATIONS);
        assert_eq!(journal.conversations[super::JOURNAL_CONVERSATIONS - 1], [[0u32, 0, 0]]);
    }

    /// `Journal::BeginConversationRecord` (0x006F4A40): the record it begins is element 0, the one `AddConversationLine`
    /// (0x006F25E0) and `AddPlayerConversationLine` (0x006F26B0) add to next, not the one before it.
    #[test]
    fn begin_conversation_record_takes_the_lines_that_follow() {
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.begin_conversation();
        journal.add_conversation_line(1, 2);
        journal.begin_conversation();
        journal.add_conversation_line(3, 4);
        journal.add_player_line(5);
        assert_eq!(journal.conversations[0], [[3u32, 4, 0], [0, 5, 1]]);
        assert_eq!(journal.conversations[1], [[1u32, 2, 0]]);
    }

    /// `Journal::ReadFromSave` (0x006F7290) begins a record for each saved one from the oldest (`BeginConversationRecord`
    /// 0x006F4A40), so a save of more than the cap keeps the newest 25 and drops the oldest.
    #[test]
    fn begin_conversation_record_caps_a_saves_records_at_the_newest() {
        let saved: Vec<Vec<[u32; 3]>> = (0..=super::JOURNAL_CONVERSATIONS as u32)
            .map(|i| vec![[i, i, 0]])
            .collect();
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.read_conversations_from_save(&saved);
        assert_eq!(journal.conversations, saved[..super::JOURNAL_CONVERSATIONS]);
    }

    /// `Journal::ReadFromSave` (0x006F7290) replays a save's records through `AddConversationLine` (0x006F25E0, 0x006F80B7) from the
    /// oldest, each after its record is begun, so the journal ends with the save's records, newest first, as saved.
    #[test]
    fn add_conversation_line_replays_a_saves_records_as_saved() {
        let saved: Vec<Vec<[u32; 3]>> = vec![vec![[3, 4, 0], [0, 5, 1]], vec![[1, 2, 0]]];
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.read_conversations_from_save(&saved);
        assert_eq!(journal.conversations, saved);
    }

    /// A game load (`GameModeLoading::UpdateGameLoad` 0x006C76F0): the module's load reads the GROU list first (`CCModule::Load` at
    /// 0x006C7B83, `Journal::ReadFromSave` 0x006F7290), each group added with an empty name (0x006F7398) and its saved values; the
    /// plot manager's load after it (`CCParty::Load` at 0x006C817E, `LoadPlotResources` 0x0075DB80) names the groups of its plots
    /// and keeps their saved values, and a saved group no plot has keeps no name.
    #[test]
    fn a_saved_group_is_named_by_the_plot_managers_load_after_it() {
        /// Fixture: the priority the save gave the group.
        const SAVED: u16 = 4;
        /// Fixture: a group the save has and no plot of the install (an add-in's not loaded).
        const ADDIN_GROUP: &str = "addin_group";
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.read_plot_group_from_save(GROUP, SAVED, false, true);
        journal.read_plot_group_from_save(ADDIN_GROUP, SAVED, true, true);
        assert_eq!(journal.groups[0].name, NO_STRING);
        journal.add_plot_group(GROUP, GROUP_NAME);
        journal.add_plot_group("", UNSORTED_QUESTS_NAME);
        let names: Vec<(&str, u32)> = journal.groups.iter().map(|g| (g.resref.as_str(), g.name)).collect();
        assert_eq!(
            names,
            [
                (GROUP, GROUP_NAME),
                (ADDIN_GROUP, NO_STRING),
                ("", UNSORTED_QUESTS_NAME)
            ]
        );
        assert_eq!(journal.groups[0].priority, SAVED);
        assert!(!journal.groups[0].open_in_current);
    }

    /// `Journal::ReadFromSave` (0x006F7290) replays the conversation records from the oldest, skipping one with no lines (0x006F803D),
    /// a reply by `AddPlayerConversationLine` and any other line by `AddConversationLine` (0x006F80B7).
    #[test]
    fn journal_read_from_save_replays_conversations_skipping_empty_ones() {
        /// Fixture: a speaker's name strref.
        const SPEAKER: u32 = 100;
        /// Fixture: a line's strref.
        const LINE: u32 = 200;
        /// Fixture: a reply's strref.
        const REPLY: u32 = 300;
        let saved = vec![
            vec![[SPEAKER, LINE, 0], [0, REPLY, 1]],
            Vec::new(),
            vec![[SPEAKER, REPLY, 0]],
        ];
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.read_conversations_from_save(&saved);
        assert_eq!(
            journal.conversations,
            [vec![[SPEAKER, LINE, 0], [0, REPLY, 1]], vec![[SPEAKER, REPLY, 0]]]
        );
    }

    /// `Journal::ReadFromSave` (0x006F7290) puts the saved story text (0x407F) back as the journal's (0x006F8211 on), where a save of it
    /// (`Journal::WriteToSave` 0x006ED770) takes the current one.
    #[test]
    fn journal_read_from_save_restores_the_story_text() {
        /// Fixture: the saved story text's string id.
        const STORY: u32 = 345_678;
        let mut w = crate::world::World::default();
        let mut f = crate::scripting::commands::Functions::new(&mut w);
        f.read_journal_from_save(crate::world::plots::saves::SavedJournal {
            story_text: STORY,
            ..Default::default()
        });
        assert_eq!(w.journal.story_text, STORY);
    }

    /// An entry with every field set, Updated and an offer included.
    fn written_entry(resref: &str) -> JournalEntry {
        JournalEntry {
            resref: resref.into(),
            parent: "parent".into(),
            group: "group".into(),
            completed: true,
            title: Some(11),
            text: Some(12),
            updated: true,
            area: "area".into(),
            offer_id: "offer".into(),
        }
    }

    fn written_journal() -> Journal {
        Journal {
            in_progress: vec![written_entry("a1"), written_entry("a2")],
            completed: vec![written_entry("c1"), written_entry("c2")],
            orphans: vec![written_entry("b1"), written_entry("b2")],
            ..Default::default()
        }
    }

    /// `Journal::WriteToSave` (0x006ED770): the active list (0x4079) whole and in its order, each entry with its Updated
    /// (0x409C, 0x006ED991) and its offer (0x409D, 0x006ED905).
    #[test]
    fn journal_write_to_save_writes_the_active_list_with_updated_and_offer() {
        let j = written_journal();
        let [active, _, _] = j.write_to_save();
        let resrefs: Vec<&str> = active.iter().map(|w| w.entry.resref.as_str()).collect();
        assert_eq!(resrefs, ["a1", "a2"]);
        for w in &active {
            assert_eq!(w.updated, Some(true));
            assert_eq!(w.offer_id, Some("offer"));
        }
        // An entry not updated writes false, not nothing.
        let mut j = written_journal();
        j.in_progress[0].updated = false;
        assert_eq!(j.write_to_save()[0][0].updated, Some(false));
    }

    /// The completed list (0x407A) whole and in its order, without Updated or the offer (no 0x409C/0x409D write in the
    /// loop 0x006ED9FE-0x006EDB26).
    #[test]
    fn journal_write_to_save_writes_the_completed_list_without_updated_or_offer() {
        let j = written_journal();
        let [_, completed, _] = j.write_to_save();
        let resrefs: Vec<&str> = completed.iter().map(|w| w.entry.resref.as_str()).collect();
        assert_eq!(resrefs, ["c1", "c2"]);
        for w in &completed {
            assert_eq!(w.updated, None);
            assert_eq!(w.offer_id, None);
        }
    }

    /// The third list (0x408A, AddEntry's) whole and in its order, without Updated or the offer (0x006EDBB4-0x006EDCE0).
    #[test]
    fn journal_write_to_save_writes_the_third_list_without_updated_or_offer() {
        let j = written_journal();
        let [_, _, bare] = j.write_to_save();
        let resrefs: Vec<&str> = bare.iter().map(|w| w.entry.resref.as_str()).collect();
        assert_eq!(resrefs, ["b1", "b2"]);
        for w in &bare {
            assert_eq!(w.updated, None);
            assert_eq!(w.offer_id, None);
        }
    }

    /// Every list writes each entry's resref, title, text, parent, group, completed byte and area as they are.
    #[test]
    fn journal_write_to_save_keeps_every_entrys_own_fields() {
        let j = written_journal();
        for list in j.write_to_save() {
            for w in list {
                let e = w.entry;
                assert_eq!(
                    (
                        e.parent.as_str(),
                        e.group.as_str(),
                        e.completed,
                        e.title,
                        e.text,
                        e.area.as_str()
                    ),
                    ("parent", "group", true, Some(11), Some(12), "area")
                );
            }
        }
    }

    /// `Journal::WriteToSave` (0x006ED770) only reads the journal: every list holds after it what it held before, the active
    /// entries' Updated and offer included.
    #[test]
    fn journal_write_to_save_leaves_the_journal_as_it_was() {
        let j = written_journal();
        let before = j.clone();
        let written = j.write_to_save();
        assert_eq!(written.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2, 2]);
        drop(written);
        assert_eq!(j.in_progress, before.in_progress);
        assert_eq!(j.completed, before.completed);
        assert_eq!(j.orphans, before.orphans);
        assert_eq!(j.active_quest, before.active_quest);
    }

    /// The journal's conversations: lines go to the newest record, none without one, the player's with speaker 0, and the
    /// 26th record lets the oldest go (Journal+0x19C = 25, 0x006F4A40).
    #[test]
    fn the_journal_keeps_25_conversations_newest_first() {
        let mut j = Journal::default();
        j.add_conversation_line(5, 6);
        assert!(j.conversations.is_empty());
        j.begin_conversation();
        j.add_conversation_line(100, 7);
        j.add_player_line(8);
        assert_eq!(j.conversations, [vec![[100, 7, 0], [0, 8, 1]]]);
        for i in 0..30 {
            j.begin_conversation();
            j.add_conversation_line(i, i);
        }
        assert_eq!(j.conversations.len(), 25);
        assert_eq!(j.conversations[0], [[29, 29, 0]]);
        assert_eq!(j.conversations[24], [[5, 5, 0]]);
    }
}
