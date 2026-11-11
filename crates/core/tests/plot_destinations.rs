//! `Journal::RebuildPlotDestinations` (0x006F20E0): the tooltip and active mark of a destination's pins, and the root plot
//! (`PlotManager::GetRootPlotResRef` 0x0075F160, `GetRootPlotName` 0x0075EE60) they read.

use paragon_core::panels::map::destination_tip;
use paragon_core::{Data, Functions, JournalEntry, PlotData, PlotFlagData, World, root_plot_of};
use std::sync::Arc;

fn plot(resref: &str, name: u32, entry_type: i32, parent: &str) -> Arc<PlotData> {
    Arc::new(PlotData {
        guid: resref.to_owned(),
        resref: resref.to_owned(),
        name,
        entry_type,
        parent: parent.to_owned(),
        ..PlotData::default()
    })
}

fn finder(n: &str) -> Option<Arc<PlotData>> {
    match n {
        "group" => Some(plot("group", 1, 14, "")),
        "quest" => Some(plot("quest", 2, 1, "group")),
        "sub" => Some(plot("sub", 3, 12, "quest")),
        "other" => Some(plot("other", 4, 1, "")),
        _ => None,
    }
}

fn root(guid: &str) -> (u32, String) {
    root_plot_of(&finder, guid)
}

fn text(n: u32) -> String {
    format!("t{n}")
}

fn guids(g: &[&str]) -> Vec<String> {
    g.iter().map(|s| (*s).to_owned()).collect()
}

/// 0x006F22A7: a sub-plot's pins are active by, and named for, its topmost non-group ancestor.
#[test]
fn rebuild_plot_destinations_uses_the_root_plot() {
    assert_eq!(
        destination_tip(&guids(&["sub"]), "quest", &root, &text),
        ("t2".into(), true)
    );
    assert_eq!(
        destination_tip(&guids(&["sub"]), "sub", &root, &text),
        ("t2".into(), false)
    );
}

/// 0x006F22B6: the first GUID sets the tooltip even where it has no plot.
#[test]
fn rebuild_plot_destinations_names_the_first_guid_even_unfound() {
    assert_eq!(
        destination_tip(&guids(&["none"]), "quest", &root, &text),
        (text(u32::MAX), false)
    );
}

/// 0x006F2339: the walk stops at the first match.
#[test]
fn rebuild_plot_destinations_stops_at_the_first_match() {
    assert_eq!(
        destination_tip(&guids(&["quest", "sub"]), "quest", &root, &text),
        ("t2".into(), true)
    );
    assert_eq!(
        destination_tip(&guids(&["other", "quest", "sub"]), "quest", &root, &text),
        ("t2".into(), true)
    );
}

/// 0x006F2332: the compare is exact, and an empty active name matches a GUID with no root (0x006F2339).
#[test]
fn rebuild_plot_destinations_compares_exactly_and_empty_matches_empty() {
    assert!(!destination_tip(&guids(&["quest"]), "QUEST", &root, &text).1);
    assert_eq!(
        destination_tip(&guids(&["none"]), "", &root, &text),
        (text(u32::MAX), true)
    );
    assert!(!destination_tip(&guids(&["quest"]), "", &root, &text).1);
}

/// A plot whose flag 0 points the map at each tag.
struct Assisting(Vec<&'static str>);

impl Data for Assisting {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn plot(&self, plot: &str) -> Option<Arc<PlotData>> {
        plot.eq_ignore_ascii_case("assisting").then(|| {
            Arc::new(PlotData {
                guid: "AB".into(),
                resref: "assisting".into(),
                flags: vec![PlotFlagData {
                    id: 0,
                    name: "F".into(),
                    journal: u32::MAX,
                    assists: self.0.iter().map(|t| ((*t).to_owned(), true)).collect(),
                    ..PlotFlagData::default()
                }],
                ..PlotData::default()
            })
        })
    }
}

/// `Journal::AddPlotDestination` (0x006F6130): the map is keyed by the wide string compared exactly (`std::map::lower_bound`
/// 0x006EE3E0, `CMP AX,[ECX]` 0x006EE448 at 0x006F6175), so tags that differ in case are two entries, and a new key is inserted
/// where the sorted map has it (0x006F61D4), the order `RebuildPlotDestinations` walks.
#[test]
fn add_plot_destination_0x006f6130_keeps_exact_tags_in_the_maps_key_order() {
    let data = Assisting(vec!["foo", "Foo", "bar", "foo"]);
    let mut world = World::default();
    let mut f = Functions::new(&mut world);
    f.data = Some(&data);
    f.set_plot_flag("assisting", 0, true, 0, false);
    let tags: Vec<(&str, usize)> = f
        .world
        .interface
        .plot_destinations
        .iter()
        .map(|(t, g)| (t.as_str(), g.len()))
        .collect();
    assert_eq!(tags, [("Foo", 1), ("bar", 1), ("foo", 2)]);
}

fn part(resref: &str, parent: &str, title: u32) -> JournalEntry {
    JournalEntry {
        resref: resref.into(),
        parent: parent.into(),
        title: Some(title),
        ..JournalEntry::default()
    }
}

/// `Journal::UpdateEntry` (0x006F5040): the sweep of the third list keeps its index after a removal (`SUB EBX,1` then `ADD EBX,1`,
/// 0x006F5350), so when the entry it filed swept entries ahead of that index in turn, what moved up into it is passed over.
#[test]
fn update_entry_0x006f5040_sweep_keeps_its_index_after_a_removal() {
    let mut world = World::default();
    world.journal.bare = vec![part("b", "a", 2), part("a", "p", 1), part("d", "p", 3)];
    let mut f = Functions::new(&mut world);
    f.file_entry(part("p", "", 9));
    let listed: Vec<&str> = f.world.journal.active.iter().map(|e| e.resref.as_str()).collect();
    assert_eq!(listed, ["p", "a", "b"], "d was skipped");
    assert_eq!(f.world.journal.bare.len(), 1);
    assert_eq!(f.world.journal.bare[0].resref, "d");
}
