//! The plots and the journal made for a new game, put back from a save, and written to one.
//!
//! A new game, in order ([`Functions::load_plot_resources`]):
//! 1. The module's journal is made with a codex section for each `plottypes` row that is a codex type
//!    ([`crate::world::codex::Codex::from_plot_types`]).
//! 2. The party's plot manager enters every plot of the install's files with its file's words.
//! 3. Each plot taken tells the journal: a codex plot gets its locked article in its type's section, a heading plot its
//!    heading. After the last, the heading "" (the unsorted quests) is added and the codex is sorted.
//!
//! A load, in the order `GameModeLoading::UpdateGameLoad` (0x006C76F0) runs it ([`Functions::read_journal_from_save`], then
//! [`Functions::load_plots_from_save`]):
//! 1. The journal's own read: the saved headings, the quests in progress replayed through `UpdateEntry`, the completed ones
//!    through `UpdateEntry` then `CompletePlot` with no event, the orphans, the destinations, the conversations, the story
//!    text, and the active quest last.
//! 2. The plot manager's headings named again after the saved ones (`LoadPlotResources` at the party's creation).
//! 3. The plot manager's load: the saved words over each plot's, then each codex plot's stored flags that are set unlock
//!    its article with no alert and no event, unread exactly when the save's unread list names it.
//!
//! A save: the plot manager writes every plot it holds and the codex's unread articles; the journal its three quest lists,
//! the headings, the destinations, the conversations, the story text and the active quest (the host's writer reads them).
//!
//! It stands for `PlotManager::LoadPlotResources` 0x0075DB80, `PlotManager::Load` 0x0075E300, `Journal::ReadFromSave`
//! 0x006F7290, `Journal::Journal` 0x006F6350 (the codex part), `Journal::AddCodexEntry` 0x006F4150 and
//! `Journal::SortCodexEntries` 0x006F5750.

use std::sync::Arc;

use crate::scripting::commands::Functions;
use crate::world::plots::journal::{JournalEntry, UNSORTED_QUESTS_NAME};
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
    pub active_quest: String,
}

impl Functions<'_> {
    /// A new game's journal and plots: steps 1 to 3 of the file's head. `files`: the install's `.plo` resources in the order
    /// the resource manager lists them.
    pub fn load_plot_resources(&mut self, files: impl IntoIterator<Item = PlotFile>) {
        self.game.world.plots_mut().journal.codex = crate::world::codex::Codex::from_plot_types(self.game.tables);
        let taken = self.game.world.plots_mut().manager.load_plot_resources(files);
        let data = self.game.tables;
        self.game
            .world
            .plots_mut()
            .journal
            .file_plot_resources(&taken, |entry_type| is_codex_type(data, entry_type));
    }

    /// Step 1 and 2 of a load: the journal made anew from the save, keeping the codex and the headings the plot manager's
    /// files gave it, which are named again after the saved ones.
    pub fn read_journal_from_save(&mut self, saved: SavedJournal) {
        let text = talk(self.game.tables);
        let journal = &mut self.game.world.plots_mut().journal;
        let plot_manager_groups = std::mem::take(&mut journal.groups);
        *journal = crate::world::plots::journal::Journal {
            codex: std::mem::take(&mut journal.codex),
            ..Default::default()
        };
        for g in &saved.groups {
            journal.read_plot_group_from_save(&g.resref, g.priority, g.open_in_current, g.open_in_completed);
        }
        for entry in saved.in_progress {
            journal.update_entry(entry, &text);
        }
        for entry in saved.completed {
            let resref = entry.resref.clone();
            journal.update_entry(JournalEntry { updated: true, ..entry }, &text);
            journal.complete_plot(&resref, &text);
        }
        for entry in saved.orphans {
            journal.add_entry(entry);
        }
        journal.destinations = saved.destinations;
        journal.read_conversations_from_save(&saved.conversations);
        journal.story_text = saved.story_text;
        journal.set_active_plot(&saved.active_quest);
        for g in &plot_manager_groups {
            journal.add_plot_group(&g.resref, g.name);
        }
    }

    /// Step 3 of a load (`PlotManager::Load` 0x0075E300): the saved words back, then the codex unlocked from the flags.
    pub fn load_plots_from_save(&mut self, saved: &[(String, [u32; 4])], unread: &[String]) {
        self.game.world.plots_mut().manager.load(saved);
        let data = self.game.tables;
        let codex_plots: Vec<(Arc<PlotData>, crate::world::plots::plot::StoredFlags)> = self
            .game
            .world
            .plots()
            .manager
            .entries()
            .filter_map(|e| e.plot().map(|p| (Arc::clone(p), e.flags())))
            .filter(|(p, _)| is_codex_type(data, p.entry_type))
            .collect();
        for (plot, flags) in codex_plots {
            // Every stored flag set unlocks, text or not (0x0075E78F makes no has-text test, where a set does): a flag the
            // plot does not list gives no text.
            let set = (0..FIRST_DEFINED)
                .filter(|&flag| flags.get(flag))
                .map(|flag| (flag as usize, plot.flag(flag).map_or(u32::MAX, |f| f.journal)));
            self.game
                .world
                .plots_mut()
                .journal
                .codex
                .load_plot(&plot.resref, set, unread);
        }
    }
}

impl crate::world::plots::journal::Journal {
    /// The journal's part of `LoadPlotResources` (0x0075DB80): each plot taken, in turn, of a codex type gets a locked
    /// article in its type's section (`AddCodexEntry` 0x006F4150), and each heading plot its heading (`AddPlotGroup`); the
    /// two tests are made one after the other, neither skipping the other. After the last plot, the heading "" and the
    /// codex sorted (`SortCodexEntries` 0x006F5750).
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
