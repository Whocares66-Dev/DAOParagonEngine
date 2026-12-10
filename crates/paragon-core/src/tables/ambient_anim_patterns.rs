//! One row an ambient animation pattern.

use super::table;

table! { ambient_anim_patterns = 170 {
    /// A missing first action provides no ambient animation.
    action0: Float "Action0" 0x52BE3C5E, absent by reader;
} }
