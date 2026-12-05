//! The install read through `InstallData`, as core's rules ask it: a data table's cell, by the table's number and by the
//! file a script names, and a talk table's string. The texts are the English game's. Skipped where there is no install
//! (PARAGON_GAME names another).

use daolib_sys::Index;
use paragon_core::world::game::Data;
use paragon_data::install_data::InstallData;
use paragon_data::talk_tables::Talks;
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

/// The reply icons' table, toolset_dlgicons (m2da_base 202).
const REPLY_ICONS: i32 = 202;
/// Its row 3, the Persuade icon.
const PERSUADE_ICON: i32 = 3;
/// The Persuade icon's StrRef, the string "Persuade".
const PERSUADE_STRING: i32 = 340420;
/// The string a reply with no text of its own shows, "(Continue.)".
const CONTINUE_STRING: i32 = 181162;

/// The reply icons' table names its row 3 Persuade and gives it the string 340420. `GetM2DAString` and `GetM2DAInt` read a
/// cell by the table's m2da_base number; with the number -1 they read the table named instead, a worksheet or a table
/// file by its name without the extension, in any case: a name given with the extension is no table's
/// (`GdaStore::FindTableByName` 0x004E0590 keys a file by its name less its last four characters,
/// `LoadEnvironmentTables` 0x004E0EA0). A row or a column the table lacks is none.
#[test]
fn a_reply_icons_cell_is_read_by_the_tables_number_and_by_its_files_name() {
    let Some(index) = install() else { return };
    let data = InstallData::new(&index, None);
    assert_eq!(
        data.m2da_string(REPLY_ICONS, "Name", PERSUADE_ICON, ""),
        Some("Persuade".to_owned())
    );
    assert_eq!(
        data.m2da_int(REPLY_ICONS, "StrRef", PERSUADE_ICON, ""),
        Some(PERSUADE_STRING)
    );
    assert_eq!(
        data.m2da_int(-1, "StrRef", PERSUADE_ICON, "Toolset_DlgIcons"),
        Some(PERSUADE_STRING)
    );
    assert_eq!(data.m2da_int(-1, "StrRef", PERSUADE_ICON, "toolset_dlgicons.gda"), None);
    assert_eq!(data.m2da_int(REPLY_ICONS, "StrRef", -1, ""), None);
    assert_eq!(data.m2da_int(REPLY_ICONS, "NoSuchColumn", PERSUADE_ICON, ""), None);
}

/// `GetStringByStringId` answers from the talk tables: string 181162 is "(Continue.)", and the Persuade icon's StrRef
/// is "Persuade". The data made with no talk tables has no strings.
#[test]
fn a_string_id_is_its_text_in_the_talk_tables() {
    let Some(index) = install() else { return };
    let (talks, unread) = Talks::new(Arc::clone(&index));
    assert!(unread.is_none(), "the talk tables are read: {unread:?}");
    let data = InstallData::new(&index, Some(&talks));
    assert_eq!(data.string(CONTINUE_STRING), Some("(Continue.)".to_owned()));
    assert_eq!(data.string(PERSUADE_STRING), Some("Persuade".to_owned()));
    assert_eq!(InstallData::new(&index, None).string(CONTINUE_STRING), None);
}
