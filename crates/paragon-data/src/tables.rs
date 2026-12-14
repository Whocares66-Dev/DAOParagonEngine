//! The install's data tables (`.gda`) as Paragon asks them: a cell, a row, the rows and the columns of a table file the
//! game takes, or of a merged table (a worksheet) by its m2da_base number. Read by paragon-formats ([`gda`], [`m2da`])
//! and kept on the install ([`paragon_assets::Index::kept`]); [`Tables`] is the reads, on the install.
//!
//! A column is asked by its name, hashed as the game hashes it ([`gda::hash`]), or by that hash: a table holds the
//! hashes alone, the exe pushes the hash where it reads a cell, and the scripts' hashed reads hand one over. No read
//! here needs a column's name back from its hash, so no schema of names is kept (DAOLib's generated one is not needed;
//! the columns core's rules read are declared in `paragon_core::tables`, each checked against the install by this
//! crate's tests).
//!
//! The merged tables are the game's table store, built as `GdaStore::Load` (0x004E0BF0) builds it at start, the first
//! time a merged table is asked for, from every `.gda` the install lists in the game's order. They follow the exe where
//! DAOLib's merge did not ([`m2da`] says where): a column is found among the first part's columns alone, and a cell is
//! read by that column's ordinal in its row's own part.

use paragon_assets::{GdaTables, Index};
use paragon_formats::{gda, m2da};
mod file;

pub(crate) use file::{File, ascii_lowercase};

/// What was not there: the table, the row, the column or the cell asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing(pub String);

impl std::fmt::Display for Missing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Missing {}

pub type Result<T> = std::result::Result<T, Missing>;

fn missing<T>(what: impl Into<String>) -> Result<T> {
    Err(Missing(what.into()))
}

/// A data table's cell: a number (an int, a bool or a float, as a float) or a text.
#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Number(f64),
    Text(String),
}

impl Cell {
    pub fn number(&self) -> Option<f64> {
        if let Self::Number(n) = self { Some(*n) } else { None }
    }

    pub fn text(&self) -> Option<&str> {
        if let Self::Text(t) = self { Some(t) } else { None }
    }

    pub(crate) fn into_text(self) -> Option<String> {
        if let Self::Text(t) = self { Some(t) } else { None }
    }
}

impl From<gda::Cell> for Cell {
    fn from(cell: gda::Cell) -> Self {
        match cell {
            gda::Cell::Int(n) => Self::Number(n as f64),
            gda::Cell::Float(f) => Self::Number(f),
            gda::Cell::Text(t) => Self::Text(t),
        }
    }
}

/// A data table's row read whole ([`Tables::table_row`], [`Tables::worksheet_row`]): each cell with its column's hash,
/// in the columns' order; a cell that is neither number nor text left out.
#[derive(Clone, Debug, PartialEq)]
pub struct Row(Vec<(u32, Cell)>);

impl Row {
    /// The cell of a column by its name, in any case.
    pub fn get(&self, column: &str) -> Option<&Cell> {
        self.hashed(gda::hash(column))
    }

    /// The cell of a column by its hash ([`gda::hash`]).
    pub fn hashed(&self, column: u32) -> Option<&Cell> {
        self.0.iter().find(|(hash, _)| *hash == column).map(|(_, cell)| cell)
    }
}

/// Read a merged table through an already-fetched [`GdaTables`] without touching `Index::kept`.
pub(crate) fn with_worksheet_in<T>(
    tables: &GdaTables,
    index: &Index,
    worksheet: i32,
    read: impl FnOnce(&m2da::Merged) -> Option<T>,
) -> Option<T> {
    read(tables.worksheet(index, worksheet)?)
}

pub(crate) fn worksheet_cell_in(
    tables: &GdaTables,
    index: &Index,
    worksheet: i32,
    row: i32,
    column: u32,
) -> Option<Cell> {
    with_worksheet_in(tables, index, worksheet, |merged| {
        merged
            .cell(merged.find_row(row)?, merged.find_column(column)?)
            .map(Cell::from)
    })
}

pub(crate) fn worksheet_cell_is_float_in(
    tables: &GdaTables,
    index: &Index,
    worksheet: i32,
    row: i32,
    column: u32,
) -> bool {
    with_worksheet_in(tables, index, worksheet, |merged| {
        merged.cell_type(merged.find_row(row)?, merged.find_column(column)?)
    }) == Some(gda::CellType::Float)
}

fn worksheet_table<'a>(tables: &'a GdaTables, index: &Index, worksheet: i32) -> Result<&'a m2da::Merged> {
    match tables.worksheet(index, worksheet) {
        Some(merged) => Ok(merged),
        None => missing(format!("m2da_base names no worksheet {worksheet}")),
    }
}

fn merged_row_index(merged: &m2da::Merged, table: impl std::fmt::Display, id: i32) -> Result<usize> {
    match merged.find_row(id) {
        Some(row) => Ok(row),
        None => missing(format!("{table} has no row {id}")),
    }
}

fn merged_cell(merged: &m2da::Merged, table: impl std::fmt::Display, row: i32, column: u32) -> Result<Cell> {
    let at = merged_row_index(merged, &table, row)?;
    let Some(c) = merged.find_column(column) else {
        return missing(format!("{table} has no column of hash {column:#010X}"));
    };
    match merged.cell(at, c) {
        Some(cell) => Ok(cell.into()),
        None => missing(format!("{table}'s row {row} has no cell of hash {column:#010X}")),
    }
}

fn merged_rows(merged: &m2da::Merged) -> Vec<i32> {
    merged.rows().iter().map(|r| r.id).collect()
}

fn merged_row(merged: &m2da::Merged, table: impl std::fmt::Display, id: i32) -> Result<Row> {
    let at = merged_row_index(merged, &table, id)?;
    let Some(first) = merged.parts().first() else {
        return Ok(Row(Vec::new()));
    };
    Ok(Row(first
        .columns()
        .iter()
        .enumerate()
        .filter_map(|(c, column)| Some((column.hash, Cell::from(merged.cell(at, c)?))))
        .collect()))
}

/// The install's data tables, read through paragon-formats and kept on the install. A cell is a [`Cell`]; a read that
/// finds no table, row, column or cell is [`Missing`].
///
/// By default, [`Tables::table_cell`], [`Tables::table_number`], [`Tables::table_row`] and [`Tables::table_rows`]
/// resolve any `.gda` belonging to an `m2da_base` worksheet through the merged M2DA worksheet (so expansion and DLC
/// extension tables are included automatically), falling back to a single `.gda` file only for standalone tables not
/// governed by `m2da_base` (such as `statecnt_*.gda` or `sst_*.gda`). Use [`Tables::file_cell`], [`Tables::file_row`]
/// or [`Tables::file_rows`] only where unmerged single-file semantics are explicitly required.
pub trait Tables {
    /// A cell of a table by name ("apr_base.gda", "sound_gui.gda", "statecnt_door.gda"), resolved through its merged
    /// M2DA worksheet when governed by `m2da_base` and otherwise from the single `.gda` file.
    fn table_cell(&self, table: &str, row: i32, column: &str) -> Result<Cell>;

    /// A number of a table by name: the cell of the row whose ID is `id` in the column named `column`, resolved
    /// through its merged M2DA worksheet when governed by `m2da_base` and otherwise from the single `.gda` file; a text
    /// cell is none.
    fn table_number(&self, table: &str, id: i32, column: &str) -> Result<f64>;

    /// A row of a table by name by its ID, every cell at once, resolved through its merged M2DA worksheet when
    /// governed by `m2da_base` and otherwise from the single `.gda` file.
    fn table_row(&self, table: &str, id: i32) -> Result<Row>;

    /// The IDs of the rows of a table by name, resolved through its merged M2DA worksheet when governed by `m2da_base`
    /// and otherwise from the single `.gda` file in file order.
    fn table_rows(&self, table: &str) -> Result<Vec<i32>>;

    /// Explicit single-file escape hatch: a cell of one unmerged `.gda` file, without M2DA worksheet merging.
    fn file_cell(&self, table: &str, row: i32, column: &str) -> Result<Cell>;

    /// Explicit single-file escape hatch: a row of one unmerged `.gda` file, without M2DA worksheet merging.
    fn file_row(&self, table: &str, id: i32) -> Result<Row>;

    /// Explicit single-file escape hatch: the row IDs of one unmerged `.gda` file in file order, without M2DA
    /// worksheet merging.
    fn file_rows(&self, table: &str) -> Result<Vec<i32>>;

    /// The columns of one table file as the game takes it (`bitm_base.gda`, one part of a worksheet), in the file's
    /// order: each its hash ([`gda::hash`]) and its GFF4 type as the rows' template holds it (`gff4::Type`'s number),
    /// none where the template has no such field.
    fn worksheet_column_types(&self, file: &str) -> Result<Vec<(u32, Option<u16>)>>;

    /// A cell of a merged table by its m2da_base number, its row's ID and its column's name.
    fn worksheet_cell(&self, worksheet: i32, row: i32, column: &str) -> Result<Cell>;

    /// A cell of a merged table by its m2da_base number, its row's ID and its column's hash ([`gda::hash`]): the column
    /// found among the first part's columns (`M2DA::FindColumn` 0x004EC0E0), the cell read by the type its field has in
    /// the row's own part.
    fn worksheet_cell_hashed(&self, worksheet: i32, row: i32, column: u32) -> Result<Cell>;

    /// Whether a cell of a merged table is a float: its type a float as `M2DA::GetCellTypeByIndices` (0x004EC580)
    /// answers it, which `Gui_Get2DACellAsString` (0x0051C580) asks before it reads the cell through the M2DA's float
    /// slot and writes it with `%f`; an int, a bool, a string or no cell is not.
    fn worksheet_cell_is_float(&self, worksheet: i32, row: i32, column: u32) -> bool;

    /// The IDs of a merged table's rows by its m2da_base number, sorted by ID as the engine's one row vector is
    /// (`M2DA::InsertRowForId` 0x004EC910): a row index is a place in this list.
    fn worksheet_rows(&self, worksheet: i32) -> Result<Vec<i32>>;

    /// The hashes of a merged table's columns by its m2da_base number, the ID column too: its first part's, among which
    /// a column is found (`M2DA::FindColumn` 0x004EC0E0).
    fn worksheet_columns(&self, worksheet: i32) -> Result<Vec<u32>>;

    /// The row the game takes of a merged table by its m2da_base number, by the row's ID, every cell at once: each of
    /// [`Tables::worksheet_columns`] read as [`Tables::worksheet_cell_hashed`] reads it.
    fn worksheet_row(&self, worksheet: i32, id: i32) -> Result<Row>;
}

fn keyed_file(index: &Index, table: &str) -> Result<std::sync::Arc<File>> {
    match File::of(index, table) {
        Some(file) if file.id_column.is_some() => Ok(file),
        _ => missing(format!("no table {table} with an ID column")),
    }
}

impl Tables for Index {
    fn table_cell(&self, table: &str, row: i32, column: &str) -> Result<Cell> {
        let kept = GdaTables::of(self);
        if let Some(merged) = kept.store(self).merged_for_file(table) {
            return merged_cell(merged, table, row, gda::hash(column))
                .map_err(|Missing(what)| Missing(format!("{what} (column {column})")));
        }
        self.file_cell(table, row, column)
    }

    fn table_number(&self, table: &str, id: i32, column: &str) -> Result<f64> {
        match self.table_cell(table, id, column)? {
            Cell::Number(n) => Ok(n),
            Cell::Text(_) => missing(format!("{table}'s row {id} holds text in {column}")),
        }
    }

    fn table_row(&self, table: &str, id: i32) -> Result<Row> {
        let kept = GdaTables::of(self);
        if let Some(merged) = kept.store(self).merged_for_file(table) {
            return merged_row(merged, table, id);
        }
        self.file_row(table, id)
    }

    fn table_rows(&self, table: &str) -> Result<Vec<i32>> {
        let kept = GdaTables::of(self);
        if let Some(merged) = kept.store(self).merged_for_file(table) {
            return Ok(merged_rows(merged));
        }
        self.file_rows(table)
    }

    fn file_cell(&self, table: &str, row: i32, column: &str) -> Result<Cell> {
        let file = keyed_file(self, table)?;
        let Some(at) = file.row(row) else {
            return missing(format!("{table} has no row {row}"));
        };
        let Some(c) = file.table.find_column(gda::hash(column)) else {
            return missing(format!("{table} has no column {column}"));
        };
        match file.table.cell(at, c) {
            Some(cell) => Ok(cell.into()),
            None => missing(format!("{table}'s row {row} has no cell of {column}")),
        }
    }

    fn file_row(&self, table: &str, id: i32) -> Result<Row> {
        let file = keyed_file(self, table)?;
        let Some(at) = file.row(id) else {
            return missing(format!("{table} has no row {id}"));
        };
        let t = &file.table;
        Ok(Row(t
            .columns()
            .iter()
            .enumerate()
            .filter_map(|(c, column)| Some((column.hash, Cell::from(t.cell(at, c)?))))
            .collect()))
    }

    fn file_rows(&self, table: &str) -> Result<Vec<i32>> {
        let file = keyed_file(self, table)?;
        Ok(file.ids().map(|(_, id)| id).collect())
    }

    fn worksheet_column_types(&self, file: &str) -> Result<Vec<(u32, Option<u16>)>> {
        match File::of(self, file) {
            Some(read) => Ok(read.table.columns().iter().map(|c| (c.hash, c.field_type)).collect()),
            None => missing(format!("no table file {file}")),
        }
    }

    fn worksheet_cell(&self, worksheet: i32, row: i32, column: &str) -> Result<Cell> {
        self.worksheet_cell_hashed(worksheet, row, gda::hash(column))
            .map_err(|Missing(what)| Missing(format!("{what} (column {column})")))
    }

    fn worksheet_cell_hashed(&self, worksheet: i32, row: i32, column: u32) -> Result<Cell> {
        let kept = GdaTables::of(self);
        let merged = worksheet_table(&kept, self, worksheet)?;
        merged_cell(merged, format_args!("worksheet {worksheet}"), row, column)
    }

    fn worksheet_cell_is_float(&self, worksheet: i32, row: i32, column: u32) -> bool {
        let kept = GdaTables::of(self);
        worksheet_cell_is_float_in(&kept, self, worksheet, row, column)
    }

    fn worksheet_rows(&self, worksheet: i32) -> Result<Vec<i32>> {
        let kept = GdaTables::of(self);
        Ok(merged_rows(worksheet_table(&kept, self, worksheet)?))
    }

    fn worksheet_columns(&self, worksheet: i32) -> Result<Vec<u32>> {
        let kept = GdaTables::of(self);
        let merged = worksheet_table(&kept, self, worksheet)?;
        Ok(merged
            .parts()
            .first()
            .map_or_default(|first| first.columns().iter().map(|c| c.hash).collect()))
    }

    fn worksheet_row(&self, worksheet: i32, id: i32) -> Result<Row> {
        let kept = GdaTables::of(self);
        let merged = worksheet_table(&kept, self, worksheet)?;
        merged_row(merged, format_args!("worksheet {worksheet}"), id)
    }
}

/// An area's colour grade, its row of the merged `areadata` worksheet (225): the curve texture the frame's last pass
/// reads per channel, and the HSV values that pass's matrix takes, each none where the row's cell holds no number
/// (`CCArea::ApplyAreaDataGrade` 0x0067AFD0 sets each only where its `GetFloat` answers, the layout's value left
/// otherwise).
#[derive(Clone, Debug, PartialEq)]
pub struct AreaGrade {
    /// The curve texture's name (cc_bhm100), with no extension; empty where the row has none.
    pub curve: String,
    pub brightness: Option<f32>,
    pub contrast: Option<f32>,
    /// Degrees.
    pub hue: Option<f32>,
    pub saturation: Option<f32>,
}

/// The colour grade of the area whose AREA_ID is `area`: its row of the merged `areadata` worksheet (225, covering
/// base Origins plus all expansion and DLC `areadata_*.gda` extensions) for `ColorCurves`, `HSVBrightness`,
/// `HSVContrast`, `HSVHue` and `HSVSaturation`.
pub fn area_grade(install: &Index, area: i32) -> Result<AreaGrade> {
    let row = install.worksheet_row(paragon_core::tables::areadata::ID, area)?;
    let number = |column: &str| row.get(column).and_then(Cell::number).map(|n| n as f32);
    Ok(AreaGrade {
        curve: row
            .get("ColorCurves")
            .and_then(Cell::text)
            .map_or_default(str::to_owned),
        brightness: number("HSVBrightness"),
        contrast: number("HSVContrast"),
        hue: number("HSVHue"),
        saturation: number("HSVSaturation"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn file_reads_and_merged_parts_share_the_daolib_cache() {
        let Some(index) = crate::test_support::install() else {
            return;
        };
        let shared = GdaTables::of(&index);
        let file = File::of(&index, "APR_BASE.GDA").expect("appearance table");
        assert!(Arc::ptr_eq(&file, &File::gda(&index, "apr_base").unwrap()));
        assert!(Arc::ptr_eq(&file.table, &shared.file(&index, "apr_base.gda").unwrap()));
        let merged = worksheet_table(&shared, &index, 2).expect("appearances worksheet");
        assert!(merged.parts().iter().any(|part| Arc::ptr_eq(part, &file.table)));
        assert_eq!(
            index.worksheet_rows(2).unwrap(),
            merged.rows().iter().map(|row| row.id).collect::<Vec<_>>()
        );
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    assert!(Arc::ptr_eq(&GdaTables::of(&index), &shared));
                    assert!(Arc::ptr_eq(&shared.file(&index, "APR_BASE.GDA").unwrap(), &file.table));
                });
            }
        });
    }
}
