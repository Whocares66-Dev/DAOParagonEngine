//! itemstats (m2da_base 110, Item Stats): one row a base item, a column for each item stat, named by itemstatdefines'
//! `Label`.

use super::table;
use crate::world::game::Data;

table! { itemstats = 110 {} }

/// A base item's stat: the column an itemstatdefines `Label` names (`CCItem::GetStatColumnHash` 0x007530A0 hashes the
/// label lowered), at the base item's row. 0.0 where absent (`ForScript_GetItemStat` 0x00753CE0,
/// `CCCreatureStats::ApplyItemStats` 0x0071B3C0). The column is data's, the one read here that takes a name; the install
/// test checks that every `Label` names an `f32` column.
pub fn stat(tables: &dyn Data, label: &str, row: i32) -> f32 {
    tables.m2da_float(ID, label, row, "").unwrap_or(0.0)
}
