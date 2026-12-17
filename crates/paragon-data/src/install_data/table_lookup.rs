//! Script table resolution and row indexes.

use super::InstallData;
use crate::tables::{self, Cell, File};
use paragon_assets::{GdaTables, Index};
use paragon_formats::{gda, gff4};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, btree_map::Entry};
use std::sync::{Arc, OnceLock};

/// The m2da_base IDs whose worksheet is one file of its own name, not a prefix (`GdaStore::Load` 0x004E0BF0:
/// `id - 0x2711 <= 0x3E6`).
const ONE_FILE_SHEETS: std::ops::RangeInclusive<i32> = 10001..=10999;

pub(super) enum ScriptTable {
    Worksheet(i32),
    File(Arc<File>),
}

impl InstallData<'_> {
    /// `GdaStore::FindTableByName` (0x004E0590) tries the worksheet name first, then the stem of a standalone GDA.
    /// Every table number except -1 goes directly to its m2da_base worksheet.
    /// Left: a table file that only an `ENV:` source holds is found here and not by the exe.
    pub(super) fn script_table(&self, table: i32, name: &str) -> Option<ScriptTable> {
        if table != -1 {
            return Some(ScriptTable::Worksheet(table));
        }
        let name = name_key(name);
        let sheets = self.install.kept(OnceLock::<Sheets>::new);
        let sheets = sheets.get_or_init(|| sheets_of(self.install));
        match sheets.by_name.get(name.as_ref()) {
            Some(&id) => Some(ScriptTable::Worksheet(id)),
            None => File::gda(self.install, &name).map(ScriptTable::File),
        }
    }
}

impl ScriptTable {
    pub(super) fn cell(&self, tables: &GdaTables, install: &Index, row: i32, column: &str) -> Option<Cell> {
        let hash = gda::hash(column);
        match self {
            Self::Worksheet(id) => tables::worksheet_cell_in(tables, install, *id, row, hash),
            Self::File(file) => file.cell(row, hash),
        }
    }

    pub(super) fn cell_is_float(&self, tables: &GdaTables, install: &Index, row: i32, hash: u32) -> Option<bool> {
        const FLOAT: u16 = gff4::Type::F32 as u16;
        const INT: u16 = gff4::Type::S32 as u16;
        match self {
            Self::Worksheet(id) => Some(tables::worksheet_cell_is_float_in(tables, install, *id, row, hash)),
            Self::File(file) => match file.columns().iter().find(|column| column.hash == hash)?.field_type {
                Some(FLOAT) => Some(true),
                Some(INT) => Some(false),
                _ => None,
            },
        }
    }

    pub(super) fn row_count(&self, tables: &GdaTables, install: &Index) -> Option<usize> {
        match self {
            Self::Worksheet(id) => tables::with_worksheet_in(tables, install, *id, |merged| Some(merged.row_count())),
            Self::File(file) => Some(file.row_ids()?.len()),
        }
    }

    pub(super) fn row_id(&self, tables: &GdaTables, install: &Index, index: usize) -> Option<i32> {
        match self {
            Self::Worksheet(id) => tables::with_worksheet_in(tables, install, *id, |merged| {
                merged.rows().get(index).map(|row| row.id)
            }),
            Self::File(file) => file.row_ids()?.get(index).copied(),
        }
    }
}

struct Sheet {
    name: String,
    column_count: OnceLock<Option<i32>>,
}

#[derive(Default)]
struct Sheets {
    by_id: BTreeMap<i32, Sheet>,
    by_name: HashMap<String, i32>,
}

/// A table's name as `GdaStore::FindTableByName` keys it: case folded in ASCII and trimmed of spaces and tabs.
fn name_key(name: &str) -> Cow<'_, str> {
    tables::ascii_lowercase(name.trim_matches([' ', '\t']))
}

/// The worksheet names in the merged m2da_base. The first file wins for duplicate row IDs, and the highest ID wins
/// when several surviving rows name the same worksheet.
fn sheets_of(install: &Index) -> Sheets {
    let mut sheets = Sheets::default();
    for file in install.prefix_files("m2da_").unwrap_or_default() {
        let Some(file) = File::of(install, &file) else {
            continue;
        };
        let Some(ids) = file.row_ids() else {
            continue;
        };
        let worksheet_column = gda::hash("Worksheet");
        for &id in ids {
            if let Entry::Vacant(row) = sheets.by_id.entry(id) {
                let name = file.cell(id, worksheet_column).and_then(Cell::into_text);
                let name = name.as_deref().map_or_default(|name| name_key(name).into_owned());
                row.insert(Sheet {
                    name,
                    column_count: OnceLock::new(),
                });
            }
        }
    }
    sheets.by_id.retain(|_, sheet| !sheet.name.is_empty());
    for (&id, sheet) in &sheets.by_id {
        sheets.by_name.insert(sheet.name.clone(), id);
    }
    sheets
}

pub(super) fn column_count(install: &Index, worksheet: i32) -> Option<i32> {
    let sheets = install.kept(OnceLock::<Sheets>::new);
    let sheet = sheets.get_or_init(|| sheets_of(install)).by_id.get(&worksheet)?;
    *sheet.column_count.get_or_init(|| {
        let id_first = |file: &File| {
            let columns = file.columns();
            columns.first().filter(|column| column.hash == gda::ID)?;
            i32::try_from(columns.len()).ok()
        };
        if ONE_FILE_SHEETS.contains(&worksheet) {
            id_first(&*File::gda(install, &sheet.name)?)
        } else {
            install
                .prefix_files(&sheet.name)
                .ok()?
                .iter()
                .find_map(|name| id_first(&*File::of(install, name)?))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::Tables;
    use paragon_core::world::game::Data;

    /// A script supplies a stem, with spaces, tabs, and ASCII case folded as in GdaStore::FindTableByName.
    #[test]
    fn a_table_named_by_a_script_is_found_by_its_trimmed_name_without_case() {
        assert_eq!(name_key("TS_DarkspawnCreNormal"), "ts_darkspawncrenormal");
        assert_eq!(name_key(" \tTS_DarkspawnCreNormal "), "ts_darkspawncrenormal");
        assert_eq!(name_key("ts_x.GDA"), "ts_x.gda");
        assert!(matches!(name_key(" ts_x\t"), Cow::Borrowed("ts_x")));
    }

    #[test]
    fn script_row_indexes_follow_their_source_order() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let worksheet = 202;
        let merged = install.worksheet_rows(worksheet).unwrap();
        let standalone = install.table_rows("statecnt_areatransition.gda").unwrap();
        for (table, name, expected) in [
            (worksheet, "ignored", &merged),
            (-1, " \tToolset_DlgIcons ", &merged),
            (-1, "StateCnt_AreaTransition", &standalone),
        ] {
            let data = InstallData::new(&install, None);
            let count = i32::try_from(expected.len()).unwrap();
            assert_eq!(data.m2da_rows(table, name), Some(count));
            assert_eq!(data.m2da_row_id(table, -1, name), None);
            for (index, &id) in (0..count).zip(expected) {
                assert_eq!(data.m2da_row_id(table, index, name), Some(id));
            }
            assert_eq!(data.m2da_row_id(table, count, name), None);
        }
    }

    /// GdaStore::FindTableByName 0x004E0590 uses only the folded UTF-16 CRC as the key.
    #[test]
    fn geometry_proof_script_and_store_use_the_same_worksheet_key() {
        let install = crate::test_support::install().expect("DAO install for Toolset_DlgIcons");
        let data = InstallData::new(&install, None);
        let alias = "aaababaaaabbbaaabbaabbaabbabbabbaaaaaa";
        assert_eq!(gda::hash(alias), gda::hash("Toolset_DlgIcons"));
        let expected = super::super::module_overrides::worksheet_named(&install, alias);
        assert_eq!(expected, Some(202));
        let actual = match data.script_table(-1, alias) {
            Some(ScriptTable::Worksheet(id)) => Some(id),
            _ => None,
        };
        assert_eq!(actual, expected);
    }
}
