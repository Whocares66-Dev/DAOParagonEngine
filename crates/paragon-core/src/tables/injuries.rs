//! injuries (m2da_base 160): one row per creature injury with its effect type, property modifier pairs, and strings.

use super::table;
use crate::world::game::Data;

table! { injuries = 160 {
    /// Effect type applied by the injury (typically 1012, ModifyProperty); 0 where absent.
    effect: Int "Effect" 0x3BA07A8A, absent 0;
    /// First property ID modified by the injury; 0 where absent.
    effect_int1: Int "effect_int1" 0xE04C96D7, absent 0;
    /// First property modifier value; 0.0 where absent.
    effect_float1: Float "effect_float1" 0xE6A122B0, absent 0.0;
    /// Second property ID modified by the injury; 0 where absent.
    effect_int2: Int "effect_int2" 0xCB61C514, absent 0;
    /// Second property modifier value; 0.0 where absent.
    effect_float2: Float "effect_float2" 0xCD8C7173, absent 0.0;
    /// Talk-table string ID of the injury's name; 0 where absent.
    name_str_ref: Int "NameStrRef" 0x3273F70D, absent 0;
    /// Talk-table string ID of the injury's tooltip description; 0 where absent.
    tooltip_str_ref: Int "TooltipStrRef" 0xCA603B31, absent 0;
} }

/// Row IDs in table order; none where the table is absent.
pub fn ids(tables: &dyn Data) -> Option<Vec<i32>> {
    super::row_ids(tables, ID)
}
