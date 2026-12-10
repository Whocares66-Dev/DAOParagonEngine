//! tacticsconditions (m2da_base 137, TacticsConditions): one row a tactics condition, as `PartyTactics` reads it.

use super::table;
use crate::world::game::Data;

table! { tacticsconditions = 137 {
    /// The condition's base condition row in `tacticsbaseconditions`. Readers differ or branch on absence
    /// (`PartyTactics::ListConditions` 0x007AEB50 compares against `base`, including 0; `ListBaseConditions` skips
    /// missing cells; `base_of` defaults to 0), so it answers none where absent.
    condition_base: Int "ConditionBase" 0x56BB2EC7, absent by reader;
    /// Whether the follower AI may use the condition; 0 where absent, not offered (`PartyTactics::ListConditions`
    /// 0x007AEB50, `Offers::follower_ai`).
    follower_ai: Int "FollowerAI" 0x2A1AF533, absent 0;
    /// Whether the condition is shown on a Self tactics row (`tacticsconditions.gda` stores it as `u8`;
    /// `PartyTactics::ListConditions` 0x007AEB50 skips rows whose cell does not read and tests the value at
    /// 0x007AEC42..4E, see [`show_on_self_raw`]), so it answers none where absent.
    show_on_self: Bool "ShowOnSelf" 0x0A7453A1, absent by reader;
    /// Whether the condition expands once per non-hero follower (`PartyTactics::ListConditions` 0x007AEB50 skips rows
    /// whose cell does not read), so it answers none where absent.
    generate_per_follower: Bool "GeneratePerFollower" 0x1F36EA4E, absent by reader;
} }

/// The raw integer value of `ShowOnSelf` at `row`, none where absent: `PartyTactics::ListConditions` (0x007AEC42..4E)
/// compares the cell with exactly `1` on a Self row.
pub fn show_on_self_raw(tables: &dyn Data, row: i32) -> Option<i32> {
    tables.m2da_int(ID, "ShowOnSelf", row, "")
}

/// Whether the table is there (`GdaStore::FindTable(137)`).
pub fn present(tables: &dyn Data) -> bool {
    super::present(tables, ID)
}

/// The rows' ids in the table's order; none where there is no such table.
pub fn ids(tables: &dyn Data) -> Option<Vec<i32>> {
    super::row_ids(tables, ID)
}
