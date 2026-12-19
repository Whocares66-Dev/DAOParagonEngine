//! Mapping from GFx/Flash key codes (`MapKeyCode` 0x00510930) to Ruffle key descriptors and text control actions.

use crate::keys::{ALT, CTRL, SHIFT};
use ruffle_core::events::{KeyCode, KeyLocation, LogicalKey, NamedKey, PhysicalKey, TextControlCode};

/// The player's key for a GFx key code (what `MapKeyCode` 0x00510930 gives; GFx's codes are Flash's numbers for the
/// keys, which Ruffle's `KeyCode` names): its physical key, logical key, location, and the text control the key and
/// modifier state make in a text field (`GFxTextKeyMap::InitWindowsKeyMap` 0x00926B20). Letters (A to Z, 0x0051093A)
/// and digits are their characters. None for a code Ruffle has no key for.
pub(super) fn key_of(
    code: u32,
    modifiers: u8,
) -> Option<(PhysicalKey, LogicalKey, KeyLocation, Option<TextControlCode>)> {
    use PhysicalKey as P;
    const DIGITS: [PhysicalKey; 10] = [
        P::Digit0,
        P::Digit1,
        P::Digit2,
        P::Digit3,
        P::Digit4,
        P::Digit5,
        P::Digit6,
        P::Digit7,
        P::Digit8,
        P::Digit9,
    ];
    const PADS: [PhysicalKey; 10] = [
        P::Numpad0,
        P::Numpad1,
        P::Numpad2,
        P::Numpad3,
        P::Numpad4,
        P::Numpad5,
        P::Numpad6,
        P::Numpad7,
        P::Numpad8,
        P::Numpad9,
    ];
    const LETTERS: [PhysicalKey; 26] = [
        P::KeyA,
        P::KeyB,
        P::KeyC,
        P::KeyD,
        P::KeyE,
        P::KeyF,
        P::KeyG,
        P::KeyH,
        P::KeyI,
        P::KeyJ,
        P::KeyK,
        P::KeyL,
        P::KeyM,
        P::KeyN,
        P::KeyO,
        P::KeyP,
        P::KeyQ,
        P::KeyR,
        P::KeyS,
        P::KeyT,
        P::KeyU,
        P::KeyV,
        P::KeyW,
        P::KeyX,
        P::KeyY,
        P::KeyZ,
    ];
    const FUNCTION: [(PhysicalKey, NamedKey); 15] = [
        (P::F1, NamedKey::F1),
        (P::F2, NamedKey::F2),
        (P::F3, NamedKey::F3),
        (P::F4, NamedKey::F4),
        (P::F5, NamedKey::F5),
        (P::F6, NamedKey::F6),
        (P::F7, NamedKey::F7),
        (P::F8, NamedKey::F8),
        (P::F9, NamedKey::F9),
        (P::F10, NamedKey::F10),
        (P::F11, NamedKey::F11),
        (P::F12, NamedKey::F12),
        (P::F13, NamedKey::F13),
        (P::F14, NamedKey::F14),
        (P::F15, NamedKey::F15),
    ];
    let key = KeyCode::from_code(code);
    let control = text_control_of(key, modifiers);
    let named = |p, n| Some((p, LogicalKey::Named(n), KeyLocation::Standard, control));
    let character = |p: PhysicalKey, c: char| Some((p, LogicalKey::Character(c), KeyLocation::Standard, control));
    let numpad = |p: PhysicalKey, c: char| Some((p, LogicalKey::Character(c), KeyLocation::Numpad, control));
    let within = |first: KeyCode, last: KeyCode| (first.value()..=last.value()).contains(&code);
    if within(KeyCode::A, KeyCode::Z) {
        let at = (code - KeyCode::A.value()) as usize;
        return character(LETTERS[at], char::from(b'a' + at as u8));
    }
    if within(KeyCode::NUMBER_0, KeyCode::NUMBER_9) {
        let at = (code - KeyCode::NUMBER_0.value()) as usize;
        return character(DIGITS[at], char::from(b'0' + at as u8));
    }
    if within(KeyCode::NUMPAD_0, KeyCode::NUMPAD_9) {
        let at = (code - KeyCode::NUMPAD_0.value()) as usize;
        return numpad(PADS[at], char::from(b'0' + at as u8));
    }
    if within(KeyCode::F1, KeyCode::F15) {
        let (p, n) = FUNCTION[(code - KeyCode::F1.value()) as usize];
        return named(p, n);
    }
    match key {
        KeyCode::BACKSPACE => named(P::Backspace, NamedKey::Backspace),
        KeyCode::TAB => named(P::Tab, NamedKey::Tab),
        KeyCode::ENTER => named(P::Enter, NamedKey::Enter),
        KeyCode::SHIFT => named(P::ShiftLeft, NamedKey::Shift),
        KeyCode::CONTROL => named(P::ControlLeft, NamedKey::Control),
        KeyCode::ALT => named(P::AltLeft, NamedKey::Alt),
        KeyCode::CAPS_LOCK => named(P::CapsLock, NamedKey::CapsLock),
        KeyCode::ESCAPE => named(P::Escape, NamedKey::Escape),
        KeyCode::SPACE => character(P::Space, ' '),
        KeyCode::PAGE_UP => named(P::PageUp, NamedKey::PageUp),
        KeyCode::PAGE_DOWN => named(P::PageDown, NamedKey::PageDown),
        KeyCode::END => named(P::End, NamedKey::End),
        KeyCode::HOME => named(P::Home, NamedKey::Home),
        KeyCode::LEFT => named(P::ArrowLeft, NamedKey::ArrowLeft),
        KeyCode::UP => named(P::ArrowUp, NamedKey::ArrowUp),
        KeyCode::RIGHT => named(P::ArrowRight, NamedKey::ArrowRight),
        KeyCode::DOWN => named(P::ArrowDown, NamedKey::ArrowDown),
        KeyCode::INSERT => named(P::Insert, NamedKey::Insert),
        KeyCode::DELETE => named(P::Delete, NamedKey::Delete),
        KeyCode::NUMPAD_MULTIPLY => numpad(P::NumpadMultiply, '*'),
        KeyCode::NUMPAD_ADD => numpad(P::NumpadAdd, '+'),
        KeyCode::NUMPAD_SUBTRACT => numpad(P::NumpadSubtract, '-'),
        KeyCode::NUMPAD_DECIMAL => numpad(P::NumpadDecimal, '.'),
        KeyCode::NUMPAD_DIVIDE => numpad(P::NumpadDivide, '/'),
        KeyCode::NUM_LOCK => named(P::NumLock, NamedKey::NumLock),
        KeyCode::SCROLL_LOCK => named(P::ScrollLock, NamedKey::ScrollLock),
        KeyCode::SEMICOLON => character(P::Semicolon, ';'),
        KeyCode::EQUAL => character(P::Equal, '='),
        KeyCode::COMMA => character(P::Comma, ','),
        KeyCode::MINUS => character(P::Minus, '-'),
        KeyCode::PERIOD => character(P::Period, '.'),
        KeyCode::SLASH => character(P::Slash, '/'),
        KeyCode::BACKQUOTE => character(P::Backquote, '`'),
        KeyCode::LEFTBRACKET => character(P::BracketLeft, '['),
        KeyCode::BACKSLASH => character(P::Backslash, '\\'),
        KeyCode::RIGHTBRACKET => character(P::BracketRight, ']'),
        KeyCode::QUOTE => character(P::Quote, '\''),
        _ => None,
    }
}

/// Maps Windows text-editing shortcuts (`GFxTextKeyMap::InitWindowsKeyMap` 0x00926B20) to Ruffle's `TextControlCode`
/// actions: navigation (`Home`/`End`/`Left`/`Right`/`Up`/`Down`/`PageUp`/`PageDown` with `Shift` selection and `Ctrl`
/// word/document jumps), deletion (`Backspace`/`Delete`, `Ctrl` word variants), `Enter`, and clipboard/select-all
/// (`Ctrl+A/C/V/X`, `Ctrl+Insert`, `Shift+Insert`, `Shift+Delete`).
pub(super) fn text_control_of(key: KeyCode, modifiers: u8) -> Option<TextControlCode> {
    if modifiers & ALT != 0 {
        return None;
    }
    let shift = modifiers & SHIFT != 0;
    let ctrl = modifiers & CTRL != 0;
    match (key, ctrl, shift) {
        (KeyCode::HOME, false, false) => Some(TextControlCode::MoveLeftLine),
        (KeyCode::HOME, false, true) => Some(TextControlCode::SelectLeftLine),
        (KeyCode::HOME, true, false) => Some(TextControlCode::MoveLeftDocument),
        (KeyCode::HOME, true, true) => Some(TextControlCode::SelectLeftDocument),
        (KeyCode::END, false, false) => Some(TextControlCode::MoveRightLine),
        (KeyCode::END, false, true) => Some(TextControlCode::SelectRightLine),
        (KeyCode::END, true, false) => Some(TextControlCode::MoveRightDocument),
        (KeyCode::END, true, true) => Some(TextControlCode::SelectRightDocument),
        (KeyCode::LEFT, false, false) => Some(TextControlCode::MoveLeft),
        (KeyCode::LEFT, false, true) => Some(TextControlCode::SelectLeft),
        (KeyCode::LEFT, true, false) => Some(TextControlCode::MoveLeftWord),
        (KeyCode::LEFT, true, true) => Some(TextControlCode::SelectLeftWord),
        (KeyCode::RIGHT, false, false) => Some(TextControlCode::MoveRight),
        (KeyCode::RIGHT, false, true) => Some(TextControlCode::SelectRight),
        (KeyCode::RIGHT, true, false) => Some(TextControlCode::MoveRightWord),
        (KeyCode::RIGHT, true, true) => Some(TextControlCode::SelectRightWord),
        (KeyCode::UP, false, false) => Some(TextControlCode::MoveUp),
        (KeyCode::UP, false, true) => Some(TextControlCode::SelectUp),
        (KeyCode::DOWN, false, false) => Some(TextControlCode::MoveDown),
        (KeyCode::DOWN, false, true) => Some(TextControlCode::SelectDown),
        (KeyCode::PAGE_UP, false, false) => Some(TextControlCode::MovePageUp),
        (KeyCode::PAGE_UP, false, true) => Some(TextControlCode::SelectPageUp),
        (KeyCode::PAGE_DOWN, false, false) => Some(TextControlCode::MovePageDown),
        (KeyCode::PAGE_DOWN, false, true) => Some(TextControlCode::SelectPageDown),
        (KeyCode::BACKSPACE, true, _) => Some(TextControlCode::BackspaceWord),
        (KeyCode::BACKSPACE, false, _) => Some(TextControlCode::Backspace),
        (KeyCode::DELETE, false, true) => Some(TextControlCode::Cut),
        (KeyCode::DELETE, true, false) => Some(TextControlCode::DeleteWord),
        (KeyCode::DELETE, false, false) => Some(TextControlCode::Delete),
        (KeyCode::INSERT, true, false) => Some(TextControlCode::Copy),
        (KeyCode::INSERT, false, true) => Some(TextControlCode::Paste),
        (KeyCode::ENTER, false, _) => Some(TextControlCode::Enter),
        (KeyCode::A, true, false) => Some(TextControlCode::SelectAll),
        (KeyCode::C, true, false) => Some(TextControlCode::Copy),
        (KeyCode::V, true, false) => Some(TextControlCode::Paste),
        (KeyCode::X, true, false) => Some(TextControlCode::Cut),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_text_editing_shortcuts_map_to_ruffle_controls() {
        let cases = [
            (KeyCode::HOME, 0, Some(TextControlCode::MoveLeftLine)),
            (KeyCode::HOME, SHIFT, Some(TextControlCode::SelectLeftLine)),
            (KeyCode::HOME, CTRL, Some(TextControlCode::MoveLeftDocument)),
            (KeyCode::HOME, CTRL | SHIFT, Some(TextControlCode::SelectLeftDocument)),
            (KeyCode::END, 0, Some(TextControlCode::MoveRightLine)),
            (KeyCode::END, SHIFT, Some(TextControlCode::SelectRightLine)),
            (KeyCode::END, CTRL, Some(TextControlCode::MoveRightDocument)),
            (KeyCode::END, CTRL | SHIFT, Some(TextControlCode::SelectRightDocument)),
            (KeyCode::LEFT, SHIFT, Some(TextControlCode::SelectLeft)),
            (KeyCode::LEFT, CTRL, Some(TextControlCode::MoveLeftWord)),
            (KeyCode::LEFT, CTRL | SHIFT, Some(TextControlCode::SelectLeftWord)),
            (KeyCode::RIGHT, SHIFT, Some(TextControlCode::SelectRight)),
            (KeyCode::RIGHT, CTRL, Some(TextControlCode::MoveRightWord)),
            (KeyCode::RIGHT, CTRL | SHIFT, Some(TextControlCode::SelectRightWord)),
            (KeyCode::UP, 0, Some(TextControlCode::MoveUp)),
            (KeyCode::UP, SHIFT, Some(TextControlCode::SelectUp)),
            (KeyCode::DOWN, 0, Some(TextControlCode::MoveDown)),
            (KeyCode::DOWN, SHIFT, Some(TextControlCode::SelectDown)),
            (KeyCode::PAGE_UP, 0, Some(TextControlCode::MovePageUp)),
            (KeyCode::PAGE_UP, SHIFT, Some(TextControlCode::SelectPageUp)),
            (KeyCode::PAGE_DOWN, 0, Some(TextControlCode::MovePageDown)),
            (KeyCode::PAGE_DOWN, SHIFT, Some(TextControlCode::SelectPageDown)),
            (KeyCode::A, CTRL, Some(TextControlCode::SelectAll)),
            (KeyCode::C, CTRL, Some(TextControlCode::Copy)),
            (KeyCode::V, CTRL, Some(TextControlCode::Paste)),
            (KeyCode::X, CTRL, Some(TextControlCode::Cut)),
            (KeyCode::INSERT, CTRL, Some(TextControlCode::Copy)),
            (KeyCode::INSERT, SHIFT, Some(TextControlCode::Paste)),
            (KeyCode::DELETE, SHIFT, Some(TextControlCode::Cut)),
            (KeyCode::BACKSPACE, CTRL, Some(TextControlCode::BackspaceWord)),
            (KeyCode::DELETE, CTRL, Some(TextControlCode::DeleteWord)),
            (KeyCode::A, 0, None),
            (KeyCode::C, CTRL | ALT, None),
        ];
        for (key, mods, expected) in cases {
            assert_eq!(text_control_of(key, mods), expected, "{key:?} mods={mods:#x}");
            assert_eq!(key_of(key.value(), mods).and_then(|k| k.3), expected);
        }
    }
}
