//! The item variation worksheets: one table a family of base items, the table chosen by data (bitm_base's
//! [`variation_worksheet`](crate::tables::bitm_base::variation_worksheet) names its m2da_base id), one row an item's
//! variation (+0x466).

use super::{Absent, Cell, Column, Kind, column_hash};
use crate::world::game::Data;

/// `DefaultAmmoVariation`, the hash `CCCreature::MakeAmmunition` 0x006A0750 pushes (0x006A0897).
const DEFAULT_AMMO_VARIATION: &str = "DefaultAmmoVariation";
const _: () = assert!(column_hash(DEFAULT_AMMO_VARIATION) == 0xEFCE6D44);

/// The variation made ammunition takes where the launcher's sheet has no cell: `MakeAmmunition` 0x006A0750 stores 1
/// before its read (0x006A08AA).
const NO_DEFAULT_VARIATION: i32 = 1;

/// The quiver a launcher's made ammunition shows: the launcher's sheet's `DefaultAmmoVariation` at the launcher's
/// variation; `NO_DEFAULT_VARIATION` where the sheet has no such cell.
pub fn default_ammo_variation(tables: &dyn Data, sheet: i32, row: i32) -> i32 {
    tables
        .m2da_int(sheet, DEFAULT_AMMO_VARIATION, row, "")
        .unwrap_or(NO_DEFAULT_VARIATION)
}

/// The variation's sound material, if it overrides the material of the equipped armour (0x007485D0).
pub fn sound_mat_type(tables: &dyn Data, sheet: i32, row: i32) -> Option<i32> {
    tables.m2da_int(sheet, "SoundMatType", row, "")
}

/// Whether a sheet is there (`GdaStore::FindTable`, which `MakeAmmunition` 0x006A0750 asks at 0x006A088D).
pub fn present(tables: &dyn Data, sheet: i32) -> bool {
    super::present(tables, sheet)
}

/// The columns of every sheet a rule reads.
pub const COLUMNS: &[Column] = &[
    Column {
        file: "item_variations",
        table: None,
        name: DEFAULT_AMMO_VARIATION,
        hash: column_hash(DEFAULT_AMMO_VARIATION),
        kind: Kind::Int,
        absent: Absent::Int(NO_DEFAULT_VARIATION),
        shipped: true,
        read: |tables, sheet, row| Cell::from(default_ammo_variation(tables, sheet, row)),
    },
    Column {
        file: "item_variations",
        table: None,
        name: "SoundMatType",
        hash: column_hash("SoundMatType"),
        kind: Kind::Int,
        absent: Absent::ByReader,
        shipped: true,
        read: |tables, sheet, row| Cell::from(sound_mat_type(tables, sheet, row)),
    },
];
