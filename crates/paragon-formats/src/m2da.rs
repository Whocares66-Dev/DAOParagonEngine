//! The merged tables (M2DA): the game's data tables as its table store builds them from the `.gda` files, every file
//! whose name starts with a table's prefix one table, rows found by their id.
//!
//! Sources: the exe's own store and merge (DAODecomp `src/Resources/GdaStore.cpp`, `M2DA.cpp`), which this follows,
//! each rule named where it is used; DAOLib's reading (`M2da.cpp` at daa5266, its `dev/FILES.md`) and the game's
//! files. This module opens no file: the caller hands in the resource manager's listing of the `.gda` names
//! ([`crate::resources::Index::list`]) and a way to open one ([`crate::gda::Table::parse`] over the copy the game
//! takes, [`crate::resources::Index::find`]).
//!
//! # The exe's rules
//!
//! - **The store** (`GdaStore::Load` 0x004E0BF0): the listing of every `.gda` the manager has, in its order; the table
//!   of prefix `M2DA_` merged from it (m2da_base.gda and each add-in's m2da_base_*.gda); then for each of that table's
//!   rows, by its place, a table of the row's `Worksheet` text as its prefix, merged from the same listing, or for a
//!   row whose `ID` is 10001 to 10999 (the AI's packages) from the one name `<worksheet>.gda`. A row with no
//!   worksheet text gets no table.
//! - **A table's parts** (`M2DA::AddMatchingParts` 0x004ECC90): each name of the listing, in its order, whose first
//!   letters are the prefix, compared with `A`-`Z` folded (`ECString::PrefixEqualsNoCase` 0x004C0B00), and which
//!   opens as a table (`G2DA::Load` 0x004ED340), is a part. Every part that opens is kept, whether or not it gives
//!   rows.
//! - **The merge** (`M2DA::MergePart` 0x004ECA10): a part whose first column is not `ID` gives no rows. Each row of
//!   another goes into one list kept sorted by id (its first cell read as an int); a row whose id the list has
//!   already is dropped (`M2DA::InsertRowForId` 0x004EC910), so the first part in the listing to give an id keeps it.
//!   The table's column count is the first such part's.
//! - **A column** (`M2DA::FindColumn` 0x004EC0E0): found among the *first part's* columns (the first that opened,
//!   rows or none), and a cell read by that column's ordinal in the row's *own* part: a part whose columns are in
//!   another order gives the cell of another column.
//! - **A cell** (`M2DA::GetIntByIndices` 0x004EC420, `GetFloatByIndices` 0x004EC370, `GetBoolByIndices` 0x004EC4D0,
//!   `GetStringByIndices` 0x004EC250): a row index within the list and a column ordinal under the row's own field
//!   count, then the field's raw bytes ([`crate::gda`]'s reading); a field the row's template lacks gives the
//!   default.
//! - **A table by name** (`GdaStore::FindTableByName` 0x004E0590): the name trimmed of spaces and tabs and keyed
//!   ([`crate::gda::hash`]); a worksheet's table first (a later worksheet of the same key replaces an earlier one),
//!   else a single file of that stem among the sources that are not `ENV:` (`GdaStore::LoadEnvironmentTables`
//!   0x004E0EA0). A name with its extension finds nothing.
//!
//! DAOLib's merge differs from the exe on three of these, by design of its reading: it finds a column among every
//! part's columns, reads a cell by its column's hash in the row's own part, and counts every part's columns.

use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::sync::Arc;

use crate::gda::{self, Cell, CellType, Table};

/// The prefix of the table of tables: m2da_base and the add-ins' m2da_base_*.
pub const BASE_PREFIX: &str = "M2DA_";
/// The hash of the column `Worksheet`, a table's prefix in m2da_base.
pub const WORKSHEET: u32 = 0xABD5_A48D;
/// The ids of m2da_base whose table is the one file of its worksheet's name (`GdaStore::Load` 0x004E0BF0 tests
/// `id - 0x2711 <= 0x3E6`): the AI's packages, aip_*.
pub const SINGLE_FILE_IDS: RangeInclusive<i32> = 10_001..=10_999;
/// The extension a single file's name is made with.
const EXTENSION: &str = ".gda";
/// The characters a table's name is trimmed of (`ECString::Trim(L" \t")`).
const TRIMMED: [char; 2] = [' ', '\t'];

/// A row of a merged table: its id, the part it is from and its place there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: i32,
    /// Its part's place in [`Merged::parts`].
    pub part: usize,
    /// Its place in its part's rows.
    pub row: usize,
}

/// Whether a name's first UTF-16 units are the prefix's, `A`-`Z` folded (`ECString::PrefixEqualsNoCase` 0x004C0B00,
/// through `WideEqualNoCase` 0x004C0350). A name shorter than the prefix is not.
fn starts_with_no_case(name: &str, prefix: &str) -> bool {
    let fold = |unit: u16| {
        if (u16::from(b'A')..=u16::from(b'Z')).contains(&unit) {
            unit + u16::from(b'a' - b'A')
        } else {
            unit
        }
    };
    let mut units = name.encode_utf16();
    prefix
        .encode_utf16()
        .all(|p| units.next().is_some_and(|n| fold(n) == fold(p)))
}

/// One merged table.
#[derive(Clone, Debug)]
pub struct Merged {
    prefix: String,
    /// Every part that opened, in the listing's order (`ownedParts`).
    parts: Vec<Arc<Table>>,
    /// The rows sorted by id (`rowReaders`).
    rows: Vec<Row>,
    column_count: usize,
}

impl Merged {
    /// A table of a prefix with no part yet (`M2DA::M2DA` 0x004EC830).
    pub fn new(prefix: &str) -> Self {
        Self {
            prefix: prefix.to_owned(),
            parts: Vec::new(),
            rows: Vec::new(),
            column_count: 0,
        }
    }

    /// Adds every name of the listing, in its order, that starts with the prefix and that `open` opens as a table
    /// (`M2DA::AddMatchingParts` 0x004ECC90). Answers how many parts were added; none for an empty prefix, which adds
    /// nothing (the exe's -1).
    pub fn add_matching_parts<S: AsRef<str>>(
        &mut self,
        listing: &[S],
        open: &mut dyn FnMut(&str) -> Option<Arc<Table>>,
    ) -> Option<usize> {
        if self.prefix.is_empty() {
            return None;
        }
        let mut added = 0;
        for name in listing {
            let name = name.as_ref();
            // `AddPartFromResource` (0x004ECBB0) takes no empty name; the prefix is not empty, so no matching name is.
            if starts_with_no_case(name, &self.prefix)
                && let Some(part) = open(name)
            {
                self.add_part(part);
                added += 1;
            }
        }
        Some(added)
    }

    /// Adds a part that opened (`M2DA::AddPart` 0x004ECB60): merges its rows (`M2DA::MergePart` 0x004ECA10) and keeps
    /// it, rows or none.
    pub fn add_part(&mut self, part: Arc<Table>) {
        let index = self.parts.len();
        if part.find_column(gda::ID) == Some(0) {
            for row in 0..part.row_count() {
                // `GetIntByIndices` of the part answers for any row in the list; a word out of the bytes gives none.
                let Some(id) = part.int(row, 0) else { continue };
                if let Err(at) = self.rows.binary_search_by_key(&id, |r| r.id) {
                    self.rows.insert(at, Row { id, part: index, row });
                }
            }
            if self.column_count == 0 {
                self.column_count = part.column_count();
            }
        }
        self.parts.push(part);
    }

    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    /// Every part that opened, in the listing's order: the first is the one a column is found in.
    pub fn parts(&self) -> &[Arc<Table>] {
        &self.parts
    }

    /// The rows sorted by id: a row index is a place here.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// The column count (`M2DA::GetColumnCount`): the first part's that gave rows; 0 where none did.
    pub fn column_count(&self) -> usize {
        self.column_count
    }

    /// A column's ordinal among the first part's columns (`M2DA::FindColumn` 0x004EC0E0); none for a table of no
    /// part.
    pub fn find_column(&self, hash: u32) -> Option<usize> {
        self.parts.first()?.find_column(hash)
    }

    /// The row index of an id (`M2DA::FindRow` 0x004EC130, a binary search of the sorted rows).
    pub fn find_row(&self, id: i32) -> Option<usize> {
        self.rows.binary_search_by_key(&id, |r| r.id).ok()
    }

    /// The row's part and the label of a column's field in it, where the exe's getters read one: the row within the
    /// list and the ordinal under the row's own field count. A column of none is the exe's -1, which passes the
    /// bound and asks the field before the first cell.
    fn place(&self, row: usize, column: Option<usize>) -> Option<(&Table, usize, u32)> {
        let row = self.rows.get(row)?;
        let part: &Table = self.parts.get(row.part)?;
        let label = match column {
            Some(column) => {
                if column >= part.field_count(row.row)? {
                    return None;
                }
                gda::FIRST_CELL.checked_add(u32::try_from(column).ok()?)?
            }
            None => gda::FIRST_CELL - 1,
        };
        Some((part, row.row, label))
    }

    fn int_at(&self, row: usize, column: Option<usize>) -> Option<i32> {
        let (part, row, label) = self.place(row, column)?;
        part.int_at_label(row, label)
    }

    /// GetStringByIndices with an unresolved column represented by None (the executable’s -1).
    pub fn string_at(&self, row: usize, column: Option<usize>) -> Option<String> {
        let (part, row, label) = self.place(row, column)?;
        part.string_at_label(row, label)
    }

    /// A cell's four bytes as an int in its row's own part (`M2DA::GetIntByIndices` 0x004EC420); 0 where the row's
    /// template lacks the field; none for a row past the end or a column at or past the row's field count.
    pub fn int(&self, row: usize, column: usize) -> Option<i32> {
        self.int_at(row, Some(column))
    }

    /// A cell's four bytes as a float (`M2DA::GetFloatByIndices` 0x004EC370); 0.0 where the row's template lacks the
    /// field.
    pub fn float(&self, row: usize, column: usize) -> Option<f32> {
        let (part, row, label) = self.place(row, Some(column))?;
        part.float_at_label(row, label)
    }

    /// A cell's first byte as a bool (`M2DA::GetBoolByIndices` 0x004EC4D0); false where the row's template lacks the
    /// field.
    pub fn bool(&self, row: usize, column: usize) -> Option<bool> {
        let (part, row, label) = self.place(row, Some(column))?;
        part.bool_at_label(row, label)
    }

    /// A cell's four bytes as a string's offset (`M2DA::GetStringByIndices` 0x004EC250); empty where the row's
    /// template lacks the field.
    pub fn string(&self, row: usize, column: usize) -> Option<String> {
        self.string_at(row, Some(column))
    }

    /// [`Merged::int`] by a row's id and a column's hash (`M2DA::GetIntByRowId` 0x004EBE20).
    pub fn int_by_id(&self, id: i32, column: u32) -> Option<i32> {
        self.int(self.find_row(id)?, self.find_column(column)?)
    }

    /// [`Merged::float`] by a row's id and a column's hash (`M2DA::GetFloatByRowId` 0x004EBDD0).
    pub fn float_by_id(&self, id: i32, column: u32) -> Option<f32> {
        self.float(self.find_row(id)?, self.find_column(column)?)
    }

    /// [`Merged::bool`] by a row's id and a column's hash (`M2DA::GetBoolByRowId` 0x004EBE70).
    pub fn bool_by_id(&self, id: i32, column: u32) -> Option<bool> {
        self.bool(self.find_row(id)?, self.find_column(column)?)
    }

    /// [`Merged::string`] by a row's id and a column's hash (`M2DA::GetStringByRowId` 0x004EBD80).
    pub fn string_by_id(&self, id: i32, column: u32) -> Option<String> {
        self.string(self.find_row(id)?, self.find_column(column)?)
    }

    /// A cell's type (`M2DA::GetCellTypeByIndices` 0x004EC580): the first part, in order, that answers
    /// [`Table::cell_type`] for the row index and the column ordinal as they are, the part's own rows asked by the
    /// merged row's index.
    pub fn cell_type(&self, row: usize, column: usize) -> Option<CellType> {
        self.parts.iter().find_map(|part| part.cell_type(row, column))
    }

    /// A cell by the type its field has in the row's own part ([`Table::cell`]), under the bounds of the exe's getters:
    /// what a reader that wants the cell's kind reads, where the exe asks [`Merged::cell_type`] and then a getter.
    pub fn cell(&self, row: usize, column: usize) -> Option<Cell> {
        let found = self.rows.get(row)?;
        let part = self.parts.get(found.part)?;
        if column >= part.field_count(found.row)? {
            return None;
        }
        part.cell(found.row, column)
    }
}

/// A table [`Store::find_table_by_name`] finds: a worksheet's merged table, or a single file's.
#[derive(Clone, Copy, Debug)]
pub enum Named<'s> {
    Worksheet(i32, &'s Merged),
    File(&'s Table),
}

/// The game's table store (`GdaStore`): the table of tables, the worksheets' tables by its rows, and the single files
/// by name.
#[derive(Clone, Debug, Default)]
pub struct Store {
    /// The table of prefix [`BASE_PREFIX`] (`unk30`).
    base: Option<Merged>,
    /// Each base row's table, by the row's place (`tableSlots`).
    slots: Vec<Option<Merged>>,
    /// A worksheet's key to its slot (`nameMap`).
    by_name: HashMap<u32, usize>,
    /// Slots whose worksheet prefix ends with `_` (e.g. `ANIM_`, `APR_`, `BITM_`, `PRJ_`), ordered by shortest prefix
    /// first so base filenames like `apr_base.gda` resolve to their merged worksheet.
    underscore_slots: Vec<usize>,
    /// A single file's stem's key to it (`environmentTables`).
    files: HashMap<u32, Arc<Table>>,
}

/// A table's name as the store keys it: trimmed, then [`gda::hash`] (which lowers `A`-`Z`).
fn key(name: &str) -> u32 {
    gda::hash(name.trim_matches(TRIMMED))
}

impl Store {
    /// The store built as `GdaStore::Load` (0x004E0BF0) builds it from the listing of every `.gda` in the resource
    /// manager's order (`ResMan::ListNames` with no exclusion) and `open`, the copy the game takes of a name in any
    /// case, read as a table (none where there is none or it fails to read). An empty listing builds nothing.
    pub fn load<S: AsRef<str>>(listing: &[S], mut open: impl FnMut(&str) -> Option<Arc<Table>>) -> Self {
        Self::load_with(listing, |_, name| open(name))
    }

    /// Like [Self::load], passing the worksheet ID to the opener, or `None` for the table of tables.
    pub fn load_with<S: AsRef<str>>(
        listing: &[S],
        mut open: impl FnMut(Option<i32>, &str) -> Option<Arc<Table>>,
    ) -> Self {
        let mut store = Self::default();
        if listing.is_empty() {
            return store;
        }
        let mut base = Merged::new(BASE_PREFIX);
        base.add_matching_parts(listing, &mut |name| open(None, name));
        let worksheet_column = base.find_column(WORKSHEET);
        let id_column = base.find_column(gda::ID);
        store.slots = vec![None; base.row_count()];
        for slot in 0..base.row_count() {
            // `GetRowWorksheet` (0x004DF530) and `GetRowId` (0x004DF4F0): the base's own getters by indices, a column
            // the first part lacks asked as the exe's -1.
            let Some(sheet) = base.string_at(slot, worksheet_column) else {
                continue;
            };
            if sheet.is_empty() {
                continue;
            }
            let Some(id) = base.int_at(slot, id_column) else {
                continue;
            };
            let mut open = |name: &str| open(Some(id), name);
            let table = if SINGLE_FILE_IDS.contains(&id) {
                Self::build(&sheet, &[format!("{sheet}{EXTENSION}")], &mut open)
            } else {
                Self::build(&sheet, listing, &mut open)
            };
            if let Some(table) = table {
                store.by_name.insert(key(&sheet), slot);
                if !SINGLE_FILE_IDS.contains(&id) && sheet.ends_with('_') {
                    store.underscore_slots.push(slot);
                }
                if let Some(place) = store.slots.get_mut(slot) {
                    *place = Some(table);
                }
            }
        }
        store.underscore_slots.sort_by_key(|&slot| {
            store.slots[slot]
                .as_ref()
                .map_or(usize::MAX, |table| table.prefix().len())
        });
        store.base = Some(base);
        store
    }

    /// `GdaStore::BuildTable` (0x004E0690): a worksheet's table, none where its parts cannot be added.
    fn build<S: AsRef<str>>(
        worksheet: &str,
        listing: &[S],
        open: &mut dyn FnMut(&str) -> Option<Arc<Table>>,
    ) -> Option<Merged> {
        let mut table = Merged::new(worksheet);
        table.add_matching_parts(listing, open)?;
        Some(table)
    }

    /// Adds the single files (`GdaStore::LoadEnvironmentTables` 0x004E0EA0) from the listing of the `.gda` names of
    /// the sources whose names do not contain `ENV:` (`ResMan::ListNames` with that exclusion): the names sorted, each
    /// opened, kept by its stem (the name less its last four characters); a later name of the same key replaces an
    /// earlier one.
    pub fn load_files<S: AsRef<str>>(&mut self, listing: &[S], mut open: impl FnMut(&str) -> Option<Arc<Table>>) {
        let mut names: Vec<&str> = listing.iter().map(AsRef::as_ref).collect();
        names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        for name in names {
            let units: Vec<u16> = name.encode_utf16().collect();
            if units.is_empty() {
                continue;
            }
            let stem = String::from_utf16_lossy(&units[..units.len().saturating_sub(EXTENSION.len())]);
            if let Some(table) = open(name) {
                self.files.insert(key(&stem), table);
            }
        }
    }

    /// The table of tables, m2da_base merged.
    pub fn base(&self) -> Option<&Merged> {
        self.base.as_ref()
    }

    /// The table of an m2da_base id (`GdaStore::FindTable` 0x004DF580): the table of the base's row of that id.
    pub fn find_table(&self, id: i32) -> Option<&Merged> {
        let slot = self.base.as_ref()?.find_row(id)?;
        self.slots.get(slot)?.as_ref()
    }

    /// A worksheet's `m2da_base` ID by its trimmed, case-insensitive name (`GdaStore::FindTableByName` 0x004E0590):
    /// none for an empty name or one no worksheet names.
    pub fn find_table_id_by_name(&self, name: &str) -> Option<i32> {
        match self.find_table_by_name(name)? {
            Named::Worksheet(id, _) => Some(id),
            Named::File(_) => None,
        }
    }

    /// `GdaStore::FindTableByName` (0x004E0590) tries worksheets first, then standalone stems.
    pub fn find_table_by_name(&self, name: &str) -> Option<Named<'_>> {
        if name.is_empty() {
            return None;
        }
        let key = key(name);
        if let Some(&slot) = self.by_name.get(&key) {
            return Some(Named::Worksheet(
                self.base.as_ref()?.rows().get(slot)?.id,
                self.slots.get(slot)?.as_ref()?,
            ));
        }
        self.files.get(&key).map(|table| Named::File(table.as_ref()))
    }

    /// The merged worksheet that a `.gda` filename or stem belongs to, if any:
    /// 1. `M2DA_*` maps to the merged `m2da_base` table ([`Store::base`]).
    /// 2. A name matching an underscore-terminated worksheet prefix (such as `APR_` for `apr_base.gda` or `ANIM_` for
    ///    `anim_base.gda`) maps to that worksheet (shortest prefix first).
    /// 3. An exact worksheet name match (such as `areadata.gda` or `sound_gui.gda`) maps to that worksheet.
    ///
    /// Returns `None` for standalone `.gda` files not governed by `m2da_base` or when no parts opened.
    pub fn merged_for_file(&self, name: &str) -> Option<&Merged> {
        let trimmed = name.trim_matches(TRIMMED);
        let stem = trimmed
            .len()
            .checked_sub(EXTENSION.len())
            .and_then(|start| {
                trimmed
                    .get(start..)
                    .filter(|ext| ext.eq_ignore_ascii_case(EXTENSION))
                    .map(|_| &trimmed[..start])
            })
            .unwrap_or(trimmed);
        if stem.is_empty() {
            return None;
        }
        if starts_with_no_case(stem, BASE_PREFIX) {
            return self.base.as_ref().filter(|base| !base.parts().is_empty());
        }
        for &slot in &self.underscore_slots {
            if let Some(table) = self.slots.get(slot).and_then(Option::as_ref)
                && !table.parts().is_empty()
                && starts_with_no_case(stem, table.prefix())
            {
                return Some(table);
            }
        }
        let &slot = self.by_name.get(&key(stem))?;
        self.slots
            .get(slot)
            .and_then(Option::as_ref)
            .filter(|table| !table.parts().is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gda::tests::{V, table_bytes};

    fn table(columns: &[&str], rows: &[Vec<V>]) -> Arc<Table> {
        Arc::new(Table::parse(table_bytes(columns, rows)).unwrap())
    }

    /// An opener over named tables, any case, as the resource manager finds a name.
    fn opener<'a>(tables: &'a [(&'a str, Arc<Table>)]) -> impl FnMut(&str) -> Option<Arc<Table>> + 'a {
        move |name: &str| {
            tables
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|(_, t)| Arc::clone(t))
        }
    }

    fn merged(prefix: &str, tables: &[(&str, Arc<Table>)]) -> Merged {
        let listing: Vec<&str> = tables.iter().map(|(n, _)| *n).collect();
        let mut m = Merged::new(prefix);
        m.add_matching_parts(&listing, &mut opener(tables));
        m
    }

    /// A table's parts shall be the listing's names that start with its prefix, letters of either case, in the
    /// listing's order; its rows sorted by id; and a row id two parts give kept from the first part.
    #[test]
    fn the_parts_are_the_prefixs_names_in_order_and_the_first_part_keeps_an_id() {
        let tables = [
            (
                "abi_base.gda",
                table(
                    &["ID", "Label"],
                    &[vec![V::I(5), V::S("five")], vec![V::I(1), V::S("one")]],
                ),
            ),
            ("other.gda", table(&["ID", "Label"], &[vec![V::I(2), V::S("not")]])),
            (
                "ABI_mod.gda",
                table(
                    &["ID", "Label"],
                    &[vec![V::I(5), V::S("mod")], vec![V::I(3), V::S("three")]],
                ),
            ),
        ];
        let m = merged("ABI_", &tables);
        assert_eq!(m.parts().len(), 2);
        let ids: Vec<i32> = m.rows().iter().map(|r| r.id).collect();
        assert_eq!(ids, [1, 3, 5]);
        let label = gda::hash("Label");
        assert_eq!(m.string_by_id(5, label).as_deref(), Some("five"));
        assert_eq!(m.string_by_id(3, label).as_deref(), Some("three"));
        assert_eq!(m.find_row(2), None);
        assert_eq!(m.rows()[1], Row { id: 3, part: 1, row: 1 });
    }

    /// A part whose first column is not ID shall give no rows and yet be a part; being first, its columns shall be
    /// the ones a column is found among, and the column count shall be the first part's that gave rows.
    #[test]
    fn a_part_without_id_first_gives_no_rows_but_its_columns_are_the_ones_found() {
        let tables = [
            ("t_a.gda", table(&["Label", "ID"], &[vec![V::S("x"), V::I(9)]])),
            (
                "t_b.gda",
                table(&["ID", "Scale", "Label"], &[vec![V::I(1), V::F(2.0), V::S("one")]]),
            ),
        ];
        let m = merged("t_", &tables);
        assert_eq!((m.parts().len(), m.row_count(), m.column_count()), (2, 1, 3));
        assert_eq!(m.find_row(9), None);
        // Label is column 0 of the first part, so a row of t_b is read at its column 0, the ID.
        assert_eq!(m.find_column(gda::hash("Label")), Some(0));
        assert_eq!(m.int_by_id(1, gda::hash("Label")), Some(1));
        // Scale is not among the first part's columns.
        assert_eq!(m.find_column(gda::hash("Scale")), None);
        assert_eq!(m.float_by_id(1, gda::hash("Scale")), None);
    }

    /// A cell shall be read by the first part's ordinal of its column in the row's own part, and a column at or past
    /// the row's own field count shall give nothing.
    #[test]
    fn a_cell_is_read_by_the_first_parts_ordinal_in_the_rows_own_part() {
        let tables = [
            (
                "x_1.gda",
                table(&["ID", "A", "B"], &[vec![V::I(1), V::I(10), V::I(11)]]),
            ),
            ("x_2.gda", table(&["ID", "B"], &[vec![V::I(2), V::I(22)]])),
        ];
        let m = merged("x_", &tables);
        let b = gda::hash("B");
        assert_eq!(m.find_column(b), Some(2));
        assert_eq!(m.int_by_id(1, b), Some(11));
        // Row 2's part has two fields: ordinal 2 is past them.
        assert_eq!(m.int_by_id(2, b), None);
        assert_eq!(m.int_by_id(2, gda::hash("A")), Some(22));
        assert_eq!(m.cell(1, 1), Some(Cell::Int(22)));
        assert_eq!(m.cell(1, 2), None);
    }

    /// A cell's type shall be the first part's answer, in a V0.2 table its column's byte.
    #[test]
    fn a_cells_type_is_the_first_parts_answer() {
        let tables = [
            ("y_1.gda", table(&["ID", "S"], &[vec![V::I(1), V::S("s")]])),
            ("y_2.gda", table(&["ID", "S"], &[vec![V::I(2), V::F(1.0)]])),
        ];
        let m = merged("y_", &tables);
        assert_eq!(m.cell_type(1, 1), Some(CellType::String));
        assert_eq!(m.cell_type(0, 5), None);
    }

    /// An empty prefix shall add nothing and say so; a name shorter than the prefix shall not match it.
    #[test]
    fn an_empty_prefix_adds_nothing_and_a_shorter_name_does_not_match() {
        // M2DA::AddMatchingParts (0x004ECC90) returns -1 only for an empty prefix.
        let part = table(&["ID"], &[vec![V::I(1)]]);
        for (prefix, name, expected) in [
            ("", "ab.gda", None),
            ("abc", "ab", Some(0)),
            ("abc", "ABC.gda", Some(1)),
            ("abc", "abd.gda", Some(0)),
        ] {
            let mut m = Merged::new(prefix);
            let added = m.add_matching_parts(&[name], &mut |_| Some(Arc::clone(&part)));
            assert_eq!(added, expected, "{prefix:?} in {name:?}");
            assert_eq!(m.row_count(), expected.unwrap_or(0));
        }
    }

    fn base_rows() -> Vec<Vec<V>> {
        vec![
            vec![V::I(1), V::S("ABI_")],
            vec![V::I(4), V::S("")],
            vec![V::I(10_076), V::S("aip_archer")],
            vec![V::I(50), V::S(" abi_ ")],
        ]
    }

    /// The store shall merge the table of tables from the names starting M2DA_, then give each of its rows by id the
    /// table of its worksheet, merged from the listing or, for an id of 10001 to 10999, from the one file of its
    /// name; a row with no worksheet text gets none.
    #[test]
    fn the_store_gives_each_base_row_its_worksheets_table_and_an_ai_id_its_one_file() {
        let tables = [
            ("m2da_base.gda", table(&["ID", "Worksheet"], &base_rows())),
            ("abi_base.gda", table(&["ID"], &[vec![V::I(7)]])),
            ("aip_archer.gda", table(&["ID"], &[vec![V::I(1)], vec![V::I(2)]])),
            ("aip_archer_dwarf.gda", table(&["ID"], &[vec![V::I(3)]])),
        ];
        let listing: Vec<&str> = tables.iter().map(|(n, _)| *n).collect();
        let store = Store::load(&listing, opener(&tables));
        assert_eq!(store.base().map(Merged::row_count), Some(4));
        assert_eq!(store.find_table(1).map(|t| t.parts().len()), Some(1));
        assert!(store.find_table(4).is_none());
        let archer = store.find_table(10_076).unwrap();
        assert_eq!(archer.rows().iter().map(|r| r.id).collect::<Vec<_>>(), [1, 2]);
        assert!(store.find_table(99).is_none());
        // A worksheet's prefix is its text as it is: " abi_ " matches no name.
        assert_eq!(store.find_table(50).map(Merged::row_count), Some(0));
    }

    /// A table by name shall be found by the name trimmed of spaces and tabs in any case, a worksheet's before a
    /// single file's, the later worksheet of one key replacing the earlier; a name with its extension and an empty
    /// name shall find nothing.
    #[test]
    fn a_name_finds_a_worksheet_first_then_a_single_file_by_its_stem() {
        let tables = [
            ("m2da_base.gda", table(&["ID", "Worksheet"], &base_rows())),
            ("abi_base.gda", table(&["ID"], &[vec![V::I(7)]])),
            ("aip_archer.gda", table(&["ID"], &[vec![V::I(1)]])),
            ("ranks.gda", table(&["ID"], &[vec![V::I(2)]])),
        ];
        let listing: Vec<&str> = tables.iter().map(|(n, _)| *n).collect();
        let mut store = Store::load(&listing, opener(&tables));
        store.load_files(&listing, opener(&tables));
        // ID 50's " abi_ " is keyed as "abi_" and comes after ID 1's "ABI_": its table, with no parts, is found.
        assert!(matches!(store.find_table_by_name("\tAbi_ "), Some(Named::Worksheet(_, t)) if t.parts().is_empty()));
        assert!(matches!(
            store.find_table_by_name("aip_archer"),
            Some(Named::Worksheet(_, _))
        ));
        assert!(matches!(store.find_table_by_name(" RANKS"), Some(Named::File(t)) if t.find_row(2) == Some(0)));
        assert!(store.find_table_by_name("ranks.gda").is_none());
        assert!(store.find_table_by_name("").is_none());
    }

    /// An empty listing shall build no table at all.
    #[test]
    fn an_empty_listing_builds_nothing() {
        let store = Store::load::<&str>(&[], |_| None);
        assert!(store.base().is_none() && store.find_table(1).is_none());
        assert!(store.find_table_id_by_name("areadata").is_none());
        assert!(store.merged_for_file("areadata.gda").is_none());
    }

    /// `merged_for_file` resolves base `.gda` filenames to their merged worksheets (including underscore-terminated
    /// prefixes like `APR_` and `PRJ_` over narrower `PRJ_base`), resolves `m2da_base.gda` to the merged base store,
    /// keeps exact matches for distinct worksheets like `deathhintsrandom.gda`, and returns `None` for standalone
    /// `.gda` files not governed by `m2da_base`.
    #[test]
    fn merged_for_file_resolves_worksheets_by_prefix_and_exact_name() {
        let m2da = table(
            &["ID", "Worksheet"],
            &[
                vec![V::I(2), V::S("APR_")],
                vec![V::I(4), V::S("PRJ_")],
                vec![V::I(152), V::S("sound_gui")],
                vec![V::I(205), V::S("deathhints")],
                vec![V::I(225), V::S("areadata")],
                vec![V::I(272), V::S("DeathHintsRandom")],
                vec![V::I(1006), V::S("PRJ_base")],
                vec![V::I(20026), V::S("dup_sheet")],
                vec![V::I(20031), V::S("dup_sheet")],
            ],
        );
        let tables = [
            ("m2da_base.gda", m2da),
            ("apr_base.gda", table(&["ID"], &[vec![V::I(1)]])),
            ("apr_gxa.gda", table(&["ID"], &[vec![V::I(20000)]])),
            ("prj_base.gda", table(&["ID"], &[vec![V::I(1)]])),
            ("prj_str.gda", table(&["ID"], &[vec![V::I(43000)]])),
            ("sound_gui.gda", table(&["ID"], &[vec![V::I(1)]])),
            ("sound_gui_gxa.gda", table(&["ID"], &[vec![V::I(20000)]])),
            ("areadata.gda", table(&["ID"], &[vec![V::I(54)]])),
            ("areadata_str.gda", table(&["ID"], &[vec![V::I(43200)]])),
            ("deathhints.gda", table(&["ID"], &[vec![V::I(1)]])),
            ("deathhintsrandom.gda", table(&["ID"], &[vec![V::I(9)]])),
            ("statecnt_door.gda", table(&["ID"], &[vec![V::I(0)]])),
        ];
        let listing: Vec<&str> = tables.iter().map(|(n, _)| *n).collect();
        let store = Store::load(&listing, opener(&tables));

        assert_eq!(store.find_table_id_by_name("areadata"), Some(225));
        assert_eq!(store.find_table_id_by_name(" \tSound_Gui "), Some(152));
        assert_eq!(store.find_table_id_by_name("dup_sheet"), Some(20031));
        assert_eq!(store.find_table_id_by_name(""), None);

        let ids = |name: &str| {
            store
                .merged_for_file(name)
                .map(|m| m.rows().iter().map(|r| r.id).collect::<Vec<_>>())
        };
        assert_eq!(ids("apr_base.gda"), Some(vec![1, 20000]));
        assert_eq!(ids("APR_BASE.GDA"), Some(vec![1, 20000]));
        assert_eq!(ids("prj_base.gda"), Some(vec![1, 43000]));
        assert_eq!(ids("sound_gui.gda"), Some(vec![1, 20000]));
        assert_eq!(ids("areadata.gda"), Some(vec![54, 43200]));
        assert_eq!(ids("deathhintsrandom.gda"), Some(vec![9]));
        assert!(store.merged_for_file("m2da_base.gda").is_some());
        assert!(store.merged_for_file("statecnt_door.gda").is_none());
        assert!(store.merged_for_file("sound_gui_gxa.gda").is_none());
        assert!(store.merged_for_file("").is_none());
    }
}
