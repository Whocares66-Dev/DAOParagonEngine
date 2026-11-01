//! The Chanter's board (#153): the game's chanters.gfx (the full-screen GUI `Chanters`, scene 0x16, layer 3, no book),
//! opened where a script calls ShowChantersGUI. The board's rules (which quests it lists, Accept, Clear) are
//! paragon-script's `chanters` module, read from the exe's handlers; this file is the screen: the movie's paths, the
//! request taken, the messages routed.
//!
//! What was taken from where:
//! - The movie (chanters.gfx's ActionScript, FFDec export of the install's movie, class `Chanters`): it observes
//!   `Journal.ChanterBoard.Header`, counts `Journal.ChanterBoard.ChanterEntries` (GetNumMembers) and reads each entry's
//!   `.PlotName`, `.JournalText`, `.PlotResRef` and `.Accepted`; Accept sends `Journal.AcceptChantersQuest <index>` and reads
//!   `.Accepted` straight after, playing the seal and disabling the button when it is 1; Close sends
//!   `GUI.HideFullScreenGUI`; `FinishScene` sends `Journal.ClearChanterBoard`.
//! - The engine (DAOLib dev/GUI.md, "The Chanter's board" and the table of scenes): ShowChantersGUI (0x00662F40) builds the
//!   board and opens the full-screen GUI, which is GameModeGUI's (the game paused, the GUI context's Escape hiding it);
//!   AcceptChantersQuestMessage sets the entry's Accepted at once, before the plot flag, so the movie's read after its send
//!   sees it: here the screen's copy of the entry is marked as the message is sent (the hook's `accepted_now`), and the
//!   world's rule runs with the frame's messages.
//!
//! - Showing the scene raises EVENT_TYPE_GUI_OPENED with GUI_CHANTERS (22) (gui.rs's scene_events): module_core's
//!   TUT_CHANTERS_BOARD tutorial.
//!
//! Not done: the board's Texture (the movie reads no path for it).

use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use crate::ui::tree::Screen;
use bevy::prelude::*;
use paragon_script::ChanterBoard;

/// The entries' list, as the movie names it.
const ENTRIES: &str = "Journal.ChanterBoard.ChanterEntries";

/// A path below `Journal.ChanterBoard`.
pub fn get(board: &ChanterBoard, rest: &[&str]) -> Option<String> {
    match rest {
        ["Header"] => Some(board.header.clone()),
        ["ChanterEntries"] => Some(board.entries.len().to_string()),
        ["ChanterEntries", n, tail @ ..] => {
            let e = board.entries.get(n.parse::<usize>().ok()?)?;
            match tail {
                ["PlotName"] => Some(e.plot_name.clone()),
                ["JournalText"] => Some(e.journal_text.clone()),
                ["PlotResRef"] => Some(e.plot_res_ref.clone()),
                ["Accepted"] => Some(u8::from(e.accepted).to_string()),
                _ => None,
            }
        }
        _ => None,
    }
}

/// How many entries the board's list has (`GetNumMembers Journal.ChanterBoard.ChanterEntries`), none for another path.
pub fn count(board: Option<&ChanterBoard>, path: &str) -> Option<usize> {
    (path == ENTRIES).then(|| board.map_or(0, |b| b.entries.len()))
}

/// The movie's Accept, as it is sent: the screen's entry is accepted at once, as the engine's handler sets Accepted before
/// anything else, so the movie's own read right after its send sees it. (The plot flag is the world's, set with the frame's
/// messages.) An index past the entries is left, as the handler refuses it.
pub fn accepted_now(tree: &mut crate::ui::tree::Tree, message: &str) {
    if let Some(index) = message
        .strip_prefix("Journal.AcceptChantersQuest ")
        .and_then(|n| n.trim().parse::<usize>().ok())
        && let Some(entry) = tree.chanters.as_mut().and_then(|b| b.entries.get_mut(index))
    {
        entry.accepted = true;
    }
}

/// ShowChantersGUI's board, opened once nothing else is up and no conversation or cutscene runs; the screen's copy kept as
/// the world's board; the board let go when the screen is closed (the movie's FinishScene has asked for it already, unless
/// the movie is not played).
pub(crate) fn open(tree: Res<SharedTree>, mut world: ResMut<ScriptWorld>, mut up: Local<bool>) {
    let mut t = tree.0.lock().unwrap();
    if t.front_end != 2 {
        return;
    }
    if t.screen == Screen::Chanters {
        *up = true;
        t.chanters.clone_from(&world.0.chanter_board);
        return;
    }
    if *up {
        *up = false;
        t.chanters = None;
        world.0.chanter_board = None;
        info!("gui: chanter's board closed");
        return;
    }
    let Some(board) = world.0.chanter_board.as_ref() else {
        return;
    };
    if t.game_mode.is_dialog_or_cutscene() || t.popup || t.any_screen() {
        return;
    }
    info!(
        "gui: chanter's board {} opened: {:?}",
        board.id,
        board
            .entries
            .iter()
            .map(|e| (e.plot_res_ref.as_str(), e.accepted))
            .collect::<Vec<_>>()
    );
    t.chanters = Some(board.clone());
    t.screen = Screen::Chanters;
    t.pushed.clear();
    t.closing = false;
    t.finished = false;
    world.0.interface.open_container = None;
}

/// The board's messages: Accept (the plot's flag set, its script run) and Clear. True where it was one.
pub(crate) fn message(
    message: &str,
    tree: &SharedTree,
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &crate::conversation::dialogue::Talks,
) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    match name {
        "Journal.AcceptChantersQuest" | "AcceptChantersQuestMessage" => {
            let Ok(index) = args.trim().parse::<usize>() else {
                return true;
            };
            let done = crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
                f.accept_chanters_quest(index)
            });
            let entry = world
                .0
                .chanter_board
                .as_ref()
                .and_then(|b| b.entries.get(index))
                .map(|e| (e.plot_res_ref.clone(), e.accepted_flag));
            info!("gui: chanter's board: accept {index} {entry:?}: {done}");
            tree.0.lock().unwrap().chanters.clone_from(&world.0.chanter_board);
        }
        "Journal.ClearChanterBoard" | "ClearChanterBoardMessage" => {
            world.0.chanter_board = None;
            tree.0.lock().unwrap().chanters = None;
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_script::ChanterEntry;

    #[test]
    fn the_movie_reads_the_board_and_its_accept_is_seen_at_once() {
        let board = ChanterBoard {
            header: "Lothering".into(),
            entries: vec![
                ChanterEntry {
                    plot_name: "Bears".into(),
                    journal_text: "Kill them".into(),
                    plot_res_ref: "lot100pt_bears".into(),
                    ..ChanterEntry::default()
                },
                ChanterEntry {
                    accepted: true,
                    ..ChanterEntry::default()
                },
            ],
            ..ChanterBoard::default()
        };
        assert_eq!(get(&board, &["Header"]).as_deref(), Some("Lothering"));
        assert_eq!(
            get(&board, &["ChanterEntries", "0", "PlotName"]).as_deref(),
            Some("Bears")
        );
        assert_eq!(get(&board, &["ChanterEntries", "0", "Accepted"]).as_deref(), Some("0"));
        assert_eq!(get(&board, &["ChanterEntries", "1", "Accepted"]).as_deref(), Some("1"));
        assert_eq!(get(&board, &["ChanterEntries", "2", "PlotName"]), None);
        assert_eq!(count(Some(&board), ENTRIES), Some(2));
        assert_eq!(count(None, ENTRIES), Some(0));
        assert_eq!(count(Some(&board), "Journal.PlotList"), None);
        let mut tree = crate::ui::tree::Tree {
            chanters: Some(board),
            ..Default::default()
        };
        accepted_now(&mut tree, "Journal.AcceptChantersQuest 0");
        accepted_now(&mut tree, "Journal.AcceptChantersQuest 7");
        assert!(tree.chanters.as_ref().unwrap().entries[0].accepted);
    }
}
