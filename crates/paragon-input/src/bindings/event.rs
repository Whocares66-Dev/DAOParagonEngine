use super::devices::LAST_MOUSE_BUTTON;
use crate::tables::{Action, REGISTRATIONS, Registration, Trigger};
use crate::word::{AXIS_DEVICE, DEVICE_MASK, GAMEPAD_DEVICE, InputWord, KEYBOARD_DEVICE, MOUSE_DEVICE, mouse};

/// A word's state bits (`InputWord::GetState` 0x00880780: `& 0xF0000`), tables.rs's [`Trigger`]s.
const STATE_MASK: u32 = 0x000F_0000;
const RELEASE_STATE: u32 = 0x0001_0000;
const PRESS_STATE: u32 = 0x0002_0000;
const DOUBLE_CLICK_STATE: u32 = 0x0003_0000;
const MOVE_STATE: u32 = 0x0004_0000;
const SCROLL_STATE: u32 = 0x0005_0000;
/// The last gamepad button's code (`InputCode::IsGamepadButton` 0x00880670: 0 to 0x1F).
const LAST_GAMEPAD_BUTTON: u16 = 0x1F;

/// The trigger of a word's state bits ([`trigger_state`] back); none for a word with no state.
pub(super) const fn state_trigger(state: InputWord) -> Option<Trigger> {
    match state.0 & STATE_MASK {
        RELEASE_STATE => Some(Trigger::Release),
        PRESS_STATE => Some(Trigger::Press),
        DOUBLE_CLICK_STATE => Some(Trigger::DoubleClick),
        MOVE_STATE => Some(Trigger::Move),
        SCROLL_STATE => Some(Trigger::Scroll),
        _ => None,
    }
}

/// A trigger's state bits.
const fn trigger_state(trigger: Trigger) -> u32 {
    match trigger {
        Trigger::Release => RELEASE_STATE,
        Trigger::Press => PRESS_STATE,
        Trigger::DoubleClick => DOUBLE_CLICK_STATE,
        Trigger::Move => MOVE_STATE,
        Trigger::Scroll => SCROLL_STATE,
    }
}

/// The state word of the mapper entries an action's message mapping makes (`AddMapping` 0x00894BB0's second argument,
/// the entry's +4 from `InputMapper::AddEntry` 0x0087D480): its trigger's state with a device. `RegisterActions`
/// (0x006E30D0) makes it with `InputWord::SetMouse` (0x00880760) for its four mouse mappings, the wheel's zoom (ZoomIn,
/// ZoomOut) and the two perform actions' release, and with `InputWord::SetKeyboard` (0x00880740) for the other 41.
pub(super) fn mapping_state(action: Action, trigger: Trigger) -> InputWord {
    let device = match action {
        Action::ZoomIn | Action::ZoomOut | Action::PerformPrimaryAction | Action::PerformSecondaryAction => {
            MOUSE_DEVICE
        }
        _ => KEYBOARD_DEVICE,
    };
    InputWord(device | trigger_state(trigger))
}

/// `InputCode::IsMouseButton` (0x00880630).
pub(super) fn is_mouse_button(code: u16) -> bool {
    (mouse::LEFT..=LAST_MOUSE_BUTTON).contains(&code)
}

/// `InputCode::IsGamepadButton` (0x00880670).
fn is_gamepad_button(code: u16) -> bool {
    code <= LAST_GAMEPAD_BUTTON
}

/// `InputWord::Validated` (0x00880C40): the word itself where it is a key a binding can hold, a keyboard key, a mouse
/// button or a gamepad button (or no word); else none.
pub(super) fn validated(word: InputWord) -> InputWord {
    let valid = word.is_none()
        || match word.0 & DEVICE_MASK {
            KEYBOARD_DEVICE => true,
            MOUSE_DEVICE => is_mouse_button(word.code()),
            GAMEPAD_DEVICE => is_gamepad_button(word.code()),
            _ => false,
        };
    if valid { word } else { InputWord::NONE }
}

/// `InputMapper::MergeEvent` (0x008807E0): a key put with a mapper entry's state word, the pair the mapper would key
/// the entry by; (none, none) where the key cannot drive an entry of that state.
///
/// - No key: the key and the state as given (0x008807EA).
/// - The same device: a keyboard key with any keyboard state (0x0088081E); a mouse key with a mouse state of release,
///   press or double-click if it is a button (0x00880903), a wheel code with press made the wheel's state (0x00880923);
///   with movement, if it is the movement (0x0088086B); with the wheel, the wheel's codes (0x008808A5), a button made
///   press (0x008808C3); an axis with any (0x0088093F); a gamepad key with any if it is a button (0x0088094B).
/// - A keyboard key with a mouse state (0x00880A31): release and press kept, the wheel made press, on the keyboard.
/// - A mouse key with a keyboard state (0x00880AE1): a button with release or press, on the mouse; a wheel code with
///   press made the wheel's state.
/// - Anything else: (none, none) (0x00880BCA).
pub fn merge_event(key: InputWord, state: InputWord) -> (InputWord, InputWord) {
    const NONE: (InputWord, InputWord) = (InputWord::NONE, InputWord::NONE);
    if key.is_none() {
        return (key, state);
    }
    let (key_device, state_device) = (key.0 & DEVICE_MASK, state.0 & DEVICE_MASK);
    let state_bits = state.0 & STATE_MASK;
    let code = key.code();
    let is_wheel = code == mouse::WHEEL_UP || code == mouse::WHEEL_DOWN;
    let on = |device: u32, bits: u32| (key, InputWord(device | bits));
    if key_device == state_device {
        match (state_device, state_bits) {
            (KEYBOARD_DEVICE, _) => return (key, state),
            (MOUSE_DEVICE, RELEASE_STATE | PRESS_STATE | DOUBLE_CLICK_STATE) => {
                if is_mouse_button(code) {
                    return (key, state);
                }
                if state_bits == PRESS_STATE && is_wheel {
                    return on(MOUSE_DEVICE, SCROLL_STATE);
                }
            }
            (MOUSE_DEVICE, MOVE_STATE) if code == mouse::MOVE_X || code == mouse::MOVE_Y => return (key, state),
            (MOUSE_DEVICE, SCROLL_STATE) => {
                if is_wheel {
                    return (key, state);
                }
                if is_mouse_button(code) {
                    return on(MOUSE_DEVICE, PRESS_STATE);
                }
            }
            _ => {}
        }
        return match state_device {
            AXIS_DEVICE => (key, state),
            GAMEPAD_DEVICE if is_gamepad_button(code) => (key, state),
            _ => NONE,
        };
    }
    match (key_device, state_device) {
        (KEYBOARD_DEVICE, MOUSE_DEVICE) => match state_bits {
            PRESS_STATE | RELEASE_STATE => on(KEYBOARD_DEVICE, state_bits),
            SCROLL_STATE => on(KEYBOARD_DEVICE, PRESS_STATE),
            _ => NONE,
        },
        (MOUSE_DEVICE, KEYBOARD_DEVICE) if is_mouse_button(code) => match state_bits {
            PRESS_STATE | RELEASE_STATE => on(MOUSE_DEVICE, state_bits),
            _ => NONE,
        },
        (MOUSE_DEVICE, KEYBOARD_DEVICE) if is_wheel && state_bits == PRESS_STATE => on(MOUSE_DEVICE, SCROLL_STATE),
        _ => NONE,
    }
}

/// `GroupedInputs::IsKeyValid` (0x00893840): whether each of the action's mappings takes the key, its two keys'
/// mappings (+0xF0 and +0x100, the same ones for both) asked one by one. A message mapping asks the mapper
/// (`InputMapper::IsKeyValidForEntry` 0x0087B970: no key, or [`merge_event`] of the key with the entry's state is not
/// (none, none)); an input mapping asks the bindings (`Input::IsKeyValidForBinding` 0x00891100: no key, or
/// `validated` keeps it; the binding's own key is not looked at). The answers are ANDed from true, or, for an action
/// whose +0x118 is set (ZoomIn, ZoomOut; [`Action::flags`]), ORed from false.
pub fn is_key_valid(action: Action, key: InputWord) -> bool {
    let takes_entry = |trigger| {
        key.is_none() || merge_event(key, mapping_state(action, trigger)) != (InputWord::NONE, InputWord::NONE)
    };
    let takes_binding = || key.is_none() || !validated(key).is_none();
    let answers = REGISTRATIONS.iter().filter_map(|r| match *r {
        Registration::Message { action: a, trigger, .. } if a == action => Some(takes_entry(trigger)),
        Registration::Input { action: a, .. } if a == action => Some(takes_binding()),
        _ => None,
    });
    let any = action.flags().0;
    let mut valid = !any;
    for answer in answers {
        valid = if any { valid || answer } else { valid && answer };
    }
    valid
}

/// A key event: the word with the modifiers held, and its edge or motion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Event {
    pub word: InputWord,
    pub trigger: Trigger,
}

impl Event {
    /// The wheel's events of one mouse read (`RawInputWin32::ReadMouse` 0x0087FF40): one for each notch turned, up for
    /// a count above 0, down for one below. The word is made with no modifiers whatever is held (the mask stored as 0
    /// at 0x00880178, beside the code 0x16 and the state 0x50000), where a button's word takes the held ones: a wheel
    /// message keyed with no modifier is sent with Shift or Ctrl down too.
    pub fn wheel(notches: i32) -> impl Iterator<Item = Self> {
        let code = if notches > 0 {
            mouse::WHEEL_UP
        } else {
            mouse::WHEEL_DOWN
        };
        (0..notches.unsigned_abs()).map(move |_| Self {
            word: InputWord::mouse(code),
            trigger: Trigger::Scroll,
        })
    }

    /// The motion's events of one mouse read (`RawInputWin32::ReadMouse` 0x0087FF40, after its records): one for each
    /// axis that moved, x then y (the two flags the records of offsets 0 and 4 set), each word made with no modifiers
    /// (`MakeMouse(20, 0)`, `MakeMouse(21, 0)`, the state 0x40000).
    pub fn motion(moved_x: bool, moved_y: bool) -> impl Iterator<Item = Self> {
        [(moved_x, mouse::MOVE_X), (moved_y, mouse::MOVE_Y)]
            .into_iter()
            .filter_map(|(moved, code)| {
                moved.then_some(Self {
                    word: InputWord::mouse(code),
                    trigger: Trigger::Move,
                })
            })
    }
}

#[cfg(test)]
mod tests;
