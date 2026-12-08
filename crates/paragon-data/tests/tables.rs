//! The declared table columns (paragon-core's `tables`) against the install's tables: every declared column is in its
//! table's base file with the declared type, a column declared `not shipped` is in none, and every itemstatdefines
//! `Label` names an itemstats column of floats. The parts the install merges beside a base file (add-ins, patches) are
//! listed where they lack a declared column or type it otherwise, and do not fail the test: a part may carry fewer
//! columns, and the exe answers absent for its rows. Skipped where there is no install (PARAGON_GAME names another).

use paragon_assets::Index;
use paragon_core::tables::{ALL, Column, Kind, itemstatdefines, itemstats};
use paragon_data::tables::Tables;
use paragon_formats::gff4::Type;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

/// The install's index, built once for the tests here; none where the game is not installed.
fn install() -> Option<Arc<Index>> {
    static INSTALL: OnceLock<Option<Arc<Index>>> = OnceLock::new();
    INSTALL
        .get_or_init(|| {
            let game = std::env::var("PARAGON_GAME").map_or_else(
                |_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"),
                PathBuf::from,
            );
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
        Kind::Int => Type::S32 as u16,
        Kind::Float => Type::F32 as u16,
        Kind::Bool => Type::U8 as u16,
        Kind::Text => Type::String as u16,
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
                Some(Some(Type::F32 as u16)),
                "itemstatdefines row {row}'s Label {label} in itemstats ({})",
                itemstats::ID
            );
        } else if kind != Some(Some(Type::F32 as u16)) {
            println!(
                "itemstatdefines row {row} adds to no property; its Label {label} names no itemstats float column"
            );
        }
    }
}

/// A merged table's shape and a cell by its column's hash, as the scripts' GetM2DARows, GetM2DARowIdFromRowIndex,
/// GetM2DAColumns and GetHashedM2DAInt ask them: a column's hash is the CRC of its name; a single table's rows are its
/// own file's; a merged table's rows are sorted by ID and its columns its first part's, the ID first; a cell reads the
/// same by its column's name and its hash, and a row read whole gives each cell the cell reads give; a table, row or
/// column there is not is none.
#[test]
fn a_merged_tables_rows_columns_and_hashed_cells() {
    let Some(index) = install() else { return };
    let hash = paragon_formats::gda::hash;

    // ai_main_h_2's constants are the hashes of their names.
    assert_eq!(hash("UseChance"), 0x36032F31);
    assert_eq!(hash("ConditionBase"), 0x56BB2EC7);
    // GetM2DARowIdFromRowIndex reads the "ID" column's hash (0x006543B0).
    assert_eq!(hash("ID"), paragon_formats::gda::ID);

    // aip_archer (10076), a single table: its own file's 12 rows, as the game counts them (DAOLib's dev/FILES.md),
    // numbered from 1.
    let archer = index.worksheet_rows(10076).expect("aip_archer");
    assert_eq!(archer.len(), 12);
    assert_eq!(archer[0], 1);
    let columns = index.worksheet_columns(10076).expect("aip_archer's columns");
    assert!(columns.contains(&hash("UseChance")));
    for &row in &archer {
        let by_name = index.worksheet_cell(10076, row, "UseChance").expect("by name");
        let by_hash = index
            .worksheet_cell_hashed(10076, row, hash("UseChance"))
            .expect("by hash");
        assert_eq!(by_name, by_hash);
    }

    // The abilities: their rows and columns, and a cell read both ways. The core's abi_base 551 rows (no Documents
    // here, so no offers.xml: an unlisted offer's files are left out, as the game leaves them, DAOLib #249); 51
    // columns.
    let abilities = index.worksheet_rows(1).expect("abilities");
    let columns = index.worksheet_columns(1).expect("abilities' columns");
    assert!(abilities.len() >= 551 && columns.len() == 51);
    assert_eq!(columns[0], paragon_formats::gda::ID);
    assert_eq!(
        index.worksheet_cell(1, abilities[10], "Label").expect("by name"),
        index
            .worksheet_cell_hashed(1, abilities[10], hash("Label"))
            .expect("by hash")
    );

    // The rows in the engine's order, sorted by ID: the classes' index 2 is the Wizard (2) whatever file comes first
    // (#160).
    assert!(abilities.windows(2).all(|w| w[0] < w[1]));
    let classes = index.worksheet_rows(3).expect("classes");
    assert_eq!(&classes[..4], &[0, 1, 2, 3]);

    assert!(index.worksheet_rows(-5).is_err());
    assert!(index.worksheet_cell_hashed(1, abilities[0], 0x1234_5678).is_err());

    // A row read whole gives each cell the cell reads give: of the merged abilities, every column of a row, and of a
    // table file, a door's state controller's row (#93).
    let row = index.worksheet_row(1, abilities[10]).expect("a row of the abilities");
    for &column in &columns {
        assert_eq!(
            row.hashed(column),
            index.worksheet_cell_hashed(1, abilities[10], column).ok().as_ref()
        );
    }
    assert_eq!(row.get("label"), row.hashed(hash("Label")));
    let door = index.table_row("statecnt_door.gda", 1).expect("statecnt_door's row 1");
    for column in ["Action0", "Success0", "BlockVis", "Label"] {
        assert_eq!(
            door.get(column),
            index.table_cell("statecnt_door.gda", 1, column).ok().as_ref()
        );
    }
    assert!(index.table_row("statecnt_door.gda", -12345).is_err());
    assert!(index.worksheet_row(1, -12345).is_err());
    assert!(index.worksheet_row(-5, 1).is_err());
}

/// The mage origin's tower (AREA_ID 54) is graded by the curve cc_bhm100 at a saturation of 0.8.
#[test]
fn an_areas_colour_grade() {
    let Some(index) = install() else { return };
    let grade = paragon_data::tables::area_grade(&index, 54).expect("row 54");
    assert_eq!(grade.curve.to_ascii_lowercase(), "cc_bhm100");
    assert!(grade.saturation.is_some_and(|s| (s - 0.8).abs() < 1e-3));
    assert!(paragon_data::tables::area_grade(&index, -12345).is_err());
}

/// The tables are read once and kept on the install: asked from several threads at once, a table file's cells and a
/// merged table's give the answers asked in turn.
#[test]
fn kept_tables_answer_alike_from_threads() {
    let Some(index) = install() else { return };
    let asked = || {
        (1..40)
            .map(|row| {
                (
                    index
                        .table_cell("apr_base.gda", row, "ModelType")
                        .ok()
                        .and_then(|c| c.text().map(str::to_owned)),
                    index
                        .table_number("apr_base.gda", row, "Game_WalkSpeed")
                        .ok()
                        .map(f64::to_bits),
                    index.worksheet_cell(2, row, "ModelType").ok(),
                )
            })
            .collect::<Vec<_>>()
    };
    let alone = asked();
    assert!(alone.iter().any(|c| c.0.is_some()));
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..8).map(|_| scope.spawn(asked)).collect();
        for worker in workers {
            assert_eq!(worker.join().expect("thread"), alone);
        }
    });
}
