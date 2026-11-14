//! The journal and the codex (issue #19): the game's own `journal` movie over what the plots hold. The engine's journal is
//! derived from plot flags as they are set (paragon-core's `journal_flag`: a quest plot, entry type 1 of plottypes, takes
//! the text of the flag set); the codex is the journal's own (paragon-core's world/codex.rs: its groups and entries made at the
//! plots' load, scripting/plots.rs `fill_journal`, each entry unlocked by a flag's text and Updated until read). Names and
//! texts are the talk table's.
//!
//! Read from the movie's own scripts (`Journal.PlotList`, `CompletedPlots`, `PlotGroups`, `CodexGroups` and their members,
//! DAOLib dev/gui_data_paths.csv, dev/PLOTS.md) and from what Eluvian's journal tool answers in a save of the original.
//! A quest's attributes are the entry's own (`JournalEntry` 0x006EBD60: ResRef, Name, Description, ParentPlot, AreaTag,
//! Completed, PlotGroup, Updated, OfferId), set by `Journal::UpdateEntry` (0x006F5040); no part of the text is cut into an
//! objective. A finished plot takes with it what `Journal::CompletePlot` (0x006F5380) and `CompletePlotGroup` (0x006F5DA0) move
//! (paragon-core's world/plots.rs). The conversation history (`Journal.Conversations`) is the journal's records as core keeps
//! them (`Journal::BeginConversationRecord` 0x006F4A40 and the two line adders), their string ids given to the movie as they are.
//!
//! The scene (`GUIJournal`, scene 9, one object for the whole game, built with the GUI system, 0x007083F0) keeps what the movie
//! selected and what a notice points at ([`Scene`]): its show fills the groups (0x00708280), its close clears the three notices
//! and keeps the selection (0x00707CB0), so a reopened journal lands where it was left and a quest alert on its quest.

use crate::conversation::dialogue::Talks;
use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::gui_tree::{CodexGroupView, CodexView, GroupView, QuestView, Screen};

/// The scene shown (`SetFullScreenGUI Journal`, every path to it): what it reads is made now, before the movie's first frame, and
/// its show runs on it (0x00708280, the journal being the world's).
pub(crate) fn on_show(tree: &SharedTree, world: &ScriptWorld, install: &daolib_sys::Index, talks: &Talks) {
    let types = codex_types(install, talks);
    let view = view_of(&world.0, talks, &types);
    let mut t = tree.0.lock().unwrap();
    t.journal_scene.on_show(&world.0.journal, &view.codex);
    t.journal = view;
}

fn quest(talks: &Talks, e: &paragon_core::JournalEntry) -> QuestView {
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

/// While the journal is up its view is kept, looked at twice a second.
pub fn journal_view(
    tree: Res<SharedTree>,
    world: Res<ScriptWorld>,
    install: Res<Install>,
    talks: Res<Talks>,
    time: Res<Time<Real>>,
    mut next: Local<f32>,
    mut types: Local<Option<Vec<(i32, String)>>>,
) {
    if !tree.0.lock().unwrap().up(Screen::Journal) || time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 0.5;
    let types = types.get_or_insert_with(|| codex_types(&install.0, &talks));
    let view = view_of(&world.0, &talks, types);
    let mut t = tree.0.lock().unwrap();
    if t.journal != view {
        t.journal = view;
    }
}

/// What the screen reads of the journal, as the world has it now.
fn view_of(w: &paragon_core::World, talks: &Talks, types: &[(i32, String)]) -> paragon_core::gui_tree::JournalView {
    let j = &w.journal;
    let plots_view: Vec<QuestView> = j.active.iter().map(|e| quest(talks, e)).collect();
    let completed: Vec<QuestView> = j.completed.iter().map(|e| quest(talks, e)).collect();
    // The journal's group of a resref (`FindGroup` 0x006F13B0, ignoring case), and its Name (+0x80, the string id
    // `AddPlotGroup` 0x006F1DF0 last gave it) as the talk table has it, empty for none.
    let group_of = |resref: &str| j.groups.iter().find(|g| g.resref.eq_ignore_ascii_case(resref));
    let name_of = |resref: &str| group_of(resref).and_then(|g| talks.string(g.name)).unwrap_or_default();
    // The groups the quests are filed under, by priority.
    let mut groups: Vec<GroupView> = Vec::new();
    for q in plots_view.iter().chain(&completed).filter(|q| !q.group.is_empty()) {
        if groups.iter().any(|g| g.resref == q.group) {
            continue;
        }
        groups.push(GroupView {
            resref: q.group.clone(),
            name: name_of(&q.group),
            // The group's Priority (+0xD4): the id it was given when a quest was first filed under it
            // (`PlotGroup::AssignIdIfUnset` 0x006EB5C0) or the one a save set (0x006F73B0); unset (0xFFFF) for none.
            priority: i32::from(group_of(&q.group).map_or(paragon_core::PLOT_GROUP_UNSET, |g| g.priority)),
        });
    }
    // (The screen's own list sorts them, the highest priority first.)
    if plots_view
        .iter()
        .chain(&completed)
        .any(|q| q.group.is_empty() && q.parent.is_empty())
    {
        // The group "" the plot manager's load adds last, named `UNSORTED_QUESTS_NAME` (0x0075E281).
        groups.push(GroupView {
            resref: String::new(),
            name: name_of(""),
            priority: -1,
        });
    }
    // The codex as the journal keeps it (world/codex.rs), the groups' names their plottypes rows' GUILabel.
    let codex: Vec<CodexGroupView> = j
        .codex
        .groups
        .iter()
        .map(|g| CodexGroupView {
            group: g.id,
            name: types
                .iter()
                .find(|(row, _)| *row == g.id)
                .map(|(_, name)| name.clone())
                .unwrap_or_default(),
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
    paragon_core::gui_tree::JournalView {
        plots: plots_view,
        completed,
        groups,
        codex,
        active: j.marked.clone(),
        conversations: j.conversations.clone(),
    }
}

/// The journal's messages: the active quest marked (`Journal::SetActivePlot` 0x006F4080), a codex entry read
/// (`HandleMessage_MarkCodexAsReadMessage` 0x006EEA50), every entry read (`HandleMessage_MarkAllCodexAsReadMessage` 0x006ED620).
/// True where it was one.
pub fn message(message: &str, world: &mut ScriptWorld) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let journal = &mut world.0.journal;
    match name {
        "Journal.SetActiveQuest" => journal.set_active_plot(args.trim()),
        "Journal.MarkCodexAsRead" => journal.codex.handle_message_mark_codex_as_read_message(args.trim()),
        "Journal.MarkAllCodexAsRead" => journal.codex.handle_mark_all_codex_as_read_message(),
        _ => return false,
    }
    true
}
