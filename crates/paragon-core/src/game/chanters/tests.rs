use super::*;
use crate::game::chanters::accept_chanters_quest;
use crate::game::chanters::clear_chanter_board;
use crate::game::chanters::show_chanters;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    GET_CURRENT_EVENT, GET_EVENT_INTEGER, GET_EVENT_OBJECT, INT_TO_STRING, OBJECT_TO_STRING, PRINT_STRING,
};
use crate::scripting::events::Scripts;
use crate::scripting::machine::{Op, Script};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::game::Data;
use crate::world::plots::flags::plot_flag;
use crate::world::plots::journal::JournalEntry;
use crate::world::plots::plot::{PlotData, PlotFlagData};
use crate::world::state::object::ObjectType;
use std::collections::HashMap;
use std::sync::Arc;

/// Every plot's script in these tests.
const PLOT_SCRIPT: &str = "chanter_plot";

struct Table(HashMap<String, Arc<Script>>);

impl Scripts for Table {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.get(name).cloned()
    }
}

/// chanter_plot: prints its event's flag (int 1), new value (int 2) and owner (object 0).
fn chanter_plot() -> Script {
    let int = |i| Op::Const(Value::Int(i));
    let action = |command, args| Op::Action { command, args };
    let mut ops = Vec::new();
    for index in [1, 2] {
        ops.extend([
            int(0),
            int(index),
            action(GET_CURRENT_EVENT, 0),
            action(GET_EVENT_INTEGER, 2),
            action(INT_TO_STRING, 1),
            action(PRINT_STRING, 2),
        ]);
    }
    ops.extend([
        int(0),
        int(0),
        action(GET_CURRENT_EVENT, 0),
        action(GET_EVENT_OBJECT, 2),
        action(OBJECT_TO_STRING, 1),
        action(PRINT_STRING, 2),
        Op::Retn,
    ]);
    Script::assemble(PLOT_SCRIPT, ops)
}

fn scripts() -> Table {
    Table(
        [(PLOT_SCRIPT.to_owned(), Arc::new(chanter_plot()))]
            .into_iter()
            .collect(),
    )
}

/// Bears' flag 3 and far_afield's flag 6 set, and a companion, not the hero, the controlled creature.
pub(super) fn board_world() -> (World, u32) {
    let mut w = World::default();
    chanter_plots().enter(&mut w);
    w.plots_mut()
        .manager
        .load(&[("LOT100PT_BEARS".to_owned(), [1 << 3, 0, 0, 0])]);
    w.plots_mut()
        .manager
        .load(&[("WRD100PT_FAR_AFIELD".to_owned(), [1 << 6, 0, 0, 0])]);
    let companion = w.add(
        ObjectType::Creature,
        "companion",
        "companion",
        OBJECT_INVALID,
        Vec3::ZERO,
    );
    w.party_state_mut().selection.put(&[companion]);
    (w, companion)
}

/// What the plot script printed: (flag, value, owner) for each run.
fn script_runs(log: &[String]) -> Vec<(String, String, String)> {
    log.chunks(3)
        .filter(|c| c.len() == 3)
        .map(|c| (c[0].clone(), c[1].clone(), c[2].clone()))
        .collect()
}

pub(super) fn entry(plot: &str, accepted_flag: i32) -> ChanterEntry {
    ChanterEntry {
        plot_res_ref: plot.into(),
        accepted_flag,
        ..ChanterEntry::default()
    }
}

/// A journal list of these resrefs.
pub(super) fn journal(list: &[&str]) -> Vec<JournalEntry> {
    list.iter()
        .map(|&resref| JournalEntry {
            resref: resref.into(),
            ..Default::default()
        })
        .collect()
}

/// A board's entries' PlotRefs and Accepted.
fn states(board: &ChanterBoard) -> Vec<(&str, bool)> {
    board
        .entries
        .iter()
        .map(|e| (e.plot_res_ref.as_str(), e.accepted))
        .collect()
}

pub(super) fn refs(board: &ChanterBoard) -> Vec<&str> {
    board.entries.iter().map(|e| e.plot_res_ref.as_str()).collect()
}

/// jobboards: row 3 "Lothering" (header 337587); jobboardplots: four rows of board 3 and one of board 5.
pub(super) struct Tables;

const ROWS: [(&str, i32, i32, i32, i32); 5] = [
    ("lot100pt_bears", 3, 3, 2, 10),
    ("wrd100pt_south_threat", 3, 6, 0, 11),
    ("wrd100pt_far_afield", 3, 6, 2, 12),
    ("lot100pt_done", 3, 3, 1, 13),
    ("den100pt_other", 5, 3, 1, 14),
];

impl Data for Tables {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column) {
            (115, "HeaderStrID") => match row {
                3 => Some(337587),
                7 => Some(0),
                _ => None,
            },
            (116, c) => {
                let r = ROWS.iter().find(|r| r.4 == row)?;
                Some(match c {
                    "BoardID" => r.1,
                    "VisibleFlag" => r.2,
                    "AcceptedFlag" => r.3,
                    _ => return None,
                })
            }
            _ => None,
        }
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        match (table, column) {
            (115, "Label") => match row {
                3 => Some("Lothering".into()),
                7 => Some("Camp".into()),
                _ => None,
            },
            (115, "Texture") => matches!(row, 3 | 7).then(|| "default_board.tga".into()),
            (116, "PlotRef") => ROWS.iter().find(|r| r.4 == row).map(|r| r.0.to_owned()),
            _ => None,
        }
    }
    fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
        (table == 116).then_some(ROWS.len() as i32)
    }
    fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
        (table == 116).then(|| ROWS[index as usize].4)
    }
    fn string(&self, id: i32) -> Option<String> {
        Some(format!("text {id}"))
    }
}

/// A plot for each row, its GUID the resref in capitals (unlike the resref, so what is keyed by which shows), its
/// name 500, its script [`PLOT_SCRIPT`], and the row's visible flag (its text 600 + the flag) and accepted flag:
/// SetPlotFlag sets only a flag its plot lists (0x0075F7E0).
fn chanter_plots() -> crate::test_support::Plots {
    ROWS.iter().fold(crate::test_support::Plots::default(), |plots, row| {
        let (visible, accepted) = (row.2, row.3);
        plots.plot(PlotData {
            guid: row.0.to_ascii_uppercase(),
            resref: row.0.into(),
            name: 500,
            script: PLOT_SCRIPT.into(),
            flags: vec![
                PlotFlagData {
                    id: visible,
                    journal: 600 + visible as u32,
                    ..Default::default()
                },
                PlotFlagData {
                    id: accepted,
                    ..Default::default()
                },
            ],
            ..Default::default()
        })
    })
}

pub(super) fn functions(world: &mut World) -> Functions<'_> {
    let mut f = crate::scripting::delivery::functions(world);
    f.game.tables = Some(&Tables);
    f
}

/// Board 3 built with `completed` as the journal's completed plots and `active` as those in progress (bears' and
/// far_afield's visible flags set).
fn built_with(completed: &[&str], active: &[&str]) -> ChanterBoard {
    let (mut w, _) = board_world();
    w.plots_mut().journal.completed = journal(completed);
    w.plots_mut().journal.in_progress = journal(active);
    build_chanter_board(&mut functions(&mut w).game, 3)
}

/// `Journal::IsInPlotList` (0x006EBB70), each row's doc its contract: which of board 3's entries are Accepted, by
/// the journal's plots in progress.
#[test]
fn is_in_plot_list_marks_the_plots_in_progress_accepted() {
    let cases: [(&str, &[&str], [bool; 2]); 4] = [
        // A PlotRef equal to an in-progress entry's resref, anywhere in the list, is Accepted.
        (
            "anywhere in the list",
            &["other", "zzz", "wrd100pt_far_afield"],
            [false, true],
        ),
        // `std::operator==` (0x004C0DE0, tested at 0x006EBBD3) is exact: an entry under another case is not the
        // plot.
        (
            "another case",
            &["LOT100PT_BEARS", "Wrd100pt_Far_Afield"],
            [false, false],
        ),
        // An empty list, or one without the plot, answers false (0x006EBB95, 0x006EBBDF).
        ("an empty list", &[], [false, false]),
        ("no match", &["lot100pt", "wrd100pt_far_afield_2"], [false, false]),
    ];
    for (case, active, [bears, far_afield]) in cases {
        assert_eq!(
            states(&built_with(&[], active)),
            [("lot100pt_bears", bears), ("wrd100pt_far_afield", far_afield)],
            "{case}"
        );
    }
}

/// `Journal::IsInCompletedPlots` (0x006EBBF0), each row's doc its contract: board 3's PlotRefs by the journal's
/// completed plots and those in progress.
#[test]
fn is_in_completed_plots_leaves_a_completed_plot_off_the_board() {
    const ALL: &[&str] = &["lot100pt_bears", "wrd100pt_far_afield"];
    let cases: [(&str, &[&str], &[&str], &[&str]); 5] = [
        // A PlotRef equal to a completed entry's resref, anywhere in the list, leaves the row off the board.
        (
            "anywhere in the list",
            &["other", "lot100pt_bears", "zzz"],
            &[],
            &["wrd100pt_far_afield"],
        ),
        // `std::operator==` (0x004C0DE0, tested at 0x006EBC51) is exact: a completed entry under another case is
        // not the plot.
        ("another case", &["LOT100PT_BEARS", "Wrd100pt_Far_Afield"], &[], ALL),
        // An empty completed list, or one without the plot, answers false (0x006EBC15, 0x006EBC5F): every row
        // stays.
        ("an empty list", &[], &[], ALL),
        ("no match", &["lot100pt", "wrd100pt_far_afield_2"], &[], ALL),
        // Only the completed list (+0x74) is asked: a plot in progress (+0x58) keeps its row.
        ("in progress", &[], ALL, ALL),
    ];
    for (case, completed, active, listed) in cases {
        assert_eq!(refs(&built_with(completed, active)), listed, "{case}");
    }
}

/// `Journal::ClearChanterBoard` (0x006F2580): the board's attribute null afterwards (0x006F25C9), so Accept finds
/// none.
#[test]
fn clear_chanter_board_leaves_no_board() {
    let (mut w, _) = board_world();
    let mut f = functions(&mut w);
    show_chanters(&mut f.game, 3);
    assert!(f.game.world.chanter_board().is_some());
    clear_chanter_board(f.game.world);
    assert!(f.game.world.chanter_board().is_none());
    assert!(!accept_chanters_quest(&mut f.game, 0));
}

/// 0x006F25A7, 0x006F25C0: the entries go with the board; a board built after starts with none of them (an entry
/// put on by hand is not there again).
#[test]
fn clear_chanter_board_frees_the_entries_with_the_board() {
    let (mut w, _) = board_world();
    let mut f = functions(&mut w);
    show_chanters(&mut f.game, 3);
    f.game
        .world
        .chanter_board_mut()
        .as_mut()
        .unwrap()
        .entries
        .push(entry("stale", 1));
    clear_chanter_board(f.game.world);
    show_chanters(&mut f.game, 3);
    assert_eq!(
        refs(f.game.world.chanter_board().as_ref().unwrap()),
        ["lot100pt_bears", "wrd100pt_far_afield"]
    );
}

/// 0x006F2590: with no board nothing happens; clearing twice is harmless.
#[test]
fn clear_chanter_board_with_no_board_does_nothing() {
    let (mut w, _) = board_world();
    let mut f = functions(&mut w);
    clear_chanter_board(f.game.world);
    assert!(f.game.world.chanter_board().is_none());
    show_chanters(&mut f.game, 3);
    clear_chanter_board(f.game.world);
    clear_chanter_board(f.game.world);
    assert!(f.game.world.chanter_board().is_none());
    assert!(f.game.printed().is_empty(), "{:?}", f.game.take_printed());
}

/// BuildChanterBoard (0x006F46A0) clears first: a board built again after an Accept and a clear reads the journal
/// and the tables afresh, the Accepted it was given gone where the journal does not list the plot.
#[test]
fn a_board_built_after_a_clear_is_built_fresh() {
    let (mut w, _) = board_world();
    let mut f = functions(&mut w);
    show_chanters(&mut f.game, 3);
    assert!(accept_chanters_quest(&mut f.game, 0));
    clear_chanter_board(f.game.world);
    // south_threat made visible meanwhile.
    f.game
        .world
        .plots_mut()
        .manager
        .load(&[("WRD100PT_SOUTH_THREAT".to_owned(), [1 << 6, 0, 0, 0])]);
    show_chanters(&mut f.game, 3);
    assert_eq!(
        states(f.game.world.chanter_board().as_ref().unwrap()),
        [
            ("lot100pt_bears", false),
            ("wrd100pt_south_threat", false),
            ("wrd100pt_far_afield", false)
        ]
    );
}

/// `ChanterBoard::AddEntry` on an empty board; its PlotRefs and Accepted.
fn added(f: &mut Functions<'_>, rows: &[(&str, i32, i32, bool)]) -> ChanterBoard {
    let mut board = ChanterBoard::default();
    for &(plot, visible, accepted_flag, accepted) in rows {
        board.add_entry(&mut f.game, plot, visible, accepted_flag, accepted);
    }
    board
}

/// 0x006F33E1: a PlotRef `ForScript_GetPlotGUID` does not find (none such, or the resref in another case) adds
/// nothing.
#[test]
fn add_entry_of_an_unresolved_plot_adds_nothing() {
    let (mut w, _) = board_world();
    let mut f = functions(&mut w);
    let board = added(&mut f, &[("LOT100PT_BEARS", 3, 2, false), ("nowhere", 3, 2, false)]);
    assert!(board.entries.is_empty());
}

/// 0x006F33FD: a plot whose visible flag is not set adds nothing.
#[test]
fn add_entry_of_a_plot_whose_visible_flag_is_clear_adds_nothing() {
    let (mut w, _) = board_world();
    let mut f = functions(&mut w);
    // south_threat's flag 6 is clear; bears' flag 4 too (its 3 is set).
    let board = added(
        &mut f,
        &[("wrd100pt_south_threat", 6, 0, false), ("lot100pt_bears", 4, 2, false)],
    );
    assert!(board.entries.is_empty());
}

/// 0x006F33EB/0x006F33ED: the visible flag is read with no script call: a stored flag's plot script is not asked,
/// though it has one and a creature is controlled.
#[test]
fn add_entry_reads_the_visible_flag_without_the_plot_script() {
    let (mut w, _) = board_world();
    let mut scripts = scripts();
    let mut f = functions(&mut w);
    f.game.scripts = Some(&mut scripts);
    let board = added(&mut f, &[("lot100pt_bears", 3, 2, false)]);
    assert_eq!(board.entries.len(), 1);
    assert!(f.game.printed().is_empty(), "{:?}", f.game.take_printed());
}

/// PlotName is the plot's name (`GetPlotName`), JournalText the visible flag's journal text (`GetFlagJournalText`).
#[test]
fn add_entry_takes_the_plot_name_and_the_visible_flags_journal_text() {
    let (mut w, _) = board_world();
    let mut f = functions(&mut w);
    let board = added(&mut f, &[("wrd100pt_far_afield", 6, 2, false)]);
    let e = &board.entries[0];
    assert_eq!(
        (e.plot_name.as_str(), e.journal_text.as_str()),
        ("text 500", "text 606")
    );
}

/// 0x006F34AB..0x006F34CA: PlotResRef the reference as given (not the GUID), Accepted and AcceptedFlag the
/// caller's.
#[test]
fn add_entry_keeps_the_reference_and_the_callers_accepted_values() {
    let (mut w, _) = board_world();
    let mut f = functions(&mut w);
    let board = added(
        &mut f,
        &[("lot100pt_bears", 3, 7, true), ("wrd100pt_far_afield", 6, 9, false)],
    );
    assert_eq!(
        board.entries,
        [
            ChanterEntry {
                plot_name: "text 500".into(),
                journal_text: "text 603".into(),
                plot_res_ref: "lot100pt_bears".into(),
                accepted: true,
                accepted_flag: 7,
            },
            ChanterEntry {
                plot_name: "text 500".into(),
                journal_text: "text 606".into(),
                plot_res_ref: "wrd100pt_far_afield".into(),
                accepted: false,
                accepted_flag: 9,
            },
        ]
    );
}

/// 0x006F34E5: each entry is pushed at the end, in the order added, the same plot again included.
#[test]
fn add_entry_appends_in_the_order_added() {
    let (mut w, _) = board_world();
    let mut f = functions(&mut w);
    let board = added(
        &mut f,
        &[
            ("wrd100pt_far_afield", 6, 2, false),
            ("lot100pt_bears", 3, 2, false),
            ("wrd100pt_far_afield", 6, 2, true),
        ],
    );
    assert_eq!(
        states(&board),
        [
            ("wrd100pt_far_afield", false),
            ("lot100pt_bears", false),
            ("wrd100pt_far_afield", true)
        ]
    );
}

/// 0x006EB8B1: an index at or past the entry count answers false and touches nothing; no board answers false.
#[test]
fn accept_past_the_entries_is_refused_and_changes_nothing() {
    let (mut w, _) = board_world();
    let mut scripts = scripts();
    let mut f = functions(&mut w);
    f.game.scripts = Some(&mut scripts);
    assert!(!accept_chanters_quest(&mut f.game, 0));
    show_chanters(&mut f.game, 3);
    let before = f.game.world.chanter_board().clone();
    assert!(!accept_chanters_quest(&mut f.game, 2));
    assert!(!accept_chanters_quest(&mut f.game, usize::MAX));
    assert_eq!(*f.game.world.chanter_board(), before);
    assert!(!plot_flag(&mut f.game, "lot100pt_bears", 2, OBJECT_INVALID, false));
    assert!(f.game.printed().is_empty(), "{:?}", f.game.take_printed());
}

/// 0x006EB909: Accepted set on that entry alone; the board is not rebuilt (a quest made visible since stays off
/// it).
#[test]
fn accept_marks_only_that_entry_and_does_not_rebuild_the_board() {
    let (mut w, _) = board_world();
    let mut f = functions(&mut w);
    show_chanters(&mut f.game, 3);
    // south_threat's visible flag 6 set after the board was built.
    f.game
        .world
        .plots_mut()
        .manager
        .load(&[("WRD100PT_SOUTH_THREAT".to_owned(), [1 << 6, 0, 0, 0])]);
    assert!(accept_chanters_quest(&mut f.game, 1));
    assert_eq!(
        states(f.game.world.chanter_board().as_ref().unwrap()),
        [("lot100pt_bears", false), ("wrd100pt_far_afield", true)]
    );
}

/// 0x006EB963..0x006EB96F: SetPlotFlag(plot, AcceptedFlag, TRUE, callScript TRUE): the plot's script hears the flag
/// set to 1 and the flag is kept.
#[test]
fn accept_sets_the_accepted_flag_with_the_plot_script_told() {
    let (mut w, _) = board_world();
    let mut scripts = scripts();
    let mut f = functions(&mut w);
    f.game.scripts = Some(&mut scripts);
    show_chanters(&mut f.game, 3);
    assert!(accept_chanters_quest(&mut f.game, 0));
    let runs = script_runs(f.game.printed());
    assert_eq!(runs.len(), 1, "{:?}", f.game.take_printed());
    assert_eq!((runs[0].0.as_str(), runs[0].1.as_str()), ("2", "1"));
    f.game.scripts = None;
    assert!(plot_flag(&mut f.game, "lot100pt_bears", 2, OBJECT_INVALID, false));
    assert!(!plot_flag(&mut f.game, "wrd100pt_far_afield", 2, OBJECT_INVALID, false));
}

/// 0x006EB957: the owner SetPlotFlag is given is the controlled creature (`GetControlledCreatureId`), not the hero.
#[test]
fn accept_gives_the_controlled_creature_as_the_owner() {
    let (mut w, companion) = board_world();
    let hero = w.hero();
    assert_ne!(companion, hero);
    let mut scripts = scripts();
    let mut f = functions(&mut w);
    f.game.scripts = Some(&mut scripts);
    show_chanters(&mut f.game, 3);
    assert!(accept_chanters_quest(&mut f.game, 0));
    let runs = script_runs(f.game.printed());
    assert_eq!(runs.len(), 1, "{:?}", f.game.take_printed());
    assert_eq!(runs[0].2, (companion as i32).to_string());
}

/// 0x006EB94F: a PlotResRef `ForScript_GetPlotGUID` does not find (another case, or no such plot) sets no flag and
/// runs no script, but the entry is accepted and the answer is true.
#[test]
fn accept_of_an_unresolved_plot_sets_nothing_and_answers_true() {
    let (mut w, _) = board_world();
    *w.chanter_board_mut() = Some(ChanterBoard {
        entries: vec![entry("LOT100PT_BEARS", 2), entry("nowhere", 2)],
        ..ChanterBoard::default()
    });
    let mut scripts = scripts();
    let mut f = functions(&mut w);
    f.game.scripts = Some(&mut scripts);
    assert!(accept_chanters_quest(&mut f.game, 0));
    assert!(accept_chanters_quest(&mut f.game, 1));
    assert!(f.game.printed().is_empty(), "{:?}", f.game.take_printed());
    f.game.scripts = None;
    assert!(!plot_flag(&mut f.game, "lot100pt_bears", 2, OBJECT_INVALID, false));
    let board = f.game.world.chanter_board().as_ref().unwrap();
    assert!(board.entries.iter().all(|e| e.accepted));
}

/// Nothing in 0x006EB850 reads Accepted: accepting an accepted entry sets the flag again, the script told again.
#[test]
fn accepting_an_accepted_entry_is_not_refused() {
    let (mut w, _) = board_world();
    w.plots_mut().journal.in_progress.push(JournalEntry {
        resref: "wrd100pt_far_afield".into(),
        ..Default::default()
    });
    let mut scripts = scripts();
    let mut f = functions(&mut w);
    f.game.scripts = Some(&mut scripts);
    show_chanters(&mut f.game, 3);
    assert!(f.game.world.chanter_board().as_ref().unwrap().entries[1].accepted);
    assert!(accept_chanters_quest(&mut f.game, 1));
    assert!(accept_chanters_quest(&mut f.game, 1));
    assert_eq!(script_runs(f.game.printed()).len(), 2, "{:?}", f.game.take_printed());
}
