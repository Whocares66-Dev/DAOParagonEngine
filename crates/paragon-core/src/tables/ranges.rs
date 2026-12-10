//! The distances used for combat and detection.

use super::table;

table! { ranges = 134 {
    /// Ability reach and survival tracking use 0.0 where absent.
    primary_range: Float "PrimaryRange" 0x45BD822C, absent 0.0;
} }
