//! The keys and text the interface's front movie is given: `ScaleformManager::SendKeysAndText` 0x00514C90 and
//! `MapKeyCode` 0x00510930, with no player behind them so each can be tested alone.
//!
//! What the exe does, in its order: with no movie in front (the hit list's back, `paragon_core::gui::pointer::Pointer::front`) it
//! does nothing. Otherwise it takes the raw input's typed characters (the wide characters of the window's character
//! messages) and sends each that is not zero and not in the movie's illegal-character string as a character event (type
//! 0xD, no modifiers); then it takes the raw input's key records (key code, state, flags) and sends each whose mapped
//! code is not zero as a key event, down when the state is 0x20000 and up otherwise, with the modifiers the flags
//! carry.
//!
//! Containers: the raw input's two vectors are copied and walked in order; the order is seen (characters and keys
//! arrive in the order typed), so a `Vec` in order.

/// The first key code the raw input's records carry (the key's virtual code) that `MapKeyCode` 0x00510930 leaves as it
/// is: letters (0x0051093A), F1 to F15 (0x00510942) and the numpad's digits (0x0051094A).
fn passes_through(code: u32) -> bool {
    (0x41..=0x5A).contains(&code) || (0x70..=0x7E).contains(&code) || (0x60..=0x69).contains(&code)
}

/// `MapKeyCode` 0x00510930: the code Scaleform is given for the engine's key code. Letters, F1 to F15 and the numpad's
/// digits as they are; otherwise the table at 0x00BF6228 (pairs ending in a zero key): Enter, Escape, the arrows, Tab,
/// Backspace, End, Home, Insert and Delete map to themselves, 0x21 and 0x22 to each other; a code not in the table is
/// returned as it is.
pub fn map_key_code(code: u32) -> u32 {
    if passes_through(code) {
        return code;
    }
    match code {
        0x21 => 0x22,
        0x22 => 0x21,
        other => other,
    }
}

/// A key record of the raw input (16 bytes at +0x150's vector: code, state, flags).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawKey {
    pub code: u32,
    pub state: u32,
    pub flags: u32,
}

/// The state a record has when the key goes down (0x00514E35's test of the state).
pub const KEY_DOWN: u32 = 0x20000;

/// The modifier byte of a key event: Shift 1 (set from the flags' bit 20, 0x00514EB0), Ctrl 2 (bit 21, 0x00514EE4), Alt
/// 4 (bit 22, 0x00514F17).
pub const SHIFT: u8 = 1;
/// Ctrl: modifier bit 2 (`SendKeysAndText` 0x00514C90).
pub const CTRL: u8 = 2;
/// Alt: modifier bit 4 (`SendKeysAndText` 0x00514C90).
pub const ALT: u8 = 4;

/// The flags' shift bit, bit 20 (`SendKeysAndText` 0x00514C90).
const SHIFT_FLAG: u32 = 1 << 20;
/// The flags' ctrl bit, bit 21 (`SendKeysAndText` 0x00514C90).
const CTRL_FLAG: u32 = 1 << 21;
/// The flags' alt bit, bit 22 (`SendKeysAndText` 0x00514C90).
const ALT_FLAG: u32 = 1 << 22;

/// The modifiers ride on every key event (0x00514EAB).
///
/// A record's flags with the modifiers held (0x00514EB0, 0x00514EE4, 0x00514F17).
pub fn modifier_flags(shift: bool, ctrl: bool, alt: bool) -> u32 {
    (u32::from(shift) * SHIFT_FLAG) | (u32::from(ctrl) * CTRL_FLAG) | (u32::from(alt) * ALT_FLAG)
}

/// A GFx key event: type 5 (down) or 6 (up) with the mapped code and the modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub down: bool,
    pub code: u32,
    pub modifiers: u8,
}

/// The key events for the raw input's key records (0x00514E13 to 0x00514F59): a record whose mapped code is 0 is
/// skipped (0x00514E3E), the rest are sent in order.
pub fn key_events(records: &[RawKey]) -> Vec<KeyEvent> {
    records
        .iter()
        .filter_map(|r| {
            let code = map_key_code(r.code);
            if code == 0 {
                return None;
            }
            let mut modifiers = 0;
            if r.flags & SHIFT_FLAG != 0 {
                modifiers |= SHIFT;
            }
            if r.flags & CTRL_FLAG != 0 {
                modifiers |= CTRL;
            }
            if r.flags & ALT_FLAG != 0 {
                modifiers |= ALT;
            }
            Some(KeyEvent {
                down: r.state == KEY_DOWN,
                code,
                modifiers,
            })
        })
        .collect()
}

/// The characters sent as character events (0x00514D17 to 0x00514D81): each of the typed characters that is not zero
/// and, when the movie has an illegal-character string, is not in it (0x00514D40, 0x00514D6A), in order. Every typed
/// character is sent, not the first of each key (0x00514D88).
pub fn typed_characters(typed: &[char], illegal: &str) -> Vec<char> {
    typed
        .iter()
        .copied()
        .filter(|&c| c != '\0' && !illegal.contains(c))
        .collect()
}
