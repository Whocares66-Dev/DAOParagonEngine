//! The plots listed on each chanter board.

use super::table;

table! { jobboardplots = 116 {
    /// The board builder skips a row without a board ID.
    board_id: Int "BoardID" 0xE24463FF, absent by reader;
    /// The board builder skips a row without a visibility flag.
    visible_flag: Int "VisibleFlag" 0x9623699D, absent by reader;
    /// The board builder skips a row without an acceptance flag.
    accepted_flag: Int "AcceptedFlag" 0x861798A2, absent by reader;
    /// The board builder skips a row without a plot resource reference.
    plot_ref: Text "PlotRef" 0x67CF4C46, absent by reader;
} }

/// The number of plot rows, or none when the board's plot table is absent.
pub fn row_count(data: &dyn crate::world::game::Data) -> Option<i32> {
    data.m2da_rows(ID, "")
}

/// The row ID at this index, with the board builder's fallback of row 0.
pub fn row_id(data: &dyn crate::world::game::Data, index: i32) -> i32 {
    data.m2da_row_id(ID, index, "").unwrap_or(0)
}
