//! plotactiondefines (m2da_base 142, Plot Action Defines): one row an army / plot action offered on the plot-action
//! bar (`ArmyControl::LoadArmyInfosFromGda` 0x006FDA30, `FindTable(0x8E)`).

use super::table;
use crate::world::game::Data;

table! { plotactiondefines = 142 {
    /// The action set this action belongs to. `ArmyControl::LoadArmyInfosFromGda` 0x006FDA30 checks that both the
    /// row's ID and ActionSet cells read (`AND BL, AL; JZ` at 0x006FDABE..0x006FDAC0) and are non-zero, so it answers
    /// none where absent.
    action_set: Int "ActionSet" 0x16A3CB96, absent by reader;
} }

/// The rows' ids in the table's order (`LoadArmyInfosFromGda` 0x006FDA30 walks by row index); none where there is no
/// such table.
pub fn ids(tables: &dyn Data) -> Option<Vec<i32>> {
    super::row_ids(tables, ID)
}
