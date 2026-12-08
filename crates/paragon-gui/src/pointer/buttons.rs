//! Movie mouse-button mask and synchronization rules (`GuiMovie::SyncButtons` 0x00518BD0 and `GuiMovie::MouseUp`
//! 0x00518A50).

/// A double click is the button's number plus this, as the engine numbers the events (`DispatchMouseDown` 0x00512340).
pub const DOUBLE_CLICK: u8 = 4;

/// Each button's number and its bits in the held mask: left 0 and 0x11, middle 2 and 0x44, right 1 and 0x22
/// (`GuiMovie::SyncButtons` 0x00518BD0).
const SYNC_BUTTONS: [(u8, u8); 3] = [(0, 0x11), (2, 0x44), (1, 0x22)];

/// A button's call on a movie that `GuiMovie::SyncButtons` 0x00518BD0 makes (the numbers are the engine's: 0 left, 1
/// right, 2 middle).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonCall {
    Down(u8),
    Up(u8),
}

/// The first held button in `SyncButtons`' order (left, middle, right), without heap allocation.
pub(super) fn first_held_button(held_mask: u8) -> Option<u8> {
    SYNC_BUTTONS
        .into_iter()
        .find_map(|(button, bits)| (held_mask & bits != 0).then_some(button))
}

/// `GuiMovie::SyncButtons` 0x00518BD0, for the buttons left, middle and right in turn: a button that is down and has
/// neither its plain bit nor its double-click bit in the movie's held mask (+0x34: bit n for button n, bit n+4 for its
/// double click; masks 0x11, 0x44, 0x22) is pressed; one that is up and has either is released.
pub fn sync_buttons(held_mask: u8, down: [bool; 3]) -> Vec<ButtonCall> {
    let [left, middle, right] = down;
    let mut calls = Vec::new();
    for (is_down, (button, bits)) in [left, middle, right].into_iter().zip(SYNC_BUTTONS) {
        let held = held_mask & bits != 0;
        if is_down && !held {
            calls.push(ButtonCall::Down(button));
        } else if !is_down && held {
            calls.push(ButtonCall::Up(button));
        }
    }
    calls
}

/// `GuiMovie::MouseUp` 0x00518A50: the button numbers of the up events (type 3) it sends the movie for `button`'s
/// release, in its order, given the movie's held mask (+0x34). With the button's double-click bit (1 << (button +
/// `DOUBLE_CLICK`)) set, the double click's up, numbered button + `DOUBLE_CLICK`, goes first (the test at 0x00518A98,
/// the number stored at 0x00518ABB); the plain up follows whatever the mask holds (0x00518B27). Both are at the pointer
/// the caller gives. The mask after it is [`after_mouse_up`]'s.
pub fn mouse_up(button: u8, held_mask: u8) -> Vec<u8> {
    let double = button + DOUBLE_CLICK;
    let has_double = held_mask & (1 << double) != 0;
    let mut ups = Vec::with_capacity(1 + usize::from(has_double));
    if has_double {
        ups.push(double);
    }
    ups.push(button);
    ups
}

/// `GuiMovie::MouseUp` 0x00518A50: the up is sent whatever the mask says (0x00518B27) and the whole mask is cleared,
/// the other buttons' bits too (0x00518B24, 0x00518BAC): the held and double-click flags after one button's release.
pub fn after_mouse_up(_held: [bool; 3], _double: [bool; 3]) -> ([bool; 3], [bool; 3]) {
    ([false; 3], [false; 3])
}

/// A movie's held-button mask (+0x34, 0x00518BD0): bit n for button n held, bit n + 4 for its double click.
pub fn held_mask(held: [bool; 3], double: [bool; 3]) -> u8 {
    // The double-click bits are the plain bits shifted up by the double click's number (`DispatchMouseDown`
    // 0x00512340).
    const DOUBLE_SHIFT: usize = DOUBLE_CLICK as usize;
    (0..held.len()).fold(0, |mask, b| {
        mask | u8::from(held[b]) << b | u8::from(double[b]) << (b + DOUBLE_SHIFT)
    })
}
