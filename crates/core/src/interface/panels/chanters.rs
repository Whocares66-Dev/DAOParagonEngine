//! The Chanter's board as the movie reads it (`Journal.ChanterBoard.*`, #153): a path below the board and the list's size. Moved from the app's ui/chanters.rs (#392).

use crate::ChanterBoard;

pub const ENTRIES: &str = "Journal.ChanterBoard.ChanterEntries";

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
