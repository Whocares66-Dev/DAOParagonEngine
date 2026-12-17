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
            table,
            row_ids: OnceLock::new(),
        }))
    }

    /// G2DA keys each row by the word at field 10005, regardless of column names (0x004ED250).
    pub(super) fn ids(&self) -> impl Iterator<Item = i32> + '_ {
        (0..self.table.row_count()).filter_map(|row| self.table.int(row, 0))
    }

    pub(crate) fn row_ids(&self) -> &[i32] {
        self.row_ids.get_or_init(|| self.ids().collect())
    }

    pub(super) fn row(&self, id: i32) -> Option<usize> {
        self.table.find_row(id)
    }

    pub(crate) fn columns(&self) -> &[gda::Column] {
        self.table.columns()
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
