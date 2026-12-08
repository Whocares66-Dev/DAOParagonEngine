use super::{Devices, Event, NO_CURSOR_POINT, Pressed};
use crate::modes::InputModes;
use crate::tables::Trigger;
use crate::word::{InputWord, Modifiers, mouse};

/// Fixture: the keys and buttons held, by scancode and by the engine's button code.
#[derive(Default)]
pub(super) struct Held {
    pub(super) keys: Vec<u16>,
    pub(super) buttons: Vec<u16>,
}

impl Held {
    pub(super) fn keys(keys: impl IntoIterator<Item = u16>) -> Self {
        Self {
            keys: keys.into_iter().collect(),
            ..Self::default()
        }
    }
    pub(super) fn buttons(buttons: impl IntoIterator<Item = u16>) -> Self {
        Self {
            buttons: buttons.into_iter().collect(),
            ..Self::default()
        }
    }
}

impl Pressed for Held {
    fn key_down(&self, scancode: u16) -> bool {
        self.keys.contains(&scancode)
    }
    fn button_down(&self, code: u16) -> bool {
        self.buttons.contains(&code)
    }
}

pub(super) fn devices(pressed: &Held, modifiers: Modifiers) -> Devices<'_, Held> {
    Devices {
        pressed,
        modifiers,
        motion: (0, 0),
        cursor: NO_CURSOR_POINT,
    }
}

/// Fixture: groups with one group on that allows `allowed` and bars `barred`.
pub(super) fn modes_with(allowed: &[&str], barred: &[&str]) -> InputModes {
    let mut modes = InputModes::default();
    let group = modes.create("Fixture");
    for text in allowed {
        modes.allow_text(group, text);
    }
    for text in barred {
        modes.bar_text(group, text);
    }
    modes.push(group);
    modes
}

/// Fixture: the wheel's notch up with nothing held, an event the mapper files more than one text under (the
/// cursor's fixed scroll, the GUI's any-modifier scroll).
pub(super) fn wheel_up() -> Event {
    Event {
        word: InputWord::mouse(mouse::WHEEL_UP),
        trigger: Trigger::Scroll,
    }
}

/// Fixture: DirectInput's F1 (`DIK_F1`).
pub(super) const F1: u16 = 0x3B;
/// Fixture: DirectInput's J (`DIK_J`).
pub(super) const J: u16 = 0x24;
