//! The Chanter's board (ShowChantersGUI, #153): the board's quests, accepting one, clearing the board, as the journal's
//! `ChanterBoard` does them (DAOLib GUI.md:233 "The Chanter's board", lib-agent-2's reading of the GOG exe). The host's
//! screen (the full-screen GUI `Chanters`, scene 0x16) shows what is here and sends the movie's messages to these.
//!
//! - ShowChantersGUI(n) (0x00662F40) builds the board (`Journal::BuildChanterBoard`, 0x006F46A0, which clears any old board
//!   first) from `jobboards` (table 115) row n: Texture, Label, HeaderStrID. A zero HeaderStrID falls back to the
//!   literal L"?" (at 0xAEC7B4) and the Label, put together by `0x004C35F0` (0x006F4808 to 0x006F4834; GUI.md, "the header
//!   fallback": the concatenation is [I], `0x004C26B0` not read). Then `jobboardplots` (116) is walked in table order for the rows
//!   whose BoardID is n, whose PlotRef is not in the journal's list at +0x74 (`0x006EBBF0`), whose plot resolves, and whose
//!   VisibleFlag is set in it. The table is not sorted or de-duplicated. The journal's two lists: +0x58 is the plots in
//!   progress and +0x74 the completed ones, by `SetPlotFlag`'s flow (0x0075FEF6, 0x00760067, 0x007600B8; the names, PlotList and
//!   CompletedPlots, are [I]).
//! - Each entry: PlotName the plot's name, JournalText the journal text of its VisibleFlag, PlotResRef the row's PlotRef,
//!   Accepted whether the PlotRef is among the journal's plots in progress (+0x58, `Journal::IsInFirstPlotList` 0x006EBB70), and the row's AcceptedFlag kept
//!   to itself. The row's OfferID is read by nothing.
//! - AcceptChantersQuestMessage(index) (0x006EB850): false for an index past the entries; else Accepted is 1 and
//!   SetPlotFlag(plot, AcceptedFlag, 1) runs, which runs the plot's script with EVENT_TYPE_SET_PLOT. No other event, and
//!   the board is not rebuilt. Accepting an accepted entry is not refused (the movie disables the button).
//! - ClearChanterBoardMessage (0x006F3BC0, then 0x006F2580) frees the entries and the board.

use crate::vm::functions::Functions;
use crate::vm::value::OBJECT_INVALID;

/// `jobboards` and `jobboardplots` (m2da_base's ids).
const JOB_BOARDS: i32 = 115;
pub(crate) const JOB_BOARD_PLOTS: i32 = 116;

/// One quest of the board, as the movie reads it (`Journal.ChanterBoard.ChanterEntries.<i>.*`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChanterEntry {
    pub plot_name: String,
    pub journal_text: String,
    pub plot_res_ref: String,
    pub accepted: bool,
    /// The plot flag Accept sets (not shown to the movie).
    pub accepted_flag: i32,
}

/// The board ShowChantersGUI built (`Journal.ChanterBoard`): its header text and its quests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChanterBoard {
    pub id: i32,
    pub header: String,
    pub label: String,
    pub texture: String,
    pub entries: Vec<ChanterEntry>,
}

impl Functions<'_> {
    pub(crate) fn text_of(&self, strref: u32) -> String {
        if strref == u32::MAX {
            return String::new();
        }
        self.data.and_then(|d| d.string(strref as i32)).unwrap_or_default()
    }

    /// The board `id`, built from the tables and the plots (each entry as `ChanterBoard::AddEntry` 0x006F3370 makes it: the
    /// plot's visible flag set, its name, the flag's journal text, the plot reference and the accepted flag); none if the board's row or the plots table is missing (the
    /// movie then shows no quests: the board is empty).
    pub fn build_chanter_board(&mut self, id: i32) -> ChanterBoard {
        let mut board = ChanterBoard {
            id,
            ..ChanterBoard::default()
        };
        let Some(data) = self.data else { return board };
        let (Some(label), Some(texture), Some(header)) = (
            data.m2da_string(JOB_BOARDS, "Label", id, ""),
            data.m2da_string(JOB_BOARDS, "Texture", id, ""),
            data.m2da_int(JOB_BOARDS, "HeaderStrID", id, ""),
        ) else {
            return board;
        };
        // A zero HeaderStrID: L"?" and the Label (0x004C35F0 at 0x006F4808; the concatenation is [I]).
        board.header = if header != 0 {
            data.string(header).unwrap_or_default()
        } else {
            format!("?{label}")
        };
        board.label = label;
        board.texture = texture;
        let rows = data.m2da_rows(JOB_BOARD_PLOTS, "").unwrap_or(0);
        for index in 0..rows {
            let row = data.m2da_row_id(JOB_BOARD_PLOTS, index, "").unwrap_or(index);
            if data.m2da_int(JOB_BOARD_PLOTS, "BoardID", row, "") != Some(id) {
                continue;
            }
            let (Some(visible), Some(accepted_flag), Some(plot_ref)) = (
                data.m2da_int(JOB_BOARD_PLOTS, "VisibleFlag", row, ""),
                data.m2da_int(JOB_BOARD_PLOTS, "AcceptedFlag", row, ""),
                data.m2da_string(JOB_BOARD_PLOTS, "PlotRef", row, ""),
            ) else {
                continue;
            };
            // `Journal::IsInPlotList` (0x006EBB70, its compare at 0x006EBBD3): `std::operator==` (0x004C0DE0), exact.
            let named = |list: &[crate::world::JournalEntry]| list.iter().any(|e| e.resref == plot_ref);
            // `Journal::IsInCompletedPlots` (0x006EBBF0, its compare at 0x006EBC4C): `std::operator==`, exact.
            if self.world.journal.completed.iter().any(|e| e.resref == plot_ref) {
                continue;
            }
            let Some(plot) = self.plot(&plot_ref) else { continue };
            if !self.plot_flag(&plot_ref, visible, OBJECT_INVALID, false) {
                continue;
            }
            // `ChanterBoard::AddEntry` (0x006F3370): the entry of a plot whose visible flag is set, its name, the flag's journal text and
            // the accepted state (from the journal's list).
            board.entries.push(ChanterEntry {
                plot_name: self.text_of(plot.name),
                journal_text: self.text_of(plot.flag(visible).map_or(u32::MAX, |f| f.journal)),
                accepted: named(&self.world.journal.active),
                plot_res_ref: plot_ref,
                accepted_flag,
            });
        }
        board
    }

    /// ShowChantersGUI(n): the board built and kept (the old one gone) for the screen.
    pub fn show_chanters(&mut self, id: i32) {
        let board = self.build_chanter_board(id);
        self.world.chanter_board = Some(board);
    }

    /// AcceptChantersQuestMessage: the entry `index` accepted, its plot flag set (the plot's script run). False for an
    /// index past the entries or no board.
    pub fn accept_chanters_quest(&mut self, index: usize) -> bool {
        let hero = self.world.hero();
        let Some(entry) = self.world.chanter_board.as_mut().and_then(|b| b.entries.get_mut(index)) else {
            return false;
        };
        entry.accepted = true;
        let (plot, flag) = (entry.plot_res_ref.clone(), entry.accepted_flag);
        self.set_plot_flag(&plot, flag, true, hero, true);
        true
    }

    /// ClearChanterBoardMessage: the board freed.
    pub fn clear_chanter_board(&mut self) {
        self.world.chanter_board = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::game::Data;
    use crate::world::plots::{PlotData, PlotFlagData};
    use crate::world::{JournalEntry, World};
    use std::sync::Arc;

    /// jobboards: row 3 "Lothering" (header 337587); jobboardplots: four rows of board 3 and one of board 5.
    struct Tables;

    const ROWS: [(&str, i32, i32, i32, i32); 5] = [
        ("lot100pt_bears", 3, 3, 2, 10),
        ("wrd100pt_south_threat", 3, 6, 0, 11),
        ("wrd100pt_far_afield", 3, 6, 2, 12),
        ("lot100pt_done", 3, 3, 1, 13),
        ("den100pt_other", 5, 3, 1, 14),
    ];

    impl Data for Tables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column) {
                (115, "HeaderStrID") => match row {
                    3 => Some(337587),
                    7 => Some(0),
                    _ => None,
                },
                (116, c) => {
                    let r = ROWS.iter().find(|r| r.4 == row)?;
                    Some(match c {
                        "BoardID" => r.1,
                        "VisibleFlag" => r.2,
                        "AcceptedFlag" => r.3,
                        _ => return None,
                    })
                }
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            match (table, column) {
                (115, "Label") => match row {
                    3 => Some("Lothering".into()),
                    7 => Some("Camp".into()),
                    _ => None,
                },
                (115, "Texture") => matches!(row, 3 | 7).then(|| "default_board.tga".into()),
                (116, "PlotRef") => ROWS.iter().find(|r| r.4 == row).map(|r| r.0.to_owned()),
                _ => None,
            }
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == 116).then_some(ROWS.len() as i32)
        }
        fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
            (table == 116).then(|| ROWS[index as usize].4)
        }
        fn string(&self, id: i32) -> Option<String> {
            Some(format!("text {id}"))
        }
        fn plot(&self, plot: &str) -> Option<Arc<PlotData>> {
            let row = ROWS.iter().find(|r| r.0 == plot)?;
            let (visible, accepted) = (row.2, row.3);
            Some(Arc::new(PlotData {
                guid: plot.into(),
                resref: plot.into(),
                name: 500,
                // The visible and the accepted flags: SetPlotFlag sets only a flag its plot defines (0x0075F7E0).
                flags: vec![
                    PlotFlagData {
                        id: visible,
                        journal: 600 + visible as u32,
                        ..Default::default()
                    },
                    PlotFlagData {
                        id: accepted,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }))
        }
    }

    fn functions(world: &mut World) -> Functions<'_> {
        let mut f = Functions::new(world);
        f.data = Some(&Tables);
        f
    }

    #[test]
    fn the_board_lists_the_visible_quests_not_done_and_accepting_sets_the_flag() {
        let mut w = World::default();
        w.journal.completed.push(JournalEntry {
            resref: "lot100pt_done".into(),
            ..Default::default()
        });
        w.journal.active.push(JournalEntry {
            resref: "wrd100pt_far_afield".into(),
            ..Default::default()
        });
        // Bears' flag 3 and far_afield's flag 6 are set; south_threat's 6 is not.
        w.set_plot_words("lot100pt_bears", [1 << 3, 0, 0, 0]);
        w.set_plot_words("wrd100pt_far_afield", [1 << 6, 0, 0, 0]);
        let mut f = functions(&mut w);
        f.show_chanters(3);
        let board = f.world.chanter_board.clone().unwrap();
        assert_eq!(
            (board.header.as_str(), board.label.as_str()),
            ("text 337587", "Lothering")
        );
        let names: Vec<_> = board
            .entries
            .iter()
            .map(|e| (e.plot_res_ref.as_str(), e.accepted))
            .collect();
        assert_eq!(names, [("lot100pt_bears", false), ("wrd100pt_far_afield", true)]);
        assert_eq!(
            (
                board.entries[0].plot_name.as_str(),
                board.entries[0].journal_text.as_str()
            ),
            ("text 500", "text 603")
        );
        // Accept: the flag 2 of the bears is set; an index past the end is refused; the board is not rebuilt.
        assert!(f.accept_chanters_quest(0));
        assert!(!f.accept_chanters_quest(2));
        assert!(f.plot_flag("lot100pt_bears", 2, OBJECT_INVALID, false));
        assert!(f.world.chanter_board.as_ref().unwrap().entries[0].accepted);
        f.clear_chanter_board();
        assert!(f.world.chanter_board.is_none() && !f.accept_chanters_quest(0));
        // No header string: "?" and the label.
        assert_eq!(f.build_chanter_board(7).header, "?Camp");
        // A board with no row is empty.
        assert!(f.build_chanter_board(9).entries.is_empty());
    }
}
