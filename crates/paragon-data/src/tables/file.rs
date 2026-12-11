//! Shared table files and their row ID indexes.

use super::Cell;
use paragon_assets::{GdaTables, Index};
use paragon_formats::gda;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

pub(crate) fn ascii_lowercase(name: &str) -> Cow<'_, str> {
    if name.bytes().any(|byte| byte.is_ascii_uppercase()) {
        Cow::Owned(name.to_ascii_lowercase())
    } else {
        Cow::Borrowed(name)
    }
}

/// A table file as read, with its rows indexed on demand.
pub(crate) struct File {
    pub(super) table: Arc<gda::Table>,
    /// The column `ID`'s place; none for a table without one, whose rows are found by no ID.
    pub(super) id_column: Option<usize>,
    /// Each ID's first row in the file's order.
    rows: OnceLock<HashMap<i32, usize>>,
    /// All readable IDs in file order, including duplicates.
    row_ids: OnceLock<Vec<i32>>,
}

impl File {
    pub(crate) fn of(index: &Index, name: &str) -> Option<Arc<Self>> {
        let name = ascii_lowercase(name);
        let cache = index.kept(FileCache::default);
        match name.strip_suffix(".gda") {
            Some(stem) => cached(&cache, |files| &mut files.by_stem, stem, || Self::load(index, &name)),
            None => cached(&cache, |files| &mut files.by_name, &name, || Self::load(index, &name)),
        }
    }

    /// The same cache entry as a filename ending in `.gda`, with the extension built only on a miss.
    pub(crate) fn gda(index: &Index, lower_stem: &str) -> Option<Arc<Self>> {
        let cache = index.kept(FileCache::default);
        cached(
            &cache,
            |files| &mut files.by_stem,
            lower_stem,
            || Self::load(index, &format!("{lower_stem}.gda")),
        )
    }

    fn load(index: &Index, name: &str) -> Option<Arc<Self>> {
        let table = GdaTables::of(index).file(index, name)?;
        Some(Arc::new(Self {
            id_column: table.find_column(gda::ID),
            table,
            rows: OnceLock::new(),
            row_ids: OnceLock::new(),
        }))
    }

    /// The rows' IDs in the file's order: each row's `ID` cell that is an int.
    pub(super) fn ids(&self) -> impl Iterator<Item = (usize, i32)> + '_ {
        let id_column = self.id_column;
        (0..self.table.row_count()).filter_map(move |row| match self.table.cell(row, id_column?) {
            Some(gda::Cell::Int(id)) => Some((row, id as i32)),
            _ => None,
        })
    }

    pub(crate) fn row_ids(&self) -> Option<&[i32]> {
        self.id_column?;
        Some(self.row_ids.get_or_init(|| self.ids().map(|(_, id)| id).collect()))
    }

    /// The first row of an ID.
    pub(super) fn row(&self, id: i32) -> Option<usize> {
        self.id_column?;
        let rows = self.rows.get_or_init(|| {
            let mut rows = HashMap::new();
            for (row, id) in self.ids() {
                rows.entry(id).or_insert(row);
            }
            rows
        });
        rows.get(&id).copied()
    }

    pub(crate) fn columns(&self) -> &[gda::Column] {
        self.table.columns()
    }

    pub(crate) fn cell(&self, id: i32, column: u32) -> Option<Cell> {
        let at = self.row(id)?;
        self.table.cell(at, self.table.find_column(column)?).map(Cell::from)
    }

    /// Select a few cells as a whole-row read would, using the first readable cell of each hash.
    pub(crate) fn row_cells<const N: usize>(&self, id: i32, columns: &[u32; N]) -> Option<[Option<Cell>; N]> {
        let row = self.row(id)?;
        Some(columns.map(|hash| {
            self.columns()
                .iter()
                .enumerate()
                .filter(|(_, column)| column.hash == hash)
                .find_map(|(at, _)| self.table.cell(row, at).map(Cell::from))
        }))
    }
}

type CachedFile = OnceLock<Option<Arc<File>>>;

#[derive(Default)]
struct FileCache(Mutex<Files>);

#[derive(Default)]
struct Files {
    by_stem: HashMap<String, Arc<CachedFile>>,
    by_name: HashMap<String, Arc<CachedFile>>,
}

fn cached(
    cache: &FileCache,
    select: impl FnOnce(&mut Files) -> &mut HashMap<String, Arc<CachedFile>>,
    key: &str,
    load: impl FnOnce() -> Option<Arc<File>>,
) -> Option<Arc<File>> {
    // Release the map lock before reading/parsing so concurrent table loads do not serialize I/O.
    let slot = {
        let mut files = cache.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let map = select(&mut files);
        if let Some(slot) = map.get(key) {
            slot.clone()
        } else {
            let slot = Arc::new(OnceLock::new());
            map.insert(key.to_owned(), slot.clone());
            slot
        }
    };
    slot.get_or_init(load).clone()
}
