//! deathhints (m2da_base 205): the default screen hints.

use super::table;

table! { deathhints = 205 {
    /// The hint's talk-table reference (0x00660DC0). A missing cell leaves the current hint in place.
    str_ref: Int "StrRef" 0x406341BE via hash, absent by reader;
} }

/// The column hash both hint commands pass to the selected table.
pub const STRREF_HASH: u32 = super::column_hash("StrRef");

/// Read a hint from the table selected by either hint command, including custom tables.
pub fn str_ref_in(tables: &dyn crate::world::game::Data, table: i32, row: i32) -> Option<i32> {
    match table {
        ID => str_ref(tables, row),
        super::loadhints::ID => super::loadhints::str_ref(tables, row),
        _ => tables.m2da_int_hashed(table, STRREF_HASH as i32, row),
    }
}
