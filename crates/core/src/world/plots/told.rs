//! What the player is told when a plot flag becomes TRUE: the end of a set (flags.rs), after the flag is stored. It
//! turns "this flag became true" into a quest listed, updated or completed in the journal, a codex article unlocked, a
//! tutorial page queued, an alert raised, a destination marked on the map, or the story text changed. What a flag means
//! is the scripts' business; how the journal and the alerts are drawn is the interface's.
//!
//! In order, for a flag set TRUE:
//! 1. (Before the store, stored flags only) each tag of the flag's assist list is pointed at by the plot, or no longer
//!    ([`Functions::point_the_map`]).
//! 2. The story text: the flag's journal text, when the plot is the journal's story plot ([`Functions::tell_story`]).
//! 3. Only when the flag was not already TRUE, by the plot's type: a quest (and a board quest, but for the flag its
//!    board row makes visible) goes the journal way ([`Functions::tell_journal`]): a banner for a new top quest, the
//!    entry filed or updated, an "updated" alert, and the completion of an ending flag. Any other plot goes the codex
//!    way: a codex plot's article is unlocked with the flag's text. Then, whichever way it went, a tutorial plot queues
//!    its page and sets its next flag in the same call.
//!
//! It stands for the tail of `PlotManager::SetPlotFlag` 0x0075F7E0 (0x0075FA9B..0x0076020F) and the journal calls it
//! makes that need the talk table or the module: `Journal::CompletePlot` 0x006F5380's event 98 and
//! `Journal::UpdateCodexEntry` 0x006F42D0 (codex.rs).

use crate::gui::{QuestBanner, QuestNotice};
use crate::scripting::commands::Functions;
use crate::scripting::events::{EventData, Queued};
use crate::world::game::Data;
use crate::world::plots::journal::JournalEntry;
use crate::world::plots::plot::{
    JOB_BOARD_TYPE, PlotData, PlotFlagData, QUEST_TYPE, STORY_TYPE, is_codex_type, is_tutorial_type,
};

/// `EVENT_TYPE_PLOT_COMPLETED`: what the module's script hears when a quest is completed, its name text as string 0.
pub const PLOT_COMPLETED: i32 = 98;

/// The talk table's text of a string id, "" for none.
pub fn talk(data: Option<&dyn Data>) -> impl Fn(u32) -> String + '_ {
    move |id| {
        if id == u32::MAX {
            return String::new();
        }
        data.and_then(|d| d.string(id as i32)).unwrap_or_default()
    }
}

/// Whether a string id has text (`LocString::HasText` 0x004D1ED0): a flag files nothing without it.
fn has_text(data: Option<&dyn Data>, id: u32) -> bool {
    !talk(data)(id).is_empty()
}

impl Functions<'_> {
    /// Steps 2 and 3 of the file's head, for a flag just set TRUE that was `old` before.
    pub(super) fn tell_flag_set(&mut self, key: &str, plot: &PlotData, flag: &PlotFlagData, old: bool) {
        self.tell_story(plot, flag);
        if old {
            return;
        }
        let journal_way = match plot.entry_type {
            QUEST_TYPE => true,
            JOB_BOARD_TYPE => !self.is_board_visible_flag(&plot.resref, flag.id),
            _ => false,
        };
        if journal_way {
            self.tell_journal(plot, flag);
        } else {
            self.tell_codex(plot, flag);
        }
        self.tell_tutorial(key, plot, flag);
    }

    /// The flag's assist list given to the journal's destinations (0x0075FAB2..0x0075FB89): a tag whose entry advances
    /// the plot is pointed at by the plot's GUID, as its file spells it; one that does not is no longer.
    pub(super) fn point_the_map(&mut self, guid: &str, assists: &[(String, bool)]) {
        for (tag, advances) in assists {
            if *advances {
                self.game.world.plots_mut().journal.add_plot_destination(tag, guid);
            } else {
                self.game.world.plots_mut().journal.remove_plot_destination(tag, guid);
            }
        }
    }

    /// A flag of the story plot (entry type 2, its resref the journal's story plot, exactly) gives the story text its
    /// journal text, changed or not (0x0075FBB7..0x0075FC40): what a save's record shows as its story.
    fn tell_story(&mut self, plot: &PlotData, flag: &PlotFlagData) {
        if plot.entry_type == STORY_TYPE && plot.resref == self.game.world.plots().journal.story_plot {
            self.game.world.plots_mut().journal.story_text = flag.journal;
        }
    }

    /// The journal way (0x0075FE2E..0x00760106). `top`: the plot has no parent, or its parent is a heading. `listed`:
    /// the quest is in progress.
    /// 1. Not listed, top, not a board quest, priority 0 or 1, the flag has text and does not end the plot: the banner.
    /// 2. Not top and the parent not in progress: with text the entry waits among the orphans, and the way ends there.
    /// 3. With text the entry is filed or updated; then, without a banner and for a flag that does not end the plot,
    ///    the "updated" alert, unless the quest is done.
    /// 4. An ending flag, with or without text: the alert if the quest is in progress (completed for a top quest), then
    ///    the quest is completed and the module told.
    fn tell_journal(&mut self, plot: &PlotData, flag: &PlotFlagData) {
        let text = has_text(self.game.tables, flag.journal);
        let ends = flag.ends_plot;
        let resref = plot.resref.clone();
        let name = Some(talk(self.game.tables)(plot.name))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| resref.clone());
        let top = plot.parent.is_empty() || self.game.world.plots().journal.has_group(&plot.parent);
        let mode = self.game.world.game_mode_controller().mode();
        let mut banner = false;
        if !self.game.world.plots().journal.is_in_plot_list(&resref)
            && top
            && plot.entry_type != JOB_BOARD_TYPE
            && matches!(plot.priority, 0 | 1)
            && text
            && !ends
        {
            self.game.world.tell(QuestBanner {
                resref: resref.clone(),
                name: name.clone(),
                priority: plot.priority,
            });
            banner = true;
        } else if !top && !self.game.world.plots().journal.is_in_plot_list(&plot.parent) {
            if text {
                self.game.world.plots_mut().journal.add_entry(entry_of(plot, flag));
            }
            return;
        }
        if text {
            self.update_entry(entry_of(plot, flag));
            if !banner && !ends && !self.game.world.plots().journal.is_in_completed_plots(&resref) {
                self.game.world.tell(QuestNotice {
                    resref: resref.clone(),
                    name: name.clone(),
                    completed: false,
                    mode,
                });
            }
        }
        if !ends {
            return;
        }
        if self.game.world.plots().journal.is_in_plot_list(&resref) {
            self.game.world.tell(QuestNotice {
                resref: resref.clone(),
                name,
                completed: top,
                mode,
            });
        }
        self.complete_plot(&resref, true);
    }

    /// The codex way (0x0075FDAA..0x0075FE1E): a plot of a codex type whose flag has text unlocks its article, marked
    /// unread; the module is told and an alert raised unless the type is a tutorial one; the banner for a plot of
    /// priority 0 or 1.
    fn tell_codex(&mut self, plot: &PlotData, flag: &PlotFlagData) {
        if !is_codex_type(self.game.tables, plot.entry_type) || !has_text(self.game.tables, flag.journal) {
            return;
        }
        let notify = !is_tutorial_type(self.game.tables, plot.entry_type);
        let banner = matches!(plot.priority, 0 | 1);
        self.update_codex_entry(&plot.resref, flag.id as usize, flag.journal, true, notify, banner);
    }

    /// A tutorial plot (0x0076014A..0x007601C5): its page queued while the ShowTutorials option is on; then, on or off,
    /// the plot's next flag set TRUE through the same set with no script and owner -1, if the plot lists it (`HasFlag`
    /// 0x0075F640), so the first flag set sets every following one the plot lists. The chain names the plot by the key
    /// the first set was given.
    fn tell_tutorial(&mut self, key: &str, plot: &PlotData, flag: &PlotFlagData) {
        if !is_tutorial_type(self.game.tables, plot.entry_type) {
            return;
        }
        if self.game.world.interface().tutorials.show {
            let mode = self.game.world.game_mode_controller().mode();
            let pauses = self.game.world.interface_mut().tutorials.add_tutorial(
                crate::gui::tutorials::Tutorial {
                    title: plot.name,
                    text: flag.journal,
                    codex: plot.resref.clone(),
                    allow_pausing: plot.allow_pausing,
                },
                mode,
            );
            if pauses {
                self.game.world.set_paused(true); // AddTutorial 0x00693F10: `SetPaused(1, 0)` at 0x006940EC
            }
        }
        if plot.flag(flag.id + 1).is_some() {
            self.set_plot_flag(key, flag.id + 1, true, crate::scripting::value::OBJECT_INVALID, false);
        }
    }

    /// Whether a `jobboardplots` row has this plot as PlotRef (exactly) and this flag as VisibleFlag: the Chanter's
    /// board shows the quest then, and the flag files no journal entry (0x0075FCD1..0x0075FD97).
    fn is_board_visible_flag(&self, resref: &str, flag: i32) -> bool {
        use crate::game::chanters::JOB_BOARD_PLOTS;
        let Some(data) = self.game.tables else { return false };
        (0..data.m2da_rows(JOB_BOARD_PLOTS, "").unwrap_or(0)).any(|index| {
            let row = data.m2da_row_id(JOB_BOARD_PLOTS, index, "").unwrap_or(index);
            data.m2da_int(JOB_BOARD_PLOTS, "VisibleFlag", row, "") == Some(flag)
                && data
                    .m2da_string(JOB_BOARD_PLOTS, "PlotRef", row, "")
                    .is_some_and(|p| p == resref)
        })
    }

    /// A quest told the journal by name, with the talk table's texts (`Journal::UpdateEntry` 0x006F5040).
    pub fn update_entry(&mut self, entry: JournalEntry) {
        self.game
            .world
            .plots_mut()
            .journal
            .update_entry(entry, &talk(self.game.tables));
    }

    /// A quest completed (`Journal::CompletePlot` 0x006F5380); with `fire_event`, a quest that moved to the completed
    /// ones tells the module: `EVENT_TYPE_PLOT_COMPLETED`, its name text as string 0, queued with no delay, the module
    /// its creator and target (0x006F56FB..0x006F5726). A flag's set asks for the event; a script's CloseQuestGroup and
    /// a load do not.
    pub fn complete_plot(&mut self, resref: &str, fire_event: bool) {
        if let Some(name) = self
            .game
            .world
            .plots_mut()
            .journal
            .complete_plot(resref, &talk(self.game.tables))
            && fire_event
        {
            self.tell_module_completed(name);
        }
    }

    /// Every quest in progress under a heading completed (`Journal::CompletePlotGroup` 0x006F5DA0), each telling the
    /// module as [`Self::complete_plot`] does with `fire_event`.
    pub fn complete_plot_group(&mut self, group: &str, fire_event: bool) {
        let names = self
            .game
            .world
            .plots_mut()
            .journal
            .complete_plot_group(group, &talk(self.game.tables));
        if fire_event {
            names.into_iter().for_each(|name| self.tell_module_completed(name));
        }
    }

    fn tell_module_completed(&mut self, name: String) {
        let module = self.game.world.module();
        let mut event = EventData::new(PLOT_COMPLETED);
        event.creator = module;
        event.target = module;
        event.data.set_strings(vec![name]);
        let at = self.game.world.world_ms();
        self.game.world.queue_to(
            module,
            Queued {
                at,
                event,
                script: None,
            },
        );
    }
}

/// The entry a flag files (the arguments `SetPlotFlag` gives `UpdateEntry` and `AddEntry`): the plot's resref, name and
/// parent, the flag's text, area tag and offer, marked updated (0x0075FFE8).
fn entry_of(plot: &PlotData, flag: &PlotFlagData) -> JournalEntry {
    JournalEntry {
        resref: plot.resref.clone(),
        parent: plot.parent.clone(),
        title: Some(plot.name).filter(|n| *n != u32::MAX),
        text: Some(flag.journal),
        area: flag.area_location_tag.clone(),
        offer_id: flag.offer_id.clone(),
        updated: true,
        ..Default::default()
    }
}
