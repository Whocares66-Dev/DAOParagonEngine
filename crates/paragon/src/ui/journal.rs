//! The journal and the codex (issue #19): the game's own `journal` movie over what the plots hold. The engine's journal is
//! derived from plot flags as they are set (paragon-script's `journal_flag`: a quest plot, entry type 1 of plottypes, takes
//! the text of the flag set); the codex is every plot of a codex type (plottypes' IsCodex), unlocked once one of its flags is
//! set, its descriptions the journal texts of the flags set, in flag order. Names and texts are the talk table's.
//!
//! Read from the movie's own scripts (`Journal.PlotList`, `CompletedPlots`, `PlotGroups`, `CodexGroups` and their members,
//! DAOLib dev/gui_data_paths.csv, dev/PLOTS.md) and from what Eluvian's journal tool answers in a save of the original.
//! Inferred (not read in the exe): the order of the codex's entries within a group (priority, then name), a quest's
//! objective being the first line of its text, and which quests a finished plot takes with it.
//!
//! The scene (`GUIJournal`, scene 9, one object for the whole game, built with the GUI system, 0x007083F0) keeps what the movie
//! selected and what a notice points at ([`Scene`]): its show fills the groups (0x00708280), its close clears the three notices
//! and keeps the selection (0x00707CB0), so a reopened journal lands where it was left and a quest alert on its quest.

use crate::conversation::dialogue::Talks;
use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use crate::ui::tree::{CodexGroupView, CodexView, GroupView, QuestView, Screen};
use crate::world::level::Install;
use bevy::prelude::*;
use std::collections::HashSet;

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
    pub fn go_to_prc_tab(&mut self, content: String) {
        self.notification_quest.clear();
        self.notification_quest_is_completed = false;
        self.notification_codex.clear();
        self.notification_open_prc_tab = true;
        self.notification_content_id = content;
    }

    /// `OnShow` (0x00708280): each group from what it is the group of, the codex's written as text into a string
    /// (`NotificationCodexGroup` +0x148, 0x004C2B10), the last codex's as the int it is.
    pub fn on_show(&mut self, journal: &paragon_script::Journal, codex: &[CodexGroupView]) {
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
pub fn plot_group(journal: &paragon_script::Journal, quest: &str) -> String {
    let mut key = quest;
    for _ in 0..=journal.active.len() + journal.completed.len() {
        let Some(entry) = journal
            .active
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

/// The scene shown (`SetFullScreenGUI Journal`, every path to it): what it reads is made now, before the movie's first frame, and
/// its show runs on it (0x00708280, the journal being the world's).
pub(crate) fn on_show(tree: &SharedTree, world: &ScriptWorld, install: &daolib_sys::Index, talks: &Talks) {
    let types = codex_types(install, talks);
    let view = view_of(&world.0, install, talks, &types);
    let mut t = tree.0.lock().unwrap();
    t.journal_scene.on_show(&world.0.journal, &view.codex);
    t.journal = view;
}

#[derive(Default)]
pub struct Watch {
    next: f32,
    /// The screen was up at the last look: its going is the scene's close.
    /// Codex entries unlocked when the game was first looked at: the player has had those; later ones are new.
    known: Option<HashSet<String>>,
}

/// A quest group's `Priority` as the engine's journal serves it, read from `Journal.PlotGroups.<n>.Priority` in a save of the
/// original (Eluvian, 2026-10-19): the campaign's groups in the order of the story, the premium content's 0, the rest 65535. It
/// is not the group plot's own PlotPriority (1 for every one); where it comes from is not read.
fn group_priority(resref: &str) -> i32 {
    match resref {
        "gwb_plot_group" => 0,
        "bed_plot_group" => 1,
        "pre_plot_group" => 2,
        "kor_plot_group" => 3,
        "mnp_plot_group" => 4,
        "lot_plot_group" => 5,
        "cmp_plot_group" => 6,
        "arl_plot_group" => 7,
        "cir_plot_group" => 8,
        "urn_plot_group" => 9,
        "orz_plot_group" => 10,
        _ => 65535,
    }
}

fn quest(talks: &Talks, e: &paragon_script::JournalEntry) -> QuestView {
    QuestView {
        resref: e.resref.clone(),
        parent: e.parent.clone(),
        group: e.group.clone(),
        name: e.title.and_then(|t| talks.string(t)).unwrap_or_default(),
        description: e.text.and_then(|t| talks.string(t)).unwrap_or_default(),
        completed: e.completed,
        updated: e.updated,
        area: String::new(),
    }
}

/// The plots of a codex type that are unlocked (any flag set), by resref.
fn unlocked(
    world: &paragon_script::World,
    plots: &[std::sync::Arc<paragon_script::PlotData>],
    codex: &[i32],
) -> HashSet<String> {
    plots
        .iter()
        .filter(|p| codex.contains(&p.entry_type))
        .filter(|p| {
            world
                .plot_words(&p.guid.to_ascii_lowercase(), p.stored)
                .iter()
                .any(|w| *w != 0)
        })
        .map(|p| p.resref.clone())
        .collect()
}

/// The rows of plottypes that are codex groups (IsCodex): (row, the group's name).
fn codex_types(install: &daolib_sys::Index, talks: &Talks) -> Vec<(i32, String)> {
    install
        .worksheet_rows(108)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|row| {
            let number = |c: &str| install.worksheet_cell(108, row, c).ok()?.number();
            (number("IsCodex")? != 0.0).then(|| {
                (
                    row,
                    number("GUILabel")
                        .and_then(|n| talks.string(n as u32))
                        .unwrap_or_default(),
                )
            })
        })
        .collect()
}

/// The journal's close (0x00707CB0): the codex, quest and content id notices cleared and the selection kept.
pub(crate) fn close(cx: &mut crate::ui::gui::Cx) {
    cx.tree.0.lock().unwrap().journal_scene.close();
}

/// While the journal is up its view is kept (and the codex's unlocked set watched twice a second all the time, to know which
/// entries are new).
pub fn journal_view(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    install: Res<Install>,
    talks: Res<Talks>,
    time: Res<Time<Real>>,
    mut watch: Local<Watch>,
    mut types: Local<Option<Vec<(i32, String)>>>,
) {
    let up = tree.0.lock().unwrap().up(Screen::Journal);
    if !up && watch.known.is_some() && time.elapsed_secs() < watch.next {
        return;
    }
    watch.next = time.elapsed_secs() + 0.5;
    let types = types.get_or_insert_with(|| codex_types(&install.0, &talks));
    let ids: Vec<i32> = types.iter().map(|(r, _)| *r).collect();
    let plots: &[std::sync::Arc<paragon_script::PlotData>] = crate::scripting::plots::all(&install.0);
    let now = unlocked(&world.0, plots, &ids);
    if watch.known.is_none() {
        // The first look: what is unlocked is read.
        world.0.journal.codex_read.extend(now.iter().cloned());
        watch.known = Some(now.clone());
    }
    if !up {
        return;
    }
    let view = view_of(&world.0, &install.0, &talks, types);
    let mut t = tree.0.lock().unwrap();
    if t.journal != view {
        t.journal = view;
    }
}

/// What the screen reads of the journal, as the world has it now.
fn view_of(
    w: &paragon_script::World,
    install: &daolib_sys::Index,
    talks: &Talks,
    types: &[(i32, String)],
) -> crate::ui::tree::JournalView {
    let plots: &[std::sync::Arc<paragon_script::PlotData>] = crate::scripting::plots::all(install);
    let j = &w.journal;
    let plots_view: Vec<QuestView> = j.active.iter().map(|e| quest(talks, e)).collect();
    let completed: Vec<QuestView> = j.completed.iter().map(|e| quest(talks, e)).collect();
    // The groups the quests are filed under, by priority.
    let mut groups: Vec<GroupView> = Vec::new();
    for q in plots_view.iter().chain(&completed).filter(|q| !q.group.is_empty()) {
        if groups.iter().any(|g| g.resref == q.group) {
            continue;
        }
        let plot = crate::scripting::plots::plot(install, &q.group);
        groups.push(GroupView {
            resref: q.group.clone(),
            name: plot
                .as_ref()
                .and_then(|p| talks.string(p.name))
                .unwrap_or_else(|| q.group.clone()),
            priority: group_priority(&q.group),
        });
    }
    // (The screen's own list sorts them, the highest priority first.)
    if plots_view
        .iter()
        .chain(&completed)
        .any(|q| q.group.is_empty() && q.parent.is_empty())
    {
        groups.push(GroupView {
            resref: String::new(),
            name: "Unsorted Quests".into(),
            priority: -1,
        });
    }
    // The codex.
    let mut codex: Vec<CodexGroupView> = Vec::new();
    for (row, name) in types.iter() {
        let mut entries = Vec::new();
        for p in plots.iter().filter(|p| p.entry_type == *row) {
            let words = w.plot_words(&p.guid.to_ascii_lowercase(), p.stored);
            let locked = words.iter().all(|x| *x == 0);
            let descriptions = if locked {
                Vec::new()
            } else {
                p.flags
                    .iter()
                    .filter(|f| paragon_script::plot_stored(&words, f.id) && f.journal != u32::MAX)
                    .filter_map(|f| talks.string(f.journal))
                    .collect()
            };
            entries.push(CodexView {
                resref: p.resref.clone(),
                name: talks.string(p.name).unwrap_or_else(|| p.resref.clone()),
                locked,
                updated: !locked && !j.codex_read.contains(&p.resref),
                index: entries.len() as i32 + 1,
                descriptions,
            });
        }
        if !entries.is_empty() {
            codex.push(CodexGroupView {
                group: *row,
                name: name.clone(),
                entries,
            });
        }
    }
    crate::ui::tree::JournalView {
        plots: plots_view,
        completed,
        groups,
        codex,
        active: j.marked.clone(),
    }
}

/// The journal's messages: the active quest marked, a codex entry read. True where it was one.
pub fn message(message: &str, world: &mut ScriptWorld, tree: &SharedTree) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    match name {
        "Journal.SetActiveQuest" => world.0.journal.marked = args.trim().to_owned(),
        "Journal.MarkCodexAsRead" => {
            world.0.journal.codex_read.insert(args.trim().to_owned());
        }
        "Journal.MarkAllCodexAsRead" => {
            let all: Vec<String> = tree
                .0
                .lock()
                .unwrap()
                .journal
                .codex
                .iter()
                .flat_map(|g| g.entries.iter().map(|e| e.resref.clone()))
                .collect();
            world.0.journal.codex_read.extend(all);
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(resref: &str, parent: &str, group: &str) -> paragon_script::JournalEntry {
        paragon_script::JournalEntry {
            resref: resref.into(),
            parent: parent.into(),
            group: group.into(),
            completed: false,
            title: None,
            text: None,
            updated: false,
            area: String::new(),
        }
    }

    /// GetPlotGroup (0x006EBC70): the quest's own group, else the nearest parent's, active before completed, exact case.
    #[test]
    fn a_quests_group_is_its_own_else_its_nearest_parents() {
        let journal = paragon_script::Journal {
            active: vec![entry("own", "", "cir_plot_group"), entry("child", "middle", "")],
            completed: vec![entry("middle", "top", ""), entry("top", "", "arl_plot_group")],
            ..Default::default()
        };
        assert_eq!(plot_group(&journal, "own"), "cir_plot_group");
        assert_eq!(plot_group(&journal, "child"), "arl_plot_group");
        assert_eq!(plot_group(&journal, "CHILD"), "");
        assert_eq!(plot_group(&journal, "nowhere"), "");
        assert_eq!(plot_group(&journal, ""), "");
    }

    #[test]
    fn a_parent_chain_that_loops_ends() {
        let journal = paragon_script::Journal {
            active: vec![entry("a", "b", ""), entry("b", "a", "")],
            ..Default::default()
        };
        assert_eq!(plot_group(&journal, "a"), "");
    }

    /// GetCodexGroup (0x006EE300): the first group holding the entry, else 0.
    #[test]
    fn a_codex_entrys_group_is_the_first_holding_it() {
        let group = |group, resref: &str| CodexGroupView {
            group,
            name: String::new(),
            entries: vec![crate::ui::tree::CodexView {
                resref: resref.into(),
                ..Default::default()
            }],
        };
        let codex = [group(3, "a"), group(5, "b"), group(7, "b")];
        assert_eq!(codex_group(&codex, "b"), 5);
        assert_eq!(codex_group(&codex, "z"), 0);
    }

    /// Show fills the groups from what they are of (0x00708280); close clears the notices and keeps the selection (0x00707CB0).
    #[test]
    fn show_fills_the_groups_and_close_keeps_the_selection() {
        let journal = paragon_script::Journal {
            active: vec![entry("q", "", "g")],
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

    /// Each GoTo clears the others' notices (0x00707DB0, 0x00707E30, 0x00707EA0).
    #[test]
    fn each_notice_clears_the_others() {
        let mut s = Scene::default();
        s.go_to_quest("q".into(), true);
        s.go_to_codex("c".into());
        assert_eq!(s.notification_quest, "");
        assert!(!s.notification_quest_is_completed);
        assert_eq!(s.notification_codex, "c");
        s.go_to_prc_tab("id".into());
        assert_eq!(s.notification_codex, "");
        assert!(s.notification_open_prc_tab);
        assert_eq!(s.notification_content_id, "id");
        s.go_to_quest("q".into(), false);
        assert!(!s.notification_open_prc_tab);
        assert_eq!(s.notification_content_id, "");
    }
}
