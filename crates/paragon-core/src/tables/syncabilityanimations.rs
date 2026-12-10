//! The placement settings for synchronized ability animations.

use super::table;
use crate::world::game::Data;

table! { syncabilityanimations = 101 {
    /// GetSyncPlacement (0x005CA7B0) needs a percentage to place a pair.
    percentage: Float "Percentage" 0x414A699C, absent by reader;
    /// The placement path starts at 0.0, while the sync pair's reach lookup needs a distance.
    distance: Float "Distance" 0x909085DA, absent by reader;
    /// GetSyncPlacement (0x005CA7B0) keeps the caller's zero attack angle where absent.
    angle_atk: Float "AngleATK" 0x92321B14, absent 0.0;
    /// GetSyncPlacement (0x005CA7B0) keeps the caller's zero target angle where absent.
    angle_targ: Float "AngleTarg" 0x85FFD766, absent 0.0;
    /// SetDwarfOffsetFromTable (0x007C160E) uses 0.0 where absent.
    dwarf_offset: Float "DwarfOffset" 0xE639A8C5, absent 0.0;
} }

/// The columns used by GetSyncPlacement (0x005CA7B0), from the worksheet supplied by the request.
pub(crate) struct PlacementRow {
    pub percentage: f32,
    pub angle_atk: f32,
    pub angle_targ: f32,
    pub distance: f32,
}

/// Reads a placement request's worksheet. Mods and scripts can supply their own table ID.
pub(crate) fn placement(data: &dyn Data, table: i32, row: i32) -> Option<PlacementRow> {
    let percentage = data.m2da_float(table, "Percentage", row, "").filter(|&v| v > 0.0)?;
    Some(PlacementRow {
        percentage,
        angle_atk: data.m2da_float(table, "AngleATK", row, "").unwrap_or(0.0),
        angle_targ: data.m2da_float(table, "AngleTarg", row, "").unwrap_or(0.0),
        distance: data.m2da_float(table, "Distance", row, "").unwrap_or(0.0),
    })
}

/// SetDwarfOffsetFromTable (0x007C160E) reads the requested sheet and uses 0.0 where absent.
pub(crate) fn dwarf_offset_for(data: &dyn Data, table: i32, row: i32) -> f32 {
    data.m2da_float(table, DWARF_OFFSET, row, "").unwrap_or(0.0)
}

pub const DWARF_OFFSET: &str = "DwarfOffset";
