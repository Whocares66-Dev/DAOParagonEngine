//! What the player is told when a plot flag becomes TRUE: the end of a set (flags.rs), after the flag is stored. It
//! turns "this flag became true" into a quest listed, updated or completed in the journal, a codex article unlocked, a
//! tutorial page queued, an alert raised, a destination marked on the map, or the story text changed. What a flag means
//! is the scripts' business; how the journal and the alerts are drawn is the interface's.
//!
//! In order, for a flag set TRUE:
//! 1. (Before the store, stored flags only) each tag of the flag's assist list is pointed at by the plot, or no longer
//!    ([`point_the_map`]).
//! 2. The story text: the flag's journal text, when the plot is the journal's story plot ([`tell_story`]).
//! 3. Only when the flag was not already TRUE, by the plot's type: a quest (and a board quest, but for the flag its
//!    board row makes visible) goes the journal way ([`tell_journal`]): a banner for a new top quest, the
//!    entry filed or updated, an "updated" alert, and the completion of an ending flag. Any other plot goes the codex
//!    way: a codex plot's article is unlocked with the flag's text. Then, whichever way it went, a tutorial plot queues
//!    its page and sets its next flag in the same call.
//!
//! It stands for the tail of `PlotManager::SetPlotFlag` 0x0075F7E0 (0x0075FA9B..0x0076020F) and the journal calls it
//! makes that need the talk table or the module: `Journal::CompletePlot` 0x006F5380's event 98 and
//! `Journal::UpdateCodexEntry` 0x006F42D0 (codex.rs).

use crate::game::Game;
use crate::gui::{QuestBanner, QuestNotice};
use crate::scripting::event_types::plot_completed;
use crate::world::codex;
use crate::world::game::Data;
use crate::world::plots::flags;
use crate::world::plots::journal::JournalEntry;
use crate::world::plots::plot::{
    JOB_BOARD_TYPE, PlotData, PlotFlagData, QUEST_TYPE, STORY_TYPE, is_codex_type, is_tutorial_type,
};

/// `EVENT_TYPE_PLOT_COMPLETED`: what the module's script hears when a quest is completed, its name text as string 0.
pub const PLOT_COMPLETED: i32 = plot_completed::KIND;

/// The talk table's text of a string id, "" for none.
pub fn talk(data: &dyn Data) -> impl Fn(u32) -> String + '_ {
    move |id| {
        if id == u32::MAX {
            return String::new();
        }
        data.string(id as i32).unwrap_or_default()
    }
}

/// Whether a string id has text (`LocString::HasText` 0x004D1ED0): a flag files nothing without it.
fn has_text(data: &dyn Data, id: u32) -> bool {
    !talk(data)(id).is_empty()
}

/// Steps 2 and 3 of the file's head, for a flag just set TRUE that was `old` before.
pub(crate) fn tell_flag_set(game: &mut Game<'_>, key: &str, plot: &PlotData, flag: &PlotFlagData, old: bool) {
    tell_story(game, plot, flag);
    if old {
        return;
    }
    let journal_way = match plot.entry_type {
        QUEST_TYPE => true,
        JOB_BOARD_TYPE => !is_board_visible_flag(game, &plot.resref, flag.id),
        _ => false,
    };
    if journal_way {
        tell_journal(game, plot, flag);
    } else {
        tell_codex(game, plot, flag);
    }
    tell_tutorial(game, key, plot, flag);
}

/// The flag's assist list given to the journal's destinations (0x0075FAB2..0x0075FB89): a tag whose entry advances
/// the plot is pointed at by the plot's GUID, as its file spells it; one that does not is no longer.
pub(crate) fn point_the_map(game: &mut Game<'_>, guid: &str, assists: &[(String, bool)]) {
    let journal = &mut game.world.plots_mut().journal;
    for (tag, advances) in assists {
        if *advances {
            journal.add_plot_destination(tag, guid);
        } else {
            journal.remove_plot_destination(tag, guid);
        }
    }
}

/// A flag of the story plot (entry type 2, its resref the journal's story plot, exactly) gives the story text its
/// journal text, changed or not (0x0075FBB7..0x0075FC40): what a save's record shows as its story.
fn tell_story(game: &mut Game<'_>, plot: &PlotData, flag: &PlotFlagData) {
    if plot.entry_type == STORY_TYPE && plot.resref == game.world.plots().journal.story_plot {
        game.world.plots_mut().journal.set_story_text(flag.journal);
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
fn tell_journal(game: &mut Game<'_>, plot: &PlotData, flag: &PlotFlagData) {
    let text = has_text(game.tables, flag.journal);
    let ends = flag.ends_plot;
    let resref = plot.resref.clone();
    let name = Some(talk(game.tables)(plot.name))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| resref.clone());
    let top = plot.parent.is_empty() || game.world.plots().journal.has_group(&plot.parent);
    let mode = game.world.game_mode_controller().mode();
    let mut banner = false;
    if !game.world.plots().journal.is_in_plot_list(&resref)
        && top
        && plot.entry_type != JOB_BOARD_TYPE
        && matches!(plot.priority, 0 | 1)
        && text
        && !ends
    {
        game.world.tell(QuestBanner {
            resref: resref.clone(),
            name: name.clone(),
            priority: plot.priority,
        });
        banner = true;
    } else if !top && !game.world.plots().journal.is_in_plot_list(&plot.parent) {
        if text {
            let entry = entry_of(game.tables, plot, flag);
            game.world.plots_mut().journal.add_entry(entry);
        }
        return;
    }
    if text {
        let entry = entry_of(game.tables, plot, flag);
        game.world.plots_mut().journal.update_entry(entry, &talk(game.tables));
        if !banner && !ends && !game.world.plots().journal.is_in_completed_plots(&resref) {
            game.world.tell(QuestNotice {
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
    if game.world.plots().journal.is_in_plot_list(&resref) {
        game.world.tell(QuestNotice {
            resref: resref.clone(),
            name,
            completed: top,
            mode,
        });
    }
    complete_plot(game, &resref, true);
}

/// The codex way (0x0075FDAA..0x0075FE1E): a plot of a codex type whose flag has text unlocks its article, marked
/// unread; the module is told and an alert raised unless the type is a tutorial one; the banner for a plot of
/// priority 0 or 1.
fn tell_codex(game: &mut Game<'_>, plot: &PlotData, flag: &PlotFlagData) {
    if !is_codex_type(game.tables, plot.entry_type) || !has_text(game.tables, flag.journal) {
        return;
    }
    let notify = !is_tutorial_type(game.tables, plot.entry_type);
    let banner = matches!(plot.priority, 0 | 1);
    codex::update_codex_entry(game, &plot.resref, flag.id as usize, flag.journal, true, notify, banner);
}

/// A tutorial plot (0x0076014A..0x007601C5): its page queued while the ShowTutorials option is on; then, on or off,
/// the plot's next flag set TRUE through the same set with no script and owner -1, if the plot lists it (`HasFlag`
/// 0x0075F640), so the first flag set sets every following one the plot lists. The chain names the plot by the key
/// the first set was given.
fn tell_tutorial(game: &mut Game<'_>, key: &str, plot: &PlotData, flag: &PlotFlagData) {
    if !is_tutorial_type(game.tables, plot.entry_type) {
        return;
    }
    if game.world.interface().tutorials.show {
        let mode = game.world.game_mode_controller().mode();
        let pauses = game.world.interface_mut().tutorials.add_tutorial(
            crate::gui::tutorials::Tutorial {
                title: plot.name,
                text: flag.journal,
                codex: plot.resref.clone(),
                allow_pausing: plot.allow_pausing,
            },
            mode,
        );
        if pauses {
            game.world.set_paused(true, false); // AddTutorial 0x00693F10: `SetPaused(1, 0)` at 0x006940EC
        }
    }
    if plot.flag(flag.id + 1).is_some() {
        flags::set_plot_flag(
            game,
            key,
            flag.id + 1,
            true,
            crate::scripting::value::OBJECT_INVALID,
            false,
        );
    }
}

/// Whether a `jobboardplots` row has this plot as PlotRef (exactly) and this flag as VisibleFlag: the Chanter's
/// board shows the quest then, and the flag files no journal entry (0x0075FCD1..0x0075FD97).
fn is_board_visible_flag(game: &Game<'_>, resref: &str, flag: i32) -> bool {
    use crate::tables::jobboardplots;
    let data = game.tables;
    jobboardplots::row_ids_or_index(data).into_iter().any(|row| {
        jobboardplots::visible_flag(data, row) == Some(flag)
            && jobboardplots::plot_ref(data, row).is_some_and(|p| p == resref)
    })
}

/// `Journal::CompletePlot` (0x006F5380): a quest completed ([`super::journal::Journal::complete_plot`]); with
/// `fire_event`, a quest that moved to the completed
/// ones tells the module: `EVENT_TYPE_PLOT_COMPLETED`, its name text as string 0, queued with no delay, the module
/// its creator and target (0x006F56FB..0x006F5726). A flag's set asks for the event; a script's CloseQuestGroup and
/// a load do not.
pub fn complete_plot(game: &mut Game<'_>, resref: &str, fire_event: bool) {
    if let Some(name) = game.world.plots_mut().journal.complete_plot(resref, &talk(game.tables))
        && fire_event
    {
        tell_module_completed(game, name);
    }
}

/// `Journal::CompletePlotGroup` (0x006F5DA0): every quest in progress filed under a heading (compared exactly), taken
/// as the list stands, completed in the list's order through [`complete_plot`] with `fire_event`.
pub fn complete_plot_group(game: &mut Game<'_>, group: &str, fire_event: bool) {
    let members: Vec<String> = game
        .world
        .plots()
        .journal
        .in_progress
        .iter()
        .filter(|e| e.group == group)
        .map(|e| e.resref.clone())
        .collect();
    for resref in members {
        complete_plot(game, &resref, fire_event);
    }
}

fn tell_module_completed(game: &mut Game<'_>, name: String) {
    let module = game.world.module();
    let event = plot_completed::completed(module, name);
    game.world.add_event_now(module, event);
}

/// The entry a flag files (the arguments `SetPlotFlag` gives `UpdateEntry` and `AddEntry`): the plot's resref, name and
/// parent, the flag's text, area tag and offer, marked updated (0x0075FFE8). A plot whose name has no text is filed
/// under a literal one, its resref (`name.SetText(resref)`, PlotManager.cpp:1017, 0x0075FE83..0x0075FEAC): the name
/// keeps its string id and takes the resref for the text of its own, which a save then writes beside the id.
fn entry_of(data: &dyn Data, plot: &PlotData, flag: &PlotFlagData) -> JournalEntry {
    let title_string = if has_text(data, plot.name) {
        String::new()
    } else {
        plot.resref.clone()
    };
    JournalEntry {
        resref: plot.resref.clone(),
        parent: plot.parent.clone(),
        title: Some(plot.name).filter(|n| *n != u32::MAX),
        title_string,
        text: Some(flag.journal),
        area: flag.area_location_tag.clone(),
        offer_id: flag.offer_id.clone(),
        updated: true,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Strings;

    /// When a flag files a quest whose plot's name has no text (no string id, one the talk table lacks, or one whose
    /// text is empty), the entry shall keep the name's string id and carry the plot's resref as the text of the name's
    /// own; an entry of a plot whose name has text shall carry no text of its own.
    /// [SetPlotFlag 0x0075F7E0: `name.SetText(resref)` at 0x0075FE83..0x0075FEAC, PlotManager.cpp:1017;
    /// LocString::SetText keeps the string id, LocString.cpp:33]
    #[test]
    fn a_nameless_plots_entry_is_named_by_its_resref() {
        const NAMED: u32 = 50;
        const EMPTY: u32 = 51;
        const MISSING: u32 = 52;
        const JOURNAL: u32 = 10;
        let talk = Strings::default()
            .string(NAMED as i32, "A Quest")
            .string(EMPTY as i32, "")
            .string(JOURNAL as i32, "Find the cave.");
        let flag = PlotFlagData {
            journal: JOURNAL,
            ..Default::default()
        };
        for (name, title, title_string) in [
            (NAMED, Some(NAMED), ""),
            (EMPTY, Some(EMPTY), "quest_resref"),
            (MISSING, Some(MISSING), "quest_resref"),
            (u32::MAX, None, "quest_resref"),
        ] {
            let plot = PlotData {
                resref: "quest_resref".into(),
                name,
                ..Default::default()
            };
            let entry = entry_of(&talk, &plot, &flag);
            assert_eq!(
                (entry.title, entry.title_string.as_str()),
                (title, title_string),
                "name {name}"
            );
            assert_eq!(
                (entry.resref.as_str(), entry.text, entry.updated),
                ("quest_resref", Some(JOURNAL), true)
            );
        }
    }
}
