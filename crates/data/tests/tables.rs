//! The declared table columns (paragon-core's `tables`) against the install's tables: every declared column is in its
//! table's base file with the declared type, a column declared `not shipped` is in none, and every itemstatdefines
//! `Label` names an itemstats column of floats. The parts the install merges beside a base file (add-ins, patches) are
//! listed where they lack a declared column or type it otherwise, and do not fail the test: a part may carry fewer
//! columns, and the exe answers absent for its rows. Skipped where there is no install (PARAGON_GAME names another).

use daolib_sys::{GFF4_F32, GFF4_S32, GFF4_STRING, GFF4_U8, Index};
use paragon_core::tables::{ALL, Column, Kind, itemstatdefines, itemstats};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

/// The install's index, built once for the tests here; none where the game is not installed.
fn install() -> Option<Arc<Index>> {
    static INSTALL: OnceLock<Option<Arc<Index>>> = OnceLock::new();
    INSTALL
        .get_or_init(|| {
            let game = std::env::var("PARAGON_GAME")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"));
            if !game.join("bin_ship").exists() {
                return None;
            }
            let cache = std::env::temp_dir().join("paragon-index");
            Some(Arc::new(Index::build(&game, None, Some(&cache)).expect("index")))
        })
        .clone()
}

/// The GFF4 type of a column the exe's getter of `kind` reads.
fn gff4_type(kind: Kind) -> u16 {
    match kind {
        Kind::Int => GFF4_S32,
        Kind::Float => GFF4_F32,
        Kind::Bool => GFF4_U8,
        Kind::Text => GFF4_STRING,
    }
}

/// The files of the worksheet `table` (m2da_base's row: its `Worksheet` prefix), each the copy the game takes.
fn parts(install: &Index, table: i32) -> Vec<String> {
    let prefix = install
        .table_cell("m2da_base.gda", table, "Worksheet")
        .ok()
        .and_then(|cell| cell.text().map(str::to_owned))
        .unwrap_or_else(|| panic!("m2da_base has no worksheet {table}"));
    install.prefix_files(&prefix).expect("the worksheet's files")
}

/// What `file` has of `column`: none where it lacks it, else its GFF4 type.
fn found(install: &Index, file: &str, column: &Column) -> Option<Option<u16>> {
    install
        .worksheet_column_types(file)
        .unwrap_or_else(|e| panic!("{file}: {e}"))
        .into_iter()
        .find(|(hash, _)| *hash == column.hash)
        .map(|(_, kind)| kind)
}

/// Every declared column of a table m2da_base names: in its base file with the declared type (none in it where `not
/// shipped`); each other part that lacks it or types it otherwise listed.
#[test]
fn every_declared_column_is_in_its_base_file_with_its_type() {
    let Some(install) = install() else {
        return;
    };
    let mut failed = Vec::new();
    let mut listed = Vec::new();
    for column in ALL.iter().flat_map(|columns| columns.iter()) {
        let Some(table) = column.table else {
            continue;
        };
        let base = format!("{}.gda", column.file);
        let parts = parts(&install, table);
        if !parts.iter().any(|p| p.eq_ignore_ascii_case(&base)) {
            failed.push(format!(
                "{}: {base} is no file of worksheet {table} ({parts:?})",
                column.name
            ));
            continue;
        }
        let wanted = gff4_type(column.kind);
        match (found(&install, &base, column), column.shipped) {
            (Some(Some(kind)), true) if kind == wanted => {}
            (None, false) => {}
            (Some(kind), true) => failed.push(format!("{base} {}: of type {kind:?}, declared {wanted}", column.name)),
            (None, true) => failed.push(format!(
                "{base} {}: no such column (hash {:#010X})",
                column.name, column.hash
            )),
            (Some(_), false) => failed.push(format!("{base} {}: declared not shipped, but there", column.name)),
        }
        for part in parts.iter().filter(|p| !p.eq_ignore_ascii_case(&base)) {
            match found(&install, part, column) {
                Some(Some(kind)) if kind == wanted => {}
                other if column.shipped => listed.push(format!("{part} {}: {other:?}", column.name)),
                _ => {}
            }
        }
    }
    for line in &listed {
        println!("part: {line}");
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// The item variation worksheets (bitm_base's `Variation_Worksheet` names one a base item): a declared column of theirs
/// is of its declared type wherever a sheet has it, and some sheet has it.
#[test]
fn the_variation_worksheets_columns_are_of_their_type() {
    let Some(install) = install() else {
        return;
    };
    let bitm_base = paragon_core::tables::bitm_base::ID;
    let mut sheets: Vec<i32> = install
        .worksheet_rows(bitm_base)
        .expect("bitm_base's rows")
        .into_iter()
        .filter_map(|row| {
            install
                .worksheet_cell(bitm_base, row, "Variation_Worksheet")
                .ok()?
                .number()
        })
        .map(|n| n as i32)
        .filter(|&sheet| install.worksheet_rows(sheet).is_ok())
        .collect();
    sheets.sort_unstable();
    sheets.dedup();
    for column in paragon_core::tables::item_variations::COLUMNS {
        let wanted = gff4_type(column.kind);
        let mut seen = 0;
        for &sheet in &sheets {
            for part in parts(&install, sheet) {
                match found(&install, &part, column) {
                    Some(Some(kind)) if kind == wanted => seen += 1,
                    Some(kind) => panic!("{part} {}: of type {kind:?}, declared {wanted}", column.name),
                    None => {}
                }
            }
        }
        assert!(seen > 0, "no variation worksheet has {}", column.name);
    }
}

/// Every itemstatdefines row that adds to a creature property (`CreatureProp` not 0, the rows
/// `CCCreatureStats::ApplyItemStats` 0x0071B3C0 applies) has a `Label` naming an itemstats column of floats
/// (`CCItem::GetStatColumnHash` 0x007530A0 hashes it lowered), which [`itemstats::stat`] reads. A row that adds to none
/// (the shipped row 0, `Invalid`) may name no column: `GetItemStat` of it answers 0; such rows are listed.
#[test]
fn every_applied_item_stat_label_names_an_itemstats_float_column() {
    let Some(install) = install() else {
        return;
    };
    let columns = install.worksheet_column_types("itemstats.gda").expect("itemstats.gda");
    let rows = install
        .worksheet_rows(itemstatdefines::ID)
        .expect("itemstatdefines' rows");
    assert!(!rows.is_empty());
    let cell = |row: i32, column: &str| install.worksheet_cell(itemstatdefines::ID, row, column).ok();
    for row in rows {
        let label = cell(row, "Label")
            .and_then(|cell| cell.text().map(str::to_owned))
            .unwrap_or_else(|| panic!("itemstatdefines row {row} has no Label"));
        let hash = paragon_core::tables::column_hash(&label);
        let kind = columns.iter().find(|(h, _)| *h == hash).map(|(_, kind)| *kind);
        let applied = cell(row, "CreatureProp")
            .and_then(|cell| cell.number())
            .is_some_and(|p| p != 0.0);
        if applied {
            assert_eq!(
                kind,
                Some(Some(GFF4_F32)),
                "itemstatdefines row {row}'s Label {label} in itemstats ({})",
                itemstats::ID
            );
        } else if kind != Some(Some(GFF4_F32)) {
            println!(
                "itemstatdefines row {row} adds to no property; its Label {label} names no itemstats float column"
            );
        }
    }
}
