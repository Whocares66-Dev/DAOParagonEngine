use super::*;
use std::cell::RefCell;

/// A `sound_gui` of the given cells (row ID, column as asked, text), with every ask it got recorded.
struct Table {
    cells: Vec<(i32, &'static str, &'static str)>,
    asked: RefCell<Vec<(i32, String)>>,
}

impl Table {
    fn new(cells: &[(i32, &'static str, &'static str)]) -> Self {
        Self {
            cells: cells.to_vec(),
            asked: RefCell::new(Vec::new()),
        }
    }

    fn play(&self, row: i32, column: &str) -> Option<String> {
        play_gui_sound(row, column, |row, column| {
            self.asked.borrow_mut().push((row, column.to_owned()));
            self.cells
                .iter()
                .find(|c| c.0 == row && c.1 == column)
                .map(|c| c.2.to_owned())
        })
    }

    fn asked(&self) -> Vec<(i32, String)> {
        self.asked.borrow().clone()
    }
}

/// 0x00522C30 skips the table for a negative row (`JL` at 0x00522C6A).
#[test]
fn invalid_rows_do_not_query_the_table() {
    for row in [-1, i32::MIN] {
        assert_eq!(
            play_gui_sound(row, "Click", |_, _| panic!("unexpected lookup for {row}")),
            None
        );
    }
}

/// 0x00522CB9: a column of only spaces and tabs, the empty one among them, is the empty column after Trim (0x004C3310,
/// `CheckedSubstring` 0x004C3250 at the offset past the end), asked of the row and then of row 0 as any other is.
#[test]
fn blank_columns_ask_the_empty_column() {
    for column in ["", " \t "] {
        let t = Table::new(&[(0, "", "gui/blank")]);
        assert_eq!(t.play(5, column).as_deref(), Some("gui/blank"));
        assert_eq!(t.asked(), [(5, String::new()), (0, String::new())]);
    }
}

/// 0x00522D13 plays a populated cell directly, including row zero, without a second query.
#[test]
fn play_gui_sound_uses_exactly_the_requested_row_when_present() {
    for (row, column, path) in [
        (0, "click", "gui/zero"),
        (43, "click", "gui/party/select"),
        (5, "Click", "gui/a"),
    ] {
        let t = Table::new(&[
            (0, "click", "gui/zero"),
            (43, "click", "gui/party/select"),
            (5, "click", "gui/a"),
        ]);
        assert_eq!(t.play(row, column).as_deref(), Some(path));
        assert_eq!(t.asked(), [(row, "click".to_owned())]);
    }
}

/// 0x00522CB9: the column is trimmed of spaces and tabs at its ends only; inner ones stay.
#[test]
fn play_gui_sound_0x00522c30_trims_spaces_and_tabs_off_the_column() {
    let t = Table::new(&[(5, "click", "gui/a"), (6, "click two", "gui/b")]);
    assert_eq!(t.play(5, " \tclick\t ").as_deref(), Some("gui/a"));
    assert_eq!(t.play(6, "\tclick two ").as_deref(), Some("gui/b"));
    assert_eq!(t.asked()[0], (5, "click".to_owned()));
    assert_eq!(t.asked()[1], (6, "click two".to_owned()));
    // Other blanks are not in the set: a newline stays, and the cell is not found.
    let t = Table::new(&[(5, "click", "gui/a")]);
    assert_eq!(t.play(5, "click\n"), None);
    assert_eq!(t.asked()[0], (5, "click\n".to_owned()));
}

/// 0x00522CCA: the column has its ASCII A to Z lowered before it is hashed, so any case finds the same column.
#[test]
fn play_gui_sound_0x00522c30_lowers_the_column() {
    let t = Table::new(&[(5, "click", "gui/a")]);
    assert_eq!(t.play(5, "Click").as_deref(), Some("gui/a"));
    assert_eq!(t.play(5, "CLICK").as_deref(), Some("gui/a"));
    assert_eq!(t.asked(), vec![(5, "click".to_owned()), (5, "click".to_owned())]);
    // Only A to Z: a letter beyond ASCII keeps its case.
    let t = Table::new(&[]);
    t.play(5, "ÉCLICK");
    assert_eq!(t.asked()[0].1, "Éclick");
}

/// 0x00522D0E to 0x00522D52: an empty cell, or a row or cell the table lacks, asks row 0's same column (trimmed and
/// lowered as the first ask was).
#[test]
fn play_gui_sound_0x00522c30_empty_cell_falls_back_to_row_0() {
    let t = Table::new(&[(5, "click", ""), (0, "click", "gui/zero")]);
    assert_eq!(t.play(5, " Click ").as_deref(), Some("gui/zero"));
    assert_eq!(t.asked(), vec![(5, "click".to_owned()), (0, "click".to_owned())]);
    let t = Table::new(&[(0, "click", "gui/zero")]);
    assert_eq!(t.play(99, "Click").as_deref(), Some("gui/zero"));
    // Another column of row 0 is not taken.
    let t = Table::new(&[(0, "open", "gui/open")]);
    assert_eq!(t.play(99, "Click"), None);
}

/// 0x00522D75: where row 0's cell is empty too, nothing plays.
#[test]
fn play_gui_sound_0x00522c30_both_empty_plays_nothing() {
    let t = Table::new(&[(5, "click", ""), (0, "click", "")]);
    assert_eq!(t.play(5, "Click"), None);
    assert_eq!(t.asked().len(), 2);
    let t = Table::new(&[]);
    assert_eq!(t.play(0, "Click"), None);
}

/// 0x00522D0E, 0x00522D82: the path is the cell as the table holds it, not trimmed nor lowered; only its length is
/// tested, so a cell of blanks is a path.
#[test]
fn play_gui_sound_0x00522c30_plays_the_cell_as_it_is() {
    let t = Table::new(&[
        (5, "click", " GUI/Click\t"),
        (6, "click", " "),
        (0, "click", "gui/zero"),
    ]);
    assert_eq!(t.play(5, "Click").as_deref(), Some(" GUI/Click\t"));
    assert_eq!(t.play(6, "Click").as_deref(), Some(" "));
}

/// `GuiFSCommand::PlayGUISound` (0x0051BB60) hands the column on as it cut it, untrimmed (0x0051BBFC); the trim at
/// 0x00522CB9 is what takes the spaces a movie's argument leaves around it.
#[test]
fn play_gui_sound_0x00522c30_trims_the_column_the_movie_command_cut() {
    let t = Table::new(&[(5, "click", "gui/a")]);
    let (row, column) = gui_fs_command_play_gui_sound("5  Click\t ");
    assert_eq!((row, column), (5, " Click\t "));
    assert_eq!(t.play(row, column).as_deref(), Some("gui/a"));
    assert_eq!(t.asked(), vec![(5, "click".to_owned())]);
}

/// The two movie commands as (name, function): `GuiFSCommand::PlayGUISound` 0x0051BB60 and `StopGUISound`
/// 0x0051BC50.
const GUI_FS_COMMANDS: [(&str, fn(&str) -> (i32, &str)); 2] = [
    ("PlayGUISound", gui_fs_command_play_gui_sound),
    ("StopGUISound", gui_fs_command_stop_gui_sound),
];

/// PlayGUISound (0x0051BB60) and StopGUISound (0x0051BC50) split at the first space without
/// trimming. With no space, npos + 1 wraps to zero. WideToLongSigned (0x004C0950) uses base zero.
#[test]
fn gui_sound_commands_read_the_row_and_preserve_the_rest_of_the_argument() {
    for (name, command) in GUI_FS_COMMANDS {
        for (args, row, column) in [
            ("43 Click", 43, "Click"),
            ("7 Click Two ", 7, "Click Two "),
            ("7  Click", 7, " Click"),
            ("5 Open", 5, "Open"),
            ("5\tOpen", 5, "5\tOpen"),
            ("0x10 Click", 16, "Click"),
            ("010 Click", 8, "Click"),
            ("-3 Click", -3, "Click"),
            ("12z Click", 12, "Click"),
            ("abc Click", 0, "Click"),
            ("\t9 Click", 9, "Click"),
            (" 43 Click", 0, "43 Click"),
            ("43 ", 43, ""),
            ("43", 43, "43"),
            ("Click", 0, "Click"),
            ("", 0, ""),
            ("-1 Click", -1, "Click"),
            ("0 ", 0, ""),
            (" ", 0, ""),
            ("  ", 0, " "),
        ] {
            assert_eq!(command(args), (row, column), "{name} {args:?}");
        }
    }
}
