//! The loop count for each spell conjuring speed.

use super::table;

table! { spellconjuringspeeds = 135 {
    /// A missing speed row contributes no conjure loops.
    speed: Int "Speed" 0x07F4F006, absent 0;
} }
