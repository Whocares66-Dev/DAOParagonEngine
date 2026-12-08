use super::*;

/// The movie's writes of a group's Expanded flags are kept on the journal's group of that index and on its view at
/// once, "true" or "1" opening and any other text closing; a write past the journal's groups is left in the tree.
#[test]
fn the_movies_expanded_writes_are_kept_on_the_group_and_its_view() {
    let group = crate::world::plots::journal::PlotGroup::new;
    let mut journal = Journal {
        groups: vec![group("a", 1), group("b", 2)],
        ..Default::default()
    };
    let mut tree = Tree::default();
    let shown = crate::gui::views::GroupView {
        expanded_in_current: true,
        expanded_in_completed: true,
        ..Default::default()
    };
    tree.journal.groups = vec![shown; 2];
    for (path, value) in [
        ("Journal.PlotGroups.0.ExpandedInCurrentQuests", "false"),
        ("Journal.PlotGroups.1.ExpandedInCompletedQuests", "0"),
        ("Journal.PlotGroups.1.ExpandedInCurrentQuests", "1"),
        ("Journal.PlotGroups.2.ExpandedInCurrentQuests", "false"),
        ("Journal.PlotGroups.00.ExpandedInCurrentQuests", "true"),
        ("Journal.PlotGroups.+0.ExpandedInCurrentQuests", "true"),
        ("Journal.PlotGroups.0.Priority", "5"),
    ] {
        tree.written.insert(path.into(), value.into());
    }
    assert!(take_group_writes(&mut tree, &mut journal));
    let flags = |g: &crate::world::plots::journal::PlotGroup| (g.open_in_current, g.open_in_completed);
    assert_eq!(flags(&journal.groups[0]), (false, true));
    assert_eq!(flags(&journal.groups[1]), (true, false));
    let shown: Vec<(bool, bool)> = tree
        .journal
        .groups
        .iter()
        .map(|g| (g.expanded_in_current, g.expanded_in_completed))
        .collect();
    assert_eq!(shown, [(false, true), (true, false)]);
    assert_eq!(tree.written.len(), 4);
    assert!(!take_group_writes(&mut tree, &mut journal));
}

/// While the journal is up, its movie shall read each group's priority as an unsigned 16-bit number (65535 for a
/// group no quest was yet filed under) and its two Expanded flags as the journal holds them, and of the active
/// quest the tag of its area and its offer. [`PlotGroup::PlotGroup` 0x006EC420; `Convert::Uint16ToString`
/// 0x006F4E40; `JournalEntry` 0x006EBD60's AreaTag and OfferId]
#[test]
fn the_movie_reads_a_groups_priority_and_flags_and_the_active_quests_area() {
    use crate::gui::views::{GroupView, JournalView, QuestView};
    let t = Tree {
        journal: JournalView {
            plots: vec![QuestView {
                resref: "quest".into(),
                area: "den200ar_market".into(),
                offer_id: "offer".into(),
                ..Default::default()
            }],
            groups: vec![
                GroupView {
                    resref: "grp".into(),
                    priority: 3,
                    expanded_in_current: true,
                    ..Default::default()
                },
                GroupView {
                    priority: crate::world::plots::journal::PLOT_GROUP_UNSET,
                    expanded_in_completed: true,
                    ..Default::default()
                },
            ],
            active: "quest".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let read = |path: &str| t.get(path).unwrap();
    assert_eq!(read("Journal.PlotGroups.0.Priority"), "3");
    assert_eq!(read("Journal.PlotGroups.1.Priority"), "65535", "unset, not -1");
    assert_eq!(
        (
            read("Journal.PlotGroups.0.ExpandedInCurrentQuests").as_str(),
            read("Journal.PlotGroups.0.ExpandedInCompletedQuests").as_str()
        ),
        ("1", "0")
    );
    assert_eq!(read("Journal.PlotGroups.1.ExpandedInCompletedQuests"), "1");
    assert_eq!(read("Journal.ActivePlot.AreaTag"), "den200ar_market");
    assert_eq!(read("Journal.ActivePlot.OfferId"), "offer");
}
