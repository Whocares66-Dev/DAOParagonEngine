//! What a movie's root keeps of the engine's input, with no player behind it so each rule can be tested alone: the
//! focus flag that gates its events, the keyboard state its `Key` object reads, and the toggle keys set from an event's
//! modifier byte.
//!
//! The exe's `GFxMovieRoot::HandleEvent` (0x009503F0, address library ID unnamed; DAOLib dev/GUI.md has the movie view)
//! does, in this order, for each event:
//! 1. the movie's focus flag (+0xAE9, read through vslot 0xB8 = 0x0095B070) false and the event not SetFocus (type 8):
//!    nothing reaches the movie and the answer is 0 (0x00950407, 0x0095040C);
//! 2. a keyboard state present (+0x9D0) and the event's modifier byte (+4) nonzero: the three toggle keys are set from
//!    its bits, NumLock (0x90) bit 4, CapsLock (0x14) bit 3, ScrollLock (0x91) bit 5 (0x00950420, 0x00950428,
//!    0x00950438: FUN_009B3CD0);
//! 3. SetFocus: `OnFocus(true)` and answer 1 (0x0095047B); KillFocus (type 9): `OnFocus(false)` (0x009506A2); a key's
//!    down or up sets or clears its bit in the keyboard state (0x009505A1, 0x009505FD: FUN_009B3D10, FUN_009B3D60).
//!
//! `OnFocus` is 0x0094EAB0: with the flag 0 the keyboard state is reset (FUN_009B3C00: every key bit and the queue of
//! key events not yet told to the `Key` listeners cleared, and the three toggles), the flag is kept at +0xAE9, and the
//! IME manager the movie's state bag holds under id 0x1A is told (slot 0x24). The engine builds no such manager (no
//! `GFxState` of id 0x1A is made by `ScaleformManager::Initialize`, read for the chain's 0x00950673), so that
//! notification reaches nothing here.
//!
//! Containers: the exe's key bitmap is 0xE5 bits at +0x65C and its listener queue 100 records at +0x0; the bitmap is a
//! set of codes (a code at or above 0xE5 is not kept, 0x009B3D10), a `BTreeSet`. The queue's order is the listeners'
//! order of notice, which Ruffle delivers as the keys arrive.

use std::collections::BTreeSet;

/// Key codes at or above this are not kept in the keyboard state (0x009B3D10's `param_2 < 0xe5`).
pub const KEY_LIMIT: u32 = 0xE5;

/// The modifier byte's toggle bits (`GFxSpecialKeysState`): CapsLock 0x08 (bit 3), NumLock 0x10 (bit 4), ScrollLock
/// 0x20 (bit 5).
// The toggle bits shifted out of the byte by 0x009503F0: `SHR AL, 0x3` at 0x00950447, `SHR AL, 0x4` at 0x0095042A, `SHR
// CL, 0x5` at 0x0095045B.
pub const CAPS_BIT: u8 = 1 << 3;
/// NumLock's bit of the modifier byte (0x009503F0, `SHR AL, 0x4`).
pub const NUM_BIT: u8 = 1 << 4;
/// ScrollLock's bit of the modifier byte (0x009503F0, `SHR CL, 0x5`).
pub const SCROLL_BIT: u8 = 1 << 5;

/// Flash's key codes of the toggle keys (`Key.isToggled`): CapsLock 20, NumLock 144, ScrollLock 145 (0x009B3CD0).
pub const CAPS_LOCK: u32 = 0x14;
/// NumLock's key code.
pub const NUM_LOCK: u32 = 0x90;
/// ScrollLock's key code.
pub const SCROLL_LOCK: u32 = 0x91;

/// The kind of a GFx event, as `HandleEvent` tells it apart by its type word (0x009504DC's switch).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    /// Types 1 to 4: the mouse.
    Mouse,
    /// Types 5 and 6: a key down or up.
    Key,
    /// Type 8: SetFocus.
    SetFocus,
    /// Type 9: KillFocus.
    KillFocus,
    /// Type 13: a character.
    Char,
    /// Type 14: IME.
    Ime,
}

/// The state the movie root keeps of the engine's input.
#[derive(Clone, Debug)]
pub struct MovieInput {
    focused: bool,
    down: BTreeSet<u32>,
    caps: bool,
    num: bool,
    scroll: bool,
}

impl Default for MovieInput {
    /// A movie made is focused: the movie root's constructor (the function Ghidra labels `GFxFontManagerStates`) stores
    /// 1 at +0xAE9 (0x0095AD3E, `MOV byte ptr [ESI + 0xae9], 0x1`).
    fn default() -> Self {
        Self {
            focused: true,
            down: BTreeSet::new(),
            caps: false,
            num: false,
            scroll: false,
        }
    }
}

impl MovieInput {
    /// The focus flag (+0xAE9): the movie's events pass only while it is set.
    pub fn focused(&self) -> bool {
        self.focused
    }

    /// The first half of `HandleEvent` (0x009503F0): whether the event goes on to the movie, and, when it does, the
    /// toggle keys taken from its modifier byte. False is the exe's answer 0 (0x00950407 and 0x0095040C: unfocused, and
    /// not SetFocus).
    pub fn admit(&mut self, kind: EventKind, modifiers: u8) -> bool {
        if !self.focused && kind != EventKind::SetFocus {
            return false;
        }
        // 0x00950428: a zero modifier byte leaves the toggles as they are; any other sets all three from its bits, so
        // an event carrying Shift, Ctrl or Alt only (bits 0 to 2) puts them all to 0.
        if modifiers != 0 {
            self.caps = modifiers & CAPS_BIT != 0;
            self.num = modifiers & NUM_BIT != 0;
            self.scroll = modifiers & SCROLL_BIT != 0;
        }
        true
    }

    /// `OnFocus` (0x0094EAB0; the flag is stored at 0x0094EACB and read by 0x0095B070): with `set` false (0x0094EABB)
    /// the keyboard state is reset (0x009B3C00): no key is down, no toggle is on. The flag is kept (0x0094EAC3).
    pub fn on_focus(&mut self, set: bool) {
        if !set {
            self.down.clear();
            self.caps = false;
            self.num = false;
            self.scroll = false;
        }
        self.focused = set;
    }

    /// A key goes down (`FUN_009B3D10`, 0x009505A1): its bit is set when its code is below 0xE5.
    pub fn key_down(&mut self, code: u32) {
        if code < KEY_LIMIT {
            self.down.insert(code);
        }
    }

    /// A key goes up (`FUN_009B3D60`, 0x009505FD): its bit is cleared when its code is below 0xE5.
    pub fn key_up(&mut self, code: u32) {
        if code < KEY_LIMIT {
            self.down.remove(&code);
        }
    }

    /// `Key.isDown(code)`.
    pub fn is_down(&self, code: u32) -> bool {
        self.down.contains(&code)
    }

    /// The codes held down, in order.
    pub fn held(&self) -> impl Iterator<Item = u32> + '_ {
        self.down.iter().copied()
    }

    /// `Key.isToggled(code)` for the three toggle keys (`FUN_009B3CD0`: 0x14, 0x90 and 0x91; any other code is not
    /// one).
    pub fn toggled(&self, code: u32) -> bool {
        match code {
            CAPS_LOCK => self.caps,
            NUM_LOCK => self.num,
            SCROLL_LOCK => self.scroll,
            _ => false,
        }
    }
}
