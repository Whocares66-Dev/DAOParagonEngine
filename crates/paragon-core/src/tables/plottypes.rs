//! plottypes (m2da_base 108, Plot Types): one row a plot entry type (`Plots::IsCodexType` 0x0075BCB0,
//! `Plots::IsTutorialType` 0x0075BCF0, `Journal::Journal` 0x006F6350).

use super::table;
use crate::world::game::Data;

table! { plottypes = 108 {
    /// Whether plots of this entry type are codex articles (`Plots::IsCodexType` 0x0075BCB0: non-zero, false where
    /// absent; `Journal::Journal` 0x006F6350 at 0x006F6A30..0x006F6A54 requires both `IsCodex` and `GUILabel` reads to
    /// answer), so it answers none where absent.
    is_codex: Int "IsCodex" 0xEB84EE4D, absent by reader;
    /// Whether plots of this entry type are tutorial pages; 0 where absent, not a tutorial (`Plots::IsTutorialType`
    /// 0x0075BCF0).
    is_tutorial: Int "IsTutorial" 0x12E4743C, absent 0;
    /// The talk table's string id of a codex group's name (`Journal::Journal` 0x006F6350 at 0x006F6A46..0x006F6A80):
    /// a row becomes a codex group only where both `IsCodex` and `GUILabel` read (`AND BL, AL` at 0x006F6A50), so it
    /// answers none where absent.
    gui_label: Int "GUILabel" 0xA4227C06, absent by reader;
} }

/// The rows' ids in index order, defaulting to the index where `m2da_row_id` answers none; empty where there is no
/// table.
pub fn row_ids_or_index(tables: &dyn Data) -> Vec<i32> {
    super::row_ids_or_index(tables, ID)
}
