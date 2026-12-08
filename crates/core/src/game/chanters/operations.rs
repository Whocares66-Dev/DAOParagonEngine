use super::{ChanterBoard, JOB_BOARD_PLOTS, JOB_BOARDS};
use crate::game::Game;
use crate::scripting::commands::Functions;
use crate::scripting::delivery::through_functions;
use crate::world::World;

/// `Journal::BuildChanterBoard` (0x006F46A0): the board `id`, built from the tables and the plots (each entry as
/// `ChanterBoard::AddEntry` 0x006F3370 makes it: the plot's visible flag set, its name, the flag's journal text,
/// the plot reference and the accepted flag). A board is always made; it stays empty, with no header or texture,
/// where `jobboards`, the row's Texture, Label or HeaderStrID, or `jobboardplots` is missing (0x006F4745,
/// 0x006F47C7, 0x006F47E4).
pub fn build_chanter_board(game: &mut Game<'_>, id: i32) -> ChanterBoard {
    let mut board = ChanterBoard {
        id,
        ..ChanterBoard::default()
    };
    let Some(data) = game.tables else { return board };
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
        if game.world.plots().journal.is_in_completed_plots(&plot_ref) {
            continue;
        }
        let accepted = game.world.plots().journal.is_in_plot_list(&plot_ref);
        board.add_entry_owned(game, plot_ref, visible, accepted_flag, accepted);
    }
    board
}

/// ShowChantersGUI(n) (0x00662F40): the board built and kept (the old one gone), then `SetFullScreenGUIMessage
/// ("Chanters")` sent to the GUI system (`Messages::Send` at 0x00662FEB).
pub fn show_chanters(game: &mut Game<'_>, id: i32) {
    let board = build_chanter_board(game, id);
    *game.world.chanter_board_mut() = Some(board);
    crate::gui::panels::openers::ask(
        game.world,
        crate::gui::panels::openers::ScreenAsk::FullScreen(crate::gui::full_screen::Screen::Chanters),
    );
}

/// `Journal::HandleMessage_AcceptChantersQuestMessage` (0x006EB850): the entry `index` accepted (its Accepted set
/// to 1, 0x006EB909), then its plot found by the PlotResRef (`ForScript_GetPlotGUID` 0x0075CB30, at 0x006EB948)
/// and, where it is, its AcceptedFlag set TRUE with the script called, the owner the controlled creature
/// (`GetControlledCreatureId` 0x005D5CA0, at 0x006EB957; `PlotManager::SetPlotFlag` 0x0075F7E0). An unresolved plot
/// still answers true. False for an index past the entries (0x006EB8B3) or no board.
pub fn accept_chanters_quest(game: &mut Game<'_>, index: usize) -> bool {
    let flag = {
        let Some(entry) = game
            .world
            .chanter_board_mut()
            .as_mut()
            .and_then(|b| b.entries.get_mut(index))
        else {
            return false;
        };
        entry.accepted = true;
        entry.accepted_flag
    };
    let guid = game
        .world
        .chanter_board()
        .as_ref()
        .and_then(|b| b.entries.get(index))
        .and_then(|e| game.world.plots().manager.guid_by_resref(&e.plot_res_ref))
        .map(str::to_owned);
    if let Some(guid) = guid {
        let owner = crate::game::party::selection::controlled(game.world.party_state());
        through_functions(game, |f| f.set_plot_flag(&guid, flag, true, owner, true));
    }
    true
}

/// `Journal::ClearChanterBoard` (0x006F2580), which ClearChanterBoardMessage (0x006F3BC0) runs: with a board, its
/// entries and the board freed and the journal's ChanterBoard attribute left empty (its change told to its
/// observers, the attribute's slot +0x24 at 0x006F25D7: here the screen's copy, which the host takes again); with
/// none, nothing.
pub fn clear_chanter_board(world: &mut World) {
    *world.chanter_board_mut() = None;
}

impl Functions<'_> {
    pub fn show_chanters(&mut self, id: i32) {
        show_chanters(&mut self.game, id);
    }

    pub fn accept_chanters_quest(&mut self, index: usize) -> bool {
        accept_chanters_quest(&mut self.game, index)
    }

    pub fn clear_chanter_board(&mut self) {
        clear_chanter_board(self.game.world);
    }
}
