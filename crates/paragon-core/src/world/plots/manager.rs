//! The plot manager: the party's table of plots. For every plot the install's `.plo` files define it holds the file's
//! record and the party's four words of stored flags, under the GUID as the file spells it; beside them, any GUID a
//! loaded save brought that no file defines, with its words and nothing else (a save-only plot).
//!
//! What happens, in order:
//! 1. A party is made: the host gives the plot files once, and every plot is entered with its file's words
//!    ([`PlotManager::load_plot_resources`]); of two files of one GUID the first is kept unless the later is named for
//!    the plot. A later party starts again from the same files ([`PlotManager::reset`]).
//! 2. A save is loaded: each saved GUID's words go over its entry, or make a save-only entry ([`PlotManager::load`]).
//! 3. While the game runs, a flag is found and read or stored through [`PlotManager::find`] and [`PlotManager::store`]
//!    (the rules around them are flags.rs').
//! 4. A save is written: every entry, touched or not, its GUID and its four words ([`PlotManager::write_to_save`]).
//!
//! It stands for the exe's `PlotManager` (0x6C bytes at `CCParty+0x210`, made by `CCParty::EnsurePlotManager`
//! 0x0062EBC0): `LoadPlotResources` 0x0075DB80, `Load` 0x0075E300, `WriteToSave` 0x0075CE00, `FindPlot` 0x0075E850,
//! `GetRootPlotName` 0x0075EE60, `GetRootPlotResRef` 0x0075F160, `HasFlag` 0x0075F640 and the script backends
//! `GetPlotGuidByResRef` 0x0075CB30 and `GetPlotResRef` 0x0075F070. The exe keeps the entries in a hash map keyed by
//! GUID. The save (0x0075CE84) and both resref scans walk its list, as reproduced by
//! [`crate::world::pool::string_map_order`]. The constructor sets mask and bucket count to 1 (0x0075D12B).
//! Insert splits a bucket per four existing keys (0x0075D15F), hashes both moved and incoming GUIDs with
//! `Crc32Wide` (0x0075D26B, 0x0075D470), folds buckets beyond the count (0x0075D486), and compares UTF-16
//! units within the bucket (0x0075D550). The exe reads the files again for each party. They never change
//! while the game runs, so a new party here takes the files the first one was given.

use std::collections::HashMap;
use std::sync::Arc;

use crate::world::plots::plot::{FlagKind, PLOT_RESOURCE_EXTENSION, PlotData, PlotFile, StoredFlags};

/// The party's plots.
#[derive(Clone, Debug, Default)]
pub struct PlotManager {
    entries: Vec<PlotEntry>,
    by_guid: HashMap<String, usize>,
    /// The entries' indices in the map's order.
    order: Vec<usize>,
}

/// One plot of the table.
#[derive(Clone, Debug)]
pub struct PlotEntry {
    guid: String,
    source: PlotSource,
    flags: StoredFlags,
}

/// Where a plot of the table comes from.
#[derive(Clone, Debug)]
enum PlotSource {
    /// One of the install's files (the exe's entry with a resource index).
    File(Arc<PlotData>),
    /// A GUID a save brought that no file defines (the exe's resource index -1, 0x0075E300): its words are kept and
    /// written again, a read answers its stored bit, and a set does nothing.
    SaveOnly,
}

impl PlotEntry {
    pub fn guid(&self) -> &str {
        &self.guid
    }

    /// The plot's file, none for a save-only plot.
    pub fn plot(&self) -> Option<&Arc<PlotData>> {
        match &self.source {
            PlotSource::File(plot) => Some(plot),
            PlotSource::SaveOnly => None,
        }
    }

    pub fn flags(&self) -> StoredFlags {
        self.flags
    }
}

impl PlotManager {
    /// The plots of the install's files entered, in the order the host lists the resources (`LoadPlotResources`
    /// 0x0075DB80). A GUID not yet held is entered with its file's words. A GUID already held is entered again, over
    /// the first, only from the resource named for the plot (its resref and ".plo", compared ignoring case,
    /// 0x0075DEAB); any other copy is skipped. Answers every plot taken, in order, one taken twice given twice: what
    /// the journal is told of (saves.rs).
    pub fn load_plot_resources(&mut self, files: impl IntoIterator<Item = PlotFile>) -> Vec<Arc<PlotData>> {
        let mut taken = Vec::new();
        for PlotFile { resource, plot } in files {
            let named_for_it = resource.eq_ignore_ascii_case(&format!("{}{PLOT_RESOURCE_EXTENSION}", plot.resref));
            if self.by_guid.contains_key(&plot.guid) && !named_for_it {
                continue;
            }
            let flags = StoredFlags(plot.stored);
            self.enter(&plot.guid, PlotSource::File(Arc::clone(&plot)), flags);
            taken.push(plot);
        }
        self.reindex();
        taken
    }

    /// A new party's table: every file's plot back at its file's words, the save-only plots gone
    /// (`CCParty::EnsurePlotManager` 0x0062EBC0 makes a new manager and loads the same files again).
    pub fn reset(&mut self) {
        self.entries.retain_mut(|entry| match &entry.source {
            PlotSource::File(plot) => {
                entry.flags = StoredFlags(plot.stored);
                true
            }
            PlotSource::SaveOnly => false,
        });
        self.reindex();
    }

    /// Part of `PlotManager::Load` (0x0075E300): apply saved words before replaying codex flags. A
    /// GUID the table lacks becomes a save-only plot. A plot the save does not name keeps its file's words.
    pub fn load(&mut self, saved: &[(String, [u32; 4])]) {
        for (guid, words) in saved {
            match self.by_guid.get(guid) {
                Some(&at) => self.entries[at].flags = StoredFlags(*words),
                None => self.enter(guid, PlotSource::SaveOnly, StoredFlags(*words)),
            }
        }
        self.reindex();
    }

    /// What a save keeps of the table (`PlotManager::WriteToSave` 0x0075CE00): every entry, touched or not, save-only
    /// ones included, its GUID as held and its four words.
    pub fn write_to_save(&self) -> Vec<(String, [u32; 4])> {
        self.entries().map(|e| (e.guid.clone(), e.flags.0)).collect()
    }

    /// The plot a key names (`PlotManager::FindPlot` 0x0075E850): the entry whose GUID is the key, exactly; else the
    /// first plot with a file whose resref is the key, exactly, case included, in the map's order. No case is folded and no "plt_" or
    /// ".plo" taken off.
    pub fn find(&self, key: &str) -> Option<&PlotEntry> {
        match self.by_guid.get(key) {
            Some(&at) => Some(&self.entries[at]),
            None => self.entries().find(|e| e.plot().is_some_and(|p| p.resref == key)),
        }
    }

    /// The file of the plot a key names; none for an unknown key or a save-only plot.
    pub fn plot(&self, key: &str) -> Option<&Arc<PlotData>> {
        self.find(key).and_then(PlotEntry::plot)
    }

    /// A stored flag of the plot a key names as the party has it, with no script run; false for an unknown plot or a
    /// defined flag.
    pub fn stored_flag(&self, key: &str, flag: i32) -> bool {
        self.find(key).is_some_and(|e| e.flags.get(flag))
    }

    /// A stored flag kept for the plot of that GUID (`Plots::SetStoredFlag` 0x0075BC40 on the entry's words). Only the
    /// flag rules call it (flags.rs), after they have found the plot and its flag.
    pub(crate) fn store(&mut self, guid: &str, flag: i32, value: bool) {
        debug_assert_eq!(FlagKind::of(flag), FlagKind::Stored);
        if let Some(&at) = self.by_guid.get(guid) {
            self.entries[at].flags.set(flag, value);
        }
    }

    /// Every plot with a file, in the map's order.
    pub fn plots(&self) -> impl Iterator<Item = &Arc<PlotData>> {
        self.entries().filter_map(PlotEntry::plot)
    }

    /// Every entry, in the map's order.
    pub fn entries(&self) -> impl Iterator<Item = &PlotEntry> {
        self.order.iter().map(|&at| &self.entries[at])
    }

    /// The GUID of the plot whose resref is the one given, exactly (`GetPlotGuidByResRef` 0x0075CB30, `GetPlotGUID`'s
    /// backend): none for a GUID, a resref in another case, or no such plot. The exe compares the resref of the first
    /// plot of each entry's file, whatever the entry's own index in it (the zero pushed at 0x0075CBD7 before
    /// `GetPlotTemplateResRef` 0x0075C1B0); each of the install's 920 readable plot files holds one plot (counted over
    /// their `PlotPlots` lists, 2026-12-04), so an entry's first plot is its own.
    pub fn guid_by_resref(&self, resref: &str) -> Option<&str> {
        self.plots().find(|p| p.resref == resref).map(|p| p.guid.as_str())
    }

    /// The name and the resref of a plot's root (`GetRootPlotName` 0x0075EE60, `GetRootPlotResRef` 0x0075F160): from
    /// the plot up its parents, each found as [`Self::find`] finds a key, to the last plot with a file; the answer is
    /// the topmost plot on the way that is not a quest heading. None (`u32::MAX`, "") where every plot on the way is a
    /// heading or the plot is unknown. The exe's walk has no bound; this one stops after as many steps as there are
    /// plots, so a file that names itself its own ancestor cannot hang the game.
    pub fn root_plot(&self, key: &str) -> (u32, String) {
        let (mut name, mut resref) = (u32::MAX, String::new());
        let mut current = self.plot(key);
        for _ in 0..=self.entries.len() {
            let Some(plot) = current else { break };
            if !plot.is_group() {
                name = plot.name;
                resref = plot.resref.clone();
            }
            current = Some(plot.parent.as_str())
                .filter(|parent| !parent.is_empty())
                .and_then(|parent| self.plot(parent));
        }
        (name, resref)
    }

    /// A plot put in the table under its GUID, over the entry of that GUID in its place where there is one (the map's
    /// `operator[]` 0x0075D950), else at the end.
    fn enter(&mut self, guid: &str, source: PlotSource, flags: StoredFlags) {
        let entry = PlotEntry {
            guid: guid.to_owned(),
            source,
            flags,
        };
        if let Some(&at) = self.by_guid.get(guid) {
            self.entries[at] = entry;
        } else {
            self.by_guid.insert(guid.to_owned(), self.entries.len());
            self.entries.push(entry);
        }
    }

    /// The index by GUID and the map's order made again from the entries as they were entered.
    fn reindex(&mut self) {
        self.by_guid = self
            .entries
            .iter()
            .enumerate()
            .map(|(at, e)| (e.guid.clone(), at))
            .collect();
        let guids: Vec<String> = self.entries.iter().map(|e| e.guid.clone()).collect();
        self.order = crate::world::pool::string_map_order(&guids);
    }
}
