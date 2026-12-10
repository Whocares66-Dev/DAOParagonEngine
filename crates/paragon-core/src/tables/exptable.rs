//! exptable (m2da_base 164, Experience Table): one row a level, its index from 0 the level reached.

use super::table;
use crate::world::game::Data;

table! { exptable = 164 {
    /// The experience a level needs. `CCParty::CCParty` 0x0063A3C0 stops its walk over the rows at the first that lacks
    /// it (`GetIntByRowIndex` with 0xA0F02E99, the `JZ` at 0x0063B7DD), so it answers none and the walk says where it
    /// stops.
    xp: Int "XP" 0xA0F02E99, absent by reader;
} }

/// The rows' ids in the table's order, as `CCParty::CCParty` 0x0063A3C0 walks them by index; none where there is no
/// table.
pub fn ids(tables: &dyn Data) -> Option<Vec<i32>> {
    super::row_ids(tables, ID)
}

/// Experience thresholds by row index, retaining gaps so the GUI can reuse the preceding threshold (0x007B92BE).
pub fn thresholds(tables: &dyn Data) -> impl Iterator<Item = Option<i32>> + '_ {
    const XP: i32 = super::column_hash("XP") as i32;
    (0..tables.m2da_rows(ID, "").unwrap_or(0)).map(|index| {
        let row = tables.m2da_row_id(ID, index, "")?;
        tables.m2da_int_hashed(ID, XP, row)
    })
}
