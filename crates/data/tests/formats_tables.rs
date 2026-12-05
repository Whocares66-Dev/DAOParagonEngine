//! The oracle for paragon-formats' table and talk-table readers: the install's own files read both ways, by DAOLib
//! (through daolib-sys) and by `paragon_formats::gda`, `m2da`, `tlk` and `talk_tables`, and every value compared.
//! While Paragon moves off DAOLib, a reader takes over only once this agrees over the install. Skipped where there is
//! no install (PARAGON_GAME names another). The counts are printed (`-- --nocapture`).
//!
//! Where the exe's rule differs from DAOLib's by design, the test states the exe's rule instead of comparing:
//!
//! - A merged table's column is found among its first part's columns alone (`M2DA::FindColumn` 0x004EC0E0), where
//!   DAOLib finds every part's: a column DAOLib finds and the exe does not is counted.
//! - A merged row's cell is read by the first part's ordinal of its column in the row's own part, where DAOLib reads
//!   it by the column's hash: where the row's part has another column at that ordinal, the cell is checked to be the
//!   part's own cell at the ordinal, and counted.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use daolib_sys::{Cell as Theirs, Index, Strings, Talk};
use paragon_formats::{gda, m2da, talk_tables, tlk};

/// The install's folder; none where the game is not installed.
fn game() -> Option<PathBuf> {
    let game = std::env::var("PARAGON_GAME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"));
    game.join("bin_ship").exists().then_some(game)
}

/// The install's index, built once for the tests here; none where the game is not installed.
fn install() -> Option<Arc<Index>> {
    static INSTALL: OnceLock<Option<Arc<Index>>> = OnceLock::new();
    INSTALL
        .get_or_init(|| {
            let game = game()?;
            let cache = std::env::temp_dir().join("paragon-index");
            Some(Arc::new(Index::build(&game, None, Some(&cache)).expect("index")))
        })
        .clone()
}

/// A cell of ours as daolib-sys hands one back: every number a double.
fn as_theirs(cell: gda::Cell) -> Theirs {
    match cell {
        gda::Cell::Int(n) => Theirs::Number(n as f64),
        gda::Cell::Float(f) => Theirs::Number(f),
        gda::Cell::Text(t) => Theirs::Text(t),
    }
}

/// The GFF4 type of a column whose cell the exe's getters read, and which getter: an S32 by `int`, an F32 by
/// `float`, a U8 by `bool`, a String by `string`.
const S32: u16 = 5;
const F32: u16 = 8;
const U8: u16 = 0;
const STRING: u16 = 14;

/// Whether the exe's getter for a field's type reads the same value as the field's own type does.
fn getters_agree(table: &gda::Table, row: usize, column: usize, field_type: u16, cell: &gda::Cell) -> bool {
    match (field_type, cell) {
        (S32, gda::Cell::Int(n)) => table.int(row, column) == i32::try_from(*n).ok(),
        (F32, gda::Cell::Float(f)) => table.float(row, column).map(f32::to_bits) == Some((*f as f32).to_bits()),
        (U8, gda::Cell::Int(n)) => table.bool(row, column) == Some(*n != 0),
        (STRING, gda::Cell::Text(t)) => table.string(row, column).as_deref() == Some(t.as_str()),
        _ => true,
    }
}

/// Whether a V0.2 column's type byte names the type its field has.
fn type_byte_fits(kind: gda::CellType, field_type: Option<u16>) -> bool {
    matches!(
        (kind, field_type),
        (gda::CellType::String | gda::CellType::Resource, Some(STRING))
            | (gda::CellType::Int, Some(S32))
            | (gda::CellType::Float, Some(F32))
            | (gda::CellType::Bool, Some(U8))
    )
}

/// One table file read both ways; the error names the first value that differs.
fn same_table(
    index: &Index,
    name: &str,
    ours: &gda::Table,
    tally: &mut BTreeMap<&'static str, usize>,
) -> Result<(), String> {
    let theirs = index
        .worksheet_column_types(name)
        .map_err(|e| format!("DAOLib's columns: {e:?}"))?;
    let columns: Vec<(u32, Option<u16>)> = ours.columns().iter().map(|c| (c.hash, c.field_type)).collect();
    if columns != theirs {
        return Err(format!("columns {columns:?} against {theirs:?}"));
    }
    for (c, column) in ours.columns().iter().enumerate() {
        if let Some(kind) = ours.cell_type(0, c)
            && ours.row_count() > 0
            && column.field_type.is_some()
            && !matches!(kind, gda::CellType::Other(_))
            && !type_byte_fits(kind, column.field_type)
        {
            return Err(format!(
                "column {c}: type {kind:?} for a field of type {:?}",
                column.field_type
            ));
        }
    }
    let Some(id_column) = ours.find_column(gda::ID) else {
        *tally.entry("tables with no ID column").or_default() += 1;
        return match index.table_rows(name) {
            Err(_) => Ok(()),
            Ok(_) => Err("DAOLib finds an ID column, paragon-formats none".to_owned()),
        };
    };
    let ids: Vec<(usize, i32)> = (0..ours.row_count())
        .filter_map(|row| match ours.cell(row, id_column) {
            Some(gda::Cell::Int(n)) => Some((row, n as i32)),
            _ => None,
        })
        .collect();
    let their_ids = index.table_rows(name).map_err(|e| format!("DAOLib's rows: {e:?}"))?;
    if ids.iter().map(|(_, id)| *id).collect::<Vec<_>>() != their_ids {
        return Err(format!("row ids differ ({} against {})", ids.len(), their_ids.len()));
    }
    let mut seen = HashSet::new();
    for &(row, id) in &ids {
        if !seen.insert(id) {
            continue;
        }
        let their_row = index.table_row(name, id).map_err(|e| format!("row {id}: {e:?}"))?;
        for (c, column) in ours.columns().iter().enumerate() {
            // A getter finds the first column of a hash: a later one of the same hash is reached by neither reader.
            if ours.find_column(column.hash) != Some(c) {
                continue;
            }
            let cell = ours.cell(row, c);
            *tally.entry("cells").or_default() += 1;
            if cell.clone().map(as_theirs).as_ref() != their_row.hashed(column.hash) {
                return Err(format!(
                    "row {id}, column {c} ({:#010X}): {cell:?} against {:?}",
                    column.hash,
                    their_row.hashed(column.hash)
                ));
            }
            if let (Some(field_type), Some(cell)) = (column.field_type, &cell)
                && !getters_agree(ours, row, c, field_type, cell)
            {
                return Err(format!(
                    "row {id}, column {c}: the exe's getter reads otherwise than {cell:?}"
                ));
            }
        }
    }
    Ok(())
}

/// Every table file of the install shall read the same through paragon-formats as through DAOLib: the same files
/// refused; the same columns, hashes and field types in order; the same row ids in order; and the same value in every
/// cell of the first row of each id, which the exe's getter for the column's type reads alike.
#[test]
fn every_table_file_reads_as_daolib_reads_it() {
    let Some(index) = install() else { return };
    let mut tally: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut wrong = Vec::new();
    for name in index.names().filter(|n| n.ends_with(".gda")) {
        let Ok(bytes) = index.read(&name) else {
            *tally.entry("files unreadable").or_default() += 1;
            continue;
        };
        *tally.entry("files").or_default() += 1;
        let result = match (gda::Table::parse(bytes), index.worksheet_column_types(&name)) {
            (Ok(ours), Ok(_)) => same_table(&index, &name, &ours, &mut tally),
            (Err(_), Err(_)) => Ok(()),
            (Err(e), Ok(_)) => Err(format!("DAOLib reads it, paragon-formats refuses it: {e}")),
            (Ok(_), Err(_)) => Err("paragon-formats reads it, DAOLib refuses it".to_owned()),
        };
        if let Err(what) = result {
            wrong.push(format!("{name}: {what}"));
        }
    }
    println!("{tally:?}");
    assert!(
        wrong.is_empty(),
        "{} files differ, the first: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(10)]
    );
    assert!(tally.get("files").is_some_and(|&n| n > 0), "the install has tables");
}

/// The merged tables shall be what DAOLib merges: every worksheet m2da_base names the same rows by id; and every cell
/// of a column the exe finds (the first part's), in a row whose own part has that column at that ordinal, the same
/// value DAOLib reads by the column's hash. Where the row's part has another column there, the exe's rule is checked
/// instead: the cell is the part's own at the ordinal.
#[test]
fn every_merged_table_has_daolibs_rows_and_cells_by_the_exes_columns() {
    let Some(index) = install() else { return };
    let listing = index.listed_files(".gda").expect("the listing");
    let mut opened: HashMap<String, Option<Arc<gda::Table>>> = HashMap::new();
    let store = m2da::Store::load(&listing, |name: &str| {
        let key = name.to_ascii_lowercase();
        opened
            .entry(key)
            .or_insert_with_key(|key| {
                let bytes = index.read(key).ok()?;
                gda::Table::parse(bytes).ok().map(Arc::new)
            })
            .clone()
    });
    let base = store.base().expect("m2da_base");
    let worksheet = base.find_column(m2da::WORKSHEET).expect("a Worksheet column");
    let mut tally: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut wrong = Vec::new();
    for row in base.rows() {
        let id = row.id;
        let named = base
            .find_row(id)
            .and_then(|r| base.string(r, worksheet))
            .is_some_and(|s| !s.is_empty());
        let ours = store.find_table(id);
        let theirs = index.worksheet_rows(id);
        let (merged, their_ids) = match (ours, theirs) {
            (Some(merged), Ok(ids)) => (merged, ids),
            (None, Err(_)) => continue,
            (Some(_), Err(e)) => {
                wrong.push(format!("worksheet {id}: DAOLib has none ({e:?})"));
                continue;
            }
            (None, Ok(_)) => {
                wrong.push(format!("worksheet {id} (named: {named}): paragon-formats has none"));
                continue;
            }
        };
        *tally.entry("worksheets").or_default() += 1;
        let ids: Vec<i32> = merged.rows().iter().map(|r| r.id).collect();
        if ids != their_ids {
            wrong.push(format!(
                "worksheet {id}: rows {} against {}",
                ids.len(),
                their_ids.len()
            ));
            continue;
        }
        if let Ok(their_columns) = index.worksheet_columns(id) {
            *tally.entry("columns DAOLib finds and the exe does not").or_default() += their_columns
                .iter()
                .filter(|h| merged.find_column(**h).is_none())
                .count();
        }
        let Some(first) = merged.parts().first() else { continue };
        'rows: for (r, found) in merged.rows().iter().enumerate() {
            let Some(part) = merged.parts().get(found.part) else {
                continue;
            };
            for (c, column) in first.columns().iter().enumerate() {
                if first.find_column(column.hash) != Some(c) {
                    continue;
                }
                if part.columns().get(c).map(|own| own.hash) == Some(column.hash) {
                    *tally.entry("cells").or_default() += 1;
                    let ours = merged.cell(r, c).map(as_theirs);
                    let theirs = index.worksheet_cell_hashed(id, found.id, column.hash).ok();
                    if ours != theirs {
                        wrong.push(format!(
                            "worksheet {id}, row {}, column {:#010X}: {ours:?} against {theirs:?}",
                            found.id, column.hash
                        ));
                        break 'rows;
                    }
                } else {
                    *tally
                        .entry("cells read by the first part's ordinal in another column")
                        .or_default() += 1;
                    let own = (c < part.field_count(found.row).unwrap_or(0))
                        .then(|| part.int(found.row, c))
                        .flatten();
                    if merged.int(r, c) != own {
                        wrong.push(format!(
                            "worksheet {id}, row {}: the cell at ordinal {c} is not its part's",
                            found.id
                        ));
                        break 'rows;
                    }
                }
            }
        }
    }
    println!("{tally:?}");
    assert!(
        wrong.is_empty(),
        "{} differ, the first: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(10)]
    );
    assert!(
        tally.get("worksheets").is_some_and(|&n| n > 0),
        "m2da_base names worksheets"
    );
}

/// Every `.tlk` under a folder, loose (every talk table of the install is a loose file).
fn talk_files(folder: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            talk_files(&path, out);
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("tlk")) {
            out.push(path);
        }
    }
}

/// Every talk table of the install shall read the same through paragon-formats as through DAOLib: the same files
/// refused, and every string id the file holds the same text, an id of no text with them.
#[test]
fn every_talk_table_gives_each_id_daolibs_text() {
    let Some(game) = game() else { return };
    let mut paths = Vec::new();
    talk_files(&game, &mut paths);
    let mut tally: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut wrong = Vec::new();
    for path in &paths {
        let Ok(bytes) = std::fs::read(path) else { continue };
        *tally.entry("files").or_default() += 1;
        let result = match (tlk::Table::parse(bytes.clone()), Talk::parse(&bytes)) {
            (Ok(ours), Ok(mut theirs)) => ours
                .ids()
                .filter(|&id| id != tlk::EMPTY)
                .find_map(|id| {
                    *tally.entry("ids").or_default() += 1;
                    let (a, b) = (ours.find_string(id), theirs.string(id));
                    (a != b).then(|| format!("id {id}: {a:?} against {b:?}"))
                })
                .map_or(Ok(()), Err),
            (Err(_), Err(_)) => Ok(()),
            (Err(e), Ok(_)) => Err(format!("DAOLib reads it, paragon-formats refuses it: {e}")),
            (Ok(_), Err(_)) => Err("paragon-formats reads it, DAOLib refuses it".to_owned()),
        };
        if let Err(what) = result {
            wrong.push(format!("{}: {what}", path.display()));
        }
    }
    println!("{tally:?}");
    assert!(
        wrong.is_empty(),
        "{} files differ, the first: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(10)]
    );
    assert!(
        tally.get("files").is_some_and(|&n| n > 0),
        "the install has talk tables"
    );
}

/// The talk tables in DAOLib's search order, for a hero of either gender, shall answer every id they hold as DAOLib
/// answers it: the first table that holds the id.
#[test]
fn the_talk_tables_in_daolibs_order_answer_as_daolib_does() {
    let Some(index) = install() else { return };
    for female in [false, true] {
        let strings = Strings::build(&index, female).expect("DAOLib's talk tables");
        let mut ours = talk_tables::TalkTables::new();
        for (name, is_female) in strings.tables() {
            let bytes = index.read(&name).expect("a table DAOLib read");
            ours.push(talk_tables::Entry {
                name,
                female: is_female,
                table: Arc::new(tlk::Table::parse(bytes).expect("a table DAOLib read")),
            });
        }
        let mut ids: Vec<u32> = ours
            .entries()
            .iter()
            .flat_map(|e| e.table.ids().filter(|&id| id != tlk::EMPTY).collect::<Vec<_>>())
            .collect();
        ids.sort_unstable();
        ids.dedup();
        for &id in &ids {
            assert_eq!(ours.get_string(id), strings.lookup(id), "id {id}, female {female}");
        }
        println!("female {female}: {} tables, {} ids", ours.entries().len(), ids.len());
    }
}
