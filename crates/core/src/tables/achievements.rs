//! achievements (m2da_base 268, Achievements): one row an achievement, read by its id.

use super::table;

table! { achievements = 268 {
    /// The achievement's name. `InitializeOfflineAchievements` 0x00486B80 makes no record of a row that lacks it (the
    /// read's answer tested at 0x00486E8E, the `JZ` at 0x00486E90 past the row), so it answers none and that reader's
    /// port says what it skips.
    achievement_id: Text "AchievementID" 0xBB263395, absent by reader;
} }
