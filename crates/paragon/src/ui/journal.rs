//! The journal and the codex (issue #19): the game's own `journal` movie over what the plots hold. The engine's journal is
//! derived from plot flags as they are set (paragon-core's `journal_flag`: a quest plot, entry type 1 of plottypes, takes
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
pub use paragon_core::panels::journal::{Scene, group_priority};
use std::collections::HashSet;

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

/// The plots of a codex type that are unlocked (any flag set), by resref.
fn unlocked(
    world: &paragon_core::World,
    plots: &[std::sync::Arc<paragon_core::PlotData>],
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
    world: ResMut<ScriptWorld>,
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
    let plots: &[std::sync::Arc<paragon_core::PlotData>] = crate::scripting::plots::all(&install.0);
    let now = unlocked(&world.0, plots, &ids);
    if watch.known.is_none() {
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
    w: &paragon_core::World,
    install: &daolib_sys::Index,
    talks: &Talks,
    types: &[(i32, String)],
) -> crate::ui::tree::JournalView {
    let plots: &[std::sync::Arc<paragon_core::PlotData>] = crate::scripting::plots::all(install);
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
                    .filter(|f| paragon_core::plot_stored(&words, f.id) && f.journal != u32::MAX)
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
