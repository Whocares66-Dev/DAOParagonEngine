use super::*;

/// A talk table holding string 7 as "seven" and string 9 as "nine"; every other id has no text.
fn talk(id: u32) -> String {
    match id {
        7 => "seven".to_owned(),
        9 => "nine".to_owned(),
        _ => String::new(),
    }
}

/// While a journal entry's name or text holds a string of its own, the movie shall read that string for `Name` or
/// `Description` and not the talk table's text of its string id; with no string of its own each shall read its id's
/// text; and a name left with no text shall read the plot's resref. [`TlkString::ReadFromStruct` 0x0062ED60 sets a
/// save's own text through `LocString::SetText` 0x004D1BB0, which marks it resolved; `LocString::GetText` 0x004D1EB0
/// resolves only an unresolved string; `SetPlotFlag` 0x0075F7E0 names a plot whose name has no text by its resref,
/// 0x0075FE83..0x0075FEAC]
#[test]
fn a_quest_reads_its_own_strings_before_its_string_ids() {
    let cases: [(&str, Option<u32>, &str, Option<u32>, &str, &str, &str); 7] = [
        ("string ids alone", Some(7), "", Some(9), "", "seven", "nine"),
        (
            "own strings over string ids",
            Some(7),
            "Own Name",
            Some(9),
            "Own text",
            "Own Name",
            "Own text",
        ),
        (
            "own strings with the id of none",
            Some(u32::MAX),
            "Own Name",
            Some(u32::MAX),
            "Own text",
            "Own Name",
            "Own text",
        ),
        (
            "own strings with no id",
            None,
            "Own Name",
            None,
            "Own text",
            "Own Name",
            "Own text",
        ),
        (
            "an own name alone",
            Some(7),
            "Own Name",
            Some(9),
            "",
            "Own Name",
            "nine",
        ),
        ("a name id no table has", Some(8), "", Some(8), "", "quest", ""),
        ("no name and no text", None, "", None, "", "quest", ""),
    ];
    for (rule, title, title_string, text, text_string, name, description) in cases {
        let entry = JournalEntry {
            resref: "quest".into(),
            title,
            title_string: title_string.into(),
            text,
            text_string: text_string.into(),
            ..Default::default()
        };
        let view = quest_view(&entry, &talk);
        assert_eq!(
            (view.name.as_str(), view.description.as_str()),
            (name, description),
            "{rule}"
        );
        // What the movie reads is the view's own (`Journal.PlotList.<n>.Name`, `.Description`).
        let t = Tree {
            journal: crate::gui::views::JournalView {
                plots: vec![view],
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(t.get("Journal.PlotList.0.Name").as_deref(), Some(name), "{rule}");
        assert_eq!(
            t.get("Journal.PlotList.0.Description").as_deref(),
            Some(description),
            "{rule}"
        );
    }
}

/// A quest's view shall carry the entry's other seven attributes as the entry holds them. [`JournalEntry::JournalEntry`
/// 0x006EBD60: ResRef, ParentPlot, AreaTag, Completed, PlotGroup, Updated, OfferId]
#[test]
fn a_quest_view_carries_the_entrys_other_attributes() {
    let entry = JournalEntry {
        resref: "quest".into(),
        parent: "parent".into(),
        group: "group".into(),
        completed: true,
        title: Some(7),
        text: Some(9),
        title_string: String::new(),
        text_string: String::new(),
        updated: true,
        area: "area".into(),
        offer_id: "offer".into(),
    };
    let expected = QuestView {
        resref: "quest".into(),
        parent: "parent".into(),
        group: "group".into(),
        name: "seven".into(),
        description: "nine".into(),
        completed: true,
        updated: true,
        area: "area".into(),
        offer_id: "offer".into(),
    };
    assert_eq!(quest_view(&entry, &talk), expected);
}

/// While the journal's story text holds a string of its own (a save's), its readers shall be given that string and
/// not the talk table's text of its string id; a story text set by a flag shall read its id's text; and with no story
/// set it shall read empty. [`Journal::ReadFromSave` 0x006F7290 reads the string whole; `SaveGame::WriteMetadata`
/// 0x00648110 writes `storyText.GetText()`; `Journal::SetStoryText` 0x006EAF40 replaces the whole string]
#[test]
fn the_story_text_reads_its_own_string_before_its_string_id() {
    let mut journal = Journal::default();
    assert_eq!(story_text(&journal, &talk), "", "none set");
    journal.story_text = 7;
    assert_eq!(story_text(&journal, &talk), "seven");
    journal.story_text_string = "a save's own".into();
    assert_eq!(story_text(&journal, &talk), "a save's own");
    journal.story_text = u32::MAX;
    assert_eq!(
        story_text(&journal, &talk),
        "a save's own",
        "an own string with the id of none"
    );
    journal.set_story_text(9);
    assert_eq!(
        story_text(&journal, &talk),
        "nine",
        "a flag's story replaces the save's string"
    );
}

/// The movie's writes of a group's Expanded flags are kept on the journal's group of that index and on its view at
/// once, "true" or "1" opening and any other text closing; a write past the journal's groups is left in the tree.
#[test]
fn the_movies_expanded_writes_are_kept_on_the_group_and_its_view() {
    let group = crate::world::plots::journal::PlotGroup::new;
    let mut world = crate::world::World::default();
    world.plots_mut().journal = Journal {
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
    for (path, value, ok) in [
        ("Journal.PlotGroups.0.ExpandedInCurrentQuests", "false", true),
        ("Journal.PlotGroups.1.ExpandedInCompletedQuests", "0", true),
        ("Journal.PlotGroups.1.ExpandedInCurrentQuests", "1", true),
        ("Journal.PlotGroups.2.ExpandedInCurrentQuests", "false", false),
        ("Journal.PlotGroups.00.ExpandedInCurrentQuests", "true", false),
        ("Journal.PlotGroups.+0.ExpandedInCurrentQuests", "true", false),
        ("Journal.PlotGroups.0.Priority", "5", false),
    ] {
        assert_eq!(tree.set_attribute_in_world(Some(&mut world), path, value), ok, "{path}");
    }
    let flags = |g: &crate::world::plots::journal::PlotGroup| (g.open_in_current, g.open_in_completed);
    let journal = &world.plots().journal;
    assert_eq!(flags(&journal.groups[0]), (false, true));
    assert_eq!(flags(&journal.groups[1]), (true, false));
    let shown: Vec<(bool, bool)> = tree
        .journal
        .groups
        .iter()
        .map(|g| (g.expanded_in_current, g.expanded_in_completed))
        .collect();
    assert_eq!(shown, [(false, true), (true, false)]);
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
            active: Some(QuestView {
                resref: "quest".into(),
                area: "den200ar_market".into(),
                offer_id: "offer".into(),
                ..Default::default()
            }),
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
