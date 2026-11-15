//! The game's plots, for the scripts (paragon-core's plots.rs): every `.plo` the install has,
//! read by core (plot::PlotOf) once, on the first plot asked for, keyed by GUID as the files give it, and found as
//! `PlotManager::FindPlot` finds one (paragon_core::find_plot: the GUID, else the resref, each exact). The plots are the
//! game's files and never change while it runs. A plot's flag is read and set here as the engine does for a conversation's
//! conditions and actions.

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use super::ScriptCache;
use bevy::log::{info, warn};
use paragon_core::sorted;
use paragon_core::{PlotData, PlotFlagData};

/// The plot manager's plots as its load took them (`PlotManager::LoadPlotResources` 0x0075DB80).
struct Plots {
    /// The map: each GUID's plot, the copy taken last.
    held: BTreeMap<String, Arc<PlotData>>,
    /// Every plot taken, in the order the resources are listed (`ListNames` 0x004C56B0, the call at 0x0075DC4F): the order
    /// the journal gets its codex entries and plot groups in.
    taken: Vec<Arc<PlotData>>,
}

static PLOTS: OnceLock<Plots> = OnceLock::new();

/// A plot by its GUID or resref, as `PlotManager::FindPlot` (0x0075E850) finds it; none for a plot the install doesn't have
/// (or has only in an add-in it can't read).
pub fn plot(install: &daolib_sys::Index, name: &str) -> Option<Arc<PlotData>> {
    let plots = PLOTS.get_or_init(|| read(install));
    paragon_core::find_plot(&plots.held, name).cloned()
}

/// `PlotManager::LoadPlotResources` (0x0075DB80), the resources' part: every resource of type PLO in the order the resource
/// manager lists them (`ListNames` 0x004C56B0 at 0x0075DC4F, `Index::listed_files`), one that cannot be had skipped
/// (`Resources::Find` answering none, 0x0075DCE1), each plot taken or not as [`paragon_core::load_plot_resources_takes`] rules.
fn read(install: &daolib_sys::Index) -> Plots {
    let names = install
        .listed_files(paragon_core::PLOT_RESOURCE_EXTENSION)
        .unwrap_or_else(|e| {
            warn!("plots: the resources are not listed: {e}");
            Vec::new()
        });
    let mut plots = BTreeMap::new();
    let mut taken = Vec::new();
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
        // `PlotManager::LoadPlotResources` (0x0075DB80): a copy of a plot already held is taken only by its own resource.
        if !paragon_core::load_plot_resources_takes(&plots, name, &plot.guid, &plot.resref) {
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
                    area_location_tag: f.area_location_tag.clone(),
                    offer_id: f.offer_id.clone(),
                })
                .collect(),
        });
        plots.insert(plot.guid.clone(), Arc::clone(&data));
        taken.push(data);
    }
    info!("plots: {} read, {unread} not readable", names.len() - unread);
    Plots { held: plots, taken }
}

/// Every plot the install has once each (the GUID's entry), in the order of the codex: entry type, priority, resref.
pub fn all(install: &daolib_sys::Index) -> &'static [Arc<PlotData>] {
    static ALL: OnceLock<Vec<Arc<PlotData>>> = OnceLock::new();
    ALL.get_or_init(|| sorted(&PLOTS.get_or_init(|| read(install)).held))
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

/// The journal's codex and plot groups as the plot manager's load makes them (`PlotManager::Load` 0x0075E300 through
/// `LoadPlotResources` 0x0075DB80): the codex groups of the journal's constructor (`Codex::journal`, 0x006F6350) from
/// plottypes' rows in index order (a row's index is its place in `worksheet_rows`), each row's two cells read as ints; an
/// entry for each plot of a codex type (`Plots::IsCodexType`, IsCodex) in its entry type's group, its resref the plot's and its
/// name the PlotName; each plot of the group type (14) a plot group; then the codex sorted (`SortCodexEntries` 0x006F5750).
/// The entries and groups arrive in the order the plots were taken from the listed resources ([`read`]), a plot taken twice
/// arriving twice; the sort (`CodexEntryNameLess`, 0x006EE640) then orders the entries by resref.
pub(crate) fn fill_journal(world: &mut paragon_core::World, install: &daolib_sys::Index) {
    let table = paragon_core::CODEX_GROUP_TABLE;
    let rows = install.worksheet_rows(table).unwrap_or_default();
    let int = |row: i32, column: u32| {
        install
            .worksheet_cell_hashed(table, row, column)
            .ok()
            .and_then(|c| c.number())
            .map(|n| n as i64)
    };
    world.journal.codex = paragon_core::Codex::journal(rows.iter().map(|&row| {
        (
            int(row, paragon_core::CODEX_GROUP_SET_COLUMN).map(|n| n as i32),
            int(row, paragon_core::CODEX_GROUP_NAME_COLUMN).map(|n| n as u32),
        )
    }));
    let types = codex_rows(install);
    let plots = PLOTS.get_or_init(|| read(install));
    paragon_core::load_plot_resources(&mut world.journal, &types, &plots.taken);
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
