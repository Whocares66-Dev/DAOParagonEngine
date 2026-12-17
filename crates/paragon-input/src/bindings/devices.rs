use crate::word::{Device, InputWord, Modifiers, mouse};

/// The last mouse button's code (`InputCode::IsMouseButton` 0x00880630: 0x0C to 0x13).
pub(super) const LAST_MOUSE_BUTTON: u16 = 0x13;

/// A mouse button's code as the engine numbers it: the first two swapped when `SwapMouseButtons` is set (0x0087E0E0
/// compares the word's code with `0x0C + option` and `0x0D - option`; the event read swaps the same two, 0x0087FF40).
pub fn swapped_mouse_code(code: u16, swapped: bool) -> u16 {
    match (swapped, code) {
        (true, mouse::LEFT) => mouse::RIGHT,
        (true, mouse::RIGHT) => mouse::LEFT,
        _ => code,
    }
}

/// A device's answer to the state query: a button (0x00897420), an integer axis (0x00897430) or a stick axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Answer {
    Bool(bool),
    Int(i32),
    Float(f32),
}

/// What is held down now, as the devices know it.
pub trait Pressed {
    /// Whether the key of this DirectInput scancode is down.
    fn key_down(&self, scancode: u16) -> bool;
    /// Whether the mouse button the engine numbers `code` is down ([`swapped_mouse_code`] already applied).
    fn button_down(&self, code: u16) -> bool;
    /// A gamepad button or stick, if a pad is connected.
    fn gamepad(&self, _code: u16) -> Option<Answer> {
        None
    }
}

/// The devices' state this frame, as the state query reads it.
pub struct Devices<'a, P: Pressed> {
    pub pressed: &'a P,
    pub modifiers: Modifiers,
    /// The mouse's movement this frame, in whole pixels (+0x14, +0x18).
    pub motion: (i32, i32),
    /// The cursor's point as the window procedure keeps it on the device (the axes 0 and 1, +0x04, +0x08):
    /// [`held_cursor_point`].
    pub cursor: (i32, i32),
}

/// The cursor point the device holds when the window has none to give: both -1, the two words `OnWindowMessage` ORs
/// in at 0x00414F2B (the cursor held) and 0x00414FC2 (the cursor gone from the client area).
pub const NO_CURSOR_POINT: (i32, i32) = (-1, -1);

/// The cursor point `Eclipse::PlatformWin32::OnWindowMessage` (0x00414970) keeps on the raw input device (+0x04,
/// +0x08, `SetHeldCursorPoint` 0x0087DF00), which the axes answer (0x0087DE70):
///
/// - WM_MOUSEMOVE (0x200, 0x00414F10-0x00414F58): the client point, lParam's two signed words (`at`: the window's
///   cursor, which the app's window keeps from the same message), or [`NO_CURSOR_POINT`] while the cursor is `held`
///   (+0x5E, 0x00414F16). So the hold (`HoldCursor` 0x00414630, which writes the same -1s as it starts) hides the point
///   for as long as it lasts, and its release (`ReleaseCursor` 0x00414700) gives back the last client point (+0x94,
///   +0x98), where the cursor was held.
/// - WM_MOUSELEAVE (0x2A3, 0x00414FBE-0x00414FE3): [`NO_CURSOR_POINT`], until the next WM_MOUSEMOVE in the client
///   area: the app's window has no cursor (`at` none) for exactly that time.
///
/// Left: past the window's edge while the left button's capture lasts (`SetCapture`, 0x00414F82) the exe goes on
/// taking WM_MOUSEMOVE's point, negative or beyond the client's size; the app's window answers no cursor there, so the
/// point is [`NO_CURSOR_POINT`].
pub fn held_cursor_point(held: bool, at: Option<(i32, i32)>) -> (i32, i32) {
    match at {
        Some(at) if !held => at,
        _ => NO_CURSOR_POINT,
    }
}

impl<P: Pressed> Devices<'_, P> {
    /// The state query (slot 2, 0x0087E350 over the devices, 0x0087DA50): none when no device answers.
    ///
    /// - Keyboard (`is_key_down_with_modifiers`, 0x0087E080).
    /// - Mouse (0x0087E0E0): the codes 0x14 and 0x15 the movement as ints; a button code a bool, the button down and
    ///   the word's modifiers exactly the held ones.
    /// - Axes (0x0087DE70): the codes 0 and 1 the cursor's x and y as ints.
    pub fn state(&self, word: InputWord) -> Option<Answer> {
        match word.device()? {
            Device::Keyboard => self.is_key_down_with_modifiers(word),
            Device::Mouse => match word.code() {
                mouse::MOVE_X => Some(Answer::Int(self.motion.0)),
                mouse::MOVE_Y => Some(Answer::Int(self.motion.1)),
                code @ mouse::LEFT..=LAST_MOUSE_BUTTON => Some(Answer::Bool(
                    word.modifiers() == self.modifiers && self.pressed.button_down(code),
                )),
                _ => None,
            },
            Device::Axis => match word.code() {
                0 => Some(Answer::Int(self.cursor.0)),
                1 => Some(Answer::Int(self.cursor.1)),
                _ => None,
            },
            Device::Gamepad => self.pressed.gamepad(word.code()),
        }
    }

    /// `ECInput::RawInputWin32::IsKeyDownWithModifiers` (0x0087E080), a keyboard word's answer: a word with a key code
    /// whose key is up gives no answer at all (the return at 0x0087E0AD skips the write, 0x00897420), so the query
    /// stays unanswered. Else, the key down or the word a code of 0 (modifiers alone, the test at 0x0087E0A1), a bool:
    /// whether the word's modifiers (0x00880620) are exactly the ones held (`GetModifierMask` 0x0087DFA0, the compare
    /// at 0x0087E0B6).
    ///
    /// Left: `GetModifiers` masks bits 20 to 27 of the word where [`InputWord::modifiers`] reads bits 20 to 22; no
    /// word Paragon builds (the tables, the keymap's parse, [`InputWord::with`]) sets the other five, and
    /// `GetModifierMask` gives only those three. The six scancodes `GetModifierMask` tests are read by the app, which
    /// hands the modifiers held in as [`Devices::modifiers`].
    fn is_key_down_with_modifiers(&self, word: InputWord) -> Option<Answer> {
        let code = word.code();
        if code != 0 && !self.pressed.key_down(code) {
            return None;
        }
        Some(Answer::Bool(word.modifiers() == self.modifiers))
    }

    /// The answer as a bool, as `IsDown` takes it: an int or none is not down.
    pub(super) fn down(&self, word: InputWord) -> bool {
        self.state(word) == Some(Answer::Bool(true))
    }

    /// The answer as an int (`FUN_00897400`: none is 0, a bool its 0 or 1).
    pub fn value(&self, word: InputWord) -> i32 {
        match self.state(word) {
            Some(Answer::Int(n)) => n,
            Some(Answer::Float(f)) => f.to_bits() as i32,
            Some(Answer::Bool(b)) => b as i32,
            None => 0,
        }
    }
}

#[cfg(test)]
mod tests;
