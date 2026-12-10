//! The game's data tables, each column a rule reads declared once: its table, its name, its type and what the exe's
//! read answers where the row or the column is absent.
//!
//! # What it is for the game
//!
//! In the exe every table read is one call at the point of use: `CRules::GetInt` 0x00A2CCC0, `GetFloat` 0x00A2CC80,
//! `GetString` 0x00A2CC40 and `GetBool` 0x00A2CD00 take the table's id, the row's id, the column's hash and an
//! out-parameter, find the table (`GdaStore::FindTable` 0x004DF580) and call the table's getter (slots +0x28, +0x24,
//! +0x20, +0x2C), which finds the row and the column (`C2DASource::FindRowAndColumn` 0x004EBBF0) and reads the cell at
//! the getter's type (`M2DA::GetIntByIndices` 0x004EC420 `ReadDwordById`, `GetFloatByIndices` 0x004EC370
//! `ReadFloatById`, `GetBoolByIndices` 0x004EC4D0 `ReadByteById(..) != 0`). The column's name never appears in the exe:
//! the hash is a constant pushed at the call (`GetAnimState` 0x005CA710 pushes 0xE991BD51), the CRC-32 of the name
//! lowered, two bytes a character (`Crc32Wide` 0x004CA9A0; `CCItem::GetStatColumnHash` 0x007530A0 lowers a Label before
//! hashing it).
//!
//! The getter answers true or false and writes the out-parameter only on true. A missing table, row id, column hash, or
//! a row whose struct has fewer fields than the column's index all answer false and leave the out-parameter as the
//! caller set it (0x004EC420: `columnIndex < GetFieldCount()`). So what a read gives where the cell is absent is
//! decided by the reader in the exe, in one of two ways:
//! - **the value it stored first**: `CItem::GetInventorySize` 0x00A66570 stores -1 in both outs and calls `GetInt`
//!   twice ignoring the answer; `CCItem::RecalculateCost` 0x00755430 stores 1 and 1.0 before reading `Material` and
//!   `CostMultiplier`;
//! - **a branch on the answer**: `GdaTables::GetAnimState` 0x005CA710 returns -1 where `GetInt` answers false.
//!
//! Two exe readers of one column can differ, and do: materialtypes' `Material` is 1 in `RecalculateCost` (0x00755443)
//! and 0 in `CCItem::GetMaterialTypeMaterial` 0x00753C90. So the absent answer belongs to the exe's read; it is a
//! property of the column only where every reader of it agrees, which is the common case.
//!
//! # The one design
//!
//! **A module a table, a line a column, in one `table!` block.** The module is named as the game's file is
//! ([`bitm_base`], [`materialtypes`]), so a reader who knows the GDA finds it. The block gives the table's m2da_base id
//! once, and a line a column the rules read: the getter's name (the column's own, in snake case), the column's type as
//! the exe's getter reads it, its name as the files spell it, the hash the exe pushes where an exe read is the
//! evidence, and what the read answers where the cell is absent. The line's doc is the requirement sentence and its
//! evidence. A column whose name is a Rust keyword takes a trailing underscore: bitm_base's `Type` is `type_`.
//!
//! ```ignore
//! table! { bitm_base = 6 {
//!     /// Where the row or the column is absent, `inv_slot_width` shall answer -1: `CItem::GetInventorySize` 0x00A66570
//!     /// stores -1 before its read (0x00A66579).
//!     inv_slot_width: Int "InvSlotWidth" 0xABC4B477, absent -1;
//!     armour_penetration: Float "ArmourPenetration" 0x16731BCD, absent 0.0, not shipped;
//! } }
//! ```
//!
//! A line expands to:
//! - the getter, `pub fn inv_slot_width(tables: &dyn Data, row: i32) -> i32` (`-> Option<i32>` for `absent by reader`),
//!   which a rule calls by its path: `bitm_base::inv_slot_width(tables, base_item)`;
//! - a [`Column`] in the module's `COLUMNS`, which the install test and the absent test read; [`ALL`] lists every
//!   module's;
//! - where a hash is given, a compile-time assertion that [`column_hash`] of the name is that hash: a name that is not
//!   the exe's does not compile.
//!
//! The block also gives the table's `ID` (no bare table number outside this module). A module's own functions, written
//! by hand beside the block, cover what a line cannot: a loop over the rows (`ids`), a column named by another table's
//! data ([`itemstats::stat`]), numbered columns the exe picks by a number ([`ts_material::material`]), a table chosen
//! by data ([`item_variations`]).
//!
//! The types are the exe's four getters: [`Kind::Int`] an `i32` (`GetInt` over an `s32` column), [`Kind::Float`] an
//! `f32` (`GetFloat` over an `f32` column), [`Kind::Bool`] a `bool` (`GetBool` over a `u8` column, true where the byte
//! is not 0, 0x004EC4D0), [`Kind::Text`] a `String` (`GetString` over a `string` column). A column the exe reads with
//! another getter than its file's type is read in the exe before it is declared (#169).
//! `Bool via Float` keeps a port's float lookup and tests it for nonzero. `Int via HashedInt` keeps an integer
//! lookup by hash. The install test checks the declared storage type in both cases.
//!
//! **What a read answers where the cell is absent: the exe's, stated once.** A line says one of:
//! - `absent V`: every exe reader of the column holds V where its getter answers false, by the value it stored first or
//!   by its branch's return. The getter answers V, and the rule has no `unwrap_or`.
//! - `absent by reader`: the exe's readers differ, or a reader branches to do something other than take a value. The
//!   getter answers an `Option`, and the only `unwrap_or`, `let Some(..) else` or `?` on it is in the port of that exe
//!   function, with its address. The column's doc lists the exe's readers and what each holds.
//! - `not shipped` beside the absent value: the exe reads a column that the shipped table lacks. The getter still reads
//!   it (a mod may add it); the install test asserts the column is missing, so it is known and not a misspelling.
//!
//! **The scripts' own reads.** `GetM2DAInt`, `GetM2DAFloat`, `GetM2DAString`, `GetHashedM2DAInt`, `GetM2DARows`,
//! `GetM2DARowIdFromRowIndex` and `GetM2DAColumns` read a column a script names at run time. They go through
//! [`by_script`], the only module that takes a column from outside a declaration.
//!
//! **The trait under it.** The getters read through the [`Data`] trait's by-name readers by default, so every fixture
//! that answers today answers the same. A declaration can use `via file` to read an individual file, `via hash` /
//! `via HashedInt` for a hashed lookup, or `via Float` for a float-stored boolean.

use crate::world::game::Data;

/// `globals.gda`'s `Value` column, passed to `CRules::GetGlobalFloat` (e.g. at 0x00755E5B).
pub const GLOBAL_VALUE_COLUMN: i32 = 0x3FC1_3DE1;
const _: () = assert!(column_hash("Value") == GLOBAL_VALUE_COLUMN as u32);

pub mod abi_base;
pub mod achievements;
pub mod ambient_anim_patterns;
pub mod anim_base;
pub mod apr_base;
pub mod areadata;
pub mod background_defaults;
pub mod bitm_base;
pub mod by_script;
pub mod cla_data;
pub mod commands;
pub mod commandtypes;
pub mod crafting_recipe_types;
pub mod crafting_recipes;
pub mod deathhints;
pub mod effects;
pub mod engineevents;
pub mod equipmentlayout;
pub mod exptable;
pub mod globals;
pub mod guitypes;
pub mod heroicpartystats;
pub mod heroicstats;
pub mod item_variations;
pub mod itemprps;
pub mod itemstatdefines;
pub mod itemstats;
pub mod jobboardplots;
pub mod jobboards;
pub mod loadhints;
pub mod look_at;
pub mod materialrules;
pub mod materialtypes;
pub mod meleering1;
pub mod meleering2;
pub mod meleering3;
pub mod meleering4;
pub mod meleering5;
pub mod meleering6;
pub mod meleering7;
pub mod meleering8;
pub mod meleering9;
pub mod nosynccombatanims;
pub mod passive_abilities;
pub mod persistent;
pub mod placeable_interactions;
pub mod placeable_types;
pub mod plotactiondefines;
pub mod plottypes;
pub mod post_game_save;
pub mod prj_base;
pub mod properties;
pub mod ranges;
pub mod sound_events;
pub mod sound_geometry_mat_types;
pub mod sound_item_materials;
pub mod sound_movement_scuffing;
pub mod spellconjuringspeeds;
pub mod survival;
pub mod syncabilityanimations;
pub mod synccreatureanimations;
pub mod syncdeathanimations;
pub mod synclargecreatures1;
pub mod synclargecreatures2;
pub mod synclargecreatures3;
pub mod synclargecreatures4;
pub mod synclargecreatures5;
pub mod syncplaceableanimations;
pub mod tacticsbaseconditions;
pub mod tacticsconditions;
pub mod tacticstargettypes;
pub mod ts_material;
pub mod unsyncdeathanimations;
pub mod vfx_base;

pub use anim_base::ID as TABLE_ANIMATIONS;
pub use bitm_base::ID as TABLE_ITEMS;
pub use effects::ID as TABLE_EFFECTS;
pub use heroicpartystats::ID as TABLE_HEROIC_PARTY;
pub use heroicstats::ID as TABLE_HEROIC;
pub use properties::ID as TABLE_PROPERTIES;
pub use ranges::ID as TABLE_RANGES;

/// Every declared column, a table's at a time.
pub const ALL: &[&[Column]] = &[
    abi_base::COLUMNS,
    achievements::COLUMNS,
    ambient_anim_patterns::COLUMNS,
    anim_base::COLUMNS,
    apr_base::COLUMNS,
    areadata::COLUMNS,
    background_defaults::COLUMNS,
    bitm_base::COLUMNS,
    cla_data::COLUMNS,
    commands::COLUMNS,
    commandtypes::COLUMNS,
    crafting_recipe_types::COLUMNS,
    crafting_recipes::COLUMNS,
    deathhints::COLUMNS,
    effects::COLUMNS,
    engineevents::COLUMNS,
    equipmentlayout::COLUMNS,
    exptable::COLUMNS,
    globals::COLUMNS,
    guitypes::COLUMNS,
    heroicpartystats::COLUMNS,
    heroicstats::COLUMNS,
    item_variations::COLUMNS,
    itemprps::COLUMNS,
    itemstatdefines::COLUMNS,
    itemstats::COLUMNS,
    jobboardplots::COLUMNS,
    jobboards::COLUMNS,
    loadhints::COLUMNS,
    look_at::COLUMNS,
    materialrules::COLUMNS,
    materialtypes::COLUMNS,
    meleering1::COLUMNS,
    meleering2::COLUMNS,
    meleering3::COLUMNS,
    meleering4::COLUMNS,
    meleering5::COLUMNS,
    meleering6::COLUMNS,
    meleering7::COLUMNS,
    meleering8::COLUMNS,
    meleering9::COLUMNS,
    nosynccombatanims::COLUMNS,
    passive_abilities::COLUMNS,
    persistent::COLUMNS,
    placeable_interactions::COLUMNS,
    placeable_types::COLUMNS,
    plotactiondefines::COLUMNS,
    plottypes::COLUMNS,
    post_game_save::COLUMNS,
    prj_base::COLUMNS,
    properties::COLUMNS,
    ranges::COLUMNS,
    sound_geometry_mat_types::COLUMNS,
    sound_item_materials::COLUMNS,
    sound_movement_scuffing::COLUMNS,
    spellconjuringspeeds::COLUMNS,
    survival::COLUMNS,
    syncabilityanimations::COLUMNS,
    synccreatureanimations::COLUMNS,
    syncdeathanimations::COLUMNS,
    synclargecreatures1::COLUMNS,
    synclargecreatures2::COLUMNS,
    synclargecreatures3::COLUMNS,
    synclargecreatures4::COLUMNS,
    synclargecreatures5::COLUMNS,
    syncplaceableanimations::COLUMNS,
    tacticsbaseconditions::COLUMNS,
    tacticsconditions::COLUMNS,
    tacticstargettypes::COLUMNS,
    ts_material::COLUMNS,
    unsyncdeathanimations::COLUMNS,
    vfx_base::COLUMNS,
];

/// The clip columns of an interaction's table (syncplaceableanimations, synccreatureanimations), as
/// `CSSubActionHandler::GetInteractionAnimation` 0x007A4BC0 reads the one it is handed: the Enter, pose and Exit
/// phases' animation for the side that began the interaction and for the other (the Sync columns).
pub struct Interaction {
    /// The table's m2da_base id.
    pub table: i32,
    pub enter: fn(&dyn Data, i32) -> i32,
    pub enter_sync: fn(&dyn Data, i32) -> i32,
    /// Poses 1 to 3, the side that began it.
    pub poses: [fn(&dyn Data, i32) -> i32; 3],
    /// Poses 1 to 3, the other side.
    pub pose_syncs: [fn(&dyn Data, i32) -> i32; 3],
    pub exit: fn(&dyn Data, i32) -> i32,
    pub exit_sync: fn(&dyn Data, i32) -> i32,
}

impl Interaction {
    /// The pose phase's animation of pose `n` for a side (`sync` the side that did not begin it): the declared column
    /// of poses 1 to 3, and for any other `n` the column the exe formats (`pose%s%d` at 0x007A4CC2, with no range
    /// check, so a mod's table may carry it); 0 where absent (the out value set 0 at 0x007A4BFC).
    pub fn pose(&self, tables: &dyn Data, sync: bool, n: i32, row: i32) -> i32 {
        let declared = if sync { &self.pose_syncs } else { &self.poses };
        if let Some(column) = n
            .checked_sub(1)
            .and_then(|i| usize::try_from(i).ok())
            .and_then(|i| declared.get(i))
        {
            column(tables, row)
        } else {
            let column = format!("Pose{}{n}", if sync { "Sync" } else { "" });
            tables.m2da_int(self.table, &column, row, "").unwrap_or(0)
        }
    }
}

/// A column's type, as the exe's getter of it reads the cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `CRules::GetInt` 0x00A2CCC0 over an `s32` column.
    Int,
    /// `CRules::GetFloat` 0x00A2CC80 over an `f32` column.
    Float,
    /// `CRules::GetBool` 0x00A2CD00 over a `u8` column, true where the byte is not 0 (0x004EC4D0).
    Bool,
    /// `CRules::GetString` 0x00A2CC40 over a `string` column.
    Text,
}

/// What a column's getter answers where the row or the column is absent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Absent {
    Int(i32),
    Float(f32),
    Bool(bool),
    Text(&'static str),
    /// The exe's readers hold different values, or branch: the getter answers none, and each reader's port says its
    /// own.
    ByReader,
}

/// A cell as a column's getter answers it ([`Column::read`]); [`Cell::None`] is an `absent by reader` getter's none.
#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Int(i32),
    Float(f32),
    Bool(bool),
    Text(String),
    None,
}

impl From<i32> for Cell {
    fn from(v: i32) -> Self {
        Self::Int(v)
    }
}

impl From<f32> for Cell {
    fn from(v: f32) -> Self {
        Self::Float(v)
    }
}

impl From<bool> for Cell {
    fn from(v: bool) -> Self {
        Self::Bool(v)
    }
}

impl From<String> for Cell {
    fn from(v: String) -> Self {
        Self::Text(v)
    }
}

impl<T: Into<Self>> From<Option<T>> for Cell {
    fn from(v: Option<T>) -> Self {
        v.map_or(Self::None, Into::into)
    }
}

/// One declared column.
#[derive(Clone, Copy, Debug)]
pub struct Column {
    /// The table's base file, as its module is named: `bitm_base`.
    pub file: &'static str,
    /// The table's m2da_base id; none for a family of tables a rule chooses by data ([`item_variations`]).
    pub table: Option<i32>,
    /// The column's name as the files spell it.
    pub name: &'static str,
    /// [`column_hash`] of the name: what the exe's getter is given.
    pub hash: u32,
    pub kind: Kind,
    pub absent: Absent,
    /// False for a column the exe reads that the shipped table lacks.
    pub shipped: bool,
    /// The getter, at a table (where [`Column::table`] is none) and a row.
    pub read: fn(&dyn Data, i32, i32) -> Cell,
}

/// `Crc32Wide` (0x004CA9A0) of a column's name lowered, as the exe hashes a column: each ASCII character lowered and
/// widened to two bytes, low first (`CCItem::GetStatColumnHash` 0x007530A0 lowers a Label before hashing it, and the
/// scripts' `GetM2DA*` lower the column they pop). The names of the game's tables are ASCII; any other byte fails the
/// build where it is asked at compile time.
pub const fn column_hash(name: &str) -> u32 {
    let bytes = name.as_bytes();
    let mut crc = crate::world::pool::CRC_START;
    let mut i = 0;
    while i < bytes.len() {
        assert!(bytes[i].is_ascii(), "a column's name is ASCII");
        // The character's low byte, then its high byte (0 for ASCII).
        let mut unit = [bytes[i].to_ascii_lowercase(), 0];
        let mut b = 0;
        while b < unit.len() {
            crc ^= unit[b] as u32;
            let mut bit = 0;
            while bit < 8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ crate::world::pool::CRC_POLYNOMIAL
                } else {
                    crc >> 1
                };
                bit += 1;
            }
            unit[b] = 0;
            b += 1;
        }
        i += 1;
    }
    !crc
}

/// A combat animation worksheet's row count. A missing table has no rows.
pub(crate) fn combat_anim_row_count(data: &dyn Data, table: i32) -> i32 {
    data.m2da_rows(table, "").unwrap_or(0)
}

/// A table's row ids in index order (`m2da_rows`, then `m2da_row_id` of each index), as the exe's loops over a table's
/// rows walk them (slot +0x14 the count, then a row by index); none where there is no such table.
fn row_ids(tables: &dyn Data, table: i32) -> Option<Vec<i32>> {
    let count = tables.m2da_rows(table, "")?;
    Some((0..count).filter_map(|i| tables.m2da_row_id(table, i, "")).collect())
}

/// The heroic lists walk from row index 1 (0x007B9EA9 and 0x007BA0C3) and reuse the last id on a failed read.
fn heroic_stat_ids(tables: &dyn Data, table: i32) -> impl Iterator<Item = i32> + '_ {
    (1..tables.m2da_rows(table, "").unwrap_or(0)).scan(0, move |id, index| {
        *id = tables.m2da_row_id(table, index, "").unwrap_or(*id);
        Some(*id)
    })
}

/// A table's row ids in index order (`m2da_rows`, then `m2da_row_id` of each index, falling back to the index itself
/// where `m2da_row_id` answers none); empty where there is no such table.
fn row_ids_or_index(tables: &dyn Data, table: i32) -> Vec<i32> {
    let count = tables.m2da_rows(table, "").unwrap_or(0);
    (0..count)
        .map(|i| tables.m2da_row_id(table, i, "").unwrap_or(i))
        .collect()
}

/// Whether a table is there, as `GdaStore::FindTable` 0x004DF580 finds one by its id.
fn present(tables: &dyn Data, table: i32) -> bool {
    tables.m2da_rows(table, "").is_some()
}

/// A table's block: its `ID`, a getter a column, and `COLUMNS` (the module's doc says how a line reads).
macro_rules! table {
    ($file:ident = $id:literal { $($body:tt)* }) => {
        /// The table's m2da_base id.
        pub const ID: i32 = $id;
        $crate::tables::table!(@columns $file [] $($body)*);
    };
    (@columns $file:ident [$($done:tt)*]) => {
        /// Every column of the table a rule reads.
        pub const COLUMNS: &[$crate::tables::Column] = &[$($done)*];
    };
    (@columns $file:ident [$($done:tt)*]
        $(#[$doc:meta])* $getter:ident : $kind:ident $(via $reader:ident)? $name:literal $($hash:literal)? $(via $source:ident)?, absent by reader
        $(, not $shipped:ident)?; $($rest:tt)*) => {
        $(#[$doc])*
        pub fn $getter(tables: &dyn $crate::world::game::Data, row: i32) -> Option<$crate::tables::table!(@type $kind)> {
            $crate::tables::table!(@read $kind tables, $name, row, $file $(, $reader)? $(, $source)?)
        }
        $(const _: () = assert!($crate::tables::column_hash($name) == $hash);)?
        $crate::tables::table!(@columns $file [$($done)* $crate::tables::Column {
            file: stringify!($file),
            table: Some(ID),
            name: $name,
            hash: $crate::tables::column_hash($name),
            kind: $crate::tables::Kind::$kind,
            absent: $crate::tables::Absent::ByReader,
            shipped: $crate::tables::table!(@shipped $($shipped)?),
            read: |tables, _, row| $crate::tables::Cell::from($getter(tables, row)),
        },] $($rest)*);
    };
    (@columns $file:ident [$($done:tt)*]
        $(#[$doc:meta])* $getter:ident : $kind:ident $(via $reader:ident)? $name:literal $($hash:literal)? $(via $source:ident)?, absent $absent:expr
        $(, not $shipped:ident)?; $($rest:tt)*) => {
        $(#[$doc])*
        pub fn $getter(tables: &dyn $crate::world::game::Data, row: i32) -> $crate::tables::table!(@type $kind) {
            $crate::tables::table!(@or $kind $crate::tables::table!(@read $kind tables, $name, row, $file $(, $reader)? $(, $source)?), $absent)
        }
        $(const _: () = assert!($crate::tables::column_hash($name) == $hash);)?
        $crate::tables::table!(@columns $file [$($done)* $crate::tables::Column {
            file: stringify!($file),
            table: Some(ID),
            name: $name,
            hash: $crate::tables::column_hash($name),
            kind: $crate::tables::Kind::$kind,
            absent: $crate::tables::Absent::$kind($absent),
            shipped: $crate::tables::table!(@shipped $($shipped)?),
            read: |tables, _, row| $crate::tables::Cell::from($getter(tables, row)),
        },] $($rest)*);
    };
    (@type Int) => { i32 };
    (@type Float) => { f32 };
    (@type Bool) => { bool };
    (@type Text) => { String };
    (@read Int $tables:ident, $name:literal, $row:ident, $file:ident) => { $tables.m2da_int(ID, $name, $row, "") };
    (@read Float $tables:ident, $name:literal, $row:ident, $file:ident) => { $tables.m2da_float(ID, $name, $row, "") };
    (@read Bool $tables:ident, $name:literal, $row:ident, $file:ident) => { $tables.m2da_int(ID, $name, $row, "").map(|v| v != 0) };
    (@read Text $tables:ident, $name:literal, $row:ident, $file:ident) => { $tables.m2da_string(ID, $name, $row, "") };
    (@read Int $tables:ident, $name:literal, $row:ident, $file:ident, HashedInt) => {
        $tables.m2da_int_hashed(ID, $crate::tables::column_hash($name) as i32, $row)
    };
    (@read Bool $tables:ident, $name:literal, $row:ident, $file:ident, Float) => {
        $tables.m2da_float(ID, $name, $row, "").map(|v| v != 0.0)
    };
    (@read Int $tables:ident, $name:literal, $row:ident, $file:ident, file) => {
        $tables.m2da_int(-1, $name, $row, stringify!($file))
    };
    (@read Text $tables:ident, $name:literal, $row:ident, $file:ident, file) => {
        $tables.m2da_string(-1, $name, $row, stringify!($file))
    };
    (@read Bool $tables:ident, $name:literal, $row:ident, $file:ident, file) => {
        $tables.m2da_int(-1, $name, $row, stringify!($file)).map(|v| v != 0)
    };
    (@read Int $tables:ident, $name:literal, $row:ident, $file:ident, hash) => {
        $tables.m2da_int_hashed(ID, $crate::tables::column_hash($name) as i32, $row)
    };
    (@read Text $tables:ident, $name:literal, $row:ident, $file:ident, hash) => {
        $tables.m2da_string_hashed(ID, $crate::tables::column_hash($name) as i32, $row)
    };
    (@or Text $read:expr, $absent:expr) => { $read.unwrap_or_else(|| String::from($absent)) };
    (@or $kind:ident $read:expr, $absent:expr) => { $read.unwrap_or($absent) };
    (@shipped) => { true };
    (@shipped shipped) => { false };
}
pub(crate) use table;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Tables;

    /// `column_hash` is `Crc32Wide` (0x004CA9A0) of the name lowered and widened, the exe's own hashing.
    #[test]
    fn column_hash_is_crc_32_wide_of_the_name_lowered() {
        for name in [
            "InvSlotWidth",
            "Material",
            "ID",
            "Variation_Worksheet",
            "ReqProp1Mod",
            "",
        ] {
            let wide: Vec<u16> = name.to_ascii_lowercase().encode_utf16().collect();
            assert_eq!(column_hash(name), crate::world::pool::crc_32_wide(&wide), "{name}");
        }
    }

    /// Where the row or the column is absent, each column's getter shall answer the absent value its line declares, and
    /// an `absent by reader` getter none: over no cell at all, every declared column at once.
    #[test]
    fn every_getter_answers_its_declared_absent_where_no_cell_is() {
        for column in ALL.iter().flat_map(|columns| columns.iter()) {
            let answer = (column.read)(&Tables::NONE, column.table.unwrap_or(0), 0);
            let expected = match column.absent {
                Absent::Int(v) => Cell::Int(v),
                Absent::Float(v) => Cell::Float(v),
                Absent::Bool(v) => Cell::Bool(v),
                Absent::Text(v) => Cell::Text(v.to_owned()),
                Absent::ByReader => Cell::None,
            };
            assert_eq!(answer, expected, "{}.{}", column.file, column.name);
        }
    }
}
