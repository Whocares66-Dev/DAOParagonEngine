//! The Chanter's board as the movie reads it (`Journal.ChanterBoard.*`, #153): a path below the board and the list's
//! size. Moved from the app's ui/chanters.rs (#392).

use crate::game::chanters::ChanterBoard;

pub const ENTRIES: &str = "Journal.ChanterBoard.ChanterEntries";

/// A path below `Journal.ChanterBoard`.
pub fn get(board: &ChanterBoard, rest: &[&str]) -> Option<String> {
    use super::openers::{flag, index};
    match rest {
        ["Header"] => Some(board.header.clone()),
        ["ChanterEntries"] => Some(board.entries.len().to_string()),
        ["ChanterEntries", n, tail @ ..] => {
            let e = board.entries.get(index(n)?)?;
            match tail {
                ["PlotName"] => Some(e.plot_name.clone()),
                ["JournalText"] => Some(e.journal_text.clone()),
                ["PlotResRef"] => Some(e.plot_res_ref.clone()),
                ["Accepted"] => Some(flag(e.accepted)),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::chanters::ChanterEntry;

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
        let tree = crate::gui::tree::Tree {
            chanters: Some(board),
            ..Default::default()
        };
        assert_eq!(
            tree.get("Journal.ChanterBoard.ChanterEntries.1.Accepted").as_deref(),
            Some("1")
        );
    }
}
