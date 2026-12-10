//! tacticsbaseconditions (m2da_base 139, TacticsBaseConditions): one row a tactics base condition, as `PartyTactics`
//! reads it.

use super::table;
use crate::world::game::Data;

table! { tacticsbaseconditions = 139 {
    /// Whether the follower AI may use the base condition; 0 where absent, not offered
    /// (`PartyTactics::ListBaseConditions` 0x007AF570, `Offers::follower_ai`).
    follower_ai: Int "FollowerAI" 0x2A1AF533, absent 0;
    /// Bitmask of target types the base condition is valid for; 0 where absent, valid for none
    /// (`PartyTactics::ListBaseConditions` 0x007AF570).
    valid_for_target: Int "ValidForTarget" 0x77485DB5, absent 0;
    /// Whether selecting this base condition filters offered abilities to those with a non-zero `AOE_Type`; 0 where
    /// absent, no filter (`PartyTactics::ListAbilities` 0x007AED50).
    filter_aoe: Int "FilterAOE" 0x8A2E61DF, absent 0;
} }

/// Whether the table is there (`GdaStore::FindTable(139)`).
pub fn present(tables: &dyn Data) -> bool {
    super::present(tables, ID)
}

/// The rows' ids in the table's order; none where there is no such table.
pub fn ids(tables: &dyn Data) -> Option<Vec<i32>> {
    super::row_ids(tables, ID)
}
