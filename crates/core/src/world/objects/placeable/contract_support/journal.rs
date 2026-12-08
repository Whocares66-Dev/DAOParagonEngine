//! Reads of journal, codex, and plot notifications and fixtures for journal entries.

use super::scripting::queued;
use crate::world::World;
use crate::world::plots::journal::JournalEntry;

/// The resrefs of a journal list, in its order.
pub(crate) fn resrefs(list: &[crate::world::plots::journal::JournalEntry]) -> Vec<&str> {
    list.iter().map(|e| e.resref.as_str()).collect()
}

/// The resrefs of the quests in progress, in order.
pub(crate) fn listed(w: &World) -> Vec<&str> {
    resrefs(&w.plots().journal.in_progress)
}

/// The resrefs of the completed quests, in order.
pub(crate) fn done(w: &World) -> Vec<&str> {
    resrefs(&w.plots().journal.completed)
}

/// The resrefs of the parts waiting for their quest (the third list), in order.
pub(crate) fn waiting(w: &World) -> Vec<&str> {
    resrefs(&w.plots().journal.orphans)
}

/// The quest banners raised, by resref, in order.
pub(crate) fn banners(w: &World) -> Vec<&str> {
    w.told_iter::<crate::gui::QuestBanner>()
        .map(|b| b.resref.as_str())
        .collect()
}

/// The quest alerts raised, as (resref, name, completed), in order.
pub(crate) fn notices(w: &World) -> Vec<(&str, &str, bool)> {
    w.told_iter::<crate::gui::QuestNotice>()
        .map(|n| (n.resref.as_str(), n.name.as_str(), n.completed))
        .collect()
}

/// How many tutorial pages are queued.
pub(crate) fn pages(w: &World) -> usize {
    w.interface().tutorials.entries.len()
}

/// The map's destinations: each tag with the GUIDs pointing at it, in the map's order.
pub(crate) fn destinations(w: &World) -> Vec<(String, Vec<String>)> {
    w.plots().journal.destinations.clone()
}

/// The strings of each EVENT_TYPE_PLOT_COMPLETED queued, in order.
pub(crate) fn completions(w: &World) -> Vec<Vec<String>> {
    let kind = crate::world::plots::told::PLOT_COMPLETED;
    queued(w, kind).into_iter().map(|e| e.data.strings().to_vec()).collect()
}

/// The codex article of `resref`, in whichever section holds it.
pub(crate) fn article(w: &World, resref: &str) -> crate::world::codex::CodexEntry {
    let groups = &w.plots().journal.codex.groups;
    groups
        .iter()
        .flat_map(|g| &g.entries)
        .find(|e| e.resref == resref)
        .cloned()
        .unwrap()
}

/// A journal entry of `resref` filed under `group`.
pub(crate) fn entry(resref: &str, group: &str) -> JournalEntry {
    JournalEntry {
        resref: resref.into(),
        group: group.into(),
        ..Default::default()
    }
}

/// A journal entry of `resref` under the parent `parent`.
pub(crate) fn child(resref: &str, parent: &str) -> JournalEntry {
    JournalEntry {
        resref: resref.into(),
        parent: parent.into(),
        ..Default::default()
    }
}
