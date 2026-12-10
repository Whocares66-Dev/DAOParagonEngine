//! commandtypes (m2da_base 141, CommandTypes): one row a tactics command, as `PartyTactics` reads it.

use super::table;
use crate::world::game::Data;

table! { commandtypes = 141 {
    /// Whether the follower AI may use the command; 0 where absent, not offered (`PartyTactics::ListCommands`
    /// 0x007AFE80, `Offers::follower_ai`).
    follower_ai: Int "FollowerAI" 0x2A1AF533, absent 0;
    /// Bitmask of target types the command is valid for; 0 where absent, valid for none (`PartyTactics::ListCommands`
    /// 0x007AFE80).
    valid_for_target: Int "ValidForTarget" 0x77485DB5, absent 0;
    /// What the command needs to be offered (0 nothing, 2 mode, 4 ability/item). `PartyTactics::ListCommands`
    /// 0x007AFE80 skips a row whose cell does not read, while 0 is a valid command needing nothing, so it answers none
    /// where absent.
    use_type: Int "UseType" 0xACEFC4C2, absent by reader;
    /// Whether a UseType 4 command uses an item rather than an ability. `PartyTactics::ListCommands` 0x007AFE80 skips
    /// a row whose cell does not read, while 0 is a valid ability command, so it answers none where absent.
    use_item: Int "UseItem" 0x58D1DE43, absent by reader;
} }

/// Whether the table is there (`GdaStore::FindTable(141)`).
pub fn present(tables: &dyn Data) -> bool {
    super::present(tables, ID)
}

/// The rows' ids in the table's order; none where there is no such table.
pub fn ids(tables: &dyn Data) -> Option<Vec<i32>> {
    super::row_ids(tables, ID)
}
