//! heroicstats (m2da_base 269): the character record's heroic statistics.

use super::table;
use crate::world::game::Data;

table! { heroicstats = 269 {
    /// The statistic's label in the character record (0x007B9E7B). A missing cell keeps the previous label.
    stat: Text "Stat" 0x1F872A59 via hash, absent by reader;
} }

/// The row ids in order from index 1. A missing id keeps the preceding row's id in the character record.
pub fn stat_ids(tables: &dyn Data) -> impl Iterator<Item = i32> + '_ {
    super::heroic_stat_ids(tables, ID)
}
