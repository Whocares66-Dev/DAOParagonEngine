//! The game's plots, for the scripts (paragon-core's plots.rs): every `.plo` the install has,
//! read by core (plot::PlotOf) once, on the first plot asked for, and found by GUID (as the
//! scripts' plt_* constants and the conversations name a plot) or by resref, with or without
//! its "plt_". The plots are the game's files and never change while it runs. A plot's flag is read and set here
//! as the engine does for a conversation's conditions and actions.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use super::ScriptCache;
use bevy::log::{info, warn};
use paragon_core::{PlotData, PlotFlagData};

static PLOTS: OnceLock<HashMap<String, Arc<PlotData>>> = OnceLock::new();

/// A plot by its GUID or resref, without case; none for a plot the install doesn't have (or
/// has only in an add-in it can't read).
pub fn plot(install: &daolib_sys::Index, name: &str) -> Option<Arc<PlotData>> {
    let plots = PLOTS.get_or_init(|| read(install));
    let name = name.to_ascii_lowercase();
    let name = name.strip_suffix(".plo").unwrap_or(&name);
    plots.get(name).cloned()
}

fn read(install: &daolib_sys::Index) -> HashMap<String, Arc<PlotData>> {
    let mut names: Vec<String> = install
        .names()
        .filter(|n| n.to_ascii_lowercase().ends_with(".plo"))
        .collect();
    names.sort();
    names.dedup();
    let mut plots = HashMap::new();
    let mut unread = 0;
    for name in &names {
        let plot = match install.read(name).and_then(|b| daolib_sys::Plot::parse(&b)) {
            Ok(plot) => plot,
            Err(e) => {
                // The enciphered add-ins' copies are listed but cannot be read.
                unread += 1;
                if !e.to_string().contains("readable") {
                    warn!("{name}: {e}");
                }
                continue;
            }
        };
        // `PlotManager::LoadPlotResources` (0x0075DB80, 0x0075DEC1): a plot whose key the map holds already is taken again only
        // by the resource named for it, its resref and ".plo" (no case); any other copy is skipped.
        if plots.contains_key(&plot.guid.to_ascii_lowercase())
            && !name.eq_ignore_ascii_case(&format!("{}.plo", plot.resref))
        {
            continue;
        }
        let data = Arc::new(PlotData {
            guid: plot.guid.clone(),
            resref: plot.resref.clone(),
            name: plot.name,
            script: plot.script.clone(),
            entry_type: plot.entry_type,
            parent: plot.parent.clone(),
            priority: plot.priority,
            allow_pausing: plot.allow_pausing,
            stored: plot.stored,
            flags: plot
                .flags
                .iter()
                .map(|f| PlotFlagData {
                    id: f.id,
                    name: f.name.clone(),
                    reward: f.reward,
                    journal: f.journal,
                    ends_plot: f.ends_plot,
                    assists: f.assists.clone(),
                })
                .collect(),
        });
        let resref = plot.resref.to_ascii_lowercase();
        plots.insert(plot.guid.to_ascii_lowercase(), data.clone());
        plots.insert(format!("plt_{resref}"), data.clone());
        plots.insert(resref, data);
    }
    info!("plots: {} read, {unread} not readable", names.len() - unread);
    plots
}

/// Every plot the install has once each (the GUID's entry), in the order of the codex: entry type, priority, resref.
pub fn all(install: &daolib_sys::Index) -> &'static [Arc<PlotData>] {
    static ALL: OnceLock<Vec<Arc<PlotData>>> = OnceLock::new();
    ALL.get_or_init(|| sorted(PLOTS.get_or_init(|| read(install))))
}

fn sorted(plots: &HashMap<String, Arc<PlotData>>) -> Vec<Arc<PlotData>> {
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<Arc<PlotData>> = plots
        .values()
        .filter(|p| seen.insert(p.guid.to_ascii_lowercase()))
        .cloned()
        .collect();
    out.sort_by(|a, b| (a.entry_type, a.priority, &a.resref).cmp(&(b.entry_type, b.priority, &b.resref)));
    out
}

/// A plot's flag as the engine reads it for a conversation's condition (0x007F0D30, the plot's
/// script always called): a stored flag as kept, a defined one (128 and up) the plot script's
/// answer, the script run as the hero with `owner` as the event's object 0 (paragon-core's
/// plots.rs, after DAOLib dev/PLOTS.md).
pub fn plot_flag(
    world: &mut paragon_core::World,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    plot: &str,
    flag: i32,
    owner: u32,
) -> bool {
    crate::scripting::with_world_functions(world, install, cache, talks, |f| f.plot_flag(plot, flag, owner, true))
}

/// A plot's flag set as the engine sets it for a conversation's action (0x007F0560): the plot's
/// script told first, then a stored flag kept.
#[allow(clippy::too_many_arguments)]
pub fn set_plot_flag(
    world: &mut paragon_core::World,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    plot: &str,
    flag: i32,
    value: bool,
    owner: u32,
) {
    crate::scripting::with_world_functions(world, install, cache, talks, |f| {
        f.set_plot_flag(plot, flag, value, owner, true)
    });
}

/// The plottypes column (hash 0xA4227C06, its name unread) whose set rows the journal's constructor makes codex groups of
/// (`Journal::Journal` 0x006F6350).
const CODEX_GROUP_COLUMN: u32 = 0xA422_7C06;

/// The journal's codex and plot groups as the plot manager's load makes them (`PlotManager::Load` 0x0075E300 through
/// `LoadPlotResources` 0x0075DB80): a codex group for each plottypes row (108) with the group column set, its id the row; an
/// entry for each plot of a codex type (`Plots::IsCodexType`, IsCodex) in its entry type's group, its resref the plot's and its
/// name the PlotName; each plot of the group type (14) a plot group; then the codex sorted (`SortCodexEntries` 0x006F5750).
/// The entries' order of arrival is [`all`]'s; the sort (`CodexEntryNameLess`, 0x006EE640) orders them by resref, which is
/// unique to a plot's file, so the codex's order is the same whatever the plot map's.
pub(crate) fn fill_journal(world: &mut paragon_core::World, install: &daolib_sys::Index) {
    let rows = install.worksheet_rows(108).unwrap_or_default();
    let set = |row: i32, cell: Option<f64>| cell.is_some_and(|n| n != 0.0).then_some(row);
    let groups = rows.iter().filter_map(|&row| {
        set(
            row,
            install
                .worksheet_cell_hashed(108, row, CODEX_GROUP_COLUMN)
                .ok()
                .and_then(|c| c.number()),
        )
    });
    let mut codex = paragon_core::Codex::with_groups(groups.collect::<Vec<_>>());
    let types = codex_rows(install);
    let journal = &mut world.journal;
    for p in all(install) {
        if types.contains(&p.entry_type) {
            codex.add_codex_entry(p.entry_type, &p.resref, p.name);
        } else if p.entry_type == 14 && !journal.groups.iter().any(|g| g.eq_ignore_ascii_case(&p.resref)) {
            journal.groups.push(p.resref.clone());
        }
    }
    // After the last resource, `AddPlotGroup("", LocString 0x557F7)` (0x0075E281): the group with no name, so that a
    // CompletePlotGroup of "" is a group too. (Its name text, not kept by the journal, is not stored.)
    if !journal.groups.iter().any(String::is_empty) {
        journal.groups.push(String::new());
    }
    codex.sort_codex_entries();
    journal.codex = codex;
}

/// A load's codex (`PlotManager::Load` 0x0075E300): each codex plot's stored flags 0 to 127 replayed with their journal texts,
/// Updated exactly where the save's unread list (PLMR 0x4089) names the entry (`Codex::load_plot`).
pub(crate) fn load_codex(world: &mut paragon_core::World, install: &daolib_sys::Index, saved_unread: &[String]) {
    let types = codex_rows(install);
    for p in all(install).iter().filter(|p| types.contains(&p.entry_type)) {
        let words = world.plot_words(&p.guid.to_ascii_lowercase(), p.stored);
        let stored: Vec<(usize, u32)> = p
            .flags
            .iter()
            .filter(|f| (0..paragon_core::FIRST_DEFINED).contains(&f.id) && paragon_core::plot_stored(&words, f.id))
            .map(|f| (f.id as usize, f.journal))
            .collect();
        world.journal.codex.load_plot(&p.resref, stored, saved_unread);
    }
}

/// The rows of plottypes that are codex types (IsCodex, `Plots::IsCodexType` 0x0075BCB0).
fn codex_rows(install: &daolib_sys::Index) -> Vec<i32> {
    install
        .worksheet_rows(108)
        .unwrap_or_default()
        .into_iter()
        .filter(|&row| {
            install
                .worksheet_cell(108, row, "IsCodex")
                .ok()
                .and_then(|c| c.number())
                .is_some_and(|n| n != 0.0)
        })
        .collect()
}
