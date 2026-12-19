//! The game's file types read in pure Rust over `paragon_formats`, in place of DAOLib's core through the shim (issue
//! #565): the walk grid, the clips, the wind, the talk tables, the campaign, the compiled scripts, the characters'
//! looks, the areas, the head morphs and presets, and character creation's morph config. Each keeps the public names,
//! fields and signatures the shim's wrappers had, and DAOLib's semantics.

use crate::{Error, Index};
use paragon_formats::{gda, m2da};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

mod area;
mod assets;
mod character;
mod morph;
mod scripts;

pub use self::area::*;
pub use self::assets::*;
pub use self::character::*;
pub use self::morph::*;
pub use self::scripts::*;

/// A reader's error as the crate's.
fn error(e: impl std::fmt::Display) -> Error {
    Error(e.to_string())
}

type GdaFile = OnceLock<crate::Result<Option<Arc<gda::Table>>>>;

struct GdaStore {
    merged: m2da::Store,
    // A failure in m2da_base can affect every worksheet. A failed part affects only its own worksheet.
    failures: HashMap<Option<i32>, Error>,
}

/// The data tables read of one install, kept on it ([`Index::kept`]): each table file asked for, and the game's table
/// store (m2da_base and every worksheet it names, merged as `GdaStore::Load` 0x004E0BF0 merges them) built the first
/// time a merged table is asked for.
#[derive(Default)]
pub struct GdaTables {
    /// Each table file by its name in lower case, including absent files and errors.
    files: Mutex<HashMap<String, Arc<GdaFile>>>,
    store: OnceLock<GdaStore>,
}

pub(crate) type Tables = GdaTables;

impl GdaTables {
    /// The tables kept on an install.
    pub fn of(index: &Index) -> Arc<Self> {
        index.kept(Self::default)
    }

    /// A table file by its name ("apr_base.gda", any case), read the first time it is asked for.
    pub fn file(&self, index: &Index, name: &str) -> Option<Arc<gda::Table>> {
        self.read_file(index, name).ok().flatten()
    }

    fn read_file(&self, index: &Index, name: &str) -> crate::Result<Option<Arc<gda::Table>>> {
        let key = name.to_ascii_lowercase();
        // Reserve the entry before reading: concurrent callers share one parse, including failures.
        let file = self
            .files
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(key)
            .or_default()
            .clone();
        file.get_or_init(|| {
            let Some(bytes) = index.read_optional(name)? else {
                return Ok(None);
            };
            gda::Table::parse(bytes)
                .map(|table| Some(Arc::new(table)))
                .map_err(|e| Error(format!("{name}: {e}")))
        })
        .clone()
    }

    fn merged(&self, index: &Index) -> &GdaStore {
        self.store.get_or_init(|| {
            let listing = index.listed_files(".gda").unwrap_or_default();
            let mut failures = HashMap::new();
            let mut merged = m2da::Store::load_with(&listing, |worksheet, name| match self.read_file(index, name) {
                Ok(table) => table,
                Err(e) => {
                    failures.entry(worksheet).or_insert(e);
                    None
                }
            });
            merged.load_files(&index.standalone_gdas(), |name| self.file(index, name));
            GdaStore { merged, failures }
        })
    }

    /// The table store, built from every `.gda` the install lists, in the game's order.
    pub fn store(&self, index: &Index) -> &m2da::Store {
        &self.merged(index).merged
    }

    /// A merged table by its m2da_base number.
    pub fn worksheet(&self, index: &Index, worksheet: i32) -> Option<&m2da::Merged> {
        self.store(index).find_table(worksheet)
    }

    /// A worksheet used by appearance assembly, where a skipped part could silently change the model.
    fn read_worksheet(&self, index: &Index, worksheet: i32) -> crate::Result<Option<&m2da::Merged>> {
        let store = self.merged(index);
        if let Some(e) = store
            .failures
            .get(&None)
            .or_else(|| store.failures.get(&Some(worksheet)))
        {
            return Err(e.clone());
        }
        Ok(store.merged.find_table(worksheet))
    }
}

/// A data table's cell. The common numeric type preserves both GFF4 F64 fields and all 32-bit IDs and bitmasks.
/// Game rules convert to their field's type before doing arithmetic.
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

    pub fn into_text(self) -> Option<String> {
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

/// A table's row read whole: each cell with its column's hash, in the columns' order; a cell that is neither number
/// nor text left out.
#[derive(Clone, Debug, PartialEq)]
pub struct Row(pub Vec<(u32, Cell)>);

impl Row {
    /// Reads all cells of row index `row` from a merged M2DA table in its first part's column order.
    pub fn of_merged(merged: &m2da::Merged, row: usize) -> Self {
        let columns = merged.parts().first().map_or(&[][..], |part| part.columns());
        Self(
            columns
                .iter()
                .enumerate()
                .filter_map(|(col_idx, col)| Some((col.hash, Cell::from(merged.cell(row, col_idx)?))))
                .collect(),
        )
    }

    /// The cell of a column by its name, in any case.
    pub fn get(&self, column: &str) -> Option<&Cell> {
        self.hashed(gda::hash(column))
    }

    /// The cell of a column by its hash ([`gda::hash`]).
    pub fn hashed(&self, column: u32) -> Option<&Cell> {
        self.0.iter().find(|(hash, _)| *hash == column).map(|(_, cell)| cell)
    }
}

impl Index {
    /// The row the game takes of a merged table by its m2da_base ID, by the row's ID, every cell at once.
    pub(crate) fn worksheet_cells(&self, worksheet: i32, id: i32) -> crate::Result<Row> {
        let _phase = crate::profile::phase("core worksheet_cells");
        let tables = Tables::of(self);
        let merged = tables
            .worksheet(self, worksheet)
            .ok_or_else(|| Error(format!("no worksheet {worksheet}")))?;
        let row_idx = merged
            .find_row(id)
            .ok_or_else(|| Error(format!("no row {id} in worksheet {worksheet}")))?;
        Ok(Row::of_merged(merged, row_idx))
    }
}
