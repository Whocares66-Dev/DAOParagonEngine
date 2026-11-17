//! The install's plot files: every `.plo` resource in the order the resource manager lists them, each read into core's
//! plot record. Core's plot manager takes them when a game begins (`Functions::load_plot_resources`); it, not this reader,
//! decides which of two files of one GUID is kept.
//!
//! It stands for the resources' part of `PlotManager::LoadPlotResources` (0x0075DB80): the type's names listed
//! (`ResMan::ListNames` 0x004C56B0 at 0x0075DC4F) and each one opened, one that cannot be skipped (`Resources::Find`
//! answering none, 0x0075DCD5).

use std::sync::Arc;

use paragon_core::world::plots::plot::{PLOT_RESOURCE_EXTENSION, PlotData, PlotFile, PlotFlagData};

/// What the install gave: the files read, and those listed that could not be read, each with why.
#[derive(Debug, Default)]
pub struct PlotFiles {
    pub files: Vec<PlotFile>,
    /// (resource, error). The enciphered add-ins' copies are listed but cannot be read.
    pub unreadable: Vec<(String, String)>,
}

/// Every plot file of the install. Fails only where the resources cannot be listed.
pub fn read_plot_files(install: &daolib_sys::Index) -> Result<PlotFiles, String> {
    let names = install
        .listed_files(PLOT_RESOURCE_EXTENSION)
        .map_err(|e| format!("the plot resources are not listed: {e}"))?;
    let mut read = PlotFiles::default();
    for name in names {
        match install.read(&name).and_then(|bytes| daolib_sys::Plot::parse(&bytes)) {
            Ok(plot) => read.files.push(PlotFile {
                plot: Arc::new(plot_of(&plot)),
                resource: name,
            }),
            Err(e) => read.unreadable.push((name, e.to_string())),
        }
    }
    Ok(read)
}

/// DAOLib's reading of a plot as core's record.
fn plot_of(plot: &daolib_sys::Plot) -> PlotData {
    PlotData {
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
    }
}
