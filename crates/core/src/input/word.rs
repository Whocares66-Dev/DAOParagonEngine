//! The engine's input word (DAOLib dev/INPUT.md, "The input word"; `src/dao/core/InputCode.h`): one 32-bit word names
//! an input, its device in the top nibble, the Shift, Ctrl and Alt bits in 20 to 22, the edge of an event in 16 to 19
//! (tables.rs's `Trigger`) and the code in the low 16 bits: a DirectInput scancode for a key, 0x0C + the button for a
//! mouse button, 0x14 and 0x15 the mouse's movement, 0x16 and 0x17 the wheel, an axis's or a numbered input's id.
//!
//! The keyboard's codes are DirectInput's (`DIK_*`, dinput.h), which Bevy's `KeyCode` names by the key's place on
//! a US layout, as DirectInput's scancodes do (the app's input/word.rs maps them).

/// The modifiers held with an input (bits 20 to 22: Shift 0x100000, Ctrl 0x200000, Alt 0x400000).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers(u8);

impl Modifiers {
    pub const NONE: Self = Self(0);
    pub const SHIFT: Self = Self(1);
    pub const CTRL: Self = Self(2);
    pub const ALT: Self = Self(4);

    /// Whether every modifier of `other` is among these (the exe tests the word's bit, 0x0088E5C1, 0x0088E5DF, 0x0088E5F5).
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Every combination of the three, the eight a modifier-free binding is registered under (0x00892850).
    pub fn every() -> impl Iterator<Item = Self> {
        (0..8).map(Self)
    }

    const fn bits(self) -> u32 {
        (self.0 as u32 & 1) << 20 | (self.0 as u32 & 2) << 20 | (self.0 as u32 & 4) << 20
    }

    const fn from_bits(word: u32) -> Self {
        Self(((word >> 20) & 7) as u8)
    }
}

impl std::ops::BitOr for Modifiers {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl std::ops::BitOrAssign for Modifiers {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

/// A word's device nibble, and each device's (`InputWord::SetKeyboard` 0x00880740 ORs 0x10000000, `SetMouse` 0x00880760
/// 0x20000000; the gamepad's 0x40000000, whose buttons `InputCode::IsGamepadButton` 0x00880670 knows).
pub(crate) const DEVICE_MASK: u32 = 0xF000_0000;
pub(crate) const KEYBOARD_DEVICE: u32 = 0x1000_0000;
pub(crate) const MOUSE_DEVICE: u32 = 0x2000_0000;
pub(crate) const AXIS_DEVICE: u32 = 0x3000_0000;
pub(crate) const GAMEPAD_DEVICE: u32 = 0x4000_0000;

/// An input word's device (its top nibble).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Device {
    /// 0x10000000.
    Keyboard,
    /// 0x20000000.
    Mouse,
    /// 0x30000000: the axes (0 and 1, the held cursor's point).
    Axis,
    /// 0x40000000: the gamepad's buttons (`InputCode::IsGamepadButton` 0x00880670), which no device Paragon reads gives.
    Gamepad,
}

/// The mouse's codes (0x0087F330, 0x0087E0E0): the buttons from 0x0C, then the movement and the wheel.
pub mod mouse {
    pub const LEFT: u16 = 0x0C;
    pub const RIGHT: u16 = 0x0D;
    pub const MIDDLE: u16 = 0x0E;
    pub const MOVE_X: u16 = 0x14;
    pub const MOVE_Y: u16 = 0x15;
    pub const WHEEL_UP: u16 = 0x16;
    pub const WHEEL_DOWN: u16 = 0x17;
}

/// An input word: a device, its modifiers and a code.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct InputWord(pub u32);

impl InputWord {
    /// No key: an action's empty slot, a binding never down.
    pub const NONE: Self = Self(0);

    pub const fn key(scancode: u16) -> Self {
        Self(KEYBOARD_DEVICE | scancode as u32)
    }

    pub const fn mouse(code: u16) -> Self {
        Self(MOUSE_DEVICE | code as u32)
    }

    pub const fn device(self) -> Option<Device> {
        match self.0 & DEVICE_MASK {
            KEYBOARD_DEVICE => Some(Device::Keyboard),
            MOUSE_DEVICE => Some(Device::Mouse),
            AXIS_DEVICE => Some(Device::Axis),
            GAMEPAD_DEVICE => Some(Device::Gamepad),
            _ => None,
        }
    }

    /// The low 16 bits (0x00880610).
    pub const fn code(self) -> u16 {
        self.0 as u16
    }

    /// The modifiers it is bound with (0x00880620).
    pub const fn modifiers(self) -> Modifiers {
        Modifiers::from_bits(self.0)
    }

    /// The same word with these modifiers instead (0x008805F0 strips them).
    pub const fn with(self, modifiers: Modifiers) -> Self {
        Self(self.0 & 0xF00F_FFFF | modifiers.bits())
    }

    pub const fn is_none(self) -> bool {
        self.0 == 0
    }

    /// The word as the player reads it, the Controls tab's key text (`InputWord::ToDisplayText` 0x00881090, called by
    /// `GroupedInputs::SetKey` 0x00893A40): empty for no word (0x008810D6). Else its device's record of its code
    /// (`records`, `KeyRecordMap::Get` 0x008811D5) read through the talk table (`string`, `LocString::GetText`
    /// 0x004D1EB0): a mouse word's code with the left and right buttons swapped where `swapped` (the options'
    /// `SwapMouseButtons`, `ClientOptions` +0x350 read at 0x00881133); a word of no device looks nothing up (0x008811EB).
    /// Where that gave no text, [`UNKNOWN_KEY_TEXT`](super::tables::UNKNOWN_KEY_TEXT) (0x008811F0). Then each modifier's
    /// prefix put in front in turn, Shift (0x00881206), Alt (0x00881245), Ctrl (0x00881284): `Ctrl + Alt + Shift + F1`.
    pub fn display_text(
        self,
        records: &super::tables::KeyRecords,
        swapped: bool,
        string: impl Fn(u32) -> Option<String>,
    ) -> String {
        use super::tables::{ALT_PREFIX_TEXT, CTRL_PREFIX_TEXT, SHIFT_PREFIX_TEXT, UNKNOWN_KEY_TEXT};
        if self.is_none() {
            return String::new();
        }
        let id = self.device().and_then(|device| {
            let code = match device {
                Device::Mouse => super::bindings::swapped_mouse_code(self.code(), swapped),
                _ => self.code(),
            };
            records.string_id(device, code)
        });
        let mut text = id.and_then(&string).unwrap_or_default();
        if text.is_empty() {
            text = string(UNKNOWN_KEY_TEXT).unwrap_or_default();
        }
        for (modifier, prefix) in [
            (Modifiers::SHIFT, SHIFT_PREFIX_TEXT),
            (Modifiers::ALT, ALT_PREFIX_TEXT),
            (Modifiers::CTRL, CTRL_PREFIX_TEXT),
        ] {
            if self.modifiers().contains(modifier) {
                text = string(prefix).unwrap_or_default() + &text;
            }
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_its_device_modifiers_and_code() {
        let w = InputWord(0x1010_003B);
        assert_eq!(w.device(), Some(Device::Keyboard));
        assert_eq!(w.code(), 0x3B);
        assert_eq!(w.modifiers(), Modifiers::SHIFT);
        assert_eq!(w.with(Modifiers::CTRL | Modifiers::ALT), InputWord(0x1060_003B));
        assert_eq!(InputWord::key(0x3B).with(Modifiers::SHIFT), w);
        assert_eq!(Modifiers::every().count(), 8);
    }

    /// `InputWord::GetCode` 0x00880610: the word's low 16 bits, a key's scancode, a mouse word's mouse code.
    #[test]
    fn input_word_get_code_0x00880610_is_the_low_half() {
        assert_eq!(InputWord::key(0x3B).code(), 0x3B);
        assert_eq!(InputWord::mouse(mouse::WHEEL_DOWN).code(), mouse::WHEEL_DOWN);
        assert_eq!(InputWord(0x0000_ABCD).code(), 0xABCD);
    }

    /// `InputWord::GetCode` 0x00880610 reads only the low word: device, trigger and modifier bits leave the code as it is.
    #[test]
    fn input_word_get_code_0x00880610_ignores_the_high_half() {
        assert_eq!(InputWord(0x1000_003B).code(), 0x3B);
        assert_eq!(InputWord(0x2070_000C).code(), 0x0C);
        assert_eq!(InputWord(0x400F_0005).code(), 0x05);
        assert_eq!(InputWord(0xFFFF_1234).code(), 0x1234);
        assert_eq!(
            InputWord::key(0x3B)
                .with(Modifiers::SHIFT | Modifiers::CTRL | Modifiers::ALT)
                .code(),
            0x3B
        );
    }

    /// `InputWord::GetCode` 0x00880610 of no word is 0.
    #[test]
    fn input_word_get_code_0x00880610_of_no_word_is_zero() {
        assert_eq!(InputWord::NONE.code(), 0);
    }

    /// `InputWord::GetModifiers` 0x00880620: Shift 0x100000, Ctrl 0x200000 and Alt 0x400000, in any combination.
    #[test]
    fn input_word_get_modifiers_0x00880620_reads_shift_ctrl_alt() {
        assert_eq!(InputWord(0x1010_003B).modifiers(), Modifiers::SHIFT);
        assert_eq!(InputWord(0x1020_003B).modifiers(), Modifiers::CTRL);
        assert_eq!(InputWord(0x1040_003B).modifiers(), Modifiers::ALT);
        assert_eq!(InputWord(0x1050_003B).modifiers(), Modifiers::SHIFT | Modifiers::ALT);
        assert_eq!(
            InputWord(0x1070_003B).modifiers(),
            Modifiers::SHIFT | Modifiers::CTRL | Modifiers::ALT
        );
        for m in Modifiers::every() {
            assert_eq!(InputWord::key(0x3B).with(m).modifiers(), m);
        }
    }

    /// `InputWord::GetModifiers` 0x00880620 masks off the device, the trigger bits 16-19 and the code.
    #[test]
    fn input_word_get_modifiers_0x00880620_ignores_device_trigger_and_code() {
        let shift_ctrl = Modifiers::SHIFT | Modifiers::CTRL;
        assert_eq!(InputWord(0x1030_003B).modifiers(), shift_ctrl);
        assert_eq!(InputWord(0x2030_000C).modifiers(), shift_ctrl);
        assert_eq!(InputWord(0x403F_0005).modifiers(), shift_ctrl);
        assert_eq!(InputWord(0x0030_FFFF).modifiers(), shift_ctrl);
        assert_eq!(InputWord(0x100F_FFFF).modifiers(), Modifiers::NONE);
    }

    /// `InputWord::GetModifiers` 0x00880620 of a word without modifier bits, or of no word, is none.
    #[test]
    fn input_word_get_modifiers_0x00880620_of_a_plain_word_is_none() {
        assert_eq!(InputWord::key(0x3B).modifiers(), Modifiers::NONE);
        assert_eq!(InputWord::mouse(mouse::LEFT).modifiers(), Modifiers::NONE);
        assert_eq!(InputWord::NONE.modifiers(), Modifiers::NONE);
    }

    /// `InputWord::StripModifiers` 0x008805F0 (the AND with 0xF00FFFFF at 0x008805F6): Shift 0x100000, Ctrl 0x200000 and
    /// Alt 0x400000 go, in any combination; the stripped word has no modifiers.
    #[test]
    fn input_word_strip_modifiers_0x008805f0_clears_shift_ctrl_alt() {
        assert_eq!(InputWord(0x1010_003B).with(Modifiers::NONE), InputWord(0x1000_003B));
        assert_eq!(InputWord(0x1020_003B).with(Modifiers::NONE), InputWord(0x1000_003B));
        assert_eq!(InputWord(0x1040_003B).with(Modifiers::NONE), InputWord(0x1000_003B));
        assert_eq!(InputWord(0x2072_000C).with(Modifiers::NONE), InputWord(0x2002_000C));
        for m in Modifiers::every() {
            let stripped = InputWord::key(0x3B).with(m).with(Modifiers::NONE);
            assert_eq!(stripped, InputWord::key(0x3B));
            assert_eq!(stripped.modifiers(), Modifiers::NONE);
        }
    }

    /// `InputWord::StripModifiers` 0x008805F0 keeps the device nibble, the trigger bits 16-19 and the code.
    #[test]
    fn input_word_strip_modifiers_0x008805f0_keeps_device_trigger_and_code() {
        let all = Modifiers::SHIFT | Modifiers::CTRL | Modifiers::ALT;
        for word in [
            InputWord(0x1003_003B),
            InputWord(0x2005_0017),
            InputWord(0x300F_0001),
            InputWord(0x4001_FFFF),
        ] {
            let stripped = word.with(all).with(Modifiers::NONE);
            assert_eq!(stripped, word);
            assert_eq!(stripped.device(), word.device());
            assert_eq!(stripped.code(), word.code());
            assert_eq!(stripped.0 & 0x000F_0000, word.0 & 0x000F_0000);
        }
        assert_eq!(InputWord(0x407F_ABCD).with(Modifiers::NONE), InputWord(0x400F_ABCD));
    }

    /// `InputWord::StripModifiers` 0x008805F0 of a word without modifiers is the word: stripping twice is stripping once.
    #[test]
    fn input_word_strip_modifiers_0x008805f0_leaves_a_plain_word_alone() {
        for word in [
            InputWord::NONE,
            InputWord::key(0x3B),
            InputWord::mouse(mouse::LEFT),
            InputWord(0x4003_0005),
        ] {
            assert_eq!(word.with(Modifiers::NONE), word);
        }
        let once = InputWord(0x1070_003B).with(Modifiers::NONE);
        assert_eq!(once.with(Modifiers::NONE), once);
    }

    /// `InputWord::ToDisplayText` 0x00881090 over the records `BuildKeyNames` 0x00882680 makes: the key's name is its row's
    /// string from the talk table, not its ini name; Shift, then Alt, then Ctrl put in front, so Ctrl is outermost
    /// (0x00881206, 0x00881245, 0x00881284); the left and right buttons swapped under `SwapMouseButtons` (0x00881133);
    /// "Unknown Key" where the record gave no text (0x008811F0); nothing for no word (0x008810D6).
    #[test]
    fn input_word_to_display_text_0x00881090() {
        use super::super::tables::{
            ALT_PREFIX_TEXT, CTRL_PREFIX_TEXT, KeyRecords, SHIFT_PREFIX_TEXT, UNKNOWN_KEY_TEXT, key_named,
        };
        /// Fixture: a row's string id is the row plus this, so the text names the row it came from.
        const ROW_STRING: u32 = 900_000;
        /// Fixture: a row whose string the talk table lacks.
        const MISSING_ROW: u32 = 0x8A;
        let records = KeyRecords::build(|row| u32::try_from(row).ok().map(|row| row + ROW_STRING));
        let talk = |id: u32| match id {
            SHIFT_PREFIX_TEXT => Some("Shift + ".to_owned()),
            CTRL_PREFIX_TEXT => Some("Ctrl + ".to_owned()),
            ALT_PREFIX_TEXT => Some("Alt + ".to_owned()),
            UNKNOWN_KEY_TEXT => Some("Unknown Key".to_owned()),
            id if id == ROW_STRING + MISSING_ROW => None,
            id if id >= ROW_STRING => Some(format!("row {}", id - ROW_STRING)),
            _ => None,
        };
        let text = |word: InputWord, swapped: bool| word.display_text(&records, swapped, talk);
        let key = |name: &str| key_named(name).unwrap();
        assert_eq!(text(InputWord::NONE, false), "", "no word");
        assert_eq!(text(key("Keyboard::Button_F1"), false), "row 38");
        let shift_f1 = key("Keyboard::Button_F1").with(Modifiers::SHIFT);
        assert_eq!(text(shift_f1, false), "Shift + row 38");
        let all = Modifiers::SHIFT | Modifiers::CTRL | Modifiers::ALT;
        assert_eq!(
            text(key("Keyboard::Button_A").with(all), false),
            "Ctrl + Alt + Shift + row 11"
        );
        assert_eq!(text(key("Mouse::LeftClick"), false), "row 1000");
        assert_eq!(
            text(key("Mouse::LeftClick"), true),
            "row 1001",
            "swapped: the right button's name"
        );
        assert_eq!(text(key("Mouse::RightClick"), true), "row 1000");
        assert_eq!(
            text(key("Mouse::WheelDown"), true),
            "row 1011",
            "only the two buttons swap"
        );
        assert_eq!(text(key("Cursor::YAxis"), false), "row 2001");
        assert_eq!(text(key("Gamepad::ThumbRY"), false), "row 3035");
        assert_eq!(
            text(key("Keyboard::Button_Z"), false),
            "Unknown Key",
            "the talk table lacks the row's string"
        );
        assert_eq!(
            text(InputWord::key(0).with(Modifiers::ALT), false),
            "Alt + Unknown Key",
            "BUTTON_NONE's record is the empty text"
        );
        assert_eq!(
            text(InputWord(0x5000_0001), false),
            "Unknown Key",
            "no device: no lookup"
        );
    }
}
