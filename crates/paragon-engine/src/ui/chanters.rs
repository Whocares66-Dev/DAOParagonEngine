//! The Chanter's board (#153): the game's chanters.gfx (the full-screen GUI `Chanters`, scene 0x16, layer 3, no book),
//! opened where a script calls ShowChantersGUI. The board's rules (which quests it lists, Accept, Clear) are
//! paragon-core's `chanters` module, read from the exe's handlers; this file is the screen: the movie's paths, the
//! request taken, the messages routed.
//!
//! What was taken from where:
//! - The movie (chanters.gfx's ActionScript, FFDec export of the install's movie, class `Chanters`): it observes
//!   `Journal.ChanterBoard.Header`, counts `Journal.ChanterBoard.ChanterEntries` (GetNumMembers) and reads each entry's
//!   `.PlotName`, `.JournalText`, `.PlotResRef` and `.Accepted`; Accept sends `Journal.AcceptChantersQuest <index>` and
//!   reads `.Accepted` straight after, playing the seal and disabling the button when it is 1; Close sends
//!   `GUI.HideFullScreenGUI`; `FinishScene` sends `Journal.ClearChanterBoard`.
//! - The engine (DAOLib dev/GUI.md, "The Chanter's board" and the table of scenes): ShowChantersGUI (0x00662F40) builds
//!   the board and opens the full-screen GUI, which is GameModeGUI's (the game paused, the GUI context's Escape hiding
//!   it); AcceptChantersQuestMessage sets the entry's Accepted at once, before the plot flag, so the movie's read after
//!   its send sees it: here the hook answers the message as it is sent (gui.rs `dispatch`) and the screen's copy of the
//!   board is made again from the world in the same call.
//!
//! - Showing the scene raises EVENT_TYPE_GUI_OPENED with GUI_CHANTERS (22) (gui.rs's scene_events): module_core's
//!   TUT_CHANTERS_BOARD tutorial.
//!
//! Not done: the board's Texture (the movie reads no path for it).

use crate::ui::gui::SharedTree;
use bevy::prelude::*;
use paragon_core::game::chanters::accept_chanters_quest;
use paragon_core::game::chanters::clear_chanter_board;
use paragon_core::gui::full_screen::Screen;

/// The board screen's show: the journal's board, as ShowChantersGUI built it (core's `Tree::show_panel`).
pub(crate) fn on_show(cx: &mut crate::ui::gui::dispatch::Cx) {
    cx.tree.lock().show_panel(cx.world, Screen::Chanters);
    if let Some(board) = cx.world.chanter_board() {
        info!(
            "gui: chanter's board {} opened: {:?}",
            board.id,
            board
                .entries
                .iter()
                .map(|e| (e.plot_res_ref.as_str(), e.accepted))
                .collect::<Vec<_>>()
        );
    }
}

/// The board screen's close: the board let go (the movie's FinishScene has asked for it already, unless the movie is
/// not played).
pub(crate) fn close(cx: &mut crate::ui::gui::dispatch::Cx) {
    cx.tree.lock().close_panel(Screen::Chanters);
    clear_chanter_board(cx.world);
    info!("gui: chanter's board closed");
}

/// The board's messages: Accept (the plot's flag set, its script run) and Clear. True where it was one.
pub(crate) fn message(
    message: &str,
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: &crate::conversation::dialogue::talks::Talks,
) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    match name {
        "Journal.AcceptChantersQuest" | "AcceptChantersQuestMessage" => {
            let Ok(index) = args.trim().parse::<usize>() else {
                return true;
            };
            let done = crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
                accept_chanters_quest(&mut f.game, index)
            });
            let entry = world
                .chanter_board()
                .as_ref()
                .and_then(|b| b.entries.get(index))
                .map(|e| (e.plot_res_ref.clone(), e.accepted_flag));
            info!("gui: chanter's board: accept {index} {entry:?}: {done}");
            tree.lock().chanters.clone_from(world.chanter_board());
        }
        "Journal.ClearChanterBoard" | "ClearChanterBoardMessage" => {
            clear_chanter_board(world);
            tree.lock().chanters = None;
        }
        _ => return false,
    }
    true
}
