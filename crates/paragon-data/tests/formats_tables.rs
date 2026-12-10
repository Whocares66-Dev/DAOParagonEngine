//! paragon-formats' table and talk-table readers over the install's own files: every data table and talk table reads,
//! as the exe's getters read them; and the talk tables in the game's search order answer every id as DAOLib's list of
//! them does, which still names the tables the game loads (`paragon_assets::Strings`, until the install's add-ins, offers
//! and campaign packages are Paragon's own to read, issue #565). Skipped where there is no install (PARAGON_GAME names
//! another). The counts are printed (`-- --nocapture`).
//!
//! Until #565's tables stage these files were read by DAOLib too and every value compared; they agreed but where the
//! exe's rule differs from DAOLib's by design (`paragon_formats::m2da` says where), and the reads moved to
//! paragon-formats.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use paragon_assets::{Index, Strings};
use paragon_formats::{gda, talk_tables, tlk};

/// The install's folder; none where the game is not installed.
fn game() -> Option<PathBuf> {
    let game = std::env::var("PARAGON_GAME").map_or_else(
        |_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"),
        PathBuf::from,
    );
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

/// The GFF4 type of a column whose cell the exe's getters read, and which getter: an S32 by `int`, an F32 by
/// `float`, a U8 by `bool`, a String by `string`.
const S32: u16 = paragon_formats::gff4::Type::S32 as u16;
const F32: u16 = paragon_formats::gff4::Type::F32 as u16;
const U8: u16 = paragon_formats::gff4::Type::U8 as u16;
const STRING: u16 = paragon_formats::gff4::Type::String as u16;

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

/// One table file; the error names the first value that is wrong.
fn table_reads(ours: &gda::Table, tally: &mut BTreeMap<&'static str, usize>) -> Result<(), String> {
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
    if ours.find_column(gda::ID).is_none() {
        *tally.entry("tables with no ID column").or_default() += 1;
    }
    for row in 0..ours.row_count() {
        for (c, column) in ours.columns().iter().enumerate() {
            *tally.entry("cells").or_default() += 1;
            if let (Some(field_type), Some(cell)) = (column.field_type, ours.cell(row, c))
                && !getters_agree(ours, row, c, field_type, &cell)
            {
                return Err(format!(
                    "row {row}, column {c}: the exe's getter reads otherwise than {cell:?}"
                ));
            }
        }
    }
    Ok(())
}

/// Every table file of the install shall read through paragon-formats: each V0.2 column's type byte names the type its
/// field has, and the exe's getter for a field's type reads every cell as the field's own type does.
#[test]
fn every_table_file_reads_as_the_exes_getters_read_it() {
    let Some(index) = install() else { return };
    let mut tally: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut wrong = Vec::new();
    for name in index.names().filter(|n| n.ends_with(".gda")) {
        let Ok(bytes) = index.read(&name) else {
            *tally.entry("files unreadable").or_default() += 1;
            continue;
        };
        *tally.entry("files").or_default() += 1;
        let result = match gda::Table::parse(bytes) {
            Ok(ours) => table_reads(&ours, &mut tally),
            Err(e) => Err(format!("refused: {e}")),
        };
        if let Err(what) = result {
            wrong.push(format!("{name}: {what}"));
        }
    }
    println!("{tally:?}");
    assert!(
        wrong.is_empty(),
        "{} files are wrong, the first: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(10)]
    );
    assert!(tally.get("files").is_some_and(|&n| n > 0), "the install has tables");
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

/// Every talk table of the install shall read through paragon-formats, and the exe's search find every string id the
/// file holds.
#[test]
fn every_talk_table_finds_each_id_it_holds() {
    let Some(game) = game() else { return };
    let mut paths = Vec::new();
    talk_files(&game, &mut paths);
    let mut tally: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut wrong = Vec::new();
    for path in &paths {
        let Ok(bytes) = std::fs::read(path) else { continue };
        *tally.entry("files").or_default() += 1;
        let result = match tlk::Table::parse(bytes) {
            Ok(ours) => ours
                .ids()
                .filter(|&id| id != tlk::EMPTY)
                .find_map(|id| {
                    *tally.entry("ids").or_default() += 1;
                    ours.find_string(id).is_none().then(|| format!("id {id} is not found"))
                })
                .map_or(Ok(()), Err),
            Err(e) => Err(format!("refused: {e}")),
        };
        if let Err(what) = result {
            wrong.push(format!("{}: {what}", path.display()));
        }
    }
    println!("{tally:?}");
    assert!(
        wrong.is_empty(),
        "{} files are wrong, the first: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(10)]
    );
    assert!(
        tally.get("files").is_some_and(|&n| n > 0),
        "the install has talk tables"
    );
}

/// The loaded talk tables, reordered for either gender, shall answer every id they hold identically to
/// `paragon_formats::talk_tables::TalkTables`.
#[test]
fn the_talk_tables_in_exe_order_answer_as_talk_tables_do() {
    let Some(index) = install() else { return };
    for female in [false, true] {
        let strings = Strings::build(&index, female).expect("talk tables");
        let mut ours = talk_tables::TalkTables::new();
        for (file, is_female) in strings.tables() {
            let bytes = index.read(&file).expect("a loaded talk table");
            ours.push(talk_tables::Entry {
                name: file.clone(),
                file,
                female: is_female,
                table: Arc::new(tlk::Table::parse(bytes).expect("a loaded talk table")),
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

/// `paragon_data::talk_tables::Talks` shall track `CTlkTable::SetGender` across switches and repeated same-gender
/// calls identically to `Strings::load` + `set_gender`.
#[test]
fn the_talk_tables_follow_repeated_and_switched_set_gender_calls() {
    let Some(index) = install() else { return };
    let (talks, unread) = paragon_data::talk_tables::Talks::new(Arc::clone(&index));
    assert!(unread.is_none(), "{unread:?}");
    let mut expected = Strings::load(&index).expect("talk tables");
    assert_eq!(talks.strings().unwrap().tables(), expected.tables());
    for female in [false, false, true, false, true, true] {
        talks.set_gender(female);
        expected.set_gender(female);
        assert_eq!(talks.strings().unwrap().tables(), expected.tables());
        let mut checked = 0;
        for (name, _) in expected.tables() {
            let table = tlk::Table::parse(index.read(&name).expect("a table")).expect("a table");
            for id in table.ids().filter(|&id| id != tlk::EMPTY) {
                assert_eq!(talks.string(id), expected.lookup(id), "id {id}, female {female}");
                checked += 1;
            }
        }
        println!("female {female}: {checked} ids");
    }
}

/// `GdaStore::FindTableByName` (0x004E0590) shall find a table by its m2da_base row's worksheet (the name
/// `GdaStore::BuildTable` 0x004E0690 keys it by), trimmed and in any case, and not by the row's label or an empty
/// string: the module's party picker table, `partypicker`, is m2da_base's row 158, labelled "Party Picker Information"
/// (#601, #152).
#[test]
fn a_table_is_found_by_its_worksheet_not_its_label() {
    const PARTY_PICKER: i32 = 158; // m2da_base.gda's row of the worksheet partypicker
    let Some(install) = install() else {
        return;
    };
    let found = |name| paragon_data::install_data::worksheet_named(&install, name);
    assert_eq!(found("partypicker"), Some(PARTY_PICKER));
    assert_eq!(found(" PartyPicker "), Some(PARTY_PICKER));
    assert_eq!(found("Party Picker Information"), None);
    assert_eq!(found(""), None);
    assert_eq!(found("   "), None);
}
