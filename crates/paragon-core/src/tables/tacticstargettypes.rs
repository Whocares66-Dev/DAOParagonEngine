//! tacticstargettypes (m2da_base 140, TacticsTargetTypes): one row a tactics target type (Self, Ally, Enemy, Hero,
//! Follower, ...), as `PartyTactics` reads it.

use super::table;
use crate::world::game::Data;

table! { tacticstargettypes = 140 {
    /// Target-type bitmask matched against `commandtypes.ValidForTarget` and `tacticsbaseconditions.ValidForTarget`;
    /// 0 where absent, matching none (`PartyTactics::ListCommands` 0x007AFED0).
    type_: Int "Type" 0x12A02374, absent 0;
    /// Whether the follower AI may use the target type; 0 where absent, not offered (`PartyTactics::ListTargets`
    /// 0x007B0A80, `Offers::follower_ai`).
    follower_ai: Int "FollowerAI" 0x2A1AF533, absent 0;
    /// Whether the target type expands once per non-hero follower (`PartyTactics::ListTargets` 0x007B0A80 skips rows
    /// where either cell fails to read: `hasActive & hasPerMember`), so it answers none where absent.
    generate_per_follower: Bool "GeneratePerFollower" 0x1F36EA4E, absent by reader;
} }

/// The rows' ids in the table's order; none where there is no such table.
pub fn ids(tables: &dyn Data) -> Option<Vec<i32>> {
    super::row_ids(tables, ID)
}
