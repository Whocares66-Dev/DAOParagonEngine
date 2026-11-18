//! The plots' rules asked one by one: the plot manager's find and load, a flag's read and set and the plot script's
//! event, what a set tells the journal, the codex and the tutorials, the journal's quest lists, its load from a save, and
//! the root walk. What a script, a player or a save observes of them as a whole is contract_tests.rs'.

use std::sync::Arc;

use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::plots::flags::{GET_PLOT, SET_PLOT};
use crate::world::plots::journal::{Journal, JournalEntry};
use crate::world::plots::plot::{FIRST_DEFINED, PLOT_GROUP_TYPE, PLOT_TYPES, PlotData, PlotFlagData};

/// The journal read from a save of these lists, story text and active quest (`Functions::read_journal_from_save`).
fn read_from_save(
    f: &mut Functions<'_>,
    in_progress: Vec<JournalEntry>,
    completed: Vec<JournalEntry>,
    orphans: Vec<JournalEntry>,
    story_text: u32,
    active_quest: &str,
) {
    f.read_journal_from_save(crate::world::plots::saves::SavedJournal {
        in_progress,
        completed,
        orphans,
        story_text,
        active_quest: active_quest.to_owned(),
        ..Default::default()
    });
}

/// The plots a fixture finds by these keys entered into the world, each once and only where the plot manager lacks it, so a
/// test that binds its fixture again keeps the flags it set.
fn enter_known(world: &mut crate::world::World, find: fn(&str) -> Option<Arc<PlotData>>, keys: &[&str]) {
    let mut plots: Vec<PlotData> = Vec::new();
    for key in keys {
        if let Some(plot) = find(key)
            && world.plots.plot(&plot.guid).is_none()
            && !plots.iter().any(|p| p.guid == plot.guid)
        {
            plots.push((*plot).clone());
        }
    }
    crate::test_support::enter_plots(world, plots);
}

/// A flag read and set, the plot script, and what a set tells the journal.
mod set_and_read {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        GET_CURRENT_EVENT, GET_EVENT_INTEGER, GET_EVENT_OBJECT, GET_EVENT_STRING, GET_EVENT_TYPE, GET_PARTY_PLOT_FLAG,
        GET_PLOT_ENTRY_NAME, GET_PLOT_FLAG_NAME, GET_PLOT_FLAG_REWARD_ID, GET_PLOT_GUID, GET_PLOT_RES_REF,
        INT_TO_STRING, PRINT_OBJECT, PRINT_STRING, SET_PARTY_PLOT_FLAG,
    };
    use crate::scripting::events::Scripts;
    use crate::scripting::machine::{Op, Pair, Script};
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::World;
    use crate::world::plots::journal::JournalEntry;
    use crate::world::plots::plot::PlotData;
    use crate::world::plots::plot::PlotFlagData;
    use crate::world::state::object::ObjectType;
    use std::collections::HashMap;
    use std::sync::Arc;

    const GUID: &str = "7F0D8B7B630644D3BB8DC50023550AB7";

    /// `ScriptBackend::ForScript_GetPlotGUID` (0x0075CB30): the plot manager's table walked in its order, each plot's
    /// field 3 (its resref) compared exactly with the argument, the first match's GUID answered.
    mod guid_by_resref {
        use super::*;

        /// A plot manager over these (GUID, resref) plots, entered in this order.
        fn manager(plots: &[(&str, &str)]) -> World {
            let mut world = World::default();
            crate::test_support::enter_plots(
                &mut world,
                plots.iter().map(|&(guid, resref)| PlotData {
                    guid: guid.into(),
                    resref: resref.into(),
                    ..PlotData::default()
                }),
            );
            world
        }

        /// The GUID ForScript_GetPlotGUID answers for `resref` over `manager`.
        fn guid_of(manager: &World, resref: &str) -> Option<String> {
            manager.plots.guid_by_resref(resref).map(str::to_owned)
        }

        /// 0x0075CC2A then 0x0075CCAF/0x0075CCC5: the plot whose resref is the argument answers true with its GUID.
        #[test]
        fn a_plots_resref_answers_its_guid() {
            let manager = manager(&[("AAAA", "plt_one"), ("BBBB", "plt_two")]);
            assert_eq!(guid_of(&manager, "plt_two").as_deref(), Some("BBBB"));
            assert_eq!(guid_of(&manager, "plt_one").as_deref(), Some("AAAA"));
        }

        /// `std::operator==` (0x004C0DE0, at 0x0075CC2A) is exact: the resref in another case finds nothing.
        #[test]
        fn the_resref_is_compared_case_and_all() {
            let manager = manager(&[("AAAA", "plt_one")]);
            assert_eq!(guid_of(&manager, "PLT_ONE"), None);
            assert_eq!(guid_of(&manager, "Plt_One"), None);
        }

        /// Only field 3 is compared (0x0075CBF4 `PUSH 0x3`), never the map's key: a plot's GUID finds nothing.
        #[test]
        fn a_guid_is_not_a_resref() {
            let manager = manager(&[("AAAA", "plt_one")]);
            assert_eq!(guid_of(&manager, "AAAA"), None);
        }

        /// 0x0075CB61 (no plots) and 0x0075CC7C (none matched): false.
        #[test]
        fn no_such_plot_or_no_plots_answers_none() {
            assert_eq!(guid_of(&manager(&[]), "plt_one"), None);
            let manager = manager(&[("AAAA", "plt_one")]);
            assert_eq!(guid_of(&manager, "plt_on"), None);
            assert_eq!(guid_of(&manager, "plt_one.plo"), None);
            assert_eq!(guid_of(&manager, ""), None);
        }

        /// The walk returns at the first match (0x0075CC68 to the next node): of two plots of one resref, the one first in
        /// the table (the exe's hash map order; here the order the files were entered, manager.rs says why).
        #[test]
        fn the_first_plot_in_the_tables_order_wins() {
            let manager = manager(&[("CCCC", "plt_same"), ("BBBB", "plt_same"), ("DDDD", "plt_other")]);
            assert_eq!(guid_of(&manager, "plt_same").as_deref(), Some("CCCC"));
        }
    }

    /// `PlotManager::Load` (0x0075E300): the save's stored words back by GUID, then each codex plot's set stored flags
    /// replayed into its entry.
    mod plot_manager_load {
        use super::*;
        use crate::world::codex::Codex;

        const CODEX: i32 = 4;
        const QUEST: i32 = 1;

        /// A plot of `entry_type` whose resref is `resref`, its GUID `guid`, defining flags (id, journal text).
        fn plot(guid: &str, resref: &str, entry_type: i32, flags: &[(i32, u32)]) -> Arc<PlotData> {
            Arc::new(PlotData {
                guid: guid.into(),
                resref: resref.into(),
                entry_type,
                flags: flags
                    .iter()
                    .map(|&(id, journal)| PlotFlagData {
                        id,
                        journal,
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            })
        }

        /// A world whose codex has group CODEX holding an entry for each resref.
        fn world(resrefs: &[&str]) -> World {
            let mut w = World::default();
            w.journal.codex = Codex::with_groups([CODEX]);
            for r in resrefs {
                w.journal.codex.add_codex_entry(CODEX, r, 1);
            }
            w
        }

        /// The plots entered as their files, then a save's words and unread list loaded
        /// (`Functions::load_plots_from_save`), CODEX the one codex type.
        fn load(w: &mut World, plots: &[&Arc<PlotData>], saved: &[(&str, [u32; 4])], unread: &[String]) {
            w.plots
                .load_plot_resources(plots.iter().map(|&plot| crate::world::plots::plot::PlotFile {
                    resource: format!("{}.plo", plot.resref),
                    plot: Arc::clone(plot),
                }));
            let saved: Vec<(String, [u32; 4])> = saved.iter().map(|&(guid, words)| (guid.to_owned(), words)).collect();
            let data = crate::test_support::TableRows::default().int(
                crate::world::plots::plot::PLOT_TYPES,
                "IsCodex",
                CODEX,
                1,
            );
            let mut f = crate::scripting::delivery::functions(w);
            f.game.tables = Some(&data);
            f.load_plots_from_save(&saved, unread);
        }

        fn entry<'a>(w: &'a World, resref: &str) -> &'a crate::world::codex::CodexEntry {
            w.journal.codex.groups[0]
                .entries
                .iter()
                .find(|e| e.resref == resref)
                .unwrap()
        }

        /// 0x0075E413 to 0x0075E530: each saved plot's four words go back under its GUID; a plot already held has its words
        /// replaced, not a second entry.
        #[test]
        fn restores_each_saved_plots_words_by_guid() {
            let mut w = World::default();
            w.plots.load(&[
                ("AB".to_owned(), [1, 2, 3, 4]),
                ("CD".to_owned(), [5, 0, 0, 0]),
                ("AB".to_owned(), [9, 8, 7, 6]),
            ]);
            assert_eq!(w.plots.find("AB").unwrap().flags().0, [9, 8, 7, 6]);
            assert_eq!(w.plots.find("CD").unwrap().flags().0, [5, 0, 0, 0]);
            assert!(w.plots.find("ab").is_none());
            assert_eq!(w.plots.write_to_save().len(), 2);
        }

        /// The loop 0x0075E730 to 0x0075E7B1: every set stored flag is replayed with its journal text at its index, unlocking
        /// the entry; flag 127, the last stored one, too.
        #[test]
        fn replays_each_set_stored_flag_with_its_text() {
            let mut w = world(&["cod_a"]);
            let p = plot(GUID, "cod_a", CODEX, &[(0, 10), (2, 12), (127, 99)]);
            load(&mut w, &[&p], &[(GUID, [0b101, 0, 0, 1 << 31])], &[]);
            let e = entry(&w, "cod_a");
            assert!(!e.locked);
            assert_eq!(e.descriptions.len(), FIRST_DEFINED as usize);
            assert_eq!(&e.descriptions[..3], [10, u32::MAX, 12]);
            assert_eq!(e.descriptions[127], 99);
        }

        /// GetFlagJournalText (0x0075C720) gives an empty LocString for a flag the plot does not define, and
        /// UpdateCodexEntry is called with it all the same (0x0075E78F): that flag alone unlocks the entry.
        #[test]
        fn replays_an_undefined_set_flag_without_text() {
            let mut w = world(&["cod_a"]);
            let p = plot(GUID, "cod_a", CODEX, &[(0, 10)]);
            load(&mut w, &[&p], &[(GUID, [0b1000, 0, 0, 0])], &[]);
            let e = entry(&w, "cod_a");
            assert!(!e.locked);
            assert_eq!(e.descriptions, [u32::MAX; 4]);
        }

        /// GetStoredFlag false (`JZ 0x0075e7a8` at 0x0075E73E): a flag not set is not replayed, defined or not; with none set
        /// the entry stays locked.
        #[test]
        fn replays_no_flag_that_is_not_set() {
            let mut w = world(&["cod_a"]);
            let p = plot(GUID, "cod_a", CODEX, &[(0, 10), (1, 11)]);
            load(&mut w, &[&p], &[(GUID, [0, 0, 0, 0])], &[]);
            let e = entry(&w, "cod_a");
            assert!(e.locked);
            assert!(e.descriptions.is_empty());
        }

        /// StringList::Contains (CALL 0x0075E76A): Updated exactly where the unread list names the resref, exactly; another
        /// entry is unlocked but not Updated.
        #[test]
        fn marks_updated_only_the_listed_entries() {
            let mut w = world(&["cod_a", "cod_b", "cod_c"]);
            let a = plot("A", "cod_a", CODEX, &[(0, 10)]);
            let b = plot("B", "cod_b", CODEX, &[(0, 11)]);
            let c = plot("C", "cod_c", CODEX, &[(0, 12)]);
            let unread = ["cod_a".to_owned(), "COD_C".to_owned()];
            load(
                &mut w,
                &[&a, &b, &c],
                &[("A", [1, 0, 0, 0]), ("B", [1, 0, 0, 0]), ("C", [1, 0, 0, 0])],
                &unread,
            );
            assert!(entry(&w, "cod_a").updated);
            assert!(!entry(&w, "cod_b").updated && !entry(&w, "cod_b").locked);
            assert!(!entry(&w, "cod_c").updated && !entry(&w, "cod_c").locked);
            assert_eq!(w.journal.codex.get_unread_codex_entry_names(), ["cod_a"]);
            assert!(w.journal.codex.updated && w.journal.codex.groups[0].updated);
        }

        /// Notify and uber pushed false (PUSH EBX at 0x0075E76F and 0x0075E778): the replay asks for no alert.
        #[test]
        fn raises_no_alert() {
            let mut w = world(&["cod_a"]);
            let p = plot(GUID, "cod_a", CODEX, &[(0, 10)]);
            load(&mut w, &[&p], &[(GUID, [1, 0, 0, 0])], &["cod_a".to_owned()]);
            assert!(w.journal.codex.pending.is_empty());
        }

        /// IsCodexType false (`JZ 0x0075e7cb` at 0x0075E6D3): a plot not of a codex type has nothing replayed, even into an
        /// entry of its resref.
        #[test]
        fn skips_a_plot_not_of_a_codex_type() {
            let mut w = world(&["cod_a"]);
            let p = plot(GUID, "cod_a", QUEST, &[(0, 10)]);
            load(&mut w, &[&p], &[(GUID, [1, 0, 0, 0])], &[]);
            assert!(entry(&w, "cod_a").locked);
        }

        /// A plot's map entry the save does not name keeps the flags its file gave it (LoadPlotResources 0x0075DB80), and
        /// those are replayed; a saved plot's words replace its file's.
        #[test]
        fn replays_the_file_words_of_a_plot_the_save_does_not_name() {
            let mut w = world(&["cod_a", "cod_b"]);
            let a = Arc::new(PlotData {
                stored: [0b10, 0, 0, 0],
                ..(*plot("A", "cod_a", CODEX, &[(0, 10), (1, 11)])).clone()
            });
            let b = Arc::new(PlotData {
                stored: [0b10, 0, 0, 0],
                ..(*plot("B", "cod_b", CODEX, &[(0, 20), (1, 21)])).clone()
            });
            load(&mut w, &[&a, &b], &[("B", [0b01, 0, 0, 0])], &[]);
            assert_eq!(entry(&w, "cod_a").descriptions, [u32::MAX, 11]);
            assert_eq!(entry(&w, "cod_b").descriptions, [20]);
        }
    }

    /// `PlotManager::FindPlot` (0x0075E850) over a manager keyed by GUID as the files spell it.
    mod find {
        use super::*;

        /// A manager of the plots (GUID, resref), each keyed by its GUID.
        fn manager(plots: &[(&str, &str)]) -> crate::world::plots::manager::PlotManager {
            let mut world = World::default();
            crate::test_support::enter_plots(
                &mut world,
                plots.iter().map(|&(guid, resref)| PlotData {
                    guid: guid.into(),
                    resref: resref.into(),
                    ..PlotData::default()
                }),
            );
            world.plots
        }

        fn found(plots: &crate::world::plots::manager::PlotManager, key: &str) -> Option<String> {
            plots.find(key).map(|e| e.guid().to_owned())
        }

        /// The key that is a plot's GUID finds that plot (the hash_map find, 0x0075E893).
        #[test]
        fn a_guid_finds_its_plot() {
            let m = manager(&[("AAAA", "aaa_plot"), ("BBBB", "bbb_plot")]);
            assert_eq!(found(&m, "BBBB").as_deref(), Some("BBBB"));
            assert_eq!(found(&m, "AAAA").as_deref(), Some("AAAA"));
        }

        /// A key that is no GUID but a plot's resref finds that plot (the walk's field-3 compare, 0x0075E980).
        #[test]
        fn a_resref_finds_its_plot_where_no_guid_is_the_key() {
            let m = manager(&[("AAAA", "aaa_plot"), ("BBBB", "bbb_plot")]);
            assert_eq!(found(&m, "bbb_plot").as_deref(), Some("BBBB"));
            assert_eq!(found(&m, "aaa_plot").as_deref(), Some("AAAA"));
        }

        /// The GUID lookup is first: a key that is one plot's GUID and another's resref finds the GUID's plot (0x0075E8A9).
        #[test]
        fn the_guid_match_wins_over_a_resref_match() {
            let m = manager(&[("AAAA", "shared"), ("shared", "bbb_plot")]);
            assert_eq!(found(&m, "shared").as_deref(), Some("shared"));
        }

        /// Both compares are exact: another case, a "plt_" before or a ".plo" after finds nothing (0x0075E893, 0x0075E980).
        #[test]
        fn the_compares_are_exact_with_case_and_no_affixes() {
            let m = manager(&[("7F0D8B7B", "aaa_plot")]);
            assert_eq!(found(&m, "7f0d8b7b"), None);
            assert_eq!(found(&m, "AAA_PLOT"), None);
            assert_eq!(found(&m, "plt_aaa_plot"), None);
            assert_eq!(found(&m, "aaa_plot.plo"), None);
            assert_eq!(found(&m, "aaa_plot").as_deref(), Some("7F0D8B7B"));
        }

        /// A key that is no plot's GUID or resref, the empty one too, finds none; an empty manager finds none for any key
        /// (0x0075E879, 0x0075E9C1).
        #[test]
        fn nothing_matching_finds_no_plot() {
            let m = manager(&[("AAAA", "aaa_plot")]);
            assert_eq!(found(&m, "other"), None);
            assert_eq!(found(&m, ""), None);
            let empty = manager(&[]);
            assert_eq!(found(&empty, "AAAA"), None);
            assert_eq!(found(&empty, ""), None);
        }
    }

    /// `PlotManager::LoadPlotResources` (0x0075DB80): the plots' codex entries and plot groups, and the copy a GUID keeps.
    mod load_plot_resources {
        use super::*;
        use crate::world::codex::Codex;
        use crate::world::plots::journal::Journal;
        use crate::world::plots::journal::UNSORTED_QUESTS_NAME;

        /// A codex type of the tests' plottypes.
        const CODEX: i32 = 5;
        /// Another, with no codex group made for it.
        const CODEX_NO_GROUP: i32 = 6;
        /// A quest: neither a codex type nor the group type.
        const QUEST: i32 = 1;

        fn plot(resref: &str, entry_type: i32, name: u32) -> Arc<PlotData> {
            Arc::new(PlotData {
                guid: format!("guid_{resref}"),
                resref: resref.into(),
                name,
                entry_type,
                ..PlotData::default()
            })
        }

        /// A journal whose codex has the group of [`CODEX`] (and of [`PLOT_GROUP_TYPE`] where `group_codex`).
        fn journal(group_codex: bool) -> Journal {
            Journal {
                codex: if group_codex {
                    Codex::with_groups([CODEX, PLOT_GROUP_TYPE])
                } else {
                    Codex::with_groups([CODEX])
                },
                ..Journal::default()
            }
        }

        fn groups(j: &Journal) -> Vec<(&str, u32)> {
            j.groups.iter().map(|g| (g.resref.as_str(), g.name)).collect()
        }

        fn entries(j: &Journal, group: i32) -> Vec<(&str, u32)> {
            j.codex
                .groups
                .iter()
                .find(|g| g.id == group)
                .map(|g| g.entries.iter().map(|e| (e.resref.as_str(), e.name)).collect())
                .unwrap_or_default()
        }

        /// `AddCodexEntry` (0x006F4150, CALL 0x0075E0FB): a codex plot's entry in its entry type's group, with its resref and
        /// PlotName.
        #[test]
        fn a_codex_plot_gets_an_entry_in_its_types_group() {
            let mut j = journal(false);
            j.file_plot_resources(&[plot("cod_a", CODEX, 77)], |t| [CODEX].contains(&t));
            assert_eq!(entries(&j, CODEX), [("cod_a", 77)]);
        }

        /// `AddPlotGroup` (0x006F1DF0, CALL 0x0075E1C4): a plot of type 14 is a group of its resref and PlotName.
        #[test]
        fn a_group_type_plot_becomes_a_plot_group() {
            let mut j = journal(false);
            j.file_plot_resources(&[plot("grp", PLOT_GROUP_TYPE, 88)], |t| [CODEX].contains(&t));
            assert_eq!(groups(&j)[0], ("grp", 88));
            assert!(entries(&j, CODEX).is_empty());
        }

        /// `Plots::IsPlotGroupType` (0x0075BCA0) is one exact compare with 14 (`CMP dword ptr [ESP+0x4],0xe / SETZ AL`): the
        /// types beside it and the quest types make no group.
        #[test]
        fn only_type_14_is_a_plot_group() {
            let mut j = journal(false);
            let plots = [
                plot("t13", PLOT_GROUP_TYPE - 1, 1),
                plot("t15", PLOT_GROUP_TYPE + 1, 2),
                plot("t1", 1, 3),
                plot("t3", 3, 4),
                plot("t12", 12, 5),
            ];
            j.file_plot_resources(&plots, |t| [CODEX].contains(&t));
            assert_eq!(groups(&j), [("", UNSORTED_QUESTS_NAME)]);
        }

        /// Both tests fail (0x0075E066, 0x0075E134): a quest adds no entry and no group, only the closing "" group is there.
        #[test]
        fn a_plot_of_neither_type_adds_nothing() {
            let mut j = journal(false);
            j.file_plot_resources(&[plot("quest", QUEST, 9)], |t| [CODEX].contains(&t));
            assert_eq!(groups(&j), [("", UNSORTED_QUESTS_NAME)]);
            assert!(j.codex.groups.iter().all(|g| g.entries.is_empty()));
        }

        /// The group test (0x0075E128) runs whatever the codex test answered: a type both a codex type and 14 gives both.
        #[test]
        fn a_plot_passing_both_tests_gets_an_entry_and_a_group() {
            let mut j = journal(true);
            j.file_plot_resources(&[plot("both", PLOT_GROUP_TYPE, 5)], |t| {
                [CODEX, PLOT_GROUP_TYPE].contains(&t)
            });
            assert_eq!(entries(&j, PLOT_GROUP_TYPE), [("both", 5)]);
            assert_eq!(groups(&j)[0], ("both", 5));
        }

        /// `AddCodexEntry` finds no group of the plot's type: no entry is made anywhere.
        #[test]
        fn a_codex_plot_with_no_group_adds_no_entry() {
            let mut j = journal(false);
            j.file_plot_resources(&[plot("cod_x", CODEX_NO_GROUP, 1)], |t| {
                [CODEX, CODEX_NO_GROUP].contains(&t)
            });
            assert!(j.codex.groups.iter().all(|g| g.entries.is_empty()));
        }

        /// `AddPlotGroup("", 0x557F7)` at 0x0075E281, after the last plot: the "" group comes after every plot's group.
        #[test]
        fn the_unsorted_group_is_added_last() {
            let mut j = journal(false);
            let plots = [
                plot("g1", PLOT_GROUP_TYPE, 1),
                plot("q", QUEST, 2),
                plot("g2", PLOT_GROUP_TYPE, 3),
            ];
            j.file_plot_resources(&plots, |t| [CODEX].contains(&t));
            assert_eq!(groups(&j), [("g1", 1), ("g2", 3), ("", UNSORTED_QUESTS_NAME)]);
        }

        /// No resource (0x0075DC99 to 0x0075E244): the "" group is still added.
        #[test]
        fn no_plots_still_adds_the_unsorted_group() {
            let mut j = journal(false);
            j.file_plot_resources(&[], |t| [CODEX].contains(&t));
            assert_eq!(groups(&j), [("", UNSORTED_QUESTS_NAME)]);
        }

        /// `AddPlotGroup` finds a group a save's GROU list made (ignoring case): it is named, not added again, and keeps its
        /// saved Priority.
        #[test]
        fn a_saved_group_is_named_not_added_again() {
            let mut j = journal(false);
            j.read_plot_group_from_save("GRP", 3, true, true);
            j.file_plot_resources(&[plot("grp", PLOT_GROUP_TYPE, 42)], |t| [CODEX].contains(&t));
            assert_eq!(groups(&j), [("GRP", 42), ("", UNSORTED_QUESTS_NAME)]);
            assert_eq!(j.groups[0].priority, 3);
        }

        /// `SortCodexEntries` (0x006F5750, CALL 0x0075E2AF) after the last plot: the entries are in resref order and numbered
        /// from 1, whatever order the plots came in.
        #[test]
        fn the_codex_is_sorted_after_the_plots() {
            let mut j = journal(false);
            let plots = [
                plot("cod_c", CODEX, 3),
                plot("cod_a", CODEX, 1),
                plot("cod_b", CODEX, 2),
            ];
            j.file_plot_resources(&plots, |t| [CODEX].contains(&t));
            assert_eq!(entries(&j, CODEX), [("cod_a", 1), ("cod_b", 2), ("cod_c", 3)]);
            let index: Vec<_> = j.codex.groups[0].entries.iter().map(|e| e.index).collect();
            assert_eq!(index, [1, 2, 3]);
        }

        /// The plots reach the journal as the resources are listed (`ListNames` at 0x0075DC4F): the groups stand in the order
        /// their plots came in, by no resref or name.
        #[test]
        fn the_plot_groups_stand_in_the_order_the_plots_came_in() {
            let mut j = journal(false);
            let plots = [
                plot("zz_group", PLOT_GROUP_TYPE, 1),
                plot("aa_group", PLOT_GROUP_TYPE, 9),
                plot("mm_group", PLOT_GROUP_TYPE, 5),
            ];
            j.file_plot_resources(&plots, |t| [CODEX].contains(&t));
            assert_eq!(
                groups(&j),
                [
                    ("zz_group", 1),
                    ("aa_group", 9),
                    ("mm_group", 5),
                    ("", UNSORTED_QUESTS_NAME)
                ]
            );
        }

        /// A plot taken twice (0x0075DEC7 falling to 0x0075DECC) reaches the journal twice: `AddCodexEntry` looks for no entry
        /// of the resref and adds another, the second with the second copy's name; `AddPlotGroup` finds the group and renames it.
        #[test]
        fn a_plot_taken_twice_gets_two_entries_and_one_group() {
            let mut j = journal(false);
            let plots = [
                plot("cod_a", CODEX, 1),
                plot("grp", PLOT_GROUP_TYPE, 2),
                plot("cod_a", CODEX, 3),
                plot("grp", PLOT_GROUP_TYPE, 4),
            ];
            j.file_plot_resources(&plots, |t| [CODEX].contains(&t));
            let mut got = entries(&j, CODEX);
            got.sort();
            assert_eq!(got, [("cod_a", 1), ("cod_a", 3)]);
            assert_eq!(groups(&j), [("grp", 4), ("", UNSORTED_QUESTS_NAME)]);
        }

        /// The map's `find` misses a new GUID (`JZ 0x0075decc` at 0x0075DE36): it is taken, from any resource.
        /// Whether the manager, holding the plots `held` (GUID, resref) each from its own resource, takes the plot (GUID,
        /// resref) from `resource`.
        fn takes(held: &[(&str, &str)], resource: &str, guid: &str, resref: &str) -> bool {
            let file = |resource: String, guid: &str, resref: &str| crate::world::plots::plot::PlotFile {
                resource,
                plot: Arc::new(PlotData {
                    guid: guid.into(),
                    resref: resref.into(),
                    ..PlotData::default()
                }),
            };
            let mut manager = crate::world::plots::manager::PlotManager::default();
            manager.load_plot_resources(held.iter().map(|&(g, r)| file(format!("{r}.plo"), g, r)));
            !manager
                .load_plot_resources([file(resource.to_owned(), guid, resref)])
                .is_empty()
        }

        #[test]
        fn a_new_guid_is_taken() {
            assert!(takes(&[], "other_name.plo", GUID, "plt_a"));
        }

        /// A GUID held already is taken again only from its resref and ".plo", no case (0x0075DE9A, 0x0075DEC1); another
        /// resource's copy is skipped.
        #[test]
        fn a_held_guid_is_taken_again_only_from_its_own_resource() {
            let held = [(GUID, "x")];
            assert!(takes(&held, "plt_a.plo", GUID, "plt_a"));
            assert!(takes(&held, "PLT_A.PLO", GUID, "plt_a"));
            assert!(!takes(&held, "plt_b.plo", GUID, "plt_a"));
            assert!(!takes(&held, "plt_a", GUID, "plt_a"));
            assert!(!takes(&held, "plt_a.plo.bak", GUID, "plt_a"));
        }

        /// The compared suffix is the source's (`PUSH 0xb1ce50` at 0x0075DE86), and the map's find is of the GUID alone
        /// (0x0075DE18): another GUID held, or the same resref under another GUID, does not make a plot a copy.
        #[test]
        fn only_the_same_guid_makes_a_plot_a_copy() {
            assert!(takes(&[("OTHER", "plt_a")], "elsewhere.plo", GUID, "plt_a"));
            let held = [("OTHER", "plt_a"), (GUID, "plt_a")];
            assert!(!takes(&held, "elsewhere.plo", GUID, "plt_a"));
            let own = format!("plt_a{}", crate::world::plots::plot::PLOT_RESOURCE_EXTENSION);
            assert!(takes(&held, &own, GUID, "plt_a"));
        }

        /// The map entry's words are the file's 0x32D3 to 0x32D6 (0x0075E005 to 0x0075E015): a plot no flag was set on
        /// reads them.
        #[test]
        fn a_plots_words_start_as_its_files() {
            let mut w = World::default();
            crate::test_support::enter_plots(
                &mut w,
                [PlotData {
                    guid: "guid_fresh".into(),
                    stored: [1, 2, 3, 4],
                    ..PlotData::default()
                }],
            );
            assert_eq!(w.plots.find("guid_fresh").unwrap().flags().0, [1, 2, 3, 4]);
        }
    }

    /// The quest alerts `SetPlotFlag` raises (paragon-alert.md, "The cases"; 0x0075FEF6 to 0x00760106).
    mod alerts {
        use super::*;
        use crate::gui::{QuestBanner, QuestNotice};
        use crate::world::plots::journal::JournalEntry;

        /// Flags: 0 text; 1 text, ends; 2 text; 3 no text, ends; 5 text (the board's VisibleFlag of "board_top").
        /// (resref, entry type, parent, priority)
        const PLOTS: [(&str, i32, &str, i32); 9] = [
            ("top1", 1, "grp", 0),
            ("top2", 1, "", 2),
            ("sub", 1, "top1", 0),
            ("nolist", 1, "", 5),
            ("orphan", 1, "nolist", 0),
            ("board_top", 12, "", 0),
            ("grp", 14, "", 0),
            ("bare", 1, "", 1),
            ("story", 2, "", 0),
        ];

        struct Quests;

        impl crate::world::game::Data for Quests {
            fn m2da_int(&self, table: i32, column: &str, _: i32, _: &str) -> Option<i32> {
                (table == 116 && column == "VisibleFlag").then_some(5)
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, table: i32, column: &str, _: i32, _: &str) -> Option<String> {
                (table == 116 && column == "PlotRef").then(|| "board_top".to_owned())
            }
            fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
                (table == 116).then_some(1)
            }
            fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
                (table == 116).then_some(index)
            }
            fn string(&self, id: i32) -> Option<String> {
                Some(if id == 5 {
                    "Quest name".into()
                } else {
                    format!("text {id}")
                })
            }
        }

        /// The plots of [`PLOTS`], each GUID its resref in capitals and each named 5, with the flags above.
        fn quest_plots() -> crate::test_support::Plots {
            let flag = |id, journal, ends_plot| PlotFlagData {
                id,
                name: "F".into(),
                reward: 0,
                journal,
                ends_plot,
                ..PlotFlagData::default()
            };
            PLOTS.iter().fold(
                crate::test_support::Plots::default(),
                |plots, &(resref, entry_type, parent, priority)| {
                    plots.plot(PlotData {
                        guid: resref.to_ascii_uppercase(),
                        resref: resref.into(),
                        name: 5,
                        entry_type,
                        parent: parent.into(),
                        priority,
                        flags: vec![
                            flag(0, 10, false),
                            flag(1, 11, true),
                            flag(2, 12, false),
                            flag(3, u32::MAX, true),
                            flag(5, 15, false),
                        ],
                        ..PlotData::default()
                    })
                },
            )
        }

        fn listed(world: &mut World, resref: &str) {
            world.journal.in_progress.push(JournalEntry {
                resref: resref.into(),
                ..Default::default()
            });
        }

        /// The flag set TRUE as a script sets it, the quests entered on the world's first set.
        fn set(world: &mut World, plot: &str, flag: i32) {
            if world.plots.plot("top1").is_none() {
                quest_plots().enter(world);
            }
            let mut f = crate::scripting::delivery::functions(world);
            f.game.tables = Some(&Quests);
            f.set_plot_flag(plot, flag, true, 0, false);
        }

        fn notice(resref: &str, completed: bool) -> QuestNotice {
            QuestNotice {
                resref: resref.into(),
                name: "Quest name".into(),
                completed,
                mode: Default::default(),
            }
        }

        /// A new top quest of priority 0 or 1: the banner (0x00628FE0) and the update, no small alert; a second flag then says
        /// "updated" at once.
        #[test]
        fn a_new_top_quest_of_low_priority_gets_the_banner_only() {
            let mut w = World::default();
            set(&mut w, "top1", 0);
            assert_eq!(
                w.interface.quest_banners,
                [QuestBanner {
                    resref: "top1".into(),
                    name: "Quest name".into(),
                    priority: 0
                }]
            );
            assert!(w.interface.quest_notices.is_empty());
            assert_eq!(w.journal.in_progress.len(), 1);
            set(&mut w, "top1", 2);
            assert_eq!(w.interface.quest_banners.len(), 1);
            assert_eq!(w.interface.quest_notices, [notice("top1", false)]);
            // Priority 1 too.
            set(&mut w, "bare", 0);
            assert_eq!(w.interface.quest_banners.len(), 2);
            assert_eq!(w.interface.quest_banners[1].priority, 1);
        }

        /// `Journal::IsInPlotList` (0x006EBB70) compares resrefs exactly (`std::operator==` 0x004C0DE0, 0x006EBBD3): an entry
        /// listed under another case is not the plot, so its first flag still raises the banner.
        #[test]
        fn is_in_plot_list_compares_resrefs_exactly() {
            let mut w = World::default();
            listed(&mut w, "TOP1");
            set(&mut w, "top1", 0);
            assert_eq!(w.interface.quest_banners.len(), 1);
        }

        /// AddJournalAlert's loading-mode test (0x00629CAE) is made inside SetPlotFlag, so the notice keeps the mode it was raised in.
        #[test]
        fn a_notice_keeps_the_mode_it_was_raised_in() {
            let mut w = World::default();
            w.game_mode_controller.set_mode_for_test(crate::gui::GameMode::Loading);
            set(&mut w, "top2", 0);
            w.enter_mode(crate::gui::GameMode::Explore);
            assert_eq!(w.interface.quest_notices.len(), 1);
            assert_eq!(w.interface.quest_notices[0].mode, crate::gui::GameMode::Loading);
        }

        /// Priority 2 or more has no banner: "updated" at once.
        #[test]
        fn a_new_top_quest_of_higher_priority_says_updated_at_once() {
            let mut w = World::default();
            set(&mut w, "top2", 0);
            assert!(w.interface.quest_banners.is_empty());
            assert_eq!(w.interface.quest_notices, [notice("top2", false)]);
            assert_eq!(w.journal.in_progress.len(), 1);
        }

        /// A completed plot (UpdateEntry does nothing for it) gives no alert.
        #[test]
        fn a_completed_plot_gives_no_alert() {
            let mut w = World::default();
            w.journal.completed.push(JournalEntry {
                resref: "top2".into(),
                title: Some(5),
                ..Default::default()
            });
            set(&mut w, "top2", 0);
            assert!(w.interface.quest_banners.is_empty() && w.interface.quest_notices.is_empty());
            assert!(w.journal.in_progress.is_empty());
        }

        /// `Journal::IsInCompletedPlots` (0x006EBBF0, called at 0x00760067) compares resrefs exactly (`std::operator==`
        /// 0x004C0DE0): a completed entry under another case is not the plot, so "Quest updated" is still raised.
        #[test]
        fn is_in_completed_plots_compares_resrefs_exactly() {
            let mut w = World::default();
            w.journal.completed.push(JournalEntry {
                resref: "TOP2".into(),
                title: Some(5),
                ..Default::default()
            });
            set(&mut w, "top2", 0);
            assert_eq!(w.interface.quest_notices, [notice("top2", false)]);
        }

        /// The banner test (0x0075FEFD) asks PlotList alone: a completed top plot of priority 0 with text, not ending, gets a
        /// banner and no small alert (read, `SetPlotFlag` 0x0075F7E0).
        #[test]
        fn a_completed_top_plot_of_low_priority_still_gets_the_banner() {
            let mut w = World::default();
            w.journal.completed.push(JournalEntry {
                resref: "top1".into(),
                title: Some(5),
                ..Default::default()
            });
            set(&mut w, "top1", 0);
            assert_eq!(w.interface.quest_banners.len(), 1);
            assert!(w.interface.quest_notices.is_empty());
            assert!(w.journal.in_progress.is_empty());
        }

        /// An ending flag of a plot in PlotList: completed = top. A top quest says "completed", a sub-quest "updated".
        #[test]
        fn an_ending_flag_of_a_listed_plot_says_completed_for_a_top_quest_only() {
            let mut w = World::default();
            listed(&mut w, "top1");
            w.journal.in_progress[0].title = Some(5);
            w.journal.in_progress.push(JournalEntry {
                resref: "sub".into(),
                parent: "top1".into(),
                ..Default::default()
            });
            set(&mut w, "sub", 1);
            assert_eq!(w.interface.quest_notices, [notice("sub", false)]);
            assert!(w.interface.quest_banners.is_empty());
            // CompletePlot (0x006F541B) only marks an entry that has a parent completed: it stays in PlotList.
            assert!(w.journal.completed.is_empty());
            assert!(w.journal.in_progress.iter().any(|e| e.resref == "sub" && e.completed));
            assert!(w.journal.in_progress.iter().any(|e| e.resref == "top1")); // 0x006F541B: the sub-plot moved nothing
            w.interface.quest_notices.clear();
            set(&mut w, "top1", 1);
            assert_eq!(w.interface.quest_notices, [notice("top1", true)]);
            assert!(w.journal.in_progress.is_empty());
            assert_eq!(w.journal.completed.len(), 2);
            // CompletePlot raises EVENT_TYPE_PLOT_COMPLETED (98) with the entry's name text (0x006F5380: `LocString::GetText`
            // of the entry's name, not its resref), once and for the quest only (0x006F541B).
            let events: Vec<_> = w
                .queue
                .iter()
                .filter(|q| q.1.event.kind == crate::world::plots::told::PLOT_COMPLETED)
                .map(|q| q.1.event.strings.clone())
                .collect();
            assert_eq!(events, [["Quest name"]]);
        }

        /// An ending flag of a plot not in PlotList (and with no text to file it by): no alert; CompletePlot finds nothing.
        #[test]
        fn an_ending_flag_of_a_plot_not_listed_gives_no_alert() {
            let mut w = World::default();
            set(&mut w, "top2", 3);
            assert!(w.interface.quest_banners.is_empty() && w.interface.quest_notices.is_empty());
            assert!(w.journal.in_progress.is_empty() && w.journal.completed.is_empty());
        }

        /// Not top and the parent not in PlotList: AddEntry alone, no alert, no completion even on an ending flag.
        #[test]
        fn a_part_of_an_unlisted_quest_is_filed_bare() {
            let mut w = World::default();
            set(&mut w, "orphan", 0);
            // AddEntry's list (+0x44) is not the journal's PlotList: the screen does not show the part.
            assert!(w.journal.in_progress.is_empty() && w.journal.orphans.len() == 1);
            // AddEntry never writes Updated (+0x170): the part waits with the constructor's false (0x006F1DC1).
            assert!(!w.journal.orphans[0].updated);
            assert!(w.interface.quest_banners.is_empty() && w.interface.quest_notices.is_empty());
            set(&mut w, "orphan", 1);
            assert!(w.interface.quest_banners.is_empty() && w.interface.quest_notices.is_empty());
            assert!(w.journal.completed.is_empty() && w.journal.in_progress.is_empty());
        }

        /// The story plot's flag, set TRUE, gives the journal its story text (what a save's record shows), and no other plot's does
        /// (`SetPlotFlag` 0x0075F7E0 at 0x0075FBEA: the plot's template against `GetStoryPlotResRef`, entry type 2).
        #[test]
        fn a_story_plot_flag_sets_the_story_text() {
            let mut w = World::default();
            w.journal.story_plot = "story".into();
            set(&mut w, "top1", 0);
            assert_eq!(w.journal.story_text, u32::MAX);
            set(&mut w, "story", 0);
            assert_eq!(w.journal.story_text, 10);
            // Not gated by the change: the same flag set TRUE again writes it again.
            w.journal.story_text = u32::MAX;
            set(&mut w, "story", 0);
            assert_eq!(w.journal.story_text, 10);
        }

        /// `Journal::UpdateEntry` (0x006F5040) finds an entry by its name, so a second plot of the same name updates the first's
        /// entry rather than listing its own.
        #[test]
        fn plots_of_one_name_share_a_journal_entry() {
            let mut w = World::default();
            set(&mut w, "top2", 0);
            set(&mut w, "bare", 0);
            assert_eq!(w.journal.in_progress.len(), 1);
            assert_eq!(w.journal.in_progress[0].text, Some(10));
        }

        /// Type 12 has no banner; its flag the board shows (a jobboardplots row's VisibleFlag) files nothing.
        #[test]
        fn a_job_board_plot_gets_no_banner() {
            let mut w = World::default();
            set(&mut w, "board_top", 5);
            assert!(w.journal.in_progress.is_empty() && w.interface.quest_notices.is_empty());
            set(&mut w, "board_top", 0);
            assert!(w.interface.quest_banners.is_empty());
            assert_eq!(w.interface.quest_notices, [notice("board_top", false)]);
        }

        /// A flag with text of a plot already in PlotList: UpdateEntry (0x0076003D) gives the entry the flag's text, marked
        /// updated, and AddJournalAlert(resref, name, 0, 0) says "Quest updated" (0x007600A0); no banner (0x0075FEFD).
        #[test]
        fn a_listed_quests_flag_updates_its_entry_and_says_updated() {
            let mut w = World::default();
            w.journal.in_progress.push(JournalEntry {
                resref: "top1".into(),
                title: Some(5),
                text: Some(10),
                ..Default::default()
            });
            set(&mut w, "top1", 2);
            assert!(w.interface.quest_banners.is_empty());
            assert_eq!(w.interface.quest_notices, [notice("top1", false)]);
            assert_eq!(w.journal.in_progress.len(), 1);
            assert_eq!(w.journal.in_progress[0].text, Some(12));
            assert!(w.journal.in_progress[0].updated);
        }

        /// An ending flag with no journal text still completes a listed plot (0x0075FFD9 JZ 0x007600A7, then CompletePlot at
        /// 0x00760101), with the "completed" alert of a top quest (0x007600F0).
        #[test]
        fn an_ending_flag_without_text_completes_a_listed_plot() {
            let mut w = World::default();
            listed(&mut w, "top2");
            w.journal.in_progress[0].title = Some(5);
            set(&mut w, "top2", 3);
            assert_eq!(w.interface.quest_notices, [notice("top2", true)]);
            assert!(w.journal.in_progress.is_empty());
            assert_eq!(w.journal.completed.len(), 1);
        }

        /// The board's row names its plot by PlotRef, compared with the plot's template resref by `std::operator==` (0x004C0DE0
        /// at 0x0075FD41), exactly: the row's flag files nothing for the plot it names, but a PlotRef in another case names no
        /// plot, so the flag takes the journal's path and files its entry.
        #[test]
        fn a_board_flag_takes_the_codex_path_only_for_the_plot_ref_named_exactly() {
            struct Shouting;
            impl crate::world::game::Data for Shouting {
                fn m2da_int(&self, table: i32, column: &str, row: i32, s: &str) -> Option<i32> {
                    Quests.m2da_int(table, column, row, s)
                }
                fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                    None
                }
                fn m2da_string(&self, table: i32, column: &str, _: i32, _: &str) -> Option<String> {
                    (table == 116 && column == "PlotRef").then(|| "BOARD_TOP".to_owned())
                }
                fn m2da_rows(&self, table: i32, s: &str) -> Option<i32> {
                    Quests.m2da_rows(table, s)
                }
                fn m2da_row_id(&self, table: i32, index: i32, s: &str) -> Option<i32> {
                    Quests.m2da_row_id(table, index, s)
                }
                fn string(&self, id: i32) -> Option<String> {
                    Quests.string(id)
                }
            }
            let mut w = World::default();
            set(&mut w, "board_top", 5);
            assert!(w.journal.in_progress.is_empty() && w.interface.quest_notices.is_empty());
            let mut w = World::default();
            quest_plots().enter(&mut w);
            let mut f = crate::scripting::delivery::functions(&mut w);
            f.game.tables = Some(&Shouting);
            f.set_plot_flag("board_top", 5, true, 0, false);
            assert_eq!(w.journal.in_progress.len(), 1);
            assert_eq!(w.interface.quest_notices, [notice("board_top", false)]);
            assert!(w.interface.quest_banners.is_empty(), "type 12 has no banner");
        }

        /// The same value set twice raises nothing the second time (the gate, 0x0075FC78).
        #[test]
        fn the_same_value_set_twice_raises_nothing() {
            let mut w = World::default();
            set(&mut w, "top1", 0);
            set(&mut w, "top1", 0);
            assert_eq!(w.interface.quest_banners.len(), 1);
            assert!(w.interface.quest_notices.is_empty());
        }
    }

    /// One plot, plt_test, whose flag 3 the file sets, run by "plot_test".
    struct OnePlot;

    impl crate::world::game::Data for OnePlot {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// The one plot: GUID [`GUID`], resref "test", name 77, script "plot_test", entry type 2, its file setting flag 3;
    /// flags 3, 4, 5, 6 and the defined 256 ("TEST_DEFINED", reward 9) and 300.
    fn one_plot() -> PlotData {
        PlotData {
            guid: GUID.into(),
            resref: "test".into(),
            name: 77,
            script: "plot_test".into(),
            entry_type: 2,
            parent: String::new(),
            priority: 0,
            allow_pausing: false,
            stored: [1 << 3, 0, 0, 0],
            flags: [3, 4, 5, 6, 256, 300]
                .into_iter()
                .map(|id| PlotFlagData {
                    id,
                    name: if id == 256 {
                        "TEST_DEFINED".into()
                    } else {
                        format!("F{id}")
                    },
                    reward: if id == 256 { 9 } else { 0 },
                    journal: u32::MAX,
                    ends_plot: false,
                    ..PlotFlagData::default()
                })
                .collect(),
        }
    }

    struct Table(HashMap<String, Arc<Script>>);

    impl Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(name).cloned()
        }
    }

    /// plot_test: prints its event's type, flag and new value; answers TRUE for flag 256 alone
    /// (`return GetEventInteger(ev, 1) == 256;`, the return slot below the code's own).
    fn plot_test() -> Script {
        let int = |i| Op::Const(Value::Int(i));
        let print = |index| {
            vec![
                int(0),
                int(index),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_INTEGER,
                    args: 2,
                },
                Op::Action {
                    command: INT_TO_STRING,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
            ]
        };
        let mut ops = vec![
            int(0),
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_TYPE,
                args: 1,
            },
            Op::Action {
                command: INT_TO_STRING,
                args: 1,
            },
            Op::Action {
                command: PRINT_STRING,
                args: 2,
            },
        ];
        ops.extend(print(1));
        ops.extend(print(2));
        // The GUID, string 0.
        ops.extend([
            int(0),
            int(0),
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_STRING,
                args: 2,
            },
            Op::Action {
                command: PRINT_STRING,
                args: 2,
            },
        ]);
        ops.extend([
            int(1),
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_INTEGER,
                args: 2,
            },
            int(256),
            Op::Equal(Pair::IntInt),
            Op::Retn,
        ]);
        Script::assemble("plot_test", ops)
    }

    fn setup() -> (World, Table) {
        let mut world = World::default();
        crate::test_support::enter_plots(&mut world, [one_plot()]);
        world.add(ObjectType::Creature, "owner", "owner", OBJECT_INVALID, Vec3::ZERO);
        let scripts = Table([("plot_test".to_owned(), Arc::new(plot_test()))].into_iter().collect());
        (world, scripts)
    }

    /// A Chanter's quest (entry type 12) under the board's plot (type 1) and its own part: all three are listed once their flags
    /// with journal text are set, the part under the quest and the quest under the board.
    #[test]
    fn the_chanters_quests_are_listed_in_the_journal_under_their_parents() {
        let plot = |resref: &str, entry_type, parent: &str| PlotData {
            guid: resref.into(),
            resref: resref.into(),
            name: 5,
            entry_type,
            parent: parent.into(),
            flags: vec![PlotFlagData {
                id: 0,
                name: "F".into(),
                reward: 0,
                journal: 9,
                ends_plot: false,
                ..PlotFlagData::default()
            }],
            ..PlotData::default()
        };
        let data = crate::test_support::Fixture::default()
            .strings(crate::test_support::Strings::default().string(9, "Find the bandits."));
        let mut world = World::default();
        crate::test_support::Plots::default()
            .plot(plot("lot100pt_chanter", 1, "lot_plot_group"))
            .plot(plot("lot100pt_bandits2", 12, "lot100pt_chanter"))
            .plot(plot("lot100pt_bandits2_sub", 12, "lot100pt_bandits2"))
            .plot(plot("lot_plot_group", 14, ""))
            .enter(&mut world);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&data);
        for plot in [
            "lot100pt_chanter",
            "lot100pt_bandits2",
            "lot100pt_bandits2_sub",
            "lot_plot_group",
        ] {
            f.set_plot_flag(plot, 0, true, OBJECT_INVALID, false);
        }
        let listed: Vec<_> = f
            .game
            .world
            .journal
            .in_progress
            .iter()
            .map(|e| (e.resref.as_str(), e.parent.as_str(), e.group.as_str()))
            .collect();
        assert_eq!(
            listed,
            [
                ("lot100pt_chanter", "", "lot_plot_group"),
                ("lot100pt_bandits2", "lot100pt_chanter", ""),
                ("lot100pt_bandits2_sub", "lot100pt_bandits2", ""),
            ]
        );
    }

    /// A quest plot's flag whose journal text is empty in the talk table files nothing (#317:
    /// `gen00pt_generic_actions`, the `*_talked_to` plots, each an entry of no group that the journal's movie made a
    /// group of, one per entry); a flag that ends the plot completes an entry already listed though its own text is
    /// empty (0x0075F7E0's gate, LocString::HasText 0x004D1ED0).
    #[test]
    fn a_flag_of_empty_text_files_no_quest() {
        struct Plots;
        impl crate::world::game::Data for Plots {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
            fn string(&self, id: i32) -> Option<String> {
                Some(if id == 9 {
                    "Find the bandits.".into()
                } else {
                    String::new()
                })
            }
        }
        let flag = |id, journal, ends_plot| PlotFlagData {
            id,
            name: "F".into(),
            reward: 0,
            journal,
            ends_plot,
            ..PlotFlagData::default()
        };
        let quest = |resref: &str, parent: &str, flags| PlotData {
            guid: resref.into(),
            resref: resref.into(),
            name: 5,
            entry_type: 1,
            parent: parent.into(),
            flags,
            ..PlotData::default()
        };
        let mut world = World::default();
        crate::test_support::enter_plots(
            &mut world,
            [
                PlotData {
                    guid: "lot_plot_group".into(),
                    resref: "lot_plot_group".into(),
                    entry_type: 14,
                    ..PlotData::default()
                },
                quest("gen00pt_generic_actions", "", vec![flag(0, 16466, false)]),
                quest(
                    "lot100pt_bandits",
                    "lot_plot_group",
                    vec![flag(0, 9, false), flag(1, 16466, true)],
                ),
            ],
        );
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&Plots);
        f.set_plot_flag("gen00pt_generic_actions", 0, true, OBJECT_INVALID, false);
        f.set_plot_flag("lot100pt_bandits", 1, true, OBJECT_INVALID, false);
        assert!(f.game.world.journal.in_progress.is_empty() && f.game.world.journal.completed.is_empty());
        f.set_plot_flag("lot100pt_bandits", 1, false, OBJECT_INVALID, false);
        f.set_plot_flag("lot100pt_bandits", 0, true, OBJECT_INVALID, false);
        assert_eq!(f.game.world.journal.in_progress.len(), 1);
        f.set_plot_flag("lot100pt_bandits", 1, true, OBJECT_INVALID, false);
        let done: Vec<_> = f
            .game
            .world
            .journal
            .completed
            .iter()
            .map(|e| (e.resref.as_str(), e.text, e.completed))
            .collect();
        assert_eq!(done, [("lot100pt_bandits", Some(9), true)]);
        assert!(f.game.world.journal.in_progress.is_empty());
    }

    /// A quest plot (entry type 1, no parent) `quest` whose stored flags' journal texts are: flag 0 id 9, "Find the
    /// bandits."; flag 1 id 8, an empty string; flag 2 id 7, no string in the talk table; flag 3 none (u32::MAX).
    fn has_text_plots(world: &mut World) -> crate::test_support::Fixture {
        let flag = |id, journal| PlotFlagData {
            id,
            name: "F".into(),
            journal,
            ..PlotFlagData::default()
        };
        crate::test_support::enter_plots(
            world,
            [PlotData {
                guid: "quest".into(),
                resref: "quest".into(),
                name: 5,
                entry_type: 1,
                flags: vec![flag(0, 9), flag(1, 8), flag(2, 7), flag(3, u32::MAX)],
                ..PlotData::default()
            }],
        );
        crate::test_support::Fixture::default().strings(
            crate::test_support::Strings::default()
                .string(9, "Find the bandits.")
                .string(8, ""),
        )
    }

    /// LocString::HasText (0x004D1ED0) is false for a string that does not resolve (EnsureResolved 0x004D1E90's byte +0x25
    /// clear, the JZ at 0x004D1EDA): a flag whose journal id the talk table lacks, or -1, files no journal entry when set.
    #[test]
    fn a_flag_whose_journal_string_does_not_resolve_files_no_entry() {
        let mut world = World::default();
        let data = has_text_plots(&mut world);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&data);
        f.set_plot_flag("quest", 2, true, OBJECT_INVALID, false);
        f.set_plot_flag("quest", 3, true, OBJECT_INVALID, false);
        assert!(f.game.world.journal.in_progress.is_empty() && f.game.world.journal.completed.is_empty());
    }

    /// LocString::HasText (0x004D1ED0) is false for a resolved string of length 0 (the CMP at 0x004D1EE3): a flag whose
    /// journal text is empty files no entry, and on a plot already listed leaves the entry's text as it was.
    #[test]
    fn a_flag_whose_journal_text_is_empty_files_nothing() {
        let mut world = World::default();
        let data = has_text_plots(&mut world);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&data);
        f.set_plot_flag("quest", 1, true, OBJECT_INVALID, false);
        assert!(f.game.world.journal.in_progress.is_empty());
        f.set_plot_flag("quest", 0, true, OBJECT_INVALID, false);
        f.set_plot_flag("quest", 1, true, OBJECT_INVALID, false);
        let listed: Vec<_> = f
            .game
            .world
            .journal
            .in_progress
            .iter()
            .map(|e| (e.resref.as_str(), e.text))
            .collect();
        assert_eq!(listed, [("quest", Some(9))]);
    }

    /// LocString::HasText (0x004D1ED0) is true for a resolved string that is not empty (0x004D1EE9): the flag files its
    /// quest's entry with that text.
    #[test]
    fn a_flag_whose_journal_text_is_not_empty_files_its_entry() {
        let mut world = World::default();
        let data = has_text_plots(&mut world);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&data);
        f.set_plot_flag("quest", 0, true, OBJECT_INVALID, false);
        let listed: Vec<_> = f
            .game
            .world
            .journal
            .in_progress
            .iter()
            .map(|e| (e.resref.as_str(), e.text))
            .collect();
        assert_eq!(listed, [("quest", Some(9))]);
    }

    #[test]
    fn stored_flags_start_from_the_file_and_are_kept() {
        let (mut world, mut scripts) = setup();
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&OnePlot);
        f.game.scripts = Some(&mut scripts);
        let hero = f.game.world.hero();
        assert!(f.plot_flag(GUID, 3, hero, false));
        assert!(!f.plot_flag("test", 4, hero, false));
        // Set by resref, read by GUID: one plot.
        f.set_plot_flag("test", 4, true, hero, false);
        f.set_plot_flag(GUID, 3, false, hero, false);
        assert!(f.plot_flag(GUID, 4, hero, false));
        assert!(!f.plot_flag(GUID, 3, hero, false));
        // No script was run without being asked for.
        assert!(f.game.printed().is_empty(), "{:?}", f.game.take_printed());
    }

    #[test]
    fn the_plot_script_answers_defined_flags_and_hears_every_set() {
        let (mut world, mut scripts) = setup();
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&OnePlot);
        f.game.scripts = Some(&mut scripts);
        let hero = f.game.world.hero();
        // A defined flag: the script's answer, TRUE for 256, FALSE for 257, the script run
        // whether or not the caller asks for it.
        assert!(f.plot_flag(GUID, 256, hero, true));
        assert!(!f.plot_flag(GUID, 257, hero, false));
        // A stored flag: the script runs only when asked for, its answer not taken.
        assert!(f.plot_flag(GUID, 3, hero, false));
        assert!(f.plot_flag(GUID, 3, hero, true));
        assert_eq!(
            f.game.printed(),
            ["28", "256", "0", GUID, "28", "257", "0", GUID, "28", "3", "0", GUID]
        );
        f.game.take_printed();
        // Setting a defined flag runs the script whatever is asked, and keeps nothing.
        f.set_plot_flag(GUID, 300, true, hero, false);
        assert_eq!(f.game.printed(), ["27", "300", "1", GUID]);
        f.game.take_printed();
        // Setting: the script hears it (27, the flag, the new value) before it is stored.
        f.set_plot_flag(GUID, 5, true, hero, true);
        assert_eq!(f.game.printed(), ["27", "5", "1", GUID]);
        assert!(f.plot_flag(GUID, 5, hero, false));
    }

    /// `Plots::RunPlotScript` (0x0075BEA0): a script that did not run, or returned nothing, leaves the result -1, which is true
    /// (0x0075BFD9). The plot's script here is not in the table, so nothing runs.
    #[test]
    fn run_plot_script_answers_true_when_the_script_returns_nothing() {
        let (mut world, _) = setup();
        let mut scripts = Table(HashMap::new());
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&OnePlot);
        f.game.scripts = Some(&mut scripts);
        let hero = f.game.world.hero();
        assert!(f.plot_flag(GUID, 256, hero, true));
    }

    #[test]
    fn set_party_plot_flag_of_a_plot_not_known_does_nothing() {
        let (mut world, mut scripts) = setup();
        let hero = world.hero();
        let s = |t: &str| Op::Const(Value::String(t.into()));
        // SetPartyPlotFlag(OBJECT_INVALID, "nope", 6, TRUE, FALSE): the party argument is ignored, the plot not
        // known: nothing kept.
        let ops = vec![
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(1)),
            Op::Const(Value::Int(6)),
            s("nope"),
            Op::Const(Value::Object(OBJECT_INVALID)),
            Op::Action {
                command: SET_PARTY_PLOT_FLAG,
                args: 5,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&OnePlot);
        f.game.scripts = Some(&mut scripts);
        let mut machine = Machine::default();
        machine.caller = hero;
        machine.run(&script, &mut f).unwrap();
        assert!(!f.plot_flag("nope", 6, hero, false));
    }

    /// `ScriptCommand::GetPartyPlotFlag` (0x00660200) run by `caller` over OnePlot with `args` (oParty first), `below`
    /// pushed under them: whether the script ran through, the stack after it, and the log.
    fn get_party_plot_flag(
        world: &mut World,
        scripts: &mut Table,
        caller: u32,
        below: &[Value],
        args: &[Value],
    ) -> (bool, Vec<Value>, Vec<String>) {
        let mut ops: Vec<Op> = below.iter().cloned().map(Op::Const).collect();
        ops.extend(args.iter().rev().cloned().map(Op::Const));
        ops.push(Op::Action {
            command: GET_PARTY_PLOT_FLAG,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = crate::scripting::delivery::functions(world);
        f.game.tables = Some(&OnePlot);
        f.game.scripts = Some(scripts);
        let mut machine = Machine::default();
        machine.caller = caller;
        let ran = machine.run(&script, &mut f).is_ok();
        (ran, machine.stack().to_vec(), f.game.take_printed())
    }

    fn plot_args(party: u32, plot: &str, flag: i32, call_script: Option<i32>) -> Vec<Value> {
        let mut args = vec![Value::Object(party), Value::String(plot.into()), Value::Int(flag)];
        args.extend(call_script.map(Value::Int));
        args
    }

    /// 0x00660200: the object (0x00660255), the plot (0x00660280), the flag (0x006602BB) and nCallScript (0x006602D6) are
    /// popped in that order, and one int is pushed (0x00660346); a value beneath is left under it.
    #[test]
    fn get_party_plot_flag_pops_four_in_order_and_pushes_one_int() {
        let (mut world, mut scripts) = setup();
        let (hero, party) = (world.hero(), world.party());
        let (ran, stack, _) = get_party_plot_flag(
            &mut world,
            &mut scripts,
            hero,
            &[Value::Int(7)],
            &plot_args(party, GUID, 3, Some(0)),
        );
        assert!(ran);
        assert_eq!(stack, [Value::Int(7), Value::Int(1)]);
    }

    /// 0x00660200: nCallScript is popped only for more than 3 arguments (`CMP argc,3 / JLE` at 0x006602C4), else it is 0:
    /// a stored flag read with 3 arguments runs no script, the value beneath untouched; with 4 and TRUE the script hears it.
    #[test]
    fn get_party_plot_flag_reads_call_script_as_0_with_three_arguments() {
        let (mut world, mut scripts) = setup();
        let (hero, party) = (world.hero(), world.party());
        let (ran, stack, log) = get_party_plot_flag(
            &mut world,
            &mut scripts,
            hero,
            &[Value::Int(7)],
            &plot_args(party, GUID, 3, None),
        );
        assert!(ran);
        assert_eq!(stack, [Value::Int(7), Value::Int(1)]);
        assert!(log.is_empty(), "{log:?}");
        let (_, stack, log) = get_party_plot_flag(
            &mut world,
            &mut scripts,
            hero,
            &[Value::Int(7)],
            &plot_args(party, GUID, 3, Some(1)),
        );
        assert_eq!(stack, [Value::Int(7), Value::Int(1)]);
        assert_eq!(log, [GET_PLOT.to_string(), "3".into(), "0".into(), GUID.into()]);
    }

    /// 0x00660200: a pop of the wrong type fails the script (-639, 0x0066026F and 0x0066029A): no flag read, no script run.
    #[test]
    fn get_party_plot_flag_fails_the_script_on_a_failed_pop() {
        let (mut world, mut scripts) = setup();
        let hero = world.hero();
        let args = [
            Value::String("x".into()),
            Value::String(GUID.into()),
            Value::Int(256),
            Value::Int(1),
        ];
        let (ran, _, log) = get_party_plot_flag(&mut world, &mut scripts, hero, &[], &args);
        assert!(!ran);
        assert!(log.is_empty(), "{log:?}");
        let (hero, party) = (world.hero(), world.party());
        let args = [Value::Object(party), Value::Int(5), Value::Int(256), Value::Int(1)];
        let (ran, _, log) = get_party_plot_flag(&mut world, &mut scripts, hero, &[], &args);
        assert!(!ran);
        assert!(log.is_empty(), "{log:?}");
    }

    /// 0x00660200: with no client party (`CClientExoApp::GetParty` 0x005D57C0 and `CCCreature::GetParty` 0x006A2CC0 both
    /// answering 0, the `JZ`s at 0x00660300 and 0x0066030B) the jumps pass over the plot manager's flag call (0x00660337) and
    /// push ESI, zeroed at 0x00660233: FALSE, so a stored flag the file sets answers 0, and no script runs.
    #[test]
    fn get_party_plot_flag_answers_false_with_no_party() {
        let (mut world, mut scripts) = setup();
        let (hero, party) = (world.hero(), world.party());
        world.destroy(party);
        assert_eq!(crate::game::party::membership::get_party(&world), None);
        for (flag, call) in [(3, 0), (3, 1), (256, 1)] {
            let (ran, stack, log) = get_party_plot_flag(
                &mut world,
                &mut scripts,
                hero,
                &[],
                &plot_args(party, GUID, flag, Some(call)),
            );
            assert!(ran);
            assert_eq!(stack, [Value::Int(0)], "{flag}");
            assert!(log.is_empty(), "{log:?}");
        }
    }

    /// 0x00660200: oParty decides nothing: the party is the client's (+0x210 of `GetParty`'s answer, 0x0066030D), so the
    /// party, the hero and no object answer alike.
    #[test]
    fn get_party_plot_flag_ignores_the_object_it_pops() {
        let (mut world, mut scripts) = setup();
        let (hero, party) = (world.hero(), world.party());
        for o in [party, hero, OBJECT_INVALID] {
            for (flag, answer) in [(3, 1), (4, 0), (256, 1), (257, 0)] {
                let (_, stack, _) =
                    get_party_plot_flag(&mut world, &mut scripts, hero, &[], &plot_args(o, GUID, flag, Some(0)));
                assert_eq!(stack, [Value::Int(answer)], "{o} {flag}");
            }
        }
    }

    /// 0x00660200 over `PlotManager::GetPlotFlag` (0x0075EA60, called at 0x00660337), its answer pushed 0 or 1 (`MOVZX
    /// ESI,AL` at 0x0066033C): a defined flag is the plot script's answer, run whatever nCallScript says; a stored flag is
    /// the kept bit, the script run first only for a non-zero nCallScript (`SETNZ` at 0x00660326), its answer not taken.
    #[test]
    fn get_party_plot_flag_answers_the_plot_managers_flag() {
        let (mut world, mut scripts) = setup();
        let (hero, party) = (world.hero(), world.party());
        let mut read = |flag, call| {
            get_party_plot_flag(
                &mut world,
                &mut scripts,
                hero,
                &[],
                &plot_args(party, GUID, flag, Some(call)),
            )
        };
        let (_, stack, log) = read(256, 0);
        assert_eq!(stack, [Value::Int(1)]);
        assert_eq!(log, [GET_PLOT.to_string(), "256".into(), "0".into(), GUID.into()]);
        let (_, stack, log) = read(257, 0);
        assert_eq!(stack, [Value::Int(0)]);
        assert_eq!(log.len(), 4);
        let (_, stack, log) = read(4, 0);
        assert_eq!(stack, [Value::Int(0)]);
        assert!(log.is_empty(), "{log:?}");
        let (_, stack, log) = read(4, 5);
        assert_eq!(stack, [Value::Int(0)]);
        assert_eq!(log, [GET_PLOT.to_string(), "4".into(), "0".into(), GUID.into()]);
        let (_, stack, _) = read(3, 1);
        assert_eq!(stack, [Value::Int(1)]);
    }

    /// 0x00660200: the plot script's GET_PLOT event has the running command's caller as its object 0, the owner (`MOV
    /// EDX,[EDI+0x8]` at 0x00660323, pushed at 0x00660329), not oParty.
    #[test]
    fn get_party_plot_flag_gives_the_plot_script_the_caller_as_owner() {
        let (mut world, _) = setup();
        let owner = world.add(ObjectType::Creature, "who", "who", OBJECT_INVALID, Vec3::ZERO);
        let party = world.party();
        let int = |i| Op::Const(Value::Int(i));
        let print_owner = Script::assemble(
            "plot_test",
            vec![
                int(0),
                int(0),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_OBJECT,
                    args: 2,
                },
                Op::Action {
                    command: PRINT_OBJECT,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        let mut scripts = Table([("plot_test".to_owned(), Arc::new(print_owner))].into_iter().collect());
        let (_, _, log) = get_party_plot_flag(
            &mut world,
            &mut scripts,
            owner,
            &[],
            &plot_args(party, GUID, 256, Some(0)),
        );
        assert_eq!(log, [format!("{owner:x}")]);
    }

    /// 0x00660200: a plot the party's plot manager does not know answers FALSE, a stored and a defined flag alike.
    #[test]
    fn get_party_plot_flag_answers_false_for_a_plot_not_known() {
        let (mut world, mut scripts) = setup();
        let (hero, party) = (world.hero(), world.party());
        for flag in [3, 256] {
            let (ran, stack, log) = get_party_plot_flag(
                &mut world,
                &mut scripts,
                hero,
                &[],
                &plot_args(party, "nope", flag, Some(1)),
            );
            assert!(ran);
            assert_eq!(stack, [Value::Int(0)], "{flag}");
            assert!(log.is_empty(), "{log:?}");
        }
    }

    #[test]
    fn get_and_set_party_plot_flag_from_a_script() {
        let (mut world, mut scripts) = setup();
        let hero = world.hero();
        let party = world.party();
        let s = |t: &str| Op::Const(Value::String(t.into()));
        // SetPartyPlotFlag(party, GUID, 6, TRUE, FALSE); then print GetPartyPlotFlag(party, GUID,
        // 6, FALSE), GetPartyPlotFlag(party, GUID, 256, TRUE), GetPlotFlagName(GUID, 256),
        // GetPlotEntryName(GUID), GetPlotResRef(GUID), GetPlotGUID("test"), the reward.
        let mut ops = vec![
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(1)),
            Op::Const(Value::Int(6)),
            s(GUID),
            Op::Const(Value::Object(party)),
            Op::Action {
                command: SET_PARTY_PLOT_FLAG,
                args: 5,
            },
        ];
        for (flag, call) in [(6, 0), (256, 1)] {
            ops.extend([
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(call)),
                Op::Const(Value::Int(flag)),
                s(GUID),
                Op::Const(Value::Object(party)),
                Op::Action {
                    command: GET_PARTY_PLOT_FLAG,
                    args: 4,
                },
                Op::Action {
                    command: INT_TO_STRING,
                    args: 1,
                },
                Op::Action {
                    command: PRINT_STRING,
                    args: 2,
                },
            ]);
        }
        ops.extend([
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(256)),
            s(GUID),
            Op::Action {
                command: GET_PLOT_FLAG_NAME,
                args: 2,
            },
            Op::Action {
                command: PRINT_STRING,
                args: 2,
            },
            Op::Const(Value::Int(0)),
            s(GUID),
            Op::Action {
                command: GET_PLOT_ENTRY_NAME,
                args: 1,
            },
            Op::Action {
                command: INT_TO_STRING,
                args: 1,
            },
            Op::Action {
                command: PRINT_STRING,
                args: 2,
            },
            Op::Const(Value::Int(0)),
            s(GUID),
            Op::Action {
                command: GET_PLOT_RES_REF,
                args: 1,
            },
            Op::Action {
                command: PRINT_STRING,
                args: 2,
            },
            Op::Const(Value::Int(0)),
            s("test"),
            Op::Action {
                command: GET_PLOT_GUID,
                args: 1,
            },
            Op::Action {
                command: PRINT_STRING,
                args: 2,
            },
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(256)),
            s(GUID),
            Op::Action {
                command: GET_PLOT_FLAG_REWARD_ID,
                args: 2,
            },
            Op::Action {
                command: INT_TO_STRING,
                args: 1,
            },
            Op::Action {
                command: PRINT_STRING,
                args: 2,
            },
            Op::Retn,
        ]);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&OnePlot);
        f.game.scripts = Some(&mut scripts);
        let mut machine = Machine::default();
        machine.caller = hero;
        machine.run(&script, &mut f).unwrap();
        assert_eq!(
            f.game.printed(),
            [
                "1",
                "28",
                "256",
                "0",
                GUID,
                "1",
                "TEST_DEFINED",
                "77",
                "test",
                GUID,
                "9"
            ]
        );
    }

    /// A stored flag set TRUE points the map at its assists' tags (PlotAssistAdvancesPlot set: `AddPlotDestination`) and takes the
    /// plot off the others' (0x006F58E0), whatever the flag was before: unlike the journal, the destinations are not gated by the
    /// change (0x0075FA9B..0x0075FB59 sit before the compare at 0x0075FC78). A FALSE set touches none.
    #[test]
    fn a_flag_set_true_moves_the_plot_destinations_every_time() {
        let mut world = World::default();
        crate::test_support::enter_plots(
            &mut world,
            [PlotData {
                guid: "AB".into(),
                resref: "assisting".into(),
                flags: vec![
                    PlotFlagData {
                        id: 0,
                        name: "F".into(),
                        journal: u32::MAX,
                        assists: vec![("npc".into(), true)],
                        ..PlotFlagData::default()
                    },
                    PlotFlagData {
                        id: 1,
                        name: "G".into(),
                        journal: u32::MAX,
                        assists: vec![("npc".into(), false)],
                        ..PlotFlagData::default()
                    },
                ],
                ..PlotData::default()
            }],
        );
        let mut f = crate::scripting::delivery::functions(&mut world);
        let pointed = |f: &Functions| f.game.world.journal.destinations.iter().any(|(t, _)| t == "npc");
        f.set_plot_flag("assisting", 0, true, 0, false);
        assert!(pointed(&f));
        f.set_plot_flag("assisting", 1, true, 0, false);
        assert!(!pointed(&f));
        // Set TRUE again, the flag already TRUE: the map is pointed again.
        f.set_plot_flag("assisting", 0, true, 0, false);
        assert!(pointed(&f));
        f.set_plot_flag("assisting", 1, false, 0, false);
        assert!(pointed(&f));
    }

    /// `SetPlotFlag` (0x0075F7E0) sets nothing for a plot it doesn't have or a flag the plot doesn't define: a later read answers
    /// FALSE, and a save would carry nothing of it.
    #[test]
    fn an_unknown_plot_or_flag_is_never_set() {
        let (mut world, mut scripts) = setup();
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.game.tables = Some(&OnePlot);
        f.game.scripts = Some(&mut scripts);
        let hero = f.game.world.hero();
        f.set_plot_flag("no_such_plot", 4, true, hero, false);
        f.set_plot_flag(GUID, 7, true, hero, false);
        assert!(!f.plot_flag("no_such_plot", 4, hero, false));
        assert!(!f.plot_flag(GUID, 7, hero, false));
        // A defined flag's set runs its script; one the plot lacks does not.
        f.set_plot_flag(GUID, 301, true, hero, false);
        assert!(f.game.printed().is_empty(), "{:?}", f.game.take_printed());
    }

    /// `Plots::FindFlagStruct` (0x0075C250) over a plot's flag list, as [`PlotData::flag`] answers it.
    mod find_flag_struct {
        use super::*;

        /// A plot listing the flags (id, reward) in that order.
        fn listing(flags: &[(i32, i32)]) -> PlotData {
            PlotData {
                flags: flags
                    .iter()
                    .map(|&(id, reward)| PlotFlagData {
                        id,
                        reward,
                        ..PlotFlagData::default()
                    })
                    .collect(),
                ..PlotData::default()
            }
        }

        /// The struct whose id (field 0x32C9, `ReadDword` at 0x0075C2D7) equals the flag asked for (`CMP EAX,EDI` at
        /// 0x0075C2DC) is the one handed back (0x0075C2E5..0x0075C303), wherever it stands in the list.
        #[test]
        fn a_listed_flag_is_found_by_its_id() {
            let p = listing(&[(3, 30), (7, 70), (4, 40)]);
            assert_eq!(p.flag(7).map(|f| f.reward), Some(70));
            assert_eq!(p.flag(4).map(|f| f.reward), Some(40));
            assert_eq!(p.flag(3).map(|f| f.reward), Some(30));
        }

        /// A flag the list lacks, or a plot with no list, gets the zeroed struct (0x0075C30D..0x0075C31B, and the JZ at
        /// 0x0075C29A for no list).
        #[test]
        fn an_unlisted_flag_is_not_found() {
            assert!(listing(&[(3, 30), (7, 70)]).flag(5).is_none());
            assert!(listing(&[]).flag(0).is_none());
        }

        /// The walk counts up from the list's first element (`XOR ESI,ESI` at 0x0075C292, `ADD ESI,1` at 0x0075C2E0) and
        /// stops at the first match: of two structs with one id, the earlier is found.
        #[test]
        fn the_first_of_two_with_one_id_wins() {
            let p = listing(&[(2, 20), (7, 71), (7, 72)]);
            assert_eq!(p.flag(7).map(|f| f.reward), Some(71));
        }

        /// The id is compared whole, with no range of its own: a stored flag (under [`FIRST_DEFINED`]) and a defined one are
        /// found alike, and a negative id only where the list holds it.
        #[test]
        fn stored_and_defined_ids_are_found_alike() {
            let p = listing(&[(FIRST_DEFINED - 1, 1), (FIRST_DEFINED, 2), (-1, 3)]);
            assert_eq!(p.flag(FIRST_DEFINED - 1).map(|f| f.reward), Some(1));
            assert_eq!(p.flag(FIRST_DEFINED).map(|f| f.reward), Some(2));
            assert_eq!(p.flag(-1).map(|f| f.reward), Some(3));
            assert!(p.flag(-2).is_none());
        }
    }

    /// A plot "assisting" whose flag 0 points the map at each tag.
    fn assisting(tags: &[&str]) -> PlotData {
        PlotData {
            guid: "AB".into(),
            resref: "assisting".into(),
            flags: vec![PlotFlagData {
                id: 0,
                name: "F".into(),
                journal: u32::MAX,
                assists: tags.iter().map(|t| ((*t).to_owned(), true)).collect(),
                ..PlotFlagData::default()
            }],
            ..PlotData::default()
        }
    }

    /// `Journal::AddPlotDestination` (0x006F6130): the map is keyed by the wide string compared exactly (`std::map::lower_bound`
    /// 0x006EE3E0, `CMP AX,[ECX]` 0x006EE448 at 0x006F6175), so tags that differ in case are two entries, and a new key is inserted
    /// where the sorted map has it (0x006F61D4), the order `RebuildPlotDestinations` walks.
    #[test]
    fn add_plot_destination_keeps_exact_tags_in_the_maps_key_order() {
        let mut world = World::default();
        crate::test_support::enter_plots(&mut world, [assisting(&["foo", "Foo", "bar", "foo"])]);
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.set_plot_flag("assisting", 0, true, 0, false);
        let tags: Vec<(&str, usize)> = f
            .game
            .world
            .journal
            .destinations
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
    fn update_entry_sweep_keeps_its_index_after_a_removal() {
        let mut world = World::default();
        world.journal.orphans = vec![part("b", "a", 2), part("a", "p", 1), part("d", "p", 3)];
        let mut f = crate::scripting::delivery::functions(&mut world);
        f.update_entry(part("p", "", 9));
        let listed: Vec<&str> = f
            .game
            .world
            .journal
            .in_progress
            .iter()
            .map(|e| e.resref.as_str())
            .collect();
        assert_eq!(listed, ["p", "a", "b"], "d was skipped");
        assert_eq!(f.game.world.journal.orphans.len(), 1);
        assert_eq!(f.game.world.journal.orphans[0].resref, "d");
    }
}

/// The journal's quest lists: filing, completing, removing, and their load from a save.
mod quests {
    use super::*;
    use crate::world::World;

    fn entry(resref: &str, group: &str) -> JournalEntry {
        JournalEntry {
            resref: resref.into(),
            group: group.into(),
            ..Default::default()
        }
    }

    /// Completing a plot group completes the members of that group and no other entry; the event 98 is queued only when asked
    /// (Journal::CompletePlotGroup 0x006F5DA0, CompletePlot 0x006F5380).
    #[test]
    fn completing_a_group_completes_its_members_only_and_the_event_follows_the_flag() {
        let mut w = World::default();
        w.journal.in_progress = vec![entry("a", "g"), entry("b", "other"), entry("c", "g")];
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.complete_plot_group("g", false);
        assert_eq!(
            w.journal
                .in_progress
                .iter()
                .map(|e| e.resref.as_str())
                .collect::<Vec<_>>(),
            ["b"]
        );
        assert_eq!(w.journal.completed.len(), 2);
        assert!(w.queue.is_empty());
    }

    /// `Journal::CompletePlot` (0x006F5380): the descendants at any depth move with the plot (0x006F548B, the chain climbed to its
    /// root), the resref found exactly (0x006EBA40), the active plot cleared only if it is the completed entry itself
    /// (0x006F5654), and a sub-plot only marked (0x006F541B).
    #[test]
    fn complete_plot_moves_every_descendant_and_clears_only_its_own_active_mark() {
        let child = |r: &str, p: &str| JournalEntry {
            resref: r.into(),
            parent: p.into(),
            ..Default::default()
        };
        let mut w = World::default();
        w.journal.in_progress = vec![entry("q", ""), child("a", "q"), child("b", "a"), entry("other", "")];
        w.journal.active_quest = "b".into();
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.complete_plot("Q", false);
        assert!(
            w.journal.completed.is_empty(),
            "0x006EBA40: a resref of another case finds nothing"
        );
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.complete_plot("q", false);
        let left: Vec<_> = w.journal.in_progress.iter().map(|e| e.resref.as_str()).collect();
        assert_eq!(left, ["other"]);
        let moved: Vec<_> = w.journal.completed.iter().map(|e| e.resref.as_str()).collect();
        assert_eq!(moved, ["q", "a", "b"]);
        let done: Vec<_> = w.journal.completed.iter().map(|e| e.completed).collect();
        assert_eq!(
            done,
            [true, false, false],
            "0x006F5517: only the named entry is marked completed, its descendants keep their own flag"
        );
        assert_eq!(
            w.journal.active_quest, "b",
            "the active plot was a descendant, not the plot itself"
        );
        w.journal.in_progress.push(entry("z", ""));
        w.journal.active_quest = "z".into();
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.complete_plot("z", false);
        assert!(w.journal.active_quest.is_empty());
    }

    /// An entry of this resref under this parent, filed in this group.
    fn member(resref: &str, parent: &str, group: &str) -> JournalEntry {
        JournalEntry {
            group: group.into(),
            ..child(resref, parent)
        }
    }

    /// `Journal::CompletePlotGroup` (0x006F5DA0): a PlotList entry is the group's when its +0x148 is the name exactly
    /// (`std::operator==` 0x004C0DE0 at 006f5e33): those are completed (CompletePlot at 006f5e67); "G" and another group stay.
    #[test]
    fn complete_plot_group_completes_the_entries_of_the_group_exactly() {
        let mut w = World::default();
        w.journal.in_progress = vec![entry("a", "g"), entry("b", "G"), entry("c", "other"), entry("d", "g")];
        crate::scripting::delivery::functions(&mut w).complete_plot_group("g", false);
        assert_eq!(resrefs(&w.journal.in_progress), ["b", "c"]);
        assert_eq!(resrefs(&w.journal.completed), ["a", "d"]);
    }

    /// `Journal::CompletePlotGroup` (0x006F5DA0) walks PlotList as the call found it (the copy at 006f5dd6), in its order;
    /// CompletedPlots is not walked, so a member already there is left as it is and the new ones follow it.
    #[test]
    fn complete_plot_group_walks_plot_list_alone_in_its_order() {
        let mut done = entry("z", "g");
        done.updated = true;
        let mut w = World::default();
        w.journal.completed = vec![done.clone()];
        w.journal.in_progress = vec![entry("b", "g"), entry("a", "g")];
        crate::scripting::delivery::functions(&mut w).complete_plot_group("g", false);
        assert!(w.journal.in_progress.is_empty());
        assert_eq!(resrefs(&w.journal.completed), ["z", "b", "a"]);
        assert_eq!(w.journal.completed[0], done);
    }

    /// `Journal::CompletePlotGroup` (0x006F5DA0) passes its flag to each CompletePlot (`PUSH EBP` at 006f5e5b): with it one
    /// event 98 for each member completed, without it none.
    #[test]
    fn complete_plot_group_passes_the_event_flag_on() {
        let run = |fire: bool| {
            let mut w = World::default();
            w.journal.in_progress = vec![entry("a", "g"), entry("b", "g"), entry("c", "other")];
            crate::scripting::delivery::functions(&mut w).complete_plot_group("g", fire);
            let mut names: Vec<Vec<String>> = completions(&w).into_iter().map(|c| c.0).collect();
            names.sort();
            names
        };
        assert_eq!(run(true), [vec!["a".to_owned()], vec!["b".to_owned()]]);
        assert!(run(false).is_empty());
    }

    /// `Journal::CompletePlotGroup` (0x006F5DA0): a member that moved with an earlier member, as its part, is not in PlotList
    /// when its turn comes (CompletePlot finds nothing, 0x006EBA40): it is completed once, and raises no event of its own.
    #[test]
    fn complete_plot_group_a_member_moved_with_another_is_not_completed_again() {
        let mut w = World::default();
        w.journal.in_progress = vec![entry("q", "g"), member("part", "q", "g")];
        crate::scripting::delivery::functions(&mut w).complete_plot_group("g", true);
        assert!(w.journal.in_progress.is_empty());
        assert_eq!(resrefs(&w.journal.completed), ["q", "part"]);
        assert_eq!(completions(&w).len(), 1);
    }

    /// `Journal::CompletePlotGroup` (0x006F5DA0): a member with a parent is completed by CompletePlot's rule for a sub-plot
    /// (0x006F541B): marked, left in PlotList, its parent untouched, no event.
    #[test]
    fn complete_plot_group_a_member_with_a_parent_is_only_marked() {
        let mut w = World::default();
        w.journal.in_progress = vec![entry("q", "other"), member("sub", "q", "g")];
        crate::scripting::delivery::functions(&mut w).complete_plot_group("g", true);
        assert_eq!(resrefs(&w.journal.in_progress), ["q", "sub"]);
        let done: Vec<bool> = w.journal.in_progress.iter().map(|e| e.completed).collect();
        assert_eq!(done, [false, true]);
        assert!(w.journal.completed.is_empty());
        assert!(w.queue.is_empty());
    }

    /// `Journal::CompletePlotGroup` (0x006F5DA0): a name no PlotList entry has for its group completes nothing.
    #[test]
    fn complete_plot_group_a_group_with_no_entry_changes_nothing() {
        let mut w = World::default();
        w.journal.in_progress = vec![entry("a", "g"), child("b", "a")];
        w.journal.active_quest = "a".into();
        let before = w.journal.in_progress.clone();
        crate::scripting::delivery::functions(&mut w).complete_plot_group("none", true);
        assert_eq!(w.journal.in_progress, before);
        assert!(w.journal.completed.is_empty());
        assert_eq!(w.journal.active_quest, "a");
        assert!(w.queue.is_empty());
    }

    /// An entry of this resref under this parent.
    fn child(resref: &str, parent: &str) -> JournalEntry {
        JournalEntry {
            resref: resref.into(),
            parent: parent.into(),
            ..Default::default()
        }
    }

    /// The events 98 queued: their strings, creator and target.
    fn completions(w: &World) -> Vec<(Vec<String>, u32, u32)> {
        w.queue
            .iter()
            .filter(|q| q.1.event.kind == crate::world::plots::told::PLOT_COMPLETED)
            .map(|q| (q.1.event.strings.clone(), q.1.event.creator, q.1.event.target))
            .collect()
    }

    /// `Journal::CompletePlot` (0x006F5380): the plot is found in PlotList by its resref exactly (0x006EBA40 at 006f53bf); one
    /// not listed, or listed in another case, changes nothing and raises no event even when asked (JZ 0x006f5734).
    #[test]
    fn complete_plot_a_plot_not_found_changes_nothing() {
        let mut w = World::default();
        w.journal.in_progress = vec![entry("q", "")];
        w.journal.active_quest = "q".into();
        let before = w.journal.in_progress.clone();
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.complete_plot("Q", true);
        f.complete_plot("missing", true);
        assert_eq!(w.journal.in_progress, before);
        assert!(w.journal.completed.is_empty());
        assert_eq!(w.journal.active_quest, "q");
        assert!(w.queue.is_empty());
    }

    /// `Journal::CompletePlot` (0x006F5380): the entry found is marked completed (+0x138, 006f53ff).
    #[test]
    fn complete_plot_marks_the_entry_completed() {
        let mut w = World::default();
        w.journal.in_progress = vec![entry("q", "")];
        crate::scripting::delivery::functions(&mut w).complete_plot("q", false);
        assert_eq!(resrefs(&w.journal.completed), ["q"]);
        assert!(w.journal.completed[0].completed);
    }

    /// `Journal::CompletePlot` (0x006F5380): an entry with a parent (+0xE8 not empty, 006f541b) is marked and nothing more:
    /// it stays in PlotList, no other entry moves, the mark stays and no event is raised, fire_event or not.
    #[test]
    fn complete_plot_a_sub_plot_is_only_marked() {
        let mut w = World::default();
        w.journal.in_progress = vec![entry("q", ""), child("sub", "q"), child("orphan", "missing")];
        w.journal.active_quest = "sub".into();
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.complete_plot("sub", true);
        f.complete_plot("orphan", true);
        assert_eq!(resrefs(&w.journal.in_progress), ["q", "sub", "orphan"]);
        let done: Vec<bool> = w.journal.in_progress.iter().map(|e| e.completed).collect();
        assert_eq!(done, [false, true, true]);
        assert!(w.journal.completed.is_empty());
        assert_eq!(w.journal.active_quest, "sub");
        assert!(w.queue.is_empty());
    }

    /// `Journal::CompletePlot` (0x006F5380): each PlotList entry whose chain of parents, each looked up exactly (0x006EBA40 at
    /// 006f5481), ends at an entry whose resref is the plot's without case (0x004C0A50 at 006f54c2) moves, in PlotList order, to
    /// the end of CompletedPlots; the rest stay in theirs. A second root "Q" counts, its parts with it.
    #[test]
    fn complete_plot_moves_every_entry_rooted_at_the_plot_in_list_order() {
        let mut w = World::default();
        w.journal.completed = vec![entry("old", "")];
        w.journal.in_progress = vec![
            child("a", "q"),
            entry("x", ""),
            entry("q", ""),
            entry("Q", ""),
            child("b", "Q"),
            child("c", "b"),
            child("d", "x"),
            entry("y", ""),
        ];
        crate::scripting::delivery::functions(&mut w).complete_plot("q", false);
        assert_eq!(resrefs(&w.journal.in_progress), ["x", "d", "y"]);
        assert_eq!(resrefs(&w.journal.completed), ["old", "a", "q", "Q", "b", "c"]);
    }

    /// `Journal::CompletePlot` (0x006F5380): each moved entry's Updated (+0x170) is cleared (006f552d); its completed flag is
    /// left as it was, the named entry's alone set (006f53ff).
    #[test]
    fn complete_plot_clears_updated_and_keeps_the_parts_completed_flags() {
        let updated = |mut e: JournalEntry, completed: bool| {
            e.updated = true;
            e.completed = completed;
            e
        };
        let mut w = World::default();
        w.journal.in_progress = vec![
            updated(entry("q", ""), false),
            updated(child("done", "q"), true),
            updated(child("open", "q"), false),
        ];
        crate::scripting::delivery::functions(&mut w).complete_plot("q", false);
        let flags: Vec<(&str, bool, bool)> = w
            .journal
            .completed
            .iter()
            .map(|e| (e.resref.as_str(), e.completed, e.updated))
            .collect();
        assert_eq!(
            flags,
            [("q", true, false), ("done", true, false), ("open", false, false)]
        );
    }

    /// `Journal::CompletePlot` (0x006F5380): the mark (+0xD8) is cleared (SetActivePlot "", 006f5670) only when it is the
    /// completed entry itself (006f5654); a marked part that moved with it stays marked.
    #[test]
    fn complete_plot_clears_the_mark_of_the_plot_itself_only() {
        let mut w = World::default();
        w.journal.in_progress = vec![entry("q", ""), child("part", "q"), entry("r", "")];
        w.journal.active_quest = "part".into();
        crate::scripting::delivery::functions(&mut w).complete_plot("q", false);
        assert_eq!(w.journal.active_quest, "part");
        w.journal.active_quest = "r".into();
        crate::scripting::delivery::functions(&mut w).complete_plot("r", false);
        assert_eq!(w.journal.active_quest, "");
    }

    /// `Journal::CompletePlot` (0x006F5380): with fire_event one event 98 (006f56fb) goes on the module, from and to it
    /// (`AddEventDeltaTime(0, 0, module, module, 10, event)` at 006f5726), string 0 the entry's name text (GetText 006f570c);
    /// without it none.
    #[test]
    fn complete_plot_raises_one_event_with_the_name_only_when_asked() {
        let mut w = World::default();
        w.journal.in_progress = vec![
            named("q", Some(1), 0),
            JournalEntry {
                parent: "q".into(),
                ..named("part", Some(2), 0)
            },
            named("r", Some(1), 0),
        ];
        let module = w.module();
        let data = names();
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        f.complete_plot("q", true);
        f.complete_plot("r", false);
        assert_eq!(completions(&w), [(vec!["Bandits".to_owned()], module, module)]);
    }

    /// `Journal::CompletePlot` (0x006F5380): the event's string is the name LocString's text, which SetPlotFlag sets to the
    /// resref where the name has none (0x0075FEAC): a name with no id, or one whose string is empty, gives the resref.
    #[test]
    fn complete_plot_a_name_without_text_gives_the_resref() {
        let mut w = World::default();
        w.journal.in_progress = vec![named("no_id", None, 0), named("empty", Some(8), 0)];
        let data = names();
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        f.complete_plot("no_id", true);
        f.complete_plot("empty", true);
        let mut strings: Vec<Vec<String>> = completions(&w).into_iter().map(|c| c.0).collect();
        strings.sort();
        assert_eq!(strings, [vec!["empty".to_owned()], vec!["no_id".to_owned()]]);
    }

    /// A plot removed from the journal leaves every list, and a missing one reports so (RemovePlot 0x006EF5E0).
    #[test]
    fn removing_a_plot_takes_it_from_every_list() {
        let mut j = Journal {
            in_progress: vec![entry("a", "")],
            completed: vec![entry("a", ""), entry("b", "")],
            ..Default::default()
        };
        assert!(j.remove_plot("a"));
        assert!(j.in_progress.is_empty() && j.completed.len() == 1);
        assert!(!j.remove_plot("a"));
    }

    /// The resrefs of a list, in order.
    fn resrefs(list: &[JournalEntry]) -> Vec<&str> {
        list.iter().map(|e| e.resref.as_str()).collect()
    }

    /// `Journal::RemovePlot` (0x006EF5E0) walks all three lists (006ef612..006ef65c) and takes the plot from each:
    /// PlotList, CompletedPlots and the bare list alike, the find in one not ending the walk.
    #[test]
    fn remove_plot_takes_it_from_all_three_lists() {
        let mut j = Journal {
            in_progress: vec![entry("a", ""), entry("x", "")],
            completed: vec![entry("a", "")],
            orphans: vec![entry("y", ""), entry("a", "")],
            ..Default::default()
        };
        assert!(j.remove_plot("a"));
        assert_eq!(resrefs(&j.in_progress), ["x"]);
        assert!(j.completed.is_empty());
        assert_eq!(resrefs(&j.orphans), ["y"]);
        let mut j = Journal {
            orphans: vec![entry("a", "")],
            ..Default::default()
        };
        assert!(j.remove_plot("a"), "a find in the bare list alone answers true");
        assert!(j.orphans.is_empty());
    }

    /// `Journal::RemovePlot` (0x006EF5E0): one index per list (FindEntryIndexByResRef 0x006EBA40, the first), so a second
    /// entry of the resref in the same list stays.
    #[test]
    fn remove_plot_takes_only_the_first_of_a_list() {
        let mut j = Journal {
            in_progress: vec![entry("a", "first"), entry("a", "second")],
            ..Default::default()
        };
        assert!(j.remove_plot("a"));
        let groups: Vec<&str> = j.in_progress.iter().map(|e| e.group.as_str()).collect();
        assert_eq!(groups, ["second"]);
    }

    /// `Journal::RemovePlot` (0x006EF5E0): the resref is found exactly (0x006EBA40), so one in another case is not removed
    /// and the answer is false.
    #[test]
    fn remove_plot_matches_the_resref_exactly() {
        let mut j = Journal {
            in_progress: vec![entry("Quest", "")],
            completed: vec![entry("QUEST", "")],
            ..Default::default()
        };
        assert!(!j.remove_plot("quest"));
        assert_eq!(resrefs(&j.in_progress), ["Quest"]);
        assert_eq!(resrefs(&j.completed), ["QUEST"]);
    }

    /// `Journal::RemovePlot` (0x006EF5E0) removes by `Core::VectorRemoveValue` (0x004E9640, `std::remove` then erase): the
    /// entries left keep their order.
    #[test]
    fn remove_plot_keeps_the_order_of_the_rest() {
        let mut j = Journal {
            in_progress: vec![entry("a", ""), entry("b", ""), entry("c", ""), entry("d", "")],
            ..Default::default()
        };
        assert!(j.remove_plot("b"));
        assert_eq!(resrefs(&j.in_progress), ["a", "c", "d"]);
    }

    /// `Journal::RemovePlot` (0x006EF5E0): false (the byte at [ESP+0x13] left 0) when no list holds the resref, and every
    /// list unchanged.
    #[test]
    fn remove_plot_answers_false_and_changes_nothing_when_absent() {
        let mut j = Journal {
            in_progress: vec![entry("a", "")],
            completed: vec![entry("b", "")],
            orphans: vec![entry("c", "")],
            ..Default::default()
        };
        let before = (j.in_progress.clone(), j.completed.clone(), j.orphans.clone());
        assert!(!j.remove_plot("z"));
        assert_eq!((j.in_progress, j.completed, j.orphans), before);
    }

    /// `Journal::RemovePlot` (0x006EF5E0) writes no active plot: removing the marked plot leaves the mark as it was.
    #[test]
    fn remove_plot_leaves_the_marked_plot() {
        let mut j = Journal {
            in_progress: vec![entry("a", ""), entry("b", "")],
            ..Default::default()
        };
        j.set_active_plot("a");
        assert!(j.remove_plot("a"));
        assert_eq!(j.active_quest, "a");
    }

    /// A part held back is filed into the journal when its quest is, and the first quest listed is the marked one
    /// (UpdateEntry's new-entry branch 0x006F5040, AddEntry 0x006F1CF0).
    #[test]
    fn a_held_part_is_filed_when_its_quest_is_and_the_first_quest_is_marked() {
        let mut w = World::default();
        let mut part = entry("part", "");
        part.parent = "quest".into();
        w.journal.orphans.push(part);
        crate::scripting::delivery::functions(&mut w).update_entry(entry("quest", ""));
        let listed: Vec<_> = w.journal.in_progress.iter().map(|e| e.resref.as_str()).collect();
        assert_eq!(listed, ["quest", "part"]);
        assert!(w.journal.orphans.is_empty());
        assert_eq!(w.journal.active_quest, "quest");
    }

    /// Whether a part held back with this parent is filed when a quest of this resref is: the sweep's test is
    /// `ECString::EqualsNoCase` (0x004C0A50 at 0x006F52A5).
    fn files_part(parent: &str, resref: &str) -> bool {
        let mut w = World::default();
        let mut part = entry("part", "");
        part.parent = parent.into();
        w.journal.orphans.push(part);
        crate::scripting::delivery::functions(&mut w).update_entry(entry(resref, ""));
        w.journal.orphans.is_empty()
    }

    /// Strings of different lengths are never equal, even when one begins with the other (0x004C0A57: the lengths at +0x14
    /// compared first, false at 0x004C0A5C).
    #[test]
    fn equals_no_case_strings_of_different_lengths_differ() {
        assert!(!files_part("quest", "quest_a"));
        assert!(!files_part("quest_a", "quest"));
        assert!(!files_part("QUEST", "quest_"));
    }

    /// Strings that differ only in the case of the letters A-Z are equal (0x004C037C-0x004C0391 add 0x20 to A-Z).
    #[test]
    fn equals_no_case_ignores_the_case_of_a_to_z() {
        assert!(files_part("Den_Quest_AZ", "den_quest_az"));
        assert!(files_part("den_quest_az", "DEN_QUEST_AZ"));
        assert!(files_part("ABCDEFGHIJKLMNOPQRSTUVWXYZ", "abcdefghijklmnopqrstuvwxyz"));
    }

    /// Only A-Z are folded (the range test `c - 0x41 <= 0x19` at 0x004C037F and 0x004C038B): '@' (0x40) is not '`' (0x60),
    /// '[' (0x5B) is not '{' (0x7B), and a non-ASCII letter is not its other case.
    #[test]
    fn equals_no_case_folds_only_a_to_z() {
        assert!(!files_part("q@", "q`"));
        assert!(!files_part("q[", "q{"));
        assert!(!files_part("q\u{C9}", "q\u{E9}"));
        assert!(files_part("q@[\u{C9}", "Q@[\u{C9}"));
    }

    /// Two empty strings are equal: length 0, the compare's loop never runs and it answers true (0x004C035C to 0x004C03A6).
    #[test]
    fn equals_no_case_two_empty_strings_are_equal() {
        assert!(files_part("", ""));
        assert!(!files_part("", "quest"));
    }

    /// Same-length strings that differ in any character other than by A-Z case are not equal (0x004C0397 JNZ to false), the
    /// first character, the last or one between.
    #[test]
    fn equals_no_case_one_other_character_makes_them_differ() {
        assert!(!files_part("abc", "abd"));
        assert!(!files_part("xbc", "abc"));
        assert!(!files_part("aXc", "abc"));
    }

    /// `Journal::ReadFromSave` (0x006F7290) passes each saved quest's area tag (16512) and offer (16541) to an active entry
    /// (`UpdateEntry` 0x006F77BA), which keeps both. An orphan in the third list (`AddEntry` 0x006F7DB0) keeps both too: the area
    /// tag (0x4080) at +0x110 (0x006F1DAB) and the offer at +0x180 (0x006F1DC1).
    #[test]
    fn read_from_save_keeps_a_quests_area_tag_and_offer() {
        /// Fixture: the tag and offer the saved quests carry.
        const AREA: &str = "den200ar_alienage";
        const OFFER: &str = "offer_a";
        let saved = |resref: &str, parent: &str| {
            let mut e = entry(resref, "");
            e.parent = parent.into();
            e.area = AREA.into();
            e.offer_id = OFFER.into();
            e
        };
        let mut w = World::default();
        let mut f = crate::scripting::delivery::functions(&mut w);
        read_from_save(
            &mut f,
            vec![saved("quest", "")],
            vec![],
            vec![saved("orphan", "missing")],
            u32::MAX,
            "",
        );
        let kept = |e: &crate::world::plots::journal::JournalEntry| (e.area.clone(), e.offer_id.clone());
        assert_eq!(
            w.journal.in_progress.iter().map(kept).collect::<Vec<_>>(),
            [(AREA.into(), OFFER.into())]
        );
        assert_eq!(
            w.journal.orphans.iter().map(kept).collect::<Vec<_>>(),
            [(AREA.into(), OFFER.into())]
        );
    }

    /// `Journal::ReadFromSave` (0x006F7290): a saved active entry lacking the offer (0x409D, 0x006F762D), the group (0x408C,
    /// 0x006F76D0), the completed byte (0x408B, 0x006F7685) and Updated (0x409C, 0x006F7754) is filed with "", "", false and false.
    #[test]
    fn journal_read_from_save_files_absent_fields_as_their_defaults() {
        let saved = JournalEntry {
            resref: "q".into(),
            title: Some(5),
            text: Some(6),
            ..Default::default()
        };
        let mut w = World::default();
        let mut f = crate::scripting::delivery::functions(&mut w);
        read_from_save(&mut f, vec![saved], vec![], vec![], u32::MAX, "");
        let e = &w.journal.in_progress[0];
        assert_eq!(
            (e.offer_id.as_str(), e.group.as_str(), e.completed, e.updated),
            ("", "", false, false)
        );
    }

    /// A saved entry with every field set, for the load's tests.
    fn full(resref: &str, parent: &str, updated: bool) -> JournalEntry {
        JournalEntry {
            resref: resref.into(),
            parent: parent.into(),
            group: "grp".into(),
            completed: true,
            title: Some(5),
            text: Some(6),
            updated,
            area: "area".into(),
            offer_id: "offer".into(),
        }
    }

    /// `Journal::ReadFromSave` (0x006F7290): a saved active entry goes through `UpdateEntry` (0x006F77BA) with all nine of its
    /// saved fields. A new entry is filed with them as saved, its Updated (0x409C) not forced: false stays false.
    #[test]
    fn journal_read_from_save_files_an_active_entry_as_saved() {
        let mut w = World::default();
        let mut f = crate::scripting::delivery::functions(&mut w);
        read_from_save(&mut f, vec![full("q", "", false)], vec![], vec![], u32::MAX, "q");
        assert_eq!(w.journal.in_progress, [full("q", "", false)]);
        assert!(w.journal.completed.is_empty());
    }

    /// `Journal::ReadFromSave` (0x006F7290): a saved completed entry goes through `UpdateEntry` with Updated 1 (0x006F7B16), then
    /// `CompletePlot(resref, false)` (0x006F7B2B). Its descendants already in the active list go with it, Updated cleared, and
    /// no event is queued.
    #[test]
    fn journal_read_from_save_completes_a_saved_completed_entry() {
        let mut w = World::default();
        let mut f = crate::scripting::delivery::functions(&mut w);
        read_from_save(
            &mut f,
            vec![full("part", "q", true)],
            vec![full("q", "", false)],
            vec![],
            u32::MAX,
            "",
        );
        assert!(w.journal.in_progress.is_empty());
        let moved: Vec<(&str, bool)> = w
            .journal
            .completed
            .iter()
            .map(|e| (e.resref.as_str(), e.updated))
            .collect();
        assert_eq!(moved, [("part", false), ("q", false)]);
        assert!(w.queue.is_empty());
    }

    /// `Journal::ReadFromSave` (0x006F7290): a saved third-list entry is re-added by `AddEntry` (0x006F7DB0) with resref, title,
    /// text, parent, area tag (0x4080, +0x110 at 0x006F1DAB) and offer alone (0x006F1CF0). Completed (0x408B), the group (0x408C)
    /// and Updated (0x409C) are never read there: they are the constructor's false, "" and false, whatever the save holds.
    #[test]
    fn journal_read_from_save_re_adds_the_third_list_by_its_six_fields() {
        let mut w = World::default();
        let mut f = crate::scripting::delivery::functions(&mut w);
        read_from_save(
            &mut f,
            vec![],
            vec![],
            vec![full("part", "missing", true)],
            u32::MAX,
            "",
        );
        assert_eq!(
            w.journal.orphans,
            [JournalEntry {
                completed: false,
                updated: false,
                group: String::new(),
                ..full("part", "missing", true)
            }]
        );
    }

    /// `Journal::ReadFromSave` (0x006F7290) loads the third list (0x006F7BCC) after the active one (0x006F7510): a saved active
    /// quest's sweep (`UpdateEntry` 0x006F5040) finds the list still empty, so the saved part stays in the third list.
    #[test]
    fn journal_read_from_save_loads_the_third_list_after_the_active() {
        let mut w = World::default();
        let mut f = crate::scripting::delivery::functions(&mut w);
        read_from_save(
            &mut f,
            vec![full("q", "", false)],
            vec![],
            vec![full("part", "q", false)],
            u32::MAX,
            "",
        );
        let active: Vec<&str> = w.journal.in_progress.iter().map(|e| e.resref.as_str()).collect();
        let bare: Vec<&str> = w.journal.orphans.iter().map(|e| e.resref.as_str()).collect();
        assert_eq!(active, ["q"]);
        assert_eq!(bare, ["part"]);
    }

    /// `Journal::ReadFromSave` (0x006F7290) calls `SetActivePlot` with the saved resref last (0x006F81F5). It overrides the first
    /// quest that filing marked: a saved second quest is marked, and a saved "" or a resref not listed leaves none marked.
    #[test]
    fn journal_read_from_save_marks_the_saved_resref_last() {
        let load = |marked: &str| {
            let mut w = World::default();
            let mut f = crate::scripting::delivery::functions(&mut w);
            read_from_save(
                &mut f,
                vec![full("a", "", false), full("b", "", false)],
                vec![],
                vec![],
                u32::MAX,
                marked,
            );
            w.journal.active_quest
        };
        assert_eq!(load("b"), "b");
        assert_eq!(load(""), "");
        assert_eq!(load("not_listed"), "");
    }

    /// The marked quest is always one in the active list or none (SetActivePlot 0x006F4080).
    #[test]
    fn the_active_plot_is_a_listed_one_or_none() {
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

    /// A talk table for the name tests: ids 1 and 3 are both "Bandits", 2 is "Wolves", 8 is an empty string.
    fn names() -> crate::test_support::Strings {
        crate::test_support::Strings::default()
            .string(1, "Bandits")
            .string(3, "Bandits")
            .string(2, "Wolves")
            .string(8, "")
    }

    /// An entry of this resref and name id, with this journal text.
    fn named(resref: &str, title: Option<u32>, text: u32) -> JournalEntry {
        JournalEntry {
            resref: resref.into(),
            title,
            text: Some(text),
            ..Default::default()
        }
    }

    /// `key` filed through `Journal::UpdateEntry` (0x006F5040) into a journal holding
    /// `active` and `completed`; the journal afterwards.
    fn update(active: Vec<JournalEntry>, completed: Vec<JournalEntry>, key: JournalEntry) -> Journal {
        let mut w = World::default();
        w.journal.in_progress = active;
        w.journal.completed = completed;
        let data = names();
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        f.update_entry(key);
        w.journal
    }

    /// The texts of the active list, in order.
    fn texts(j: &Journal) -> Vec<Option<u32>> {
        j.in_progress.iter().map(|e| e.text).collect()
    }

    /// `Journal::FindEntryIndexByName` (0x006EB9B0) scans from the front and answers the first match (006eba2a MOV EAX,ESI):
    /// of two listed entries of the key's name, only the first takes the text and is marked updated.
    #[test]
    fn find_entry_index_by_name_answers_the_first_match() {
        let j = update(
            vec![named("a", Some(2), 0), named("b", Some(1), 0), named("c", Some(1), 0)],
            vec![],
            named("k", Some(1), 7),
        );
        assert_eq!(texts(&j), [Some(0), Some(7), Some(0)]);
        let updated: Vec<bool> = j.in_progress.iter().map(|e| e.updated).collect();
        assert_eq!(updated, [false, true, false]);
    }

    /// No entry of the name, or an empty list, is -1 (006eb9d6 JBE, 006eba22 OR EAX,-1): UpdateEntry files the key anew.
    #[test]
    fn find_entry_index_by_name_no_match_is_none() {
        let j = update(vec![], vec![], named("k", Some(1), 7));
        assert_eq!(texts(&j), [Some(7)]);
        let j = update(vec![named("a", Some(2), 0)], vec![], named("k", Some(1), 7));
        assert_eq!(texts(&j), [Some(0), Some(7)]);
    }

    /// `LocString::operator==` (0x004D1F00): with the key's id set and neither a literal text, the ids alone decide
    /// (004d1f19 CMP EAX,[ECX+4] / JNZ false): ids 1 and 3 share the text "Bandits" and still differ.
    #[test]
    fn loc_string_eq_different_ids_of_one_text_differ() {
        let j = update(vec![named("a", Some(3), 0)], vec![], named("a", Some(1), 7));
        assert_eq!(texts(&j), [Some(0), Some(7)]);
    }

    /// `LocString::operator==` (0x004D1F00): a key with no id (-1, 004d1f08) or a literal text (+0x26) is compared by text
    /// (004d1f2c..004d1f4a). A name without text is its resref, so the same resref matches and another does not; an id whose
    /// string is empty is such a literal too.
    #[test]
    fn loc_string_eq_names_without_text_compare_their_resrefs() {
        let j = update(vec![named("q", None, 0)], vec![], named("q", None, 7));
        assert_eq!(texts(&j), [Some(7)]);
        let j = update(vec![named("q", None, 0)], vec![], named("r", None, 7));
        assert_eq!(texts(&j), [Some(0), Some(7)]);
        let j = update(vec![named("q", Some(8), 0)], vec![], named("q", None, 7));
        assert_eq!(texts(&j), [Some(7)]);
    }

    /// `LocString::operator==` (0x004D1F00): an entry named by id against a literal key is a compare of texts (the +0x26 test
    /// at 004d1f13): the id's text "Bandits" matches a key whose literal text is "Bandits" and no other.
    #[test]
    fn loc_string_eq_an_id_against_a_literal_compares_texts() {
        let j = update(vec![named("a", Some(1), 0)], vec![], named("Bandits", None, 7));
        assert_eq!(texts(&j), [Some(7)]);
        let j = update(vec![named("a", Some(1), 0)], vec![], named("Wolves", None, 7));
        assert_eq!(texts(&j), [Some(0), Some(7)]);
    }

    /// `Journal::UpdateEntry` (0x006F5040) asks CompletedPlots first (`LEA EAX,[EBX+0x74]` then `CALL 0x006eb9b0`, JNZ
    /// 0x006f5369 on a find): a key whose name is completed is not filed, and the completed entry keeps its text.
    #[test]
    fn update_entry_leaves_a_completed_name_alone() {
        let j = update(vec![], vec![named("a", Some(1), 0)], named("k", Some(1), 7));
        assert!(j.in_progress.is_empty());
        assert_eq!(j.completed[0].text, Some(0));
        assert!(!j.completed[0].updated);
        assert_eq!(j.active_quest, "", "no SetActivePlot");
    }

    /// `Journal::UpdateEntry` (0x006F5040): a name in CompletedPlots returns before anything (JNZ 0x006f5369), the sweep too:
    /// a part held for that resref stays in the third list.
    #[test]
    fn update_entry_a_completed_name_sweeps_nothing() {
        let mut w = World::default();
        w.journal.completed = vec![entry("q", "")];
        let mut held = entry("part", "");
        held.parent = "q".into();
        w.journal.orphans = vec![held.clone()];
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.update_entry(entry("q", ""));
        assert!(w.journal.in_progress.is_empty());
        assert_eq!(w.journal.orphans, [held]);
    }

    /// `Journal::UpdateEntry` (0x006F5040): a name in PlotList has that entry's text (+0xB4, 006f50d7) and Updated (+0x170,
    /// `006f50e8 PUSH 0x1`) set and nothing else: its resref, parent, area and offer stay, no entry is added, and no part is swept
    /// (the jump to 0x006f535f passes the sweep).
    #[test]
    fn update_entry_a_listed_name_takes_the_text_alone() {
        let listed = JournalEntry {
            area: "area_a".into(),
            offer_id: "offer_a".into(),
            ..named("a", Some(1), 0)
        };
        let mut w = World::default();
        w.journal.in_progress = vec![listed.clone()];
        let mut held = entry("part", "");
        held.parent = "k".into();
        w.journal.orphans = vec![held];
        let data = names();
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&data);
        let key = JournalEntry {
            area: "area_k".into(),
            offer_id: "offer_k".into(),
            parent: "elsewhere".into(),
            ..named("k", Some(1), 7)
        };
        f.update_entry(key);
        assert_eq!(
            w.journal.in_progress,
            [JournalEntry {
                text: Some(7),
                updated: true,
                ..listed
            }]
        );
        assert_eq!(resrefs(&w.journal.orphans), ["part"]);
    }

    /// `Journal::UpdateEntry` (0x006F5040): a new entry takes the resref (+0x58), name (+0x80), text (+0xB4), area tag (+0x110),
    /// group (+0x148), completed (+0x138), Updated (+0x170) and offer (+0x180) as given (006f5115..006f51cd).
    #[test]
    fn update_entry_files_a_new_entry_with_the_fields_given() {
        let given = JournalEntry {
            resref: "q".into(),
            group: "grp".into(),
            completed: true,
            title: Some(5),
            text: Some(6),
            updated: true,
            area: "area".into(),
            offer_id: "offer".into(),
            ..Default::default()
        };
        let mut w = World::default();
        crate::scripting::delivery::functions(&mut w).update_entry(given.clone());
        assert_eq!(w.journal.in_progress, [given]);
    }

    /// `Journal::UpdateEntry` (0x006F5040): a parent named and in PlotGroups (0x006EBAC0, ignoring case) is the new entry's group
    /// (+0x148, 006f51ed) in place of the group given (set before it at 006f5185) and its parent (+0xE8) stays "", and the
    /// group found (`FindGroup` 0x006F13B0) takes an id (`AssignIdIfUnset` at 0x006F5200).
    #[test]
    fn update_entry_a_parent_in_plot_groups_is_the_group() {
        let mut w = World::default();
        w.journal.add_plot_group("Grp", 0);
        let mut quest = entry("q", "given");
        quest.parent = "grp".into();
        crate::scripting::delivery::functions(&mut w).update_entry(quest);
        let e = &w.journal.in_progress[0];
        assert_eq!((e.parent.as_str(), e.group.as_str()), ("", "grp"));
        assert_eq!(
            w.journal.groups[0].priority, 0,
            "the first id after g_plotGroupLastId's unset start"
        );
    }

    /// `Journal::UpdateEntry` (0x006F5040): a parent not in PlotGroups is kept (`006f5207 MOV EDX,[ESI+0xe8]`) with the group
    /// given, and no parent at all (`006f51d7 JZ 0x006f5218`) keeps the group given too; neither numbers a group, even the one
    /// given (AssignIdIfUnset is reached at 0x006F5200 alone).
    #[test]
    fn update_entry_only_a_group_parent_numbers_a_group() {
        let mut w = World::default();
        w.journal.add_plot_group("grp", 0);
        let mut under_quest = entry("part", "grp");
        under_quest.parent = "quest".into();
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.update_entry(under_quest);
        f.update_entry(entry("q", "grp"));
        let filed: Vec<(&str, &str, &str)> = w
            .journal
            .in_progress
            .iter()
            .map(|e| (e.resref.as_str(), e.parent.as_str(), e.group.as_str()))
            .collect();
        assert_eq!(filed, [("part", "quest", "grp"), ("q", "", "grp")]);
        assert_eq!(
            w.journal.groups[0].priority,
            crate::world::plots::journal::PLOT_GROUP_UNSET
        );
    }

    /// `Journal::UpdateEntry` (0x006F5040): with no plot marked (+0xD8 null, 006f5238) the new entry's resref is marked
    /// (SetActivePlot 0x006F4080); a later entry leaves the mark where it is.
    #[test]
    fn update_entry_marks_the_first_entry_filed_with_none_marked() {
        let mut w = World::default();
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.update_entry(entry("a", ""));
        f.update_entry(entry("b", ""));
        assert_eq!(w.journal.active_quest, "a");
    }

    /// `Journal::UpdateEntry` (0x006F5040): a third-list part whose parent is the new resref, ignoring case (0x004C0A50 at
    /// 006f52a5), is filed by UpdateEntry again with its own resref, name, text, parent, area tag and offer but the group ""
    /// (006f52c5), completed 0 (006f52c0) and Updated 1 (006f52bb), and taken off the list; a part of another parent stays.
    #[test]
    fn update_entry_sweeps_a_part_with_the_sweeps_own_flags() {
        let held = JournalEntry {
            resref: "part".into(),
            parent: "Q".into(),
            group: "held_group".into(),
            completed: true,
            title: Some(5),
            text: Some(6),
            updated: false,
            area: "area".into(),
            offer_id: "offer".into(),
        };
        let mut other = entry("other", "");
        other.parent = "r".into();
        let mut w = World::default();
        w.journal.orphans = vec![held.clone(), other.clone()];
        crate::scripting::delivery::functions(&mut w).update_entry(entry("q", ""));
        assert_eq!(resrefs(&w.journal.in_progress), ["q", "part"]);
        assert_eq!(
            w.journal.in_progress[1],
            JournalEntry {
                group: String::new(),
                completed: false,
                updated: true,
                ..held
            }
        );
        assert_eq!(w.journal.orphans, [other]);
    }

    /// `Journal::UpdateEntry` (0x006F5040): a swept part is taken off the third list after its own UpdateEntry (0x006F533C)
    /// whatever that did: one whose name is in PlotList updates that entry (no second one), one in CompletedPlots files nothing.
    #[test]
    fn update_entry_a_swept_part_already_named_still_leaves_the_list() {
        let held = |resref: &str, text: u32| {
            let mut e = entry(resref, "");
            e.parent = "q".into();
            e.text = Some(text);
            e
        };
        let mut w = World::default();
        w.journal.in_progress = vec![entry("listed", "")];
        w.journal.completed = vec![entry("done", "")];
        w.journal.orphans = vec![held("listed", 7), held("done", 8)];
        crate::scripting::delivery::functions(&mut w).update_entry(entry("q", ""));
        assert!(w.journal.orphans.is_empty());
        assert_eq!(resrefs(&w.journal.in_progress), ["listed", "q"]);
        assert_eq!(
            (w.journal.in_progress[0].text, w.journal.in_progress[0].updated),
            (Some(7), true)
        );
        assert_eq!(resrefs(&w.journal.completed), ["done"]);
        assert_eq!(w.journal.completed[0].text, None);
    }
}

/// `PlotManager::GetRootPlotName` (0x0075EE60) and `GetRootPlotResRef` (0x0075F160), one walk: from the plot up its parents
/// (each found as `FindPlot` finds a key), the topmost plot that is not a heading names the root; the walk stops at a plot the
/// files lack. What the map's pins are named and marked by (`RebuildPlotDestinations` 0x006F20E0).
mod root {
    use super::*;
    use crate::world::World;

    /// A plot (resref, parent, entry type, name), its GUID "guid_" and its resref.
    type Plot = (&'static str, &'static str, i32, u32);

    #[test]
    fn the_root_is_the_topmost_plot_that_is_not_a_heading() {
        const NONE: (u32, &str) = (u32::MAX, "");
        const HEADING: i32 = PLOT_GROUP_TYPE;
        let cases: [(&str, &[Plot], &str, (u32, &str)); 12] = [
            ("a plot not found has no root", &[("quest", "", 1, 2)], "nowhere", NONE),
            (
                "a plot with no parent is its own root",
                &[("quest", "", 1, 2)],
                "quest",
                (2, "quest"),
            ),
            (
                "a plot named by its GUID gives its resref",
                &[("quest", "", 1, 2)],
                "guid_quest",
                (2, "quest"),
            ),
            (
                "a parent the files lack stops the walk",
                &[("sub", "unloaded", 1, 3)],
                "sub",
                (3, "sub"),
            ),
            (
                "a plot the files lack has no root",
                &[("sub", "unloaded", 1, 3)],
                "unloaded",
                NONE,
            ),
            (
                "a lone heading has no root",
                &[("group", "", HEADING, 1)],
                "group",
                NONE,
            ),
            (
                "the topmost plot is the root, from any plot below it",
                &[("leaf", "mid", 1, 4), ("mid", "top", 1, 5), ("top", "", 3, 6)],
                "leaf",
                (6, "top"),
            ),
            (
                "the topmost plot is the root of the middle one too",
                &[("leaf", "mid", 1, 4), ("mid", "top", 1, 5), ("top", "", 3, 6)],
                "mid",
                (6, "top"),
            ),
            (
                "a heading above a quest leaves the quest the root",
                &[("quest", "group", 1, 2), ("group", "", HEADING, 1)],
                "quest",
                (2, "quest"),
            ),
            (
                "a plot above the heading is the root",
                &[
                    ("quest", "group", 1, 2),
                    ("group", "act", HEADING, 1),
                    ("act", "", 1, 7),
                ],
                "quest",
                (7, "act"),
            ),
            (
                "a parent not found ends the walk with the root as it stands",
                &[("quest", "gone", 1, 2), ("sub", "quest", 1, 3)],
                "sub",
                (2, "quest"),
            ),
            (
                "a plot that is its own parent still ends",
                &[("loop", "loop", 1, 9)],
                "loop",
                (9, "loop"),
            ),
        ];
        for (case, plots, key, (name, resref)) in cases {
            let mut w = World::default();
            crate::test_support::enter_plots(
                &mut w,
                plots.iter().map(|&(resref, parent, entry_type, name)| PlotData {
                    guid: format!("guid_{resref}"),
                    resref: resref.into(),
                    parent: parent.into(),
                    entry_type,
                    name,
                    ..PlotData::default()
                }),
            );
            assert_eq!(w.plots.root_plot(key), (name, resref.to_owned()), "{case}");
        }
    }
}

/// The codex way of a set, the ending flags, the plot script's event, the tutorials' chain, and the stored bits.
mod codex_and_tutorials {
    use super::*;
    use crate::world::World;

    /// plottypes row 5 is a codex type; every string has text.
    struct CodexData;
    impl crate::world::game::Data for CodexData {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == 108 && column == "IsCodex").then(|| i32::from(row == 5))
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn string(&self, _: i32) -> Option<String> {
            Some("text".into())
        }
    }

    /// The plots of [`CodexData`], found by the key a test asks.
    fn codex_data_plot(plot: &str) -> Option<Arc<PlotData>> {
        (plot == "cod_a" || plot == "abc").then(|| {
            Arc::new(PlotData {
                guid: "abc".into(),
                resref: "cod_a".into(),
                entry_type: 5,
                priority: 0,
                flags: vec![PlotFlagData {
                    id: 2,
                    journal: 7,
                    ..Default::default()
                }],
                ..Default::default()
            })
        })
    }

    /// A codex flag set unlocks its entry, leaves it unread, and asks for the banner of a priority-0 plot
    /// (SetPlotFlag's codex path 0x0075FDAA to 0x0075FE1E, UpdateCodexEntry 0x006F42D0).
    #[test]
    fn a_codex_flag_unlocks_its_entry_unread_with_a_banner() {
        let mut w = World::default();
        w.journal.codex = crate::world::codex::Codex::with_groups([5]);
        w.journal.codex.add_codex_entry(5, "cod_a", 1);
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&CodexData);
        enter_known(f.game.world, codex_data_plot, &["cod_a"]);
        f.set_plot_flag("cod_a", 2, true, crate::scripting::value::OBJECT_INVALID, false);
        let c = &w.journal.codex;
        assert!(!c.groups[0].entries[0].locked);
        assert_eq!(c.get_unread_codex_entry_names(), ["cod_a"]);
        assert_eq!(c.pending.len(), 1);
        assert_eq!(c.pending[0].alert, Some(crate::world::codex::CodexAlert::Banner));
    }

    /// `Plots::GetFlagEndsPlot` (0x0075C7D0), as `SetPlotFlag` (0x0075F7E0) asks it: a flag whose PlotFlagEndsPlot (13005) is set
    /// completes its plot (`Journal::CompletePlot` at 0x00760101); one whose byte is 0 leaves it active.
    mod get_flag_ends_plot {
        use super::*;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::world::game::Data;
        use crate::world::plots::journal::JournalEntry;

        /// A quest "quest" (type 1, no parent), its flags 0, 1 and 2 all with journal text, flag 1 alone ending the plot.
        struct Ending;

        impl Data for Ending {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
            fn string(&self, _: i32) -> Option<String> {
                Some("text".into())
            }
        }

        /// The plots of [`Ending`], found by the key a test asks.
        fn ending_plot(plot: &str) -> Option<Arc<PlotData>> {
            (plot == "quest").then(|| {
                Arc::new(PlotData {
                    guid: "quest".into(),
                    resref: "quest".into(),
                    name: 5,
                    entry_type: 1,
                    flags: (0..3)
                        .map(|id| PlotFlagData {
                            id,
                            name: format!("F{id}"),
                            journal: 10 + id as u32,
                            ends_plot: id == 1,
                            ..PlotFlagData::default()
                        })
                        .collect(),
                    ..PlotData::default()
                })
            })
        }

        /// The resrefs of the journal's active and completed lists after setting each flag TRUE in turn.
        fn lists(flags: &[i32]) -> (Vec<String>, Vec<String>) {
            let mut world = World::default();
            let mut f = crate::scripting::delivery::functions(&mut world);
            f.game.tables = Some(&Ending);
            enter_known(f.game.world, ending_plot, &["quest"]);
            for &flag in flags {
                f.set_plot_flag("quest", flag, true, OBJECT_INVALID, false);
            }
            let names = |l: &[JournalEntry]| l.iter().map(|e| e.resref.clone()).collect::<Vec<_>>();
            (names(&world.journal.in_progress), names(&world.journal.completed))
        }

        #[test]
        fn a_flag_that_ends_the_plot_completes_it() {
            assert_eq!(lists(&[0, 1]), (vec![], vec!["quest".to_owned()]));
        }

        #[test]
        fn a_flag_that_does_not_end_the_plot_leaves_it_active() {
            assert_eq!(lists(&[0, 2]), (vec!["quest".to_owned()], vec![]));
        }
    }

    /// `Plots::RunPlotScript` (0x0075BEA0), reached through `GetPlotFlag` (0x0075EA60) and `SetPlotFlag` (0x0075F7E0): the plot's
    /// script run as the controlled creature on the event it builds, its answer the script's integer return, not 0.
    mod run_plot_script {
        use super::*;
        use crate::math::Vec3;
        use crate::scripting::commands::names::{
            GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_INTEGER, GET_EVENT_OBJECT, GET_EVENT_STRING,
            GET_EVENT_TYPE, INT_TO_STRING, OBJECT_TO_STRING, PRINT_STRING,
        };
        use crate::scripting::events::Scripts;
        use crate::scripting::machine::{Op, Script};
        use crate::scripting::value::OBJECT_INVALID;
        use crate::world::state::object::ObjectType;
        use std::collections::HashMap;

        /// The scripts by name.
        struct Table(HashMap<String, Arc<Script>>);

        impl Scripts for Table {
            fn load(&mut self, name: &str) -> Option<Arc<Script>> {
                self.0.get(name).cloned()
            }
        }

        const PROBE_GUID: &str = "0123456789ABCDEF0123456789ABCDEF";
        /// The probe plot's entry type.
        const PROBE_TYPE: i32 = 7;

        /// Plots by resref: "probe" (script "probe", file words with flag 3 set, flags 3, 127, 128 and 300), and one plot per
        /// answering script ("ret0", "ret5", "retnone", "retfloat", "missing"), each script named as its plot, flag 256; and
        /// "silent", with no script, file words with flag 3 set, flags 3 and 300.
        fn probe_plots() -> crate::test_support::Plots {
            let flag = |id| PlotFlagData {
                id,
                name: format!("F{id}"),
                journal: u32::MAX,
                ..PlotFlagData::default()
            };
            let plot = |guid: &str, resref: &str, entry_type, stored, flags: Vec<i32>| PlotData {
                guid: guid.into(),
                resref: resref.into(),
                name: u32::MAX,
                script: if resref == "silent" {
                    String::new()
                } else {
                    resref.into()
                },
                entry_type,
                stored,
                flags: flags.into_iter().map(flag).collect(),
                ..PlotData::default()
            };
            let mut plots = crate::test_support::Plots::default().plot(plot(
                PROBE_GUID,
                "probe",
                PROBE_TYPE,
                [1 << 3, 0, 0, 0],
                vec![3, 127, 128, 300],
            ));
            for answering in ["ret0", "ret5", "retnone", "retfloat", "missing"] {
                plots = plots.plot(plot(answering, answering, 1, [0; 4], vec![256]));
            }
            plots.plot(plot("silent", "silent", 1, [1 << 3, 0, 0, 0], vec![3, 300]))
        }

        fn int(i: i32) -> Op {
            Op::Const(Value::Int(i))
        }

        fn action(command: u16, args: u8) -> Op {
            Op::Action { command, args }
        }

        /// probe: prints its event's type, creator, OBJECT_SELF, strings 0 and 1, ints 1 to 5 and object 0; returns nothing.
        fn probe() -> Script {
            let ev = || action(GET_CURRENT_EVENT, 0);
            let mut ops = vec![
                int(0),
                ev(),
                action(GET_EVENT_TYPE, 1),
                action(INT_TO_STRING, 1),
                action(PRINT_STRING, 2),
            ];
            ops.extend([
                int(0),
                ev(),
                action(GET_EVENT_CREATOR, 1),
                action(OBJECT_TO_STRING, 1),
                action(PRINT_STRING, 2),
            ]);
            ops.extend([
                int(0),
                Op::SelfObject,
                action(OBJECT_TO_STRING, 1),
                action(PRINT_STRING, 2),
            ]);
            for i in 0..2 {
                ops.extend([
                    int(0),
                    int(i),
                    ev(),
                    action(GET_EVENT_STRING, 2),
                    action(PRINT_STRING, 2),
                ]);
            }
            for i in 1..=5 {
                ops.extend([
                    int(0),
                    int(i),
                    ev(),
                    action(GET_EVENT_INTEGER, 2),
                    action(INT_TO_STRING, 1),
                    action(PRINT_STRING, 2),
                ]);
            }
            ops.extend([
                int(0),
                int(0),
                ev(),
                action(GET_EVENT_OBJECT, 2),
                action(OBJECT_TO_STRING, 1),
                action(PRINT_STRING, 2),
                Op::Retn,
            ]);
            Script::assemble("probe", ops)
        }

        fn scripts() -> Table {
            let returning = |name: &str, ops: Vec<Op>| (name.to_owned(), Arc::new(Script::assemble(name, ops)));
            Table(
                [
                    ("probe".to_owned(), Arc::new(probe())),
                    returning("ret0", vec![int(0), Op::Retn]),
                    returning("ret5", vec![int(5), Op::Retn]),
                    returning("retnone", vec![Op::Retn]),
                    returning("retfloat", vec![Op::Const(Value::Float(0.0)), Op::Retn]),
                ]
                .into_iter()
                .collect(),
            )
        }

        /// A world of the hero, controlled, and an owner creature.
        fn world() -> (World, u32) {
            let mut world = World::default();
            probe_plots().enter(&mut world);
            let owner = world.add(ObjectType::Creature, "owner", "owner", OBJECT_INVALID, Vec3::ZERO);
            (world, owner)
        }

        /// What `run` printed, the world given its scripts and plots.
        fn printed(world: &mut World, run: impl FnOnce(&mut Functions<'_>)) -> Vec<String> {
            let mut scripts = scripts();
            let mut f = crate::scripting::delivery::functions(world);
            f.game.scripts = Some(&mut scripts);
            run(&mut f);
            f.game.take_printed()
        }

        /// The answer to GetPlotFlag of a defined flag of a plot whose script is `plot`.
        fn answer(plot: &str) -> bool {
            let (mut world, owner) = world();
            let mut scripts = scripts();
            let mut f = crate::scripting::delivery::functions(&mut world);
            f.game.scripts = Some(&mut scripts);
            f.plot_flag(plot, 256, owner, false)
        }

        #[test]
        fn with_no_controlled_creature_nothing_runs_and_the_answer_is_true() {
            let (mut world, owner) = world();
            world.party_state.selection.put(&[]);
            let mut got = None;
            let log = printed(&mut world, |f| {
                got = Some(f.plot_flag("ret0", 256, owner, false));
                f.plot_flag("probe", 300, owner, false);
            });
            assert_eq!(got, Some(true), "ret0 would answer false had it run");
            assert!(log.is_empty(), "{log:?}");
        }

        #[test]
        fn the_script_runs_as_the_controlled_creature_on_an_event_it_created() {
            let (mut world, owner) = world();
            let a = world.add(ObjectType::Creature, "a", "a", OBJECT_INVALID, Vec3::ZERO);
            world.party_state.selection.put(&[a]);
            let log = printed(&mut world, |f| {
                f.plot_flag("probe", 300, owner, false);
            });
            assert_eq!(log[..3], [GET_PLOT.to_string(), a.to_string(), a.to_string()]);
            let log = printed(&mut world, |f| f.set_plot_flag("probe", 300, true, owner, false));
            assert_eq!(log[..3], [SET_PLOT.to_string(), a.to_string(), a.to_string()]);
        }

        #[test]
        fn string_0_is_the_guid_and_string_1_the_resref() {
            let (mut world, owner) = world();
            let log = printed(&mut world, |f| {
                f.plot_flag("probe", 300, owner, false);
            });
            assert_eq!(log[3..5], [PROBE_GUID, "probe"]);
        }

        #[test]
        fn ints_1_to_3_are_the_flag_the_new_value_and_the_old() {
            let (mut world, owner) = world();
            // Flag 3 is set in the file: set FALSE, the old value 1 and the new 0.
            let log = printed(&mut world, |f| f.set_plot_flag("probe", 3, false, owner, true));
            assert_eq!(log[5..8], ["3", "0", "1"]);
            // Set TRUE again: the old value 0 and the new 1.
            let log = printed(&mut world, |f| f.set_plot_flag("probe", 3, true, owner, true));
            assert_eq!(log[5..8], ["3", "1", "0"]);
        }

        #[test]
        fn int_4_is_whether_the_flag_is_past_127() {
            let (mut world, owner) = world();
            let log = printed(&mut world, |f| {
                f.plot_flag("probe", FIRST_DEFINED - 1, owner, true);
                f.plot_flag("probe", FIRST_DEFINED, owner, false);
            });
            assert_eq!((log[8].as_str(), log[11 + 8].as_str()), ("0", "1"));
        }

        #[test]
        fn int_5_is_the_entry_type_and_object_0_the_owner() {
            let (mut world, owner) = world();
            let log = printed(&mut world, |f| {
                f.plot_flag("probe", 300, owner, false);
            });
            assert_eq!(log[9..11], [PROBE_TYPE.to_string(), owner.to_string()]);
        }

        #[test]
        fn the_answer_is_the_integer_returned_not_0() {
            assert!(!answer("ret0"));
            assert!(answer("ret5"));
        }

        /// GetReturnInteger (0x00A2D1B0) answers only for an integer returned: nothing, a float, or a script not run leaves -1.
        #[test]
        fn no_integer_returned_answers_true() {
            assert!(answer("retnone"));
            assert!(answer("retfloat"));
            assert!(answer("missing"));
        }

        /// `PlotManager::GetPlotFlag` (0x0075EA60): a stored flag (below 128, signed) is the kept bit, the script run first only with
        /// runScript and a script; a defined flag is the script's answer, run always, false with no script; no plot is false.
        mod get_plot_flag {
            use super::*;

            /// What `plot_flag(plot, flag, owner, call_script)` answers, and what the scripts printed meanwhile.
            fn read(plot: &str, flag: i32, call_script: bool) -> (bool, Vec<String>, u32) {
                let (mut world, owner) = world();
                let mut got = false;
                let log = printed(&mut world, |f| got = f.plot_flag(plot, flag, owner, call_script));
                (got, log, owner)
            }

            #[test]
            fn a_plot_not_found_is_false_and_runs_nothing() {
                assert!(!read("nowhere", 3, true).0);
                let (got, log, _) = read("nowhere", 300, true);
                assert!(!got);
                assert!(log.is_empty(), "{log:?}");
            }

            /// An entry with resource index -1 (0x0075EAA8): its kept words read, no script; a defined flag false.
            #[test]
            fn a_plot_without_its_resource_reads_its_kept_words_and_runs_no_script() {
                let (mut world, owner) = world();
                world.plots.load(&[("unloaded".to_owned(), [1 << 3, 0, 0, 0])]);
                let mut got = (false, true, true);
                let log = printed(&mut world, |f| {
                    got = (
                        f.plot_flag("unloaded", 3, owner, true),
                        f.plot_flag("unloaded", 4, owner, true),
                        f.plot_flag("unloaded", 300, owner, true),
                    );
                });
                assert_eq!(got, (true, false, false));
                assert!(log.is_empty(), "{log:?}");
            }

            #[test]
            fn a_stored_flag_is_its_kept_bit() {
                assert!(read("probe", 3, false).0);
                assert!(!read("probe", 4, false).0);
                assert!(read(PROBE_GUID, 3, false).0);
            }

            /// The script runs with GET_PLOT, the flag, value 0 and old value 0 (0x0075ECD0), the owner as object 0; the
            /// probe answers true (it returns nothing), yet the clear flag reads false and the set one true.
            #[test]
            fn a_stored_flag_with_run_script_runs_the_script_and_ignores_its_answer() {
                let (got, log, owner) = read("probe", 4, true);
                assert!(!got);
                assert_eq!(log[0], GET_PLOT.to_string());
                assert_eq!(log[5..8], ["4", "0", "0"]);
                assert_eq!(log[10], owner.to_string());
                let (got, log, _) = read("probe", 3, true);
                assert!(got);
                assert_eq!(log[5..8], ["3", "0", "0"], "the old value is 0 even for a set flag");
            }

            #[test]
            fn a_stored_flag_without_run_script_runs_no_script() {
                let (_, log, _) = read("probe", 3, false);
                assert!(log.is_empty(), "{log:?}");
            }

            #[test]
            fn a_stored_flag_of_a_plot_with_no_script_is_its_kept_bit() {
                assert_eq!((read("silent", 3, true).0, read("silent", 4, true).0), (true, false));
                assert!(read("silent", 3, true).1.is_empty());
            }

            #[test]
            fn a_defined_flag_is_the_scripts_answer_run_whatever_run_script_says() {
                assert!(!read("ret0", 256, false).0);
                assert!(!read("ret0", 256, true).0);
                assert!(read("ret5", 256, false).0);
                let (_, log, owner) = read("probe", 300, false);
                assert_eq!(log[0], GET_PLOT.to_string());
                assert_eq!(log[5..8], ["300", "0", "0"]);
                assert_eq!(log[10], owner.to_string());
                // The first defined flag is the script's too.
                assert!(!read("probe", FIRST_DEFINED, false).1.is_empty());
            }

            #[test]
            fn a_defined_flag_of_a_plot_with_no_script_is_false_and_runs_nothing() {
                let (got, log, _) = read("silent", 300, true);
                assert!(!got);
                assert!(log.is_empty(), "{log:?}");
            }

            /// The compare at 0x0075EB5A is signed: a negative flag is a stored one, its script only with runScript, false.
            #[test]
            fn a_negative_flag_is_a_stored_flag() {
                let (got, log, _) = read("probe", -1, true);
                assert!(!got);
                assert_eq!(log[5..9], ["-1", "0", "0", "0"]);
                let (got, log, _) = read("probe", -1, false);
                assert!(!got);
                assert!(log.is_empty(), "{log:?}");
            }
        }

        /// `PlotManager::SetPlotFlag` (0x0075F7E0)'s script calls: a stored flag's only with callScript and a script, its old
        /// value as kept (0x0075FA43); a defined flag's always, its old value 0 (0x0075F995), and nothing stored.
        mod set_plot_flag {
            use super::*;

            #[test]
            fn a_stored_flag_with_call_script_tells_the_script_first_with_its_old_value() {
                let (mut world, owner) = world();
                let log = printed(&mut world, |f| f.set_plot_flag("probe", 3, false, owner, true));
                assert_eq!(log[0], SET_PLOT.to_string());
                assert_eq!(log[5..8], ["3", "0", "1"]);
                assert_eq!(log[10], owner.to_string());
                // Without callScript no script runs, and the value is kept all the same.
                let mut got = true;
                let log = printed(&mut world, |f| {
                    f.set_plot_flag("probe", 3, true, owner, false);
                    got = f.game.world.plots.stored_flag(PROBE_GUID, 3);
                });
                assert!(log.is_empty(), "{log:?}");
                assert!(got);
                // A plot with no script is told nothing, even with callScript, and keeps the value.
                let mut got = true;
                let log = printed(&mut world, |f| {
                    f.set_plot_flag("silent", 3, false, owner, true);
                    got = f.plot_flag("silent", 3, owner, false);
                });
                assert!(log.is_empty(), "{log:?}");
                assert!(!got);
            }

            #[test]
            fn a_defined_flag_tells_the_script_always_with_old_value_0_and_keeps_nothing() {
                let (mut world, owner) = world();
                let before = world.plots.find(PROBE_GUID).map(|e| e.flags());
                let mut words = None;
                let log = printed(&mut world, |f| {
                    f.set_plot_flag("probe", 300, true, owner, false);
                    words = f.game.world.plots.find(PROBE_GUID).map(|e| e.flags());
                });
                assert_eq!(log.len(), 11, "{log:?}");
                assert_eq!(log[0], SET_PLOT.to_string());
                assert_eq!(log[5..9], ["300", "1", "0", "1"]);
                assert_eq!(words, before, "nothing was stored for the plot");
                // A plot with no script: nothing runs.
                let log = printed(&mut world, |f| f.set_plot_flag("silent", 300, true, owner, true));
                assert!(log.is_empty(), "{log:?}");
            }
        }
    }

    /// `Plots::IsTutorialType` (0x0075BCF0), reached as `PlotManager::SetPlotFlag` (0x0075F7E0) reaches it: plottypes' (108,
    /// `PUSH 0x6c` at 0x0075BD00) IsTutorial cell of the entry type's row, non-zero a tutorial type (`SETNZ AL` at 0x0075BD27),
    /// zero or no row not one (the 0 stored at 0x0075BCF6 stands).
    mod is_tutorial_type {
        use super::*;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::world::game::Data;

        /// IsTutorial 2: a tutorial type of a value other than 1.
        const TUTORIAL_TWO: i32 = 20;
        /// IsTutorial 0.
        const NOT_TUTORIAL: i32 = 21;
        /// No row in plottypes.
        const NO_ROW: i32 = 22;
        /// A codex type with IsTutorial 1.
        const CODEX_TUTORIAL: i32 = 30;
        /// A codex type with IsTutorial 0.
        const CODEX_PLAIN: i32 = 31;

        /// plottypes as above; every string has text; a plot is named for its entry type, with one stored flag, 0.
        struct Types;

        impl Data for Types {
            fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
                if table != PLOT_TYPES {
                    return None;
                }
                match (column, row) {
                    ("IsTutorial", TUTORIAL_TWO) => Some(2),
                    ("IsTutorial", NOT_TUTORIAL | CODEX_PLAIN) => Some(0),
                    ("IsTutorial", CODEX_TUTORIAL) => Some(1),
                    ("IsCodex", CODEX_TUTORIAL | CODEX_PLAIN) => Some(1),
                    ("IsCodex", TUTORIAL_TWO | NOT_TUTORIAL) => Some(0),
                    _ => None,
                }
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
            fn string(&self, _: i32) -> Option<String> {
                Some("text".into())
            }
        }

        /// The plots of [`Types`], found by the key a test asks.
        fn type_plot(plot: &str) -> Option<Arc<PlotData>> {
            let entry_type: i32 = plot.parse().ok()?;
            Some(Arc::new(PlotData {
                guid: plot.into(),
                resref: plot.into(),
                name: 7,
                entry_type,
                flags: vec![PlotFlagData {
                    id: 0,
                    name: "F0".into(),
                    journal: 9,
                    ..PlotFlagData::default()
                }],
                ..PlotData::default()
            }))
        }

        /// The tutorial pages after setting flag 0 of the plot of `entry_type` TRUE.
        fn pages(entry_type: i32) -> usize {
            let mut world = World::default();
            let mut f = crate::scripting::delivery::functions(&mut world);
            f.game.tables = Some(&Types);
            enter_known(f.game.world, type_plot, &["20", "21", "22", "30", "31"]);
            f.set_plot_flag(&entry_type.to_string(), 0, true, OBJECT_INVALID, false);
            world.interface.tutorials.entries.len()
        }

        #[test]
        fn a_non_zero_is_tutorial_cell_is_a_tutorial_type() {
            assert_eq!(pages(TUTORIAL_TWO), 1);
        }

        #[test]
        fn a_zero_is_tutorial_cell_is_not_a_tutorial_type() {
            assert_eq!(pages(NOT_TUTORIAL), 0);
        }

        #[test]
        fn a_type_with_no_plottypes_row_is_not_a_tutorial_type() {
            assert_eq!(pages(NO_ROW), 0);
        }

        /// The codex path's UpdateCodexEntry (0x006F42D0) is given notify = !IsTutorialType: a tutorial codex plot's entry
        /// raises no alert, a plain one's raises the banner (priority 0, newly unlocked).
        #[test]
        fn a_tutorial_codex_plot_updates_its_entry_without_notify() {
            let alerts = |entry_type: i32| {
                let mut world = World::default();
                world.journal.codex = crate::world::codex::Codex::with_groups([entry_type]);
                let resref = entry_type.to_string();
                world.journal.codex.add_codex_entry(entry_type, &resref, 1);
                let mut f = crate::scripting::delivery::functions(&mut world);
                f.game.tables = Some(&Types);
                enter_known(f.game.world, type_plot, &["20", "21", "22", "30", "31"]);
                f.set_plot_flag(&resref, 0, true, OBJECT_INVALID, false);
                let c = &world.journal.codex;
                assert!(!c.groups[0].entries[0].locked, "type {entry_type} unlocks its entry");
                c.pending.iter().map(|u| u.alert).collect::<Vec<_>>()
            };
            assert!(alerts(CODEX_TUTORIAL).is_empty());
            assert_eq!(alerts(CODEX_PLAIN), [Some(crate::world::codex::CodexAlert::Banner)]);
        }
    }

    /// `PlotManager::HasFlag` (0x0075F640), reached as `SetPlotFlag`'s tutorial chain reaches it (the call at 0x007601B2): a plot
    /// found with its resource has a flag where `FindFlagStruct` finds it in its list; flag + 1 is set next only where it has it.
    mod has_flag {
        use super::*;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::world::game::Data;

        /// A plottypes row with IsTutorial 1.
        const TUTORIAL: i32 = 40;

        /// Tutorial plots whose flag lists are, by resref: "chain" 0, 1, 2, 4; "gap" 0, 2; "shuffled" 2, 0, 1.
        struct Tutorials;

        impl Data for Tutorials {
            fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
                (table == PLOT_TYPES && column == "IsTutorial" && row == TUTORIAL).then_some(1)
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
            fn string(&self, _: i32) -> Option<String> {
                Some("text".into())
            }
        }

        /// The plots of [`Tutorials`], found by the key a test asks.
        fn tutorial_plot(plot: &str) -> Option<Arc<PlotData>> {
            let ids: &[i32] = match plot {
                "chain" => &[0, 1, 2, 4],
                "gap" => &[0, 2],
                "shuffled" => &[2, 0, 1],
                _ => return None,
            };
            Some(Arc::new(PlotData {
                guid: plot.into(),
                resref: plot.into(),
                name: 7,
                entry_type: TUTORIAL,
                flags: ids
                    .iter()
                    .map(|&id| PlotFlagData {
                        id,
                        name: format!("F{id}"),
                        journal: 9,
                        ..PlotFlagData::default()
                    })
                    .collect(),
                ..PlotData::default()
            }))
        }

        /// After setting flag 0 of `plot` TRUE: the tutorial pages added, and which of flags 0 to 4 read set.
        fn chain(world: &mut World, plot: &str) -> (usize, Vec<bool>) {
            let mut f = crate::scripting::delivery::functions(world);
            f.game.tables = Some(&Tutorials);
            enter_known(f.game.world, tutorial_plot, &["chain", "gap", "shuffled"]);
            f.set_plot_flag(plot, 0, true, OBJECT_INVALID, false);
            let set = (0..5)
                .map(|flag| f.plot_flag(plot, flag, OBJECT_INVALID, false))
                .collect();
            (world.interface.tutorials.entries.len(), set)
        }

        #[test]
        fn a_plot_not_found_has_no_flag() {
            assert_eq!(chain(&mut World::default(), "nowhere"), (0, vec![false; 5]));
        }

        /// Words kept for a plot with no data (resource index -1, 0x0075F67E): no flag of it is had, so none is set.
        #[test]
        fn a_plot_without_its_resource_has_no_flag() {
            let mut world = World::default();
            world.plots.load(&[("unloaded".to_owned(), [0; 4])]);
            assert_eq!(chain(&mut world, "unloaded"), (0, vec![false; 5]));
        }

        #[test]
        fn a_flag_listed_anywhere_is_had() {
            assert_eq!(
                chain(&mut World::default(), "shuffled"),
                (3, vec![true, true, true, false, false])
            );
        }

        #[test]
        fn a_flag_not_listed_is_not_had_though_the_next_id_is() {
            assert_eq!(
                chain(&mut World::default(), "gap"),
                (1, vec![true, false, false, false, false])
            );
        }

        #[test]
        fn the_tutorial_chain_sets_flags_up_to_the_first_the_plot_lacks() {
            assert_eq!(
                chain(&mut World::default(), "chain"),
                (3, vec![true, true, true, false, false])
            );
        }

        /// With ShowTutorials off (0x00760162 JZ 0x007601A7) no page is added, but the chain is set all the same.
        #[test]
        fn with_show_tutorials_off_the_chain_is_set_without_pages() {
            let mut world = World::default();
            world.interface.tutorials.show = false;
            assert_eq!(chain(&mut world, "chain"), (0, vec![true, true, true, false, false]));
        }
    }

    /// `PlotManager::SetPlotFlag` (0x0075F7E0) works on the plot `FindPlot` found by the caller's key, never looking it up again:
    /// a plot set by a GUID with capitals files its journal entry, story text and tutorial pages, and the tutorial chain's own
    /// call passes that key on (0x007601AE).
    mod set_plot_flag {
        use super::*;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::world::game::Data;

        /// A plottypes row with IsTutorial 1.
        const TUTORIAL: i32 = 40;

        /// Plots found exactly by GUID or resref: "quest" (GUID "QUEST0A", type 1), "story" ("STORY0B", type 2) and "tut"
        /// ("TUT0C", the tutorial type), each of priority 5 with flags 0 and 1, of journal text 20 and 21.
        struct Capitals;

        impl Data for Capitals {
            fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
                (table == PLOT_TYPES && column == "IsTutorial" && row == TUTORIAL).then_some(1)
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
            fn string(&self, id: i32) -> Option<String> {
                Some(format!("text {id}"))
            }
        }

        /// The plots of [`Capitals`], found by the key a test asks.
        fn capitals_plot(plot: &str) -> Option<Arc<PlotData>> {
            let (resref, guid, entry_type, parent) = [
                ("quest", "QUEST0A", 1, ""),
                ("story", "STORY0B", 2, ""),
                ("tut", "TUT0C", TUTORIAL, ""),
                ("part", "PART0D", 1, "away"),
                ("nameless", "NAME0E", 1, ""),
            ]
            .into_iter()
            .find(|p| p.0 == plot || p.1 == plot)?;
            Some(Arc::new(PlotData {
                guid: guid.into(),
                resref: resref.into(),
                name: if resref == "nameless" { u32::MAX } else { 7 },
                entry_type,
                parent: parent.into(),
                priority: 5,
                flags: [0, 1, DEFINED]
                    .into_iter()
                    .map(|id| PlotFlagData {
                        id,
                        name: format!("F{id}"),
                        journal: 20 + id as u32,
                        assists: vec![("door".into(), id != 1)],
                        area_location_tag: format!("area{id}"),
                        offer_id: format!("offer{id}"),
                        ..PlotFlagData::default()
                    })
                    .collect(),
                ..PlotData::default()
            }))
        }

        /// A defined flag each plot has, besides its stored flags 0 and 1.
        const DEFINED: i32 = 200;

        /// The plot destinations take the plot's own GUID as its file has it (`Plots::GetPlotGuid` 0x0075C390 at 0x0075FB00 and
        /// 0x0075FB31), whatever key the caller found the plot by: an assist that advances the plot adds it under its tag, and
        /// one that does not takes that same GUID off, a save's copy of it too.
        #[test]
        fn the_plot_destinations_take_the_plots_own_guid_with_its_case() {
            let mut w = World::default();
            set(&mut w, "quest", 0);
            assert_eq!(
                w.journal.destinations,
                [("door".to_owned(), vec!["QUEST0A".to_owned()])]
            );
            set(&mut w, "quest", 1);
            assert!(w.journal.destinations.is_empty());
            // A destination a save loaded holds the GUID as the exe wrote it.
            let mut w = World::default();
            w.journal.destinations = vec![("door".into(), vec!["QUEST0A".into(), "OTHER".into()])];
            set(&mut w, "quest", 1);
            assert_eq!(w.journal.destinations, [("door".to_owned(), vec!["OTHER".to_owned()])]);
        }

        /// A defined flag's old value is always 0 (`GetStoredFlag` of a flag past 127), so the gate at 0x0075FC78 lets its tail
        /// run on every TRUE set; it is on the other side of the branch at 0x0075F94B from the destinations, and gives none.
        #[test]
        fn a_defined_flags_tail_runs_on_every_true_set_and_points_the_map_nowhere() {
            let mut w = World::default();
            set(&mut w, "quest", DEFINED);
            assert_eq!(w.interface.quest_notices.len(), 1);
            set(&mut w, "quest", DEFINED);
            assert_eq!(w.interface.quest_notices.len(), 2);
            assert_eq!(w.journal.in_progress.len(), 1);
            assert!(w.journal.destinations.is_empty());
        }

        /// The entry `UpdateEntry` files (0x0076003D) carries the plot's resref and name, the flag's text, and the flag's area
        /// location tag and offer id (0x0076000E, 0x00760006), Updated 1 and no group; a later flag gives the listed entry its
        /// text alone (`Journal::UpdateEntry` 0x006F50D7).
        #[test]
        fn a_filed_entry_keeps_the_flags_area_tag_and_offer() {
            let mut w = World::default();
            set(&mut w, "quest", 0);
            assert_eq!(
                w.journal.in_progress,
                [crate::world::plots::journal::JournalEntry {
                    resref: "quest".into(),
                    title: Some(7),
                    text: Some(20),
                    updated: true,
                    area: "area0".into(),
                    offer_id: "offer0".into(),
                    ..Default::default()
                }]
            );
            set(&mut w, "quest", 1);
            assert_eq!(w.journal.in_progress.len(), 1);
            let entry = &w.journal.in_progress[0];
            assert_eq!(
                (entry.text, entry.area.as_str(), entry.offer_id.as_str()),
                (Some(21), "area0", "offer0")
            );
        }

        /// The entry `AddEntry` is given (0x0075FF92 to 0x0075FFC1) for a part whose parent is not listed: resref, name, the
        /// flag's text, the parent, and the flag's area location tag and offer id; Updated stays false.
        #[test]
        fn a_bare_entry_keeps_the_flags_area_tag_and_offer() {
            let mut w = World::default();
            set(&mut w, "part", 1);
            assert!(w.journal.in_progress.is_empty());
            assert_eq!(
                w.journal.orphans,
                [crate::world::plots::journal::JournalEntry {
                    resref: "part".into(),
                    parent: "away".into(),
                    title: Some(7),
                    text: Some(21),
                    area: "area1".into(),
                    offer_id: "offer1".into(),
                    ..Default::default()
                }]
            );
        }

        /// A plot whose PlotName has no text is named by its template resref in its alerts (0x0075FE92 to 0x0075FEAC).
        #[test]
        fn a_plot_whose_name_has_no_text_is_named_by_its_resref() {
            let mut w = World::default();
            set(&mut w, "nameless", 0);
            assert_eq!(w.interface.quest_notices.len(), 1);
            assert_eq!(w.interface.quest_notices[0].name, "nameless");
            assert_eq!(w.interface.quest_notices[0].resref, "nameless");
        }

        /// A plot of an entry type other than 1 and 12 takes the codex path (0x0075FE23 to 0x0075FE28), and one whose type is
        /// no codex type (`IsCodexType` 0x0075BCB0) files nothing there: no journal entry, no alert, no codex update.
        #[test]
        fn a_plot_of_neither_a_quest_nor_a_codex_type_files_nothing() {
            let mut w = World::default();
            set(&mut w, "story", 0);
            assert!(w.journal.in_progress.is_empty() && w.journal.orphans.is_empty());
            assert!(w.interface.quest_notices.is_empty() && w.interface.quest_banners.is_empty());
            assert!(w.journal.codex.pending.is_empty());
            // The flag is kept all the same.
            let mut f = crate::scripting::delivery::functions(&mut w);
            f.game.tables = Some(&Capitals);
            enter_known(
                f.game.world,
                capitals_plot,
                &["quest", "story", "tut", "part", "nameless"],
            );
            assert!(f.plot_flag("story", 0, OBJECT_INVALID, false));
        }

        fn set(world: &mut World, plot: &str, flag: i32) {
            let mut f = crate::scripting::delivery::functions(world);
            f.game.tables = Some(&Capitals);
            enter_known(
                f.game.world,
                capitals_plot,
                &["quest", "story", "tut", "part", "nameless"],
            );
            f.set_plot_flag(plot, flag, true, OBJECT_INVALID, false);
        }

        #[test]
        fn a_plot_set_by_a_guid_with_capitals_files_its_journal_story_and_tutorial() {
            let mut w = World::default();
            set(&mut w, "QUEST0A", 0);
            assert_eq!(
                w.journal
                    .in_progress
                    .iter()
                    .map(|e| e.resref.as_str())
                    .collect::<Vec<_>>(),
                ["quest"]
            );
            assert_eq!(w.interface.quest_notices.len(), 1);
            w.journal.story_plot = "story".into();
            set(&mut w, "STORY0B", 1);
            assert_eq!(w.journal.story_text, 21);
            set(&mut w, "TUT0C", 0);
            assert_eq!(
                w.interface.tutorials.entries.len(),
                2,
                "flag 0's page and, by the chain, flag 1's"
            );
            let mut f = crate::scripting::delivery::functions(&mut w);
            f.game.tables = Some(&Capitals);
            enter_known(
                f.game.world,
                capitals_plot,
                &["quest", "story", "tut", "part", "nameless"],
            );
            assert!(
                f.plot_flag("TUT0C", 1, OBJECT_INVALID, false),
                "the chain set flag 1 by the same key"
            );
        }
    }

    /// `Plots::SetStoredFlag` (0x0075BC40), reached as `PlotManager::SetPlotFlag` (0x0075F7E0) reaches it: flag n is bit n % 32 of
    /// word n / 32 (`AND ECX,0x1f / SHL EDX,CL` and `SHR EAX,0x5`), OR'd in for TRUE (0x0075BC5E), AND'd out for FALSE (0x0075BC64).
    mod set_stored_flag {
        use super::*;
        use crate::scripting::value::OBJECT_INVALID;

        /// One plot, "words", of no script, defining every stored flag, its file's words those given.
        fn words(file: [u32; 4]) -> crate::test_support::Plots {
            crate::test_support::Plots::default().plot(PlotData {
                guid: "words".into(),
                resref: "words".into(),
                name: u32::MAX,
                stored: file,
                flags: (0..FIRST_DEFINED)
                    .map(|id| PlotFlagData {
                        id,
                        name: format!("F{id}"),
                        journal: u32::MAX,
                        ..PlotFlagData::default()
                    })
                    .collect(),
                ..PlotData::default()
            })
        }

        /// The plot's four words after setting each (flag, value) in turn, starting from `file`.
        fn after(file: [u32; 4], sets: &[(i32, bool)]) -> [u32; 4] {
            let mut world = World::default();
            words(file).enter(&mut world);
            let mut f = crate::scripting::delivery::functions(&mut world);
            for &(flag, value) in sets {
                f.set_plot_flag("words", flag, value, OBJECT_INVALID, false);
            }
            world.plots.find("words").map_or([0xDEAD; 4], |e| e.flags().0)
        }

        #[test]
        fn true_sets_bit_flag_mod_32_of_word_flag_div_32() {
            assert_eq!(after([0; 4], &[(37, true)]), [0, 1 << 5, 0, 0]);
            assert_eq!(after([0; 4], &[(0, true)]), [1, 0, 0, 0]);
            assert_eq!(after([0; 4], &[(FIRST_DEFINED - 1, true)]), [0, 0, 0, 1 << 31]);
        }

        #[test]
        fn false_clears_bit_flag_mod_32_of_word_flag_div_32() {
            assert_eq!(
                after([u32::MAX; 4], &[(FIRST_DEFINED - 1, false)]),
                [u32::MAX, u32::MAX, u32::MAX, !(1 << 31)]
            );
            assert_eq!(after([u32::MAX; 4], &[(64, false)]), [u32::MAX, u32::MAX, !1, u32::MAX]);
        }

        #[test]
        fn only_the_flags_own_bit_changes() {
            let file = [0x1234_5678, 0x9ABC_DEF0, 0x0F0F_0F0F, 0xF0F0_F0F0];
            // Flag 40 is bit 8 of word 1, clear in 0x9ABCDEF0; flag 66 is bit 2 of word 2, set in 0x0F0F0F0F.
            assert_eq!(
                after(file, &[(40, true)]),
                [0x1234_5678, 0x9ABC_DFF0, 0x0F0F_0F0F, 0xF0F0_F0F0]
            );
            assert_eq!(
                after(file, &[(66, false)]),
                [0x1234_5678, 0x9ABC_DEF0, 0x0F0F_0F0B, 0xF0F0_F0F0]
            );
        }

        #[test]
        fn setting_a_bit_to_what_it_is_changes_nothing() {
            let file = [0x1234_5678, 0x9ABC_DEF0, 0x0F0F_0F0F, 0xF0F0_F0F0];
            // Flag 3 is set in 0x12345678; flag 96 is clear in 0xF0F0F0F0.
            assert_eq!(after(file, &[(3, true), (3, true)]), file);
            assert_eq!(after(file, &[(96, false), (96, false)]), file);
        }
    }
}
