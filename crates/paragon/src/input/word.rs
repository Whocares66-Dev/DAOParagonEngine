//! The engine's input word (DAOLib dev/INPUT.md, "The input word"; `src/dao/core/InputCode.h`): one 32-bit word names
//! an input, its device in the top nibble, the Shift, Ctrl and Alt bits in 20 to 22, the edge of an event in 16 to 19
//! (tables.rs's `Trigger`) and the code in the low 16 bits: a DirectInput scancode for a key, 0x0C + the button for a
//! mouse button, 0x14 and 0x15 the mouse's movement, 0x16 and 0x17 the wheel, an axis's or a numbered input's id.
//!
//! The keyboard's codes are DirectInput's (`DIK_*`, dinput.h), which Bevy's [`KeyCode`] names by the key's place on
//! a US layout, as DirectInput's scancodes do.

use bevy::prelude::*;

/// The modifiers held with an input (bits 20 to 22: Shift 0x100000, Ctrl 0x200000, Alt 0x400000).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers(u8);

impl Modifiers {
    pub const NONE: Self = Self(0);
    pub const SHIFT: Self = Self(1);
    pub const CTRL: Self = Self(2);
    pub const ALT: Self = Self(4);

    /// The modifiers held now, from the keys down: either Shift, either Ctrl, either Alt (0x0087DFA0 tests the six
    /// scancodes 0x2A/0x36, 0x1D/0x9D and 0x38/0xB8).
    pub fn held(keys: &ButtonInput<KeyCode>) -> Self {
        let mut m = Self::NONE;
        if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
            m |= Self::SHIFT;
        }
        if keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]) {
            m |= Self::CTRL;
        }
        if keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]) {
            m |= Self::ALT;
        }
        m
    }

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

/// A key's DirectInput scancode, for the keys a player can bind (dinput.h's `DIK_*`).
pub fn scancode(key: KeyCode) -> Option<u16> {
    use KeyCode::*;
    Some(match key {
        Escape => 0x01,
        Digit1 => 0x02,
        Digit2 => 0x03,
        Digit3 => 0x04,
        Digit4 => 0x05,
        Digit5 => 0x06,
        Digit6 => 0x07,
        Digit7 => 0x08,
        Digit8 => 0x09,
        Digit9 => 0x0A,
        Digit0 => 0x0B,
        Minus => 0x0C,
        Equal => 0x0D,
        Backspace => 0x0E,
        Tab => 0x0F,
        KeyQ => 0x10,
        KeyW => 0x11,
        KeyE => 0x12,
        KeyR => 0x13,
        KeyT => 0x14,
        KeyY => 0x15,
        KeyU => 0x16,
        KeyI => 0x17,
        KeyO => 0x18,
        KeyP => 0x19,
        BracketLeft => 0x1A,
        BracketRight => 0x1B,
        Enter => 0x1C,
        ControlLeft => 0x1D,
        KeyA => 0x1E,
        KeyS => 0x1F,
        KeyD => 0x20,
        KeyF => 0x21,
        KeyG => 0x22,
        KeyH => 0x23,
        KeyJ => 0x24,
        KeyK => 0x25,
        KeyL => 0x26,
        Semicolon => 0x27,
        Quote => 0x28,
        Backquote => 0x29,
        ShiftLeft => 0x2A,
        Backslash => 0x2B,
        KeyZ => 0x2C,
        KeyX => 0x2D,
        KeyC => 0x2E,
        KeyV => 0x2F,
        KeyB => 0x30,
        KeyN => 0x31,
        KeyM => 0x32,
        Comma => 0x33,
        Period => 0x34,
        Slash => 0x35,
        ShiftRight => 0x36,
        NumpadMultiply => 0x37,
        AltLeft => 0x38,
        Space => 0x39,
        CapsLock => 0x3A,
        F1 => 0x3B,
        F2 => 0x3C,
        F3 => 0x3D,
        F4 => 0x3E,
        F5 => 0x3F,
        F6 => 0x40,
        F7 => 0x41,
        F8 => 0x42,
        F9 => 0x43,
        F10 => 0x44,
        NumLock => 0x45,
        ScrollLock => 0x46,
        Numpad7 => 0x47,
        Numpad8 => 0x48,
        Numpad9 => 0x49,
        NumpadSubtract => 0x4A,
        Numpad4 => 0x4B,
        Numpad5 => 0x4C,
        Numpad6 => 0x4D,
        NumpadAdd => 0x4E,
        Numpad1 => 0x4F,
        Numpad2 => 0x50,
        Numpad3 => 0x51,
        Numpad0 => 0x52,
        NumpadDecimal => 0x53,
        IntlBackslash => 0x56,
        F11 => 0x57,
        F12 => 0x58,
        NumpadEnter => 0x9C,
        ControlRight => 0x9D,
        NumpadDivide => 0xB5,
        PrintScreen => 0xB7,
        AltRight => 0xB8,
        Pause => 0xC5,
        Home => 0xC7,
        ArrowUp => 0xC8,
        PageUp => 0xC9,
        ArrowLeft => 0xCB,
        ArrowRight => 0xCD,
        End => 0xCF,
        ArrowDown => 0xD0,
        PageDown => 0xD1,
        Insert => 0xD2,
        Delete => 0xD3,
        SuperLeft => 0xDB,
        SuperRight => 0xDC,
        ContextMenu => 0xDD,
        _ => return None,
    })
}

/// A mouse button's code (0x0C + DirectInput's button).
pub fn mouse_code(button: MouseButton) -> Option<u16> {
    Some(match button {
        MouseButton::Left => mouse::LEFT,
        MouseButton::Right => mouse::RIGHT,
        MouseButton::Middle => mouse::MIDDLE,
        MouseButton::Back => 0x0F,
        MouseButton::Forward => 0x10,
        MouseButton::Other(n @ 5..=7) => 0x0C + n,
        MouseButton::Other(_) => return None,
    })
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

    #[test]
    fn scancodes_are_directinputs() {
        assert_eq!(scancode(KeyCode::Space), Some(0x39));
        assert_eq!(scancode(KeyCode::F1), Some(0x3B));
        assert_eq!(scancode(KeyCode::PageDown), Some(0xD1));
        assert_eq!(mouse_code(MouseButton::Middle), Some(0x0E));
    }
}
