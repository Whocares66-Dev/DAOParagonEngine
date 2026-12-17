//! Finding a plot: by the key a script, a line or a set gives (`FindPlot`), and a plot's root up its parents.

use super::*;

/// A plot of `guid` and `resref`, with nothing else.
fn named(guid: &str, resref: &str) -> PlotData {
    PlotData {
        guid: guid.into(),
        resref: resref.into(),
        ..Default::default()
    }
}

/// When a plot is asked by a key, the plot manager shall immediately take the plot whose GUID is the key, else the
/// first whose resref is the key, each compared exactly, case included. [FindPlot 0x0075E850: the map's find 0x0075E893
/// over 0x00A28B50, the resref walk 0x0075E980, 0x0075E8A9; none 0x0075E879, 0x0075E9C1]
#[test]
fn a_plot_is_found_by_its_exact_guid_then_its_exact_resref() {
    struct Case {
        name: &'static str,
        plots: &'static [(&'static str, &'static str)],
        key: &'static str,
        found: Option<&'static str>,
    }
    const TWO: &[(&str, &str)] = &[("AAAA", "aaa_plot"), ("BBBB", "bbb_plot")];
    #[rustfmt::skip]
    let cases = [
        Case { name: "a GUID finds its plot", plots: TWO, key: "BBBB", found: Some("BBBB") },
        Case { name: "a resref finds its plot", plots: TWO, key: "aaa_plot", found: Some("AAAA") },
        Case { name: "a GUID beats another plot's resref", plots: &[("AAAA", "shared"), ("shared", "bbb_plot")], key: "shared", found: Some("shared") },
        Case { name: "a GUID in another case finds none", plots: &[("7F0D8B7B", "aaa_plot")], key: "7f0d8b7b", found: None },
        Case { name: "a resref in another case finds none", plots: &[("7F0D8B7B", "aaa_plot")], key: "AAA_PLOT", found: None },
        Case { name: "a plt_ before the resref finds none", plots: &[("7F0D8B7B", "aaa_plot")], key: "plt_aaa_plot", found: None },
        Case { name: "a .plo after the resref finds none", plots: &[("7F0D8B7B", "aaa_plot")], key: "aaa_plot.plo", found: None },
        Case { name: "a key of no plot finds none", plots: TWO, key: "other", found: None },
        Case { name: "the empty key finds none", plots: TWO, key: "", found: None },
        Case { name: "an empty manager finds none", plots: &[], key: "AAAA", found: None },
    ];
    for case in cases {
        let w = plot_world(case.plots.iter().map(|&(guid, resref)| named(guid, resref)));
        assert_eq!(found(&w, case.key).as_deref(), case.found, "{}", case.name);
    }
}

/// FindPlot (0x0075E850) and GetPlotGuidByResRef (0x0075CB30) both stop at the first matching map entry.
/// The initial bucket (0x0075D12B) splits only on the fifth insert (0x0075D15F). Within it the insert
/// walks backwards past greater GUIDs (0x0075D550..0x0075D58B), so BBBB precedes CCCC.
#[test]
fn a_shared_resref_finds_the_first_guid_in_map_order() {
    let w = plot_world([
        named("CCCC", "plt_same"),
        named("BBBB", "plt_same"),
        named("DDDD", "plt_other"),
    ]);
    assert_eq!(
        (
            found(&w, "plt_same").as_deref(),
            w.plots().manager.guid_by_resref("plt_same")
        ),
        (Some("BBBB"), Some("BBBB"))
    );
}

/// A save-only plot that splits a bucket changes both resref lookups and the saved list (0x0075CE84).
/// For AAA1 through AAA9 the two low bits of Crc32Wide (0x004CA9A0) are 1,2,3,0,1,2,3,0,1.
/// Insert five separates even and odd. Insert nine moves 2 to a new bucket and still folds 3 into 1
/// (0x0075D1D8, 0x0075D26B, 0x0075D470..0x0075D48F).
#[test]
fn a_loaded_plot_splits_the_bucket_walked_by_both_resref_lookups_and_the_save() {
    let mut w = plot_world([
        named("AAA1", "shared"),
        named("AAA6", "six"),
        named("AAA2", "shared"),
        named("AAA8", "eight"),
        named("AAA4", "shared"),
        named("AAA7", "seven"),
        named("AAA3", "three"),
        named("AAA5", "five"),
    ]);
    assert_eq!(found(&w, "shared").as_deref(), Some("AAA2"));
    assert_eq!(w.plots().manager.guid_by_resref("shared"), Some("AAA2"));

    w.plots_mut().manager.load(&[("AAA9".to_owned(), [0; 4])]);
    assert_eq!(found(&w, "shared").as_deref(), Some("AAA4"));
    assert_eq!(w.plots().manager.guid_by_resref("shared"), Some("AAA4"));
    let saved = w.plots().manager.write_to_save();
    assert_eq!(
        saved.iter().map(|(guid, _)| guid.as_str()).collect::<Vec<_>>(),
        ["AAA4", "AAA8", "AAA1", "AAA3", "AAA5", "AAA7", "AAA9", "AAA2", "AAA6"]
    );
}

/// When a plot's root is asked, the plot manager shall immediately answer the name and resref of the topmost plot up
/// its parents that is not a heading, the walk ending at a parent it lacks. [GetRootPlotName 0x0075EE60,
/// GetRootPlotResRef 0x0075F160; IsPlotGroupType 0x0075BCA0]
#[test]
fn a_plots_root_is_its_topmost_ancestor_that_is_not_a_heading() {
    /// A plot: (resref, parent, entry type, name), its GUID "guid_" and its resref.
    type Plot = (&'static str, &'static str, i32, u32);
    struct Case {
        name: &'static str,
        plots: &'static [Plot],
        key: &'static str,
        root: (u32, &'static str),
    }
    const NONE: (u32, &str) = (u32::MAX, "");
    const HEADING: i32 = 14;
    const CHAIN: &[Plot] = &[("leaf", "mid", 1, 4), ("mid", "top", 1, 5), ("top", "", 3, 6)];
    #[rustfmt::skip]
    let cases = [
        Case { name: "a plot not found has no root", plots: &[("quest", "", 1, 2)], key: "nowhere", root: NONE },
        Case { name: "a plot with no parent is its own root", plots: &[("quest", "", 1, 2)], key: "quest", root: (2, "quest") },
        Case { name: "a plot named by its GUID gives its resref", plots: &[("quest", "", 1, 2)], key: "guid_quest", root: (2, "quest") },
        Case { name: "a parent the files lack stops the walk", plots: &[("sub", "unloaded", 1, 3)], key: "sub", root: (3, "sub") },
        Case { name: "a plot the files lack has no root", plots: &[("sub", "unloaded", 1, 3)], key: "unloaded", root: NONE },
        Case { name: "a lone heading has no root", plots: &[("group", "", HEADING, 1)], key: "group", root: NONE },
        Case { name: "the topmost plot is the root of a leaf", plots: CHAIN, key: "leaf", root: (6, "top") },
        Case { name: "the topmost plot is the root of the middle one", plots: CHAIN, key: "mid", root: (6, "top") },
        Case { name: "a heading above a quest leaves the quest the root", plots: &[("quest", "group", 1, 2), ("group", "", HEADING, 1)], key: "quest", root: (2, "quest") },
        Case { name: "a plot above the heading is the root", plots: &[("quest", "group", 1, 2), ("group", "act", HEADING, 1), ("act", "", 1, 7)], key: "quest", root: (7, "act") },
        Case { name: "a lost grandparent leaves the parent the root", plots: &[("quest", "gone", 1, 2), ("sub", "quest", 1, 3)], key: "sub", root: (2, "quest") },
        Case { name: "Map pins must finish even when a plot names itself as parent", plots: &[("loop", "loop", 1, 9)], key: "loop", root: (9, "loop") },
    ];
    for case in cases {
        let w = plot_world(case.plots.iter().map(|&(resref, parent, entry_type, name)| PlotData {
            guid: format!("guid_{resref}"),
            resref: resref.into(),
            parent: parent.into(),
            entry_type,
            name,
            ..PlotData::default()
        }));
        let (name, resref) = case.root;
        assert_eq!(
            w.plots().manager.root_plot(case.key),
            (name, resref.to_owned()),
            "{}",
            case.name
        );
    }
}
