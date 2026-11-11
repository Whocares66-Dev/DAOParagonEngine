//! `Journal::RebuildPlotDestinations` (0x006F20E0): the tooltip and active mark of a destination's pins, and the root plot
//! (`PlotManager::GetRootPlotResRef` 0x0075F160, `GetRootPlotName` 0x0075EE60) they read.

use paragon_core::panels::map::destination_tip;
use paragon_core::{PlotData, root_plot_of};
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
