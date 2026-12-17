//! Data tables and talk tables from the installed game. Compare typed getters with the GFF field types,
//! and check lookup priority using the shipped strings in each .tlk file.
//! Skipped where there is no install (PARAGON_GAME names another).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use paragon_assets::{Index, Strings};
use paragon_formats::{gda, tlk};

/// The install's folder; none where the game is not installed.
fn game() -> Option<PathBuf> {
    let game = paragon_assets::game_install();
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
    assert!(tally.get("cells").is_some_and(|&n| n > 0), "no table cells read");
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
    assert!(tally.get("ids").is_some_and(|&n| n > 0), "no string ids read");
}

/// CTlkTable::SetGender (0x004E5CF0) reverses the matching group at the front on *every* call.
/// CTlkTable::GetString (0x004E4990) takes the first table holding the id, even for an empty string.
/// Build the expected answers from individual installed tables, independently of both lookup wrappers.
#[test]
fn the_talk_tables_follow_repeated_and_switched_set_gender_calls() {
    let Some(index) = install() else { return };
    let (talks, unread) = paragon_data::talk_tables::Talks::new(Arc::clone(&index));
    assert!(unread.is_none(), "{unread:?}");
    let order = Strings::load(&index).expect("talk tables").tables();
    assert_eq!(talks.strings().unwrap().tables(), order);
    let mut files = HashMap::new();
    for (name, _) in &order {
        let table = tlk::Table::parse(index.read(name).expect("a table")).expect("a table");
        files.insert(name.clone(), table);
    }
    let mut expected = order;
    for female in [false, false, true, false, true, true] {
        talks.set_gender(female);
        let (mut front, rest): (Vec<_>, Vec<_>) = expected.into_iter().partition(|(_, kind)| *kind == female);
        front.reverse();
        front.extend(rest);
        expected = front;
        assert_eq!(talks.strings().unwrap().tables(), expected);

        let mut first = HashMap::new();
        for (name, _) in &expected {
            let table = &files[name];
            for id in table.ids().filter(|&id| id != tlk::EMPTY) {
                first
                    .entry(id)
                    .or_insert_with(|| table.find_string(id).expect("id in the table"));
            }
        }
        assert!(!first.is_empty(), "no string ids in the installed tables");
        for (id, text) in first {
            assert_eq!(talks.string(id), Some(text), "id {id}, female {female}");
        }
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
