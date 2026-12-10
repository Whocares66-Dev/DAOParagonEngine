//! jobboardplots (m2da_base 116, JobBoardPlots): one row a Chanter's board quest (`PlotManager::SetPlotFlag`
//! 0x0075FCD1, `Journal::BuildChanterBoard` 0x006F46A0).

use super::table;
use crate::world::game::Data;

table! { jobboardplots = 116 {
    /// The board builder skips a row without a board ID.
    board_id: Int "BoardID" 0xE24463FF, absent by reader;
    /// The plot flag that makes the quest visible on its board. Readers branch on absence (`SetPlotFlag` 0x0075FD41
    /// compares against the flag being set, including flag 0; `BuildChanterBoard` skips rows missing it), so it answers
    /// none where absent.
    visible_flag: Int "VisibleFlag" 0x9623699D, absent by reader;
    /// The board builder skips a row without an acceptance flag.
    accepted_flag: Int "AcceptedFlag" 0x861798A2, absent by reader;
    /// The quest plot's resref. Readers branch on absence (`SetPlotFlag` 0x0075FCD1 compares exact resref;
    /// `BuildChanterBoard` skips rows missing it), so it answers none where absent.
    plot_ref: Text "PlotRef" 0x67CF4C46, absent by reader;
} }

/// The number of plot rows, or none when the board's plot table is absent.
pub fn row_count(data: &dyn Data) -> Option<i32> {
    data.m2da_rows(ID, "")
}

/// The row ID at this index, with the board builder's fallback of row 0.
pub fn row_id(data: &dyn Data, index: i32) -> i32 {
    data.m2da_row_id(ID, index, "").unwrap_or(0)
}

/// The rows' ids in index order, defaulting to the index where `m2da_row_id` answers none; empty where there is no
/// table.
pub fn row_ids_or_index(tables: &dyn Data) -> Vec<i32> {
    super::row_ids_or_index(tables, ID)
}
