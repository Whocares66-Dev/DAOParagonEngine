//! The journal and the codex (issue #19): the game's own `journal` movie over what the plots hold. The engine's journal
//! is derived from plot flags as they are set (paragon-core's `journal_flag`: a quest plot, entry type 1 of plottypes,
//! takes the text of the flag set); the codex is the journal's own (paragon-core's world/codex.rs: its groups and
//! entries made at the plots' load, scripting/plots.rs `fill_journal`, each entry unlocked by a flag's text and Updated
//! until read). Names and texts are the talk table's.
//!
//! Read from the movie's own scripts (`Journal.PlotList`, `CompletedPlots`, `PlotGroups`, `CodexGroups` and their
//! members, DAOLib dev/gui_data_paths.csv, dev/PLOTS.md) and from what Eluvian's journal tool answers in a save of the
//! original. A quest's attributes are the entry's own (`JournalEntry` 0x006EBD60: ResRef, Name, Description,
//! ParentPlot, AreaTag, Completed, PlotGroup, Updated, OfferId), set by `Journal::UpdateEntry` (0x006F5040); no part of
//! the text is cut into an objective. A finished plot takes with it what `Journal::CompletePlot` (0x006F5380) and
//! `CompletePlotGroup` (0x006F5DA0) move (paragon-core's world/plots.rs). The conversation history
//! (`Journal.Conversations`) is the journal's records as core keeps them (`Journal::BeginConversationRecord` 0x006F4A40
//! and the two line adders), their string ids given to the movie as they are.
//!
//! The scene (`GUIJournal`, scene 9, one object for the whole game, built with the GUI system, 0x007083F0) keeps what
//! the movie selected and what a notice points at ([`Scene`]): its show fills the groups (0x00708280), its close clears
//! the three notices and keeps the selection (0x00707CB0), so a reopened journal lands where it was left and a quest
//! alert on its quest.

use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::SharedTree;
use bevy::prelude::*;
use paragon_core::gui::full_screen::Screen;
use paragon_core::gui::panels::journal::take_group_writes;
use paragon_core::gui::tree::{CodexGroupView, CodexView, GroupView, QuestView};
use paragon_core::world::plots::journal::{Journal, JournalEntry};

/// The scene shown (`SetFullScreenGUI Journal`, every path to it): what it reads is made now, before the movie's first
/// frame, and its show runs on it (0x00708280, the journal being the world's).
pub(crate) fn on_show(tree: &SharedTree, journal: &paragon_core::world::plots::journal::Journal, talks: &Talks) {
    let view = view_of(journal, talks);
    let mut t = tree.lock();
    t.journal_scene.on_show(journal, &view.codex);
    t.journal = view;
}

/// The journal's close (0x00707CB0): the codex, quest and content id notices cleared and the selection kept.
pub(crate) fn close(cx: &mut crate::ui::gui::dispatch::Cx) {
    cx.tree.lock().journal_scene.close();
}

/// Both maps read Journal.ActivePlot.AreaTag even before the Journal has opened.
/// Only the Journal needs the full view, refreshed twice a second while open.
pub fn journal_view(
    tree: Res<SharedTree>,
    mut plots: ResMut<paragon_core::world::plots::Plots>,
    talks: Res<Talks>,
    time: Res<Time<Real>>,
    mut next: Local<f32>,
) {
    let mut t = tree.lock();
    if !t.up(Screen::Journal) {
        // Plot actions also change Plots every frame. Only project the marked entry when
        // its map identity changes, including a different area under the same resref.
        let active = active_quest(&plots.journal);
        if active.map(|q| (&q.resref, &q.area)) != t.journal.active.as_ref().map(|q| (&q.resref, &q.area)) {
            t.journal.active = active.map(|q| talks.quest(q));
        }
        return;
    }
    // What the movie wrote of the groups (core's `take_group_writes`).
    take_group_writes(&mut t, &mut plots.journal);
    drop(t);
    if time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 0.5;
    let view = view_of(&plots.journal, &talks);
    let mut t = tree.lock();
    if t.journal != view {
        t.journal = view;
    }
}

fn active_quest(j: &Journal) -> Option<&JournalEntry> {
    if j.active_quest.is_empty() {
        return None;
    }
    let index = Journal::find_entry_index_by_resref(&j.in_progress, &j.active_quest)?;
    Some(&j.in_progress[index])
}

/// What the screen reads of the journal, as the world has it now.
fn view_of(j: &Journal, talks: &Talks) -> paragon_core::gui::tree::JournalView {
    let plots_view: Vec<QuestView> = j.in_progress.iter().map(|e| talks.quest(e)).collect();
    let completed: Vec<QuestView> = j.completed.iter().map(|e| talks.quest(e)).collect();
    // `Journal.PlotGroups` is the journal's whole list of groups (the attribute `Journal::Journal` 0x006F6350 files
    // under that name), in its order: every heading plot the plots' load found and, last, the group "" it adds for the
    // quests filed under none (`UNSORTED_QUESTS_NAME`, 0x0075E281), whether or not a quest is filed under it yet. Each
    // is the record's own: its Name (+0x80, the string id `AddPlotGroup` 0x006F1DF0 last gave it) as the talk table has
    // it, empty for none; its Priority (+0xD4), the id it was given when a quest was first filed under it
    // (`PlotGroup::AssignIdIfUnset` 0x006EB5C0) or the one a save set (0x006F73B0), 0xFFFF unset; its two Expanded
    // flags. (The screen's own list sorts them and leaves out a group with no quest.)
    let groups: Vec<GroupView> = j
        .groups
        .iter()
        .map(|g| GroupView {
            resref: g.resref.clone(),
            name: talks.string(g.name).unwrap_or_default(),
            priority: g.priority,
            expanded_in_current: g.open_in_current,
            expanded_in_completed: g.open_in_completed,
        })
        .collect();
    // The codex as the journal keeps it (world/codex.rs), each group's name the string its constructor was given
    // (`Journal::Journal` 0x006F6A80, `CodexGroup::CodexGroup` 0x006F2D20) as the talk table has it, empty for none.
    let codex: Vec<CodexGroupView> = j
        .codex
        .groups
        .iter()
        .map(|g| CodexGroupView {
            group: g.id,
            name: talks.string(g.name).unwrap_or_default(),
            entries: g
                .entries
                .iter()
                .map(|e| CodexView {
                    resref: e.resref.clone(),
                    name: talks.string(e.name).unwrap_or_else(|| e.resref.clone()),
                    locked: e.locked,
                    updated: e.updated,
                    index: e.index,
                    descriptions: e
                        .descriptions
                        .iter()
                        .filter(|t| **t != u32::MAX)
                        .filter_map(|t| talks.string(*t))
                        .collect(),
                })
                .collect(),
        })
        .collect();
    paragon_core::gui::tree::JournalView {
        plots: plots_view,
        completed,
        groups,
        codex,
        active: active_quest(j).map(|q| talks.quest(q)),
        conversations: j.conversations.clone(),
    }
}

/// The journal's messages: the active quest marked (`Journal::SetActivePlot` 0x006F4080), a codex entry read
/// (`HandleMessage_MarkCodexAsReadMessage` 0x006EEA50), every entry read (`HandleMessage_MarkAllCodexAsReadMessage`
/// 0x006ED620). True where it was one.
pub fn message(message: &str, journal: &mut paragon_core::world::plots::journal::Journal) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    match name {
        "Journal.SetActiveQuest" => journal.set_active_plot(args.trim()),
        "Journal.MarkCodexAsRead" => journal.codex.handle_message_mark_codex_as_read_message(args.trim()),
        "Journal.MarkAllCodexAsRead" => journal.codex.handle_mark_all_codex_as_read_message(),
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn active_plot_updates_while_journal_is_closed() {
        let mut world = World::new();
        let tree = SharedTree::default();
        let mut plots = paragon_core::world::plots::Plots::default();
        plots.journal.in_progress.push(JournalEntry {
            resref: "q_main".into(),
            area: "ost100ar".into(),
            offer_id: "offer_1".into(),
            ..Default::default()
        });
        plots.journal.active_quest = "q_main".into();
        world.insert_resource(tree.clone());
        world.insert_resource(plots);
        world.init_resource::<Talks>();
        world.init_resource::<Time<Real>>();

        world.run_system_once(journal_view).unwrap();
        assert_eq!(
            tree.lock().get("Journal.ActivePlot.AreaTag").as_deref(),
            Some("ost100ar")
        );
        assert!(
            tree.lock().journal.plots.is_empty(),
            "closed journal keeps full list unbuilt"
        );

        // Changing area under the same resref re-projects ActivePlot.
        world
            .resource_mut::<paragon_core::world::plots::Plots>()
            .journal
            .in_progress[0]
            .area = "den200ar".into();
        world.run_system_once(journal_view).unwrap();
        assert_eq!(
            tree.lock().get("Journal.ActivePlot.AreaTag").as_deref(),
            Some("den200ar")
        );

        // Clearing active quest clears ActivePlot.
        world
            .resource_mut::<paragon_core::world::plots::Plots>()
            .journal
            .active_quest
            .clear();
        world.run_system_once(journal_view).unwrap();
        assert_eq!(tree.lock().get("Journal.ActivePlot.AreaTag"), None);
    }
}
