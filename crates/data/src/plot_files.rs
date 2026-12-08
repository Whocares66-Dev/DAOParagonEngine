//! The install's plot files: every `.plo` resource in the order the resource manager lists them, each read into core's
//! plot record. Core's plot manager takes them when a game begins (`Functions::load_plot_resources`); it, not this
//! reader, decides which of two files of one GUID is kept.
//!
//! It stands for the resources' part of `PlotManager::LoadPlotResources` (0x0075DB80): the type's names listed
//! (`ResMan::ListNames` 0x004C56B0 at 0x0075DC4F) and each one opened, one that cannot be skipped (`Resources::Find`
//! answering none, 0x0075DCD5). Each file is read by paragon-formats' plot reader, every plot its PlotPlots list holds
//! (the load registers each, `paragon_formats::plot`).

use std::sync::Arc;

use paragon_core::world::plots::plot::{PLOT_RESOURCE_EXTENSION, PlotData, PlotFile, PlotFlagData};
use paragon_formats::gff4::NULL;
use paragon_formats::plot::{LocalisedString, Plot};

/// What the install gave: the files read, and those listed that could not be read, each with why.
#[derive(Debug, Default)]
pub struct PlotFiles {
    pub files: Vec<PlotFile>,
    /// (resource, error). The enciphered add-ins' copies are listed but cannot be read.
    pub unreadable: Vec<(String, String)>,
}

/// Every plot file of the install. Fails only where the resources cannot be listed.
pub fn read_plot_files(install: &paragon_assets::Index) -> Result<PlotFiles, String> {
    let names = install
        .listed_files(PLOT_RESOURCE_EXTENSION)
        .map_err(|e| format!("the plot resources are not listed: {e}"))?;
    let mut read = PlotFiles::default();
    for name in names {
        let plots = install
            .read(&name)
            .map_err(|e| e.to_string())
            .and_then(|bytes| paragon_formats::plot::plots(&bytes).map_err(|e| e.to_string()));
        match plots {
            Ok(plots) => read.files.extend(plots.iter().map(|plot| PlotFile {
                plot: Arc::new(plot_of(plot)),
                resource: name.clone(),
            })),
            Err(e) => read.unreadable.push((name, e)),
        }
    }
    Ok(read)
}

/// A talk-table string's id, [`NULL`] where the field is none (the exe's empty string).
fn strref(text: Option<&LocalisedString>) -> u32 {
    text.map_or(NULL, |t| t.strref)
}

/// A byte the exe tests against 0, 0 where the field is none.
fn set(byte: Option<u8>) -> bool {
    byte.unwrap_or(0) != 0
}

/// The plot as core's record, each field the file lacks as the exe's `Plots` accessors take it (`paragon_formats::plot`
/// names each).
fn plot_of(plot: &Plot) -> PlotData {
    PlotData {
        guid: plot.guid.clone().unwrap_or_default(),
        resref: plot.resref.clone().unwrap_or_default(),
        name: strref(plot.name.as_ref()),
        script: plot.script.clone().unwrap_or_default(),
        entry_type: plot.entry_type.unwrap_or(0) as i32,
        parent: plot.parent.clone().unwrap_or_default(),
        priority: plot.priority.unwrap_or(0),
        allow_pausing: set(plot.allow_pausing),
        stored: plot.stored.map(|w| w.unwrap_or(0)),
        flags: plot
            .flags
            .iter()
            .map(|f| PlotFlagData {
                id: f.id.unwrap_or(0),
                name: f.name.clone().unwrap_or_default(),
                reward: f.reward.unwrap_or(0),
                journal: strref(f.journal.as_ref()),
                ends_plot: set(f.ends_plot),
                assists: f
                    .assists
                    .iter()
                    .map(|a| (a.tag.clone().unwrap_or_default(), set(a.advances_plot)))
                    .collect(),
                area_location_tag: f.area_location_tag.clone().unwrap_or_default(),
                offer_id: f.offer_id.clone().unwrap_or_default(),
            })
            .collect(),
    }
}
