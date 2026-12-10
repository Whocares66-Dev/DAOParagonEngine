//! The default names for each origin.

use super::table;

table! { background_defaults = 1001 {
    /// CCParty::SetHero (0x00630347) keeps its current surname when the read fails.
    last_name: Int via HashedInt "LastName" 0x1873D3E9, absent by reader;
} }
