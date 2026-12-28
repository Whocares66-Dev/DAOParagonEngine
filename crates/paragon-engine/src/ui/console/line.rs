//! The developer console's input line: its text, the cursor and the selection, edited as a terminal's line is.

use std::ops::Range;

/// Maximum input length in characters.
const MAX_INPUT_CHARS: usize = 256;

/// A place in the line, relative to the cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    Start,
    End,
}

/// The line cut where its look changes, in order: `selected` and `selected_rest` are the selection on either side of
/// the character `under_cursor` (empty at the line's end).
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Runs<'a> {
    pub head: &'a str,
    pub selected: &'a str,
    pub under_cursor: &'a str,
    pub selected_rest: &'a str,
    pub tail: &'a str,
}

#[derive(Debug, Default)]
pub(super) struct InputLine {
    text: String,
    /// Byte offset of the cursor, always on a character boundary.
    cursor: usize,
    /// The selection's other end.
    anchor: Option<usize>,
}

impl InputLine {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn before_cursor(&self) -> &str {
        &self.text[..self.cursor]
    }

    pub fn at_end(&self) -> bool {
        self.cursor == self.text.len()
    }

    /// Replaces the whole line, with the cursor at its end.
    pub fn set(&mut self, text: String) {
        self.cursor = text.len();
        self.text = text;
        self.anchor = None;
    }

    /// Empties the line and answers what it held.
    pub fn take(&mut self) -> String {
        std::mem::take(self).text
    }

    fn selection(&self) -> Option<Range<usize>> {
        let anchor = self.anchor.filter(|&anchor| anchor != self.cursor)?;
        Some(anchor.min(self.cursor)..anchor.max(self.cursor))
    }

    pub fn selected(&self) -> Option<&str> {
        self.selection().map(|range| &self.text[range])
    }

    pub fn select_all(&mut self) {
        self.anchor = Some(0);
        self.cursor = self.text.len();
    }

    /// Moves the cursor, growing the selection with `extend` and dropping it without. As in any text field, a plain
    /// Left or Right first goes to the selection's own edge.
    pub fn move_cursor(&mut self, motion: Motion, extend: bool) {
        if extend {
            self.anchor.get_or_insert(self.cursor);
            self.cursor = self.target(motion);
            return;
        }
        self.cursor = match (self.selection(), motion) {
            (Some(range), Motion::Left) => range.start,
            (Some(range), Motion::Right) => range.end,
            _ => self.target(motion),
        };
        self.anchor = None;
    }

    /// Deletes the selection, or without one everything between the cursor and `motion`.
    pub fn delete(&mut self, motion: Motion) {
        let range = self.selection().unwrap_or_else(|| {
            let target = self.target(motion);
            target.min(self.cursor)..target.max(self.cursor)
        });
        self.remove(range);
    }

    /// Types `text` over the selection: line breaks become single spaces, control characters are dropped, and the line
    /// stops at [`MAX_INPUT_CHARS`].
    pub fn insert(&mut self, text: &str) {
        if let Some(range) = self.selection() {
            self.remove(range);
        }
        self.anchor = None;
        let mut room = MAX_INPUT_CHARS.saturating_sub(self.text.chars().count());
        for ch in text.trim_end_matches(['\r', '\n']).chars() {
            let ch = match ch {
                '\r' | '\n' if matches!(self.before_cursor().chars().next_back(), None | Some(' ')) => continue,
                '\r' | '\n' => ' ',
                _ if ch.is_control() => continue,
                _ => ch,
            };
            if room == 0 {
                break;
            }
            room -= 1;
            self.text.insert(self.cursor, ch);
            self.cursor += ch.len_utf8();
        }
    }

    /// Puts `completed` in place of the text from `start` to the cursor, and leaves the cursor after one space.
    pub fn complete(&mut self, start: usize, completed: &str) {
        self.replace_before_cursor(start, completed);
        if self.text[self.cursor..].starts_with(' ') {
            self.cursor += 1;
        } else {
            self.insert(" ");
        }
    }

    /// Puts `text` in place of the text from `start` to the cursor.
    pub fn replace_before_cursor(&mut self, start: usize, text: &str) {
        self.remove(start..self.cursor);
        self.insert(text);
    }

    pub fn runs(&self) -> Runs<'_> {
        let selection = self.selection().unwrap_or(self.cursor..self.cursor);
        let after_cursor = self.cursor + self.text[self.cursor..].chars().next().map_or(0, char::len_utf8);
        let tail = selection.end.max(after_cursor);
        Runs {
            head: &self.text[..selection.start],
            selected: &self.text[selection.start..self.cursor],
            under_cursor: &self.text[self.cursor..after_cursor],
            selected_rest: &self.text[after_cursor..tail],
            tail: &self.text[tail..],
        }
    }

    fn remove(&mut self, range: Range<usize>) {
        self.cursor = range.start;
        self.anchor = None;
        self.text.replace_range(range, "");
    }

    fn target(&self, motion: Motion) -> usize {
        let (before, after) = self.text.split_at(self.cursor);
        match motion {
            Motion::Left => before.char_indices().next_back().map_or(0, |(at, _)| at),
            Motion::Right => self.cursor + after.chars().next().map_or(0, char::len_utf8),
            Motion::WordLeft => {
                let word_end = before.trim_end();
                word_end
                    .char_indices()
                    .rfind(|(_, ch)| ch.is_whitespace())
                    .map_or(0, |(at, ch)| at + ch.len_utf8())
            }
            Motion::WordRight => {
                let word = after.trim_start();
                let word_start = self.text.len() - word.len();
                word_start + word.find(char::is_whitespace).unwrap_or(word.len())
            }
            Motion::Start => 0,
            Motion::End => self.text.len(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> InputLine {
        let mut line = InputLine::default();
        line.set(text.to_owned());
        line
    }

    #[test]
    fn words_and_characters_are_moved_over_and_deleted_whole() {
        let mut l = line("runscript additem  é");
        l.move_cursor(Motion::Left, false);
        assert_eq!(l.before_cursor(), "runscript additem  ");
        l.move_cursor(Motion::WordLeft, false);
        assert_eq!(l.before_cursor(), "runscript ");
        l.move_cursor(Motion::WordRight, false);
        assert_eq!(l.before_cursor(), "runscript additem");
        l.delete(Motion::WordLeft);
        assert_eq!(l.text(), "runscript   é");
        l.delete(Motion::End);
        assert_eq!(l.text(), "runscript ");
        l.delete(Motion::Left);
        l.delete(Motion::Start);
        assert_eq!(l.text(), "");
        l.delete(Motion::WordLeft);
        l.move_cursor(Motion::Left, false);
        l.move_cursor(Motion::Right, false);
        assert_eq!(l.text(), "");
    }

    #[test]
    fn typing_and_deleting_replace_the_selection() {
        let mut l = line("abcd");
        l.move_cursor(Motion::Left, true);
        l.move_cursor(Motion::Left, true);
        assert_eq!(l.selected(), Some("cd"));
        l.insert("x");
        assert_eq!((l.text(), l.selected()), ("abx", None));
        l.select_all();
        l.move_cursor(Motion::Left, false);
        assert_eq!((l.before_cursor(), l.selected()), ("", None));
        l.select_all();
        l.delete(Motion::Left);
        assert_eq!(l.text(), "");
        l.select_all();
        assert_eq!(l.selected(), None, "an empty line has nothing to select");
    }

    #[test]
    fn runs_mark_the_selection_and_the_character_under_the_cursor() {
        let mut l = line("abcde");
        l.move_cursor(Motion::Left, false);
        l.move_cursor(Motion::Left, true);
        l.move_cursor(Motion::Left, true);
        let cursor_first = Runs {
            head: "ab",
            selected: "",
            under_cursor: "c",
            selected_rest: "d",
            tail: "e",
        };
        assert_eq!(l.runs(), cursor_first);
        l.select_all();
        let cursor_last = Runs {
            head: "",
            selected: "abcde",
            under_cursor: "",
            selected_rest: "",
            tail: "",
        };
        assert_eq!(l.runs(), cursor_last);
    }

    #[test]
    fn insertion_joins_lines_and_stops_at_the_limit() {
        let mut l = line("ad");
        l.move_cursor(Motion::Left, false);
        l.insert("\r\nb\r\n\tc\n");
        assert_eq!((l.text(), l.before_cursor()), ("a b cd", "a b c"));
        l.insert(&"x".repeat(MAX_INPUT_CHARS));
        assert_eq!(l.text().chars().count(), MAX_INPUT_CHARS);
    }

    #[test]
    fn completion_leaves_one_space_before_what_follows() {
        let mut l = line("run 5");
        l.move_cursor(Motion::WordLeft, false);
        l.move_cursor(Motion::Left, false);
        l.complete(0, "runscript");
        assert_eq!((l.text(), l.before_cursor()), ("runscript 5", "runscript "));
    }
}
