use super::text;

use crate::scripting::commands::names::{GET_HASHED_M2DA_INT, GET_M2DA_ROW_ID_FROM_ROW_INDEX, GET_M2DA_ROWS};
use crate::scripting::commands::world::locations::tests::{BENEATH, run_over};
use crate::scripting::value::Value;
use crate::scripting::value::Value::Int as I;
use crate::world::World;
use crate::world::game::Data;
use crate::world::objects::script_commands::HASHED_M2DA_NO_TABLE;
use std::cell::RefCell;

/// `command` with `cells` (the first on top, as many arguments) above [`BENEATH`] in a world of its own, over
/// `host` or no tables: whether it ran to its end, and the stack it leaves.
fn over_host(host: Option<&dyn Data>, command: u16, cells: &[Value]) -> (bool, Vec<Value>) {
    let ran = run_over(&mut World::default(), command, cells.len() as u8, cells, host);
    (ran.ok(), ran.stack)
}

/// A host whose table 5 has 3 rows and whose table named "named" (number -1) has 8; no other. Each count asked is
/// written down: (table, file).
#[derive(Default)]
struct Rows {
    asked: RefCell<Vec<(i32, String)>>,
}

impl Data for Rows {
    fn m2da_rows(&self, table: i32, file: &str) -> Option<i32> {
        self.asked.borrow_mut().push((table, file.to_owned()));
        match (table, file) {
            (5, _) => Some(3),
            (-1, "named") => Some(8),
            _ => None,
        }
    }
}

/// GETM2DAROWS 0x006549D0 pops the table (0x00654A21), then for more than 1 argument the file name (0x00654A53,
/// `CMP argc,1 / JLE` at 0x00654A41); a call of 1 has the empty name. A failed pop of the name is the command's
/// error (`JZ` at 0x00654A5A), no table asked and nothing pushed.
#[test]
fn get_m2da_rows_0x006549d0_pops_the_file_name_only_for_more_than_one() {
    let host = Rows::default();
    let one = over_host(Some(&host), GET_M2DA_ROWS, &[I(5)]);
    assert_eq!(one, (true, vec![I(BENEATH), I(3)]));
    let two = over_host(Some(&host), GET_M2DA_ROWS, &[I(5), text("file")]);
    assert_eq!(two, (true, vec![I(BENEATH), I(3)]));
    assert_eq!(*host.asked.borrow(), [(5, String::new()), (5, "file".to_owned())]);
    let host = Rows::default();
    let (answer, stack) = over_host(Some(&host), GET_M2DA_ROWS, &[I(-1), I(2)]);
    assert!(!answer);
    assert!(host.asked.borrow().is_empty());
    assert!(!stack.contains(&I(8)), "{stack:?}");
}

/// The table is popped first, an int (StackPopInteger at 0x00654A21): anything else there is the command's error
/// (0x00654A37), no table asked and no count pushed.
#[test]
fn get_m2da_rows_0x006549d0_fails_without_an_int_table() {
    let host = Rows::default();
    let (answer, stack) = over_host(Some(&host), GET_M2DA_ROWS, &[text("5"), text("named")]);
    assert!(!answer);
    assert!(host.asked.borrow().is_empty());
    assert!(!stack.contains(&I(8)) && !stack.contains(&I(3)), "{stack:?}");
}

/// 0x00654A5C-0x00654A82: table -1 is found by the file name (FindTableByName 0x004E0590), any other number by its
/// number (FindTable 0x004DF580), the name then unused. 0x00654A92, 0x00654A9D, 0x00654ABF: the table's row count
/// is pushed, one int, the arguments gone and the value beneath kept; the command succeeds.
#[test]
fn get_m2da_rows_0x006549d0_pushes_the_row_count_of_minus_one_by_name_and_others_by_number() {
    let host = Rows::default();
    let named = over_host(Some(&host), GET_M2DA_ROWS, &[I(-1), text("named")]);
    assert_eq!(named, (true, vec![I(BENEATH), I(8)]));
    let numbered = over_host(Some(&host), GET_M2DA_ROWS, &[I(5), text("named")]);
    assert_eq!(numbered, (true, vec![I(BENEATH), I(3)]));
}

/// 0x00654A0B, 0x00654A89: the answer starts at 0, so no table (by number or name, or no tables at all, the
/// table alone given) pushes 0.
#[test]
fn get_m2da_rows_0x006549d0_pushes_zero_for_no_table() {
    let host = Rows::default();
    let cases: [(Option<&Rows>, &[Value]); 3] = [
        (Some(&host), &[I(6), text("")]),
        (Some(&host), &[I(-1), text("other")]),
        (None, &[I(5)]),
    ];
    for (host, cells) in cases {
        let got = over_host(host.map(|h| h as &dyn Data), GET_M2DA_ROWS, cells);
        assert_eq!(got, (true, vec![I(BENEATH), I(0)]), "{cells:?}");
    }
}

/// A host whose table 5 has the rows of IDs 10, 20 and 30 and whose table named "named" (number -1) has 7 and 8; no
/// other. Each row asked for is written down: (table, index, file).
#[derive(Default)]
struct RowIds {
    asked: RefCell<Vec<(i32, i32, String)>>,
}

impl Data for RowIds {
    fn m2da_row_id(&self, table: i32, index: i32, file: &str) -> Option<i32> {
        self.asked.borrow_mut().push((table, index, file.to_owned()));
        let rows: &[i32] = match (table, file) {
            (5, _) => &[10, 20, 30],
            (-1, "named") => &[7, 8],
            _ => return None,
        };
        rows.get(usize::try_from(index).ok()?).copied()
    }
}

/// GETM2DAROWIDFROMROWINDEX 0x006543B0 pops the table (0x006543F1), the row index (0x0065440D), then for more than
/// 2 arguments the file name (0x00654439, `CMP argc,2 / JLE` at 0x0065441F); a call of 2 has the empty name. One
/// int is pushed (0x006544AD), the value beneath kept. A failed pop of the index is the command's error
/// (0x00654414), no table asked and nothing pushed.
#[test]
fn get_m2da_row_id_from_row_index_0x006543b0_pops_table_index_then_the_name_for_more_than_two() {
    let host = RowIds::default();
    let three = over_host(Some(&host), GET_M2DA_ROW_ID_FROM_ROW_INDEX, &[I(5), I(1), text("file")]);
    assert_eq!(three, (true, vec![I(BENEATH), I(20)]));
    let two = over_host(Some(&host), GET_M2DA_ROW_ID_FROM_ROW_INDEX, &[I(5), I(2)]);
    assert_eq!(two, (true, vec![I(BENEATH), I(30)]));
    assert_eq!(*host.asked.borrow(), [(5, 1, "file".to_owned()), (5, 2, String::new())]);
    let host = RowIds::default();
    let (answer, stack) = over_host(
        Some(&host),
        GET_M2DA_ROW_ID_FROM_ROW_INDEX,
        &[I(5), text("1"), text("file")],
    );
    assert!(!answer);
    assert!(host.asked.borrow().is_empty());
    assert!(!stack.contains(&I(20)), "{stack:?}");
}

/// The row's ID pushed, the table found by its number (FindTable 0x004DF580, 0x0065445A-0x00654468: the name then
/// unused) or, for -1, the one named by the file (FindTableByName 0x004E0590, 0x0065446F-0x0065447D); the table's
/// getter asked the "ID" column (hash 0x66FBC936) of the row at the index (0x0065448A-0x006544A0): index i, from 0,
/// is the i-th row's ID. The answer starts at -1 (0x00654484) and no table skips the getter (0x00654488), so no
/// table (by number or name, or no tables at all) pushes -1, as does an index before the first row or past the
/// last.
#[test]
fn get_m2da_row_id_from_row_index_0x006543b0_pushes_the_id_of_the_row_at_the_index() {
    let host = RowIds::default();
    for (host, cells, id) in [
        (Some(&host), [I(5), I(0), text("named")], 10),
        (Some(&host), [I(5), I(0), text("other")], 10),
        (Some(&host), [I(5), I(1), text("")], 20),
        (Some(&host), [I(5), I(2), text("")], 30),
        (Some(&host), [I(-1), I(1), text("named")], 8),
        (Some(&host), [I(6), I(0), text("")], -1),
        (Some(&host), [I(-1), I(0), text("other")], -1),
        (Some(&host), [I(5), I(-1), text("")], -1),
        (Some(&host), [I(5), I(3), text("")], -1),
        (Some(&host), [I(5), I(100), text("")], -1),
        (None, [I(5), I(0), text("")], -1),
    ] {
        let got = over_host(host.map(|h| h as &dyn Data), GET_M2DA_ROW_ID_FROM_ROW_INDEX, &cells);
        assert_eq!(got, (true, vec![I(BENEATH), I(id)]), "{cells:?}");
    }
}

/// A host whose tables 5 and -1 both hold, at row ID 2 and column hash 70, the int 11, at row 3 and hash 70 the int
/// -4, and no other cell. Each cell asked is written down: (table, hash, row).
#[derive(Default)]
struct Cells {
    asked: RefCell<Vec<(i32, i32, i32)>>,
}

impl Data for Cells {
    fn m2da_int_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<i32> {
        self.asked.borrow_mut().push((table, column_hash, row));
        match (table, column_hash, row) {
            (5 | -1, 70, 2) => Some(11),
            (5 | -1, 70, 3) => Some(-4),
            _ => None,
        }
    }
}

/// GETHASHEDM2DAINT 0x00654700 pops the table (0x0065472D), the column hash (0x0065474C), then the row
/// (0x00654760), and asks the table's getter (row, hash) (0x0065478E-0x0065479A): the cell's int is pushed as it
/// is, a negative one too (0x0065479C-0x006547A7), one int, the value beneath kept.
#[test]
fn get_hashed_m2da_int_0x00654700_pushes_the_cell_at_the_row_and_hash() {
    let host = Cells::default();
    let got = over_host(Some(&host), GET_HASHED_M2DA_INT, &[I(5), I(70), I(2)]);
    assert_eq!(got, (true, vec![I(BENEATH), I(11)]));
    assert_eq!(*host.asked.borrow(), [(5, 70, 2)]);
    let negative = over_host(Some(&host), GET_HASHED_M2DA_INT, &[I(5), I(70), I(3)]);
    assert_eq!(negative, (true, vec![I(BENEATH), I(-4)]));
}

/// 0x0065476C-0x0065476F: table -1 asks no table, even one the host would answer for, and pushes 0, the answer's
/// start (0x00654725).
#[test]
fn get_hashed_m2da_int_0x00654700_asks_no_table_for_minus_one() {
    let host = Cells::default();
    let got = over_host(
        Some(&host),
        GET_HASHED_M2DA_INT,
        &[I(HASHED_M2DA_NO_TABLE), I(70), I(2)],
    );
    assert_eq!(got, (true, vec![I(BENEATH), I(0)]));
    assert!(host.asked.borrow().is_empty());
}

/// 0 pushed: a table the install lacks (FindTable null, 0x00654782), or no tables at all; a row or a hash the table
/// lacks leaves the answer at 0 (0x00654725, 0x0065479C), the hash and the row the other way round too.
#[test]
fn get_hashed_m2da_int_0x00654700_pushes_zero_for_a_missing_table_or_cell() {
    let host = Cells::default();
    for (host, cells) in [
        (Some(&host), [I(6), I(70), I(2)]),
        (None, [I(5), I(70), I(2)]),
        (Some(&host), [I(5), I(71), I(2)]),
        (Some(&host), [I(5), I(70), I(4)]),
        (Some(&host), [I(5), I(2), I(70)]),
    ] {
        let got = over_host(host.map(|h| h as &dyn Data), GET_HASHED_M2DA_INT, &cells);
        assert_eq!(got, (true, vec![I(BENEATH), I(0)]), "{cells:?}");
    }
}

/// 0x0065472D, 0x0065474C, 0x00654760: any pop that is not an int is the command's error (0x00654736): no table
/// asked and no answer pushed.
#[test]
fn get_hashed_m2da_int_0x00654700_fails_on_a_non_int_argument() {
    for cells in [
        [text("5"), I(70), I(2)],
        [I(5), text("5"), I(2)],
        [I(5), I(70), text("5")],
    ] {
        let host = Cells::default();
        let (answer, stack) = over_host(Some(&host), GET_HASHED_M2DA_INT, &cells);
        assert!(!answer, "{cells:?}");
        assert!(host.asked.borrow().is_empty(), "{cells:?}");
        assert!(!stack.contains(&I(11)) && !stack.contains(&I(0)), "{stack:?}");
    }
}
