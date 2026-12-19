//! A new game's plots and journal, a load, and a save: what the plot manager holds from the files, what a save writes
//! and a load puts back, the codex unlocked from the flags, and the journal replayed through its own rules.

use super::*;
use crate::test_support::{Fixture, TableRows};
use crate::world::codex::Codex;
use crate::world::plots::journal::Journal;
use crate::world::plots::manager::PlotManager;
use crate::world::plots::saves::SavedJournal;
use crate::world::plots::saves::load_plots_from_save;
use crate::world::plots::saves::read_journal_from_save;
use crate::world::plots::told::talk;
use crate::world::worldmap::NO_STRING;
use std::collections::BTreeSet;

/// A codex type of the new games below, and another the journal has no section for.
const CODEX_KIND: i32 = 5;
const CODEX_NO_SECTION: i32 = 6;
/// The heading type, and the heading "" a new game adds after the last plot.
const HEAD: i32 = 14;
const UNSORTED: (&str, u32) = ("", 0x557F7);

/// A plot of `resref` of `entry_type` named `name`, its GUID "guid_" and its resref.
fn typed(resref: &str, entry_type: i32, name: u32) -> Arc<PlotData> {
    Arc::new(PlotData {
        guid: format!("guid_{resref}"),
        resref: resref.into(),
        name,
        entry_type,
        ..Default::default()
    })
}

/// A journal whose codex has the sections of `sections`, after the plots `plots` are filed as a new game files them,
/// the types `codex` codex types.
fn filed(sections: &[i32], codex: &[i32], plots: &[Arc<PlotData>]) -> Journal {
    let mut j = Journal {
        codex: Codex::with_groups(sections.iter().copied()),
        ..Default::default()
    };
    j.file_plot_resources(plots, |t| codex.contains(&t));
    j
}

/// The headings of a journal, (resref, name), in order.
fn headings(j: &Journal) -> Vec<(&str, u32)> {
    j.groups.iter().map(|g| (g.resref.as_str(), g.name)).collect()
}

/// The articles of a journal's codex section, (resref, name), in order.
fn articles(j: &Journal, section: i32) -> Vec<(&str, u32)> {
    let section = j.codex.groups.iter().find(|g| g.id == section);
    section.map_or_default(|g| g.entries.iter().map(|e| (e.resref.as_str(), e.name)).collect())
}

/// When a new game enters the plots, the journal shall immediately give each codex plot a locked article in its type's
/// section and each plot of type 14 a heading, each of the plot's resref and name. [LoadPlotResources 0x0075DB80:
/// 0x0075E066, 0x0075E128, 0x0075E134; AddCodexEntry 0x006F4150 at 0x0075E0FB; AddPlotGroup at 0x0075E1C4;
/// IsPlotGroupType 0x0075BCA0]
#[test]
fn a_new_game_gives_codex_plots_articles_and_heading_plots_headings() {
    struct Case {
        name: &'static str,
        sections: &'static [i32],
        codex: &'static [i32],
        plots: &'static [(&'static str, i32, u32)],
        articles: &'static [(&'static str, u32)],
        headings: &'static [(&'static str, u32)],
    }
    const KIND: i32 = CODEX_KIND;
    #[rustfmt::skip]
    let cases = [
        Case { name: "a codex plot", sections: &[KIND], codex: &[KIND], plots: &[("cod_a", KIND, 77)], articles: &[("cod_a", 77)], headings: &[UNSORTED] },
        Case { name: "a type 14 plot", sections: &[KIND], codex: &[KIND], plots: &[("grp", HEAD, 88)], articles: &[], headings: &[("grp", 88), UNSORTED] },
        Case { name: "types 13, 15, 1, 3 and 12 make no heading", sections: &[KIND], codex: &[KIND], plots: &[("t13", HEAD - 1, 1), ("t15", HEAD + 1, 2), ("t1", 1, 3), ("t3", 3, 4), ("t12", 12, 5)], articles: &[], headings: &[UNSORTED] },
        Case { name: "a type 14 codex type gets both", sections: &[KIND, HEAD], codex: &[KIND, HEAD], plots: &[("both", HEAD, 5)], articles: &[("both", 5)], headings: &[("both", 5), UNSORTED] },
        Case { name: "a codex type with no section", sections: &[KIND], codex: &[KIND, CODEX_NO_SECTION], plots: &[("cod_x", CODEX_NO_SECTION, 1)], articles: &[], headings: &[UNSORTED] },
        Case { name: "a plot taken twice: two articles, one heading renamed", sections: &[KIND], codex: &[KIND], plots: &[("cod_a", KIND, 1), ("grp", HEAD, 2), ("cod_a", KIND, 3), ("grp", HEAD, 4)], articles: &[("cod_a", 1), ("cod_a", 3)], headings: &[("grp", 4), UNSORTED] },
    ];
    for case in cases {
        let plots: Vec<_> = case
            .plots
            .iter()
            .map(|&(resref, kind, name)| typed(resref, kind, name))
            .collect();
        let j = filed(case.sections, case.codex, &plots);
        let section = case.sections.last().copied().unwrap_or_default();
        assert!(
            j.codex.groups.iter().flat_map(|g| &g.entries).all(|e| e.locked),
            "{}",
            case.name
        );
        let mut got = articles(&j, section);
        got.sort();
        assert_eq!(got, case.articles, "{}", case.name);
        assert_eq!(headings(&j), case.headings, "{}", case.name);
    }
}

/// When a new game enters the plots, the journal shall immediately keep the headings in the order their plots came, add
/// the heading "" after the last, and name a heading a save brought in place. [LoadPlotResources 0x0075DB80: ListNames
/// at 0x0075DC4F, AddPlotGroup("", 0x557F7) at 0x0075E281; AddPlotGroup 0x006F1DF0]
#[test]
fn a_new_games_headings_stand_in_the_plots_order_then_the_unsorted() {
    struct Case {
        name: &'static str,
        saved: &'static [(&'static str, u16)],
        plots: &'static [(&'static str, i32, u32)],
        headings: &'static [(&'static str, u32)],
        priorities: &'static [u16],
    }
    const NONE: u16 = u16::MAX;
    #[rustfmt::skip]
    let cases = [
        Case { name: "no plots", saved: &[], plots: &[], headings: &[UNSORTED], priorities: &[NONE] },
        Case { name: "the plots' order, not the resrefs'", saved: &[], plots: &[("zz", HEAD, 1), ("aa", HEAD, 9), ("q", 1, 2), ("mm", HEAD, 5)], headings: &[("zz", 1), ("aa", 9), ("mm", 5), UNSORTED], priorities: &[NONE; 4] },
        Case { name: "a saved heading named in place", saved: &[("GRP", 3)], plots: &[("grp", HEAD, 42)], headings: &[("GRP", 42), UNSORTED], priorities: &[3, NONE] },
        Case { name: "a saved heading no plot has keeps no name", saved: &[("grp", 4), ("addin_group", 4)], plots: &[("grp", HEAD, 42)], headings: &[("grp", 42), ("addin_group", NO_STRING), UNSORTED], priorities: &[4, 4, NONE] },
    ];
    for case in cases {
        let mut j = Journal::default();
        for &(resref, priority) in case.saved {
            j.read_plot_group_from_save(resref, priority, false, true);
        }
        let plots: Vec<_> = case
            .plots
            .iter()
            .map(|&(resref, kind, name)| typed(resref, kind, name))
            .collect();
        j.file_plot_resources(&plots, |_| false);
        assert_eq!(headings(&j), case.headings, "{}", case.name);
        let priorities: Vec<u16> = j.groups.iter().map(|g| g.priority).collect();
        assert_eq!(priorities, case.priorities, "{}", case.name);
    }
}

/// When a new game has entered the plots, the codex shall immediately hold each section's articles in resref order,
/// numbered from 1. [SortCodexEntries 0x006F5750, from LoadPlotResources at 0x0075E2AF]
#[test]
fn a_new_games_codex_is_sorted_and_numbered() {
    let plots = [
        typed("cod_c", CODEX_KIND, 3),
        typed("cod_a", CODEX_KIND, 1),
        typed("cod_b", CODEX_KIND, 2),
    ];
    let j = filed(&[CODEX_KIND], &[CODEX_KIND], &plots);
    assert_eq!(articles(&j, CODEX_KIND), [("cod_a", 1), ("cod_b", 2), ("cod_c", 3)]);
    let index: Vec<i32> = j.codex.groups[0].entries.iter().map(|e| e.index).collect();
    assert_eq!(index, [1, 2, 3]);
}

/// When a new game enters a plot file whose GUID the plot manager holds already, the plot manager shall immediately
/// take it again only from the resource named for its resref with ".plo", in any case. [LoadPlotResources 0x0075DB80:
/// the find at 0x0075DE18, JZ at 0x0075DE36, the suffix 0x0075DE86, 0x0075DE9A, 0x0075DEC1]
#[test]
fn a_held_guid_is_taken_again_only_from_its_own_file() {
    struct Case {
        name: &'static str,
        held: &'static [(&'static str, &'static str)],
        resource: &'static str,
        taken: bool,
    }
    const GUID: &str = "7F0D8B7B630644D3BB8DC50023550AB7";
    #[rustfmt::skip]
    let cases = [
        Case { name: "a new GUID, from any resource", held: &[], resource: "other_name.plo", taken: true },
        Case { name: "a held GUID from its own file", held: &[(GUID, "x")], resource: "plt_a.plo", taken: true },
        Case { name: "a held GUID from its own file in capitals", held: &[(GUID, "x")], resource: "PLT_A.PLO", taken: true },
        Case { name: "a held GUID from another file", held: &[(GUID, "x")], resource: "plt_b.plo", taken: false },
        Case { name: "a held GUID from its resref without .plo", held: &[(GUID, "x")], resource: "plt_a", taken: false },
        Case { name: "a held GUID from a longer name", held: &[(GUID, "x")], resource: "plt_a.plo.bak", taken: false },
        Case { name: "the same resref under another GUID", held: &[("OTHER", "plt_a")], resource: "elsewhere.plo", taken: true },
        Case { name: "a held GUID beside another of its resref", held: &[("OTHER", "plt_a"), (GUID, "plt_a")], resource: "elsewhere.plo", taken: false },
    ];
    let file = |resource: String, guid: &str, resref: &str| PlotFile {
        resource,
        plot: Arc::new(PlotData {
            guid: guid.into(),
            resref: resref.into(),
            ..PlotData::default()
        }),
    };
    for case in cases {
        let mut manager = PlotManager::default();
        manager.load_plot_resources(case.held.iter().map(|&(g, r)| file(format!("{r}.plo"), g, r)));
        let taken = manager.load_plot_resources([file(case.resource.to_owned(), GUID, "plt_a")]);
        assert_eq!(!taken.is_empty(), case.taken, "{}", case.name);
    }
}

/// When a new game enters the plots, the plot manager shall immediately hold every plot of the files with the four
/// words its file gives, and a save written then shall list every one. [LoadPlotResources 0x0075DB80:
/// 0x0075E005..0x0075E015; WriteToSave 0x0075CE00]
#[test]
fn a_new_game_holds_every_plot_at_its_files_words() {
    let (w, _) = game();
    let written = w.plots().manager.write_to_save();
    let files: BTreeSet<_> = plots().into_iter().map(|p| (p.guid, p.stored)).collect();
    assert_eq!(written.len(), files.len());
    assert_eq!(written.into_iter().collect::<BTreeSet<_>>(), files);
    assert_eq!(flag_words(&w, PLAIN), Some([1, 0, 0, 0]));
    assert_eq!(flag_words(&w, QUEST), Some([0; 4]));
}

/// When a save's plots are loaded, the plot manager shall immediately give each saved GUID, exactly, its last saved
/// words, a GUID it lacks as a save-only plot, the rest kept at their files' words.
/// [PlotManager::Load 0x0075E300: 0x0075E413..0x0075E530]
#[test]
fn a_load_puts_each_saved_guids_words_back() {
    let (mut w, mut scripts) = game();
    let saved = [
        (QUEST.to_owned(), [1, 2, 3, 4]),
        ("FROM_AN_ADD_IN".to_owned(), [7, 0, 0, 0]),
        (QUEST.to_owned(), [9, 8, 7, 6]),
        (CODEX.to_ascii_lowercase(), [5, 0, 0, 0]),
    ];
    load_plots_from_save(&mut plot_game(&mut w, Some(&mut scripts)).game, &saved, &[]);
    assert_eq!(
        flag_words(&w, QUEST),
        Some([9, 8, 7, 6]),
        "the last of a GUID saved twice"
    );
    assert_eq!(flag_words(&w, "FROM_AN_ADD_IN"), Some([7, 0, 0, 0]), "a save-only plot");
    assert_eq!(
        flag_words(&w, PLAIN),
        Some([1, 0, 0, 0]),
        "a plot the save lacks keeps its file's words"
    );
    assert_eq!(
        flag_words(&w, CODEX),
        Some([0; 4]),
        "a GUID in another case is another plot"
    );
    let written: Vec<String> = w
        .plots()
        .manager
        .write_to_save()
        .into_iter()
        .map(|(guid, _)| guid)
        .collect();
    assert_eq!(written.iter().filter(|g| *g == QUEST).count(), 1);
    assert_eq!(written.len(), plots().len() + 2);
}

/// The codex section and table of [`a_load_unlocks_each_codex_article_from_its_set_flags`]: one section of
/// [`CODEX_KIND`], an article for each resref.
fn codex_world(resrefs: &[&str]) -> World {
    let mut w = World::default();
    w.plots_mut().journal.codex = Codex::with_groups([CODEX_KIND]);
    for r in resrefs {
        w.plots_mut().journal.codex.add_codex_entry(CODEX_KIND, r, 1);
    }
    w
}

/// `plots` entered as their files, then a save's words and unread list loaded, [`CODEX_KIND`] the one codex type.
fn load_codex(w: &mut World, plots: Vec<PlotData>, saved: &[(&str, [u32; 4])], unread: &[&str]) {
    crate::test_support::enter_plots(w, plots);
    let saved: Vec<(String, [u32; 4])> = saved.iter().map(|&(guid, words)| (guid.to_owned(), words)).collect();
    let unread: Vec<String> = unread.iter().map(|r| (*r).to_owned()).collect();
    let data = Fixture::default().tables(TableRows::default().int(PLOT_TYPES, "IsCodex", CODEX_KIND, 1));
    load_plots_from_save(&mut functions(w, &data, None).game, &saved, &unread);
}

/// A codex plot of `guid` and `resref` defining flags (id, journal text).
fn codex_plot(guid: &str, resref: &str, entry_type: i32, flags: &[(i32, u32)]) -> PlotData {
    let flags = flags
        .iter()
        .map(|&(id, journal)| PlotFlagData {
            journal,
            ..bare_flag(id)
        })
        .collect();
    PlotData {
        entry_type,
        ..quest_plot(guid, resref, 1, flags)
    }
}

/// A load replays each stored flag, unlocking the entry, and leaves Updated exactly on the saved-unread ones;
/// reading one entry clears just it and refreshes the group (PlotManager::Load 0x0075E300, MarkCodexAsRead
/// 0x006EEA50, MarkAll 0x006ED620).
#[test]
fn a_load_restores_what_was_unread_and_reading_clears_it() {
    let mut world = codex_world(&["cod_a", "cod_b", "cod_c"]);
    load_codex(
        &mut world,
        vec![
            codex_plot("A", "cod_a", CODEX_KIND, &[(0, 10), (3, 11)]),
            codex_plot("B", "cod_b", CODEX_KIND, &[(0, 12)]),
        ],
        &[("A", [9, 0, 0, 0]), ("B", [1, 0, 0, 0])],
        &["cod_a"],
    );
    let c = &mut world.plots_mut().journal.codex;
    assert!(!c.groups[0].entries[0].locked && c.groups[0].entries[2].locked);
    assert_eq!(c.get_unread_codex_entry_names(), ["cod_a"]);
    assert_eq!(c.groups[0].entries[0].descriptions, [10, u32::MAX, u32::MAX, 11]);
    c.handle_message_mark_codex_as_read_message("cod_a");
    assert!(c.get_unread_codex_entry_names().is_empty() && !c.updated && !c.groups[0].updated);
    c.set_entry_description("cod_b", 1, 5, true);
    c.handle_mark_all_codex_as_read_message();
    assert!(c.get_unread_codex_entry_names().is_empty() && !c.updated);
}

/// When a save's plots are loaded, the codex shall immediately unlock each codex plot's article from its set stored
/// flags alone, each flag's text at its index, a flag with no text unlocking with none. [PlotManager::Load 0x0075E300:
/// the loop 0x0075E730..0x0075E7B1, 0x0075E6D3, 0x0075E73E, 0x0075E78F; GetFlagJournalText 0x0075C720]
#[test]
fn a_load_unlocks_each_codex_article_from_its_set_flags() {
    struct Case {
        name: &'static str,
        entry_type: i32,
        flags: &'static [(i32, u32)],
        file: [u32; 4],
        saved: Option<[u32; 4]>,
        locked: bool,
        descriptions: &'static [u32],
    }
    const NO: u32 = u32::MAX;
    #[rustfmt::skip]
    let cases = [
        Case { name: "each set flag's text at its index", entry_type: CODEX_KIND, flags: &[(0, 10), (2, 12)], file: [0; 4], saved: Some([0b101, 0, 0, 0]), locked: false, descriptions: &[10, NO, 12] },
        Case { name: "a set flag the plot does not list unlocks with no text", entry_type: CODEX_KIND, flags: &[(0, 10)], file: [0; 4], saved: Some([0b1000, 0, 0, 0]), locked: false, descriptions: &[NO; 4] },
        Case { name: "no flag set leaves it locked", entry_type: CODEX_KIND, flags: &[(0, 10), (1, 11)], file: [0; 4], saved: Some([0; 4]), locked: true, descriptions: &[] },
        Case { name: "a plot not of a codex type", entry_type: 1, flags: &[(0, 10)], file: [0; 4], saved: Some([1, 0, 0, 0]), locked: true, descriptions: &[] },
        Case { name: "a plot the save lacks: its file's flags", entry_type: CODEX_KIND, flags: &[(0, 10), (1, 11)], file: [0b10, 0, 0, 0], saved: None, locked: false, descriptions: &[NO, 11] },
        Case { name: "the save's words over the file's", entry_type: CODEX_KIND, flags: &[(0, 20), (1, 21)], file: [0b10, 0, 0, 0], saved: Some([0b01, 0, 0, 0]), locked: false, descriptions: &[20] },
    ];
    for case in cases {
        let mut w = codex_world(&["cod_a"]);
        let plot = PlotData {
            stored: case.file,
            ..codex_plot("A", "cod_a", case.entry_type, case.flags)
        };
        let saved: Vec<(&str, [u32; 4])> = case.saved.map(|s| ("A", s)).into_iter().collect();
        load_codex(&mut w, vec![plot], &saved, &[]);
        let a = article(&w, "cod_a");
        assert_eq!(
            (a.locked, a.descriptions.as_slice()),
            (case.locked, case.descriptions),
            "{}",
            case.name
        );
    }
    let mut w = codex_world(&["cod_a"]);
    let last = codex_plot("A", "cod_a", CODEX_KIND, &[(127, 99)]);
    load_codex(&mut w, vec![last], &[("A", [0, 0, 0, 1 << 31])], &[]);
    let a = article(&w, "cod_a");
    assert_eq!(
        (a.descriptions.len(), a.descriptions[127]),
        (128, 99),
        "flag 127, the last stored"
    );
}

/// When a save's plots are loaded, the codex shall immediately mark unread exactly the articles the save's unread list
/// names, its resref exactly, and raise no alert and queue no event. [PlotManager::Load 0x0075E300:
/// StringList::Contains at 0x0075E76A, notify and banner pushed false at 0x0075E76F and 0x0075E778]
#[test]
fn a_load_marks_unread_only_what_the_save_names_and_tells_nothing() {
    let mut w = codex_world(&["cod_a", "cod_b", "cod_c"]);
    let plots =
        ["a", "b", "c"].map(|r| codex_plot(&r.to_ascii_uppercase(), &format!("cod_{r}"), CODEX_KIND, &[(0, 10)]));
    load_codex(
        &mut w,
        plots.into(),
        &[("A", [1, 0, 0, 0]), ("B", [1, 0, 0, 0]), ("C", [1, 0, 0, 0])],
        &["cod_a", "COD_C"],
    );
    let marks = ["cod_a", "cod_b", "cod_c"].map(|r| (article(&w, r).locked, article(&w, r).updated));
    assert_eq!(marks, [(false, true), (false, false), (false, false)]);
    assert_eq!(w.plots().journal.codex.get_unread_codex_entry_names(), ["cod_a"]);
    assert!(w.plots().journal.codex.updated && w.plots().journal.codex.groups[0].updated);
    assert!(w.told::<crate::world::codex::CodexUpdate>().is_empty());
    assert!(queued(&w, 100).is_empty());
}

/// A saved entry with every field set.
fn full(resref: &str, parent: &str, updated: bool) -> JournalEntry {
    JournalEntry {
        resref: resref.into(),
        parent: parent.into(),
        group: "grp".into(),
        completed: true,
        title: Some(5),
        text: Some(6),
        title_string: String::new(),
        text_string: String::new(),
        updated,
        area: "area".into(),
        offer_id: "offer".into(),
    }
}

/// Replay with the talk table present so different quests need distinct title IDs
/// (FindEntryIndexByName 0x006EB9B0, LocString::operator== 0x004D1F00).
fn read_journal(w: &mut World, lists: [Vec<JournalEntry>; 3], story_text: u32, active_quest: &str) {
    let [in_progress, completed, orphans] = lists;
    let saved = SavedJournal {
        in_progress,
        completed,
        orphans,
        story_text,
        active_quest: active_quest.to_owned(),
        ..Default::default()
    };
    read_journal_from_save(&mut functions(w, &Install, None).game, saved);
}

/// When a save's journal is read, the journal shall in this order: file each quest in progress as saved, file then
/// complete each completed one with no event, add each waiting part by six fields. [ReadFromSave
/// 0x006F7290: UpdateEntry at 0x006F77BA, Updated 1 at 0x006F7B16, CompletePlot at 0x006F7B2B, AddEntry at 0x006F7DB0]
#[test]
fn a_saves_journal_is_replayed_through_the_journals_rules() {
    struct Case {
        name: &'static str,
        lists: [Vec<JournalEntry>; 3],
        after: [Vec<JournalEntry>; 3],
    }
    let bare = JournalEntry {
        resref: "q".into(),
        title: Some(5),
        text: Some(6),
        ..Default::default()
    };
    let part = |updated| JournalEntry {
        title: Some(7),
        ..full("part", "q", updated)
    };
    let waits = |e: JournalEntry| JournalEntry {
        completed: false,
        updated: false,
        group: String::new(),
        ..e
    };
    let cases = [
        Case {
            name: "a quest in progress as saved, Updated not forced",
            lists: [vec![full("q", "", false)], vec![], vec![]],
            after: [vec![full("q", "", false)], vec![], vec![]],
        },
        Case {
            name: "absent fields filed as their defaults",
            lists: [vec![bare.clone()], vec![], vec![]],
            after: [vec![bare], vec![], vec![]],
        },
        Case {
            name: "a completed quest takes its listed part with it",
            lists: [vec![part(true)], vec![full("q", "", false)], vec![]],
            after: [vec![], vec![part(false), full("q", "", false)], vec![]],
        },
        Case {
            name: "a completed part read before its parent moves with it",
            lists: [vec![], vec![part(false), full("q", "", false)], vec![]],
            after: [vec![], vec![part(false), full("q", "", false)], vec![]],
        },
        Case {
            name: "a waiting part keeps resref, name, text, parent, area and offer",
            lists: [vec![], vec![], vec![full("part", "missing", true)]],
            after: [vec![], vec![], vec![waits(full("part", "missing", true))]],
        },
        Case {
            name: "the waiting parts after the quests: not swept",
            lists: [vec![full("q", "", false)], vec![], vec![full("part", "q", false)]],
            after: [
                vec![full("q", "", false)],
                vec![],
                vec![waits(full("part", "q", false))],
            ],
        },
    ];
    for case in cases {
        let mut w = World::default();
        read_journal(&mut w, case.lists, u32::MAX, "");
        let after = [
            w.plots().journal.in_progress.clone(),
            w.plots().journal.completed.clone(),
            w.plots().journal.orphans.clone(),
        ];
        assert_eq!(after, case.after, "{}", case.name);
        assert!(completions(&w).is_empty(), "{}: no event", case.name);
    }
}

/// When a save's journal is read, the journal shall make the saved active quest active last, over the first quest
/// filed, none for "" or a quest not listed, and restore the story text.
/// [ReadFromSave 0x006F7290, SetActivePlot at 0x006F81F5, story text at 0x006F8211]
#[test]
fn a_save_restores_the_active_quest_and_story_text() {
    let first = full("a", "", false);
    let second = JournalEntry {
        title: Some(7),
        ..full("b", "", false)
    };
    for (quests, active, expected, story) in [
        (vec![first.clone(), second.clone()], "b", "b", 101),
        (vec![first.clone(), second.clone()], "", "", 102),
        (vec![first, second], "not_listed", "", u32::MAX),
        (vec![], "", "", 345_678),
    ] {
        let mut w = World::default();
        read_journal(&mut w, [quests, vec![], vec![]], story, active);
        let journal = &w.plots().journal;
        assert_eq!(
            (journal.active_quest.as_str(), journal.story_text),
            (expected, story),
            "{active:?}"
        );
    }
}

/// When a save's journal is read, each quest's name and text and the story text shall keep the string of their own
/// beside the string id, in each of the three lists. [ReadFromSave 0x006F7290: each `LocString` read whole by
/// GetTlkString, the story text at 0x006F8211]
#[test]
fn a_save_restores_the_own_strings_of_the_journals_texts() {
    let own = |resref: &str, parent: &str| JournalEntry {
        resref: resref.into(),
        parent: parent.into(),
        title_string: format!("{resref} name"),
        text: Some(6),
        text_string: format!("{resref} text"),
        ..Default::default()
    };
    let mut w = World::default();
    let saved = SavedJournal {
        in_progress: vec![own("a", "")],
        completed: vec![own("c", "")],
        orphans: vec![own("part", "not_listed")],
        story_text: 101,
        story_text_string: "own story".into(),
        ..Default::default()
    };
    read_journal_from_save(&mut functions(&mut w, &Install, None).game, saved);
    let journal = &w.plots().journal;
    for (list, resref) in [
        (&journal.in_progress, "a"),
        (&journal.completed, "c"),
        (&journal.orphans, "part"),
    ] {
        let strings: Vec<_> = list
            .iter()
            .map(|e| (e.resref.as_str(), e.title_string.clone(), e.text, e.text_string.clone()))
            .collect();
        assert_eq!(
            strings,
            [(resref, format!("{resref} name"), Some(6), format!("{resref} text"))]
        );
    }
    assert_eq!(
        (journal.story_text, journal.story_text_string.as_str()),
        (101, "own story")
    );
}

/// When a save's headings are read, the journal shall immediately raise the heading counter to the highest saved
/// number, so a heading first filed under after the load takes the next. [ReadFromSave 0x006F7290 at 0x006F7486;
/// AssignIdIfUnset 0x006EB5C0]
#[test]
fn a_saves_headings_raise_the_heading_counter() {
    let mut w = World::default();
    w.plots_mut().journal.read_plot_group_from_save("high", 7, false, true);
    w.plots_mut().journal.read_plot_group_from_save("low", 3, true, false);
    w.plots_mut()
        .journal
        .read_plot_group_from_save("unset", u16::MAX, true, true);
    assert_eq!(w.plots().journal.plot_group_last_id, 7);
    w.plots_mut().journal.add_plot_group("new_group", 1);
    w.plots_mut()
        .journal
        .update_entry(child("new_quest", "new_group"), &talk(&Install));
    let new = w
        .plots()
        .journal
        .groups
        .iter()
        .find(|g| g.resref == "new_group")
        .unwrap();
    assert_eq!(new.priority, 8);
}

/// When the journal is saved, the journal shall immediately write its three lists whole and in order, each entry's own
/// fields, Updated and the offer for PlotList only. [WriteToSave 0x006ED770: 0x006ED905,
/// 0x006ED991, the loops 0x006ED9FE..0x006EDB26 and 0x006EDBB4..0x006EDCE0]
#[test]
fn a_save_writes_the_three_lists_updated_and_the_offer_for_plotlist_only() {
    let written_entry = |resref: &str| full(resref, "parent", true);
    let j = Journal {
        in_progress: vec![
            written_entry("a1"),
            JournalEntry {
                updated: false,
                ..written_entry("a2")
            },
        ],
        completed: vec![written_entry("c1"), written_entry("c2")],
        orphans: vec![written_entry("b1"), written_entry("b2")],
        ..Default::default()
    };
    let written = j.write_to_save();
    let lists: Vec<Vec<(&str, Option<bool>, Option<&str>)>> = written
        .iter()
        .map(|list| {
            list.iter()
                .map(|w| (w.entry.resref.as_str(), w.updated, w.offer_id))
                .collect()
        })
        .collect();
    #[rustfmt::skip]
    assert_eq!(lists, [
        vec![("a1", Some(true), Some("offer")), ("a2", Some(false), Some("offer"))],
        vec![("c1", None, None), ("c2", None, None)],
        vec![("b1", None, None), ("b2", None, None)],
    ]);
    let entries: Vec<&JournalEntry> = written.iter().flatten().map(|w| w.entry).collect();
    let all: Vec<&JournalEntry> = j.in_progress.iter().chain(&j.completed).chain(&j.orphans).collect();
    assert_eq!(entries, all, "each entry's own fields");
}

/// After saving and reloading a completed quest whose parts moved with it into `completed`, both the parent quest
/// and its parts remain in `completed` in order with `updated` cleared and none returned to `in_progress`. Pins an
/// improvement over the exe: `ReadFromSave` 0x006F7290 replays each through `CompletePlot` 0x006F5380, which only marks
/// a part (0x006F541B), so the game's reload puts the parts back among the quests in progress.
#[test]
fn a_completed_quest_and_its_parts_round_trip_in_completed() {
    let (mut w, _) = game();
    set(&mut w, QUEST, 0, true);
    set(&mut w, PART, 0, true);
    set(&mut w, QUEST, 1, true);
    let completed = w.plots().journal.completed.clone();
    assert_eq!(done(&w), vec!["quest", "part"]);
    assert!(listed(&w).is_empty());

    read_journal(&mut w, [vec![], completed.clone(), vec![]], u32::MAX, "");
    assert_eq!((done(&w), listed(&w)), (vec!["quest", "part"], Vec::<&str>::new()));
    assert_eq!(w.plots().journal.completed, completed);

    // Multi-level hierarchy, child-before-parent ordering, and a completed part whose parent is absent
    // all stay in `completed` with `updated` cleared and never split back into `in_progress`.
    let mut w = World::default();
    // Each its own title: with the talk table an entry is found by its name (0x006EB9B0).
    let titled = |resref, parent, title| JournalEntry {
        title: Some(title),
        ..full(resref, parent, false)
    };
    let nested = vec![
        titled("root", "", 10),
        JournalEntry {
            completed: false,
            ..titled("child", "root", 20)
        },
        titled("grandchild", "child", 30),
        titled("early_part", "later_root", 40),
        titled("later_root", "", 50),
        titled("detached_part", "removed_parent", 60),
    ];
    read_journal(&mut w, [vec![], nested, vec![]], u32::MAX, "");
    assert!(listed(&w).is_empty());
    assert_eq!(
        done(&w),
        vec![
            "root",
            "child",
            "grandchild",
            "early_part",
            "later_root",
            "detached_part"
        ]
    );
    assert!(w.plots().journal.completed.iter().all(|e| !e.updated));
    assert!(
        !w.plots().journal.completed[1].completed,
        "preserves child's completed flag"
    );
}

#[test]
fn completed_parts_keep_their_titles_and_flags_without_reopening_the_quest() {
    // Improvement over the exe (0x006F7290): replaying a part after its root can put it back in progress.
    let mut world = World::default();
    let rows = vec![
        full("root", "", false),
        JournalEntry {
            title: Some(7),
            completed: false,
            ..full("child", "root", false)
        },
        JournalEntry {
            title: Some(8),
            ..full("part", "absent", false)
        },
    ];
    read_journal(&mut world, [vec![], rows, vec![]], u32::MAX, "");
    let journal = &world.plots().journal;
    assert!(journal.in_progress.is_empty());
    assert_eq!(done(&world), ["root", "child", "part"]);
    assert_eq!(journal.completed[1].title, Some(7));
    assert!(!journal.completed[1].completed);
    assert_eq!(journal.completed[2].title, Some(8));
    assert!(journal.completed[2].completed);
}
