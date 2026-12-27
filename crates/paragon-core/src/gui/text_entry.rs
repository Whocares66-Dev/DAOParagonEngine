//! Text entry with the pad. A console movie that wants a name (`GUI.ConsoleEnterStringMessage`) leaves the typing to the
//! console's own keyboard, which is the system's and not the game's: this one takes its place. The movie's words are
//! `GUI.ConsoleTitleString` and `GUI.ConsoleDefaultString`; what was entered goes back as `GUI.ConsoleString`, and
//! `GUI.KeyboardCanceled` says whether it was given up (`AppearanceSoundSetScene.as`, `PopupLayer.as`).

use super::controller::{GamepadMovieEvent, button_id, event_type};
use super::tree::Tree;

/// The longest text: what the box of `popuplayer.gfx` takes (`TextField.maxChars` in `PopupLayer.as`).
pub const LIMIT: usize = 20;

/// The sets of letters, turned through with [`Key::Letters`].
const LETTERS: [&[&str]; 3] = [
    &["1234567890", "qwertyuiop", "asdfghjkl'", "zxcvbnm-.,"],
    &["àáâäãåąæçć", "čďèéêëęěìí", "îïłñńňòóôö", "őøœřśšßťùú", "ûüůűýźżž"],
    &["1234567890", "йцукенгшщзхъ", "фывапролджэё", "ячсмитьбю-"],
];
const CYRILLIC: usize = 2;

/// A key of the keyboard shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Letter(char),
    Shift,
    /// The next set of letters.
    Letters,
    Space,
    Delete,
    Done,
}

/// The last row, below every set of letters.
const ACTIONS: [Key; 5] = [Key::Shift, Key::Letters, Key::Space, Key::Delete, Key::Done];

/// How the entry ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Entered(String),
    Canceled,
}

/// The text being entered and where the keyboard stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEntry {
    pub title: String,
    pub text: String,
    /// The next letter is a capital: at the start of the text, and once after [`Key::Shift`].
    pub shift: bool,
    letters: usize,
    row: usize,
    column: usize,
}

impl TextEntry {
    pub fn new(title: &str, text: &str) -> Self {
        let text: String = text.chars().take(LIMIT).collect();
        Self {
            title: title.to_owned(),
            shift: text.is_empty(),
            letters: if text.chars().any(|c| matches!(c, '\u{400}'..='\u{4ff}')) {
                CYRILLIC
            } else {
                0
            },
            // On the first row of letters.
            row: 1,
            column: 0,
            text,
        }
    }

    /// The keys, row by row.
    pub fn rows(&self) -> Vec<Vec<Key>> {
        LETTERS[self.letters]
            .iter()
            .map(|row| row.chars().map(|c| Key::Letter(self.cased(c))).collect())
            .chain([ACTIONS.to_vec()])
            .collect()
    }

    /// The row and column of the key chosen.
    pub fn chosen(&self) -> (usize, usize) {
        (self.row, self.column)
    }

    /// The first letters of the set [`Key::Letters`] turns to.
    pub fn next_letters(&self) -> String {
        let next = LETTERS[(self.letters + 1) % LETTERS.len()];
        // The rows of digits are the same in two of the sets.
        let row = if next[0].starts_with('1') { next[1] } else { next[0] };
        row.chars().take(3).collect()
    }

    fn cased(&self, letter: char) -> char {
        let mut upper = letter.to_uppercase();
        match (self.shift, upper.next(), upper.next()) {
            (true, Some(one), None) => one,
            _ => letter,
        }
    }

    /// Types `text`, from the keyboard's keys or these.
    pub fn insert(&mut self, text: &str) {
        for c in text.chars().filter(|c| !c.is_control()) {
            if self.text.chars().count() < LIMIT {
                self.text.push(c);
                self.shift = false;
            }
        }
    }

    pub fn delete(&mut self) {
        self.text.pop();
        self.shift = self.text.is_empty();
    }

    /// The text as entered; none while there is nothing, which the movies do not take for an answer.
    pub fn enter(&self) -> Option<Outcome> {
        let text = self.text.trim();
        (!text.is_empty()).then(|| Outcome::Entered(text.to_owned()))
    }

    fn turn_letters(&mut self) {
        self.letters = (self.letters + 1) % LETTERS.len();
        self.row = self.row.min(LETTERS[self.letters].len());
        self.column = self.column.min(self.rows()[self.row].len() - 1);
    }

    fn press(&mut self, key: Key) -> Option<Outcome> {
        match key {
            Key::Letter(c) => self.insert(c.encode_utf8(&mut [0; 4])),
            Key::Shift => self.shift = !self.shift,
            Key::Letters => self.turn_letters(),
            Key::Space => self.insert(" "),
            Key::Delete => self.delete(),
            Key::Done => return self.enter(),
        }
        None
    }

    fn go(&mut self, rows: isize, columns: isize) {
        let keys = self.rows();
        let wrap = |at: usize, by: isize, of: usize| (at as isize + by).rem_euclid(of as isize) as usize;
        let from = keys[self.row].len();
        self.row = wrap(self.row, rows, keys.len());
        let to = keys[self.row].len();
        // The key above or below, the rows being of one width with fewer or more keys.
        self.column = wrap((self.column * 2 + 1) * to / (from * 2), columns, to);
    }

    /// One event of the pad. A held direction or X repeats; every other button counts once a press.
    pub fn pad(&mut self, event: GamepadMovieEvent) -> Option<Outcome> {
        let pressed = event.event_type == event_type::PRESSED;
        if !pressed && event.event_type != event_type::REPEAT {
            return None;
        }
        match event.button {
            button_id::DPAD_UP | button_id::LEFT_THUMB_UP => self.go(-1, 0),
            button_id::DPAD_DOWN | button_id::LEFT_THUMB_DOWN => self.go(1, 0),
            button_id::DPAD_LEFT | button_id::LEFT_THUMB_LEFT => self.go(0, -1),
            button_id::DPAD_RIGHT | button_id::LEFT_THUMB_RIGHT => self.go(0, 1),
            button_id::LEFT_ACTION => self.delete(),
            _ if !pressed => {}
            button_id::BOTTOM_ACTION => return self.press(self.rows()[self.row][self.column]),
            button_id::TOP_ACTION => self.insert(" "),
            button_id::LEFT_SHOULDER => self.shift = !self.shift,
            button_id::RIGHT_SHOULDER => self.turn_letters(),
            button_id::START => return self.enter(),
            button_id::RIGHT_ACTION => return Some(Outcome::Canceled),
            _ => {}
        }
        None
    }
}

impl Tree {
    /// `GUI.ConsoleEnterStringMessage`: the keyboard comes up with the movie's title and text.
    pub fn open_text_entry(&mut self) {
        let written = |name: &str| self.written.get(name).cloned().unwrap_or_default();
        let (title, text) = (written("GUI.ConsoleTitleString"), written("GUI.ConsoleDefaultString"));
        // Character creation has put its own default there already and keeps it where the keyboard is given up; what
        // else is there is an older answer, which a box would take for this one's.
        if written("GUI.ConsoleString") != text {
            self.written.insert("GUI.ConsoleString".into(), String::new());
        }
        self.controller.text_entry = Some(TextEntry::new(&title, &text));
    }

    /// The keyboard goes away and the movie is told what was entered. Character creation waits for its
    /// `ConsoleKeyboardComplete`, which goes on to the appearance unless the keyboard was given up. A box of the popup
    /// layer has hidden itself behind the keyboard and hears nothing of one given up, so its second button, which
    /// cancels it, is pressed for it.
    pub fn close_text_entry(&mut self, outcome: Outcome) {
        self.controller.text_entry = None;
        let canceled = outcome == Outcome::Canceled;
        self.written
            .insert("GUI.KeyboardCanceled".into(), u8::from(canceled).to_string());
        match outcome {
            Outcome::Entered(text) => {
                self.written.insert("GUI.ConsoleString".into(), text);
            }
            Outcome::Canceled => self.invokes.push(super::views::Invoke::new(
                super::full_screen::Screen::PopupLayer.movie(),
                "PopupLayer.ms_mcPopup.Buttons_mc.Button2_mc",
                "SimulateButtonPush",
            )),
        }
        self.invokes.push(super::views::Invoke::new(
            super::views::CHARGEN_MOVIE,
            "RaceGenderScene",
            "ConsoleKeyboardComplete",
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(entry: &mut TextEntry, buttons: &[u8]) -> Option<Outcome> {
        buttons
            .iter()
            .fold(None, |_, &b| entry.pad(GamepadMovieEvent::pressed(b)))
    }

    #[test]
    fn a_name_is_entered_with_the_pad() {
        use button_id::*;
        let mut entry = TextEntry::new("Enter Name", "");
        assert_eq!(press(&mut entry, &[START]), None, "nothing is no answer");
        // Q, then a small w beside it, a space, then X takes the space back.
        press(
            &mut entry,
            &[BOTTOM_ACTION, DPAD_RIGHT, BOTTOM_ACTION, TOP_ACTION, LEFT_ACTION],
        );
        assert_eq!(entry.text, "Qw");
        assert_eq!(press(&mut entry, &[START]), Some(Outcome::Entered("Qw".into())));
        assert_eq!(press(&mut entry, &[RIGHT_ACTION]), Some(Outcome::Canceled));
        // A held A is one letter; a held direction goes on.
        entry.pad(GamepadMovieEvent::repeat(BOTTOM_ACTION));
        assert_eq!(entry.text, "Qw");
        entry.pad(GamepadMovieEvent::repeat(DPAD_RIGHT));
        assert_eq!(entry.chosen(), (1, 2));
    }

    #[test]
    fn every_key_of_every_set_is_reached_and_the_text_is_no_longer_than_the_box() {
        let mut entry = TextEntry::new("", "");
        for set in 0..LETTERS.len() {
            assert_eq!(entry.letters, set);
            let rows = entry.rows();
            for (row, keys) in rows.iter().enumerate() {
                for column in 0..keys.len() {
                    (entry.row, entry.column) = (row, column);
                    for (rows, columns) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                        entry.go(rows, columns);
                        assert!(entry.column < entry.rows()[entry.row].len());
                    }
                }
            }
            entry.turn_letters();
        }
        entry.insert(&"é".repeat(LIMIT + 5));
        assert_eq!(entry.text.chars().count(), LIMIT);
        assert_eq!(TextEntry::new("", "Дункан").rows()[1][0], Key::Letter('й'));
    }

    #[test]
    fn the_movie_is_told_the_text_or_that_it_was_given_up() {
        let mut tree = Tree::default();
        let mut write = |k: &str, v: &str| tree.written.insert(k.into(), v.into());
        write("GUI.ConsoleTitleString", "Enter Name");
        write("GUI.ConsoleDefaultString", "Alim");
        write("GUI.ConsoleString", "an older answer");
        tree.open_text_entry();
        assert_eq!(tree.get("GUI.ConsoleString").as_deref(), Some(""));
        assert_eq!(tree.controller.text_entry, Some(TextEntry::new("Enter Name", "Alim")));
        tree.close_text_entry(Outcome::Entered("Duncan".into()));
        assert_eq!(tree.controller.text_entry, None);
        assert_eq!(tree.get("GUI.ConsoleString").as_deref(), Some("Duncan"));
        assert_eq!(tree.get("GUI.KeyboardCanceled").as_deref(), Some("0"));
        let called = |tree: &Tree| tree.invokes.iter().map(|i| i.method.clone()).collect::<Vec<_>>();
        assert_eq!(called(&tree), ["ConsoleKeyboardComplete"]);
        // Character creation's default stays where the keyboard is given up.
        tree.written.insert("GUI.ConsoleString".into(), "Alim".into());
        tree.open_text_entry();
        tree.close_text_entry(Outcome::Canceled);
        assert_eq!(tree.get("GUI.ConsoleString").as_deref(), Some("Alim"));
        assert_eq!(tree.get("GUI.KeyboardCanceled").as_deref(), Some("1"));
        assert_eq!(called(&tree)[1..], ["SimulateButtonPush", "ConsoleKeyboardComplete"]);
    }
}
