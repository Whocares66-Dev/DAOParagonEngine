//! A save's header parts and its metadata: the version (`VERS`, 16004), the add-ins it was made with (16006), the world
//! database's id pools (16500), and the `.das.met` beside the save.
//!
//! - The version: `SaveGame::IsSupportedVersion` (0x00645510) reads the build (16770) and the save version (16771)
//!   with -1 for one the struct lacks (0x0064552E, 0x006455B2) and refuses a save of a save version under 0 or a build
//!   under 8183 ([`Version::supported`]); SavegameCheatUsed (16007) is set by `SetCheatUsedFlag` (0x00643570) and never
//!   cleared.
//! - The add-ins: `LoadAddInNames` (0x00647280) reads a list of `ADIN` structs, each the uid (16420) and the name in
//!   ten languages (16421 to 16430); or, in an older save, a list of strings (the field's struct flag clear,
//!   0x006474A2), each both the uid and every name (0x00647615).
//! - The id pools (`WDBE`): `WorldDatabase::ReadFromSave`, first of the load (`UpdateGameLoad` 0x006C76F0): each
//!   pool's group (16501) and the last id it gave out (16502). Group 0 draws ids from 1, group 1 from 0x40000000,
//!   group 2 from 0x80000000.
//! - The metadata (`<save>.das.met`, a GFF4 of type `SVMT`): what the load screen shows without opening the save,
//!   one struct of the story so far, the area's name, the time played (seconds), the level, class, gender, race and
//!   background (the scripts' CLASS_*, GENDER_*, RACE_* and BACKGROUND_* numbers), the character's and the save's
//!   names (the save's empty for an autosave or a quicksave), and the modules it was made in ("single player;") with
//!   their overrides ("SP;"), which the save list and the hero import read (`SaveLoadProxy::RefreshHeroes`
//!   0x006CFB60). A value the file lacks is empty or 0 (DAOLib `SaveMeta.cpp`).

use super::fields;
use super::labels as l;
use crate::bytes::ReadError;
use crate::gff4::{File, Struct};

/// The oldest build whose saves the load takes (`SaveGame::IsSupportedVersion` 0x00645510, `JGE` at 0x00645622; the
/// byte at 0xC347A8 that would waive the test is never set).
const FIRST_SUPPORTED_BUILD: i32 = 8183;
/// What the version's fields read as where the struct lacks them (0x0064552E, 0x006455B2).
const ABSENT_VERSION: i32 = -1;
/// How many languages an add-in's name is saved in.
pub const ADD_IN_LANGUAGES: usize = 10;

/// The save's version (`VERS`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Version {
    /// SavegameVersion's BuildNumber (16770); -1 where absent.
    pub build: i32,
    /// SaveVersionInternal (16771); -1 where absent.
    pub save_version: i32,
    /// SavegameCheatUsed (16007).
    pub cheat_used: bool,
}

impl Default for Version {
    fn default() -> Self {
        Self {
            build: ABSENT_VERSION,
            save_version: ABSENT_VERSION,
            cheat_used: false,
        }
    }
}

impl Version {
    /// Whether the engine's load takes the save: its save version at 0 or more and its build at
    /// [`FIRST_SUPPORTED_BUILD`] or more.
    pub fn supported(&self) -> bool {
        self.save_version >= 0 && self.build >= FIRST_SUPPORTED_BUILD
    }

    pub(super) fn read(s: &Struct<'_>) -> Self {
        Self {
            build: fields::int(s, l::BUILD_NUMBER).unwrap_or(ABSENT_VERSION),
            save_version: fields::int(s, l::SAVE_VERSION_INTERNAL).unwrap_or(ABSENT_VERSION),
            cheat_used: fields::flag(s, l::CHEAT_USED).unwrap_or(false),
        }
    }
}

/// An add-in a save was made with: its uid and its name in each language, in the order English, French, Italian,
/// German, Spanish, Polish, Russian, Pseudo, Czech, Hungarian (the fields' order).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedAddIn {
    pub uid: String,
    pub names: Vec<String>,
}

/// The add-ins of the top struct, in the list's order; `None` when the top struct lacks field 16006
/// (`SavegameAddinsList`), `Some(Vec::new())` when field 16006 is present and empty or null.
pub(super) fn add_ins(top: &Struct<'_>) -> Option<Vec<SavedAddIn>> {
    if !top.has(l::ADDINS_LIST) {
        return None;
    }
    let structs = top.structs(l::ADDINS_LIST);
    if !structs.is_empty() {
        return Some(
            structs
                .iter()
                .map(|e| SavedAddIn {
                    uid: fields::text(e, l::STRUCT_SAVEGAME_ADDIN_UID).unwrap_or_default(),
                    names: (l::STRUCT_SAVEGAME_ADDIN_ENUS..)
                        .take(ADD_IN_LANGUAGES)
                        .map(|label| fields::text(e, label).unwrap_or_default())
                        .collect(),
                })
                .collect(),
        );
    }
    Some(
        top.strings(l::ADDINS_LIST)
            .into_iter()
            .map(|uid| SavedAddIn {
                names: vec![uid.clone(); ADD_IN_LANGUAGES],
                uid,
            })
            .collect(),
    )
}

/// The group a pool entry has where it lacks one (DAOLib `IdPool`), matching no pool.
const NO_GROUP: u32 = u32::MAX;

/// The id pools (group, last id) in the file's order.
pub(super) fn id_pools(top: &Struct<'_>) -> Vec<(u32, u32)> {
    top.structs(l::WORLD_DATABASE)
        .iter()
        .map(|e| {
            (
                fields::dword(e, l::WORLD_DBI_DGROUP).unwrap_or(NO_GROUP),
                fields::dword(e, l::WORLD_DB_LAST_ID).unwrap_or(0),
            )
        })
        .collect()
}

/// A save's metadata (`.das.met`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Meta {
    /// The area's name where it was saved (16800).
    pub area: String,
    /// The character's name (16807).
    pub character: String,
    /// The save's own name (16808), empty for an autosave or a quicksave.
    pub name: String,
    pub seconds_played: i32,
    pub level: i32,
    pub class: i32,
    pub gender: i32,
    pub race: i32,
    pub background: i32,
    /// The journal's story so far (16511).
    pub story: String,
    /// The modules the save was made in (16809) and their overrides (16810).
    pub modules: String,
    pub module_overrides: String,
}

impl Meta {
    /// The metadata in a `.das.met`'s bytes: an error for bytes that are no GFF4, of another type than `SVMT`, or with
    /// no struct.
    pub fn parse(bytes: &[u8]) -> Result<Self, ReadError> {
        let file = File::parse(bytes)?;
        if file.file_type() != "SVMT" {
            return Err(ReadError {
                at: 12,
                what: "a GFF4 of another type than a save's metadata (SVMT)",
            });
        }
        let root = file.root().ok_or(ReadError {
            at: 20,
            what: "a save's metadata with no struct",
        })?;
        let text = |label| fields::text(&root, label).unwrap_or_default();
        let int = |label| fields::int(&root, label).unwrap_or(0);
        Ok(Self {
            area: text(l::META_AREA),
            character: text(l::META_CHARACTER),
            name: text(l::META_NAME),
            seconds_played: int(l::META_TIME_PLAYED),
            level: int(l::META_LEVEL),
            class: int(l::META_CLASS),
            gender: int(l::META_GENDER),
            race: int(l::META_RACE),
            background: int(l::META_BACKGROUND),
            story: text(l::META_STORY),
            modules: text(l::META_MODULES),
            module_overrides: text(l::META_MODULE_OVERRIDES),
        })
    }
}
