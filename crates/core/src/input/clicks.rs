//! A mouse button's press as the mouse's reading makes it an event (`ECInput::RawInputWin32::ReadMouse` 0x0087FF40): a
//! press within 200 ms of the same button's last press is a double click (state 0x30000) in place of the press, and the
//! press after a double click is a press again. The registrations hang their own messages on the double click
//! (`CenterOnObjectUnderCursorMessage`, the second `PreMoveCharacterToLocationMessage`, the interface's double-click
//! messages), so the second press of a quick pair sends those and not the press's.

use super::tables::Trigger;
use std::collections::HashMap;

/// The most milliseconds between two presses of a button that make the second a double click (`CMP EDX, 0xC8` at
/// 0x0088028F, `JNC` past the double click at 0x00880297).
pub const DOUBLE_CLICK_MS: u32 = 200;

/// Each mouse button's last press time, milliseconds (the map at the device's +0x160, by the button's code after the
/// swap of `SwapMouseButtons`); a button never pressed reads 0 (the map's lookup 0x0051FD90 inserts it so).
#[derive(Clone, Debug, Default)]
pub struct ClickTimes(HashMap<u16, u32>);

impl ClickTimes {
    /// A press of the button `code` at `at` milliseconds (DirectInput's time stamp, the record's +8): a double click
    /// where the time since the button's last press is under [`DOUBLE_CLICK_MS`] (an unsigned difference, so a clock
    /// that wrapped round counts as long ago), the stored time then zeroed (0x0088029E) so the next press is a press;
    /// else a press, its time stored (0x008802E7).
    pub fn press(&mut self, code: u16, at: u32) -> Trigger {
        let last = self.0.entry(code).or_default();
        if at.wrapping_sub(*last) < DOUBLE_CLICK_MS {
            *last = 0;
            Trigger::DoubleClick
        } else {
            *last = at;
            Trigger::Press
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::word::mouse;

    /// Fixture: a time well after the clock's start, milliseconds.
    const T: u32 = 10_000;

    /// 0x0088028F: a second press 199 ms after the first is a double click; 200 ms after it is a press.
    #[test]
    fn a_second_press_within_200_ms_is_a_double_click() {
        let mut clicks = ClickTimes::default();
        assert_eq!(clicks.press(mouse::LEFT, T), Trigger::Press);
        assert_eq!(clicks.press(mouse::LEFT, T + 199), Trigger::DoubleClick);
        let mut clicks = ClickTimes::default();
        clicks.press(mouse::LEFT, T);
        assert_eq!(clicks.press(mouse::LEFT, T + DOUBLE_CLICK_MS), Trigger::Press);
    }

    /// 0x0088029E: the double click zeroes the stored time, so a third quick press is a press again, and a fourth after
    /// it a double click.
    #[test]
    fn the_press_after_a_double_click_is_a_press() {
        let mut clicks = ClickTimes::default();
        let presses = [T, T + 50, T + 100, T + 150].map(|at| clicks.press(mouse::LEFT, at));
        assert_eq!(
            presses,
            [
                Trigger::Press,
                Trigger::DoubleClick,
                Trigger::Press,
                Trigger::DoubleClick
            ]
        );
    }

    /// The map is by the button's code: a quick press of the other button after one of the left is a press.
    #[test]
    fn each_button_keeps_its_own_time() {
        let mut clicks = ClickTimes::default();
        clicks.press(mouse::LEFT, T);
        assert_eq!(clicks.press(mouse::RIGHT, T + 10), Trigger::Press);
        assert_eq!(clicks.press(mouse::LEFT, T + 20), Trigger::DoubleClick);
    }
}
