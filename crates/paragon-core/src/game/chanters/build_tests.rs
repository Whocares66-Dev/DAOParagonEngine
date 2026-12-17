use super::tests::{Tables, board_world, entry, functions, journal, refs};
use super::*;
use crate::game::chanters::show_chanters;
use crate::scripting::machine::{Op, Script};
use crate::scripting::value::Value;
use crate::world::World;
use crate::world::game::Data;
use std::sync::Arc;

/// One row of a test's `jobboardplots`, any cell of it missing: ID, BoardID, VisibleFlag, AcceptedFlag, PlotRef.
#[derive(Clone, Copy)]
struct PlotRow(Option<i32>, Option<i32>, Option<i32>, Option<i32>, Option<&'static str>);

/// A row with every cell.
fn row(id: i32, board: i32, visible: i32, accepted: i32, plot: &'static str) -> PlotRow {
    PlotRow(Some(id), Some(board), Some(visible), Some(accepted), Some(plot))
}

/// A test's tables: `jobboards` row 1 (Label, Texture, HeaderStrID, each maybe missing) and `jobboardplots` (none:
/// no such table). The plots and the strings are `Tables`'.
struct Sheet {
    label: Option<&'static str>,
    texture: Option<&'static str>,
    header: Option<i32>,
    plots: Option<Vec<PlotRow>>,
}

/// The board row of these tests.
const BOARD: i32 = 1;

impl Sheet {
    /// Board 1 "Camp", texture "camp.tga", header 42, with these plot rows.
    fn with(plots: Vec<PlotRow>) -> Self {
        Self {
            label: Some("Camp"),
            texture: Some("camp.tga"),
            header: Some(42),
            plots: Some(plots),
        }
    }

    fn plot_row(&self, row: i32) -> Option<PlotRow> {
        self.plots.as_ref()?.iter().copied().find(|r| r.0 == Some(row))
    }
}

impl Data for Sheet {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column) {
            (JOB_BOARDS, "HeaderStrID") => self.header.filter(|_| row == BOARD),
            (JOB_BOARD_PLOTS, "BoardID") => self.plot_row(row)?.1,
            (JOB_BOARD_PLOTS, "VisibleFlag") => self.plot_row(row)?.2,
            (JOB_BOARD_PLOTS, "AcceptedFlag") => self.plot_row(row)?.3,
            _ => None,
        }
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        let s = match (table, column) {
            (JOB_BOARDS, "Label") => self.label.filter(|_| row == BOARD),
            (JOB_BOARDS, "Texture") => self.texture.filter(|_| row == BOARD),
            (JOB_BOARD_PLOTS, "PlotRef") => self.plot_row(row)?.4,
            _ => None,
        };
        s.map(str::to_owned)
    }
    fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
        (table == JOB_BOARD_PLOTS).then_some(self.plots.as_ref()?.len() as i32)
    }
    fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
        (table == JOB_BOARD_PLOTS).then_some(())?;
        self.plots.as_ref()?.get(index as usize)?.0
    }
    fn string(&self, id: i32) -> Option<String> {
        Tables.string(id)
    }
}

/// Board 1 shown over `sheet` (bears' flag 3 and far_afield's flag 6 set), the journal's lists as given; the board
/// kept.
fn shown(sheet: &Sheet, completed: &[&str], active: &[&str]) -> ChanterBoard {
    let (mut w, _) = board_world();
    w.plots_mut().journal.completed = journal(completed);
    w.plots_mut().journal.in_progress = journal(active);
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = sheet;
    show_chanters(&mut f.game, BOARD);
    f.game.world.chanter_board().clone().expect("a board is always kept")
}

/// The board's header, texture and entry count.
fn shape(board: &ChanterBoard) -> (&str, &str, usize) {
    (board.header.as_str(), board.texture.as_str(), board.entries.len())
}

/// 0x006F46DB, 0x006F4727: the old board is cleared and a new one always kept, even where no table is found.
#[test]
fn build_chanter_board_replaces_the_old_board_even_without_tables() {
    let (mut w, _) = board_world();
    *w.chanter_board_mut() = Some(ChanterBoard {
        id: 9,
        header: "old".into(),
        texture: "old.tga".into(),
        entries: vec![entry("lot100pt_bears", 3)],
        ..ChanterBoard::default()
    });
    let sheet = Sheet {
        label: None,
        texture: None,
        header: None,
        plots: None,
    };
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = &sheet;
    show_chanters(&mut f.game, BOARD);
    let board = f.game.world.chanter_board().as_ref().expect("a board is kept");
    assert_eq!((board.id, shape(board)), (BOARD, ("", "", 0)));
}

/// 0x006F4745: without `jobboards` (its row not found) the board is empty, though `jobboardplots` lists its quests.
#[test]
fn build_chanter_board_without_the_board_row_is_empty() {
    let sheet = Sheet {
        label: None,
        texture: None,
        header: None,
        ..Sheet::with(vec![row(0, BOARD, 3, 2, "lot100pt_bears")])
    };
    assert_eq!(shape(&shown(&sheet, &[], &[])), ("", "", 0));
}

/// 0x006F47C7: a missing Texture, Label or HeaderStrID alone leaves the board empty, header and texture too.
#[test]
fn build_chanter_board_with_a_board_cell_missing_is_empty() {
    let plots = || vec![row(0, BOARD, 3, 2, "lot100pt_bears")];
    let sheets = [
        Sheet {
            texture: None,
            ..Sheet::with(plots())
        },
        Sheet {
            label: None,
            ..Sheet::with(plots())
        },
        Sheet {
            header: None,
            ..Sheet::with(plots())
        },
    ];
    for sheet in &sheets {
        assert_eq!(shape(&shown(sheet, &[], &[])), ("", "", 0));
    }
}

/// 0x006F47E4: without `jobboardplots` the board has no header or texture either, though its row has them.
#[test]
fn build_chanter_board_without_the_plots_table_sets_no_header_or_texture() {
    let sheet = Sheet {
        plots: None,
        ..Sheet::with(Vec::new())
    };
    assert_eq!(shape(&shown(&sheet, &[], &[])), ("", "", 0));
    // An empty table is a table: the header and texture are set.
    assert_eq!(
        shape(&shown(&Sheet::with(Vec::new()), &[], &[])),
        ("text 42", "camp.tga", 0)
    );
}

/// The board's header and texture from its `jobboards` row, each row's doc its contract.
#[test]
fn build_chanter_board_takes_its_header_and_texture_from_the_row() {
    let cases = [
        // 0x006F4803: a nonzero HeaderStrID is the header's string. 0x006F4851..0x006F486C: the texture is the
        // row's Texture.
        ("a header string", Sheet::with(Vec::new()), "text 42"),
        // 0x006F4808..0x006F483B: a zero HeaderStrID makes the header L"?" (0xAEC7B4) then the Label.
        (
            "a zero header",
            Sheet {
                header: Some(0),
                ..Sheet::with(Vec::new())
            },
            "?Camp",
        ),
    ];
    for (case, sheet, header) in cases {
        let board = shown(&sheet, &[], &[]);
        assert_eq!(
            (board.header.as_str(), board.texture.as_str()),
            (header, "camp.tga"),
            "{case}"
        );
    }
}

/// 0x006F48ED, 0x006F4916: rows by index in table order, read by their IDs, only the board's own; not sorted, a
/// plot listed twice listed twice.
#[test]
fn build_chanter_board_walks_its_rows_in_table_order() {
    let sheet = Sheet::with(vec![
        row(30, BOARD, 6, 2, "wrd100pt_far_afield"),
        row(10, 2, 3, 2, "lot100pt_bears"),
        row(20, BOARD, 3, 2, "lot100pt_bears"),
        row(5, BOARD, 6, 2, "wrd100pt_far_afield"),
    ]);
    assert_eq!(
        refs(&shown(&sheet, &[], &[])),
        ["wrd100pt_far_afield", "lot100pt_bears", "wrd100pt_far_afield"]
    );
}

/// 0x006F4909, 0x006F4953, 0x006F496F, 0x006F498B: a row lacking its BoardID, VisibleFlag, AcceptedFlag or PlotRef
/// is skipped; the rows after it are still read.
#[test]
fn build_chanter_board_skips_a_row_with_a_cell_missing() {
    let sheet = Sheet::with(vec![
        PlotRow(Some(1), None, Some(3), Some(2), Some("lot100pt_bears")),
        PlotRow(Some(2), Some(BOARD), None, Some(2), Some("lot100pt_bears")),
        PlotRow(Some(3), Some(BOARD), Some(3), None, Some("lot100pt_bears")),
        PlotRow(Some(4), Some(BOARD), Some(3), Some(2), None),
        row(5, BOARD, 6, 2, "wrd100pt_far_afield"),
    ]);
    assert_eq!(refs(&shown(&sheet, &[], &[])), ["wrd100pt_far_afield"]);
}

/// 0x006F4998: a row whose PlotRef is among the completed plots is skipped, the others kept.
#[test]
fn build_chanter_board_skips_a_completed_plot() {
    let sheet = Sheet::with(vec![
        row(1, BOARD, 3, 2, "lot100pt_bears"),
        row(2, BOARD, 6, 2, "wrd100pt_far_afield"),
    ]);
    assert_eq!(refs(&shown(&sheet, &["lot100pt_bears"], &[])), ["wrd100pt_far_afield"]);
}

/// 0x006F49A8..0x006F49C3: AddEntry takes the PlotRef, the VisibleFlag (the flag that must be set), the
/// AcceptedFlag (the one kept), and Accepted from the plots in progress.
#[test]
fn build_chanter_board_passes_visible_then_accepted_flag_and_the_in_progress_answer() {
    let sheet = Sheet::with(vec![
        // Bears' 3 is set, its 6 is not: the entry is there only if 3 is read as the VisibleFlag.
        row(1, BOARD, 3, 6, "lot100pt_bears"),
        row(2, BOARD, 6, 4, "wrd100pt_far_afield"),
    ]);
    let board = shown(&sheet, &[], &["wrd100pt_far_afield"]);
    let entries: Vec<_> = board
        .entries
        .iter()
        .map(|e| (e.plot_res_ref.as_str(), e.accepted_flag, e.accepted))
        .collect();
    assert_eq!(
        entries,
        [("lot100pt_bears", 6, false), ("wrd100pt_far_afield", 4, true)]
    );
}

/// ShowChantersGUI run by a script over `Tables` with these cells on the stack: the command's result and the stack
/// after.
fn show_chanters_gui(w: &mut World, cells: &[Value]) -> (Result<(), String>, Vec<Value>) {
    use crate::scripting::commands::names::SHOW_CHANTERS_GUI;
    use crate::scripting::machine::Machine;
    let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command: SHOW_CHANTERS_GUI,
        args: 1,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let result = machine.run(&script, &mut functions(w)).map_err(|e| e.to_string());
    (result, machine.stack().to_vec())
}

/// ShowChantersGUI (0x00662F40) consumes the board ID, keeps the built board
/// (0x00662FA3) and requests the full-screen GUI (0x00662FEB), even for a missing row.
#[test]
fn opening_the_chanters_screen_keeps_the_requested_board_and_consumes_its_id() {
    use crate::gui::full_screen::Screen;
    use crate::gui::panels::openers::ScreenAsk;
    for (id, label, header, texture, plots) in [
        (
            3,
            "Lothering",
            "text 337587",
            "default_board.tga",
            &["lot100pt_bears", "wrd100pt_far_afield"][..],
        ),
        (9, "", "", "", &[]),
    ] {
        let (mut w, _) = board_world();
        let (result, stack) = show_chanters_gui(&mut w, &[Value::Int(id)]);
        assert!(result.is_ok(), "{result:?}");
        assert!(stack.is_empty(), "{stack:?}");
        assert_eq!(w.interface().screen_asks, [ScreenAsk::FullScreen(Screen::Chanters)]);
        let board = w.chanter_board().as_ref().expect("a board is kept");
        assert_eq!((board.id, board.label.as_str()), (id, label));
        assert_eq!(shape(board), (header, texture, plots.len()));
        assert_eq!(refs(board), plots);
        for (entry, journal) in board.entries.iter().zip(["text 603", "text 606"]) {
            assert_eq!(
                (entry.plot_name.as_str(), entry.journal_text.as_str()),
                ("text 500", journal)
            );
            assert_eq!((entry.accepted_flag, entry.accepted), (2, false));
        }
    }
}

/// 0x00662F88: a cell that is no int (or none) fails the command (-639 at 0x00662F8A) before the board is built.
#[test]
fn open_chanters_gui_without_an_int_fails_and_builds_no_board() {
    let (mut w, _) = board_world();
    assert!(show_chanters_gui(&mut w, &[]).0.is_err());
    assert!(show_chanters_gui(&mut w, &[Value::Float(3.0)]).0.is_err());
    assert!(show_chanters_gui(&mut w, &[Value::String("3".into())]).0.is_err());
    assert!(w.chanter_board().is_none());
}

/// BuildChanterBoard (0x006F46A0) clears the old board first: a second ShowChantersGUI leaves only its own board.
#[test]
fn open_chanters_gui_again_replaces_the_first_board() {
    let (mut w, _) = board_world();
    assert!(show_chanters_gui(&mut w, &[Value::Int(3)]).0.is_ok());
    assert!(show_chanters_gui(&mut w, &[Value::Int(7)]).0.is_ok());
    let board = w.chanter_board().as_ref().expect("a board is kept");
    assert_eq!((board.id, board.header.as_str()), (7, "?Camp"));
    assert!(board.entries.is_empty());
}

/// 0x006F48E5: a row whose ID the table does not give is read as row 0.
#[test]
fn build_chanter_board_reads_a_row_without_an_id_as_row_zero() {
    let sheet = Sheet::with(vec![
        row(5, BOARD, 6, 2, "wrd100pt_far_afield"),
        PlotRow(None, Some(BOARD), Some(6), Some(2), Some("wrd100pt_far_afield")),
        row(0, BOARD, 3, 2, "lot100pt_bears"),
    ]);
    assert_eq!(
        refs(&shown(&sheet, &[], &[])),
        ["wrd100pt_far_afield", "lot100pt_bears", "lot100pt_bears"]
    );
}
