use super::{Event, event::is_mouse_button, swapped_mouse_code};
use crate::clicks::ClickTimes;
use crate::tables::Trigger;
use crate::word::{InputWord, Modifiers};

/// One notch of the wheel in a mouse record's data (Windows' `WHEEL_DELTA`).
pub const WHEEL_DELTA: i32 = 120;

/// The notches of one wheel record (`RawInputWin32::ReadMouse` 0x0087FF40, the record of offset 8): its data over
/// [`WHEEL_DELTA`], cut toward zero, each record by itself. A record of less than a notch makes none, and two such
/// records are not added up.
pub const fn wheel_record_notches(data: i32) -> i32 {
    data / WHEEL_DELTA
}

/// A modifier change's events (`PollKeyboard` calls `EmitKeyReleases` 0x0087F210 and then `EmitKeyPresses`
/// 0x0087F2A0 for it; `ReadMouse` 0x0087FF40 calls 0x0087F330 and 0x0087F5E0 for the buttons): every held key's release
/// under the old modifiers is queued before any press under the new (0x0087F242: one pass over the keys pushes only
/// releases), so with two held keys the order is release, release, press, press. The keyboard's read makes it for each
/// modifier key's record, over the keys its earlier records left down ([`RawInput::poll`]). The held keys come in
/// [`emit_key_releases`]'s order, which both passes keep.
pub fn modifier_change_events(held: &[InputWord], old: Modifiers, new: Modifiers) -> Vec<Event> {
    modifier_events(held.iter().copied(), old, new).collect()
}

fn modifier_events(
    held: impl Iterator<Item = InputWord> + Clone,
    old: Modifiers,
    new: Modifiers,
) -> impl Iterator<Item = Event> {
    let release = held.clone().map(move |word| Event {
        word: word.with(old),
        trigger: Trigger::Release,
    });
    let press = held.map(move |word| Event {
        word: word.with(new),
        trigger: Trigger::Press,
    });
    release.chain(press)
}

/// The modifier keys' scancodes, which a modifier change neither releases nor presses (`IsModifierScancode`
/// 0x0087DF60): right and left Shift, right and left Alt, right and left Ctrl.
pub const MODIFIER_SCANCODES: [u16; 6] = [0x36, 0x2A, 0xB8, 0x38, 0x9D, 0x1D];

/// The keyboard's scancodes, the passes' range (0x0087F289: up to 0x100).
const SCANCODES: u16 = 0x100;

/// `ECInput::RawInputWin32::EmitKeyReleases` (0x0087F210): the keys a modifier change releases, as keyboard words, in
/// the pass's order. It walks the scancodes from 0 up (0x0087F286), skips the six modifier keys
/// ([`MODIFIER_SCANCODES`], 0x0087F230) and takes each one down (`IsScancodeDown` 0x0087DE50, 0x0087F240) once.
/// `EmitKeyPresses` (0x0087F2A0) walks the same way. [`modifier_change_events`] gives each word the trigger and the
/// modifiers (release 0x10000 under the old, 0x0087F24F).
///
/// Left: the event's timestamp and sequence, both 0 here (the two pushes at 0x0087F242 into `Event::Event` 0x00880520);
/// [`Event`] has neither, and nothing in Paragon orders events by them. The pass is made for each modifier key's record
/// in `PollKeyboard`'s buffer (0x0087FEBA) over the key state the earlier records left ([`RawInput::poll`]).
pub fn emit_key_releases(down: impl IntoIterator<Item = u16>) -> Vec<InputWord> {
    let mut keys: Vec<_> = down
        .into_iter()
        .filter(|&code| is_replayed_key(code))
        .map(InputWord::key)
        .collect();
    keys.sort_unstable_by_key(|word| word.code());
    keys.dedup();
    keys
}

fn is_replayed_key(code: u16) -> bool {
    code < SCANCODES && !MODIFIER_SCANCODES.contains(&code)
}

/// One of the frame's device records, in the order the window received it: DirectInput's buffered records
/// (`GetDeviceData`), which `Poll` (0x008804F0) reads device by device, the keyboard's and then the mouse's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Record {
    /// A key's record (`PollKeyboard` 0x0087FCF0): its scancode, and whether it went down (the data's 0x80).
    Key { code: u16, down: bool },
    /// A mouse button's record (`ReadMouse` 0x0087FF40, an offset from 0x0C): its code before the swap of
    /// `SwapMouseButtons` (0x0C + DirectInput's button), and whether it went down (the data's 0x80).
    Button { code: u16, down: bool },
    /// A wheel record's data (`ReadMouse`, the record of offset 8): away from the player positive, [`WHEEL_DELTA`] a
    /// notch.
    Wheel(i32),
}

/// The devices' state between two reads (`ECInput::RawInputWin32`): the keyboard's and the mouse buttons' states as the
/// last read left them, the modifiers of the last mouse read and each button's last press.
#[derive(Clone, Debug, Default)]
pub struct RawInput {
    /// The keyboard's state (+0x3D..+0x13C), the scancodes down: each key's record moves it, the read's end refreshes
    /// it.
    keys: Vec<u16>,
    /// The mouse buttons' state (+0x188..+0x18F), by their codes before the swap: refreshed at the read's end alone.
    buttons: Vec<u16>,
    /// The modifiers of the last mouse read (+0x174, 0 at the start).
    mouse_modifiers: Modifiers,
    /// Each button's last press, which makes a quick second press a double click.
    clicks: ClickTimes,
}

impl RawInput {
    /// `GetModifierMask` (0x0087DFA0): Shift where either Shift key is down in the keyboard's state, Alt where either
    /// Alt is, Ctrl where either Ctrl is.
    pub fn modifiers(&self) -> Modifiers {
        let [right_shift, left_shift, right_alt, left_alt, right_ctrl, left_ctrl] = MODIFIER_SCANCODES;
        let down = |a: u16, b: u16| self.keys.binary_search(&a).is_ok() || self.keys.binary_search(&b).is_ok();
        let mut modifiers = Modifiers::NONE;
        if down(right_shift, left_shift) {
            modifiers |= Modifiers::SHIFT;
        }
        if down(right_alt, left_alt) {
            modifiers |= Modifiers::ALT;
        }
        if down(right_ctrl, left_ctrl) {
            modifiers |= Modifiers::CTRL;
        }
        modifiers
    }

    /// `ECInput::RawInputWin32::Poll` (0x008804F0) over the frame's `records`, in the order they came: the keyboard's
    /// read (`PollKeyboard` 0x0087FCF0) over the key records, then the mouse's (`ReadMouse` 0x0087FF40) over the
    /// buttons' and the wheel's, then the motion's events (`moved`, x and y, [`Event::motion`]). `swapped` is
    /// `SwapMouseButtons`; `now_ms` the milliseconds a button's press is stamped with. `Poll` ends with
    /// [`Self::refresh_device_states`], the caller's next call.
    pub fn poll(&mut self, records: &[Record], swapped: bool, moved: (bool, bool), now_ms: u32) -> Vec<Event> {
        let mut events = Vec::new();
        self.poll_keyboard(records, &mut events);
        self.read_mouse(records, swapped, now_ms, &mut events);
        events.extend(Event::motion(moved.0, moved.1));
        events
    }

    /// `PollKeyboard` (0x0087FCF0): the mask taken as the state stands (`GetModifierMask` at its head); each key's
    /// record moves the state and is one event, a press or a release, under the mask. A modifier key's record
    /// (`IsModifierScancode` 0x0087DF60) moves the state and is no event of its own: every key then down is released
    /// under the mask and pressed again under the new one (`EmitKeyReleases` 0x0087F210, `EmitKeyPresses` 0x0087F2A0,
    /// whether the mask changed or not), which the records after it take.
    fn poll_keyboard(&mut self, records: &[Record], events: &mut Vec<Event>) {
        let mut mask = self.modifiers();
        for record in records {
            let Record::Key { code, down } = *record else {
                continue;
            };
            match self.keys.binary_search(&code) {
                Err(at) if down => self.keys.insert(at, code),
                Ok(at) if !down => _ = self.keys.remove(at),
                _ => {}
            }
            if MODIFIER_SCANCODES.contains(&code) {
                let new = self.modifiers();
                let held = self
                    .keys
                    .iter()
                    .copied()
                    .filter(|&code| is_replayed_key(code))
                    .map(InputWord::key);
                events.extend(modifier_events(held, mask, new));
                mask = new;
            } else {
                let trigger = if down { Trigger::Press } else { Trigger::Release };
                events.push(Event {
                    word: InputWord::key(code).with(mask),
                    trigger,
                });
            }
        }
    }

    /// `ReadMouse` (0x0087FF40): the mask as the keyboard's read left it; where it differs from the last mouse read's,
    /// the buttons down at the last refresh released under the old and pressed under the new (0x0087F330, 0x0087F5E0:
    /// in DirectInput's order, each swapped). Then each button's and wheel's record in turn: a button's an event under
    /// the mask, swapped, its press a double click where [`ClickTimes`] says so; a wheel's its whole notches with no
    /// modifiers ([`wheel_record_notches`], [`Event::wheel`]). The buttons' state is not moved by their records.
    fn read_mouse(&mut self, records: &[Record], swapped: bool, now_ms: u32, events: &mut Vec<Event>) {
        let modifiers = self.modifiers();
        if modifiers != self.mouse_modifiers {
            let held = self
                .buttons
                .iter()
                .map(|&code| InputWord::mouse(swapped_mouse_code(code, swapped)));
            events.extend(modifier_events(held, self.mouse_modifiers, modifiers));
        }
        self.mouse_modifiers = modifiers;
        for record in records {
            match *record {
                Record::Key { .. } => {}
                Record::Button { code, down } => {
                    let code = swapped_mouse_code(code, swapped);
                    let trigger = if down {
                        self.clicks.press(code, now_ms)
                    } else {
                        Trigger::Release
                    };
                    events.push(Event {
                        word: InputWord::mouse(code).with(modifiers),
                        trigger,
                    });
                }
                Record::Wheel(data) => events.extend(Event::wheel(wheel_record_notches(data))),
            }
        }
    }

    /// `ECInput::RawInputWin32::ReleaseHeldKeys` (0x0087EE80): releases every held non-modifier scancode (`0..0x100`)
    /// in ascending scancode order under the current [`Self::modifiers`] mask, clearing each released key from the
    /// keyboard state while leaving modifier scancodes intact for [`Self::release_held_mouse_buttons`].
    pub fn release_held_keys(&mut self, events: &mut Vec<Event>) {
        let mask = self.modifiers();
        self.keys.retain(|&code| {
            if is_replayed_key(code) {
                events.push(Event {
                    word: InputWord::key(code).with(mask),
                    trigger: Trigger::Release,
                });
                false
            } else {
                true
            }
        });
    }

    /// `ECInput::RawInputWin32::ReleaseHeldMouseButtons` (0x0087EF30): releases every held mouse button
    /// (`rgbButtons[0..8]`, codes `0x0C..=0x13`) in device order under the current [`Self::modifiers`] mask, applying
    /// [`swapped_mouse_code`] for `SwapMouseButtons` and clearing the button state.
    pub fn release_held_mouse_buttons(&mut self, swapped: bool, events: &mut Vec<Event>) {
        let modifiers = self.modifiers();
        for code in self.buttons.drain(..) {
            events.push(Event {
                word: InputWord::mouse(swapped_mouse_code(code, swapped)).with(modifiers),
                trigger: Trigger::Release,
            });
        }
    }

    /// Releases every held non-modifier key and mouse button on window focus loss (calls
    /// [`Self::release_held_keys`] then [`Self::release_held_mouse_buttons`], in `Poll`'s keyboard-then-mouse order).
    pub fn release_held(&mut self, swapped: bool) -> Vec<Event> {
        let mut events = Vec::new();
        self.release_held_keys(&mut events);
        self.release_held_mouse_buttons(swapped, &mut events);
        events
    }

    /// `RefreshDeviceStates` (0x0087DDC0), `Poll`'s end: the keyboard's and the buttons' states read whole from the
    /// devices (`GetDeviceState`), the keys by scancode and the buttons by their codes before the swap. The mouse's state
    /// holds eight buttons (`rgbButtons`, the codes `InputCode::IsMouseButton` 0x00880630 names), all the replays of
    /// 0x0087F330 and 0x0087F5E0 visit: a code past them is not kept.
    pub fn refresh_device_states(
        &mut self,
        keys: impl IntoIterator<Item = u16>,
        buttons: impl IntoIterator<Item = u16>,
    ) {
        refresh_codes(&mut self.keys, keys);
        let buttons = buttons.into_iter().filter(|&code| is_mouse_button(code));
        refresh_codes(&mut self.buttons, buttons);
    }
}

// Keep device order and set semantics for modifier replay, reusing storage across refreshes.
fn refresh_codes(codes: &mut Vec<u16>, down: impl IntoIterator<Item = u16>) {
    codes.clear();
    codes.extend(down);
    codes.sort_unstable();
    codes.dedup();
}

#[cfg(test)]
mod tests;
