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

use crate::conversation::dialogue::talks::Talks;
use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use bevy::prelude::*;
use paragon_core::gui::full_screen::Screen;
use paragon_core::gui::tree::{CodexGroupView, CodexView, GroupView, QuestView};

/// The scene shown (`SetFullScreenGUI Journal`, every path to it): what it reads is made now, before the movie's first frame, and
/// its show runs on it (0x00708280, the journal being the world's).
pub(crate) fn on_show(tree: &SharedTree, world: &ScriptWorld, talks: &Talks) {
    let view = view_of(&world.0, talks);
    let mut t = tree.0.lock().unwrap();
    t.journal_scene.on_show(&world.0.journal, &view.codex);
    t.journal = view;
}

fn quest(talks: &Talks, e: &paragon_core::world::plots::journal::JournalEntry) -> QuestView {
    QuestView {
        resref: e.resref.clone(),
        parent: e.parent.clone(),
        group: e.group.clone(),
        // A plot whose name has no text is named by its resref (`SetPlotFlag` 0x0075F7E0: `name.SetText(resref)` where
        // the name's text is empty).
        name: match e.title {
            Some(t) => talks.string(t).unwrap_or_default(),
            None => e.resref.clone(),
        },
        description: e.text.and_then(|t| talks.string(t)).unwrap_or_default(),
        completed: e.completed,
        updated: e.updated,
        area: e.area.clone(),
        offer_id: e.offer_id.clone(),
    }
}

/// The journal's close (0x00707CB0): the codex, quest and content id notices cleared and the selection kept.
pub(crate) fn close(cx: &mut crate::ui::gui::dispatch::Cx) {
    cx.tree.0.lock().unwrap().journal_scene.close();
}

/// While the journal is up its view is kept, looked at twice a second.
pub fn journal_view(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    talks: Res<Talks>,
    time: Res<Time<Real>>,
    mut next: Local<f32>,
) {
    if !tree.0.lock().unwrap().up(Screen::Journal) {
        return;
    }
    take_group_writes(&tree, &mut world);
    if time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 0.5;
    let view = view_of(&world.0, &talks);
    let mut t = tree.0.lock().unwrap();
    if t.journal != view {
        t.journal = view;
    }
}

/// What the movie wrote of the groups: a group's two Expanded flags, kept on the journal's own record (the attributes
/// are the group's, set through the data tree; a save writes them, `Journal::WriteToSave` 0x006ED770) and shown in the
/// view at once. The view's groups are the journal's, in its order. The world is written only where the movie wrote.
fn take_group_writes(tree: &SharedTree, world: &mut ResMut<ScriptWorld>) {
    let mut t = tree.0.lock().unwrap();
    for n in 0..world.0.journal.groups.len() {
        for (member, completed) in [("ExpandedInCurrentQuests", false), ("ExpandedInCompletedQuests", true)] {
            let Some(v) = t.written.remove(&format!("Journal.PlotGroups.{n}.{member}")) else {
                continue;
            };
            let open = matches!(v.as_str(), "true" | "1");
            let group = &mut world.0.journal.groups[n];
            let view = t.journal.groups.get_mut(n);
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
        }
    }
}

/// What the screen reads of the journal, as the world has it now.
fn view_of(w: &paragon_core::world::World, talks: &Talks) -> paragon_core::gui::tree::JournalView {
    let j = &w.journal;
    let plots_view: Vec<QuestView> = j.in_progress.iter().map(|e| quest(talks, e)).collect();
    let completed: Vec<QuestView> = j.completed.iter().map(|e| quest(talks, e)).collect();
    // `Journal.PlotGroups` is the journal's whole list of groups (the attribute `Journal::Journal` 0x006F6350 files under
    // that name), in its order: every heading plot the plots' load found and, last, the group "" it adds for the quests
    // filed under none (`UNSORTED_QUESTS_NAME`, 0x0075E281), whether or not a quest is filed under it yet. Each is the
    // record's own: its Name (+0x80, the string id `AddPlotGroup` 0x006F1DF0 last gave it) as the talk table has it,
    // empty for none; its Priority (+0xD4), the id it was given when a quest was first filed under it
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
        active: j.active_quest.clone(),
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
