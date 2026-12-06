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

/// Animations row 4, lookcenter: Type 2, a request row that does not loop by the table.
const LOOK_CENTER: i32 = 4;
/// Animations row 7, lookbodycenter: Type 2 too.
const LOOK_BODY_CENTER: i32 = 7;
/// Animations row 633, comm_v1: Type 5, a loop by the table; its Replacement the pause.
const COMM_V1: i32 = 633;
/// Animations row 1, the pause.
const PAUSE: i32 = 1;
/// apr_base row 1, the blank humanoid, whose OverlayTree is humanoid_overlay.anb.
const HUMANOID: i32 = 1;
/// apr_base row 34, the mabari.
const MABARI: i32 = 34;
/// The bow's overlay tree, which the weapon style puts in a wielder's set.
const BOW_OVERLAY: &str = "bowoverlay.anb";
/// The mabari's dialogue tree, whose comm_v1 node plays once.
const DOG_DIALOGUE_TREE: &str = "c_doga_dlg.anb";

/// Whether a row's clip loops is the body's: `AnimBase::IsAnimationLooping` (0x00A5E940) takes the node's flag in the
/// first tree of its current set that has the clip, the Animations table's Type bit 0 only with no model or where no
/// tree has it. They disagree in the shipped files: humanoid_overlay.anb's lookcenter loops where the table says once,
/// and lookbodycenter, which no tree of a humanoid's appearance has, loops once a bow's overlay is in the set. A
/// monster's comm_v1 is in no tree of its set (no function of the exe and no file of the game names a `_dlg.anb` tree,
/// #579): the table's loop answers, and `CCObject::Play` (0x0069B3D0) shows its Replacement, the pause; the dialogue
/// tree's own node, never loaded, plays once.
#[test]
fn is_animation_looping_0x00a5e940_takes_the_sets_node_before_the_table() {
    use paragon_core::animation::body_animation_loops;
    use paragon_core::animation::trees::{APPLY, AppearanceTrees, TreeSet, is_looping};
    let Some(index) = install() else { return };
    let data = InstallData::new(&index, None);
    let has_resource = |name: &str| index.read(name).is_ok();
    let set_of = |appearance| TreeSet::for_appearance(&AppearanceTrees::of(&data, appearance), false, &has_resource);
    let humanoid = set_of(HUMANOID);
    assert!(
        body_animation_loops(&data, Some(&humanoid), LOOK_CENTER),
        "the overlay's node loops"
    );
    assert!(
        !body_animation_loops(&data, None, LOOK_CENTER),
        "the table's Type 2: once"
    );
    assert!(
        !body_animation_loops(&data, Some(&humanoid), LOOK_BODY_CENTER),
        "no tree of the appearance has it: the table's once"
    );
    let mut with_bow = humanoid.clone();
    with_bow.apply(APPLY, BOW_OVERLAY, None);
    assert!(
        body_animation_loops(&data, Some(&with_bow), LOOK_BODY_CENTER),
        "the bow's overlay node loops"
    );
    let dog = set_of(MABARI);
    assert_eq!(
        data.clip_loops(&dog, COMM_V1),
        Some(None),
        "no tree of the mabari's set has comm_v1"
    );
    assert!(
        body_animation_loops(&data, Some(&dog), COMM_V1),
        "the table's Type 5: a loop"
    );
    assert_eq!(
        paragon_core::animation::rows::get_anim_replacement(&data, COMM_V1),
        PAUSE,
        "Play shows the pause in its place"
    );
    let comm = index
        .anim_clip_flags_in_tree(DOG_DIALOGUE_TREE, COMM_V1)
        .expect("the dog's dialogue tree");
    assert_eq!(is_looping(comm), Some(false), "the dialogue tree's node plays once");
}
