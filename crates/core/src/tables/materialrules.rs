//! materialrules (m2da_base 159, Material Rules): one row a rule a material follows (materialtypes' `Material`), and
//! a column for each item stat the material scales.

use super::table;
use crate::world::game::Data;

table! { materialrules = 159 {
    /// What a material multiplies an item's base cost by; 1.0 where absent: `CCItem::RecalculateCost` 0x00755430 stores
    /// 1.0 before its read (0x00755433).
    cost_multiplier: Float "CostMultiplier" 0x74E8EA95, absent 1.0;
    /// What a material adds to the value an item's requirements ask; 0.0 where absent (`CCItem::GetRequirement`
    /// 0x00755270, for either requirement, 0x00755333).
    req_prop1_mod: Float "ReqProp1Mod" 0xA8DA350F, absent 0.0;
    /// The rune slots a material adds; 0 where absent: `CCItem::GetRuneSlotCount` 0x00753D90 stores 0 before its read.
    rune_count: Int "RuneCount" 0x017132EC, absent 0;
} }

/// The multiplier of an item stat a material's rule gives: the column an itemstatdefines `Label` names
/// (`CCItem::GetStatColumnHash` 0x007530A0 hashes the label lowered), at the rule's row. 1.0 where absent:
/// `CCCreatureStats::ApplyItemStats` 0x0071B3C0 stores 1.0 before its read (0x0071B555), and `ForScript_GetItemStat`
/// 0x00753CE0 counts a multiplier it does not find as 1. The column is data's, the one read here that takes a name.
pub fn stat(tables: &dyn Data, label: &str, row: i32) -> f32 {
    /// 0x0071B555: the multiplier before the read.
    const NO_MULTIPLIER: f32 = 1.0;
    tables.m2da_float(ID, label, row, "").unwrap_or(NO_MULTIPLIER)
}
