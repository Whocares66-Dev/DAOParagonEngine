//! Bevy's keys and buttons as the engine's input word ([`paragon_core::input::word`]): the DirectInput scancodes Bevy's
//! [`KeyCode`] names by the key's place on a US layout, the mouse's codes, and the modifiers held now.

use bevy::prelude::*;

use paragon_core::input::word::*;

/// The modifiers held now, from the keys down: either Shift, either Ctrl, either Alt (0x0087DFA0 tests the six
/// scancodes 0x2A/0x36, 0x1D/0x9D and 0x38/0xB8).
pub fn held(keys: &ButtonInput<KeyCode>) -> Modifiers {
    let mut m = Modifiers::NONE;
    if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
        m |= Modifiers::SHIFT;
    }
    if keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]) {
        m |= Modifiers::CTRL;
    }
    if keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]) {
        m |= Modifiers::ALT;
    }
    m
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
    fn scancodes_are_directinputs() {
        assert_eq!(scancode(KeyCode::Space), Some(0x39));
        assert_eq!(scancode(KeyCode::F1), Some(0x3B));
        assert_eq!(scancode(KeyCode::PageDown), Some(0xD1));
        assert_eq!(mouse_code(MouseButton::Middle), Some(0x0E));
    }

    fn down(keys: &[KeyCode]) -> ButtonInput<KeyCode> {
        let mut input = ButtonInput::<KeyCode>::default();
        for &k in keys {
            input.press(k);
        }
        input
    }

    #[test]
    fn no_modifier_down_is_none() {
        assert_eq!(held(&down(&[])), Modifiers::NONE);
    }

    #[test]
    fn either_shift_is_shift() {
        assert_eq!(held(&down(&[KeyCode::ShiftLeft])), Modifiers::SHIFT);
        assert_eq!(held(&down(&[KeyCode::ShiftRight])), Modifiers::SHIFT);
        assert_eq!(scancode(KeyCode::ShiftLeft), Some(0x2A));
        assert_eq!(scancode(KeyCode::ShiftRight), Some(0x36));
    }

    #[test]
    fn either_ctrl_is_ctrl() {
        assert_eq!(held(&down(&[KeyCode::ControlLeft])), Modifiers::CTRL);
        assert_eq!(held(&down(&[KeyCode::ControlRight])), Modifiers::CTRL);
        assert_eq!(scancode(KeyCode::ControlLeft), Some(0x1D));
        assert_eq!(scancode(KeyCode::ControlRight), Some(0x9D));
    }

    #[test]
    fn either_alt_is_alt() {
        assert_eq!(held(&down(&[KeyCode::AltLeft])), Modifiers::ALT);
        assert_eq!(held(&down(&[KeyCode::AltRight])), Modifiers::ALT);
        assert_eq!(scancode(KeyCode::AltLeft), Some(0x38));
        assert_eq!(scancode(KeyCode::AltRight), Some(0xB8));
    }

    #[test]
    fn modifiers_combine_and_a_pair_counts_once() {
        let all = held(&down(&[KeyCode::ShiftRight, KeyCode::ControlLeft, KeyCode::AltRight]));
        assert_eq!(all, Modifiers::SHIFT | Modifiers::CTRL | Modifiers::ALT);
        assert_eq!(
            held(&down(&[KeyCode::ShiftLeft, KeyCode::ShiftRight])),
            Modifiers::SHIFT
        );
        assert_eq!(
            held(&down(&[KeyCode::ControlLeft, KeyCode::ControlRight, KeyCode::AltLeft])),
            Modifiers::CTRL | Modifiers::ALT
        );
        // In the word they sit at Shift 0x100000, Ctrl 0x200000, Alt 0x400000.
        assert_eq!(InputWord::NONE.with(all).0, 0x0070_0000);
        assert_eq!(InputWord::NONE.with(Modifiers::SHIFT).0, 0x0010_0000);
        assert_eq!(InputWord::NONE.with(Modifiers::CTRL).0, 0x0020_0000);
        assert_eq!(InputWord::NONE.with(Modifiers::ALT).0, 0x0040_0000);
    }

    #[test]
    fn other_keys_are_no_modifier() {
        let keys = down(&[KeyCode::KeyA, KeyCode::Space, KeyCode::SuperLeft, KeyCode::CapsLock]);
        assert_eq!(held(&keys), Modifiers::NONE);
        let keys = down(&[KeyCode::KeyA, KeyCode::AltLeft]);
        assert_eq!(held(&keys), Modifiers::ALT);
    }
}
