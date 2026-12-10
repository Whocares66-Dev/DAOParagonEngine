//! achievements (m2da_base 268, Achievements): one row an achievement, read by its id.

use super::table;
use crate::world::game::Data;

/// A record without an explicit target unlocks on its first increment.
pub(crate) const FIRST_ACHIEVEMENT_TARGET: i32 = 1;

table! { achievements = 268 {
    /// The achievement's name. `InitializeOfflineAchievements` 0x00486B80 makes no record of a row that lacks it (the
    /// read's answer tested at 0x00486E8E, the `JZ` at 0x00486E90 past the row), so it answers none and that reader's
    /// port says what it skips.
    achievement_id: Text "AchievementID" 0xBB263395, absent by reader;
    /// `InitializeOfflineAchievements` reads the target at 0x00486F92. A missing cell takes one unlock.
    unlocked_at: Int "UnlockedAt" 0xE43D219B, absent FIRST_ACHIEVEMENT_TARGET;
} }

/// The size of the achievements table, before the offline initializer applies its cap.
pub fn row_count(tables: &dyn Data) -> Option<i32> {
    tables.m2da_rows(ID, "")
}

/// IDs in the first `limit` rows, as `InitializeOfflineAchievements` 0x00486B80 reads them.
pub fn ids(tables: &dyn Data, limit: i32) -> Option<impl Iterator<Item = i32> + '_> {
    let rows = row_count(tables)?.min(limit);
    Some((0..rows).filter_map(move |index| tables.m2da_row_id(ID, index, "")))
}
