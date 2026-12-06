//! itemstatdefines (m2da_base 109, Item Stat Defines): one row an item stat, in the order the stats are applied.

use super::table;
use crate::world::game::Data;

table! { itemstatdefines = 109 {
    /// The creature property the stat adds to; 0 where absent, a stat that adds to none
    /// (`CCCreatureStats::ApplyItemStats` 0x0071B3C0, the `JZ` at 0x0071B4D2).
    creature_prop: Int "CreatureProp" 0xD6505AA1, absent 0;
    /// The stat's name, which names its column of itemstats and materialrules; empty where absent, which names none
    /// (`ForScript_GetItemStat` 0x00753CE0, `CCCreatureStats::ApplyItemStats` 0x0071B3C0).
    label: Text "Label" 0xB49CA166, absent "";
} }

/// The stats' row ids in the table's order (`ApplyItemStats` 0x0071B3C0 walks the rows by index, its count slot +0x14
/// at 0x0071B474); none where there is no such table.
pub fn ids(tables: &dyn Data) -> Option<Vec<i32>> {
    super::row_ids(tables, ID)
}
