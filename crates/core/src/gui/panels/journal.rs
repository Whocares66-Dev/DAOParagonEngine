//! The journal screen's rules: `GUIJournal`'s attributes (the constructor 0x007083F0), `GoToQuest`, `OnShow`, `Close`, the group lookups
//! (`Journal::GetPlotGroup` 0x006EBC70, `GetCodexGroup` 0x006EE300) and the quest groups' priority. Moved from the app's ui/journal.rs (#392).

use crate::gui::tree::Tree;
use crate::gui::views::CodexGroupView;
use crate::world::plots::journal::Journal;

/// `GUIJournal`'s thirteen attributes (the constructor 0x007083F0: +0xC0 to +0x258).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub notification_quest: String,
    pub notification_quest_group: String,
    pub notification_quest_is_completed: bool,
    pub notification_codex: String,
    pub notification_codex_group: String,
    pub last_selected_quest: String,
    pub last_selected_quest_group: String,
    pub last_selected_completed_quest: String,
    pub last_selected_completed_quest_group: String,
    pub last_selected_codex: String,
    pub last_selected_codex_group: i32,
    pub notification_open_prc_tab: bool,
    pub notification_content_id: String,
}

impl Scene {
    /// A member's text, none for a name the scene does not have (the tree's null).
    pub fn get(&self, rest: &[&str]) -> Option<String> {
        let flag = |b: bool| u8::from(b).to_string();
        Some(match rest {
            ["NotificationQuest"] => self.notification_quest.clone(),
            ["NotificationQuestGroup"] => self.notification_quest_group.clone(),
            ["NotificationQuestIsCompleted"] => flag(self.notification_quest_is_completed),
            ["NotificationCodex"] => self.notification_codex.clone(),
            ["NotificationCodexGroup"] => self.notification_codex_group.clone(),
            ["LastSelectedQuest"] => self.last_selected_quest.clone(),
            ["LastSelectedQuestGroup"] => self.last_selected_quest_group.clone(),
            ["LastSelectedCompletedQuest"] => self.last_selected_completed_quest.clone(),
            ["LastSelectedCompletedQuestGroup"] => self.last_selected_completed_quest_group.clone(),
            ["LastSelectedCodex"] => self.last_selected_codex.clone(),
            ["LastSelectedCodexGroup"] => self.last_selected_codex_group.to_string(),
            ["NotificationOpenPRCTab"] => flag(self.notification_open_prc_tab),
            ["NotificationContentID"] => self.notification_content_id.clone(),
            _ => return None,
        })
    }

    /// A movie's `SetValue` on a member (the attribute's SetFromText): false for a name the scene does not have.
    pub fn set(&mut self, name: &str, value: &str) -> bool {
        let flag = || value.trim().parse::<f64>().is_ok_and(|v| v != 0.0);
        match name {
            "NotificationQuest" => self.notification_quest = value.to_owned(),
            "NotificationQuestGroup" => self.notification_quest_group = value.to_owned(),
            "NotificationQuestIsCompleted" => self.notification_quest_is_completed = flag(),
            "NotificationCodex" => self.notification_codex = value.to_owned(),
            "NotificationCodexGroup" => self.notification_codex_group = value.to_owned(),
            "LastSelectedQuest" => self.last_selected_quest = value.to_owned(),
            "LastSelectedQuestGroup" => self.last_selected_quest_group = value.to_owned(),
            "LastSelectedCompletedQuest" => self.last_selected_completed_quest = value.to_owned(),
            "LastSelectedCompletedQuestGroup" => self.last_selected_completed_quest_group = value.to_owned(),
            "LastSelectedCodex" => self.last_selected_codex = value.to_owned(),
            "LastSelectedCodexGroup" => self.last_selected_codex_group = value.trim().parse().unwrap_or(0),
            "NotificationOpenPRCTab" => self.notification_open_prc_tab = flag(),
            "NotificationContentID" => self.notification_content_id = value.to_owned(),
            _ => return false,
        }
        true
    }

    /// `GoToQuest` (0x00707DB0): the quest and whether it is completed; the codex, the PRC tab and the content id cleared.
    pub fn go_to_quest(&mut self, quest: String, completed: bool) {
        self.notification_quest = quest;
        self.notification_quest_is_completed = completed;
        self.notification_codex.clear();
        self.notification_open_prc_tab = false;
        self.notification_content_id.clear();
    }

    /// `GoToCodex` (0x00707E30): the entry; the quest, its completed flag, the PRC tab and the content id cleared.
    pub fn go_to_codex(&mut self, entry: String) {
        self.notification_quest.clear();
        self.notification_quest_is_completed = false;
        self.notification_codex = entry;
        self.notification_open_prc_tab = false;
        self.notification_content_id.clear();
    }

    /// `GoToJournalPRCTab` (0x00707EA0): the PRC tab and its content id; the quest, its completed flag and the codex cleared.
    pub fn go_to_journal_prc_tab(&mut self, content: String) {
        self.notification_quest.clear();
        self.notification_quest_is_completed = false;
        self.notification_codex.clear();
        self.notification_open_prc_tab = true;
        self.notification_content_id = content;
    }

    /// `OnShow` (0x00708280): each group from what it is the group of, the codex's written as text into a string
    /// (`NotificationCodexGroup` +0x148, 0x004C2B10), the last codex's as the int it is.
    pub fn on_show(&mut self, journal: &crate::world::plots::journal::Journal, codex: &[CodexGroupView]) {
        self.notification_quest_group = plot_group(journal, &self.notification_quest);
        self.notification_codex_group = codex_group(codex, &self.notification_codex).to_string();
        self.last_selected_quest_group = plot_group(journal, &self.last_selected_quest);
        self.last_selected_completed_quest_group = plot_group(journal, &self.last_selected_completed_quest);
        self.last_selected_codex_group = codex_group(codex, &self.last_selected_codex);
    }

    /// `Close` (0x00707CB0): the codex, quest and content id notices cleared; `NotificationQuestIsCompleted`,
    /// `NotificationOpenPRCTab` and every `LastSelected*` kept.
    pub fn close(&mut self) {
        self.notification_codex.clear();
        self.notification_quest.clear();
        self.notification_content_id.clear();
    }
}

/// `Journal::GetPlotGroup` (0x006EBC70): the quest found by its exact resref (0x006EBA40 compares with `std::wstring::compare`
/// through 0x004C0DE0, read in Ghidra) in the active plots, else the completed; its group, else the same of its parent; none
/// found, or a quest with neither, empty. (The exe has no guard against a parent chain that loops; a chain can be no longer
/// than the lists, so here it ends there.)
pub fn plot_group(journal: &crate::world::plots::journal::Journal, quest: &str) -> String {
    let mut key = quest;
    for _ in 0..=journal.in_progress.len() + journal.completed.len() {
        let Some(entry) = journal
            .in_progress
            .iter()
            .chain(&journal.completed)
            .find(|e| e.resref == key)
        else {
            return String::new();
        };
        if !entry.group.is_empty() || entry.parent.is_empty() {
            return entry.group.clone();
        }
        key = &entry.parent;
    }
    String::new()
}

/// `Journal::GetCodexGroup` (0x006EE300): the number of the first codex group holding the entry (its exact resref, 0x006EC7D0
/// through 0x004C0DE0), else 0.
pub fn codex_group(codex: &[CodexGroupView], entry: &str) -> i32 {
    codex
        .iter()
        .find(|g| g.entries.iter().any(|e| e.resref == entry))
        .map_or(0, |g| g.group)
}

/// The journal's lists as its movie reads them below the root `Journal` (the party's journal, `CJournal`): the quests
/// active and completed, their groups, the codex, and the conversation history. A list's own text is empty; it tells its
/// observers when its members change (lists.rs).
impl crate::gui::tree::Tree {
    /// A path below `Journal`, but the Chanter's board (chanters.rs) and the area map's pins (map.rs).
    pub(crate) fn journal_path(&self, rest: &[&str]) -> Option<String> {
        let j = &self.journal;
        let list = |name: &str| match name {
            "PlotList" => Some(&j.plots),
            "CompletedPlots" => Some(&j.completed),
            _ => None,
        };
        let index = |n: &str| n.parse::<usize>().ok();
        match rest {
            ["PlotList" | "CompletedPlots" | "CodexGroups" | "Conversations"] => Some(String::new()),
            [name @ ("PlotList" | "CompletedPlots"), n, tail @ ..] => list(name)?.get(index(n)?)?.field(tail),
            ["PlotGroups", n, tail @ ..] => {
                let g = j.groups.get(index(n)?)?;
                match tail {
                    ["ResRef"] => Some(g.resref.clone()),
                    ["Name"] => Some(g.name.clone()),
                    ["Priority"] => Some(g.priority.to_string()),
                    ["ExpandedInCurrentQuests"] => Some(u8::from(g.expanded_in_current).to_string()),
                    ["ExpandedInCompletedQuests"] => Some(u8::from(g.expanded_in_completed).to_string()),
                    _ => None,
                }
            }
            ["ActivePlot", tail @ ..] => j.plots.iter().find(|q| q.resref == j.active)?.field(tail),
            ["CodexUpdated"] => Some(u8::from(j.codex.iter().flat_map(|g| &g.entries).any(|e| e.updated)).to_string()),
            ["CodexGroups", n, tail @ ..] => {
                let g = j.codex.get(index(n)?)?;
                match tail {
                    ["CodexGroup"] => Some(g.group.to_string()),
                    ["Name"] => Some(g.name.clone()),
                    ["Updated"] => Some(u8::from(g.entries.iter().any(|e| e.updated)).to_string()),
                    ["CodexList", m, rest @ ..] => {
                        let e = g.entries.get(index(m)?)?;
                        match rest {
                            ["ResRef"] => Some(e.resref.clone()),
                            ["Name"] => Some(e.name.clone()),
                            ["Locked"] => Some(u8::from(e.locked).to_string()),
                            ["Updated"] => Some(u8::from(e.updated).to_string()),
                            ["Index"] => Some(e.index.to_string()),
                            ["Descriptions", k] => e.descriptions.get(index(k)?).cloned(),
                            _ => None,
                        }
                    }
                    _ => None,
                }
            }
            // The conversation history (the journal's `Conversations`, +0x188, newest first; DAOLib dev/PLOTS.md, "The
            // conversation history"). Each line's `Speaker` and `Line` are unsigned int attributes holding string ids and
            // `Player` a bool (`ConversationLine::ConversationLine` 0x006ECFE0), which the movie reads as they are and turns
            // into text itself.
            ["Conversations", n, "ConversationLines", m, field] => {
                let record = j.conversations.get(index(n)?)?;
                let [speaker, line, player] = *record.get(index(m)?)?;
                match *field {
                    "Speaker" => Some(speaker.to_string()),
                    "Line" => Some(line.to_string()),
                    "Player" => Some(u8::from(player != 0).to_string()),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// How many members a list below `Journal` holds, none for another path.
    pub(crate) fn journal_count(&self, rest: &str) -> Option<usize> {
        let parts: Vec<&str> = rest.split('.').collect();
        let j = &self.journal;
        let index = |n: &str| n.parse::<usize>().ok();
        Some(match parts.as_slice() {
            ["PlotList"] => j.plots.len(),
            ["CompletedPlots"] => j.completed.len(),
            ["PlotGroups"] => j.groups.len(),
            ["CodexGroups"] => j.codex.len(),
            ["CodexGroups", n, "CodexList"] => index(n).and_then(|n| j.codex.get(n)).map_or(0, |g| g.entries.len()),
            ["CodexGroups", n, "CodexList", m, "Descriptions"] => index(n)
                .and_then(|n| j.codex.get(n))
                .zip(index(m))
                .and_then(|(g, m)| g.entries.get(m))
                .map_or(0, |e| e.descriptions.len()),
            ["Conversations"] => j.conversations.len(),
            ["Conversations", n, "ConversationLines"] => {
                index(n).and_then(|n| j.conversations.get(n)).map_or(0, Vec::len)
            }
            _ => return None,
        })
    }
}

/// The movie's writes of a quest group's two Expanded flags (`Journal.PlotGroups.<n>.ExpandedInCurrentQuests` and
/// `.ExpandedInCompletedQuests`, written as the player opens or closes the group in either list) kept on the journal's n-th
/// group, whose attributes they are (a save writes them, `Journal::WriteToSave` 0x006ED770), and on the screen's view of it
/// at once: "true" or "1" is open, any other text closed. Each write is taken out of the tree; one past the journal's groups
/// is left. True where a group took one.
pub fn take_group_writes(tree: &mut Tree, journal: &mut Journal) -> bool {
    let mut taken = false;
    for (n, group) in journal.groups.iter_mut().enumerate() {
        for (member, completed) in [("ExpandedInCurrentQuests", false), ("ExpandedInCompletedQuests", true)] {
            let Some(v) = tree.written.remove(&format!("Journal.PlotGroups.{n}.{member}")) else {
                continue;
            };
            let open = matches!(v.as_str(), "true" | "1");
            let view = tree.journal.groups.get_mut(n);
            if completed {
                group.open_in_completed = open;
                if let Some(view) = view {
                    view.expanded_in_completed = open;
                }
            } else {
                group.open_in_current = open;
                if let Some(view) = view {
                    view.expanded_in_current = open;
                }
            }
            taken = true;
        }
    }
    taken
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The movie's writes of a group's Expanded flags are kept on the journal's group of that index and on its view at
    /// once, "true" or "1" opening and any other text closing; a write past the journal's groups is left in the tree.
    #[test]
    fn the_movies_expanded_writes_are_kept_on_the_group_and_its_view() {
        let group = crate::world::plots::journal::PlotGroup::new;
        let mut journal = Journal {
            groups: vec![group("a", 1), group("b", 2)],
            ..Default::default()
        };
        let mut tree = Tree::default();
        let shown = crate::gui::views::GroupView {
            expanded_in_current: true,
            expanded_in_completed: true,
            ..Default::default()
        };
        tree.journal.groups = vec![shown; 2];
        for (path, value) in [
            ("Journal.PlotGroups.0.ExpandedInCurrentQuests", "false"),
            ("Journal.PlotGroups.1.ExpandedInCompletedQuests", "0"),
            ("Journal.PlotGroups.1.ExpandedInCurrentQuests", "1"),
            ("Journal.PlotGroups.2.ExpandedInCurrentQuests", "false"),
        ] {
            tree.written.insert(path.into(), value.into());
        }
        assert!(take_group_writes(&mut tree, &mut journal));
        let flags = |g: &crate::world::plots::journal::PlotGroup| (g.open_in_current, g.open_in_completed);
        assert_eq!(flags(&journal.groups[0]), (false, true));
        assert_eq!(flags(&journal.groups[1]), (true, false));
        let shown: Vec<(bool, bool)> = tree
            .journal
            .groups
            .iter()
            .map(|g| (g.expanded_in_current, g.expanded_in_completed))
            .collect();
        assert_eq!(shown, [(false, true), (true, false)]);
        assert_eq!(tree.written.len(), 1, "the write past the groups is left");
    }

    fn entry(resref: &str, parent: &str, group: &str) -> crate::world::plots::journal::JournalEntry {
        crate::world::plots::journal::JournalEntry {
            resref: resref.into(),
            parent: parent.into(),
            group: group.into(),
            completed: false,
            title: None,
            text: None,
            updated: false,
            area: String::new(),
            offer_id: String::new(),
        }
    }

    fn journal(
        active: Vec<crate::world::plots::journal::JournalEntry>,
        completed: Vec<crate::world::plots::journal::JournalEntry>,
    ) -> crate::world::plots::journal::Journal {
        crate::world::plots::journal::Journal {
            in_progress: active,
            completed,
            ..Default::default()
        }
    }

    /// GetPlotGroup (0x006EBC70): an active plot with a group gives that group (0x006EBD10, 0x006EBD37).
    #[test]
    fn an_active_quests_group_is_its_own() {
        let j = journal(
            vec![entry("other", "", "x"), entry("own", "", "cir_plot_group")],
            vec![],
        );
        assert_eq!(plot_group(&j, "own"), "cir_plot_group");
    }

    /// GetPlotGroup (0x006EBC70): a quest not active is looked up in the completed plots (0x006EBCBD).
    #[test]
    fn a_completed_quests_group_is_found() {
        let j = journal(vec![entry("other", "", "x")], vec![entry("done", "", "arl_plot_group")]);
        assert_eq!(plot_group(&j, "done"), "arl_plot_group");
    }

    /// GetPlotGroup (0x006EBC70): a resref in both lists is the active one's (0x006EBC99: completed only when not active).
    #[test]
    fn the_active_entry_wins_over_a_completed_one() {
        let j = journal(
            vec![entry("q", "", "active_group")],
            vec![entry("q", "", "completed_group")],
        );
        assert_eq!(plot_group(&j, "q"), "active_group");
    }

    /// GetPlotGroup (0x006EBC70): the resref is matched exactly, case and all (0x004C0DE0); not found anywhere is empty.
    #[test]
    fn a_quest_not_matched_exactly_has_no_group() {
        let j = journal(vec![entry("child", "", "g")], vec![entry("done", "", "h")]);
        assert_eq!(plot_group(&j, "CHILD"), "");
        assert_eq!(plot_group(&j, "Done"), "");
        assert_eq!(plot_group(&j, "nowhere"), "");
        assert_eq!(plot_group(&j, ""), "");
    }

    /// GetPlotGroup (0x006EBC70): no group but a parent gives the parent's, the parent looked up active then completed,
    /// up any number of levels (0x006EBD32 back to 0x006EBC87).
    #[test]
    fn a_quest_without_a_group_takes_its_nearest_parents() {
        let j = journal(
            vec![entry("child", "middle", ""), entry("top", "", "active_top")],
            vec![
                entry("middle", "top", ""),
                entry("top", "", "completed_top"),
                entry("leaf", "middle", ""),
            ],
        );
        assert_eq!(plot_group(&j, "child"), "active_top");
        // A completed quest's parent is still looked up in the active plots first.
        assert_eq!(plot_group(&j, "leaf"), "active_top");
        // The nearest group up the chain is the one given, not the root's.
        let j = journal(
            vec![entry("child", "middle", ""), entry("middle", "top", "middle_group")],
            vec![entry("top", "", "top_group")],
        );
        assert_eq!(plot_group(&j, "child"), "middle_group");
    }

    /// GetPlotGroup (0x006EBC70): neither group nor parent is the empty group (0x006EBD27); a parent found nowhere is empty
    /// (0x006EBD4A).
    #[test]
    fn a_quest_with_neither_group_nor_parent_or_a_missing_parent_is_empty() {
        let j = journal(vec![entry("bare", "", ""), entry("orphan", "gone", "")], vec![]);
        assert_eq!(plot_group(&j, "bare"), "");
        assert_eq!(plot_group(&j, "orphan"), "");
    }

    /// GetPlotGroup (0x006EBC70): only PlotList (+0x58) and CompletedPlots (+0x74) are searched, not the third list (+0x44).
    #[test]
    fn a_bare_entry_is_not_searched() {
        let mut j = journal(vec![entry("child", "part", "")], vec![]);
        j.orphans = vec![entry("part", "", "bare_group"), entry("loose", "", "loose_group")];
        assert_eq!(plot_group(&j, "loose"), "");
        assert_eq!(plot_group(&j, "child"), "");
    }

    #[test]
    fn a_parent_chain_that_loops_ends() {
        let journal = crate::world::plots::journal::Journal {
            in_progress: vec![entry("a", "b", ""), entry("b", "a", "")],
            ..Default::default()
        };
        assert_eq!(plot_group(&journal, "a"), "");
    }

    fn codex(group: i32, resrefs: &[&str]) -> CodexGroupView {
        CodexGroupView {
            group,
            name: String::new(),
            entries: resrefs
                .iter()
                .map(|r| crate::gui::views::CodexView {
                    resref: (*r).into(),
                    ..Default::default()
                })
                .collect(),
        }
    }

    /// GetCodexGroup (0x006EE300): the holding group's id (+0xB8, 0x006EE3A1), not its place in the list.
    #[test]
    fn a_codex_entrys_group_is_its_groups_id() {
        let groups = [codex(40, &["a"]), codex(12, &["b"])];
        assert_eq!(codex_group(&groups, "b"), 12);
        assert_eq!(codex_group(&groups, "a"), 40);
    }

    /// GetCodexGroup (0x006EE300): the first group in list order holding the entry (0x006EE370 returns at the first hit).
    #[test]
    fn a_codex_entrys_group_is_the_first_holding_it() {
        let groups = [codex(3, &["a"]), codex(9, &["b"]), codex(5, &["b"])];
        assert_eq!(codex_group(&groups, "b"), 9);
    }

    /// GetCodexGroup (0x006EE300): FindEntry (0x006EC7D0) compares exactly (0x004C0DE0); an entry in no group is 0.
    #[test]
    fn a_codex_entry_not_matched_exactly_is_group_0() {
        let groups = [codex(3, &["cod_bk_one"])];
        assert_eq!(codex_group(&groups, "COD_BK_ONE"), 0);
        assert_eq!(codex_group(&groups, "cod_bk"), 0);
        assert_eq!(codex_group(&groups, "nowhere"), 0);
        assert_eq!(codex_group(&groups, ""), 0);
    }

    /// GetCodexGroup (0x006EE300): no groups is 0 (0x006EE31D to 0x006EE3CC).
    #[test]
    fn an_empty_codex_is_group_0() {
        assert_eq!(codex_group(&[], "a"), 0);
    }

    /// GetCodexGroup (0x006EE300): every entry of a group is searched (FindEntry's whole list), an empty group passed over.
    #[test]
    fn every_entry_of_every_group_is_searched() {
        let groups = [codex(1, &[]), codex(2, &["x", "y"]), codex(3, &["p", "q", "r"])];
        assert_eq!(codex_group(&groups, "y"), 2);
        assert_eq!(codex_group(&groups, "r"), 3);
    }

    /// Show fills the groups from what they are of (0x00708280); close clears the notices and keeps the selection (0x00707CB0).
    #[test]
    fn show_fills_the_groups_and_close_keeps_the_selection() {
        let journal = crate::world::plots::journal::Journal {
            in_progress: vec![entry("q", "", "g")],
            completed: vec![entry("done", "", "h")],
            ..Default::default()
        };
        let mut s = Scene::default();
        s.go_to_quest("q".into(), false);
        assert!(s.set("LastSelectedCompletedQuest", "done"));
        s.on_show(&journal, &[]);
        assert_eq!(s.get(&["NotificationQuestGroup"]).as_deref(), Some("g"));
        assert_eq!(s.get(&["LastSelectedCompletedQuestGroup"]).as_deref(), Some("h"));
        assert_eq!(s.get(&["NotificationCodexGroup"]).as_deref(), Some("0"));
        s.close();
        assert_eq!(s.get(&["NotificationQuest"]).as_deref(), Some(""));
        // The group stays until the next show, as `Close` leaves it.
        assert_eq!(s.get(&["NotificationQuestGroup"]).as_deref(), Some("g"));
        assert_eq!(s.get(&["LastSelectedCompletedQuest"]).as_deref(), Some("done"));
        assert_eq!(s.get(&["NoSuchMember"]), None);
    }

    /// `OnShow` (0x00708280) writing the codex group through `ForScript_IntToString` (0x004C2B10): the scene's
    /// `NotificationCodexGroup` after showing with the notified entry in a group of that number.
    fn shown_codex_group(number: i32, before: &str) -> String {
        let codex = [CodexGroupView {
            group: number,
            name: String::new(),
            entries: vec![crate::gui::views::CodexView {
                resref: "c".into(),
                ..Default::default()
            }],
        }];
        let mut s = Scene::default();
        s.go_to_codex("c".into());
        s.notification_codex_group = before.into();
        s.on_show(&crate::world::plots::journal::Journal::default(), &codex);
        s.notification_codex_group
    }

    /// 0x004C2B10: a non-negative int is its plain decimal digits, no sign, padding or separators.
    #[test]
    fn int_to_string_writes_a_non_negative_int_as_plain_digits() {
        assert_eq!(shown_codex_group(0, ""), "0");
        assert_eq!(shown_codex_group(42, ""), "42");
        assert_eq!(shown_codex_group(1000000, ""), "1000000");
    }

    /// 0x004C2B10: a negative int is '-' then its magnitude.
    #[test]
    fn int_to_string_writes_a_negative_int_with_a_minus() {
        assert_eq!(shown_codex_group(-7, ""), "-7");
    }

    /// 0x004C2B10: the 31-character buffer (0x004C2B30) holds every int whole, the extremes included.
    #[test]
    fn int_to_string_writes_the_extremes_whole() {
        assert_eq!(shown_codex_group(i32::MIN, ""), "-2147483648");
        assert_eq!(shown_codex_group(i32::MAX, ""), "2147483647");
    }

    /// 0x004C2B10 assigns (0x004C1F20): the string's old text is replaced, not appended to.
    #[test]
    fn int_to_string_replaces_the_strings_text() {
        assert_eq!(shown_codex_group(5, "old text 99"), "5");
    }

    /// A scene with every one of its thirteen attributes set to something not empty.
    fn filled() -> Scene {
        Scene {
            notification_quest: "q".into(),
            notification_quest_group: "qg".into(),
            notification_quest_is_completed: true,
            notification_codex: "c".into(),
            notification_codex_group: "4".into(),
            last_selected_quest: "lq".into(),
            last_selected_quest_group: "lqg".into(),
            last_selected_completed_quest: "lc".into(),
            last_selected_completed_quest_group: "lcg".into(),
            last_selected_codex: "lx".into(),
            last_selected_codex_group: 6,
            notification_open_prc_tab: true,
            notification_content_id: "id".into(),
        }
    }

    /// `Close` (0x00707CB0) sets `NotificationCodex` (+0x120) to the empty text.
    #[test]
    fn close_empties_the_codex_notice() {
        let mut s = filled();
        s.close();
        assert_eq!(s.get(&["NotificationCodex"]).as_deref(), Some(""));
    }

    /// `Close` (0x00707CB0) sets `NotificationQuest` (+0xC0) to the empty text.
    #[test]
    fn close_empties_the_quest_notice() {
        let mut s = filled();
        s.close();
        assert_eq!(s.get(&["NotificationQuest"]).as_deref(), Some(""));
    }

    /// `Close` (0x00707CB0) sets `NotificationContentID` (+0x258) to the empty text.
    #[test]
    fn close_empties_the_content_id_notice() {
        let mut s = filled();
        s.close();
        assert_eq!(s.get(&["NotificationContentID"]).as_deref(), Some(""));
    }

    /// `Close` (0x00707CB0) writes only those three: the groups, the completed flag, the PRC tab and every `LastSelected*` stay.
    #[test]
    fn close_keeps_every_other_attribute() {
        let mut s = filled();
        s.close();
        let expected = Scene {
            notification_quest: String::new(),
            notification_codex: String::new(),
            notification_content_id: String::new(),
            ..filled()
        };
        assert_eq!(s, expected);
    }

    /// A close then a show (0x00707CB0, 0x00708280): the notices' groups are worked out again from the emptied notices.
    #[test]
    fn a_show_after_close_finds_no_notice_group() {
        let journal = crate::world::plots::journal::Journal {
            in_progress: vec![entry("q", "", "g")],
            ..Default::default()
        };
        let mut s = Scene::default();
        s.go_to_quest("q".into(), false);
        s.close();
        s.on_show(&journal, &[]);
        assert_eq!(s.notification_quest_group, "");
        assert_eq!(s.notification_codex_group, "0");
    }

    /// `GoToQuest` (0x00707DB0) sets `NotificationQuest` (+0xC0) to the quest given.
    #[test]
    fn go_to_quest_sets_the_quest_notice() {
        let mut s = filled();
        s.go_to_quest("new".into(), false);
        assert_eq!(s.get(&["NotificationQuest"]).as_deref(), Some("new"));
    }

    /// `GoToQuest` (0x00707DB0) sets `NotificationQuestIsCompleted` (+0x110) to the flag given, either way.
    #[test]
    fn go_to_quest_sets_the_completed_flag_given() {
        let mut s = Scene::default();
        s.go_to_quest("q".into(), true);
        assert_eq!(s.get(&["NotificationQuestIsCompleted"]).as_deref(), Some("1"));
        s.go_to_quest("q".into(), false);
        assert_eq!(s.get(&["NotificationQuestIsCompleted"]).as_deref(), Some("0"));
    }

    /// `GoToQuest` (0x00707DB0) empties `NotificationCodex` (+0x120).
    #[test]
    fn go_to_quest_empties_the_codex_notice() {
        let mut s = filled();
        s.go_to_quest("q".into(), false);
        assert_eq!(s.get(&["NotificationCodex"]).as_deref(), Some(""));
    }

    /// `GoToQuest` (0x00707DB0) sets `NotificationOpenPRCTab` (+0x248) to 0.
    #[test]
    fn go_to_quest_clears_the_prc_tab() {
        let mut s = filled();
        s.go_to_quest("q".into(), true);
        assert_eq!(s.get(&["NotificationOpenPRCTab"]).as_deref(), Some("0"));
    }

    /// `GoToQuest` (0x00707DB0) empties `NotificationContentID` (+0x258).
    #[test]
    fn go_to_quest_empties_the_content_id() {
        let mut s = filled();
        s.go_to_quest("q".into(), false);
        assert_eq!(s.get(&["NotificationContentID"]).as_deref(), Some(""));
    }

    /// `GoToQuest` (0x00707DB0) writes only its five attributes: the groups and every `LastSelected*` stay.
    #[test]
    fn go_to_quest_keeps_every_other_attribute() {
        let mut s = filled();
        s.go_to_quest("new".into(), false);
        let expected = Scene {
            notification_quest: "new".into(),
            notification_quest_is_completed: false,
            notification_codex: String::new(),
            notification_open_prc_tab: false,
            notification_content_id: String::new(),
            ..filled()
        };
        assert_eq!(s, expected);
    }

    /// `GoToCodex` (0x00707E30) empties `NotificationQuest` (+0xC0).
    #[test]
    fn go_to_codex_empties_the_quest_notice() {
        let mut s = filled();
        s.go_to_codex("c2".into());
        assert_eq!(s.get(&["NotificationQuest"]).as_deref(), Some(""));
    }

    /// `GoToCodex` (0x00707E30) sets `NotificationQuestIsCompleted` (+0x110) to 0.
    #[test]
    fn go_to_codex_clears_the_completed_flag() {
        let mut s = filled();
        s.go_to_codex("c2".into());
        assert_eq!(s.get(&["NotificationQuestIsCompleted"]).as_deref(), Some("0"));
    }

    /// `GoToCodex` (0x00707E30) sets `NotificationCodex` (+0x120) to the entry given.
    #[test]
    fn go_to_codex_sets_the_codex_notice() {
        let mut s = filled();
        s.go_to_codex("c2".into());
        assert_eq!(s.get(&["NotificationCodex"]).as_deref(), Some("c2"));
    }

    /// `GoToCodex` (0x00707E30) sets `NotificationOpenPRCTab` (+0x248) to 0.
    #[test]
    fn go_to_codex_clears_the_prc_tab() {
        let mut s = filled();
        s.go_to_codex("c2".into());
        assert_eq!(s.get(&["NotificationOpenPRCTab"]).as_deref(), Some("0"));
    }

    /// `GoToCodex` (0x00707E30) empties `NotificationContentID` (+0x258), its last set a tail jump (0x00707E9D).
    #[test]
    fn go_to_codex_empties_the_content_id() {
        let mut s = filled();
        s.go_to_codex("c2".into());
        assert_eq!(s.get(&["NotificationContentID"]).as_deref(), Some(""));
    }

    /// `GoToCodex` (0x00707E30) writes only its five attributes: the groups and every `LastSelected*` stay.
    #[test]
    fn go_to_codex_keeps_every_other_attribute() {
        let mut s = filled();
        s.go_to_codex("c2".into());
        let expected = Scene {
            notification_quest: String::new(),
            notification_quest_is_completed: false,
            notification_codex: "c2".into(),
            notification_open_prc_tab: false,
            notification_content_id: String::new(),
            ..filled()
        };
        assert_eq!(s, expected);
    }

    /// `GoToJournalPRCTab` (0x00707EA0) empties `NotificationQuest` (+0xC0).
    #[test]
    fn go_to_journal_prc_tab_empties_the_quest_notice() {
        let mut s = filled();
        s.go_to_journal_prc_tab("dlc".into());
        assert_eq!(s.get(&["NotificationQuest"]).as_deref(), Some(""));
    }

    /// `GoToJournalPRCTab` (0x00707EA0) empties `NotificationCodex` (+0x120).
    #[test]
    fn go_to_journal_prc_tab_empties_the_codex_notice() {
        let mut s = filled();
        s.go_to_journal_prc_tab("dlc".into());
        assert_eq!(s.get(&["NotificationCodex"]).as_deref(), Some(""));
    }

    /// `GoToJournalPRCTab` (0x00707EA0) sets `NotificationQuestIsCompleted` (+0x110) to 0.
    #[test]
    fn go_to_journal_prc_tab_clears_the_completed_flag() {
        let mut s = filled();
        s.go_to_journal_prc_tab("dlc".into());
        assert_eq!(s.get(&["NotificationQuestIsCompleted"]).as_deref(), Some("0"));
    }

    /// `GoToJournalPRCTab` (0x00707EA0) sets `NotificationOpenPRCTab` (+0x248) to 1, from a scene where it was 0.
    #[test]
    fn go_to_journal_prc_tab_opens_the_prc_tab() {
        let mut s = Scene::default();
        s.go_to_journal_prc_tab("dlc".into());
        assert_eq!(s.get(&["NotificationOpenPRCTab"]).as_deref(), Some("1"));
    }

    /// `GoToJournalPRCTab` (0x00707EA0) sets `NotificationContentID` (+0x258) to the id given, the caller's own argument
    /// passed on by the tail jump (0x00707F05); an empty id is set as empty.
    #[test]
    fn go_to_journal_prc_tab_sets_the_content_id_given() {
        let mut s = filled();
        s.go_to_journal_prc_tab("dlc".into());
        assert_eq!(s.get(&["NotificationContentID"]).as_deref(), Some("dlc"));
        s.go_to_journal_prc_tab(String::new());
        assert_eq!(s.get(&["NotificationContentID"]).as_deref(), Some(""));
    }

    /// `GoToJournalPRCTab` (0x00707EA0) writes only its five attributes: the groups and every `LastSelected*` stay.
    #[test]
    fn go_to_journal_prc_tab_keeps_every_other_attribute() {
        let mut s = filled();
        s.go_to_journal_prc_tab("dlc".into());
        let expected = Scene {
            notification_quest: String::new(),
            notification_quest_is_completed: false,
            notification_codex: String::new(),
            notification_open_prc_tab: true,
            notification_content_id: "dlc".into(),
            ..filled()
        };
        assert_eq!(s, expected);
    }

    /// A journal and codex for `OnShow` (0x00708280): quests q, lq and lc in groups g1, g2 and g3 (lc completed), codex
    /// entries c in group 4 and lx in group 6.
    fn show_data() -> (crate::world::plots::journal::Journal, Vec<CodexGroupView>) {
        let journal = crate::world::plots::journal::Journal {
            in_progress: vec![entry("q", "", "g1"), entry("lq", "", "g2")],
            completed: vec![entry("lc", "", "g3")],
            ..Default::default()
        };
        let group = |group, resref: &str| CodexGroupView {
            group,
            name: String::new(),
            entries: vec![crate::gui::views::CodexView {
                resref: resref.into(),
                ..Default::default()
            }],
        };
        (journal, vec![group(4, "c"), group(6, "lx")])
    }

    /// A scene pointing at `show_data`'s quests and entries, every group stale.
    fn stale() -> Scene {
        Scene {
            notification_quest: "q".into(),
            notification_codex: "c".into(),
            last_selected_quest: "lq".into(),
            last_selected_completed_quest: "lc".into(),
            last_selected_codex: "lx".into(),
            notification_quest_group: "old".into(),
            notification_codex_group: "old".into(),
            last_selected_quest_group: "old".into(),
            last_selected_completed_quest_group: "old".into(),
            last_selected_codex_group: 99,
            ..Default::default()
        }
    }

    /// `OnShow` (0x00708280) sets `NotificationQuestGroup` (+0xE8) to the notified quest's plot group, the old text replaced.
    #[test]
    fn on_show_sets_the_quest_notices_group() {
        let (journal, codex) = show_data();
        let mut s = stale();
        s.on_show(&journal, &codex);
        assert_eq!(s.notification_quest_group, "g1");
        // A quest the journal has not: GetPlotGroup's empty text, not the old group.
        s.notification_quest = "nowhere".into();
        s.on_show(&journal, &codex);
        assert_eq!(s.notification_quest_group, "");
    }

    /// `OnShow` (0x00708280) writes the notified codex entry's group into `NotificationCodexGroup` (+0x148) as decimal
    /// text (0x004C2B10), 0 for an entry in no group.
    #[test]
    fn on_show_writes_the_codex_notices_group_as_text() {
        let (journal, codex) = show_data();
        let mut s = stale();
        s.on_show(&journal, &codex);
        assert_eq!(s.notification_codex_group, "4");
        s.notification_codex = "nowhere".into();
        s.on_show(&journal, &codex);
        assert_eq!(s.notification_codex_group, "0");
    }

    /// `OnShow` (0x00708280) sets `LastSelectedQuestGroup` (+0x198) from `LastSelectedQuest` (+0x170).
    #[test]
    fn on_show_sets_the_last_quests_group() {
        let (journal, codex) = show_data();
        let mut s = stale();
        s.on_show(&journal, &codex);
        assert_eq!(s.last_selected_quest_group, "g2");
    }

    /// `OnShow` (0x00708280) sets `LastSelectedCompletedQuestGroup` (+0x1E8) from `LastSelectedCompletedQuest` (+0x1C0).
    #[test]
    fn on_show_sets_the_last_completed_quests_group() {
        let (journal, codex) = show_data();
        let mut s = stale();
        s.on_show(&journal, &codex);
        assert_eq!(s.last_selected_completed_quest_group, "g3");
    }

    /// `OnShow` (0x00708280) stores `LastSelectedCodexGroup` (+0x238) as the int itself (0x00708351), 0 for no group.
    #[test]
    fn on_show_stores_the_last_codexs_group_as_an_int() {
        let (journal, codex) = show_data();
        let mut s = stale();
        s.on_show(&journal, &codex);
        assert_eq!(s.last_selected_codex_group, 6);
        s.last_selected_codex = "nowhere".into();
        s.on_show(&journal, &codex);
        assert_eq!(s.last_selected_codex_group, 0);
    }

    /// `OnShow` (0x00708280) only reads what the groups are of: the notices, the completed flag, the selection, the PRC tab
    /// and the content id stay.
    #[test]
    fn on_show_writes_only_the_five_groups() {
        let (journal, codex) = show_data();
        let mut s = Scene {
            notification_quest_is_completed: true,
            notification_open_prc_tab: true,
            notification_content_id: "id".into(),
            ..stale()
        };
        let before = s.clone();
        s.on_show(&journal, &codex);
        let expected = Scene {
            notification_quest_group: "g1".into(),
            notification_codex_group: "4".into(),
            last_selected_quest_group: "g2".into(),
            last_selected_completed_quest_group: "g3".into(),
            last_selected_codex_group: 6,
            ..before
        };
        assert_eq!(s, expected);
    }

    /// `OnShow` (0x00708280) fills every group in the one call, before the base show (0x00A55820) lets the movie read them:
    /// a notice given just before the show has its group at once.
    #[test]
    fn on_show_has_the_groups_ready_when_it_returns() {
        let (journal, codex) = show_data();
        let mut s = Scene::default();
        s.go_to_codex("lx".into());
        s.on_show(&journal, &codex);
        assert_eq!(s.notification_codex_group, "6");
        s.go_to_quest("lc".into(), true);
        s.on_show(&journal, &codex);
        assert_eq!(s.notification_quest_group, "g3");
    }

    /// Each GoTo clears the others' notices (0x00707DB0, 0x00707E30, 0x00707EA0).
    #[test]
    fn each_notice_clears_the_others() {
        let mut s = Scene::default();
        s.go_to_quest("q".into(), true);
        s.go_to_codex("c".into());
        assert_eq!(s.notification_quest, "");
        assert!(!s.notification_quest_is_completed);
        assert_eq!(s.notification_codex, "c");
        s.go_to_journal_prc_tab("id".into());
        assert_eq!(s.notification_codex, "");
        assert!(s.notification_open_prc_tab);
        assert_eq!(s.notification_content_id, "id");
        s.go_to_quest("q".into(), false);
        assert!(!s.notification_open_prc_tab);
        assert_eq!(s.notification_content_id, "");
    }

    /// The constructor's ten string members, in the order it names them (0x00708732 to 0x00708BEE).
    const TEXT_MEMBERS: [&str; 10] = [
        "NotificationQuest",
        "NotificationQuestGroup",
        "NotificationCodex",
        "NotificationCodexGroup",
        "LastSelectedQuest",
        "LastSelectedQuestGroup",
        "LastSelectedCompletedQuest",
        "LastSelectedCompletedQuestGroup",
        "LastSelectedCodex",
        "NotificationContentID",
    ];

    /// The constructor (0x007083F0) makes the ten strings empty, the two bools false (BL, 0x00708508, 0x0070867A) and
    /// `LastSelectedCodexGroup` the int 0 (EBX, 0x00708666).
    #[test]
    fn gui_journal_0x007083f0_starts_empty_false_and_zero() {
        let s = Scene::default();
        for name in TEXT_MEMBERS {
            assert_eq!(s.get(&[name]).as_deref(), Some(""), "{name}");
        }
        assert!(!s.notification_quest_is_completed);
        assert!(!s.notification_open_prc_tab);
        assert_eq!(s.get(&["NotificationQuestIsCompleted"]).as_deref(), Some("0"));
        assert_eq!(s.get(&["NotificationOpenPRCTab"]).as_deref(), Some("0"));
        assert_eq!(s.last_selected_codex_group, 0);
        assert_eq!(s.get(&["LastSelectedCodexGroup"]).as_deref(), Some("0"));
    }

    /// The constructor (0x007083F0) names its thirteen members (slots +0xC and +0x14 on +0x1C): each is set and read back by
    /// its name; a name it did not give finds nothing and sets nothing.
    #[test]
    fn gui_journal_0x007083f0_names_its_thirteen_members() {
        let mut s = Scene::default();
        for name in TEXT_MEMBERS {
            assert!(s.set(name, &format!("v{name}")), "{name}");
        }
        assert!(s.set("NotificationQuestIsCompleted", "1"));
        assert!(s.set("NotificationOpenPRCTab", "1"));
        assert!(s.set("LastSelectedCodexGroup", "7"));
        for name in TEXT_MEMBERS {
            assert_eq!(s.get(&[name]), Some(format!("v{name}")), "{name}");
        }
        assert!(s.notification_quest_is_completed && s.notification_open_prc_tab);
        assert_eq!(s.notification_quest, "vNotificationQuest");
        assert_eq!(s.notification_content_id, "vNotificationContentID");
        assert_eq!(s.last_selected_codex_group, 7);
        assert_eq!(s.get(&["LastSelectedCodexGroup"]).as_deref(), Some("7"));
        let before = s.clone();
        assert!(!s.set("NotAMember", "x"));
        assert_eq!(s, before);
        assert_eq!(s.get(&["NotAMember"]), None);
    }

    /// While the journal is up, its movie shall read each group's priority as an unsigned 16-bit number (65535 for a group
    /// no quest was yet filed under) and its two Expanded flags as the journal holds them, and of the active quest the
    /// tag of its area and its offer. [`PlotGroup::PlotGroup` 0x006EC420; `Convert::Uint16ToString` 0x006F4E40;
    /// `JournalEntry` 0x006EBD60's AreaTag and OfferId]
    #[test]
    fn the_movie_reads_a_groups_priority_and_flags_and_the_active_quests_area() {
        use crate::gui::tree::Tree;
        use crate::gui::views::{GroupView, JournalView, QuestView};
        let t = Tree {
            journal: JournalView {
                plots: vec![QuestView {
                    resref: "quest".into(),
                    area: "den200ar_market".into(),
                    offer_id: "offer".into(),
                    ..Default::default()
                }],
                groups: vec![
                    GroupView {
                        resref: "grp".into(),
                        priority: 3,
                        expanded_in_current: true,
                        ..Default::default()
                    },
                    GroupView {
                        priority: crate::world::plots::journal::PLOT_GROUP_UNSET,
                        expanded_in_completed: true,
                        ..Default::default()
                    },
                ],
                active: "quest".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let read = |path: &str| t.get(path).unwrap();
        assert_eq!(read("Journal.PlotGroups.0.Priority"), "3");
        assert_eq!(read("Journal.PlotGroups.1.Priority"), "65535", "unset, not -1");
        assert_eq!(
            (
                read("Journal.PlotGroups.0.ExpandedInCurrentQuests").as_str(),
                read("Journal.PlotGroups.0.ExpandedInCompletedQuests").as_str()
            ),
            ("1", "0")
        );
        assert_eq!(read("Journal.PlotGroups.1.ExpandedInCompletedQuests"), "1");
        assert_eq!(read("Journal.ActivePlot.AreaTag"), "den200ar_market");
        assert_eq!(read("Journal.ActivePlot.OfferId"), "offer");
    }
}
