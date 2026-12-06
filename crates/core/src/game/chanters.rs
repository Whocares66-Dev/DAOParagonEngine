//! The Chanter's board (ShowChantersGUI, #153): the board's quests, accepting one, clearing the board, as the journal's
//! `ChanterBoard` does them (DAOLib GUI.md:233 "The Chanter's board", lib-agent-2's reading of the GOG exe). The host's
//! screen (the full-screen GUI `Chanters`, scene 0x16) shows what is here and sends the movie's messages to these.
//!
//! - ShowChantersGUI(n) (0x00662F40) builds the board (`Journal::BuildChanterBoard`, 0x006F46A0, which clears any old board
//!   first) from `jobboards` (table 115) row n: Texture, Label, HeaderStrID. A zero HeaderStrID falls back to the
//!   literal L"?" (at 0xAEC7B4) and the Label, put together by `0x004C35F0` (0x006F4808 to 0x006F4834; GUI.md, "the header
//!   fallback": the concatenation is \[I\], inferred pending `0x004C26B0`). Then `jobboardplots` (116) is walked in table order for the rows
//!   whose BoardID is n, whose PlotRef is not in the journal's list at +0x74 (`0x006EBBF0`), whose plot resolves, and whose
//!   VisibleFlag is set in it. The table is not sorted or de-duplicated. The journal's two lists: +0x58 is the plots in
//!   progress and +0x74 the completed ones, by `SetPlotFlag`'s flow (0x0075FEF6, 0x00760067, 0x007600B8; the names, PlotList and
//!   CompletedPlots, are \[I\]).
//! - Each entry: PlotName the plot's name, JournalText the journal text of its VisibleFlag, PlotResRef the row's PlotRef,
//!   Accepted whether the PlotRef is among the journal's plots in progress (+0x58, `Journal::IsInFirstPlotList` 0x006EBB70), and the row's AcceptedFlag kept
//!   to itself. The row's OfferID is read by nothing.
//! - AcceptChantersQuestMessage(index) (0x006EB850): false for an index past the entries; else Accepted is 1 and
//!   SetPlotFlag(plot, AcceptedFlag, 1) runs, which runs the plot's script with EVENT_TYPE_SET_PLOT. No other event, and
//!   the board is not rebuilt. Accepting an accepted entry is not refused (the movie disables the button).
//! - ClearChanterBoardMessage (0x006F3BC0, then 0x006F2580) frees the entries and the board.

use crate::scripting::commands::Functions;
use crate::scripting::value::OBJECT_INVALID;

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

/// The Chanter's board ShowChantersGUI built, for the screen; none until then and after it is cleared. A resource of
/// the rules' world, reached through [`World::chanter_board`](crate::world::World::chanter_board).
#[derive(Clone, Debug, Default, PartialEq, Eq, bevy_ecs::resource::Resource)]
pub struct ChanterBoardKept(pub Option<ChanterBoard>);

impl crate::world::World {
    /// The Chanter's board kept for the screen ([`ChanterBoardKept`]): none until ShowChantersGUI builds one.
    pub fn chanter_board(&self) -> &Option<ChanterBoard> {
        &self.ecs().resource::<ChanterBoardKept>().0
    }

    /// [`Self::chanter_board`], to change it.
    pub fn chanter_board_mut(&mut self) -> &mut Option<ChanterBoard> {
        &mut self.ecs_mut().resource_mut::<ChanterBoardKept>().into_inner().0
    }
}

impl ChanterBoard {
    /// `ChanterBoard::AddEntry` (0x006F3370): the plot found by its resref exactly (`ForScript_GetPlotGUID` 0x0075CB30, at
    /// 0x006F33DA) and its visible flag set (`PlotManager::GetPlotFlag` 0x0075EA60, no script call, owner -1, at 0x006F33F6),
    /// else no entry. The entry: PlotName the plot's name (`GetPlotName` 0x0075ED50), JournalText the visible flag's
    /// journal text (`GetFlagJournalText` 0x0075F520), PlotResRef the reference as given (0x006F34AB), Accepted as the
    /// caller gives it (0x006F34C4) and the AcceptedFlag (+0xF8, 0x006F34CA), put at the end of the entries.
    pub fn add_entry(
        &mut self,
        f: &mut Functions<'_>,
        plot_ref: &str,
        visible_flag: i32,
        accepted_flag: i32,
        accepted: bool,
    ) {
        let Some(guid) = f.game.world.plots().manager.guid_by_resref(plot_ref).map(str::to_owned) else {
            return;
        };
        if !f.plot_flag(&guid, visible_flag, OBJECT_INVALID, false) {
            return;
        }
        let plot = f.plot(&guid);
        let journal = plot
            .as_ref()
            .and_then(|p| p.flag(visible_flag).map(|flag| flag.journal))
            .unwrap_or(u32::MAX);
        self.entries.push(ChanterEntry {
            plot_name: f.text_of(plot.map_or(u32::MAX, |p| p.name)),
            journal_text: f.text_of(journal),
            plot_res_ref: plot_ref.to_owned(),
            accepted,
            accepted_flag,
        });
    }
}

impl Functions<'_> {
    pub(crate) fn text_of(&self, strref: u32) -> String {
        if strref == u32::MAX {
            return String::new();
        }
        self.game
            .tables
            .and_then(|d| d.string(strref as i32))
            .unwrap_or_default()
    }

    /// `Journal::BuildChanterBoard` (0x006F46A0): the board `id`, built from the tables and the plots (each entry as
    /// `ChanterBoard::AddEntry` 0x006F3370 makes it: the plot's visible flag set, its name, the flag's journal text, the plot
    /// reference and the accepted flag). A board is always made; it stays empty, with no header or texture, where `jobboards`,
    /// the row's Texture, Label or HeaderStrID, or `jobboardplots` is missing (0x006F4745, 0x006F47C7, 0x006F47E4).
    pub fn build_chanter_board(&mut self, id: i32) -> ChanterBoard {
        let mut board = ChanterBoard {
            id,
            ..ChanterBoard::default()
        };
        let Some(data) = self.game.tables else { return board };
        let (Some(label), Some(texture), Some(header)) = (
            data.m2da_string(JOB_BOARDS, "Label", id, ""),
            data.m2da_string(JOB_BOARDS, "Texture", id, ""),
            data.m2da_int(JOB_BOARDS, "HeaderStrID", id, ""),
        ) else {
            return board;
        };
        // Without `jobboardplots` the board keeps no header or texture either (0x006F47E4 jumps past both).
        let Some(rows) = data.m2da_rows(JOB_BOARD_PLOTS, "") else {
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
        for index in 0..rows {
            // The row's ID is 0 where the table gives none (zeroed at 0x006F48E5 before the read at 0x006F48ED).
            let row = data.m2da_row_id(JOB_BOARD_PLOTS, index, "").unwrap_or(0);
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
            if self.game.world.plots().journal.is_in_completed_plots(&plot_ref) {
                continue;
            }
            let accepted = self.game.world.plots().journal.is_in_plot_list(&plot_ref);
            board.add_entry(self, &plot_ref, visible, accepted_flag, accepted);
        }
        board
    }

    /// ShowChantersGUI(n) (0x00662F40): the board built and kept (the old one gone), then `SetFullScreenGUIMessage
    /// ("Chanters")` sent to the GUI system (`Messages::Send` at 0x00662FEB).
    pub fn show_chanters(&mut self, id: i32) {
        let board = self.build_chanter_board(id);
        *self.game.world.chanter_board_mut() = Some(board);
        crate::gui::panels::openers::ask(
            self.game.world,
            crate::gui::panels::openers::ScreenAsk::FullScreen(crate::gui::full_screen::Screen::Chanters),
        );
    }

    /// `Journal::HandleMessage_AcceptChantersQuestMessage` (0x006EB850): the entry `index` accepted (its Accepted set to 1,
    /// 0x006EB909), then its plot found by the PlotResRef (`ForScript_GetPlotGUID` 0x0075CB30, at 0x006EB948) and, where it
    /// is, its AcceptedFlag set TRUE with the script called, the owner the controlled creature (`GetControlledCreatureId`
    /// 0x005D5CA0, at 0x006EB957; `PlotManager::SetPlotFlag` 0x0075F7E0). An unresolved plot still answers true. False for
    /// an index past the entries (0x006EB8B3) or no board.
    pub fn accept_chanters_quest(&mut self, index: usize) -> bool {
        let Some(entry) = self
            .game
            .world
            .chanter_board_mut()
            .as_mut()
            .and_then(|b| b.entries.get_mut(index))
        else {
            return false;
        };
        entry.accepted = true;
        let (plot, flag) = (entry.plot_res_ref.clone(), entry.accepted_flag);
        if let Some(guid) = self.game.world.plots().manager.guid_by_resref(&plot).map(str::to_owned) {
            let owner = crate::game::party::selection::controlled(self.game.world.party_state());
            self.set_plot_flag(&guid, flag, true, owner, true);
        }
        true
    }

    /// `Journal::ClearChanterBoard` (0x006F2580), which ClearChanterBoardMessage (0x006F3BC0) runs: with a board, its entries
    /// and the board freed and the journal's ChanterBoard attribute left empty (its change told to its observers, the
    /// attribute's slot +0x24 at 0x006F25D7: here the screen's copy, which the host takes again); with none, nothing.
    pub fn clear_chanter_board(&mut self) {
        *self.game.world.chanter_board_mut() = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        GET_CURRENT_EVENT, GET_EVENT_INTEGER, GET_EVENT_OBJECT, INT_TO_STRING, OBJECT_TO_STRING, PRINT_STRING,
    };
    use crate::scripting::events::Scripts;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    use crate::world::World;
    use crate::world::game::Data;
    use crate::world::plots::journal::JournalEntry;
    use crate::world::plots::plot::{PlotData, PlotFlagData};
    use crate::world::state::object::ObjectType;
    use std::collections::HashMap;
    use std::sync::Arc;

    /// Every plot's script in these tests.
    const PLOT_SCRIPT: &str = "chanter_plot";

    struct Table(HashMap<String, Arc<Script>>);

    impl Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(name).cloned()
        }
    }

    /// chanter_plot: prints its event's flag (int 1), new value (int 2) and owner (object 0).
    fn chanter_plot() -> Script {
        let int = |i| Op::Const(Value::Int(i));
        let action = |command, args| Op::Action { command, args };
        let mut ops = Vec::new();
        for index in [1, 2] {
            ops.extend([
                int(0),
                int(index),
                action(GET_CURRENT_EVENT, 0),
                action(GET_EVENT_INTEGER, 2),
                action(INT_TO_STRING, 1),
                action(PRINT_STRING, 2),
            ]);
        }
        ops.extend([
            int(0),
            int(0),
            action(GET_CURRENT_EVENT, 0),
            action(GET_EVENT_OBJECT, 2),
            action(OBJECT_TO_STRING, 1),
            action(PRINT_STRING, 2),
            Op::Retn,
        ]);
        Script::assemble(PLOT_SCRIPT, ops)
    }

    fn scripts() -> Table {
        Table(
            [(PLOT_SCRIPT.to_owned(), Arc::new(chanter_plot()))]
                .into_iter()
                .collect(),
        )
    }

    /// Bears' flag 3 and far_afield's flag 6 set, and a companion, not the hero, the controlled creature.
    fn board_world() -> (World, u32) {
        let mut w = World::default();
        chanter_plots().enter(&mut w);
        w.plots_mut()
            .manager
            .load(&[("LOT100PT_BEARS".to_owned(), [1 << 3, 0, 0, 0])]);
        w.plots_mut()
            .manager
            .load(&[("WRD100PT_FAR_AFIELD".to_owned(), [1 << 6, 0, 0, 0])]);
        let companion = w.add(
            ObjectType::Creature,
            "companion",
            "companion",
            OBJECT_INVALID,
            Vec3::ZERO,
        );
        w.party_state_mut().selection.put(&[companion]);
        (w, companion)
    }

    /// What the plot script printed: (flag, value, owner) for each run.
    fn script_runs(log: &[String]) -> Vec<(String, String, String)> {
        log.chunks(3)
            .filter(|c| c.len() == 3)
            .map(|c| (c[0].clone(), c[1].clone(), c[2].clone()))
            .collect()
    }

    fn entry(plot: &str, accepted_flag: i32) -> ChanterEntry {
        ChanterEntry {
            plot_res_ref: plot.into(),
            accepted_flag,
            ..ChanterEntry::default()
        }
    }

    /// Board 3's entries' Accepted, built with `active` as the journal's plots in progress (bears' and far_afield's visible
    /// flags set).
    fn accepted_with(active: &[&str]) -> Vec<(String, bool)> {
        let (mut w, _) = board_world();
        w.plots_mut().journal.in_progress = active
            .iter()
            .map(|&resref| JournalEntry {
                resref: resref.into(),
                ..Default::default()
            })
            .collect();
        let mut f = functions(&mut w);
        f.build_chanter_board(3)
            .entries
            .into_iter()
            .map(|e| (e.plot_res_ref, e.accepted))
            .collect()
    }

    fn states(list: &[(&str, bool)]) -> Vec<(String, bool)> {
        list.iter().map(|&(r, a)| (r.to_owned(), a)).collect()
    }

    /// `Journal::IsInPlotList` (0x006EBB70): a PlotRef equal to an in-progress entry's resref, anywhere in the list, is Accepted.
    #[test]
    fn is_in_plot_list_finds_an_entry_anywhere_in_the_list() {
        assert_eq!(
            accepted_with(&["other", "zzz", "wrd100pt_far_afield"]),
            states(&[("lot100pt_bears", false), ("wrd100pt_far_afield", true)])
        );
    }

    /// `std::operator==` (0x004C0DE0, tested at 0x006EBBD3) is exact: an entry under another case is not the plot.
    #[test]
    fn is_in_plot_list_compares_case_and_all() {
        assert_eq!(
            accepted_with(&["LOT100PT_BEARS", "Wrd100pt_Far_Afield"]),
            states(&[("lot100pt_bears", false), ("wrd100pt_far_afield", false)])
        );
    }

    /// An empty list, or one without the plot, answers false (0x006EBB95, 0x006EBBDF).
    #[test]
    fn is_in_plot_list_answers_false_for_an_empty_list_or_no_match() {
        let none = states(&[("lot100pt_bears", false), ("wrd100pt_far_afield", false)]);
        assert_eq!(accepted_with(&[]), none);
        assert_eq!(accepted_with(&["lot100pt", "wrd100pt_far_afield_2"]), none);
    }

    /// Board 3's PlotRefs, built with `completed` as the journal's completed plots and `active` as those in progress (bears'
    /// and far_afield's visible flags set).
    fn listed_with(completed: &[&str], active: &[&str]) -> Vec<String> {
        let entries = |list: &[&str]| -> Vec<JournalEntry> {
            list.iter()
                .map(|&resref| JournalEntry {
                    resref: resref.into(),
                    ..Default::default()
                })
                .collect()
        };
        let (mut w, _) = board_world();
        w.plots_mut().journal.completed = entries(completed);
        w.plots_mut().journal.in_progress = entries(active);
        let mut f = functions(&mut w);
        f.build_chanter_board(3)
            .entries
            .into_iter()
            .map(|e| e.plot_res_ref)
            .collect()
    }

    /// `Journal::IsInCompletedPlots` (0x006EBBF0): a PlotRef equal to a completed entry's resref, anywhere in the list,
    /// leaves the row off the board.
    #[test]
    fn is_in_completed_plots_leaves_a_completed_plot_off_the_board() {
        assert_eq!(
            listed_with(&["other", "lot100pt_bears", "zzz"], &[]),
            ["wrd100pt_far_afield"]
        );
    }

    /// `std::operator==` (0x004C0DE0, tested at 0x006EBC51) is exact: a completed entry under another case is not the plot.
    #[test]
    fn is_in_completed_plots_compares_case_and_all() {
        assert_eq!(
            listed_with(&["LOT100PT_BEARS", "Wrd100pt_Far_Afield"], &[]),
            ["lot100pt_bears", "wrd100pt_far_afield"]
        );
    }

    /// An empty completed list, or one without the plot, answers false (0x006EBC15, 0x006EBC5F): every row stays.
    #[test]
    fn is_in_completed_plots_answers_false_for_an_empty_list_or_no_match() {
        let all = ["lot100pt_bears", "wrd100pt_far_afield"];
        assert_eq!(listed_with(&[], &[]), all);
        assert_eq!(listed_with(&["lot100pt", "wrd100pt_far_afield_2"], &[]), all);
    }

    /// Only the completed list (+0x74) is asked: a plot in progress (+0x58) keeps its row.
    #[test]
    fn is_in_completed_plots_does_not_read_the_plots_in_progress() {
        assert_eq!(
            listed_with(&[], &["lot100pt_bears", "wrd100pt_far_afield"]),
            ["lot100pt_bears", "wrd100pt_far_afield"]
        );
    }

    /// `Journal::ClearChanterBoard` (0x006F2580): the board's attribute null afterwards (0x006F25C9), so Accept finds none.
    #[test]
    fn clear_chanter_board_leaves_no_board() {
        let (mut w, _) = board_world();
        let mut f = functions(&mut w);
        f.show_chanters(3);
        assert!(f.game.world.chanter_board().is_some());
        f.clear_chanter_board();
        assert!(f.game.world.chanter_board().is_none());
        assert!(!f.accept_chanters_quest(0));
    }

    /// 0x006F25A7, 0x006F25C0: the entries go with the board; a board built after starts with none of them (an entry put on
    /// by hand is not there again).
    #[test]
    fn clear_chanter_board_frees_the_entries_with_the_board() {
        let (mut w, _) = board_world();
        let mut f = functions(&mut w);
        f.show_chanters(3);
        f.game
            .world
            .chanter_board_mut()
            .as_mut()
            .unwrap()
            .entries
            .push(entry("stale", 1));
        f.clear_chanter_board();
        f.show_chanters(3);
        let refs: Vec<_> = f
            .game
            .world
            .chanter_board()
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .map(|e| e.plot_res_ref.as_str())
            .collect();
        assert_eq!(refs, ["lot100pt_bears", "wrd100pt_far_afield"]);
    }

    /// 0x006F2590: with no board nothing happens; clearing twice is harmless.
    #[test]
    fn clear_chanter_board_with_no_board_does_nothing() {
        let (mut w, _) = board_world();
        let mut f = functions(&mut w);
        f.clear_chanter_board();
        assert!(f.game.world.chanter_board().is_none());
        f.show_chanters(3);
        f.clear_chanter_board();
        f.clear_chanter_board();
        assert!(f.game.world.chanter_board().is_none());
        assert!(f.game.printed().is_empty(), "{:?}", f.game.take_printed());
    }

    /// BuildChanterBoard (0x006F46A0) clears first: a board built again after an Accept and a clear reads the journal and
    /// the tables afresh, the Accepted it was given gone where the journal does not list the plot.
    #[test]
    fn a_board_built_after_a_clear_is_built_fresh() {
        let (mut w, _) = board_world();
        let mut f = functions(&mut w);
        f.show_chanters(3);
        assert!(f.accept_chanters_quest(0));
        f.clear_chanter_board();
        // south_threat made visible meanwhile.
        f.game
            .world
            .plots_mut()
            .manager
            .load(&[("WRD100PT_SOUTH_THREAT".to_owned(), [1 << 6, 0, 0, 0])]);
        f.show_chanters(3);
        let board = f.game.world.chanter_board().as_ref().unwrap();
        let entries: Vec<_> = board
            .entries
            .iter()
            .map(|e| (e.plot_res_ref.as_str(), e.accepted))
            .collect();
        assert_eq!(
            entries,
            [
                ("lot100pt_bears", false),
                ("wrd100pt_south_threat", false),
                ("wrd100pt_far_afield", false)
            ]
        );
    }

    /// `ChanterBoard::AddEntry` on an empty board; its PlotRefs and Accepted.
    fn added(f: &mut Functions<'_>, rows: &[(&str, i32, i32, bool)]) -> ChanterBoard {
        let mut board = ChanterBoard::default();
        for &(plot, visible, accepted_flag, accepted) in rows {
            board.add_entry(f, plot, visible, accepted_flag, accepted);
        }
        board
    }

    /// 0x006F33E1: a PlotRef `ForScript_GetPlotGUID` does not find (none such, or the resref in another case) adds nothing.
    #[test]
    fn add_entry_of_an_unresolved_plot_adds_nothing() {
        let (mut w, _) = board_world();
        let mut f = functions(&mut w);
        let board = added(&mut f, &[("LOT100PT_BEARS", 3, 2, false), ("nowhere", 3, 2, false)]);
        assert!(board.entries.is_empty());
    }

    /// 0x006F33FD: a plot whose visible flag is not set adds nothing.
    #[test]
    fn add_entry_of_a_plot_whose_visible_flag_is_clear_adds_nothing() {
        let (mut w, _) = board_world();
        let mut f = functions(&mut w);
        // south_threat's flag 6 is clear; bears' flag 4 too (its 3 is set).
        let board = added(
            &mut f,
            &[("wrd100pt_south_threat", 6, 0, false), ("lot100pt_bears", 4, 2, false)],
        );
        assert!(board.entries.is_empty());
    }

    /// 0x006F33EB/0x006F33ED: the visible flag is read with no script call: a stored flag's plot script is not asked, though
    /// it has one and a creature is controlled.
    #[test]
    fn add_entry_reads_the_visible_flag_without_the_plot_script() {
        let (mut w, _) = board_world();
        let mut scripts = scripts();
        let mut f = functions(&mut w);
        f.game.scripts = Some(&mut scripts);
        let board = added(&mut f, &[("lot100pt_bears", 3, 2, false)]);
        assert_eq!(board.entries.len(), 1);
        assert!(f.game.printed().is_empty(), "{:?}", f.game.take_printed());
    }

    /// PlotName is the plot's name (`GetPlotName`), JournalText the visible flag's journal text (`GetFlagJournalText`).
    #[test]
    fn add_entry_takes_the_plot_name_and_the_visible_flags_journal_text() {
        let (mut w, _) = board_world();
        let mut f = functions(&mut w);
        let board = added(&mut f, &[("wrd100pt_far_afield", 6, 2, false)]);
        let e = &board.entries[0];
        assert_eq!(
            (e.plot_name.as_str(), e.journal_text.as_str()),
            ("text 500", "text 606")
        );
    }

    /// 0x006F34AB..0x006F34CA: PlotResRef the reference as given (not the GUID), Accepted and AcceptedFlag the caller's.
    #[test]
    fn add_entry_keeps_the_reference_and_the_callers_accepted_values() {
        let (mut w, _) = board_world();
        let mut f = functions(&mut w);
        let board = added(
            &mut f,
            &[("lot100pt_bears", 3, 7, true), ("wrd100pt_far_afield", 6, 9, false)],
        );
        assert_eq!(
            board.entries,
            [
                ChanterEntry {
                    plot_name: "text 500".into(),
                    journal_text: "text 603".into(),
                    plot_res_ref: "lot100pt_bears".into(),
                    accepted: true,
                    accepted_flag: 7,
                },
                ChanterEntry {
                    plot_name: "text 500".into(),
                    journal_text: "text 606".into(),
                    plot_res_ref: "wrd100pt_far_afield".into(),
                    accepted: false,
                    accepted_flag: 9,
                },
            ]
        );
    }

    /// 0x006F34E5: each entry is pushed at the end, in the order added, the same plot again included.
    #[test]
    fn add_entry_appends_in_the_order_added() {
        let (mut w, _) = board_world();
        let mut f = functions(&mut w);
        let board = added(
            &mut f,
            &[
                ("wrd100pt_far_afield", 6, 2, false),
                ("lot100pt_bears", 3, 2, false),
                ("wrd100pt_far_afield", 6, 2, true),
            ],
        );
        let refs: Vec<_> = board
            .entries
            .iter()
            .map(|e| (e.plot_res_ref.as_str(), e.accepted))
            .collect();
        assert_eq!(
            refs,
            [
                ("wrd100pt_far_afield", false),
                ("lot100pt_bears", false),
                ("wrd100pt_far_afield", true)
            ]
        );
    }

    /// 0x006EB8B1: an index at or past the entry count answers false and touches nothing; no board answers false.
    #[test]
    fn accept_past_the_entries_is_refused_and_changes_nothing() {
        let (mut w, _) = board_world();
        let mut scripts = scripts();
        let mut f = functions(&mut w);
        f.game.scripts = Some(&mut scripts);
        assert!(!f.accept_chanters_quest(0));
        f.show_chanters(3);
        let before = f.game.world.chanter_board().clone();
        assert!(!f.accept_chanters_quest(2));
        assert!(!f.accept_chanters_quest(usize::MAX));
        assert_eq!(*f.game.world.chanter_board(), before);
        assert!(!f.plot_flag("lot100pt_bears", 2, OBJECT_INVALID, false));
        assert!(f.game.printed().is_empty(), "{:?}", f.game.take_printed());
    }

    /// 0x006EB909: Accepted set on that entry alone; the board is not rebuilt (a quest made visible since stays off it).
    #[test]
    fn accept_marks_only_that_entry_and_does_not_rebuild_the_board() {
        let (mut w, _) = board_world();
        let mut f = functions(&mut w);
        f.show_chanters(3);
        // south_threat's visible flag 6 set after the board was built.
        f.game
            .world
            .plots_mut()
            .manager
            .load(&[("WRD100PT_SOUTH_THREAT".to_owned(), [1 << 6, 0, 0, 0])]);
        assert!(f.accept_chanters_quest(1));
        let board = f.game.world.chanter_board().as_ref().unwrap();
        let entries: Vec<_> = board
            .entries
            .iter()
            .map(|e| (e.plot_res_ref.as_str(), e.accepted))
            .collect();
        assert_eq!(entries, [("lot100pt_bears", false), ("wrd100pt_far_afield", true)]);
    }

    /// 0x006EB963..0x006EB96F: SetPlotFlag(plot, AcceptedFlag, TRUE, callScript TRUE): the plot's script hears the flag set
    /// to 1 and the flag is kept.
    #[test]
    fn accept_sets_the_accepted_flag_with_the_plot_script_told() {
        let (mut w, _) = board_world();
        let mut scripts = scripts();
        let mut f = functions(&mut w);
        f.game.scripts = Some(&mut scripts);
        f.show_chanters(3);
        assert!(f.accept_chanters_quest(0));
        let runs = script_runs(f.game.printed());
        assert_eq!(runs.len(), 1, "{:?}", f.game.take_printed());
        assert_eq!((runs[0].0.as_str(), runs[0].1.as_str()), ("2", "1"));
        f.game.scripts = None;
        assert!(f.plot_flag("lot100pt_bears", 2, OBJECT_INVALID, false));
        assert!(!f.plot_flag("wrd100pt_far_afield", 2, OBJECT_INVALID, false));
    }

    /// 0x006EB957: the owner SetPlotFlag is given is the controlled creature (`GetControlledCreatureId`), not the hero.
    #[test]
    fn accept_gives_the_controlled_creature_as_the_owner() {
        let (mut w, companion) = board_world();
        let hero = w.hero();
        assert_ne!(companion, hero);
        let mut scripts = scripts();
        let mut f = functions(&mut w);
        f.game.scripts = Some(&mut scripts);
        f.show_chanters(3);
        assert!(f.accept_chanters_quest(0));
        let runs = script_runs(f.game.printed());
        assert_eq!(runs.len(), 1, "{:?}", f.game.take_printed());
        assert_eq!(runs[0].2, (companion as i32).to_string());
    }

    /// 0x006EB94F: a PlotResRef `ForScript_GetPlotGUID` does not find (another case, or no such plot) sets no flag and runs
    /// no script, but the entry is accepted and the answer is true.
    #[test]
    fn accept_of_an_unresolved_plot_sets_nothing_and_answers_true() {
        let (mut w, _) = board_world();
        *w.chanter_board_mut() = Some(ChanterBoard {
            entries: vec![entry("LOT100PT_BEARS", 2), entry("nowhere", 2)],
            ..ChanterBoard::default()
        });
        let mut scripts = scripts();
        let mut f = functions(&mut w);
        f.game.scripts = Some(&mut scripts);
        assert!(f.accept_chanters_quest(0));
        assert!(f.accept_chanters_quest(1));
        assert!(f.game.printed().is_empty(), "{:?}", f.game.take_printed());
        f.game.scripts = None;
        assert!(!f.plot_flag("lot100pt_bears", 2, OBJECT_INVALID, false));
        let board = f.game.world.chanter_board().as_ref().unwrap();
        assert!(board.entries.iter().all(|e| e.accepted));
    }

    /// Nothing in 0x006EB850 reads Accepted: accepting an accepted entry sets the flag again, the script told again.
    #[test]
    fn accepting_an_accepted_entry_is_not_refused() {
        let (mut w, _) = board_world();
        w.plots_mut().journal.in_progress.push(JournalEntry {
            resref: "wrd100pt_far_afield".into(),
            ..Default::default()
        });
        let mut scripts = scripts();
        let mut f = functions(&mut w);
        f.game.scripts = Some(&mut scripts);
        f.show_chanters(3);
        assert!(f.game.world.chanter_board().as_ref().unwrap().entries[1].accepted);
        assert!(f.accept_chanters_quest(1));
        assert!(f.accept_chanters_quest(1));
        assert_eq!(script_runs(f.game.printed()).len(), 2, "{:?}", f.game.take_printed());
    }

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
    }

    /// A plot for each row, its GUID the resref in capitals (unlike the resref, so what is keyed by which shows), its name
    /// 500, its script [`PLOT_SCRIPT`], and the row's visible flag (its text 600 + the flag) and accepted flag: SetPlotFlag
    /// sets only a flag its plot lists (0x0075F7E0).
    fn chanter_plots() -> crate::test_support::Plots {
        ROWS.iter().fold(crate::test_support::Plots::default(), |plots, row| {
            let (visible, accepted) = (row.2, row.3);
            plots.plot(PlotData {
                guid: row.0.to_ascii_uppercase(),
                resref: row.0.into(),
                name: 500,
                script: PLOT_SCRIPT.into(),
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
            })
        })
    }

    fn functions(world: &mut World) -> Functions<'_> {
        let mut f = crate::scripting::delivery::functions(world);
        f.game.tables = Some(&Tables);
        f
    }

    #[test]
    fn the_board_lists_the_visible_quests_not_done_and_accepting_sets_the_flag() {
        let mut w = World::default();
        chanter_plots().enter(&mut w);
        w.plots_mut().journal.completed.push(JournalEntry {
            resref: "lot100pt_done".into(),
            ..Default::default()
        });
        w.plots_mut().journal.in_progress.push(JournalEntry {
            resref: "wrd100pt_far_afield".into(),
            ..Default::default()
        });
        // Bears' flag 3 and far_afield's flag 6 are set; south_threat's 6 is not.
        w.plots_mut()
            .manager
            .load(&[("LOT100PT_BEARS".to_owned(), [1 << 3, 0, 0, 0])]);
        w.plots_mut()
            .manager
            .load(&[("WRD100PT_FAR_AFIELD".to_owned(), [1 << 6, 0, 0, 0])]);
        let mut f = functions(&mut w);
        f.show_chanters(3);
        let board = f.game.world.chanter_board().clone().unwrap();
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
        assert!(f.game.world.chanter_board().as_ref().unwrap().entries[0].accepted);
        f.clear_chanter_board();
        assert!(f.game.world.chanter_board().is_none() && !f.accept_chanters_quest(0));
        // No header string: "?" and the label.
        assert_eq!(f.build_chanter_board(7).header, "?Camp");
        // A board with no row is empty.
        assert!(f.build_chanter_board(9).entries.is_empty());
    }

    /// One row of a test's `jobboardplots`, any cell of it missing: ID, BoardID, VisibleFlag, AcceptedFlag, PlotRef.
    #[derive(Clone, Copy)]
    struct PlotRow(Option<i32>, Option<i32>, Option<i32>, Option<i32>, Option<&'static str>);

    /// A row with every cell.
    fn row(id: i32, board: i32, visible: i32, accepted: i32, plot: &'static str) -> PlotRow {
        PlotRow(Some(id), Some(board), Some(visible), Some(accepted), Some(plot))
    }

    /// A test's tables: `jobboards` row 1 (Label, Texture, HeaderStrID, each maybe missing) and `jobboardplots` (none: no
    /// such table). The plots and the strings are `Tables`'.
    struct Sheet {
        label: Option<&'static str>,
        texture: Option<&'static str>,
        header: Option<i32>,
        plots: Option<Vec<PlotRow>>,
    }

    /// The board row of these tests.
    const BOARD: i32 = 1;

    impl Sheet {
        /// Board 1 "Camp", texture "camp.tga", header 42, with these plot rows.
        fn with(plots: Vec<PlotRow>) -> Self {
            Sheet {
                label: Some("Camp"),
                texture: Some("camp.tga"),
                header: Some(42),
                plots: Some(plots),
            }
        }

        fn plot_row(&self, row: i32) -> Option<PlotRow> {
            self.plots.as_ref()?.iter().copied().find(|r| r.0 == Some(row))
        }
    }

    impl Data for Sheet {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column) {
                (JOB_BOARDS, "HeaderStrID") => self.header.filter(|_| row == BOARD),
                (JOB_BOARD_PLOTS, "BoardID") => self.plot_row(row)?.1,
                (JOB_BOARD_PLOTS, "VisibleFlag") => self.plot_row(row)?.2,
                (JOB_BOARD_PLOTS, "AcceptedFlag") => self.plot_row(row)?.3,
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            let s = match (table, column) {
                (JOB_BOARDS, "Label") => self.label.filter(|_| row == BOARD),
                (JOB_BOARDS, "Texture") => self.texture.filter(|_| row == BOARD),
                (JOB_BOARD_PLOTS, "PlotRef") => self.plot_row(row)?.4,
                _ => None,
            };
            s.map(str::to_owned)
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == JOB_BOARD_PLOTS).then_some(self.plots.as_ref()?.len() as i32)
        }
        fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
            (table == JOB_BOARD_PLOTS).then_some(())?;
            self.plots.as_ref()?.get(index as usize)?.0
        }
        fn string(&self, id: i32) -> Option<String> {
            Tables.string(id)
        }
    }

    /// Board 1 shown over `sheet` (bears' flag 3 and far_afield's flag 6 set), the journal's lists as given; the board kept.
    fn shown(sheet: &Sheet, completed: &[&str], active: &[&str]) -> ChanterBoard {
        let list = |l: &[&str]| -> Vec<JournalEntry> {
            l.iter()
                .map(|&resref| JournalEntry {
                    resref: resref.into(),
                    ..Default::default()
                })
                .collect()
        };
        let (mut w, _) = board_world();
        w.plots_mut().journal.completed = list(completed);
        w.plots_mut().journal.in_progress = list(active);
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(sheet);
        f.show_chanters(BOARD);
        f.game.world.chanter_board().clone().expect("a board is always kept")
    }

    fn refs(board: &ChanterBoard) -> Vec<&str> {
        board.entries.iter().map(|e| e.plot_res_ref.as_str()).collect()
    }

    /// The board's header, texture and entry count.
    fn shape(board: &ChanterBoard) -> (&str, &str, usize) {
        (board.header.as_str(), board.texture.as_str(), board.entries.len())
    }

    /// 0x006F46DB, 0x006F4727: the old board is cleared and a new one always kept, even where no table is found.
    #[test]
    fn build_chanter_board_replaces_the_old_board_even_without_tables() {
        let (mut w, _) = board_world();
        *w.chanter_board_mut() = Some(ChanterBoard {
            id: 9,
            header: "old".into(),
            texture: "old.tga".into(),
            entries: vec![entry("lot100pt_bears", 3)],
            ..ChanterBoard::default()
        });
        let sheet = Sheet {
            label: None,
            texture: None,
            header: None,
            plots: None,
        };
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&sheet);
        f.show_chanters(BOARD);
        let board = f.game.world.chanter_board().as_ref().expect("a board is kept");
        assert_eq!((board.id, shape(board)), (BOARD, ("", "", 0)));
    }

    /// 0x006F4745: without `jobboards` (its row not found) the board is empty, though `jobboardplots` lists its quests.
    #[test]
    fn build_chanter_board_without_the_board_row_is_empty() {
        let sheet = Sheet {
            label: None,
            texture: None,
            header: None,
            ..Sheet::with(vec![row(0, BOARD, 3, 2, "lot100pt_bears")])
        };
        assert_eq!(shape(&shown(&sheet, &[], &[])), ("", "", 0));
    }

    /// 0x006F47C7: a missing Texture, Label or HeaderStrID alone leaves the board empty, header and texture too.
    #[test]
    fn build_chanter_board_with_a_board_cell_missing_is_empty() {
        let plots = || vec![row(0, BOARD, 3, 2, "lot100pt_bears")];
        let sheets = [
            Sheet {
                texture: None,
                ..Sheet::with(plots())
            },
            Sheet {
                label: None,
                ..Sheet::with(plots())
            },
            Sheet {
                header: None,
                ..Sheet::with(plots())
            },
        ];
        for sheet in &sheets {
            assert_eq!(shape(&shown(sheet, &[], &[])), ("", "", 0));
        }
    }

    /// 0x006F47E4: without `jobboardplots` the board has no header or texture either, though its row has them.
    #[test]
    fn build_chanter_board_without_the_plots_table_sets_no_header_or_texture() {
        let sheet = Sheet {
            plots: None,
            ..Sheet::with(Vec::new())
        };
        assert_eq!(shape(&shown(&sheet, &[], &[])), ("", "", 0));
        // An empty table is a table: the header and texture are set.
        assert_eq!(
            shape(&shown(&Sheet::with(Vec::new()), &[], &[])),
            ("text 42", "camp.tga", 0)
        );
    }

    /// 0x006F4803: a nonzero HeaderStrID is the header's string.
    #[test]
    fn build_chanter_board_header_is_the_header_strings_text() {
        assert_eq!(shown(&Sheet::with(Vec::new()), &[], &[]).header, "text 42");
    }

    /// 0x006F4808..0x006F483B: a zero HeaderStrID makes the header L"?" (0xAEC7B4) then the Label.
    #[test]
    fn build_chanter_board_zero_header_is_a_question_mark_and_the_label() {
        let sheet = Sheet {
            header: Some(0),
            ..Sheet::with(Vec::new())
        };
        assert_eq!(shown(&sheet, &[], &[]).header, "?Camp");
    }

    /// 0x006F4851..0x006F486C: the texture is the row's Texture.
    #[test]
    fn build_chanter_board_texture_is_the_rows_texture() {
        assert_eq!(shown(&Sheet::with(Vec::new()), &[], &[]).texture, "camp.tga");
    }

    /// 0x006F48ED, 0x006F4916: rows by index in table order, read by their IDs, only the board's own; not sorted, a plot
    /// listed twice listed twice.
    #[test]
    fn build_chanter_board_walks_its_rows_in_table_order() {
        let sheet = Sheet::with(vec![
            row(30, BOARD, 6, 2, "wrd100pt_far_afield"),
            row(10, 2, 3, 2, "lot100pt_bears"),
            row(20, BOARD, 3, 2, "lot100pt_bears"),
            row(5, BOARD, 6, 2, "wrd100pt_far_afield"),
        ]);
        assert_eq!(
            refs(&shown(&sheet, &[], &[])),
            ["wrd100pt_far_afield", "lot100pt_bears", "wrd100pt_far_afield"]
        );
    }

    /// 0x006F4909, 0x006F4953, 0x006F496F, 0x006F498B: a row lacking its BoardID, VisibleFlag, AcceptedFlag or PlotRef is
    /// skipped; the rows after it are still read.
    #[test]
    fn build_chanter_board_skips_a_row_with_a_cell_missing() {
        let sheet = Sheet::with(vec![
            PlotRow(Some(1), None, Some(3), Some(2), Some("lot100pt_bears")),
            PlotRow(Some(2), Some(BOARD), None, Some(2), Some("lot100pt_bears")),
            PlotRow(Some(3), Some(BOARD), Some(3), None, Some("lot100pt_bears")),
            PlotRow(Some(4), Some(BOARD), Some(3), Some(2), None),
            row(5, BOARD, 6, 2, "wrd100pt_far_afield"),
        ]);
        assert_eq!(refs(&shown(&sheet, &[], &[])), ["wrd100pt_far_afield"]);
    }

    /// 0x006F4998: a row whose PlotRef is among the completed plots is skipped, the others kept.
    #[test]
    fn build_chanter_board_skips_a_completed_plot() {
        let sheet = Sheet::with(vec![
            row(1, BOARD, 3, 2, "lot100pt_bears"),
            row(2, BOARD, 6, 2, "wrd100pt_far_afield"),
        ]);
        assert_eq!(refs(&shown(&sheet, &["lot100pt_bears"], &[])), ["wrd100pt_far_afield"]);
    }

    /// 0x006F49A8..0x006F49C3: AddEntry takes the PlotRef, the VisibleFlag (the flag that must be set), the AcceptedFlag
    /// (the one kept), and Accepted from the plots in progress.
    #[test]
    fn build_chanter_board_passes_visible_then_accepted_flag_and_the_in_progress_answer() {
        let sheet = Sheet::with(vec![
            // Bears' 3 is set, its 6 is not: the entry is there only if 3 is read as the VisibleFlag.
            row(1, BOARD, 3, 6, "lot100pt_bears"),
            row(2, BOARD, 6, 4, "wrd100pt_far_afield"),
        ]);
        let board = shown(&sheet, &[], &["wrd100pt_far_afield"]);
        let entries: Vec<_> = board
            .entries
            .iter()
            .map(|e| (e.plot_res_ref.as_str(), e.accepted_flag, e.accepted))
            .collect();
        assert_eq!(
            entries,
            [("lot100pt_bears", 6, false), ("wrd100pt_far_afield", 4, true)]
        );
    }

    /// ShowChantersGUI run by a script over `Tables` with these cells on the stack: the command's result and the stack after.
    fn show_chanters_gui(w: &mut World, cells: &[Value]) -> (Result<(), String>, Vec<Value>) {
        use crate::scripting::commands::names::SHOW_CHANTERS_GUI;
        use crate::scripting::machine::Machine;
        let mut ops: Vec<Op> = cells.iter().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: SHOW_CHANTERS_GUI,
            args: 1,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let result = machine.run(&script, &mut functions(w)).map_err(|e| e.to_string());
        (result, machine.stack().to_vec())
    }

    /// ShowChantersGUI (0x00662F40) pops one int (StackPopInteger at 0x00662F81) and pushes nothing.
    #[test]
    fn open_chanters_gui_pops_one_int_and_pushes_nothing() {
        let (mut w, _) = board_world();
        let (result, stack) = show_chanters_gui(&mut w, &[Value::Int(3)]);
        assert!(result.is_ok(), "{result:?}");
        assert!(stack.is_empty(), "{stack:?}");
        assert_eq!(w.chanter_board().as_ref().map(|b| b.id), Some(3));
    }

    /// 0x00662F88: a cell that is no int (or none) fails the command (-639 at 0x00662F8A) before the board is built.
    #[test]
    fn open_chanters_gui_without_an_int_fails_and_builds_no_board() {
        let (mut w, _) = board_world();
        assert!(show_chanters_gui(&mut w, &[]).0.is_err());
        assert!(show_chanters_gui(&mut w, &[Value::Float(3.0)]).0.is_err());
        assert!(show_chanters_gui(&mut w, &[Value::String("3".into())]).0.is_err());
        assert!(w.chanter_board().is_none());
    }

    /// 0x00662F91..0x00662FA3: the popped int is the board BuildChanterBoard builds, kept as it built it.
    #[test]
    fn open_chanters_gui_builds_the_board_it_is_given() {
        let (mut w, _) = board_world();
        assert!(show_chanters_gui(&mut w, &[Value::Int(3)]).0.is_ok());
        let kept = w.chanter_board().clone().expect("the board is kept");
        let (mut fresh, _) = board_world();
        let built = functions(&mut fresh).build_chanter_board(3);
        assert_eq!(kept, built);
        assert_eq!(refs(&kept), ["lot100pt_bears", "wrd100pt_far_afield"]);
        assert_eq!(kept.header, "text 337587");
    }

    /// BuildChanterBoard (0x006F46A0) clears the old board first: a second ShowChantersGUI leaves only its own board.
    #[test]
    fn open_chanters_gui_again_replaces_the_first_board() {
        let (mut w, _) = board_world();
        assert!(show_chanters_gui(&mut w, &[Value::Int(3)]).0.is_ok());
        assert!(show_chanters_gui(&mut w, &[Value::Int(7)]).0.is_ok());
        let board = w.chanter_board().as_ref().expect("a board is kept");
        assert_eq!((board.id, board.header.as_str()), (7, "?Camp"));
        assert!(board.entries.is_empty());
    }

    /// 0x00662FA8..0x00663004: the board is asked for as the full-screen GUI L"Chanters" (0xB07F44), the Chanter's board's
    /// scene, and the command answers 0: a board is kept for that screen even where the row gives it nothing.
    #[test]
    fn open_chanters_gui_asks_for_the_chanters_screen_and_succeeds() {
        assert_eq!(
            crate::gui::full_screen::Screen::named("Chanters"),
            Some(crate::gui::full_screen::Screen::Chanters)
        );
        let (mut w, _) = board_world();
        let (result, _) = show_chanters_gui(&mut w, &[Value::Int(9)]);
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(w.chanter_board().as_ref().map(|b| b.id), Some(9));
    }

    /// 0x006F48E5: a row whose ID the table does not give is read as row 0.
    #[test]
    fn build_chanter_board_reads_a_row_without_an_id_as_row_zero() {
        let sheet = Sheet::with(vec![
            row(5, BOARD, 6, 2, "wrd100pt_far_afield"),
            PlotRow(None, Some(BOARD), Some(6), Some(2), Some("wrd100pt_far_afield")),
            row(0, BOARD, 3, 2, "lot100pt_bears"),
        ]);
        assert_eq!(
            refs(&shown(&sheet, &[], &[])),
            ["wrd100pt_far_afield", "lot100pt_bears", "lot100pt_bears"]
        );
    }
}
