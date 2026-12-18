//! Mapping from GFx/Flash key codes (`MapKeyCode` 0x00510930) to Ruffle key descriptors and text control actions.

use ruffle_core::events::{KeyCode, KeyLocation, LogicalKey, NamedKey, PhysicalKey, TextControlCode};

/// GFxTextKeyMap::InitWindowsKeyMap (0x00926B20). Shift extends the selection. Ctrl changes
/// Home/End to document boundaries, but leaves the arrows and Backspace at one character.
fn text_control(key: KeyCode, modifiers: u8) -> Option<TextControlCode> {
    use crate::keys::{ALT, CTRL, SHIFT};
    use TextControlCode::*;

    let ctrl = modifiers & (CTRL | ALT) == CTRL; // Leave AltGr to typed text.
    let shift = modifiers & SHIFT != 0;
    let motion = |plain, extend| if shift { extend } else { plain };
    Some(match key {
        KeyCode::LEFT => motion(MoveLeft, SelectLeft),
        KeyCode::RIGHT => motion(MoveRight, SelectRight),
        KeyCode::HOME if ctrl => motion(MoveLeftDocument, SelectLeftDocument),
        KeyCode::END if ctrl => motion(MoveRightDocument, SelectRightDocument),
        KeyCode::HOME => motion(MoveLeftLine, SelectLeftLine),
        KeyCode::END => motion(MoveRightLine, SelectRightLine),
        KeyCode::A if ctrl => SelectAll,
        KeyCode::INSERT if shift => Paste,
        KeyCode::C | KeyCode::INSERT if ctrl => Copy,
        KeyCode::X if ctrl => Cut,
        KeyCode::V if ctrl => Paste,
        KeyCode::DELETE if shift => Cut,
        KeyCode::DELETE => Delete,
        KeyCode::BACKSPACE => Backspace,
        KeyCode::ENTER => Enter,
        _ => return None,
    })
}

/// The player's key for a GFx key code (what `MapKeyCode` 0x00510930 gives; GFx's codes are Flash's numbers for the
/// keys, which Ruffle's `KeyCode` names): its physical key, logical key, location, and the text control the key makes
/// in a text field. Letters (A to Z, 0x0051093A) and digits are their characters. None for a code Ruffle has no key
/// for.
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
    let text = text_control(key, modifiers);
    let named = |p, n| Some((p, LogicalKey::Named(n), KeyLocation::Standard, text));
    let character = |p, c| Some((p, LogicalKey::Character(c), KeyLocation::Standard, text));
    let numpad = |p, c| Some((p, LogicalKey::Character(c), KeyLocation::Numpad, text));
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
