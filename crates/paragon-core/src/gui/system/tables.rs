/// The count `GetNum2DARows` answers when `GdaStore::FindTable` finds no table: the count's local is zeroed
/// (0x0051C506) and the call of its slot +0x14 skipped (`JZ` at 0x0051C51D). Code's own value, not one read from a
/// table.
pub(super) const MISSING_TABLE_COUNT: i32 = 0;

/// `GuiFSCommand::GetNum2DARows` 0x0051C4B0, a movie's "<table>": the whole argument made a wide string (0x0051C4ED)
/// and read by `ForScript_StringToInt` (0x0051C50E, `wcstol` base 0: leading blanks skipped, the base from the prefix,
/// the rest ignored, 0 for no digits), the table of that m2da number found (`GdaStore::FindTable` 0x0051C516) and its
/// row count taken (slot +0x14, 0x0051C526); no such table is 0 rows. The count is always answered, as a number (`FILD`
/// 0x0051C52C, the return value's type 3 at 0x0051C53B, `SetFSCommandReturnValue` 0x0051C543). `rows` is the table's
/// row count, none where there is no table.
pub fn gui_fs_command_get_num_2da_rows(args: &str, rows: impl FnOnce(i32) -> Option<usize>) -> f64 {
    let count = rows(crate::scripting::strings::wcstol(args)).map_or(MISSING_TABLE_COUNT, |n| n as i32);
    f64::from(count)
}

/// A data table's column as a 2DA fscommand names it: a name the host hashes as the table's columns are hashed (the
/// name lowercased, `String::ToLowerAscii` 0x004C3970, then `Crc32Wide` 0x004CA9A0 of its UTF-16), the hash itself, or
/// its place among the table's columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellColumn<'a> {
    Name(&'a str),
    Hash(u32),
    Place(u32),
}

/// How a 2DA fscommand's argument gives its column: the next word, a name ([`CellColumn::Name`]), or an unsigned int, a
/// hash ([`CellColumn::Hash`]) or a place ([`CellColumn::Place`]).
#[derive(Clone, Copy)]
enum ColumnRead {
    Name,
    Hash,
    Place,
}

/// A 2DA fscommand's cell: the table (its m2da number), the row (its ID, or with `row_is_index` its place among the
/// table's rows) and the column; `typed` says the movie gets the cell as its own kind of value (the M2DA form), not as
/// text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellAsk<'a> {
    pub table: i32,
    pub row: i32,
    pub row_is_index: bool,
    pub column: CellColumn<'a>,
    pub typed: bool,
}

/// The int a 2DA fscommand's table and row are before its stream gives one (each zeroed before its `operator>>(int&)`,
/// as at 0x005213B2 and 0x005211B2).
const CELL_ASK_NO_INT: i32 = 0;

/// The column hash or place a 2DA fscommand reads before its stream gives one (0, stored at 0x00521035 and 0x00521685).
const CELL_ASK_NO_HASH: u32 = 0;

/// The next word a wide string stream reads into a wide string (`operator>>(wistream&, wstring&)` 0x004C4830 through
/// 0x004C4BE0): blanks skipped, then all up to the next blank; nothing there gives the empty string (0x004C4BF7 to
/// 0x004C4C07 assign the empty literal 0x00ADEF14 on a failed read).
fn read_word<'a>(rest: &mut &'a str) -> &'a str {
    let s = rest.trim_start();
    let end = s.find(char::is_whitespace).unwrap_or(s.len());
    *rest = &s[end..];
    &s[..end]
}

/// A 2DA fscommand's argument read as the exe reads it, from one wide stringstream in turn (each value left as preset
/// where the stream gives none, [`crate::game::combat::read_int`] and [`crate::game::combat::read_unsigned`]; after a
/// failed read the stream gives nothing more):
/// - `Get2DAValueByColumnName` 0x00521320, "<table> <row ID> <column name>": two ints (0x005213BA, 0x005213CC), then
///   the next word (0x005213F1), hashed (0x00521422); the cell by the row's ID (the table's slot +0x50, 0x00521474).
/// - `Get2DAValueByRowIndexColumnName` 0x00521120, "<table> <row index> <column name>": two ints (0x005211B6,
///   0x005211C8), then the next word (0x005211ED), hashed (0x0052124B); the column's place by its hash (slot +0x18,
///   0x00521268), the cell by place (`Gui_Get2DACellAsString` 0x0051C580).
/// - `Get2DAValueByRowIndexColumnHash` 0x00520F80, "<table> <row index> <column hash>": two ints (0x00521015,
///   0x00521027) and an unsigned int (0x00521039); the column's place by the hash (slot +0x18, 0x00521071).
/// - `GetM2DAValueByIndex` 0x00520870, "<table> <row index> <column index>": two ints (0x00520906, 0x00520918) and an
///   unsigned int (0x0052092A); the cell's type and value by the row's place and the column's place
///   (`GetCellTypeByIndices` and the typed `Get*ByIndices`), typed.
/// - `GetM2DAValue` 0x00520AD0, "<table> <row ID> <column hash>": two ints (0x00520B66, 0x00520B78) and an unsigned int
///   (0x00520B8A); the cell by the row's ID and the column's hash (the table's slots +0x50 for its type, 0x00520BEA,
///   then +0x28 int, +0x24 float, +0x2C bool, +0x20 text), typed.
/// - `Get2DAValue` 0x00520D30, "<table> <row ID> <column hash>": two ints (0x00520DC6, 0x00520DD8) and an unsigned int
///   (0x00520DEA), each zeroed first (0x00520DC2, 0x00520DD4, 0x00520DE6); the cell by the row's ID and the column's
///   hash (slot +0x50 for its type, 0x00520E3E, then +0x28 int and +0x2C bool through `IntToString`, +0x24 float
///   through `FloatToString`, +0x20 text), as text: always a string (type 5, 0x00520F24), empty where there is no table
///   (0x00520E1A) or no cell of a known type (0x00520EE8).
/// - `Get2DAValueByIndex` 0x005215D0, "<table> <row index> <column index>": two ints (0x00521665, 0x00521677) and an
///   unsigned int (0x00521689), each zeroed first (0x00521661, 0x00521673, 0x00521685); the table found (`FindTable`,
///   0x005216B0), the cell by the row's place and the column's place (`Gui_Get2DACellAsString` 0x0051C580, 0x005216CC),
///   as text: always a string (type 5, 0x005216F3), empty with no table (0x005216B7) or no cell of a known type.
///
/// None for another command.
pub fn gui_fs_command_cell_ask<'a>(command: &str, args: &'a str) -> Option<CellAsk<'a>> {
    let (row_is_index, read, typed) = match command {
        "Get2DAValue" => (false, ColumnRead::Hash, false),
        "Get2DAValueByColumnName" => (false, ColumnRead::Name, false),
        "Get2DAValueByRowIndexColumnName" => (true, ColumnRead::Name, false),
        "Get2DAValueByRowIndexColumnHash" => (true, ColumnRead::Hash, false),
        "Get2DAValueByIndex" => (true, ColumnRead::Place, false),
        "GetM2DAValueByIndex" => (true, ColumnRead::Place, true),
        "GetM2DAValue" => (false, ColumnRead::Hash, true),
        _ => return None,
    };
    let mut rest = args;
    let mut failed = false;
    let mut int = |rest: &mut &str| {
        if let Some(v) = (!failed).then(|| crate::game::combat::read_int(rest)).flatten() {
            v
        } else {
            failed = true;
            CELL_ASK_NO_INT
        }
    };
    let table = int(&mut rest);
    let row = int(&mut rest);
    let unsigned = |rest: &mut &str| {
        (!failed)
            .then(|| crate::game::combat::read_unsigned(rest))
            .flatten()
            .unwrap_or(CELL_ASK_NO_HASH)
    };
    let column = match read {
        ColumnRead::Name if failed => CellColumn::Name(""),
        ColumnRead::Name => CellColumn::Name(read_word(&mut rest)),
        ColumnRead::Hash => CellColumn::Hash(unsigned(&mut rest)),
        ColumnRead::Place => CellColumn::Place(unsigned(&mut rest)),
    };
    Some(CellAsk {
        table,
        row,
        row_is_index,
        column,
        typed,
    })
}

/// The answer of `GuiFSCommand::Get2DAValue` 0x00520D30 (and the other untyped 2DA forms) for the cell found, given as
/// its number, its text and whether its column is a float: the cell written by its column's type
/// ([`gui_get_2da_cell_as_string`](crate::gui_get_2da_cell_as_string): an int with `IntToString` at 0x00520E6D, a float
/// with `FloatToString` at 0x00520EA5, a bool as 1 or 0 at 0x00520ECF, a text as it is at 0x00520EFF). With no table
/// (`JZ` at 0x00520E1A) or no cell of a known type (0x00520EE8) the wide string stays empty. It is always answered as a
/// string (type 5, 0x00520F24).
pub fn gui_fs_command_get_2da_value(cell: Option<(Option<f64>, Option<&str>, bool)>) -> String {
    cell.and_then(|(number, text, float)| crate::gui_get_2da_cell_as_string(number, text, float))
        .unwrap_or_default()
}

/// A table cell found by an M2DA fscommand, by its column's type as the table's slot +0x50 answers it (0x00520BEA): a
/// string (type 0) or resource (type 4), an int (type 1), a float (type 2) or a bool (type 3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum M2daCell<'a> {
    Text(&'a str),
    Int(i32),
    Float(f32),
    Bool(bool),
}

/// What an M2DA fscommand hands the movie (`GuiMovie::SetFSCommandReturnValue` 0x00518830, the value's type at +0):
/// null (type 1), a bool (type 2), a number (type 3) or a string (type 5).
#[derive(Clone, Debug, PartialEq)]
pub enum M2daValue {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
}

/// The answer of `GuiFSCommand::GetM2DAValue` 0x00520AD0 (and `GetM2DAValueByIndex` 0x00520870) for the cell found:
/// null where there is no table or no cell of a known type (type 1, preset at 0x00520BA5); an int as a number (`FILD`,
/// 0x00520C0D), a float widened to a number (`FLD float`, 0x00520C41), a bool as a bool (type 2, 0x00520C74), a string
/// or resource as its text (type 5, 0x00520CBA). An answer is always set (0x00520CCD).
pub fn gui_fs_command_get_m2da_value(cell: Option<M2daCell>) -> M2daValue {
    match cell {
        None => M2daValue::Null,
        Some(M2daCell::Int(v)) => M2daValue::Number(f64::from(v)),
        Some(M2daCell::Float(v)) => M2daValue::Number(f64::from(v)),
        Some(M2daCell::Bool(v)) => M2daValue::Bool(v),
        Some(M2daCell::Text(t)) => M2daValue::String(t.to_owned()),
    }
}
