//! areadata (m2da_base 225, Area Data): one row an area, by its `AREA_ID`.

use super::table;

table! { areadata = 225 {
    /// The level an area's creatures' items are scaled to; -1 where absent: `ScaleEquippedItems` 0x006A88F0 stores -1 in
    /// its out before the read.
    target_level: Int "TargetLevel" 0x39E0446F, absent -1;
} }
