//! `Journal` and `PlotGroup`: the quests, their groups and the conversation record.

use crate::gui::worldmap::NO_STRING;
use crate::world::codex;

/// A journal entry as a save keeps it (`QEST`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JournalEntry {
    pub resref: String,
    pub parent: String,
    pub group: String,
    pub completed: bool,
    pub title: Option<u32>,
    pub text: Option<u32>,
    /// Changed since the player last looked (the journal screen marks it). A save keeps it for the active list's entries only
    /// (0x409C, `Journal::WriteToSave` 0x006ED991; [`Journal::write_to_save`]).
    pub updated: bool,
    /// The tag of the area the quest sends the player to (QEST's area tag), "" for none.
    pub area: String,
    /// The offer the entry keeps (`OfferId`, +0x180, `Journal::AddEntry` 0x006F1D7F): the save's `SavegameJournalOfferID` (16541),
    /// "" when the save has none (0x006F7626).
    pub offer_id: String,
}

/// A group of the journal's PlotGroups (`PlotGroup`, 0xE4 bytes, made by `Journal::AddPlotGroup` 0x006F1DF0): its resref, its
/// name, and the values a save's GROU list sets on it at the load (`Journal::ReadFromSave` 0x006F73B0 on): its Priority (+0xD4) and
/// whether it is open in the current list (+0xB4) and the completed one (+0xC4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlotGroup {
    pub resref: String,
    /// Its `Name` (the TlkString attribute at +0x80, bound by name in `PlotGroup::PlotGroup` 0x006EC420): the string id
    /// `AddPlotGroup` was last given for it, [`NO_STRING`] for none (the empty LocString a save's GROU list passes).
    pub name: u32,
    /// Its Priority (+0xD4): [`PLOT_GROUP_UNSET`] until a quest is first filed under it, which gives it the next id
    /// (`PlotGroup::AssignIdIfUnset` 0x006EB5C0, [`Journal::assign_id_if_unset`]), or until a save's GROU list sets it.
    pub priority: u16,
    pub open_in_current: bool,
    pub open_in_completed: bool,
}

/// A plot group's Priority before one is given: the constructor's (`PlotGroup::PlotGroup` 0x006EC420, `MOV dword ptr
/// [ESP+0x48],0xffff` at 0x006EC4D2 for +0xD4), and the value of `g_plotGroupLastId` (0x00C04410) the exe starts with and a load
/// resets it to (0x006F7326).
pub const PLOT_GROUP_UNSET: u16 = 0xFFFF;

/// The name of the group with no resref, the quests filed under no group: the string `PlotManager::LoadPlotResources` (0x0075DB80)
/// gives `AddPlotGroup("", ...)` after the last plot (`PUSH 0x557f7` at 0x0075E255, "Unsorted Quests" in the core's talk table).
pub const UNSORTED_QUESTS_NAME: u32 = 0x557F7;

/// `PlotGroup::PlotGroup` (0x006EC420): the group of that resref and name (+0x58 and +0x80, from its two arguments), open in both
/// lists (+0xB4 and +0xC4 made with 1, 0x006EC4A8 and 0x006EC4BD), the Priority unset (0x006EC4D2).
pub fn plot_group(resref: &str, name: u32) -> PlotGroup {
    PlotGroup {
        resref: resref.to_owned(),
        name,
        priority: PLOT_GROUP_UNSET,
        open_in_current: true,
        open_in_completed: true,
    }
}

/// The journal: the quests active and completed, and the one marked active (the map points to its destination).
#[derive(Clone, Debug)]
pub struct Journal {
    pub active: Vec<JournalEntry>,
    pub completed: Vec<JournalEntry>,
    /// The third entry list (+0x44), where `AddEntry` files a part whose quest isn't in PlotList yet; bound to no attribute, so
    /// no screen shows it (world/plots.rs `update_entry` moves its entries into `active`). Saved as field 0x408A.
    pub bare: Vec<JournalEntry>,
    /// The journal's `PlotGroups` (Journal+0xA0, bound by name at 0x006F668F; `Journal::IsInPlotGroups` 0x006EBAC0 compares a
    /// name case-insensitively with each group's ResRef; `Journal::AddPlotGroup` 0x006F1DF0 is the only writer). The save's GROU
    /// list (0x408D) adds to it on load (0x006F7290, [`Journal::read_plot_group_from_save`]), with no name; the plot manager's load
    /// (0x0075DB80), which a game load runs after (`CCParty::Load` at 0x006C817E, after `CCModule::Load` at 0x006C7B83), names
    /// those of its plots and adds the rest of the plots of entry type 14, then the group "" (the host's `fill_journal`).
    pub groups: Vec<PlotGroup>,
    /// The resref of the quest `SetActiveQuest` marked.
    pub marked: String,
    /// The conversations the journal remembers (the "story so far", Journal+0x13C), the newest first, each its lines as
    /// `[speaker's name strref (0 for the player's), line strref, reply]`. See `begin_conversation` and the two line adders.
    pub conversations: Vec<Vec<[u32; 3]>>,
    /// The codex's groups and entries (world/codex.rs).
    pub codex: codex::Codex,
    /// The last Priority given a plot group (`g_plotGroupLastId`, the global at 0x00C04410, read and written by
    /// `PlotGroup::AssignIdIfUnset` 0x006EB5C0 and `Journal::ReadFromSave` 0x006F7290 alone). The exe keeps it for the process, so
    /// a new game after a load goes on from the loaded one's; Paragon's journal is made anew with each game, so it starts from
    /// [`PLOT_GROUP_UNSET`] there. The ids stay in the order groups are first filed under either way, which is what the journal
    /// screen sorts by.
    pub plot_group_last_id: u16,
}

impl Default for Journal {
    fn default() -> Self {
        Self {
            active: Vec::new(),
            completed: Vec::new(),
            bare: Vec::new(),
            groups: Vec::new(),
            marked: String::new(),
            conversations: Vec::new(),
            codex: codex::Codex::default(),
            plot_group_last_id: PLOT_GROUP_UNSET,
        }
    }
}

/// How many conversations the journal keeps (Journal's constructor 0x006F6350 stores 0x19 at +0x1E8, 0x006F6577).
const JOURNAL_CONVERSATIONS: usize = 25;

/// A journal entry as `Journal::WriteToSave` (0x006ED770) writes it: the six fields every list writes (resref 0x407E, title
/// 0x407B, text 0x407C, parent 0x407D, area tag 0x4080, and the completed byte 0x408B and group 0x408C where the struct has them),
/// and the two only the active list (PlotList, +0x58) writes: Updated (0x409C, +0x170, at 0x006ED991) and the offer (0x409D,
/// +0x180, at 0x006ED905). The completed list's loop (0x006ED9FE to 0x006EDB26) and the third list's (0x006EDBB4 to 0x006EDCE0)
/// write neither: `None` there.
#[derive(Clone, Debug, PartialEq)]
pub struct JournalWritten<'a> {
    pub entry: &'a JournalEntry,
    pub updated: Option<bool>,
    pub offer_id: Option<&'a str>,
}

impl Journal {
    /// `Journal::WriteToSave` (0x006ED770): the three entry lists as the save writes them, each in its order: the active list
    /// (0x4079) with each entry's Updated and offer, the completed list (0x407A) and the third list (0x408A) without them.
    pub fn write_to_save(&self) -> [Vec<JournalWritten<'_>>; 3] {
        let active = self
            .active
            .iter()
            .map(|entry| JournalWritten {
                entry,
                updated: Some(entry.updated),
                offer_id: Some(entry.offer_id.as_str()),
            })
            .collect();
        fn bare_of(list: &[JournalEntry]) -> Vec<JournalWritten<'_>> {
            list.iter()
                .map(|entry| JournalWritten {
                    entry,
                    updated: None,
                    offer_id: None,
                })
                .collect()
        }
        [active, bare_of(&self.completed), bare_of(&self.bare)]
    }

    /// Whether a name is one of the groups (`Journal::IsInPlotGroups` 0x006EBAC0, ignoring case).
    pub fn has_group(&self, name: &str) -> bool {
        self.groups.iter().any(|g| g.resref.eq_ignore_ascii_case(name))
    }

    /// `Journal::AddPlotGroup` (0x006F1DF0): the group of that resref (`FindGroup` 0x006F13B0, ignoring case) given the name (its
    /// Name attribute's set, the call through slot 0x54 of +0x80 at 0x006F1EC1), or a new one of that resref and name, pushed once
    /// (the constructor's call at 0x006F1E4A).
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

    /// `PlotGroup::AssignIdIfUnset` (0x006EB5C0) on the group of that name (`FindGroup`, ignoring case), from the new-entry branch
    /// of `Journal::UpdateEntry` (the call at 0x006F5200): a group whose Priority is unset takes the next id, `g_plotGroupLastId`
    /// plus 1 as a u16 (0x006EB5D4-0x006EB5DF), so the first group filed under is 0 and later ones count up.
    pub fn assign_id_if_unset(&mut self, group: &str) {
        let Some(g) = self.groups.iter_mut().find(|g| g.resref.eq_ignore_ascii_case(group)) else {
            return;
        };
        if g.priority == PLOT_GROUP_UNSET {
            self.plot_group_last_id = self.plot_group_last_id.wrapping_add(1);
            g.priority = self.plot_group_last_id;
        }
    }

    /// One group of a save's GROU list (0x408D) as `Journal::ReadFromSave` (0x006F7290) reads it: added (`AddPlotGroup`
    /// 0x006F1DF0) with an empty name (a LocString made by its default constructor, 0x004D1BD0 at 0x006F7398: the save keeps no
    /// name), its Priority (0x4091) and open flags (0x408F, 0x4090) set, and `g_plotGroupLastId` raised to the Priority when
    /// the id is unset or below it (0x006F7461-0x006F748F: an unset id takes any value, an unset Priority never raises a set id,
    /// and `JBE` at 0x006F7486 keeps a set id not below the Priority).
    /// The caller resets the id first ([`Journal::default`], the load's `MOV word ptr [0x00c04410],0xffff` at 0x006F7326).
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

    /// A save's conversation records (field 0x4084, the newest first) as `Journal::ReadFromSave` (0x006F7290) replays them: from the
    /// last to the first (0x006F7FCF on), a record with no lines skipped with none begun (0x006F803D), else
    /// `BeginConversationRecord` (0x006F4A40) and each line added, a reply (byte 0x4088) by `AddPlayerConversationLine` (0x006F26B0)
    /// and any other by `AddConversationLine` (0x006F25E0, the branch at 0x006F80B7). So a load keeps at most 25 and none empty.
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

    /// A conversation begins (`Journal::BeginConversationRecord` 0x006F4A40, from `GameModeDialog::BeginConversation`
    /// 0x0069156F): a new record at the front, the oldest let go past 25.
    pub fn begin_conversation(&mut self) {
        self.conversations.insert(0, Vec::new());
        self.conversations.truncate(JOURNAL_CONVERSATIONS);
    }

    /// A line shown (`Journal::AddConversationLine` 0x006F25E0, from `GameModeDialog::ShowLine` 0x0068E3D4): the speaker's
    /// name strref and the line's, added to the newest record. Nothing is added with no record.
    pub fn add_conversation_line(&mut self, speaker: u32, text: u32) {
        if let Some(record) = self.conversations.first_mut() {
            record.push([speaker, text, 0]);
        }
    }

    /// A reply taken (`Journal::AddPlayerConversationLine` 0x006F26B0, from `GameModeDialog::TakeReply` 0x0068DB86, when
    /// the reply has text): the player's line, speaker 0 and the reply flag set.
    pub fn add_player_line(&mut self, text: u32) {
        if let Some(record) = self.conversations.first_mut() {
            record.push([0, text, 1]);
        }
    }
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
    fn assign_id_if_unset_0x006eb5c0_numbers_groups_in_the_order_first_filed() {
        let mut w = crate::world::World::default();
        w.journal.add_plot_group(GROUP, GROUP_NAME);
        w.journal.add_plot_group(OTHER_GROUP, OTHER_GROUP_NAME);
        assert_eq!(
            w.journal.groups[0].priority,
            crate::world::plots::journal::PLOT_GROUP_UNSET
        );
        let mut f = crate::scripting::functions::Functions::new(&mut w);
        f.file_entry(grouped("second_quest", OTHER_GROUP));
        f.file_entry(grouped("first_quest", GROUP));
        f.file_entry(grouped("third_quest", OTHER_GROUP));
        let ids: Vec<u16> = w.journal.groups.iter().map(|g| g.priority).collect();
        assert_eq!(ids, [1, 0]);
    }

    /// `PlotGroup::AssignIdIfUnset` (0x006EB5C0): a group whose Priority is set (not 0xFFFF, the `JNZ` at 0x006EB5D2) keeps it,
    /// and `g_plotGroupLastId` does not move.
    #[test]
    fn assign_id_if_unset_0x006eb5c0_leaves_a_set_priority_and_the_counter_alone() {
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
    fn assign_id_if_unset_0x006eb5c0_counts_in_a_word_through_the_unset_value() {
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
    fn assign_id_if_unset_0x006eb5c0_reaches_the_group_filed_under_in_any_case() {
        let mut w = crate::world::World::default();
        w.journal.add_plot_group(GROUP, GROUP_NAME);
        let mut f = crate::scripting::functions::Functions::new(&mut w);
        f.file_entry(grouped("a_quest", &GROUP.to_ascii_uppercase()));
        assert_eq!(w.journal.groups[0].priority, 0);
    }

    /// `PlotGroup::PlotGroup` (0x006EC420): the resref attribute (+0x58) is built from the first argument as given (0x006EC481),
    /// its case kept.
    #[test]
    fn plot_group_0x006ec420_keeps_the_resref_as_given() {
        assert_eq!(super::plot_group("Cir_Plot_Group", GROUP_NAME).resref, "Cir_Plot_Group");
    }

    /// `PlotGroup::PlotGroup` (0x006EC420): the Name attribute (+0x80) is built from the second argument (0x006EC498).
    #[test]
    fn plot_group_0x006ec420_takes_the_name_given() {
        assert_eq!(super::plot_group(GROUP, GROUP_NAME).name, GROUP_NAME);
        assert_eq!(super::plot_group(GROUP, NO_STRING).name, NO_STRING);
    }

    /// `PlotGroup::PlotGroup` (0x006EC420): ExpandedInCurrentQuests (+0xB4) is built with 1 (0x006EC4A8).
    #[test]
    fn plot_group_0x006ec420_starts_open_in_the_current_list() {
        assert!(super::plot_group(GROUP, GROUP_NAME).open_in_current);
    }

    /// `PlotGroup::PlotGroup` (0x006EC420): ExpandedInCompletedQuests (+0xC4) is built with 1 (0x006EC4BD).
    #[test]
    fn plot_group_0x006ec420_starts_open_in_the_completed_list() {
        assert!(super::plot_group(GROUP, GROUP_NAME).open_in_completed);
    }

    /// `PlotGroup::PlotGroup` (0x006EC420): the Priority (+0xD4) is built with 0xFFFF (0x006EC4D2), unset.
    #[test]
    fn plot_group_0x006ec420_starts_with_the_priority_unset() {
        assert_eq!(
            super::plot_group(GROUP, GROUP_NAME).priority,
            crate::world::plots::journal::PLOT_GROUP_UNSET
        );
    }

    /// `Journal::AddPlotGroup` (0x006F1DF0) makes a new group with `PlotGroup::PlotGroup` (0x006EC420): open in both lists and
    /// unset, which a save then writes.
    #[test]
    fn plot_group_0x006ec420_is_what_add_plot_group_makes() {
        let mut journal = crate::world::plots::journal::Journal::default();
        let g = journal.add_plot_group(GROUP, GROUP_NAME).clone();
        assert_eq!(g, super::plot_group(GROUP, GROUP_NAME));
    }

    /// `Journal::ReadFromSave` (0x006F7290): the GROU list's priorities raise `g_plotGroupLastId` to the highest (0x006F7486; an unset
    /// one never does), so a group first filed after the load comes after every saved one.
    #[test]
    fn journal_read_from_save_0x006f7290_raises_the_group_id_to_the_highest_saved() {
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
        let mut f = crate::scripting::functions::Functions::new(&mut w);
        f.file_entry(grouped("new_quest", "new_group"));
        let new = w.journal.groups.iter().find(|g| g.resref == "new_group").unwrap();
        assert_eq!(new.priority, SAVED_HIGH + 1);
    }

    /// `Journal::AddPlotGroup` (0x006F1DF0): a new group takes the name it is given (`PlotGroup::PlotGroup` 0x006EC420, +0x80), and
    /// one already there, found ignoring case (`FindGroup` 0x006F13B0), has its name set to the new one (slot 0x54 of +0x80 at
    /// 0x006F1EC1) and stays the one group.
    #[test]
    fn add_plot_group_0x006f1df0_names_a_new_group_and_renames_an_existing_one() {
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
    fn add_plot_group_0x006f1df0_appends_and_returns_a_new_group() {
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
    fn add_plot_group_0x006f1df0_returns_the_group_found_ignoring_case() {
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
    fn add_plot_group_0x006f1df0_sets_an_empty_name_on_a_group_there() {
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.add_plot_group(GROUP, GROUP_NAME);
        assert_eq!(journal.add_plot_group(GROUP, NO_STRING).name, NO_STRING);
        assert_eq!(journal.groups[0].name, NO_STRING);
    }

    /// `Journal::AddPlotGroup` (0x006F1DF0): a found group only has its Name set (0x006F1EAD-0x006F1EC1); its Priority and open
    /// flags stay as they were.
    #[test]
    fn add_plot_group_0x006f1df0_keeps_a_found_groups_priority_and_flags() {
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
    fn add_plot_group_0x006f1df0_renames_only_the_matching_group_in_place() {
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
    fn add_conversation_line_0x006f25e0_adds_nothing_with_no_record() {
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.add_conversation_line(7, 8);
        assert!(journal.conversations.is_empty());
    }

    /// `Journal::AddConversationLine` (0x006F25E0): the line goes to the first record (0x006F267C), the newest
    /// (`BeginConversationRecord` 0x006F4A40 puts it at the front); the older one is untouched.
    #[test]
    fn add_conversation_line_0x006f25e0_adds_to_the_newest_record() {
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
    fn add_conversation_line_0x006f25e0_keeps_both_strrefs_and_no_player_flag() {
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.begin_conversation();
        journal.add_conversation_line(100_912, 12_194);
        journal.add_conversation_line(NO_STRING, 0);
        assert_eq!(journal.conversations[0], [[100_912u32, 12_194, 0], [NO_STRING, 0, 0]]);
    }

    /// `Journal::AddConversationLine` (0x006F25E0): lines are pushed at the end (0x006F2697), so a record keeps NPC lines and
    /// replies (`AddPlayerConversationLine` 0x006F26B0) in the order said.
    #[test]
    fn add_conversation_line_0x006f25e0_appends_in_the_order_said() {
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
    fn add_player_conversation_line_0x006f26b0_adds_nothing_with_no_record() {
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.add_player_line(9);
        assert!(journal.conversations.is_empty());
    }

    /// `Journal::AddPlayerConversationLine` (0x006F26B0): the line goes at the end of the first record, the newest (0x006F27B1,
    /// push_back 0x006F27CC); the older one is untouched.
    #[test]
    fn add_player_conversation_line_0x006f26b0_appends_to_the_newest_record() {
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
    fn add_player_conversation_line_0x006f26b0_is_speaker_0_with_the_player_flag() {
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.begin_conversation();
        journal.add_player_line(12_233);
        assert_eq!(journal.conversations[0], [[0u32, 12_233, 1]]);
    }

    /// `Journal::AddPlayerConversationLine` (0x006F26B0): the controlled creature's name it copies (0x006F271D-0x006F2760) never
    /// reaches the line (the constructor at 0x006F2785 takes the line strref alone), so every reply keeps Speaker 0, whatever
    /// speakers the NPC lines around it name.
    #[test]
    fn add_player_conversation_line_0x006f26b0_never_names_a_speaker() {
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
    fn begin_conversation_record_0x006f4a40_puts_an_empty_record_first() {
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
    fn journal_0x006f6350_starts_empty() {
        let journal = crate::world::plots::journal::Journal::default();
        assert!(journal.active.is_empty());
        assert!(journal.completed.is_empty());
        assert!(journal.bare.is_empty());
        assert!(journal.groups.is_empty());
        assert!(journal.conversations.is_empty());
        assert!(journal.marked.is_empty());
        assert!(journal.codex.groups.is_empty());
        assert!(!journal.codex.updated);
    }

    /// `Journal::Journal` (0x006F6350) stores the conversations' cap 0x19 at +0x1E8 (0x006F6577).
    #[test]
    fn journal_0x006f6350_caps_conversations_at_25() {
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
    fn begin_conversation_record_0x006f4a40_drops_the_oldest_past_the_cap() {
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
    fn begin_conversation_record_0x006f4a40_keeps_all_up_to_the_cap() {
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
    fn begin_conversation_record_0x006f4a40_takes_the_lines_that_follow() {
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
    fn begin_conversation_record_0x006f4a40_caps_a_saves_records_at_the_newest() {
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
    fn add_conversation_line_0x006f25e0_replays_a_saves_records_as_saved() {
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
    fn journal_read_from_save_0x006f7290_replays_conversations_skipping_empty_ones() {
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
    fn journal_read_from_save_0x006f7290_restores_the_story_text() {
        /// Fixture: the saved story text's string id.
        const STORY: u32 = 345_678;
        let mut w = crate::world::World::default();
        let mut f = crate::scripting::functions::Functions::new(&mut w);
        crate::world::plots::read_from_save(&mut f, Vec::new(), Vec::new(), Vec::new(), STORY, "");
        assert_eq!(w.interface.story_text, STORY);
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
            active: vec![written_entry("a1"), written_entry("a2")],
            completed: vec![written_entry("c1"), written_entry("c2")],
            bare: vec![written_entry("b1"), written_entry("b2")],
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
        j.active[0].updated = false;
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
        assert_eq!(j.active, before.active);
        assert_eq!(j.completed, before.completed);
        assert_eq!(j.bare, before.bare);
        assert_eq!(j.marked, before.marked);
    }
}
