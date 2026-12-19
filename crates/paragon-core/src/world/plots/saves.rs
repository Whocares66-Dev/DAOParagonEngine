//! The plots and the journal made for a new game, put back from a save, and written to one.
//!
//! A new game, in order ([`load_plot_resources`]):
//! 1. The module's journal is made with a codex section for each `plottypes` row that is a codex type
//!    ([`crate::world::codex::Codex::from_plot_types`]).
//! 2. The party's plot manager enters every plot of the install's files with its file's words.
//! 3. Each plot taken tells the journal: a codex plot gets its locked article in its type's section, a heading plot its
//!    heading. After the last, the heading "" (the unsorted quests) is added and the codex is sorted.
//!
//! A load, in the order `GameModeLoading::UpdateGameLoad` (0x006C76F0) runs it ([`read_journal_from_save`],
//! then [`load_plots_from_save`]):
//! 1. The journal's own read: the saved headings, the quests in progress replayed through `UpdateEntry`, the completed
//!    ones through `UpdateEntry` then `CompletePlot` with no event, the orphans, the destinations, the conversations,
//!    the story text, and the active quest last.
//! 2. The plot manager's headings named again after the saved ones (`LoadPlotResources` at the party's creation).
//! 3. The plot manager's load: the saved words over each plot's, then each codex plot's stored flags that are set
//!    unlock its article with no alert and no event, unread exactly when the save's unread list names it.
//!
//! A save: the plot manager writes every plot it holds and the codex's unread articles; the journal its three quest
//! lists, the headings, the destinations, the conversations, the story text and the active quest (the host's writer
//! reads them).
//!
//! It stands for `PlotManager::LoadPlotResources` 0x0075DB80, `PlotManager::Load` 0x0075E300, `Journal::ReadFromSave`
//! 0x006F7290, `Journal::Journal` 0x006F6350 (the codex part), `Journal::AddCodexEntry` 0x006F4150 and
//! `Journal::SortCodexEntries` 0x006F5750.

use std::sync::Arc;

use crate::game::Game;
use crate::world::plots::journal::{Journal, JournalEntry, UNSORTED_QUESTS_NAME};
use crate::world::plots::plot::{FIRST_DEFINED, PlotData, PlotFile, is_codex_type};
use crate::world::plots::told::talk;

/// A heading as a save keeps it (the GROU list, 0x408D): no name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SavedPlotGroup {
    pub resref: String,
    pub priority: u16,
    pub open_in_current: bool,
    pub open_in_completed: bool,
}

/// The journal as a save keeps it (`Journal::WriteToSave` 0x006ED770).
#[derive(Clone, Debug, Default)]
pub struct SavedJournal {
    pub groups: Vec<SavedPlotGroup>,
    pub in_progress: Vec<JournalEntry>,
    pub completed: Vec<JournalEntry>,
    pub orphans: Vec<JournalEntry>,
    pub destinations: Vec<(String, Vec<String>)>,
    pub conversations: Vec<Vec<[u32; 3]>>,
    /// `u32::MAX` for none.
    pub story_text: u32,
    /// The story text's own string, "" for none (`Journal::story_text_string`).
    pub story_text_string: String,
    pub active_quest: String,
}

/// A new game's journal and plots: steps 1 to 3 of the file's head. `files`: the install's `.plo` resources in the
/// order the resource manager lists them.
pub fn load_plot_resources(game: &mut Game<'_>, files: impl IntoIterator<Item = PlotFile>) {
    game.world.plots_mut().journal.codex = crate::world::codex::Codex::from_plot_types(game.tables);
    let taken = game.world.plots_mut().manager.load_plot_resources(files);
    let data = game.tables;
    game.world
        .plots_mut()
        .journal
        .file_plot_resources(&taken, |entry_type| is_codex_type(data, entry_type));
}

/// `Journal::ReadFromSave` (0x006F7290), steps 1 and 2 of a load: the journal made anew from the save, keeping the
/// codex and the headings the plot manager's files gave it, which are named again after the saved ones. Each saved
/// quest in progress is filed (`UpdateEntry` 0x006F5040 at 0x006F77BA); each completed one is filed Updated
/// (0x006F7B16) and completed with no event (`CompletePlot` 0x006F5380 at 0x006F7B2B); each waiting part is added
/// (`AddEntry` at 0x006F7DB0).
///
/// Improvement over the exe: the exe's reload puts a completed quest's parts back among the quests in progress,
/// Completed and Updated set, and its next save writes them there, so the journal drifts at every save and load
/// (`CompletePlot` 0x006F5380 only marks a part, 0x006F541B, when the replay at 0x006F7B2B completes it). Here the
/// parts saved in the completed list stay there as saved, in their order, Updated cleared and their own Completed kept
/// (review fix #67, `dfd45265b`).
pub fn read_journal_from_save(game: &mut Game<'_>, saved: SavedJournal) {
    let text = talk(game.tables);
    let journal = &mut game.world.plots_mut().journal;
    let plot_manager_groups = std::mem::take(&mut journal.groups);
    *journal = Journal {
        codex: std::mem::take(&mut journal.codex),
        ..Default::default()
    };
    for g in &saved.groups {
        journal.read_plot_group_from_save(&g.resref, g.priority, g.open_in_current, g.open_in_completed);
    }
    for entry in saved.in_progress {
        journal.update_entry(entry, &text);
    }
    let mut deferred_parts = Vec::new();
    for entry in saved.completed {
        if journal.is_completed_descendant(&entry) {
            journal.file_completed_entry(entry, &text);
        } else {
            let resref = entry.resref.clone();
            let has_parent = !entry.parent.is_empty() && !journal.has_group(&entry.parent);
            journal.update_entry(JournalEntry { updated: true, ..entry }, &text);
            if has_parent {
                deferred_parts.push(resref);
            } else {
                journal.complete_plot(&resref, &text);
            }
        }
    }
    for resref in deferred_parts {
        journal.move_in_progress_to_completed(&resref);
    }
    for entry in saved.orphans {
        journal.add_entry(entry);
    }
    for (tag, guids) in saved.destinations {
        for guid in guids {
            journal.add_plot_destination(&tag, &guid);
        }
    }
    journal.read_conversations_from_save(&saved.conversations);
    journal.story_text = saved.story_text;
    journal.story_text_string = saved.story_text_string;
    journal.set_active_plot(&saved.active_quest);
    for g in &plot_manager_groups {
        journal.add_plot_group(&g.resref, g.name);
    }
}

/// `PlotManager::Load` (0x0075E300) restores flag words through [`super::manager::PlotManager::load`],
/// then silently replays the stored flags into the codex. Only entries on the saved unread list are marked updated.
pub fn load_plots_from_save(game: &mut Game<'_>, saved: &[(String, [u32; 4])], unread: &[String]) {
    let plots = game.world.plots_mut();
    plots.manager.load(saved);
    for entry in plots.manager.entries() {
        let Some(plot) = entry.plot().filter(|p| is_codex_type(game.tables, p.entry_type)) else {
            continue;
        };
        // Every stored flag set unlocks, text or not (0x0075E78F makes no has-text test, where a set does): a flag
        // the plot does not list gives no text.
        let flags = entry.flags();
        let updated = unread.contains(&plot.resref);
        for flag in (0..FIRST_DEFINED).filter(|&flag| flags.get(flag)) {
            let text = plot.flag(flag).map_or(u32::MAX, |f| f.journal);
            plots
                .journal
                .codex
                .set_entry_description(&plot.resref, flag as usize, text, updated);
        }
    }
}

impl Journal {
    /// The journal's part of `LoadPlotResources` (0x0075DB80): each plot taken, in turn, of a codex type gets a locked
    /// article in its type's section (`AddCodexEntry` 0x006F4150), and each heading plot its heading (`AddPlotGroup`);
    /// the two tests are made one after the other, neither skipping the other. After the last plot, the heading "" and
    /// the codex sorted (`SortCodexEntries` 0x006F5750).
    pub fn file_plot_resources(&mut self, taken: &[Arc<PlotData>], is_codex: impl Fn(i32) -> bool) {
        for plot in taken {
            if is_codex(plot.entry_type) {
                self.codex.add_codex_entry(plot.entry_type, &plot.resref, plot.name);
            }
            if plot.is_group() {
                self.add_plot_group(&plot.resref, plot.name);
            }
        }
        self.add_plot_group("", UNSORTED_QUESTS_NAME);
        self.codex.sort_codex_entries();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::World;

    /// `Journal::ReadFromSave` (0x006F7290) replays every saved `(tag, guid)` pair through `AddPlotDestination`
    /// (0x006F6130), preserving sorted UTF-16 order, merging duplicate tags, and dropping empty tags or empty GUID
    /// lists so `partition_point` invariants hold for subsequent inserts.
    #[test]
    fn read_journal_from_save_replays_destinations_through_add_plot_destination() {
        let mut world = World::default();
        let saved = SavedJournal {
            destinations: vec![
                ("zebra".into(), vec!["g_z".into()]),
                (String::new(), vec!["g_empty".into()]),
                ("npc".into(), vec!["g_1".into()]),
                ("no_guids".into(), Vec::new()),
                ("alpha".into(), vec!["g_a".into()]),
                ("npc".into(), vec!["g_2".into()]),
            ],
            ..Default::default()
        };
        read_journal_from_save(&mut Game::bare(&mut world), saved);

        let journal = &mut world.plots_mut().journal;
        assert_eq!(
            journal.destinations,
            vec![
                ("alpha".into(), vec!["g_a".into()]),
                ("npc".into(), vec!["g_1".into(), "g_2".into()]),
                ("zebra".into(), vec!["g_z".into()]),
            ]
        );
        journal.add_plot_destination("middle", "g_m");
        assert_eq!(
            journal.destinations,
            vec![
                ("alpha".into(), vec!["g_a".into()]),
                ("middle".into(), vec!["g_m".into()]),
                ("npc".into(), vec!["g_1".into(), "g_2".into()]),
                ("zebra".into(), vec!["g_z".into()]),
            ]
        );
    }
}
