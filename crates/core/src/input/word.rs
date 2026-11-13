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

/// An input word's device (its top nibble).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Device {
    /// 0x10000000.
    Keyboard,
    /// 0x20000000.
    Mouse,
    /// 0x30000000: the axes (0 and 1, the held cursor's point).
    Axis,
    /// 0x40000000: a numbered input's trigger.
    Numbered,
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
        Self(0x1000_0000 | scancode as u32)
    }

    pub const fn mouse(code: u16) -> Self {
        Self(0x2000_0000 | code as u32)
    }

    pub const fn device(self) -> Option<Device> {
        match self.0 & 0xF000_0000 {
            0x1000_0000 => Some(Device::Keyboard),
            0x2000_0000 => Some(Device::Mouse),
            0x3000_0000 => Some(Device::Axis),
            0x4000_0000 => Some(Device::Numbered),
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
}
