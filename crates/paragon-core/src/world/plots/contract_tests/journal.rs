//! The journal's own rules, as a set or a load reaches them: an entry filed by its name, the parts swept after their
//! quest, a quest completed with its parts, a heading's quests completed, a quest removed, the active quest, and the
//! headings and their numbers.

use super::*;
use crate::test_support::{Fixture, Strings};
use crate::world::plots::journal::Journal;
use crate::world::plots::told::complete_plot;
use crate::world::plots::told::complete_plot_group;
use crate::world::plots::told::talk;
use crate::world::worldmap::NO_STRING;

/// A talk table for the names: ids 1 and 3 are both "Bandits", 2 is "Wolves", 8 is an empty string.
fn names() -> Fixture {
    let strings = Strings::default()
        .string(1, "Bandits")
        .string(3, "Bandits")
        .string(2, "Wolves")
        .string(8, "");
    Fixture::default().strings(strings)
}

/// An entry of `resref` named by the string id `title` (none for no name), with the journal text `text`.
fn named(resref: &str, title: Option<u32>, text: u32) -> JournalEntry {
    JournalEntry {
        resref: resref.into(),
        title,
        text: Some(text),
        ..Default::default()
    }
}

/// A world whose journal holds these quests in progress, completed and waiting.
fn journal_world(in_progress: Vec<JournalEntry>, completed: Vec<JournalEntry>, orphans: Vec<JournalEntry>) -> World {
    let mut w = World::default();
    w.plots_mut().journal.in_progress = in_progress;
    w.plots_mut().journal.completed = completed;
    w.plots_mut().journal.orphans = orphans;
    w
}

/// `entry` filed through UpdateEntry with the names' talk table.
fn file(w: &mut World, entry: JournalEntry) {
    w.plots_mut().journal.update_entry(entry, &talk(&names()));
}

/// The quest of `resref` completed, the event asked or not.
fn complete(w: &mut World, resref: &str, fire_event: bool) {
    complete_plot(&mut functions(w, &names(), None).game, resref, fire_event);
}

/// SetPlotFlag (0x0075FE83) substitutes the literal resref when the title is missing or empty.
fn filed_quest(title: Option<u32>) -> World {
    let mut w = plot_world([quest_plot("Q", "q", title.unwrap_or(u32::MAX), vec![flag(0, 2)])]);
    set_by(&mut w, &names(), "q", 0, true);
    w
}

/// When an entry is filed, the journal shall immediately find the first entry of its name in PlotList, names comparing
/// by string id, or by text where either has no id or a text of its own. [FindEntryIndexByName 0x006EB9B0 at
/// 0x006EBA2A; LocString::operator== 0x004D1F00: 0x004D1F08, 0x004D1F13, 0x004D1F19, 0x004D1F2C..0x004D1F4A]
#[test]
fn an_entry_is_found_by_its_name_the_first_match() {
    struct Case {
        name: &'static str,
        listed: &'static [(&'static str, Option<u32>)],
        key: (&'static str, Option<u32>),
        texts: &'static [Option<u32>],
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "the first of two of the name takes the text", listed: &[("a", Some(2)), ("b", Some(1)), ("c", Some(1))], key: ("k", Some(1)), texts: &[Some(0), Some(7), Some(0)] },
        Case { name: "no entry of the name: filed anew", listed: &[("a", Some(2))], key: ("k", Some(1)), texts: &[Some(0), Some(7)] },
        Case { name: "an empty list: filed anew", listed: &[], key: ("k", Some(1)), texts: &[Some(7)] },
        Case { name: "ids 1 and 3 of one text differ", listed: &[("a", Some(3))], key: ("a", Some(1)), texts: &[Some(0), Some(7)] },
        Case { name: "names with no id compare their resrefs: the same", listed: &[("q", None)], key: ("q", None), texts: &[Some(7)] },
        Case { name: "names with no id compare their resrefs: another", listed: &[("q", None)], key: ("r", None), texts: &[Some(0), Some(7)] },
        Case { name: "an id against a literal: the same text", listed: &[("a", Some(1))], key: ("Bandits", None), texts: &[Some(7)] },
        Case { name: "an id against a literal: another text", listed: &[("a", Some(1))], key: ("Wolves", None), texts: &[Some(0), Some(7)] },
    ];
    for case in cases {
        let listed = case.listed.iter().map(|&(r, t)| named(r, t, 0)).collect();
        let mut w = journal_world(listed, Vec::new(), Vec::new());
        file(&mut w, named(case.key.0, case.key.1, 7));
        let texts: Vec<Option<u32>> = w.plots().journal.in_progress.iter().map(|e| e.text).collect();
        assert_eq!(texts, case.texts, "{}", case.name);
    }
    let mut w = filed_quest(Some(8));
    file(&mut w, named("q", None, 7));
    let texts: Vec<_> = w.plots().journal.in_progress.iter().map(|e| e.text).collect();
    assert_eq!(texts, [Some(7)], "the empty title was filed as the literal q");
}

/// If an entry's name is in CompletedPlots, then the journal shall immediately file nothing, mark nothing active and
/// sweep no part. [UpdateEntry 0x006F5040: FindEntryIndexByName on +0x74 first, JNZ 0x006F5369]
#[test]
fn an_entry_whose_name_is_completed_files_nothing() {
    let waiting_part = child("part", "q");
    let mut w = journal_world(Vec::new(), vec![named("q", Some(1), 0)], vec![waiting_part.clone()]);
    file(&mut w, named("k", Some(1), 7));
    file(&mut w, named("q", Some(1), 7));
    assert!(listed(&w).is_empty());
    assert_eq!(
        (
            w.plots().journal.completed[0].text,
            w.plots().journal.completed[0].updated
        ),
        (Some(0), false)
    );
    assert_eq!(w.plots().journal.active_quest, "");
    assert_eq!(w.plots().journal.orphans, [waiting_part]);
}

/// When an entry's name is in PlotList, the journal shall immediately give that entry the new text and Updated, and
/// keep its resref, parent, area and offer, add no entry and sweep no part. [UpdateEntry 0x006F5040: 0x006F50D7,
/// 0x006F50E8, the jump to 0x006F535F]
#[test]
fn an_entry_whose_name_is_listed_takes_the_text_alone() {
    let listed_entry = JournalEntry {
        area: "area_a".into(),
        offer_id: "offer_a".into(),
        ..named("a", Some(1), 0)
    };
    let mut w = journal_world(vec![listed_entry.clone()], Vec::new(), vec![child("part", "k")]);
    let key = JournalEntry {
        area: "area_k".into(),
        offer_id: "offer_k".into(),
        parent: "elsewhere".into(),
        ..named("k", Some(1), 7)
    };
    file(&mut w, key);
    let want = JournalEntry {
        text: Some(7),
        updated: true,
        ..listed_entry
    };
    assert_eq!(w.plots().journal.in_progress, [want]);
    assert_eq!(waiting(&w), ["part"]);
}

/// UpdateEntry (0x006F5040, 0x006F5115..0x006F51CD) appends the supplied fields and makes the
/// first entry active if no quest is active (0x006F5238, SetActivePlot 0x006F4080).
#[test]
fn a_new_entry_is_appended_and_becomes_active_only_if_none_is_active() {
    let given = JournalEntry {
        resref: "q".into(),
        group: "grp".into(),
        completed: true,
        title: Some(1),
        text: Some(6),
        updated: true,
        area: "area".into(),
        offer_id: "offer".into(),
        ..Default::default()
    };
    for (initial, active, next, expected) in [
        (vec![], "", entry("a", ""), "a"),
        (vec![named("first", None, 0)], "", given.clone(), "q"),
        (vec![named("first", None, 0)], "first", given, "first"),
    ] {
        let mut w = journal_world(initial.clone(), vec![], vec![]);
        w.plots_mut().journal.active_quest = active.into();
        file(&mut w, next.clone());
        file(&mut w, entry("b", ""));
        let mut entries = initial;
        entries.extend([next, entry("b", "")]);
        assert_eq!(w.plots().journal.in_progress, entries);
        assert_eq!(w.plots().journal.active_quest, expected);
    }
}

/// When a new entry's parent is a heading in PlotGroups, in any case, the journal shall immediately file it under that
/// heading with no parent and number the heading if unset. [UpdateEntry
/// 0x006F5040: 0x006F51D7, 0x006F51ED, 0x006F5207, AssignIdIfUnset at 0x006F5200; IsInPlotGroups 0x006EBAC0]
#[test]
fn a_heading_parent_files_the_entry_under_it_and_numbers_it() {
    struct Case {
        name: &'static str,
        parent: &'static str,
        group: &'static str,
        filed: (&'static str, &'static str),
        priority: u16,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a heading in another case", parent: "GRP", group: "given", filed: ("", "GRP"), priority: 0 },
        Case { name: "a quest's part", parent: "quest", group: "grp", filed: ("quest", "grp"), priority: u16::MAX },
        Case { name: "no parent, a group given", parent: "", group: "grp", filed: ("", "grp"), priority: u16::MAX },
    ];
    for case in cases {
        let mut w = World::default();
        w.plots_mut().journal.add_plot_group("grp", 0);
        let mut quest = child("q", case.parent);
        quest.group = case.group.into();
        file(&mut w, quest);
        let e = &w.plots().journal.in_progress[0];
        assert_eq!((&*e.parent, &*e.group), case.filed, "{}", case.name);
        assert_eq!(w.plots().journal.groups[0].priority, case.priority, "{}", case.name);
    }
}

/// After a new entry is filed, the journal shall immediately file each waiting part whose parent is its resref, A-Z of
/// either case alike, with group "", Completed clear, Updated set, off the waiting list.
/// [UpdateEntry 0x006F5040: 0x006F52A5, 0x006F52BB, 0x006F52C0, 0x006F52C5, 0x006F533C; EqualsNoCase 0x004C0A50]
#[test]
fn a_new_entry_sweeps_its_waiting_parts_after_it() {
    struct Case {
        name: &'static str,
        parent: &'static str,
        resref: &'static str,
        swept: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "the same resref", parent: "quest", resref: "quest", swept: true },
        Case { name: "a longer resref", parent: "quest", resref: "quest_a", swept: false },
        Case { name: "a shorter resref", parent: "quest_a", resref: "quest", swept: false },
        Case { name: "a prefix in capitals", parent: "QUEST", resref: "quest_", swept: false },
        Case { name: "A-Z in either case", parent: "Den_Quest_AZ", resref: "den_quest_az", swept: true },
        Case { name: "the whole alphabet", parent: "ABCDEFGHIJKLMNOPQRSTUVWXYZ", resref: "abcdefghijklmnopqrstuvwxyz", swept: true },
        Case { name: "@ is not `", parent: "q@", resref: "q`", swept: false },
        Case { name: "[ is not {", parent: "q[", resref: "q{", swept: false },
        Case { name: "a letter past Z keeps its case", parent: "q\u{C9}", resref: "q\u{E9}", swept: false },
        Case { name: "other characters equal", parent: "q@[\u{C9}", resref: "Q@[\u{C9}", swept: true },
        Case { name: "two empty strings", parent: "", resref: "", swept: true },
        Case { name: "empty against a resref", parent: "", resref: "quest", swept: false },
        Case { name: "the last character differs", parent: "abc", resref: "abd", swept: false },
        Case { name: "the first character differs", parent: "xbc", resref: "abc", swept: false },
        Case { name: "a middle character differs", parent: "aXc", resref: "abc", swept: false },
    ];
    for case in cases {
        let mut w = journal_world(Vec::new(), Vec::new(), vec![child("part", case.parent)]);
        file(&mut w, entry(case.resref, ""));
        assert_eq!(waiting(&w).is_empty(), case.swept, "{}", case.name);
        assert_eq!(listed(&w).len(), if case.swept { 2 } else { 1 }, "{}", case.name);
    }
    // What a swept part is filed with.
    let held = JournalEntry {
        resref: "part".into(),
        parent: "Q".into(),
        group: "held_group".into(),
        completed: true,
        title: Some(5),
        text: Some(6),
        title_string: String::new(),
        text_string: String::new(),
        updated: false,
        area: "area".into(),
        offer_id: "offer".into(),
    };
    let other = child("other", "r");
    let mut w = journal_world(Vec::new(), Vec::new(), vec![held.clone(), other.clone()]);
    file(&mut w, entry("q", ""));
    let swept = JournalEntry {
        group: String::new(),
        completed: false,
        updated: true,
        ..held
    };
    assert_eq!(w.plots().journal.in_progress, [entry("q", ""), swept]);
    assert_eq!(w.plots().journal.orphans, [other]);
}

/// When the sweep files a waiting part, the journal shall in this order: file it by its own name, then take it off the
/// waiting list, keeping its index, so a part moved up into that index is passed over. [UpdateEntry 0x006F5040: SUB
/// EBX,1 then ADD EBX,1 at 0x006F5350, 0x006F533C]
#[test]
fn the_sweep_files_each_part_by_its_name_then_passes_the_index_on() {
    let mut w = journal_world(
        Vec::new(),
        Vec::new(),
        vec![child("b", "a"), child("a", "p"), child("d", "p")],
    );
    file(&mut w, entry("p", ""));
    assert_eq!(
        listed(&w),
        ["p", "a", "b"],
        "d moved into a's index and was passed over"
    );
    assert_eq!(waiting(&w), ["d"]);
    // A part whose name is listed updates that entry, one whose name is completed files nothing: both leave the list.
    let part = |resref: &str, text: u32| JournalEntry {
        text: Some(text),
        ..child(resref, "q")
    };
    let mut w = journal_world(
        vec![entry("listed", "")],
        vec![entry("done", "")],
        vec![part("listed", 7), part("done", 8)],
    );
    file(&mut w, entry("q", ""));
    assert!(waiting(&w).is_empty());
    assert_eq!(listed(&w), ["listed", "q"]);
    assert_eq!(
        (
            w.plots().journal.in_progress[0].text,
            w.plots().journal.in_progress[0].updated
        ),
        (Some(7), true)
    );
    assert_eq!((done(&w), w.plots().journal.completed[0].text), (vec!["done"], None));
}

/// If the quest to complete is not in PlotList by its resref exactly, then the journal shall immediately change nothing
/// and queue no event. [CompletePlot 0x006F5380: FindEntryIndexByResRef 0x006EBA40 at 0x006F53BF, JZ 0x006F5734]
#[test]
fn completing_a_quest_not_listed_changes_nothing() {
    let mut w = journal_world(vec![entry("q", "")], Vec::new(), Vec::new());
    w.plots_mut().journal.active_quest = "q".into();
    let before = w.plots().journal.in_progress.clone();
    complete(&mut w, "Q", true);
    complete(&mut w, "missing", true);
    assert_eq!((w.plots().journal.in_progress.clone(), done(&w).len()), (before, 0));
    assert_eq!(w.plots().journal.active_quest, "q");
    assert!(completions(&w).is_empty());
}

/// When a listed quest with no parent is completed, the journal shall immediately move it and every PlotList entry
/// whose parents reach it, in PlotList order, to the end of CompletedPlots. [CompletePlot 0x006F5380: 0x006F5481,
/// 0x006F548B, EqualsNoCase 0x004C0A50 at 0x006F54C2]
#[test]
fn completing_a_quest_moves_it_with_every_part_under_it_in_list_order() {
    struct Case {
        name: &'static str,
        in_progress: Vec<JournalEntry>,
        left: &'static [&'static str],
        done: &'static [&'static str],
    }
    let cases = [
        Case {
            name: "parts at any depth",
            in_progress: vec![entry("q", ""), child("a", "q"), child("b", "a"), entry("other", "")],
            left: &["other"],
            done: &["old", "q", "a", "b"],
        },
        Case {
            name: "list order, a second root of the resref in another case",
            in_progress: vec![
                child("a", "q"),
                entry("x", ""),
                entry("q", ""),
                entry("Q", ""),
                child("b", "Q"),
                child("c", "b"),
                child("d", "x"),
                entry("y", ""),
            ],
            left: &["x", "d", "y"],
            done: &["old", "a", "q", "Q", "b", "c"],
        },
    ];
    for case in cases {
        let mut w = journal_world(case.in_progress, vec![entry("old", "")], Vec::new());
        complete(&mut w, "q", false);
        assert_eq!(
            (listed(&w), done(&w)),
            (case.left.to_vec(), case.done.to_vec()),
            "{}",
            case.name
        );
    }
}

/// When a listed quest with no parent is completed, the journal shall immediately mark it Completed, clear Updated on
/// every entry it moves, and leave its parts' Completed as they were. [CompletePlot 0x006F5380: 0x006F53FF, 0x006F5517,
/// 0x006F552D]
#[test]
fn completing_a_quest_marks_it_and_clears_updated_on_what_moves() {
    let updated = |mut e: JournalEntry, completed: bool| {
        e.updated = true;
        e.completed = completed;
        e
    };
    let in_progress = vec![
        updated(entry("q", ""), false),
        updated(child("done", "q"), true),
        updated(child("open", "q"), false),
    ];
    let mut w = journal_world(in_progress, Vec::new(), Vec::new());
    complete(&mut w, "q", false);
    let flags: Vec<(&str, bool, bool)> = w
        .plots()
        .journal
        .completed
        .iter()
        .map(|e| (&*e.resref, e.completed, e.updated))
        .collect();
    assert_eq!(
        flags,
        [("q", true, false), ("done", true, false), ("open", false, false)]
    );
}

/// When a listed entry with a parent is completed, the journal shall immediately mark it Completed and nothing more: it
/// stays in PlotList, nothing moves, the active quest stays, no event is queued. [CompletePlot 0x006F5380 at
/// 0x006F541B]
#[test]
fn completing_a_part_only_marks_it() {
    let mut w = journal_world(
        vec![entry("q", ""), child("sub", "q"), child("orphan", "missing")],
        Vec::new(),
        Vec::new(),
    );
    w.plots_mut().journal.active_quest = "sub".into();
    complete(&mut w, "sub", true);
    complete(&mut w, "orphan", true);
    assert_eq!(listed(&w), ["q", "sub", "orphan"]);
    let marks: Vec<bool> = w.plots().journal.in_progress.iter().map(|e| e.completed).collect();
    assert_eq!(marks, [false, true, true]);
    assert!(done(&w).is_empty() && completions(&w).is_empty());
    assert_eq!(w.plots().journal.active_quest, "sub");
}

/// When a listed quest with no parent is completed, the journal shall immediately clear the active quest only if it is
/// that quest itself. [CompletePlot 0x006F5380: 0x006F5652, SetActivePlot "" at 0x006F5670]
#[test]
fn completing_a_quest_clears_the_active_quest_only_if_it_is_that_quest() {
    struct Case {
        name: &'static str,
        active: &'static str,
        after: &'static str,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "the quest itself", active: "q", after: "" },
        Case { name: "a part that moves with it", active: "part", after: "part" },
        Case { name: "another quest", active: "r", after: "r" },
    ];
    for case in cases {
        let mut w = journal_world(
            vec![entry("q", ""), child("part", "q"), entry("r", "")],
            Vec::new(),
            Vec::new(),
        );
        w.plots_mut().journal.active_quest = case.active.into();
        complete(&mut w, "q", false);
        assert_eq!(w.plots().journal.active_quest, case.after, "{}", case.name);
    }
}

/// When a listed quest with no parent is completed with the event asked, the journal shall immediately queue event 98
/// to the module from the module, no delay, string 0 its name's text or else its resref.
/// [CompletePlot 0x006F5380: 0x006F56FB, GetText 0x006F570C, AddEventDeltaTime at 0x006F5726; SetPlotFlag 0x0075FEAC]
#[test]
fn completing_a_quest_queues_event_98_with_its_name() {
    struct Case {
        name: &'static str,
        title: Option<u32>,
        fire: bool,
        strings: &'static [&'static str],
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a named quest", title: Some(1), fire: true, strings: &["Bandits"] },
        Case { name: "the event not asked", title: Some(1), fire: false, strings: &[] },
        Case { name: "a quest with no name", title: None, fire: true, strings: &["q"] },
        Case { name: "a name whose string is empty", title: Some(8), fire: true, strings: &["q"] },
    ];
    for case in cases {
        let mut w = filed_quest(case.title);
        w.plots_mut().journal.in_progress.push(JournalEntry {
            parent: "q".into(),
            ..named("part", Some(2), 0)
        });
        let (module, now) = (w.module(), w.world_ms());
        complete(&mut w, "q", case.fire);
        let want: Vec<Vec<String>> = case
            .fire
            .then(|| case.strings.iter().map(|s| (*s).to_owned()).collect())
            .into_iter()
            .collect();
        assert_eq!(completions(&w), want, "{}", case.name);
        let deliveries: Vec<_> = w
            .pending_events()
            .into_iter()
            .filter(|(_, q)| q.event.kind == 98)
            .map(|(to, q)| (to, q.event.creator, q.at))
            .collect();
        assert_eq!(deliveries, vec![(module, module, now); want.len()], "{}", case.name);
    }
}

/// CompletePlot (0x006F5380) sets only the creator and name. The module is the AI queue recipient
/// (AddEventDeltaTime 0x0064ACE0), while CScriptEvent::target retains its default (0x0069BAC0).
#[test]
fn plot_completion_leaves_the_script_event_target_invalid() {
    let mut w = journal_world(vec![named("q", Some(1), 0)], vec![], vec![]);
    complete(&mut w, "q", true);
    let targets: Vec<_> = queued(&w, 98).iter().map(|e| e.target).collect();
    assert_eq!(targets, [OBJECT_INVALID]);
}

/// When a heading's quests are completed, the journal shall immediately complete, in PlotList order, each PlotList
/// entry of that group exactly as CompletePlot does, the event as asked. [CompletePlotGroup 0x006F5DA0: the copy at
/// 0x006F5DD6, std::operator== 0x004C0DE0 at 0x006F5E33, CompletePlot at 0x006F5E67 with the flag at 0x006F5E5B]
#[test]
fn a_headings_quests_are_completed_in_list_order() {
    struct Case {
        name: &'static str,
        completed: Vec<JournalEntry>,
        in_progress: Vec<JournalEntry>,
        fire: bool,
        left: &'static [&'static str],
        done: &'static [&'static str],
        events: usize,
    }

    let member = |resref: &str, parent: &str, group: &str| JournalEntry {
        group: group.into(),
        ..child(resref, parent)
    };
    let cases = [
        Case {
            name: "the group exactly, the event asked",
            completed: vec![],
            in_progress: vec![entry("a", "g"), entry("b", "G"), entry("c", "other"), entry("d", "g")],
            fire: true,
            left: &["b", "c"],
            done: &["a", "d"],
            events: 2,
        },
        Case {
            name: "no event unless asked",
            completed: vec![],
            in_progress: vec![entry("a", "g"), entry("b", "other")],
            fire: false,
            left: &["b"],
            done: &["a"],
            events: 0,
        },
        Case {
            name: "PlotList alone, in its order, after what was completed",
            completed: vec![entry("z", "g")],
            in_progress: vec![entry("b", "g"), entry("a", "g")],
            fire: false,
            left: &[],
            done: &["z", "b", "a"],
            events: 0,
        },
        Case {
            name: "a member moved with another is completed once",
            completed: vec![],
            in_progress: vec![entry("q", "g"), member("part", "q", "g")],
            fire: true,
            left: &[],
            done: &["q", "part"],
            events: 1,
        },
        Case {
            name: "a member with a listed parent is only marked",
            completed: vec![],
            in_progress: vec![entry("q", "other"), member("sub", "q", "g")],
            fire: true,
            left: &["q", "sub"],
            done: &[],
            events: 0,
        },
        Case {
            name: "a group with no entry",
            completed: vec![],
            in_progress: vec![entry("a", "x"), child("b", "a")],
            fire: true,
            left: &["a", "b"],
            done: &[],
            events: 0,
        },
    ];
    for case in cases {
        let mut w = journal_world(case.in_progress, case.completed, Vec::new());
        complete_plot_group(&mut functions(&mut w, &names(), None).game, "g", case.fire);
        assert_eq!(
            (listed(&w), done(&w)),
            (case.left.to_vec(), case.done.to_vec()),
            "{}",
            case.name
        );
        assert_eq!(completions(&w).len(), case.events, "{}", case.name);
    }
}

/// When a quest is removed, the journal shall immediately take the first entry of its exact resref out of each of the
/// three lists, the rest in order and the active quest kept, and answer if any held it. [RemovePlot 0x006EF5E0:
/// 0x006EF612..0x006EF65C; FindEntryIndexByResRef 0x006EBA40; VectorRemoveValue 0x004E9640]
#[test]
fn removing_a_quest_takes_it_from_the_three_lists() {
    struct Case {
        name: &'static str,
        lists: [Vec<JournalEntry>; 3],
        resref: &'static str,
        answer: bool,
        after: [&'static [&'static str]; 3],
    }
    let cases = [
        Case {
            name: "out of all three",
            lists: [
                vec![entry("a", ""), entry("x", "")],
                vec![entry("a", "")],
                vec![entry("y", ""), entry("a", "")],
            ],
            resref: "a",
            answer: true,
            after: [&["x"], &[], &["y"]],
        },
        Case {
            name: "the waiting list alone",
            lists: [vec![], vec![], vec![entry("a", "")]],
            resref: "a",
            answer: true,
            after: [&[], &[], &[]],
        },
        Case {
            name: "the first of a list alone",
            lists: [
                vec![entry("a", "first"), entry("a", "second"), entry("c", "")],
                vec![],
                vec![],
            ],
            resref: "a",
            answer: true,
            after: [&["a", "c"], &[], &[]],
        },
        Case {
            name: "the rest keep their order",
            lists: [
                vec![entry("a", ""), entry("b", ""), entry("c", ""), entry("d", "")],
                vec![],
                vec![],
            ],
            resref: "b",
            answer: true,
            after: [&["a", "c", "d"], &[], &[]],
        },
        Case {
            name: "another case is not the quest",
            lists: [vec![entry("Quest", "")], vec![entry("QUEST", "")], vec![]],
            resref: "quest",
            answer: false,
            after: [&["Quest"], &["QUEST"], &[]],
        },
        Case {
            name: "a quest none holds",
            lists: [vec![entry("a", "")], vec![entry("b", "")], vec![entry("c", "")]],
            resref: "z",
            answer: false,
            after: [&["a"], &["b"], &["c"]],
        },
    ];
    for case in cases {
        let [in_progress, completed, orphans] = case.lists;
        let mut w = journal_world(in_progress, completed, orphans);
        w.plots_mut().journal.active_quest = case.resref.into();
        assert_eq!(
            w.plots_mut().journal.remove_plot(case.resref),
            case.answer,
            "{}",
            case.name
        );
        assert_eq!(
            [listed(&w), done(&w), waiting(&w)],
            case.after.map(<[&str]>::to_vec),
            "{}",
            case.name
        );
        assert_eq!(
            w.plots().journal.active_quest,
            case.resref,
            "{}: the active quest kept",
            case.name
        );
    }
    let mut w = journal_world(vec![entry("a", "first"), entry("a", "second")], Vec::new(), Vec::new());
    w.plots_mut().journal.remove_plot("a");
    assert_eq!(
        w.plots().journal.in_progress[0].group,
        "second",
        "the second of the resref stays"
    );
}

/// When a quest is made active, the journal shall immediately keep it only if it is in PlotList, else none.
/// [SetActivePlot 0x006F4080]
#[test]
fn the_active_quest_is_a_listed_one_or_none() {
    let mut j = Journal {
        in_progress: vec![entry("a", "")],
        ..Default::default()
    };
    j.set_active_plot("a");
    assert_eq!(j.active_quest, "a");
    j.set_active_plot("nowhere");
    assert_eq!(j.active_quest, "");
    j.set_active_plot("a");
    j.set_active_plot("");
    assert_eq!(j.active_quest, "");
}

/// When a heading is added, the journal shall immediately append it, named, open in both lists and unnumbered, unless
/// one of its resref in any case is there, which it only renames. [AddPlotGroup 0x006F1DF0: FindGroup 0x006F13B0,
/// 0x006F1E4A, 0x006F1E88, 0x006F1EC1; PlotGroup::PlotGroup 0x006EC420]
#[test]
fn a_heading_is_added_once_and_renamed_after() {
    const GROUP: &str = "cir_plot_group";
    const OTHER: &str = "arl_plot_group";
    let mut j = Journal::default();
    let made = j.add_plot_group("Cir_Plot_Group", 101).clone();
    assert_eq!(
        (&*made.resref, made.name),
        ("Cir_Plot_Group", 101),
        "the resref as given"
    );
    assert!(made.open_in_current && made.open_in_completed);
    assert_eq!(made.priority, u16::MAX);
    j.groups[0].priority = 3;
    j.groups[0].open_in_current = false;
    j.add_plot_group(OTHER, 102);
    let found = j.add_plot_group(&GROUP.to_ascii_uppercase(), 103).clone();
    assert_eq!(
        (&*found.resref, found.name, found.priority, found.open_in_current),
        ("Cir_Plot_Group", 103, 3, false)
    );
    j.add_plot_group(GROUP, NO_STRING);
    let names: Vec<(&str, u32)> = j.groups.iter().map(|g| (&*g.resref, g.name)).collect();
    assert_eq!(names, [("Cir_Plot_Group", NO_STRING), (OTHER, 102)]);
}

/// When a quest is first filed under an unnumbered heading, the journal shall immediately give it the next number of a
/// 16-bit counter that wraps; a numbered heading keeps its number. [AssignIdIfUnset
/// 0x006EB5C0: 0x006EB5D2, ADD AX,0x1 at 0x006EB5DB; from UpdateEntry at 0x006F5200]
#[test]
fn a_heading_takes_the_next_number_when_first_filed_under() {
    let mut w = World::default();
    w.plots_mut().journal.add_plot_group("first", 101);
    w.plots_mut().journal.add_plot_group("second", 102);
    file(&mut w, child("b", "second"));
    file(&mut w, child("a", "FIRST"));
    file(&mut w, child("c", "second"));
    let numbers: Vec<u16> = w.plots().journal.groups.iter().map(|g| g.priority).collect();
    assert_eq!(
        numbers,
        [1, 0],
        "numbered in the order first filed under, the heading found in any case"
    );
    let mut j = Journal::default();
    j.add_plot_group("given", 101).priority = 5;
    j.plot_group_last_id = 9;
    j.assign_id_if_unset("given");
    assert_eq!(
        (j.groups[0].priority, j.plot_group_last_id),
        (5, 9),
        "a numbered heading"
    );
    let mut j = Journal::default();
    j.add_plot_group("wrap", 101);
    j.plot_group_last_id = u16::MAX - 1;
    j.assign_id_if_unset("wrap");
    assert_eq!(j.groups[0].priority, u16::MAX, "the counter reaches the unset value");
    j.assign_id_if_unset("wrap");
    assert_eq!(j.groups[0].priority, 0, "and wraps");
}
