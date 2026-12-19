//! The journal screen's rules: `GUIJournal`'s attributes (the constructor 0x007083F0), `GoToQuest`, `OnShow`, `Close`,
//! the group lookups (`Journal::GetPlotGroup` 0x006EBC70, `GetCodexGroup` 0x006EE300) and the quest groups' priority.

mod tree;

pub use tree::{quest_view, story_text, take_group_writes};

use super::openers::flag;
use crate::gui::views::CodexGroupView;
use crate::world::plots::journal::Journal;

/// `GUIJournal`'s thirteen attributes (the constructor 0x007083F0: +0xC0 to +0x258).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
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
        let is_set = || value.trim().parse::<f64>().is_ok_and(|v| v != 0.0);
        match name {
            "NotificationQuest" => value.clone_into(&mut self.notification_quest),
            "NotificationQuestGroup" => value.clone_into(&mut self.notification_quest_group),
            "NotificationQuestIsCompleted" => self.notification_quest_is_completed = is_set(),
            "NotificationCodex" => value.clone_into(&mut self.notification_codex),
            "NotificationCodexGroup" => value.clone_into(&mut self.notification_codex_group),
            "LastSelectedQuest" => value.clone_into(&mut self.last_selected_quest),
            "LastSelectedQuestGroup" => value.clone_into(&mut self.last_selected_quest_group),
            "LastSelectedCompletedQuest" => value.clone_into(&mut self.last_selected_completed_quest),
            "LastSelectedCompletedQuestGroup" => value.clone_into(&mut self.last_selected_completed_quest_group),
            "LastSelectedCodex" => value.clone_into(&mut self.last_selected_codex),
            "LastSelectedCodexGroup" => self.last_selected_codex_group = value.trim().parse().unwrap_or(0),
            "NotificationOpenPRCTab" => self.notification_open_prc_tab = is_set(),
            "NotificationContentID" => value.clone_into(&mut self.notification_content_id),
            _ => return false,
        }
        true
    }

    fn set_notice(&mut self, quest: String, completed: bool, codex: String, prc_tab: bool, content: String) {
        self.notification_quest = quest;
        self.notification_quest_is_completed = completed;
        self.notification_codex = codex;
        self.notification_open_prc_tab = prc_tab;
        self.notification_content_id = content;
    }

    /// `GoToQuest` (0x00707DB0): the quest and whether it is completed; the codex, the PRC tab and the content id
    /// cleared.
    pub fn go_to_quest(&mut self, quest: String, completed: bool) {
        self.set_notice(quest, completed, String::new(), false, String::new());
    }

    /// `GoToCodex` (0x00707E30): the entry; the quest, its completed flag, the PRC tab and the content id cleared.
    pub fn go_to_codex(&mut self, entry: String) {
        self.set_notice(String::new(), false, entry, false, String::new());
    }

    /// `GoToJournalPRCTab` (0x00707EA0): the PRC tab and its content id; the quest, its completed flag and the codex
    /// cleared.
    pub fn go_to_journal_prc_tab(&mut self, content: String) {
        self.set_notice(String::new(), false, String::new(), true, content);
    }

    /// `OnShow` (0x00708280): each group from what it is the group of, the codex's written as text into a string
    /// (`NotificationCodexGroup` +0x148, 0x004C2B10), the last codex's as the int it is.
    pub fn on_show(&mut self, journal: &Journal, codex: &[CodexGroupView]) {
        plot_group_name(journal, &self.notification_quest).clone_into(&mut self.notification_quest_group);
        self.notification_codex_group = codex_group(codex, &self.notification_codex).to_string();
        plot_group_name(journal, &self.last_selected_quest).clone_into(&mut self.last_selected_quest_group);
        plot_group_name(journal, &self.last_selected_completed_quest)
            .clone_into(&mut self.last_selected_completed_quest_group);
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

/// `Journal::GetPlotGroup` (0x006EBC70): the quest found by its exact resref (0x006EBA40 compares with
/// `std::wstring::compare` through 0x004C0DE0, read in Ghidra) in the active plots, else the completed; its group, else
/// the same of its parent; none found, or a quest with neither, empty. (The exe has no guard against a parent chain
/// that loops; a chain can be no longer than the lists, so here it ends there.)
pub fn plot_group(journal: &Journal, quest: &str) -> String {
    plot_group_name(journal, quest).to_owned()
}

fn plot_group_name<'a>(journal: &'a Journal, quest: &str) -> &'a str {
    let mut key = quest;
    for _ in 0..=journal.in_progress.len() + journal.completed.len() {
        let Some(entry) = journal
            .in_progress
            .iter()
            .chain(&journal.completed)
            .find(|e| e.resref == key)
        else {
            return "";
        };
        if !entry.group.is_empty() || entry.parent.is_empty() {
            return &entry.group;
        }
        key = &entry.parent;
    }
    ""
}

/// `Journal::GetCodexGroup` (0x006EE300): the number of the first codex group holding the entry (its exact resref,
/// 0x006EC7D0 through 0x004C0DE0), else 0.
pub fn codex_group(codex: &[CodexGroupView], entry: &str) -> i32 {
    codex
        .iter()
        .find(|g| g.entries.iter().any(|e| e.resref == entry))
        .map_or(0, |g| g.group)
}

#[cfg(test)]
mod tests;
