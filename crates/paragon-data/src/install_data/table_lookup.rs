//! Script table resolution and row indexes.

use super::InstallData;
use crate::tables::{self, Cell};
use paragon_assets::{GdaTables, Index};
use paragon_formats::m2da::Named;
use paragon_formats::{gda, gff4};

pub(super) enum ScriptTable<'a> {
    Worksheet(i32),
    File(&'a gda::Table),
}

impl InstallData<'_> {
    /// Part of `GdaStore::FindTableByName` (0x004E0590). Only table -1 requests a name.
    pub(super) fn script_table(&self, table: i32, name: &str) -> Option<ScriptTable<'_>> {
        if table != -1 {
            return Some(ScriptTable::Worksheet(table));
        }
        Some(match self.tables.store(self.install).find_table_by_name(name)? {
            Named::Worksheet(id, _) => ScriptTable::Worksheet(id),
            Named::File(table) => ScriptTable::File(table),
        })
    }
}

impl ScriptTable<'_> {
    /// A cell's four bytes as an int, as the tables' int getter reads any cell (`M2DA::GetIntByRowId` 0x004EBE20 over
    /// `GetIntByIndices` 0x004EC420; a table file's `G2DA::GetIntByRowId` 0x004ED0A0): a float cell gives its bits.
    pub(super) fn int(&self, tables: &GdaTables, install: &Index, row: i32, column: u32) -> Option<i32> {
        match self {
            Self::Worksheet(id) => {
                tables::with_worksheet_in(tables, install, *id, |merged| merged.int_by_id(row, column))
            }
            Self::File(file) => file.int_by_id(row, column),
        }
    }

    pub(super) fn cell(&self, tables: &GdaTables, install: &Index, row: i32, column: &str) -> Option<Cell> {
        let hash = gda::hash(column);
        match self {
            Self::Worksheet(id) => tables::worksheet_cell_in(tables, install, *id, row, hash),
            Self::File(file) => file.cell(file.find_row(row)?, file.find_column(hash)?).map(Cell::from),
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
            Self::File(file) => Some(file.row_count()),
        }
    }

    /// The id of the row at an index, as GetM2DARowIdFromRowIndex (0x006543B0) asks the table for it: the cell of its
    /// `ID` column in that row (`GetIntByRowIndex(index, 0x66FBC936)`). A table file finds the column by its hash
    /// wherever it stands (`G2DA::GetIntByRowIndex` 0x004ECD50 over `FindColumn` 0x004ED160) and answers nothing where
    /// it has none, so the script's -1 stays; that cell is not the one its rows are found by, which is always the
    /// first (`G2DA::FindRow` 0x004ED250). A worksheet's `ID` is its first column, its merged rows' ids.
    pub(super) fn row_id(&self, tables: &GdaTables, install: &Index, index: usize) -> Option<i32> {
        match self {
            Self::Worksheet(id) => tables::with_worksheet_in(tables, install, *id, |merged| {
                merged.rows().get(index).map(|row| row.id)
            }),
            Self::File(file) => file.int(index, file.find_column(gda::ID)?),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::world::game::Data;

    #[test]
    fn proof_standalone_row_key_is_the_first_cell() {
        // G2DA::FindRow (0x004ED250) reads field 10005, even when another column
        // carries the ID hash. GetIntByRowId (0x004ED0A0) then reads the requested column.
        use paragon_formats::gff4::Type;
        use paragon_formats::gff4_writer::{FieldSpec as F, Writer};

        let mut w = Writer::new("G2DA", "V0.2");
        let cols = w.add_template("colm", &[F::scalar(10001, Type::U32)]);
        let rows = w.add_template("rows", &[F::scalar(10005, Type::S32), F::scalar(10006, Type::S32)]);
        let fields = [
            F::of_struct(10002, cols, gff4::LIST),
            F::of_struct(10003, rows, gff4::LIST),
        ];
        let root = w.root("gtop", &fields);
        let columns = w.structs(root, 10002, 2);
        w.u32(columns[0], 10001, gda::hash("Key"));
        w.u32(columns[1], 10001, gda::ID);
        let row = w.structs(root, 10003, 1)[0];
        w.i32(row, 10005, 7);
        w.i32(row, 10006, 42);
        let game = std::env::temp_dir().join("proof_first_cell");
        let index = Index::build(&game, None, None).unwrap();
        index.add_virtual_file("test", "probe.gda", w.save());
        let file = GdaTables::of(&index).file(&index, "probe.gda").unwrap();
        assert_eq!(file.int_by_id(7, gda::ID), Some(42));
        let data = InstallData::new(&index, None);
        assert_eq!(data.m2da_int(-1, "ID", 7, "probe"), Some(42));
        assert_eq!(data.m2da_int(-1, "ID", 42, "probe"), None);
        // GetM2DARowIdFromRowIndex (0x006543B0) reads the ID column's cell of the row (`G2DA::GetIntByRowIndex`
        // 0x004ECD50), the second here, not the first cell the row is found by.
        assert_eq!(data.m2da_row_id(-1, 0, "probe"), Some(42));
        assert_eq!(data.m2da_row_id(-1, 0, " \tPROBE "), Some(42));
        assert_eq!(data.m2da_row_id(-1, 1, "probe"), None, "past the rows");
        assert!(data.script_table(-1, "probe.gda").is_none());
    }

    /// A table file with no `ID` column answers no row id (`FindColumn` 0x004ED160 answers -1 and
    /// `G2DA::GetIntByRowIndex` 0x004ECD50 false, so GetM2DARowIdFromRowIndex 0x006543B0 pushes its -1), though its
    /// rows are counted and found by their first cell as ever.
    #[test]
    fn a_table_file_without_an_id_column_answers_no_row_id() {
        use paragon_formats::gff4::Type;
        use paragon_formats::gff4_writer::{FieldSpec as F, Writer};

        let mut w = Writer::new("G2DA", "V0.2");
        let cols = w.add_template("colm", &[F::scalar(10001, Type::U32)]);
        let rows = w.add_template("rows", &[F::scalar(10005, Type::S32), F::scalar(10006, Type::S32)]);
        let fields = [
            F::of_struct(10002, cols, gff4::LIST),
            F::of_struct(10003, rows, gff4::LIST),
        ];
        let root = w.root("gtop", &fields);
        let columns = w.structs(root, 10002, 2);
        w.u32(columns[0], 10001, gda::hash("Key"));
        w.u32(columns[1], 10001, gda::hash("Value"));
        let row = w.structs(root, 10003, 1)[0];
        w.i32(row, 10005, 7);
        w.i32(row, 10006, 42);
        let game = std::env::temp_dir().join("proof_no_id_column");
        let index = Index::build(&game, None, None).unwrap();
        index.add_virtual_file("test", "keyed.gda", w.save());
        let data = InstallData::new(&index, None);
        assert_eq!(data.m2da_rows(-1, "keyed"), Some(1));
        assert_eq!(data.m2da_int(-1, "Value", 7, "keyed"), Some(42));
        assert_eq!(data.m2da_row_id(-1, 0, "keyed"), None);
    }

    #[test]
    fn proof_script_worksheet_requires_id_first() {
        // GdaStore::Load (0x004E0BF0) builds the name map from the merged M2DA_ rows.
        // MergePart (0x004ECA10) rejects a part with ID at ordinal 1.
        use paragon_formats::gff4::Type;
        use paragon_formats::gff4_writer::{FieldSpec as F, Writer};

        let mut w = Writer::new("G2DA", "V0.2");
        let cols = w.add_template("colm", &[F::scalar(10001, Type::U32)]);
        let rows = w.add_template("rows", &[F::scalar(10005, Type::String), F::scalar(10006, Type::S32)]);
        let fields = [
            F::of_struct(10002, cols, gff4::LIST),
            F::of_struct(10003, rows, gff4::LIST),
        ];
        let root = w.root("gtop", &fields);
        let columns = w.structs(root, 10002, 2);
        w.u32(columns[0], 10001, gda::hash("Worksheet"));
        w.u32(columns[1], 10001, gda::ID);
        let row = w.structs(root, 10003, 1)[0];
        w.string(row, 10005, "phantom");
        w.i32(row, 10006, 77);
        let game = std::env::temp_dir().join("proof_sheet");
        let index = Index::build(&game, None, None).unwrap();
        index.add_virtual_file("test", "m2da_extra.gda", w.save());
        assert_eq!(crate::install_data::worksheet_named(&index, "phantom"), None);
        assert_eq!(super::InstallData::new(&index, None).m2da_columns(77), None);
        let data = InstallData::new(&index, None);
        assert!(
            data.script_table(-1, "phantom").is_none(),
            "script lookup invented worksheet 77"
        );
    }

    #[test]
    fn proof_script_table_excludes_env_only_stems() {
        // GdaStore::LoadEnvironmentTables (0x004E0EA0) excludes ENV: sources.
        // FindTableByName (0x004E0590) cannot answer an unindexed stem.
        use paragon_formats::gff4_writer::{FieldSpec, Writer};

        let game = std::env::temp_dir().join(format!("proof_env_gda_{}", std::process::id()));
        let env = game.join("packages/core/env");
        std::fs::create_dir_all(&env).unwrap();
        let mut writer = Writer::new("G2DA", "V0.2");
        writer.root("gtop", &[FieldSpec::scalar(123, gff4::Type::U32)]);
        std::fs::write(env.join("private.gda"), writer.save()).unwrap();
        let index = Index::build(&game, None, None).unwrap();
        assert!(index.has("private.gda"));
        let data = InstallData::new(&index, None);
        let found = data.script_table(-1, "private").is_some();
        std::fs::remove_dir_all(game).unwrap();
        assert!(!found, "script_table resolved an ENV:-only file");
    }

    /// GetM2DARowIdFromRowIndex (0x006543B0) asks the selected table for its ID
    /// column. M2DA::MergePart (0x004ECA10) sorts and deduplicates worksheet IDs,
    /// while a standalone GDA keeps its file order. Names are trimmed and folded
    /// by GdaStore::FindTableByName (0x004E0590).
    #[test]
    fn script_row_indexes_follow_their_source_order() {
        use crate::test_support::gda_rows;
        let game = std::env::temp_dir().join(format!("paragon-script-tables-{}", std::process::id()));
        let install = Index::build(&game, None, None).unwrap();
        install.add_virtual_file(
            "base",
            "m2da_base.gda",
            gda_rows("Worksheet", &[(202, "Toolset_DlgIcons")]),
        );
        for name in ["toolset_dlgicons.gda", "statecnt_areatransition.gda"] {
            install.add_virtual_file("base", name, gda_rows("Name", &[(8, "a"), (3, "b"), (8, "c")]));
        }
        let data = InstallData::new(&install, None);
        for (table, name, expected) in [
            (202, "ignored", &[3, 8][..]),
            (-1, " \tToolset_DlgIcons ", &[3, 8]),
            (-1, "StateCnt_AreaTransition", &[8, 3, 8]),
            (-1, " statecnt_areatransition\t", &[8, 3, 8]),
        ] {
            let count = i32::try_from(expected.len()).unwrap();
            assert_eq!(data.m2da_rows(table, name), Some(count), "{name}");
            assert_eq!(data.m2da_row_id(table, -1, name), None);
            for (index, &id) in (0..count).zip(expected) {
                assert_eq!(data.m2da_row_id(table, index, name), Some(id), "{name} row {index}");
            }
            assert_eq!(data.m2da_row_id(table, count, name), None);
        }
        assert_eq!(data.m2da_rows(-1, "StateCnt_AreaTransition.GDA"), None);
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
