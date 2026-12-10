//! The range and detection settings for each survival rank.

use super::table;

table! { survival = 112 {
    /// Survival tracking requires a range row.
    range: Int "Range" 0x81F2A384, absent by reader;
    /// Survival tracking requires a detection level.
    detect_level: Int "DetectLevel" 0xAFE43727, absent by reader;
    /// Survival tracking leaves stealth disabled where absent.
    stealth: Bool "Stealth" 0x7D392386, absent false;
} }
