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

/// 0x00522C6A: a negative row plays nothing, and the table is not asked.
#[test]
fn play_gui_sound_0x00522c30_negative_row_plays_nothing() {
    let t = Table::new(&[
        (-1, "click", "gui/neg"),
        (PLAY_GUI_SOUND_FALLBACK_ROW, "click", "gui/zero"),
    ]);
    assert_eq!(t.play(-1, "Click"), None);
    assert_eq!(t.play(i32::MIN, "Click"), None);
    assert!(t.asked().is_empty());
}

/// Row 0 and a positive row are looked up by ID; the cell found is the path.
#[test]
fn play_gui_sound_0x00522c30_plays_the_cell_of_the_row() {
    let t = Table::new(&[(0, "click", "gui/zero"), (43, "click", "gui/party/select")]);
    assert_eq!(t.play(43, "click").as_deref(), Some("gui/party/select"));
    assert_eq!(t.play(0, "click").as_deref(), Some("gui/zero"));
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

/// 0x004C3310: a column of only spaces and tabs, the empty one too, makes the trim's `substr` throw: nothing plays,
/// the table is not asked.
#[test]
fn play_gui_sound_0x00522c30_blank_column_plays_nothing() {
    let t = Table::new(&[(5, "", "gui/a"), (0, "", "gui/zero")]);
    assert_eq!(t.play(5, ""), None);
    assert_eq!(t.play(5, " \t "), None);
    assert!(t.asked().is_empty());
}

/// 0x00522D0E to 0x00522D52: an empty cell, or a row or cell the table lacks, asks row 0's same column (trimmed and
/// lowered as the first ask was).
#[test]
fn play_gui_sound_0x00522c30_empty_cell_falls_back_to_row_0() {
    let t = Table::new(&[(5, "click", ""), (PLAY_GUI_SOUND_FALLBACK_ROW, "click", "gui/zero")]);
    assert_eq!(t.play(5, " Click ").as_deref(), Some("gui/zero"));
    assert_eq!(
        t.asked(),
        vec![
            (5, "click".to_owned()),
            (PLAY_GUI_SOUND_FALLBACK_ROW, "click".to_owned())
        ]
    );
    let t = Table::new(&[(PLAY_GUI_SOUND_FALLBACK_ROW, "click", "gui/zero")]);
    assert_eq!(t.play(99, "Click").as_deref(), Some("gui/zero"));
    // Another column of row 0 is not taken.
    let t = Table::new(&[(PLAY_GUI_SOUND_FALLBACK_ROW, "open", "gui/open")]);
    assert_eq!(t.play(99, "Click"), None);
}

/// 0x00522D75: where row 0's cell is empty too, nothing plays.
#[test]
fn play_gui_sound_0x00522c30_both_empty_plays_nothing() {
    let t = Table::new(&[(5, "click", ""), (PLAY_GUI_SOUND_FALLBACK_ROW, "click", "")]);
    assert_eq!(t.play(5, "Click"), None);
    assert_eq!(t.asked().len(), 2);
    let t = Table::new(&[]);
    assert_eq!(t.play(0, "Click"), None);
}

/// 0x00522D13: a non-empty cell at the row is played; row 0 is not asked.
#[test]
fn play_gui_sound_0x00522c30_found_cell_does_not_ask_row_0() {
    let t = Table::new(&[
        (5, "click", "gui/a"),
        (PLAY_GUI_SOUND_FALLBACK_ROW, "click", "gui/zero"),
    ]);
    assert_eq!(t.play(5, "Click").as_deref(), Some("gui/a"));
    assert_eq!(t.asked(), vec![(5, "click".to_owned())]);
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

/// Both commands cut at the first space (0x0051BBAE, 0x0051BC9E): the row before it, the column all of what follows
/// (`substr(pos + 1)`, 0x0051BBE5, 0x0051BCD5), later spaces and all. Only the space (0x20) cuts: a tab does not,
/// so with no space the column is the whole argument.
#[test]
fn gui_fs_commands_cut_at_the_first_space() {
    for (name, command) in GUI_FS_COMMANDS {
        assert_eq!(command("43 Click"), (43, "Click"), "{name}");
        assert_eq!(command("7 Click Two "), (7, "Click Two "), "{name}");
        assert_eq!(command("7  Click"), (7, " Click"), "{name}");
        let cut = format!("5{GUI_SOUND_SEPARATOR}Open");
        assert_eq!(command(&cut), (5, "Open"), "{name}");
        assert_eq!(command("5\tOpen"), (5, "5\tOpen"), "{name}: a tab is not the cut");
    }
}

/// The row is `ForScript_StringToInt`'s (0x004C0950, `wcstol` base 0): leading blanks skipped, the base from the
/// prefix, a sign, the rest ignored, 0 for no digits; the command is handed on all the same.
#[test]
fn gui_fs_commands_read_the_row_as_wcstol_base_0() {
    for (name, command) in GUI_FS_COMMANDS {
        assert_eq!(command("0x10 Click"), (16, "Click"), "{name}");
        assert_eq!(command("010 Click"), (8, "Click"), "{name}");
        assert_eq!(command("-3 Click"), (-3, "Click"), "{name}");
        assert_eq!(command("12z Click"), (12, "Click"), "{name}");
        assert_eq!(command("abc Click"), (0, "Click"), "{name}");
        assert_eq!(command("\t9 Click"), (9, "Click"), "{name}");
    }
}

/// The argument is not trimmed first: a leading space is the first space (position 0), so the row is read from the
/// empty text (0) and the column is the rest.
#[test]
fn gui_fs_commands_do_not_trim_the_argument() {
    for (name, command) in GUI_FS_COMMANDS {
        assert_eq!(command(" 43 Click"), (0, "43 Click"), "{name}");
        assert_eq!(command("43 "), (43, ""), "{name}");
    }
}

/// No space: `find` answers npos, the row is read from the whole argument and npos + 1 wraps to 0 (0x0051BBD6,
/// 0x0051BCC6), so the column is the whole argument too.
#[test]
fn gui_fs_commands_without_a_space_use_the_whole_argument_for_both() {
    for (name, command) in GUI_FS_COMMANDS {
        assert_eq!(command("43"), (43, "43"), "{name}");
        assert_eq!(command("Click"), (0, "Click"), "{name}");
        assert_eq!(command(""), (0, ""), "{name}");
    }
}

/// `GUIManager::PlayGUISound` (0x00522C30) and `StopGUISound` (0x00522DC0) are called on every path (0x0051BBFC,
/// 0x0051BCEC): every argument gives a row and a column, a negative row and an empty column included (the callee is
/// what drops a negative row).
#[test]
fn gui_fs_commands_always_hand_a_row_and_column_on() {
    for (name, command) in GUI_FS_COMMANDS {
        assert_eq!(command("-1 Click"), (-1, "Click"), "{name}");
        assert_eq!(command("0 "), (0, ""), "{name}");
        assert_eq!(command(" "), (0, ""), "{name}");
        assert_eq!(command("  "), (0, " "), "{name}");
    }
}
