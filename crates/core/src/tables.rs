//! The numbers of the m2da tables the rules read (DAOLib dev/gda_tables.csv), once.

/// abi_base (Abilities), m2da_base's table 1.
pub(crate) const TABLE_ABILITIES: i32 = 1;
/// apr_base (the appearances), table 2 (`PUSH 0x2` before `CRules::GetString` at 0x006A0990 in `SetSoundMaterials`).
pub const TABLE_APPEARANCE: i32 = 2;
/// The global table (`CRules::GetGlobalFloat` 0x00A2CD70 reads table 0x69, 105) as `Data` answers it.
pub const TABLE_GLOBAL: i32 = 105;

/// `CRules::GetGlobalFloat(row, column_hash, default)`: the float cell of the global table, the default where the table or the
/// cell is missing.
pub fn global_float(data: Option<&dyn crate::world::game::Data>, row: i32, column_hash: i32, default: f32) -> f32 {
    data.and_then(|d| d.m2da_float_hashed(TABLE_GLOBAL, column_hash, row))
        .unwrap_or(default)
}
