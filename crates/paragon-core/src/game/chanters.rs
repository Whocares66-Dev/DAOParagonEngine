//! The Chanter's board (ShowChantersGUI, #153): the board's quests, accepting one, clearing the board, as the journal's
//! `ChanterBoard` does them (DAOLib GUI.md:233 "The Chanter's board", lib-agent-2's reading of the GOG exe). The host's
//! screen (the full-screen GUI `Chanters`, scene 0x16) shows what is here and sends the movie's messages to these.
//!
//! - ShowChantersGUI(n) (0x00662F40) builds the board (`Journal::BuildChanterBoard`, 0x006F46A0, which clears any old
//!   board first) from `jobboards` (table 115) row n: Texture, Label, HeaderStrID. A zero HeaderStrID falls back to the
//!   literal L"?" (at 0xAEC7B4) and the Label, put together by `0x004C35F0` (0x006F4808 to 0x006F4834; GUI.md, "the
//!   header fallback": the concatenation is \[I\], inferred pending `0x004C26B0`). Then `jobboardplots` (116) is walked
//!   in table order for the rows whose BoardID is n, whose PlotRef is not in the journal's list at +0x74
//!   (`0x006EBBF0`), whose plot resolves, and whose VisibleFlag is set in it. The table is not sorted or de-duplicated.
//!   The journal's two lists: +0x58 is the plots in progress and +0x74 the completed ones, by `SetPlotFlag`'s flow
//!   (0x0075FEF6, 0x00760067, 0x007600B8; the names, PlotList and CompletedPlots, are \[I\]).
//! - Each entry: PlotName the plot's name, JournalText the journal text of its VisibleFlag, PlotResRef the row's
//!   PlotRef, Accepted whether the PlotRef is among the journal's plots in progress (+0x58,
//!   `Journal::IsInFirstPlotList` 0x006EBB70), and the row's AcceptedFlag kept to itself. The row's OfferID is read by
//!   nothing.
//! - AcceptChantersQuestMessage(index) (0x006EB850): false for an index past the entries; else Accepted is 1 and
//!   SetPlotFlag(plot, AcceptedFlag, 1) runs, which runs the plot's script with EVENT_TYPE_SET_PLOT. No other event,
//!   and the board is not rebuilt. Accepting an accepted entry is not refused (the movie disables the button).
//! - ClearChanterBoardMessage (0x006F3BC0, then 0x006F2580) frees the entries and the board.

mod board;
mod operations;

pub use board::{ChanterBoard, ChanterBoardKept, ChanterEntry};
pub use operations::{accept_chanters_quest, build_chanter_board, clear_chanter_board, show_chanters};

/// `jobboards` and `jobboardplots` (m2da_base's ids).
#[cfg(test)]
use crate::tables::jobboardplots::ID as JOB_BOARD_PLOTS;
#[cfg(test)]
use crate::tables::jobboards::ID as JOB_BOARDS;

#[cfg(test)]
mod build_tests;
#[cfg(test)]
mod tests;
