//! The game's plots, for the scripts (paragon-core's plots.rs): every `.plo` the install has,
//! read by core (plot::PlotOf) once, on the first plot asked for, and found by GUID (as the
//! scripts' plt_* constants and the conversations name a plot) or by resref, with or without
//! its "plt_". The plots are the game's files and never change while it runs. A plot's flag is read and set here
//! as the engine does for a conversation's conditions and actions.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use super::{ScriptCache, ScriptWorld, with_functions};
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
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    plot: &str,
    flag: i32,
    owner: u32,
) -> bool {
    with_functions(world, install, cache, talks, |f| f.plot_flag(plot, flag, owner, true))
}

/// A plot's flag set as the engine sets it for a conversation's action (0x007F0560): the plot's
/// script told first, then a stored flag kept.
#[allow(clippy::too_many_arguments)]
pub fn set_plot_flag(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    plot: &str,
    flag: i32,
    value: bool,
    owner: u32,
) {
    with_functions(world, install, cache, talks, |f| {
        f.set_plot_flag(plot, flag, value, owner, true)
    });
}

/// The unlocked codex entries' resrefs in the journal's order, groups then entries (the type rows, each type's plots in [`all`]'s
/// order; INFERRED, #169: the exe's order is `LoadPlotResources` 0x0075DB80's walk, read only as far as one `AddCodexEntry` per
/// codex-type plot).
fn unlocked_in_order(world: &paragon_core::World, install: &daolib_sys::Index) -> Vec<String> {
    let plots = all(install);
    let rows = codex_rows(install);
    rows.iter()
        .flat_map(|row| plots.iter().filter(move |p| p.entry_type == *row))
        .filter(|p| {
            world
                .plot_words(&p.guid.to_ascii_lowercase(), p.stored)
                .iter()
                .any(|w| *w != 0)
        })
        .map(|p| p.resref.clone())
        .collect()
}

/// The saved list of unread codex entries (PLMR 0x4089) as the journal has it now ([`paragon_core::Journal::unread_codex`]).
pub(crate) fn unread_codex(world: &paragon_core::World, install: &daolib_sys::Index) -> Vec<String> {
    let unlocked = unlocked_in_order(world, install);
    world.journal.unread_codex(unlocked.iter().map(String::as_str))
}

/// A load's codex ([`paragon_core::Journal::restore_codex`]).
pub(crate) fn restore_codex(world: &mut paragon_core::World, install: &daolib_sys::Index, saved_unread: &[String]) {
    let unlocked = unlocked_in_order(world, install);
    world
        .journal
        .restore_codex(unlocked.iter().map(String::as_str), saved_unread);
}

/// The rows of plottypes that are codex groups (IsCodex).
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
