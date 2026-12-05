//! Keys to the game's inputs and messages (DAOLib dev/INPUT.md, "Bindings", "Actions and their keys",
//! "`KeyBindings.ini` and the defaults"; the tables are tables.rs's):
//!
//! - **The actions' keys** ([`ActionKeys`]) as `ResetKeys` (0x006EA9F0) and `LoadKeyBindings` (0x00895580) make them:
//!   every key cleared, the defaults (0x006E9510), `keymap.gda` (table 292, the language's column or `EN-US`, its
//!   `TeleportPlayer--DEBUG` skipped), then the player's `KeyBindings.ini`, each of whose keys is taken from whatever
//!   action held it (`TakeKey` 0x00893BA0).
//! - **Remapping a key** ([`Remapping`], the Options screen's Controls tab): `EnableKeyRemappingMessage` (0x008947F0)
//!   names the action and slot waiting for a key; the frame's next raw input (`HandleRawInput` 0x00894ED0) goes to
//!   `SetKey` (0x00894CC0) with its report, which refuses a key the action's mappings do not take (`IsKeyValid`
//!   0x00893840), takes it from the action that held it and says so in `RemappingError`; the Options screen's OK writes
//!   the slots changed (`SaveToConfig` 0x00895980).
//! - **A key's messages** ([`Mapper`]): an action's message mappings under its two keys, and the fixed ones, looked up
//!   by the event's word with the modifiers held (the mapper's map +0x14) and, for an entry keyed without them, by the
//!   word without (+0x38); each message text is sent only if the groups on let it through (0x0087C950).
//! - **A numbered input's bindings** ([`Bindings`]): the fixed ones (a modifier-free one under every combination of
//!   Shift, Ctrl and Alt) and an action's input mappings under its keys. `IsDown` (0x00892340) is any of them down,
//!   a chord's both keys, and only if the groups let the input through.
//! - **A key down** (the state query, 0x0087E080, 0x0087E0E0): a keyboard key only with exactly its modifiers held (a
//!   word of modifiers alone answers whether exactly those are held); a mouse button likewise, with the first two
//!   swapped under `SwapMouseButtons` (`QueryMouseState` 0x0087E0E0, the option at `ClientOptions` +0x350).
//! - **`AxisPair`** (0x00892670): a numbered input's first binding's two keys as ints ([`Frame::pairs`]).
//!
//! The app reads the devices ([`Pressed`]), the install's keymap and the player's ini, and sends the messages.

use super::clicks::ClickTimes;
use super::modes::InputModes;
use super::tables::{
    Action, DEFAULT_KEYS, INI_SECTION, NumberedInput, REGISTRATIONS, Registration, Trigger, UNASSIGNED, ini_text,
    ini_value, parse, write_ini_value,
};
use super::word::{
    AXIS_DEVICE, DEVICE_MASK, Device, GAMEPAD_DEVICE, InputWord, KEYBOARD_DEVICE, MOUSE_DEVICE, Modifiers, mouse,
};
use std::collections::{BTreeSet, HashMap};

/// The action name whose keymap rows the exe passes over (`ResetKeys` 0x006EA9F0, the literal at 0x00B13AA0 compared
/// with the label less its slot suffix, 0x006EAB70).
const DEBUG_TELEPORT_LABEL: &str = "TeleportPlayer--DEBUG";

/// Each action's two keys (`PrimaryMappedKey`, `SecondaryMappedKey`; the words at +0x110 and +0x114), [`InputWord::NONE`]
/// for none, and which of them changed since `KeyBindings.ini` was last read or written.
#[derive(Clone, Debug, Default)]
pub struct ActionKeys {
    keys: HashMap<Action, [InputWord; 2]>,
    /// The action's +0x138: bit 0 its first key, bit 1 its second. Every set of a slot sets its bit (`GroupedInputs::SetKey`
    /// 0x00893A40, `|= 1 << slot`); `LoadFromConfig` (0x00895580) makes them the slots the file lacks, and `SaveToConfig`
    /// (0x00895980) writes the slots whose bit is set and clears them.
    changed: HashMap<Action, u8>,
}

impl ActionKeys {
    /// The keys as the game starts with them: `ResetKeys` (called at 0x006418B2 by `GameModeController::Initialize`), then
    /// `LoadKeyBindings` (whose CALL of `LoadFromConfig` is 0x006EA947). `keymap` is keymap.gda's rows in table order, each
    /// its `Label` and its key's text in the language's column (`en-us`'s, the one Paragon plays in: the exe falls back to
    /// it for a language without); `ini` the player's `KeyBindings.ini`, where there is one.
    pub fn load(keymap: impl IntoIterator<Item = (String, String)>, ini: Option<&str>) -> Self {
        let mut keys = Self::default();
        keys.reset(keymap);
        if let Some(ini) = ini {
            keys.load_from_config(ini);
        }
        keys
    }

    /// `ResetKeys` (0x006EA9F0), as the game's start and the Controls tab's Restore Defaults (`RestoreTabDefaults`
    /// 0x005E5F40, tab 2) make it: every key cleared (`ClearKeys` 0x00893D70, the CALL at 0x006EAA36), the defaults
    /// (0x006E9510, the CALL at 0x006EAA3B), keymap.gda's rows in table order (those of `TeleportPlayer--DEBUG` passed
    /// over), then the two given in code. Each goes through `SetKey` without its report, so a key the action does not
    /// take is left out.
    pub fn reset(&mut self, keymap: impl IntoIterator<Item = (String, String)>) {
        self.clear_keys();
        self.set_default_key_bindings();
        // keymap.gda (0x006EAAE0 to 0x006EAC64): the label less its last two characters is the action, `_0` or `_1` the
        // slot; each row's key parsed (`InputWord::Parse` 0x008823C0) and set through `SetKey` (the CALL at 0x006EAC00).
        for (label, text) in keymap {
            if let Some((action, slot)) = keymap_label(&label) {
                self.set_key(action, slot, parse(&text));
            }
        }
        // `SetPerformActionKeys` after the keymap's rows (the CALL at 0x006EAC6A).
        self.set_perform_action_keys();
    }

    /// `LoadFromConfig` (0x00895580, `LoadKeyBindings` 0x006EA8F0's; the Options screen's every close reads it again,
    /// `RevertAll` 0x005E5F60 -> `CopyTabFrom` 0x005E49C0 for the Controls tab): the actions in table order (the loop over
    /// the actions vector, 0x008955E0), skipping the actions the game gives in code (the hidden byte +0x119), each action's
    /// slot 0 then slot 1 looked up as the ini names it, `<Action>_0` and `<Action>_1` in "Key Bindings"; each key present
    /// taken from any other action (`TakeKey`, 0x0089573A and 0x00895863), then set (0x00895783, 0x008958AA). The action's
    /// changed bits are then the slots the file lacks (0x00895917).
    pub fn load_from_config(&mut self, ini: &str) {
        for action in Action::ALL.iter().copied().filter(|a| !a.flags().1) {
            let mut missing = 0;
            for slot in 0..2 {
                let label = format!("{}_{slot}", action.name());
                // An empty value is no value (`ReadIniString` returns false for a zero length, 0x0089571F): the key stays
                // as the defaults and the keymap left it.
                let Some(value) = ini_value(ini, INI_SECTION, &label).filter(|v| !v.is_empty()) else {
                    missing |= 1 << slot;
                    continue;
                };
                let key = if value == UNASSIGNED {
                    InputWord::NONE
                } else {
                    parse(value)
                };
                self.take_key(key);
                self.set(action, slot, key);
            }
            self.changed.insert(action, missing);
        }
    }

    /// `SaveToConfig` (0x00895980, `SaveKeyBindings` 0x006EA970's, from the Options screen's OK: `SaveGroupToIni`
    /// 0x005DE5B0 for the Controls tab): `ini` with each shown action's changed slots written, in table order, as
    /// `<Action>_0` and `<Action>_1` in "Key Bindings" (`WriteIniString` 0x004E1CD0, `(UNASSIGNED)` for no key; the key's
    /// text [`ini_text`]), each action's changed bits cleared after (0x00895D52). The actions given in code are passed
    /// over and keep theirs. Left: the online telemetry it sends when anything was written (0x00895A47): Paragon is
    /// offline.
    pub fn save_to_config(&mut self, ini: &str) -> String {
        let mut text = ini.to_owned();
        for action in Action::ALL.iter().copied().filter(|a| !a.flags().1) {
            let changed = self.changed.get(&action).copied().unwrap_or(0);
            for slot in 0..2 {
                if changed & (1 << slot) != 0 {
                    let label = format!("{}_{slot}", action.name());
                    let value = ini_text(self.get(action, slot));
                    let value = if value.is_empty() { UNASSIGNED.to_owned() } else { value };
                    text = write_ini_value(&text, INI_SECTION, &label, &value);
                }
            }
            self.changed.insert(action, 0);
        }
        text
    }

    /// `GroupedInputMappings::ClearKeys` (0x00893D70): each action's two slots set to none (`GroupedInputs::SetKey`, so
    /// each slot's changed bit is set).
    fn clear_keys(&mut self) {
        for action in Action::ALL {
            for slot in 0..2 {
                self.set(action, slot, InputWord::NONE);
            }
        }
    }

    /// `Input::SetDefaultKeyBindings` (0x006E9510): every key cleared (`ClearKeys`, the CALL at 0x006E9546), then
    /// [`DEFAULT_KEYS`] in order, each through `SetKey` with no report (the CALLs of 0x00894CC0 from 0x006E958B to
    /// 0x006EA8B4, so a later default takes its key from an earlier holder), then the two actions given in code
    /// (`SetPerformActionKeys`, the CALL at 0x006EA8CC).
    pub fn set_default_key_bindings(&mut self) {
        self.clear_keys();
        for (action, key, slot) in DEFAULT_KEYS {
            self.set_key(*action, *slot, *key);
        }
        self.set_perform_action_keys();
    }

    /// `SetPerformActionKeys` (0x006E2FD0, called at the defaults' end, 0x006EA8CC, and after the keymap's rows,
    /// 0x006EAC6A): the right mouse button
    /// (`PerformPrimaryAction`, no modifier) and Shift with it (`PerformSecondaryAction`) are those two actions' first keys,
    /// each taken from whatever action the keymap gave it to (the actions are registered by then, `s_actionsRegistered`).
    fn set_perform_action_keys(&mut self) {
        let button = InputWord::mouse(mouse::RIGHT);
        self.set_key(Action::PerformPrimaryAction, 0, button); // SetKey's CALL at 0x006E304D
        self.set_key(Action::PerformSecondaryAction, 0, button.with(Modifiers::SHIFT)); // the second CALL, 0x006E30A8
    }

    /// The action's key in a slot (0 the primary, 1 the secondary).
    pub fn get(&self, action: Action, slot: usize) -> InputWord {
        self.keys.get(&action).map_or(InputWord::NONE, |k| k[slot])
    }

    /// `GroupedInputMappings::SetKey` (0x00894CC0): none, with nothing changed, where the action's mappings refuse the key
    /// ([`is_key_valid`], the test at 0x00894D30); else the key taken from every action that held it (`TakeKey`, the CALL
    /// at 0x00894D3E) and set in the slot (0x00894D59), and what its report says ([`Report`]; the exe writes it only when
    /// its caller asks, 0x00894D5E).
    pub fn set_key(&mut self, action: Action, slot: usize, key: InputWord) -> Option<Report> {
        if !is_key_valid(action, key) {
            return None;
        }
        let lost_by = self.take_key(key);
        self.set(action, slot, key);
        // The report (0x00894D6C to 0x00894D92): "Key remapped" when no action lost the key or the one that did is this one.
        Some(match lost_by {
            Some(other) if other != action => Report::Cleared(other),
            _ => Report::Remapped,
        })
    }

    /// `GroupedInputs::SetKey` (0x00893A40): the slot's key set, and its changed bit (`|= 1 << slot`).
    fn set(&mut self, action: Action, slot: usize, key: InputWord) {
        self.keys.entry(action).or_default()[slot] = key;
        *self.changed.entry(action).or_default() |= 1 << slot;
    }

    /// `TakeKey` (0x00893BA0): no key takes nothing (its test of the word, answering the empty name). Else every action in
    /// table order, slot 0 then 1, that holds the key has it set to none (`GroupedInputs::SetKey`, so its changed bit is
    /// set), and the last of them is answered: the action whose name `SetKey`'s report gives (the name copied at
    /// 0x00893CF2). Left: the observers' notify (vtable +0x24 on the mappings' +0x58, 0x00893D26): the interface reads the
    /// keys as they are.
    fn take_key(&mut self, key: InputWord) -> Option<Action> {
        if key.is_none() {
            return None;
        }
        let mut lost_by = None;
        for action in Action::ALL {
            for slot in 0..2 {
                if self.get(action, slot) == key {
                    self.set(action, slot, InputWord::NONE);
                    lost_by = Some(action);
                }
            }
        }
        lost_by
    }
}

/// The talk-table string `SetKey` reports a key with when no other action lost it ("Key remapped"; pushed at 0x00894E44).
pub const KEY_REMAPPED_TEXT: u32 = 0x5EAB4;
/// The talk-table string `SetKey` reports a key with after the description of the action that lost it ("cleared"; pushed at
/// 0x00894DB5).
pub const KEY_CLEARED_TEXT: u32 = 0x5EAB5;
/// What goes between the losing action's description and [`KEY_CLEARED_TEXT`] (the literal at 0x00AF0CA4, pushed at
/// 0x00894DC7).
const REPORT_SEPARATOR: &str = " ";

/// What `SetKey`'s report (0x00894D6C) writes to `RemappingError` (+0x94, its setter at vtable +0x54).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Report {
    /// No other action held the key: [`KEY_REMAPPED_TEXT`] (0x00894E44).
    Remapped,
    /// The action that held the key, which lost it: its `Description` (+0x78), a space and [`KEY_CLEARED_TEXT`]
    /// (0x00894D98 to 0x00894E1E).
    Cleared(Action),
}

impl Report {
    /// The text: `string` is the talk table's text of a string id. An action with no description (the console's) gives
    /// an empty name.
    pub fn text(self, string: impl Fn(u32) -> String) -> String {
        match self {
            Self::Remapped => string(KEY_REMAPPED_TEXT),
            Self::Cleared(action) => {
                let description = action.description().map(&string).unwrap_or_default();
                format!("{description}{REPORT_SEPARATOR}{}", string(KEY_CLEARED_TEXT))
            }
        }
    }
}

/// A word's state bits (`InputWord::GetState` 0x00880780: `& 0xF0000`), tables.rs's [`Trigger`]s.
const STATE_MASK: u32 = 0x000F_0000;
const RELEASE_STATE: u32 = 0x0001_0000;
const PRESS_STATE: u32 = 0x0002_0000;
const DOUBLE_CLICK_STATE: u32 = 0x0003_0000;
const MOVE_STATE: u32 = 0x0004_0000;
const SCROLL_STATE: u32 = 0x0005_0000;
/// The last mouse button's code (`InputCode::IsMouseButton` 0x00880630: 0x0C to 0x13).
const LAST_MOUSE_BUTTON: u16 = 0x13;
/// The last gamepad button's code (`InputCode::IsGamepadButton` 0x00880670: 0 to 0x1F).
const LAST_GAMEPAD_BUTTON: u16 = 0x1F;

/// The trigger of a word's state bits ([`trigger_state`] back); none for a word with no state.
const fn state_trigger(state: InputWord) -> Option<Trigger> {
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
fn mapping_state(action: Action, trigger: Trigger) -> InputWord {
    let device = match action {
        Action::ZoomIn | Action::ZoomOut | Action::PerformPrimaryAction | Action::PerformSecondaryAction => {
            MOUSE_DEVICE
        }
        _ => KEYBOARD_DEVICE,
    };
    InputWord(device | trigger_state(trigger))
}

/// `InputCode::IsMouseButton` (0x00880630).
fn is_mouse_button(code: u16) -> bool {
    (mouse::LEFT..=LAST_MOUSE_BUTTON).contains(&code)
}

/// `InputCode::IsGamepadButton` (0x00880670).
fn is_gamepad_button(code: u16) -> bool {
    code <= LAST_GAMEPAD_BUTTON
}

/// `InputWord::Validated` (0x00880C40): the word itself where it is a key a binding can hold, a keyboard key, a mouse
/// button or a gamepad button (or no word); else none.
fn validated(word: InputWord) -> InputWord {
    let valid = word.is_none()
        || match word.0 & DEVICE_MASK {
            KEYBOARD_DEVICE => true,
            MOUSE_DEVICE => is_mouse_button(word.code()),
            GAMEPAD_DEVICE => is_gamepad_button(word.code()),
            _ => false,
        };
    if valid { word } else { InputWord::NONE }
}

/// `InputMapper::MergeEvent` (0x008807E0): a key put with a mapper entry's state word, the pair the mapper would key the
/// entry by; (none, none) where the key cannot drive an entry of that state.
///
/// - No key: the key and the state as given (0x008807EA).
/// - The same device: a keyboard key with any keyboard state (0x0088081E); a mouse key with a mouse state of release,
///   press or double-click if it is a button (0x00880903), a wheel code with press made the wheel's state (0x00880923);
///   with movement, if it is the movement (0x0088086B); with the wheel, the wheel's codes (0x008808A5), a button made press
///   (0x008808C3); an axis with any (0x0088093F); a gamepad key with any if it is a button (0x0088094B).
/// - A keyboard key with a mouse state (0x00880A31): release and press kept, the wheel made press, on the keyboard.
/// - A mouse key with a keyboard state (0x00880AE1): a button with release or press, on the mouse; a wheel code with press
///   made the wheel's state.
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

/// `GroupedInputs::IsKeyValid` (0x00893840): whether each of the action's mappings takes the key, its two keys' mappings
/// (+0xF0 and +0x100, the same ones for both) asked one by one. A message mapping asks the mapper
/// (`InputMapper::IsKeyValidForEntry` 0x0087B970: no key, or [`merge_event`] of the key with the entry's state is not
/// (none, none)); an input mapping asks the bindings (`Input::IsKeyValidForBinding` 0x00891100: no key, or [`validated`]
/// keeps it; the binding's own key is not looked at). The answers are ANDed from true, or, for an action whose +0x118 is
/// set (ZoomIn, ZoomOut; [`Action::flags`]), ORed from false.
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

/// DirectInput's left Windows key (dinput.h's `DIK_LWIN`).
const DIK_LWIN: u16 = 0xDB;
/// DirectInput's right Windows key (`DIK_RWIN`).
const DIK_RWIN: u16 = 0xDC;
/// DirectInput's Apps (menu) key (`DIK_APPS`).
const DIK_APPS: u16 = 0xDD;
/// The raw inputs `HandleRawInput` (0x00894ED0) passes over, their modifiers stripped first (`StripModifiers` 0x008805F0):
/// the mouse's left and right buttons (0x00894F47, 0x00894F72) and the left and right Windows keys and the Apps key
/// (0x00894F9D, 0x00894FC8, 0x00894FF3).
const REFUSED_RAW_INPUTS: [InputWord; 5] = [
    InputWord::mouse(mouse::LEFT),
    InputWord::mouse(mouse::RIGHT),
    InputWord::key(DIK_LWIN),
    InputWord::key(DIK_RWIN),
    InputWord::key(DIK_APPS),
];

/// The Controls tab's remapping (`GroupedInputMappings`): the action waiting for a key, each action's two remapping
/// flags, and the last report.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Remapping {
    /// The action being remapped (its name at +0xBC). The mapper's remapping byte (+0x5C), which has each of the frame's
    /// events sent as a raw input in place of its messages (`InputMapper::Dispatch` 0x0087D6F4), is set and cleared with
    /// it.
    waiting: Option<Action>,
    /// Each action's `RemappingPrimary` (+0x58) and `RemappingSecondary` (+0x68), which the screen shows as waiting.
    flags: HashMap<Action, [bool; 2]>,
    /// `RemappingError` (+0x94): the last remap's report, none before the first.
    pub error: Option<Report>,
}

/// A message of the Controls tab's (`Messages::RegisterText<EnableKeyRemappingMessage>` 0x0078C420 and
/// `<DisableKeyRemappingMessage>` 0x0078C5A0): `InputMappings.EnableKeyRemappingMessage <action> <slot>` from a key's
/// button (DAOLib dev/GUI.md, "The key list"), `InputMappings.DisableKeyRemappingMessage`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemapMessage {
    /// The action named (the message's +4) and the slot (+0x20).
    Enable {
        action: Action,
        slot: i32,
    },
    Disable,
}

impl RemapMessage {
    /// The message a movie's text is, none for any other. A name no action of the game's has is none: the exe's
    /// `GetAction` would answer nothing for the handler to use, which the movie's 50 names never ask.
    pub fn parse(message: &str) -> Option<Self> {
        let mut words = message.split_whitespace();
        match words.next()? {
            "InputMappings.EnableKeyRemappingMessage" => {
                let name = words.next()?;
                let action = Action::ALL.into_iter().find(|a| a.name() == name)?;
                let slot = words.next().and_then(|s| s.parse().ok()).unwrap_or(0);
                Some(Self::Enable { action, slot })
            }
            "InputMappings.DisableKeyRemappingMessage" => Some(Self::Disable),
            _ => None,
        }
    }
}

impl Remapping {
    /// Whether a key is waited for: the mapper's remapping byte (+0x5C).
    pub fn is_on(&self) -> bool {
        self.waiting.is_some()
    }

    /// The action's `RemappingPrimary` (slot 0) or `RemappingSecondary` (slot 1).
    pub fn flag(&self, action: Action, slot: usize) -> bool {
        self.flags.get(&action).is_some_and(|f| f[slot])
    }

    /// The message's handler.
    pub fn handle(&mut self, message: RemapMessage) {
        match message {
            RemapMessage::Enable { action, slot } => self.enable(action, slot),
            RemapMessage::Disable => self.disable(),
        }
    }

    /// `HandleMessage_EnableKeyRemappingMessage` (0x008947F0): the mapper's byte set, the action kept as the one waiting,
    /// and its `RemappingPrimary` set for slot 0 (0x0089483D) or its `RemappingSecondary` for 1 (0x0089486D); any other
    /// slot sets neither. An earlier action's flag is left as it was.
    pub fn enable(&mut self, action: Action, slot: i32) {
        self.waiting = Some(action);
        if let Ok(slot @ 0..=1) = usize::try_from(slot) {
            self.flags.entry(action).or_default()[slot] = true;
        }
    }

    /// `HandleMessage_DisableKeyRemappingMessage` (0x00894880): the waiting action's two flags cleared (0x008948AD,
    /// 0x008948CF), then the mapper's byte and the name.
    pub fn disable(&mut self) {
        if let Some(action) = self.waiting.take() {
            self.flags.insert(action, [false, false]);
        }
    }

    /// `HandleRawInput` (0x00894ED0): one of the frame's events while remapping, `word` its key with the modifiers held.
    /// Nothing unless an action waits (0x00894F05) and the word less its modifiers is none of [`REFUSED_RAW_INPUTS`]; else
    /// the key goes to the waiting action's slot 0 if its `RemappingPrimary` is set, else slot 1 (0x0089501B), through
    /// `SetKey` with its report (0x00895030). A key set ends the remapping (`DisableKeyRemappingMessage`, 0x00895055); a
    /// key refused leaves it waiting. True where a key was set.
    pub fn raw_input(&mut self, keys: &mut ActionKeys, word: InputWord) -> bool {
        let Some(action) = self.waiting else {
            return false;
        };
        if REFUSED_RAW_INPUTS.contains(&word.with(Modifiers::NONE)) {
            return false;
        }
        let slot = if self.flag(action, 0) { 0 } else { 1 };
        let Some(report) = keys.set_key(action, slot, word) else {
            return false;
        };
        self.error = Some(report);
        self.disable();
        true
    }
}

/// A keymap.gda row's action and slot (`ResetKeys` 0x006EA9F0, 0x006EABBD): the action is the label less its last two
/// characters, the slot 0 when those are `_0` and 1 for anything else. None for the debug teleport's name (that name
/// compared, the label less its last two characters, 0x006EAB45 to 0x006EAB8A, so `TeleportPlayer--DEBUG_0` and `_1`
/// are passed over) and for a name no action of Paragon's has (the exe adds an action of that name; none is known to
/// Paragon's code, and the stock keymap has no such row).
fn keymap_label(label: &str) -> Option<(Action, usize)> {
    let cut = label.char_indices().rev().nth(1).map_or(0, |(i, _)| i);
    let (name, suffix) = label.split_at(cut);
    if name == DEBUG_TELEPORT_LABEL {
        return None;
    }
    let slot = usize::from(suffix != "_0");
    Action::ALL.iter().find(|a| a.name() == name).map(|a| (*a, slot))
}

/// One notch of the wheel in a mouse record's data (Windows' `WHEEL_DELTA`).
pub const WHEEL_DELTA: i32 = 120;

/// The notches of one wheel record (`RawInputWin32::ReadMouse` 0x0087FF40, the record of offset 8): its data over
/// [`WHEEL_DELTA`], cut toward zero, each record by itself. A record of less than a notch makes none, and two such
/// records are not added up.
pub const fn wheel_record_notches(data: i32) -> i32 {
    data / WHEEL_DELTA
}

/// A key event: the word with the modifiers held, and its edge or motion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Event {
    pub word: InputWord,
    pub trigger: Trigger,
}

impl Event {
    /// The wheel's events of one mouse read (`RawInputWin32::ReadMouse` 0x0087FF40): one for each notch turned, up for a
    /// count above 0, down for one below. The word is made with no modifiers whatever is held (the mask stored as 0 at
    /// 0x00880178, beside the code 0x16 and the state 0x50000), where a button's word takes the held ones: a wheel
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

/// One message entry: its text, sent when its key's event comes.
#[derive(Clone, Debug, Default)]
pub struct Mapper {
    /// By the event's word with its modifiers (+0x14).
    exact: HashMap<Event, Vec<&'static str>>,
    /// By the word without them, for entries keyed whatever is held (+0x38).
    any: HashMap<Event, Vec<&'static str>>,
}

impl Mapper {
    /// The mapper as the actions' keys make it. An action's entry is filed under its key put with the entry's state
    /// (`GroupedInputs::SetKey` 0x00893A40 hands each of the slot's mapper entries the key, and
    /// `InputMapper::SetMappingValue` 0x0087D5A0 files the entry again under [`merge_event`] of the key and the entry's
    /// state, storing both): the event the key's own device makes, so a keyboard key given to a wheel's mapping sends its
    /// text on the key's press, and the wheel given to a key's mapping on a notch. A key the state cannot go with merges
    /// to none and none, an entry no event reaches.
    ///
    /// Left: the exe merges with the state the entry holds, which is the last merge's, not the registered one, so an
    /// entry once merged to none (a key its action refuses, which only `LoadFromConfig` 0x00895783 can give it, with no
    /// `IsKeyValid` asked) takes no later key until the keys are cleared. Here each build merges with the registered
    /// state; for every pair that does not merge to none the two give the same entry.
    pub fn build(keys: &ActionKeys) -> Self {
        let mut m = Self::default();
        for r in REGISTRATIONS {
            match *r {
                Registration::Message { action, trigger, text } => {
                    for slot in 0..2 {
                        let (word, state) = merge_event(keys.get(action, slot), mapping_state(action, trigger));
                        if word.is_none() {
                            continue;
                        }
                        if let Some(trigger) = state_trigger(state) {
                            m.exact.entry(Event { word, trigger }).or_default().push(text);
                        }
                    }
                }
                Registration::FixedMessage {
                    key,
                    trigger,
                    text,
                    any_modifiers,
                } => {
                    let map = if any_modifiers { &mut m.any } else { &mut m.exact };
                    let word = if any_modifiers { key.with(Modifiers::NONE) } else { key };
                    map.entry(Event { word, trigger }).or_default().push(text);
                }
                _ => {}
            }
        }
        m
    }

    /// The message texts an event sends, in the order they were registered.
    pub fn texts(&self, event: Event) -> impl Iterator<Item = &'static str> + '_ {
        let bare = Event {
            word: event.word.with(Modifiers::NONE),
            ..event
        };
        let exact = self.exact.get(&event).into_iter().flatten();
        let any = self.any.get(&bare).into_iter().flatten();
        exact.chain(any).copied()
    }

    /// `InputMapper::CollectMessages` (0x0087C950): the event's message texts in order, each kept only if the groups on
    /// let it through (`InputModes::AllowsText` 0x0088F430, the test at 0x0087CA39); a barred text is passed over and
    /// the walk goes on to the next (0x0087CA9F). The exe is handed one key's list at a time by `InputMapper::Dispatch`
    /// (0x0087D690), the word's with its modifiers (0x0087D7CF) then the word's without (0x0087D8A6): [`Mapper::texts`]
    /// gives the two in that order.
    ///
    /// Not ported: a text let through whose name the binding registry has no class for (`Messages::FromBindingText`
    /// 0x007957D0 null) ends its list's walk (0x0087CA4E). Of the mapper's names only `CursorScrollUpMessage`,
    /// `CursorScrollDownMessage` and `StopDragSelectMessage` have no class there (`Messages::RegisterFactories`
    /// 0x0078D1A0 files every other, `DragonAgeGUISystem` 0x00613B40 `InvokeCallbackMessage`), and no group's rule
    /// allows those three: only `MapInputs` lets every text through, and the exe names that group only where it makes
    /// it (0x006DE6A9), never to turn it on. So they stop at the gate and the null is not met.
    pub fn collect_messages<'a>(
        &'a self,
        event: Event,
        modes: &'a InputModes,
    ) -> impl Iterator<Item = &'static str> + 'a {
        self.texts(event).filter(|text| modes.allows_text(text))
    }

    /// `InputMapper::Dispatch` (0x0087D690), the frame's events taken whole. While a key is waited for (the mapper's
    /// remapping byte +0x5C, read once as the dispatch begins, 0x0087D6F4) each event goes out raw and ungated
    /// (`RawInputMessage`, 0x0087D9A5) to the remap ([`Remapping::raw_input`]) and none sends a message. Else each event's
    /// texts are gated ([`Self::collect_messages`]) against the groups as they stand when the dispatch begins: every
    /// event is mapped before any message is handled, so a message that changes the mode or the groups does not change
    /// what the same frame's other keys send.
    pub fn dispatch(
        &self,
        events: &[Event],
        modes: &InputModes,
        remapping: &mut Remapping,
        keys: &mut ActionKeys,
    ) -> Dispatched {
        let mut dispatched = Dispatched::default();
        if remapping.is_on() {
            for event in events {
                dispatched.remapped |= remapping.raw_input(keys, event.word);
            }
        } else {
            for event in events {
                dispatched.messages.extend(self.collect_messages(*event, modes));
            }
        }
        dispatched
    }
}

/// What a frame's key events came to ([`Mapper::dispatch`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dispatched {
    /// The message texts the gate let through, in the events' order, each event's in its lists' order.
    pub messages: Vec<&'static str>,
    /// The remap set a key on an action: the actions' keys changed, and the mapper and bindings are to be built again.
    pub remapped: bool,
}

/// One binding of a numbered input: one key, or two held together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Binding {
    first: InputWord,
    second: Option<InputWord>,
}

/// `Input::BindWithModifierVariants` (0x00892850): the words a fixed key is bound under, each appended to its input's
/// bindings (`AppendBinding` 0x00892210). Without `any_modifiers`, the key as given, its modifiers to be held exactly.
/// With it, a keyboard or mouse word once under each Shift, Ctrl and Alt combination, so it is down whatever is held;
/// an axis or numbered-input word as given (0x0089287F, 0x00892D64).
///
/// Left: the exe's order of the eight (none, Shift, Alt, Ctrl, ...) is not kept, as nothing reads a single input's
/// bindings in order past the first, the modifier-free one in both. The exe rebuilds each variant from the code alone,
/// and binds nothing for a word of no device; every any-modifier key of [`REGISTRATIONS`] is a plain keyboard or mouse
/// word, so neither is met.
pub fn bind_with_modifier_variants(key: InputWord, any_modifiers: bool) -> Vec<InputWord> {
    if any_modifiers && matches!(key.device(), Some(Device::Keyboard | Device::Mouse)) {
        Modifiers::every().map(|m| key.with(m)).collect()
    } else {
        vec![key]
    }
}

/// `Input::BindPairWithModifierVariants` (0x00892DC0): the chords two fixed keys are bound under, first and second, each
/// appended to its input's bindings (`AppendBindingPair` 0x008922A0) and down while both words are. Without
/// `any_modifiers`, the pair as given. With it and a keyboard or mouse first word, the pair once under each Shift, Ctrl
/// and Alt combination, the same on both words; with an axis or numbered-input first word, as given (0x00892DF0,
/// 0x00893763).
///
/// Left: as [`bind_with_modifier_variants`], the order of the eight (0x00892E0E: none, Shift, Alt, Ctrl, ...; the
/// first, all `AxisPair` 0x00892670 reads, is the modifier-free pair in both) and the code-only rebuild (0x00892E1E).
/// The exe also gives the second word the first's device (one maker for both, 0x00892E3B) and, with the flag, binds
/// nothing for a first word of no device (0x00892E08); both chords of [`REGISTRATIONS`] are two plain mouse buttons, so
/// none of these is met.
pub fn bind_pair_with_modifier_variants(
    first: InputWord,
    second: InputWord,
    any_modifiers: bool,
) -> Vec<(InputWord, InputWord)> {
    if any_modifiers && matches!(first.device(), Some(Device::Keyboard | Device::Mouse)) {
        Modifiers::every().map(|m| (first.with(m), second.with(m))).collect()
    } else {
        vec![(first, second)]
    }
}

/// Each numbered input's bindings.
#[derive(Clone, Debug, Default)]
pub struct Bindings(HashMap<NumberedInput, Vec<Binding>>);

/// The numbered inputs' answers for a frame ([`Bindings::read`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    /// The inputs down (`IsDown` 0x00892340).
    pub down: Vec<NumberedInput>,
    /// Each pair-bound input's `AxisPair` (0x00892670).
    pub pairs: Vec<(NumberedInput, (i32, i32))>,
}

impl Bindings {
    pub fn build(keys: &ActionKeys) -> Self {
        let mut b = Self::default();
        for r in REGISTRATIONS {
            match *r {
                Registration::Input { action, input } => {
                    for slot in 0..2 {
                        b.add(input, keys.get(action, slot), None, false);
                    }
                }
                Registration::Bind {
                    key,
                    input,
                    any_modifiers,
                } => b.add(input, key, None, any_modifiers),
                Registration::BindChord {
                    first,
                    second,
                    input,
                    any_modifiers,
                } => b.add(input, first, Some(second), any_modifiers),
                Registration::Binding { key, input } => b.add_binding(input, key),
                Registration::BindingPair { first, second, input } => b.add_binding_pair(input, first, second),
                _ => {}
            }
        }
        b
    }

    /// `Input::AddBinding` (0x008937D0): the word, exactly as given (its modifiers to be held exactly), joins the
    /// input's bindings after those it has, a single key with no second (`AppendBinding` 0x00892210,
    /// `InputBinding(int)` 0x008910A0).
    pub fn add_binding(&mut self, input: NumberedInput, key: InputWord) {
        self.add(input, key, None, false);
    }

    /// `Input::AddBindingPair` (0x008937F0): the two words, exactly as given (no modifier variants), join the input's
    /// bindings after those it has as one chord, first and second, down while both are (`AppendBindingPair`
    /// 0x008922A0, `InputBinding(int,int)` 0x008910C0); an axis pair's first binding is what `AxisPair` (0x00892670)
    /// reads.
    pub fn add_binding_pair(&mut self, input: NumberedInput, first: InputWord, second: InputWord) {
        self.add(input, first, Some(second), false);
    }

    /// Appends a key, or a chord with `second`, to the input's bindings, under every modifier mix with
    /// `any_modifiers` ([`bind_with_modifier_variants`], [`bind_pair_with_modifier_variants`]).
    fn add(&mut self, input: NumberedInput, first: InputWord, second: Option<InputWord>, any_modifiers: bool) {
        let list = self.0.entry(input).or_default();
        match second {
            None => list.extend(
                bind_with_modifier_variants(first, any_modifiers)
                    .into_iter()
                    .map(|first| Binding { first, second: None }),
            ),
            Some(second) => list.extend(
                bind_pair_with_modifier_variants(first, second, any_modifiers)
                    .into_iter()
                    .map(|(first, second)| Binding {
                        first,
                        second: Some(second),
                    }),
            ),
        }
    }

    /// The frame's numbered inputs through the groups' gate (`allows`, `AllowsInput`): `IsDown` (0x00892340) for each, any
    /// binding down and a chord's both; and `Input::AxisPair` (0x00892670) for each whose first binding has both keys, the
    /// two keys' values as ints, each key's state from `DeviceStates::GetInputState` whatever the binding's chord flag
    /// (AxisPair asks only `InputBinding::FirstKey` and `SecondKey`). An input the groups bar answers neither.
    pub fn read<P: Pressed>(&self, devices: &Devices<'_, P>, allows: impl Fn(NumberedInput) -> bool) -> Frame {
        let mut frame = Frame::default();
        for (input, list) in &self.0 {
            if !allows(*input) {
                continue;
            }
            if list.iter().any(|b| devices.binding_down(b)) {
                frame.down.push(*input);
            }
            if let Some(Binding {
                first,
                second: Some(second),
            }) = list.first()
                && !first.is_none()
                && !second.is_none()
            {
                frame
                    .pairs
                    .push((*input, (devices.value(*first), devices.value(*second))));
            }
        }
        frame
    }
}

/// A mouse button's code as the engine numbers it: the first two swapped when `SwapMouseButtons` is set (0x0087E0E0
/// compares the word's code with `0x0C + option` and `0x0D - option`; the event read swaps the same two, 0x0087FF40).
pub fn swapped_mouse_code(code: u16, swapped: bool) -> u16 {
    match (swapped, code) {
        (true, mouse::LEFT) => mouse::RIGHT,
        (true, mouse::RIGHT) => mouse::LEFT,
        _ => code,
    }
}

/// A device's answer to the state query: a bool (0x00897420) or an int (0x00897430).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Bool(bool),
    Int(i32),
}

/// What is held down now, as the devices know it.
pub trait Pressed {
    /// Whether the key of this DirectInput scancode is down.
    fn key_down(&self, scancode: u16) -> bool;
    /// Whether the mouse button the engine numbers `code` is down ([`swapped_mouse_code`] already applied).
    fn button_down(&self, code: u16) -> bool;
}

/// The devices' state this frame, as the state query reads it.
pub struct Devices<'a, P: Pressed> {
    pub pressed: &'a P,
    pub modifiers: Modifiers,
    /// The mouse's movement this frame, in whole pixels (+0x14, +0x18).
    pub motion: (i32, i32),
    /// The cursor's point as the window procedure keeps it on the device (the axes 0 and 1, +0x04, +0x08):
    /// [`held_cursor_point`].
    pub cursor: (i32, i32),
}

/// The cursor point the device holds when the window has none to give: both -1, the two words `OnWindowMessage` ORs
/// in at 0x00414F2B (the cursor held) and 0x00414FC2 (the cursor gone from the client area).
pub const NO_CURSOR_POINT: (i32, i32) = (-1, -1);

/// The cursor point `Eclipse::PlatformWin32::OnWindowMessage` (0x00414970) keeps on the raw input device (+0x04,
/// +0x08, `SetHeldCursorPoint` 0x0087DF00), which the axes answer (0x0087DE70):
///
/// - WM_MOUSEMOVE (0x200, 0x00414F10-0x00414F58): the client point, lParam's two signed words (`at`: the window's
///   cursor, which the app's window keeps from the same message), or [`NO_CURSOR_POINT`] while the cursor is `held`
///   (+0x5E, 0x00414F16). So the hold (`HoldCursor` 0x00414630, which writes the same -1s as it starts) hides the point
///   for as long as it lasts, and its release (`ReleaseCursor` 0x00414700) gives back the last client point (+0x94,
///   +0x98), where the cursor was held.
/// - WM_MOUSELEAVE (0x2A3, 0x00414FBE-0x00414FE3): [`NO_CURSOR_POINT`], until the next WM_MOUSEMOVE in the client
///   area: the app's window has no cursor (`at` none) for exactly that time.
///
/// Left: past the window's edge while the left button's capture lasts (`SetCapture`, 0x00414F82) the exe goes on
/// taking WM_MOUSEMOVE's point, negative or beyond the client's size; the app's window answers no cursor there, so the
/// point is [`NO_CURSOR_POINT`].
pub fn held_cursor_point(held: bool, at: Option<(i32, i32)>) -> (i32, i32) {
    match at {
        Some(at) if !held => at,
        _ => NO_CURSOR_POINT,
    }
}

impl<P: Pressed> Devices<'_, P> {
    /// The state query (slot 2, 0x0087E350 over the devices, 0x0087DA50): none when no device answers.
    ///
    /// - Keyboard ([`Self::is_key_down_with_modifiers`], 0x0087E080).
    /// - Mouse (0x0087E0E0): the codes 0x14 and 0x15 the movement as ints; a button code a bool, the button down and the
    ///   word's modifiers exactly the held ones.
    /// - Axes (0x0087DE70): the codes 0 and 1 the cursor's x and y as ints.
    pub fn state(&self, word: InputWord) -> Option<Answer> {
        match word.device()? {
            Device::Keyboard => self.is_key_down_with_modifiers(word),
            Device::Mouse => match word.code() {
                mouse::MOVE_X => Some(Answer::Int(self.motion.0)),
                mouse::MOVE_Y => Some(Answer::Int(self.motion.1)),
                code @ 0x0C..=0x13 => Some(Answer::Bool(
                    word.modifiers() == self.modifiers && self.pressed.button_down(code),
                )),
                _ => None,
            },
            Device::Axis => match word.code() {
                0 => Some(Answer::Int(self.cursor.0)),
                1 => Some(Answer::Int(self.cursor.1)),
                _ => None,
            },
            Device::Gamepad => None,
        }
    }

    /// `ECInput::RawInputWin32::IsKeyDownWithModifiers` (0x0087E080), a keyboard word's answer: a word with a key code
    /// whose key is up gives no answer at all (the return at 0x0087E0AD skips the write, 0x00897420), so the query stays
    /// unanswered. Else, the key down or the word a code of 0 (modifiers alone, the test at 0x0087E0A1), a bool: whether
    /// the word's modifiers (0x00880620) are exactly the ones held (`GetModifierMask` 0x0087DFA0, the compare at
    /// 0x0087E0B6).
    ///
    /// Left: `GetModifiers` masks bits 20 to 27 of the word where [`InputWord::modifiers`] reads bits 20 to 22; no
    /// word Paragon builds (the tables, the keymap's parse, [`InputWord::with`]) sets the other five, and
    /// `GetModifierMask` gives only those three. The six scancodes `GetModifierMask` tests are read by the app, which
    /// hands the modifiers held in as [`Devices::modifiers`].
    fn is_key_down_with_modifiers(&self, word: InputWord) -> Option<Answer> {
        let code = word.code();
        if code != 0 && !self.pressed.key_down(code) {
            return None;
        }
        Some(Answer::Bool(word.modifiers() == self.modifiers))
    }

    /// The answer as a bool, as `IsDown` takes it: an int or none is not down.
    fn down(&self, word: InputWord) -> bool {
        self.state(word) == Some(Answer::Bool(true))
    }

    /// The answer as an int (`FUN_00897400`: none is 0, a bool its 0 or 1).
    pub fn value(&self, word: InputWord) -> i32 {
        match self.state(word) {
            Some(Answer::Int(n)) => n,
            Some(Answer::Bool(b)) => b as i32,
            None => 0,
        }
    }

    /// `IsDown` without the gate: any binding down, a chord's both.
    fn binding_down(&self, b: &Binding) -> bool {
        !b.first.is_none() && self.down(b.first) && b.second.is_none_or(|s| self.down(s))
    }
}

/// A modifier change's events (`PollKeyboard` calls `EmitKeyReleases` 0x0087F210 and then `EmitKeyPresses`
/// 0x0087F2A0 for it; `ReadMouse` 0x0087FF40 calls 0x0087F330 and 0x0087F5E0 for the buttons): every held key's release
/// under the old modifiers is queued before any press under the new (0x0087F242: one pass over the keys pushes only
/// releases), so with two held keys the order is release, release, press, press. The keyboard's read makes it for each
/// modifier key's record, over the keys its earlier records left down ([`RawInput::poll`]). The held keys come in
/// [`emit_key_releases`]'s order, which both passes keep.
pub fn modifier_change_events(held: &[InputWord], old: Modifiers, new: Modifiers) -> Vec<Event> {
    let release = held.iter().map(|word| Event {
        word: word.with(old),
        trigger: Trigger::Release,
    });
    let press = held.iter().map(|word| Event {
        word: word.with(new),
        trigger: Trigger::Press,
    });
    release.chain(press).collect()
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
/// Left: the event's timestamp and sequence, both 0 here (the two pushes at 0x0087F242 into `Event::Event`
/// 0x00880520); [`Event`] has neither, and nothing in Paragon orders events by them. The pass is made for each modifier
/// key's record in `PollKeyboard`'s buffer (0x0087FEBA) over the key state the earlier records left ([`RawInput::poll`]).
pub fn emit_key_releases(down: impl IntoIterator<Item = u16>) -> Vec<InputWord> {
    let mut keys: Vec<u16> = down
        .into_iter()
        .filter(|code| *code < SCANCODES && !MODIFIER_SCANCODES.contains(code))
        .collect();
    keys.sort_unstable();
    keys.dedup();
    keys.into_iter().map(InputWord::key).collect()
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
    /// The keyboard's state (+0x3D..+0x13C), the scancodes down: each key's record moves it, the read's end refreshes it.
    keys: BTreeSet<u16>,
    /// The mouse buttons' state (+0x188..+0x18F), by their codes before the swap: refreshed at the read's end alone.
    buttons: BTreeSet<u16>,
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
        let down = |a: u16, b: u16| self.keys.contains(&a) || self.keys.contains(&b);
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

    /// `PollKeyboard` (0x0087FCF0): the mask taken as the state stands (`GetModifierMask` at its head); each key's record
    /// moves the state and is one event, a press or a release, under the mask. A modifier key's record (`IsModifierScancode`
    /// 0x0087DF60) moves the state and is no event of its own: every key then down is released under the mask and pressed
    /// again under the new one (`EmitKeyReleases` 0x0087F210, `EmitKeyPresses` 0x0087F2A0, whether the mask changed or
    /// not), which the records after it take.
    fn poll_keyboard(&mut self, records: &[Record], events: &mut Vec<Event>) {
        let mut mask = self.modifiers();
        for record in records {
            let Record::Key { code, down } = *record else {
                continue;
            };
            if down {
                self.keys.insert(code);
            } else {
                self.keys.remove(&code);
            }
            if MODIFIER_SCANCODES.contains(&code) {
                let new = self.modifiers();
                let held = emit_key_releases(self.keys.iter().copied());
                events.extend(modifier_change_events(&held, mask, new));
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
    /// the buttons down at the last refresh released under the old and pressed under the new (0x0087F330, 0x0087F5E0: in
    /// DirectInput's order, each swapped). Then each button's and wheel's record in turn: a button's an event under the
    /// mask, swapped, its press a double click where [`ClickTimes`] says so; a wheel's its whole notches with no
    /// modifiers ([`wheel_record_notches`], [`Event::wheel`]). The buttons' state is not moved by their records.
    fn read_mouse(&mut self, records: &[Record], swapped: bool, now_ms: u32, events: &mut Vec<Event>) {
        let modifiers = self.modifiers();
        if modifiers != self.mouse_modifiers {
            let held: Vec<InputWord> = self
                .buttons
                .iter()
                .map(|&code| InputWord::mouse(swapped_mouse_code(code, swapped)))
                .collect();
            events.extend(modifier_change_events(&held, self.mouse_modifiers, modifiers));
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

    /// `RefreshDeviceStates` (0x0087DDC0), `Poll`'s end: the keyboard's and the buttons' states read whole from the devices
    /// (`GetDeviceState`), the keys by scancode and the buttons by their codes before the swap.
    pub fn refresh_device_states(
        &mut self,
        keys: impl IntoIterator<Item = u16>,
        buttons: impl IntoIterator<Item = u16>,
    ) {
        self.keys = keys.into_iter().collect();
        self.buttons = buttons.into_iter().collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `AddAction` (0x00894530): an action just added holds no key in either slot until one is set (`GetAction`
    /// 0x00894630 adds an unknown name through it with no keys).
    #[test]
    fn add_action_0x00894530_starts_an_action_with_no_keys() {
        let keys = ActionKeys::default();
        for action in Action::ALL {
            for slot in 0..2 {
                assert_eq!(keys.get(action, slot), InputWord::NONE, "{} {slot}", action.name());
            }
        }
    }

    /// Fixture: the keys and buttons held, by scancode and by the engine's button code.
    #[derive(Default)]
    struct Held {
        keys: Vec<u16>,
        buttons: Vec<u16>,
    }

    impl Pressed for Held {
        fn key_down(&self, scancode: u16) -> bool {
            self.keys.contains(&scancode)
        }
        fn button_down(&self, code: u16) -> bool {
            self.buttons.contains(&code)
        }
    }

    fn devices(pressed: &Held, modifiers: Modifiers) -> Devices<'_, Held> {
        Devices {
            pressed,
            modifiers,
            motion: (0, 0),
            cursor: NO_CURSOR_POINT,
        }
    }

    /// Whether `input` is down for the keys and buttons held under `modifiers`.
    fn down_with(bindings: &Bindings, held: &Held, modifiers: Modifiers, input: NumberedInput) -> bool {
        bindings.read(&devices(held, modifiers), |_| true).down.contains(&input)
    }

    /// `AddBinding` 0x008937D0: `InputBinding(int)` 0x008910A0 builds the binding from the word unchanged, with no
    /// modifier variants, so the input is down by that word with its own modifiers held, and with no others.
    #[test]
    fn add_binding_0x008937d0_binds_the_word_exactly_as_given() {
        let mut bindings = Bindings::default();
        bindings.add_binding(NumberedInput::FlyCamYaw, InputWord::key(0x11).with(Modifiers::SHIFT));
        let held = Held {
            keys: vec![0x11],
            ..Held::default()
        };
        assert!(down_with(&bindings, &held, Modifiers::SHIFT, NumberedInput::FlyCamYaw));
        for m in [Modifiers::NONE, Modifiers::ALT, Modifiers::SHIFT | Modifiers::CTRL] {
            assert!(!down_with(&bindings, &held, m, NumberedInput::FlyCamYaw));
        }
        assert!(!down_with(
            &bindings,
            &Held::default(),
            Modifiers::SHIFT,
            NumberedInput::FlyCamYaw
        ));
    }

    /// `AddBinding` 0x008937D0: the binding has no second key (`InputBinding(int)` 0x008910A0 stores 0 at +4), so the
    /// one word alone makes the input down, and the input gives no axis pair (`AxisPair` 0x00892670).
    #[test]
    fn add_binding_0x008937d0_binds_a_single_key() {
        let mut bindings = Bindings::default();
        bindings.add_binding(NumberedInput::FlyCamPitch, InputWord::mouse(mouse::LEFT));
        let held = Held {
            buttons: vec![mouse::LEFT],
            ..Held::default()
        };
        let frame = bindings.read(&devices(&held, Modifiers::NONE), |_| true);
        assert_eq!(frame.down, vec![NumberedInput::FlyCamPitch]);
        assert!(frame.pairs.is_empty());
    }

    /// `AddBinding` 0x008937D0: `AppendBinding` 0x00892210 pushes onto the input's list (0x00698C30), so each word added
    /// to an input keeps making it down, and one word added to two inputs makes both down.
    #[test]
    fn add_binding_0x008937d0_appends_beside_the_inputs_other_bindings() {
        let mut bindings = Bindings::default();
        bindings.add_binding(NumberedInput::FlyCamYaw, InputWord::key(0x11));
        bindings.add_binding(NumberedInput::FlyCamYaw, InputWord::key(0x12));
        bindings.add_binding(NumberedInput::FlyCamPitch, InputWord::key(0x12));
        for key in [0x11, 0x12] {
            let held = Held {
                keys: vec![key],
                ..Held::default()
            };
            assert!(down_with(&bindings, &held, Modifiers::NONE, NumberedInput::FlyCamYaw));
        }
        let held = Held {
            keys: vec![0x12],
            ..Held::default()
        };
        assert!(down_with(&bindings, &held, Modifiers::NONE, NumberedInput::FlyCamPitch));
    }

    /// `AddBindingPair` 0x008937F0: `InputBinding(int,int)` 0x008910C0 stores both words unchanged, with no modifier
    /// variants, so the chord is down with the words' own modifiers held, and with no others.
    #[test]
    fn add_binding_pair_0x008937f0_binds_the_words_exactly_as_given() {
        let mut bindings = Bindings::default();
        bindings.add_binding_pair(
            NumberedInput::FlyCamYaw,
            InputWord::key(0x11).with(Modifiers::CTRL),
            InputWord::key(0x12).with(Modifiers::CTRL),
        );
        let held = Held {
            keys: vec![0x11, 0x12],
            ..Held::default()
        };
        assert!(down_with(&bindings, &held, Modifiers::CTRL, NumberedInput::FlyCamYaw));
        for m in [Modifiers::NONE, Modifiers::SHIFT, Modifiers::CTRL | Modifiers::ALT] {
            assert!(!down_with(&bindings, &held, m, NumberedInput::FlyCamYaw), "{m:?}");
        }
    }

    /// `AddBindingPair` 0x008937F0: the binding is a chord (the second word at +4, byte +9 set, 0x008910C0), so the
    /// input is down while both words are and not by either alone.
    #[test]
    fn add_binding_pair_0x008937f0_is_down_only_while_both_words_are() {
        let mut bindings = Bindings::default();
        bindings.add_binding_pair(
            NumberedInput::FlyCamPitch,
            InputWord::mouse(mouse::LEFT),
            InputWord::mouse(mouse::RIGHT),
        );
        for (buttons, want) in [
            (vec![mouse::LEFT, mouse::RIGHT], true),
            (vec![mouse::LEFT], false),
            (vec![mouse::RIGHT], false),
            (vec![], false),
        ] {
            let held = Held {
                buttons: buttons.clone(),
                ..Held::default()
            };
            assert_eq!(
                down_with(&bindings, &held, Modifiers::NONE, NumberedInput::FlyCamPitch),
                want,
                "{buttons:?}"
            );
        }
    }

    /// `AddBindingPair` 0x008937F0: `AppendBindingPair` 0x008922A0 pushes onto the input's list (0x00698C30), so the
    /// input's earlier bindings still make it down, and the chord added after them does too.
    #[test]
    fn add_binding_pair_0x008937f0_appends_beside_the_inputs_other_bindings() {
        let mut bindings = Bindings::default();
        bindings.add_binding(NumberedInput::FlyCamYaw, InputWord::key(0x11));
        bindings.add_binding_pair(
            NumberedInput::FlyCamYaw,
            InputWord::mouse(mouse::LEFT),
            InputWord::mouse(mouse::RIGHT),
        );
        let key = Held {
            keys: vec![0x11],
            ..Held::default()
        };
        let chord = Held {
            buttons: vec![mouse::LEFT, mouse::RIGHT],
            ..Held::default()
        };
        assert!(down_with(&bindings, &key, Modifiers::NONE, NumberedInput::FlyCamYaw));
        assert!(down_with(&bindings, &chord, Modifiers::NONE, NumberedInput::FlyCamYaw));
    }

    /// `AddBindingPair` 0x008937F0 then `AxisPair` 0x00892670: as the input's first binding, the pair answers the two
    /// words' values, first then second; added after a single key, the input has no pair.
    #[test]
    fn add_binding_pair_0x008937f0_first_binding_is_the_axis_pair() {
        let mut bindings = Bindings::default();
        bindings.add_binding_pair(
            NumberedInput::FlyCamYaw,
            InputWord::mouse(mouse::MOVE_X),
            InputWord::mouse(mouse::MOVE_Y),
        );
        bindings.add_binding(NumberedInput::FlyCamPitch, InputWord::key(0x11));
        bindings.add_binding_pair(
            NumberedInput::FlyCamPitch,
            InputWord::mouse(mouse::MOVE_X),
            InputWord::mouse(mouse::MOVE_Y),
        );
        let held = Held::default();
        let devices = Devices {
            motion: (3, -2),
            ..devices(&held, Modifiers::NONE)
        };
        let frame = bindings.read(&devices, |_| true);
        assert_eq!(frame.pairs, vec![(NumberedInput::FlyCamYaw, (3, -2))]);
    }

    /// `RegisterActions` 0x006E30D0 adds the pair 0x30000000, 0x30000001 to `CursorPosition` (0x2B) through
    /// `AddBindingPair` 0x008937F0, so the built bindings answer the cursor as that input's axis pair.
    #[test]
    fn add_binding_pair_0x008937f0_gives_the_cursor_position_its_pair() {
        let bindings = Bindings::build(&ActionKeys::default());
        let held = Held::default();
        let devices = Devices {
            cursor: (12, 34),
            ..devices(&held, Modifiers::NONE)
        };
        let frame = bindings.read(&devices, |_| true);
        assert!(
            frame.pairs.contains(&(NumberedInput::CursorPosition, (12, 34))),
            "{:?}",
            frame.pairs
        );
    }

    /// `QueryMouseState` 0x0087E0E0: the code 0x14 answers the frame's x movement as an int (+0x14, 0x0087E110,
    /// `FUN_00897430`), whatever modifiers are held or on the word.
    #[test]
    fn query_mouse_state_answers_move_x_with_the_x_movement() {
        let held = Held::default();
        for modifiers in [Modifiers::NONE, Modifiers::ALT, Modifiers::SHIFT | Modifiers::CTRL] {
            let moving = Devices {
                motion: (3, -2),
                ..devices(&held, modifiers)
            };
            assert_eq!(moving.state(InputWord::mouse(mouse::MOVE_X)), Some(Answer::Int(3)));
            assert_eq!(
                moving.state(InputWord::mouse(mouse::MOVE_X).with(Modifiers::CTRL)),
                Some(Answer::Int(3))
            );
            assert_eq!(moving.value(InputWord::mouse(mouse::MOVE_X)), 3);
        }
    }

    /// `QueryMouseState` 0x0087E0E0: the code 0x15 answers the frame's y movement as an int (+0x18, 0x0087E122,
    /// `FUN_00897430`), whatever modifiers are held or on the word.
    #[test]
    fn query_mouse_state_answers_move_y_with_the_y_movement() {
        let held = Held::default();
        for modifiers in [Modifiers::NONE, Modifiers::ALT, Modifiers::SHIFT | Modifiers::CTRL] {
            let moving = Devices {
                motion: (3, -2),
                ..devices(&held, modifiers)
            };
            assert_eq!(moving.state(InputWord::mouse(mouse::MOVE_Y)), Some(Answer::Int(-2)));
            assert_eq!(
                moving.state(InputWord::mouse(mouse::MOVE_Y).with(Modifiers::SHIFT)),
                Some(Answer::Int(-2))
            );
            assert_eq!(moving.value(InputWord::mouse(mouse::MOVE_Y)), -2);
        }
    }

    /// `QueryMouseState` 0x0087E0E0: each button code 0x0C to 0x13 answers a bool (`FUN_00897420`): true with its
    /// button down (bytes +0x188 to +0x18F) and the word's modifiers the held ones; an up button false, not none.
    #[test]
    fn query_mouse_state_answers_each_button_down_under_the_held_modifiers() {
        for code in 0x0C..=0x13u16 {
            let held = Held {
                buttons: vec![code],
                ..Held::default()
            };
            let word = InputWord::mouse(code);
            assert_eq!(
                devices(&held, Modifiers::NONE).state(word),
                Some(Answer::Bool(true)),
                "{code:#x}"
            );
            let shift_ctrl = Modifiers::SHIFT | Modifiers::CTRL;
            assert_eq!(
                devices(&held, shift_ctrl).state(word.with(shift_ctrl)),
                Some(Answer::Bool(true)),
                "{code:#x} under Shift+Ctrl"
            );
            let none = Held::default();
            assert_eq!(
                devices(&none, Modifiers::NONE).state(word),
                Some(Answer::Bool(false)),
                "{code:#x} up"
            );
            assert_eq!(devices(&none, Modifiers::NONE).value(word), 0);
        }
        // Only the asked button counts: another one down leaves it false.
        let held = Held {
            buttons: vec![mouse::MIDDLE],
            ..Held::default()
        };
        assert_eq!(
            devices(&held, Modifiers::NONE).state(InputWord::mouse(mouse::LEFT)),
            Some(Answer::Bool(false))
        );
    }

    /// `QueryMouseState` 0x0087E0E0: a button down under other modifiers than the word's (more, fewer or different)
    /// answers false (the compares at 0x0087E165, 0x0087E1B1 and on).
    #[test]
    fn query_mouse_state_answers_false_for_a_button_down_under_other_modifiers() {
        let held = Held {
            buttons: vec![mouse::LEFT],
            ..Held::default()
        };
        let left = InputWord::mouse(mouse::LEFT);
        let shift_left = left.with(Modifiers::SHIFT);
        assert_eq!(
            devices(&held, Modifiers::SHIFT).state(left),
            Some(Answer::Bool(false)),
            "more held"
        );
        assert_eq!(
            devices(&held, Modifiers::NONE).state(shift_left),
            Some(Answer::Bool(false)),
            "fewer held"
        );
        assert_eq!(
            devices(&held, Modifiers::CTRL).state(shift_left),
            Some(Answer::Bool(false)),
            "others held"
        );
        assert_eq!(
            devices(&held, Modifiers::SHIFT | Modifiers::ALT).state(shift_left),
            Some(Answer::Bool(false)),
            "a superset held"
        );
    }

    /// `QueryMouseState` 0x0087E0E0: a mouse code past the buttons and the movement, the wheel's among them, gets no
    /// answer (the fall-through to 0x0087E2EE writes nothing), so it reads 0 and is not down.
    #[test]
    fn query_mouse_state_leaves_other_codes_unanswered() {
        let held = Held {
            buttons: (0..=0x20).collect(),
            ..Held::default()
        };
        let devices = Devices {
            motion: (3, -2),
            ..devices(&held, Modifiers::NONE)
        };
        for code in [0x00, 0x0B, mouse::WHEEL_UP, mouse::WHEEL_DOWN, 0x18] {
            let word = InputWord::mouse(code);
            assert_eq!(devices.state(word), None, "{code:#x}");
            assert_eq!(devices.value(word), 0, "{code:#x}");
        }
    }

    /// `IsKeyDownWithModifiers` 0x0087E080: a key with a code that is up gives no answer at all (the return at
    /// 0x0087E0AD skips the bool's write), whatever the modifiers; as an int it reads 0 and it is not down.
    #[test]
    fn is_key_down_with_modifiers_0x0087e080_leaves_an_up_key_unanswered() {
        let held = Held::default();
        let j = InputWord::key(J);
        assert_eq!(devices(&held, Modifiers::NONE).state(j), None);
        assert_eq!(devices(&held, Modifiers::SHIFT).state(j.with(Modifiers::SHIFT)), None);
        assert_eq!(devices(&held, Modifiers::NONE).value(j), 0);
    }

    /// `IsKeyDownWithModifiers` 0x0087E080: a key down answers true when the word's modifiers are exactly the held ones
    /// (the compare at 0x0087E0B6).
    #[test]
    fn is_key_down_with_modifiers_0x0087e080_answers_true_for_a_down_key_under_its_modifiers() {
        let held = Held {
            keys: vec![J],
            ..Held::default()
        };
        let j = InputWord::key(J);
        assert_eq!(devices(&held, Modifiers::NONE).state(j), Some(Answer::Bool(true)));
        let ctrl_alt = Modifiers::CTRL | Modifiers::ALT;
        assert_eq!(
            devices(&held, ctrl_alt).state(j.with(ctrl_alt)),
            Some(Answer::Bool(true))
        );
        assert_eq!(devices(&held, Modifiers::NONE).value(j), 1);
    }

    /// `IsKeyDownWithModifiers` 0x0087E080: a key down under other modifiers than the word's (more, fewer or different)
    /// answers false, not none: the bool is written whatever the compare gives (0x0087E0C8).
    #[test]
    fn is_key_down_with_modifiers_0x0087e080_answers_false_for_a_down_key_under_other_modifiers() {
        let held = Held {
            keys: vec![J],
            ..Held::default()
        };
        let j = InputWord::key(J);
        let shift_j = j.with(Modifiers::SHIFT);
        assert_eq!(
            devices(&held, Modifiers::SHIFT).state(j),
            Some(Answer::Bool(false)),
            "more held"
        );
        assert_eq!(
            devices(&held, Modifiers::NONE).state(shift_j),
            Some(Answer::Bool(false)),
            "fewer held"
        );
        assert_eq!(
            devices(&held, Modifiers::CTRL).state(shift_j),
            Some(Answer::Bool(false)),
            "others held"
        );
        assert_eq!(
            devices(&held, Modifiers::SHIFT | Modifiers::CTRL).state(shift_j),
            Some(Answer::Bool(false)),
            "a superset held"
        );
    }

    /// `IsKeyDownWithModifiers` 0x0087E080: a word of code 0, modifiers alone, skips the key test (0x0087E0A1) and answers
    /// whether exactly those modifiers are held; with none, true when none are held.
    #[test]
    fn is_key_down_with_modifiers_0x0087e080_answers_a_modifiers_word_by_the_held_ones() {
        let held = Held::default();
        let shift = InputWord::key(0).with(Modifiers::SHIFT);
        assert_eq!(devices(&held, Modifiers::SHIFT).state(shift), Some(Answer::Bool(true)));
        assert_eq!(devices(&held, Modifiers::NONE).state(shift), Some(Answer::Bool(false)));
        assert_eq!(
            devices(&held, Modifiers::SHIFT | Modifiers::ALT).state(shift),
            Some(Answer::Bool(false))
        );
        let bare = InputWord::key(0);
        assert_eq!(devices(&held, Modifiers::NONE).state(bare), Some(Answer::Bool(true)));
        assert_eq!(devices(&held, Modifiers::CTRL).state(bare), Some(Answer::Bool(false)));
    }

    /// `QueryMouseState` 0x0087E0E0 #2: `SwapMouseButtons` swaps the codes 0x0C and 0x0D, and no other.
    #[test]
    fn query_mouse_state_swaps_the_first_two_buttons_under_the_option() {
        assert_eq!(swapped_mouse_code(mouse::LEFT, false), mouse::LEFT);
        assert_eq!(swapped_mouse_code(mouse::RIGHT, false), mouse::RIGHT);
        assert_eq!(swapped_mouse_code(mouse::LEFT, true), mouse::RIGHT);
        assert_eq!(swapped_mouse_code(mouse::RIGHT, true), mouse::LEFT);
        for code in 0x0E..=0x13u16 {
            assert_eq!(swapped_mouse_code(code, true), code);
        }
    }

    /// `GetInputState` 0x0087E350: a keyboard word (0x1 nibble) goes to `IsKeyDownWithModifiers` 0x0087E080 with its
    /// modifiers and code whole: a down key a bool, an up key with a code no answer.
    #[test]
    fn get_input_state_sends_a_keyboard_word_to_the_key_query() {
        let held = Held {
            keys: vec![J],
            ..Held::default()
        };
        let shift_j = InputWord::key(J).with(Modifiers::SHIFT);
        assert_eq!(
            devices(&held, Modifiers::SHIFT).state(shift_j),
            Some(Answer::Bool(true))
        );
        assert_eq!(
            devices(&held, Modifiers::NONE).state(shift_j),
            Some(Answer::Bool(false))
        );
        assert_eq!(devices(&Held::default(), Modifiers::SHIFT).state(shift_j), None);
    }

    /// `GetInputState` 0x0087E350: a mouse word (0x2 nibble) goes to `QueryMouseState` 0x0087E0E0: the movement ints,
    /// a button a bool.
    #[test]
    fn get_input_state_sends_a_mouse_word_to_the_mouse_query() {
        let held = Held {
            buttons: vec![mouse::RIGHT],
            ..Held::default()
        };
        let devices = Devices {
            motion: (7, 9),
            ..devices(&held, Modifiers::NONE)
        };
        assert_eq!(devices.state(InputWord::mouse(mouse::MOVE_X)), Some(Answer::Int(7)));
        assert_eq!(devices.state(InputWord::mouse(mouse::MOVE_Y)), Some(Answer::Int(9)));
        assert_eq!(devices.state(InputWord::mouse(mouse::RIGHT)), Some(Answer::Bool(true)));
        assert_eq!(devices.state(InputWord::mouse(mouse::LEFT)), Some(Answer::Bool(false)));
    }

    /// `GetInputState` 0x0087E350: an axis word (0x3 nibble) goes to `QueryAxisState` 0x0087DE70: the codes 0 and 1
    /// the cursor's x and y.
    #[test]
    fn get_input_state_sends_an_axis_word_to_the_axis_query() {
        let held = Held::default();
        let devices = Devices {
            cursor: (12, 34),
            ..devices(&held, Modifiers::NONE)
        };
        assert_eq!(devices.state(InputWord(0x3000_0000)), Some(Answer::Int(12)));
        assert_eq!(devices.state(InputWord(0x3000_0001)), Some(Answer::Int(34)));
    }

    /// `GetInputState` 0x0087E350: any other nibble, a numbered input's (0x4), the empty word's or one no device has,
    /// returns unanswered (0x0087E38B): it reads 0.
    #[test]
    fn get_input_state_leaves_a_word_of_no_device_unanswered() {
        let held = Held {
            keys: vec![0, 1, J],
            buttons: (0..=0x20).collect(),
        };
        let devices = Devices {
            motion: (7, 9),
            cursor: (12, 34),
            ..devices(&held, Modifiers::NONE)
        };
        for word in [
            InputWord::NONE,
            InputWord(0x4000_0000),
            InputWord(0x4000_0001),
            InputWord(0x5000_0000),
            InputWord(0xF000_0001),
            InputWord(0x0000_0001),
        ] {
            assert_eq!(devices.state(word), None, "{:#x}", word.0);
            assert_eq!(devices.value(word), 0, "{:#x}", word.0);
        }
    }

    /// `GetInputState` 0x0087E350: only the top nibble picks the device (0x0087E356), so code 0 is the modifiers alone
    /// to the keyboard, the cursor's x to the axes and nothing to the mouse.
    #[test]
    fn get_input_state_picks_the_device_by_the_top_nibble_alone() {
        let held = Held::default();
        let devices = Devices {
            motion: (7, 9),
            cursor: (12, 34),
            ..devices(&held, Modifiers::NONE)
        };
        assert_eq!(devices.state(InputWord(0x1000_0000)), Some(Answer::Bool(true)));
        assert_eq!(devices.state(InputWord(0x2000_0000)), None);
        assert_eq!(devices.state(InputWord(0x3000_0000)), Some(Answer::Int(12)));
        // Code 0x14 is the x movement to the mouse alone.
        assert_eq!(devices.state(InputWord(0x2000_0014)), Some(Answer::Int(7)));
        assert_eq!(devices.state(InputWord(0x3000_0014)), None);
    }

    /// `Input::AxisPair` 0x00892670: the first binding's two keys as ints.
    #[test]
    fn input_axis_pair_answers_the_first_bindings_two_keys() {
        let held = Held::default();
        let devices = Devices {
            cursor: (640, 360),
            ..devices(&held, Modifiers::NONE)
        };
        let (x, y) = (InputWord(0x3000_0000), InputWord(0x3000_0001));
        assert_eq!((devices.value(x), devices.value(y)), (640, 360));
        // No device answers an axis code past the cursor's two: 0.
        assert_eq!(devices.value(InputWord(0x3000_0002)), 0);
    }

    /// `OnWindowMessage` 0x00414970, WM_MOUSEMOVE with the cursor not held (0x00414F3D-0x00414F58): the device takes the
    /// client point, lParam's two signed words.
    #[test]
    fn a_mouse_move_gives_the_device_the_client_point() {
        assert_eq!(held_cursor_point(false, Some((640, 360))), (640, 360));
        assert_eq!(held_cursor_point(false, Some((0, 0))), (0, 0));
    }

    /// `OnWindowMessage` 0x00414970, WM_MOUSEMOVE with the cursor held (+0x5E, 0x00414F16-0x00414F3A): the device takes
    /// -1 on both, whatever the client point.
    #[test]
    fn a_mouse_move_while_the_cursor_is_held_gives_the_device_minus_one() {
        assert_eq!(held_cursor_point(true, Some((640, 360))), NO_CURSOR_POINT);
        assert_eq!(NO_CURSOR_POINT, (-1, -1));
        // The hold over, the point is the client's again (`ReleaseCursor` 0x00414700 gives back +0x94, +0x98).
        assert_eq!(held_cursor_point(false, Some((640, 360))), (640, 360));
    }

    /// `OnWindowMessage` 0x00414970, WM_MOUSELEAVE (0x00414FBE-0x00414FE3): the device takes -1 on both, held or not.
    #[test]
    fn the_cursor_leaving_the_client_area_gives_the_device_minus_one() {
        assert_eq!(held_cursor_point(false, None), NO_CURSOR_POINT);
        assert_eq!(held_cursor_point(true, None), NO_CURSOR_POINT);
    }

    /// The point `OnWindowMessage` writes (0x00414F58, 0x00414FE3) is what the axes answer (`QueryAxisState`
    /// 0x0087DE70), always an int: -1 on both with the cursor held or gone, not 0.
    #[test]
    fn the_cursor_axes_answer_minus_one_for_a_held_or_absent_cursor() {
        let held = Held::default();
        let (x, y) = (InputWord(0x3000_0000), InputWord(0x3000_0001));
        for (cursor_held, at) in [(true, Some((640, 360))), (false, None)] {
            let devices = Devices {
                cursor: held_cursor_point(cursor_held, at),
                ..devices(&held, Modifiers::NONE)
            };
            assert_eq!(devices.state(x), Some(Answer::Int(-1)));
            assert_eq!(devices.state(y), Some(Answer::Int(-1)));
            assert_eq!((devices.value(x), devices.value(y)), (-1, -1));
        }
    }

    /// `Input::DeviceStates::GetRawInputDevice` 0x004145A0: every caller gets the one raw input device (its slot in the
    /// list, 0x004145E1), so the client point `OnWindowMessage` writes to it is the point the axes answer.
    #[test]
    fn get_raw_input_device_the_point_the_window_writes_is_the_one_the_axes_answer() {
        let held = Held::default();
        let (x, y) = (InputWord(0x3000_0000), InputWord(0x3000_0001));
        let devices = Devices {
            cursor: held_cursor_point(false, Some((12, 34))),
            ..devices(&held, Modifiers::NONE)
        };
        assert_eq!(devices.state(x), Some(Answer::Int(12)));
        assert_eq!(devices.state(y), Some(Answer::Int(34)));
    }

    #[test]
    fn a_taken_key_leaves_its_old_action() {
        let mut keys = ActionKeys::default();
        let f1 = InputWord::key(0x3B);
        keys.set(Action::SelectPartyMember1, 0, f1);
        keys.take_key(f1);
        keys.set(Action::ToggleJournal, 0, f1);
        assert_eq!(keys.get(Action::SelectPartyMember1, 0), InputWord::NONE);
        assert_eq!(keys.get(Action::ToggleJournal, 0), f1);
    }

    #[test]
    fn a_default_key_is_taken_from_the_action_that_held_it() {
        let mut keys = ActionKeys::default();
        let f1 = InputWord::key(0x3B);
        keys.set_key(Action::SelectPartyMember1, 0, f1);
        keys.set_key(Action::ToggleJournal, 0, f1);
        assert_eq!(keys.get(Action::SelectPartyMember1, 0), InputWord::NONE);
        assert_eq!(keys.get(Action::ToggleJournal, 0), f1);
    }

    /// `ResetKeys` 0x006EA9F0 clears every key (0x006EAA36) and sets the defaults (0x006EAA3B): with no keymap rows each
    /// slot holds its default, and a key set before is gone.
    #[test]
    fn reset_keys_0x006ea9f0_starts_from_the_defaults() {
        let mut keys = ActionKeys::default();
        keys.set_key(Action::ToggleJournal, 1, InputWord::key(0x2C));
        keys.reset(Vec::new());
        let mut defaults = ActionKeys::default();
        defaults.set_default_key_bindings();
        for action in Action::ALL {
            for slot in 0..2 {
                assert_eq!(keys.get(action, slot), defaults.get(action, slot), "{action:?} {slot}");
            }
        }
        assert_eq!(keys.get(Action::ToggleJournal, 1), InputWord::NONE);
    }

    /// `ResetKeys` 0x006EA9F0: a row's action is its label less the last two characters (0x006EABC4), its key the row's
    /// text as `Parse` 0x008823C0 reads it (0x006EABF5), modifiers and all.
    #[test]
    fn reset_keys_0x006ea9f0_reads_the_action_from_the_label_and_the_key_from_the_text() {
        let mut keys = ActionKeys::default();
        keys.reset(vec![
            ("ToggleMap_0".to_owned(), "Keyboard::Button_F9".to_owned()),
            keymap_row("ToggleJournal_0", InputWord::key(0x57).with(Modifiers::SHIFT)),
        ]);
        let f9 = parse("Keyboard::Button_F9");
        assert!(!f9.is_none(), "the fixture's text names a key");
        assert_eq!(keys.get(Action::ToggleMap, 0), f9);
        assert_eq!(
            keys.get(Action::ToggleJournal, 0),
            InputWord::key(0x57).with(Modifiers::SHIFT)
        );
    }

    /// `ResetKeys` 0x006EA9F0: a row's slot is 0 for a `_0` suffix and 1 for any other (0x006EABDC, 0x006EABE1).
    #[test]
    fn reset_keys_0x006ea9f0_takes_slot_0_for_a_0_suffix_and_slot_1_for_any_other() {
        let f9 = InputWord::key(0x43);
        let f10 = InputWord::key(0x44);
        let f11 = InputWord::key(0x57);
        let mut keys = ActionKeys::default();
        keys.reset(vec![
            keymap_row("ToggleMap_0", f9),
            keymap_row("ToggleMap_1", f10),
            keymap_row("ToggleJournal_x", f11),
        ]);
        assert_eq!(keys.get(Action::ToggleMap, 0), f9);
        assert_eq!(keys.get(Action::ToggleMap, 1), f10);
        assert_eq!(keys.get(Action::ToggleJournal, 1), f11);
        assert_eq!(
            keys.get(Action::ToggleJournal, 0),
            InputWord::key(J),
            "slot 0 keeps its default"
        );
    }

    /// `ResetKeys` 0x006EA9F0 sets the rows in table order through `SetKey` 0x00894CC0 with no report (0x006EABCB,
    /// 0x006EAC00): a row's key is taken from the default's holder and from an earlier row's, and a key the action's
    /// mappings refuse (`IsKeyValid` 0x00893840) leaves the slot as it was.
    #[test]
    fn reset_keys_0x006ea9f0_sets_the_rows_in_order_through_set_key() {
        let f9 = InputWord::key(0x43);
        let movement = InputWord::mouse(mouse::MOVE_X);
        assert!(
            !parse(&ini_text(movement)).is_none(),
            "the fixture's movement has a name"
        );
        let mut keys = ActionKeys::default();
        keys.reset(vec![
            keymap_row("ToggleMap_0", InputWord::key(J)),
            keymap_row("ToggleMap_1", f9),
            keymap_row("ToggleJournal_1", f9),
            keymap_row("ToggleJournal_0", movement),
        ]);
        assert_eq!(keys.get(Action::ToggleMap, 0), InputWord::key(J));
        assert_eq!(
            keys.get(Action::ToggleJournal, 0),
            InputWord::NONE,
            "its default went to the map's row, and the movement is refused"
        );
        assert_eq!(
            keys.get(Action::ToggleMap, 1),
            InputWord::NONE,
            "taken by the later row"
        );
        assert_eq!(keys.get(Action::ToggleJournal, 1), f9);
        let mut refused = ActionKeys::default();
        refused.reset(vec![keymap_row("ToggleJournal_0", movement)]);
        assert_eq!(
            refused.get(Action::ToggleJournal, 0),
            InputWord::key(J),
            "a refused key leaves the default"
        );
    }

    /// `ResetKeys` 0x006EA9F0 passes over a row whose name, the label less its last two characters, is
    /// `TeleportPlayer--DEBUG` (0x006EAB70): its key is not taken from the action holding it.
    #[test]
    fn reset_keys_0x006ea9f0_passes_over_the_debug_teleport_rows() {
        let mut keys = ActionKeys::default();
        keys.reset(vec![
            keymap_row(&format!("{DEBUG_TELEPORT_LABEL}_0"), InputWord::key(J)),
            keymap_row(&format!("{DEBUG_TELEPORT_LABEL}_1"), InputWord::key(F1)),
        ]);
        assert_eq!(keys.get(Action::ToggleJournal, 0), InputWord::key(J));
        assert_eq!(keys.get(Action::SelectPartyMember1, 0), InputWord::key(F1));
    }

    /// `ResetKeys` 0x006EA9F0: a row whose text names no key sets no key in its slot (`Parse` gives none, which `SetKey`
    /// 0x00894CC0 takes), clearing the default there.
    #[test]
    fn reset_keys_0x006ea9f0_clears_a_slot_for_a_row_with_no_key() {
        let mut keys = ActionKeys::default();
        keys.reset(vec![("ToggleJournal_0".to_owned(), String::new())]);
        assert_eq!(keys.get(Action::ToggleJournal, 0), InputWord::NONE);
        assert_eq!(
            keys.get(Action::ToggleMap, 0),
            InputWord::key(0x32),
            "the other defaults stay"
        );
    }

    /// `ResetKeys` 0x006EA9F0 runs `SetPerformActionKeys` after the rows (0x006EAC6A): a row giving right-click or
    /// Shift+right-click to another action loses it to the perform actions.
    #[test]
    fn reset_keys_0x006ea9f0_gives_the_perform_keys_back_after_the_rows() {
        let right = InputWord::mouse(mouse::RIGHT);
        let mut keys = ActionKeys::default();
        keys.reset(vec![
            keymap_row("ToggleJournal_1", right),
            keymap_row("ToggleMap_1", right.with(Modifiers::SHIFT)),
        ]);
        assert_eq!(keys.get(Action::ToggleJournal, 1), InputWord::NONE);
        assert_eq!(keys.get(Action::ToggleMap, 1), InputWord::NONE);
        assert_eq!(keys.get(Action::PerformPrimaryAction, 0), right);
        assert_eq!(
            keys.get(Action::PerformSecondaryAction, 0),
            right.with(Modifiers::SHIFT)
        );
    }

    /// Fixture: one keymap.gda row, its label and its key's text as the table writes it.
    fn keymap_row(label: &str, key: InputWord) -> (String, String) {
        (label.to_owned(), ini_text(key))
    }

    /// `Input::SetPerformActionKeys` 0x006E2FD0, run last by `ResetKeys`: `PerformPrimaryAction`'s first key is the right
    /// mouse button with no modifier (`MakeMouse` 0x00880590 of 0xD and 0: 0x2000000D; `SetKey` at 0x006E304D, slot 0).
    #[test]
    fn set_perform_action_keys_0x006e2fd0_gives_the_primary_action_the_right_button() {
        let mut keys = ActionKeys::default();
        keys.reset(Vec::new());
        assert_eq!(
            keys.get(Action::PerformPrimaryAction, 0),
            InputWord::mouse(mouse::RIGHT)
        );
        assert_eq!(keys.get(Action::PerformPrimaryAction, 0), InputWord(0x2000_000D));
    }

    /// `Input::SetPerformActionKeys` 0x006E2FD0: `PerformSecondaryAction`'s first key is Shift with the right mouse button
    /// (`MakeMouse` of 0xD and 0x100000: 0x2010000D; `SetKey` at 0x006E30A8, slot 0).
    #[test]
    fn set_perform_action_keys_0x006e2fd0_gives_the_secondary_action_shift_and_the_right_button() {
        let mut keys = ActionKeys::default();
        keys.reset(Vec::new());
        assert_eq!(
            keys.get(Action::PerformSecondaryAction, 0),
            InputWord::mouse(mouse::RIGHT).with(Modifiers::SHIFT)
        );
        assert_eq!(keys.get(Action::PerformSecondaryAction, 0), InputWord(0x2010_000D));
    }

    /// `Input::SetPerformActionKeys` 0x006E2FD0 after the keymap's rows (0x006EAC6A): each key is taken from whatever slot
    /// the keymap gave it to (`SetKey`'s `TakeKey`, 0x00894D3E), even the other perform action's.
    #[test]
    fn set_perform_action_keys_0x006e2fd0_takes_its_keys_from_the_keymaps_slots() {
        let right = InputWord::mouse(mouse::RIGHT);
        let shift_right = right.with(Modifiers::SHIFT);
        let mut keys = ActionKeys::default();
        keys.reset(vec![
            keymap_row("PerformSecondaryAction_1", right),
            keymap_row("PerformPrimaryAction_1", shift_right),
        ]);
        assert_eq!(keys.get(Action::PerformSecondaryAction, 1), InputWord::NONE);
        assert_eq!(keys.get(Action::PerformPrimaryAction, 1), InputWord::NONE);
        assert_eq!(keys.get(Action::PerformPrimaryAction, 0), right);
        assert_eq!(keys.get(Action::PerformSecondaryAction, 0), shift_right);
        // Each held once: no other action keeps a copy.
        for action in Action::ALL {
            for slot in 0..2 {
                let key = keys.get(action, slot);
                if key == right {
                    assert_eq!((action, slot), (Action::PerformPrimaryAction, 0));
                }
                if key == shift_right {
                    assert_eq!((action, slot), (Action::PerformSecondaryAction, 0));
                }
            }
        }
    }

    /// `Input::SetPerformActionKeys` 0x006E2FD0 sets only slot 0 (the `PUSH 0` at 0x006E3028 and 0x006E3083): a second
    /// key the keymap gave either perform action stays.
    #[test]
    fn set_perform_action_keys_0x006e2fd0_leaves_the_second_slots() {
        let middle = InputWord::mouse(mouse::MIDDLE);
        let shift_middle = middle.with(Modifiers::SHIFT);
        let mut keys = ActionKeys::default();
        keys.reset(vec![
            keymap_row("PerformPrimaryAction_1", middle),
            keymap_row("PerformSecondaryAction_1", shift_middle),
        ]);
        assert_eq!(keys.get(Action::PerformPrimaryAction, 1), middle);
        assert_eq!(keys.get(Action::PerformSecondaryAction, 1), shift_middle);
    }

    /// `Input::SetDefaultKeyBindings` 0x006E9510 clears every key first (`ClearKeys`, the CALL at 0x006E9546): a key no
    /// default gives back is gone.
    #[test]
    fn set_default_key_bindings_0x006e9510_clears_the_keys_first() {
        let mut keys = ActionKeys::default();
        let z = InputWord::key(0x2C);
        keys.set_key(Action::ToggleJournal, 1, z);
        keys.set_key(Action::QuickSave, 1, InputWord::key(0x58));
        keys.set_default_key_bindings();
        assert_eq!(keys.get(Action::ToggleJournal, 1), InputWord::NONE);
        assert_eq!(keys.get(Action::QuickSave, 1), InputWord::NONE);
        for action in Action::ALL {
            for slot in 0..2 {
                assert_ne!(keys.get(action, slot), z, "{action:?} {slot}");
            }
        }
    }

    /// `Input::SetDefaultKeyBindings` 0x006E9510: a keyboard default is `MakeKeyboard`'s word (0x00880570, 0x10000000 |
    /// modifiers | scancode): F1 for the first member (0x006E958B), Shift+F1 for its inclusive select (0x006E96EF), J for
    /// the journal (0x006E9A03).
    #[test]
    fn set_default_key_bindings_0x006e9510_sets_the_keyboard_words() {
        let mut keys = ActionKeys::default();
        keys.set_default_key_bindings();
        assert_eq!(keys.get(Action::SelectPartyMember1, 0), InputWord::key(F1));
        assert_eq!(keys.get(Action::SelectPartyMember1, 0), InputWord(0x1000_003B));
        assert_eq!(
            keys.get(Action::SelectPartyMember1Inclusive, 0),
            InputWord::key(F1).with(Modifiers::SHIFT)
        );
        assert_eq!(keys.get(Action::SelectPartyMember1Inclusive, 0), InputWord(0x1010_003B));
        assert_eq!(keys.get(Action::ToggleJournal, 0), InputWord::key(J));
        // Every keyboard and mouse default as the table has it, in its slot.
        for (action, key, slot) in DEFAULT_KEYS {
            assert_eq!(keys.get(*action, *slot), *key, "{action:?} {slot}");
        }
    }

    /// `Input::SetDefaultKeyBindings` 0x006E9510: the second-slot defaults (the `PUSH 1` at 0x006E987F, 0x006EA654,
    /// 0x006EA6B2, 0x006EA828, 0x006EA889), each beside its action's first.
    #[test]
    fn set_default_key_bindings_0x006e9510_fills_the_second_slots() {
        let mut keys = ActionKeys::default();
        keys.set_default_key_bindings();
        assert_eq!(keys.get(Action::ToggleFullPartySelect, 1), InputWord(0x1020_001E));
        assert_eq!(keys.get(Action::ToggleFullPartySelect, 0), InputWord(0x1000_000D));
        assert_eq!(keys.get(Action::MoveCameraLeft, 1), InputWord(0x1010_001E));
        assert_eq!(keys.get(Action::MoveCameraLeft, 0), InputWord(0x1000_001E));
        assert_eq!(keys.get(Action::MoveCameraRight, 1), InputWord(0x1010_0020));
        assert_eq!(keys.get(Action::MoveCameraRight, 0), InputWord(0x1000_0020));
        assert_eq!(keys.get(Action::ZoomIn, 1), InputWord(0x1000_00D1));
        assert_eq!(keys.get(Action::ZoomOut, 1), InputWord(0x1000_00C9));
        // An action given no second default has none.
        assert_eq!(keys.get(Action::ToggleJournal, 1), InputWord::NONE);
    }

    /// `Input::SetDefaultKeyBindings` 0x006E9510: the mouse defaults are `MakeMouse`'s words (0x00880590, 0x20000000 |
    /// code): the middle button pans (0x006EA735), the wheel zooms (0x006EA792, 0x006EA7F2).
    #[test]
    fn set_default_key_bindings_0x006e9510_sets_the_mouse_words() {
        let mut keys = ActionKeys::default();
        keys.set_default_key_bindings();
        assert_eq!(keys.get(Action::PanCamera, 0), InputWord::mouse(mouse::MIDDLE));
        assert_eq!(keys.get(Action::PanCamera, 0), InputWord(0x2000_000E));
        assert_eq!(keys.get(Action::ZoomIn, 0), InputWord::mouse(mouse::WHEEL_UP));
        assert_eq!(keys.get(Action::ZoomOut, 0), InputWord::mouse(mouse::WHEEL_DOWN));
    }

    /// `Input::SetDefaultKeyBindings` 0x006E9510 ends with `SetPerformActionKeys` (the CALL at 0x006EA8CC): the perform
    /// actions' first keys are right-click and Shift+right-click with no keymap at all.
    #[test]
    fn set_default_key_bindings_0x006e9510_ends_with_the_perform_keys() {
        let mut keys = ActionKeys::default();
        keys.set_default_key_bindings();
        let right = InputWord::mouse(mouse::RIGHT);
        assert_eq!(keys.get(Action::PerformPrimaryAction, 0), right);
        assert_eq!(
            keys.get(Action::PerformSecondaryAction, 0),
            right.with(Modifiers::SHIFT)
        );
    }

    /// `Input::SetDefaultKeyBindings` 0x006E9510: each default goes through `SetKey` (0x00894CC0), which takes its key from
    /// any holder: no key is held by two slots afterward.
    #[test]
    fn set_default_key_bindings_0x006e9510_holds_each_key_once() {
        let mut keys = ActionKeys::default();
        keys.set_default_key_bindings();
        let mut seen = HashMap::new();
        for action in Action::ALL {
            for slot in 0..2 {
                let key = keys.get(action, slot);
                if key.is_none() {
                    continue;
                }
                if let Some(other) = seen.insert(key, (action, slot)) {
                    panic!("{key:?} held by {other:?} and {:?}", (action, slot));
                }
            }
        }
    }

    /// `ResetKeys` 0x006EA9F0 runs the defaults (the CALL at 0x006EAA3B) before keymap.gda's rows: a row's key goes over
    /// the default and takes it from the default's holder.
    #[test]
    fn reset_keys_puts_the_keymap_over_set_default_key_bindings() {
        let mut keys = ActionKeys::default();
        keys.reset(vec![keymap_row("ToggleMap_0", InputWord::key(J))]);
        assert_eq!(keys.get(Action::ToggleMap, 0), InputWord::key(J));
        assert_eq!(keys.get(Action::ToggleJournal, 0), InputWord::NONE);
        assert_eq!(keys.get(Action::SelectPartyMember1, 0), InputWord::key(F1));
    }

    /// Fixture: the wheel's notch up with nothing held, an event the mapper files more than one text under (the cursor's
    /// fixed scroll, the GUI's any-modifier scroll).
    fn wheel_up() -> Event {
        Event {
            word: InputWord::mouse(mouse::WHEEL_UP),
            trigger: Trigger::Scroll,
        }
    }

    /// Fixture: groups with one group on that allows `allowed` and bars `barred`.
    fn modes_with(allowed: &[&str], barred: &[&str]) -> InputModes {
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

    /// `InputMapper::CollectMessages` 0x0087C950: every text the groups on allow is collected (`AllowsText` 0x0088F430
    /// true at 0x0087CA39, appended at 0x0087CA76).
    #[test]
    fn collect_messages_0x0087c950_keeps_the_allowed_texts() {
        let mapper = Mapper::build(&ActionKeys::load(Vec::new(), None));
        let texts: Vec<_> = mapper.texts(wheel_up()).collect();
        assert!(texts.len() >= 2, "the fixture's event has several texts: {texts:?}");
        let modes = modes_with(&texts, &[]);
        let got: Vec<_> = mapper.collect_messages(wheel_up(), &modes).collect();
        assert_eq!(got, texts);
    }

    /// `InputMapper::CollectMessages` 0x0087C950: a barred text, or one no group on allows, is dropped and the walk goes
    /// on (the JZ at 0x0087CA39 to the next entry, 0x0087CA9F): the texts after it are still collected.
    #[test]
    fn collect_messages_0x0087c950_passes_over_a_barred_text_and_goes_on() {
        let mapper = Mapper::build(&ActionKeys::load(Vec::new(), None));
        let texts: Vec<_> = mapper.texts(wheel_up()).collect();
        assert!(texts.len() >= 2, "the fixture's event has several texts: {texts:?}");
        // The first barred, the rest allowed.
        let barred = modes_with(&texts, &texts[..1]);
        let got: Vec<_> = mapper.collect_messages(wheel_up(), &barred).collect();
        assert_eq!(got, texts[1..]);
        // The first allowed by no group on.
        let unallowed = modes_with(&texts[1..], &[]);
        let got: Vec<_> = mapper.collect_messages(wheel_up(), &unallowed).collect();
        assert_eq!(got, texts[1..]);
        // No group on: nothing.
        assert_eq!(mapper.collect_messages(wheel_up(), &InputModes::default()).count(), 0);
    }

    /// `InputMapper::CollectMessages` 0x0087C950 walks the entries front to back and appends each kept text, so the
    /// collected texts keep the entries' order with the dropped ones taken out.
    #[test]
    fn collect_messages_0x0087c950_keeps_the_entries_order() {
        let mapper = Mapper::build(&ActionKeys::load(Vec::new(), None));
        let texts: Vec<_> = mapper.texts(wheel_up()).collect();
        assert!(texts.len() >= 2, "the fixture's event has several texts: {texts:?}");
        // Allowed in the reverse order: the output is still the entries'.
        let reversed: Vec<_> = texts.iter().rev().copied().collect();
        let modes = modes_with(&reversed, &[]);
        let got: Vec<_> = mapper.collect_messages(wheel_up(), &modes).collect();
        assert_eq!(got, texts);
        // The last dropped: the others in their order.
        let last = texts.len() - 1;
        let modes = modes_with(&texts, &texts[last..]);
        let got: Vec<_> = mapper.collect_messages(wheel_up(), &modes).collect();
        assert_eq!(got, texts[..last]);
    }

    /// `InputMapper::Dispatch` 0x0087D690 hands `CollectMessages` the word's list with its modifiers first (0x0087D7CF),
    /// then the word's without (0x0087D8A6), into one output: the wheel's fixed `CursorScrollUpMessage` (keyed with no
    /// modifier) comes before the any-modifier `GUICursorScrollUpMessage`, and a word that carried Shift would find only
    /// the second list's entries (the wheel's own events never carry one: [`Event::wheel`]).
    #[test]
    fn collect_messages_0x0087c950_takes_the_exact_list_then_the_any_modifier_list() {
        let mapper = Mapper::build(&ActionKeys::default());
        let modes = modes_with(&["CursorScrollUpMessage", "GUICursorScrollUpMessage"], &[]);
        let got: Vec<_> = mapper.collect_messages(wheel_up(), &modes).collect();
        assert_eq!(got, ["CursorScrollUpMessage", "GUICursorScrollUpMessage"]);
        let shifted = Event {
            word: InputWord::mouse(mouse::WHEEL_UP).with(Modifiers::SHIFT),
            trigger: Trigger::Scroll,
        };
        let got: Vec<_> = mapper.collect_messages(shifted, &modes).collect();
        assert_eq!(got, ["GUICursorScrollUpMessage"]);
    }

    /// While a modifier key is held, the mouse read shall make the wheel's and the motion's events with no modifiers, so
    /// that a wheel message keyed with none is still sent; and it shall make a motion event only for an axis that moved.
    /// [RawInputWin32::ReadMouse 0x0087FF40: the wheel's mask 0 at 0x00880178; MakeMouse 0x00880590]
    #[test]
    fn the_wheel_and_the_motion_events_carry_no_modifiers() {
        let ups: Vec<_> = Event::wheel(2).collect();
        assert_eq!(
            ups,
            [wheel_up(), wheel_up()],
            "a notch an event, no modifier in the word"
        );
        let downs: Vec<_> = Event::wheel(-1).collect();
        assert_eq!(downs.len(), 1);
        assert_eq!(downs[0].word, InputWord::mouse(mouse::WHEEL_DOWN));
        assert_eq!(Event::wheel(0).count(), 0);
        // The message keyed with no modifier is collected for the event the read makes, whatever is held.
        let mapper = Mapper::build(&ActionKeys::default());
        let modes = modes_with(&["CursorScrollUpMessage", "GUICursorScrollUpMessage"], &[]);
        let got: Vec<_> = mapper.collect_messages(ups[0], &modes).collect();
        assert_eq!(got, ["CursorScrollUpMessage", "GUICursorScrollUpMessage"]);
        let codes = |x, y| Event::motion(x, y).map(|e| (e.word, e.trigger)).collect::<Vec<_>>();
        let (x, y) = (InputWord::mouse(mouse::MOVE_X), InputWord::mouse(mouse::MOVE_Y));
        assert_eq!(codes(true, true), [(x, Trigger::Move), (y, Trigger::Move)]);
        assert_eq!(codes(true, false), [(x, Trigger::Move)]);
        assert_eq!(codes(false, true), [(y, Trigger::Move)]);
        assert!(codes(false, false).is_empty());
    }

    /// `InputMapper::CollectMessages` 0x0087C950: an event with no entries collects nothing (the JZ at 0x0087C9AB),
    /// whatever the groups allow.
    #[test]
    fn collect_messages_0x0087c950_collects_nothing_for_an_event_with_no_entries() {
        let mapper = Mapper::build(&ActionKeys::default());
        let event = Event {
            word: InputWord::key(0x58).with(Modifiers::CTRL | Modifiers::ALT),
            trigger: Trigger::Release,
        };
        assert_eq!(mapper.texts(event).count(), 0, "the fixture's event has no entries");
        let modes = modes_with(&["CursorScrollUpMessage"], &[]);
        assert_eq!(mapper.collect_messages(event, &modes).count(), 0);
    }

    /// `RegisterActions`' fixed message registrations: (key, trigger, text, any-modifiers byte).
    fn fixed_registrations() -> Vec<(InputWord, Trigger, &'static str, bool)> {
        REGISTRATIONS
            .iter()
            .filter_map(|r| match *r {
                Registration::FixedMessage {
                    key,
                    trigger,
                    text,
                    any_modifiers,
                } => Some((key, trigger, text, any_modifiers)),
                _ => None,
            })
            .collect()
    }

    /// `Input::AddMapperEntry` 0x00892820 hands its four arguments unchanged to `InputMapper::AddEntry` 0x0087D480 on
    /// the one mapper: every fixed registration's text is sent by an event with its key and trigger.
    #[test]
    fn add_mapper_entry_0x00892820_adds_each_fixed_text_under_its_key_and_trigger() {
        let mapper = Mapper::build(&ActionKeys::default());
        let fixed = fixed_registrations();
        assert!(!fixed.is_empty());
        for (key, trigger, text, _) in fixed {
            let event = Event { word: key, trigger };
            assert!(mapper.texts(event).any(|t| t == text), "{text} under {:#x}", key.0);
            // Not under another trigger of the same key, unless another entry there sends the same text.
            for other in [
                Trigger::Press,
                Trigger::Release,
                Trigger::DoubleClick,
                Trigger::Scroll,
                Trigger::Move,
            ] {
                if other == trigger
                    || fixed_registrations().iter().any(|&(k, t, x, _)| {
                        t == other && x == text && k.with(Modifiers::NONE) == key.with(Modifiers::NONE)
                    })
                {
                    continue;
                }
                assert!(
                    !mapper
                        .texts(Event {
                            word: key,
                            trigger: other
                        })
                        .any(|t| t == text),
                    "{text} under {other:?}"
                );
            }
        }
    }

    /// `Input::AddMapperEntry` 0x00892820: an entry whose any-modifiers byte is set (`AddEntry`'s +0x24, filed by the
    /// bare word at +0x38) is sent whatever modifiers are held; one without it only under its key's own modifiers.
    #[test]
    fn add_mapper_entry_0x00892820_any_modifiers_entries_match_under_every_modifier() {
        let mapper = Mapper::build(&ActionKeys::default());
        for (key, trigger, text, any) in fixed_registrations().into_iter().filter(|r| r.3) {
            assert!(any);
            for m in Modifiers::every() {
                let event = Event {
                    word: key.with(m),
                    trigger,
                };
                assert!(mapper.texts(event).any(|t| t == text), "{text} under modifiers {m:?}");
            }
        }
        // Without the byte: the wheel's CursorScrollUpMessage and Page Down's NextPageMessage, keyed with no modifier.
        let wheel = InputWord(0x2000_0016);
        let page_down = InputWord(0x1000_00D1);
        for (word, trigger, text) in [
            (wheel, Trigger::Scroll, "CursorScrollUpMessage"),
            (page_down, Trigger::Press, "NextPageMessage"),
        ] {
            assert!(mapper.texts(Event { word, trigger }).any(|t| t == text), "{text}");
            for m in Modifiers::every().filter(|&m| m != Modifiers::NONE) {
                let event = Event {
                    word: word.with(m),
                    trigger,
                };
                assert!(!mapper.texts(event).any(|t| t == text), "{text} under modifiers {m:?}");
            }
        }
    }

    /// `Input::AddMapperEntry` 0x00892820: each call appends to its event's list, so the texts of one event come out in
    /// the order `RegisterActions` added them (Escape's five, the order of the calls in 0x006E30D0).
    #[test]
    fn add_mapper_entry_0x00892820_keeps_the_order_entries_were_added() {
        let mapper = Mapper::build(&ActionKeys::default());
        let fixed = fixed_registrations();
        let escape = Event {
            word: InputWord(0x1000_0001),
            trigger: Trigger::Press,
        };
        let added: Vec<_> = fixed
            .iter()
            .filter(|&&(k, t, _, any)| !any && k == escape.word && t == escape.trigger)
            .map(|r| r.2)
            .collect();
        assert!(added.len() >= 2, "the fixture's event has several entries: {added:?}");
        let got: Vec<_> = mapper.texts(escape).filter(|t| added.contains(t)).collect();
        assert_eq!(got, added);
        // Every event in the table: its exact entries in the order added, then its any-modifier ones in the order added.
        for &(key, trigger, _, _) in &fixed {
            let event = Event { word: key, trigger };
            let mut expected: Vec<_> = fixed
                .iter()
                .filter(|&&(k, t, _, any)| !any && k == key && t == trigger)
                .map(|r| r.2)
                .collect();
            expected.extend(
                fixed
                    .iter()
                    .filter(|&&(k, t, _, any)| {
                        any && k.with(Modifiers::NONE) == key.with(Modifiers::NONE) && t == trigger
                    })
                    .map(|r| r.2),
            );
            let got: Vec<_> = mapper.texts(event).collect();
            assert_eq!(got, expected, "{:#x} {trigger:?}", key.0);
        }
    }

    /// Fixture: DirectInput's F1 (`DIK_F1`).
    const F1: u16 = 0x3B;
    /// Fixture: DirectInput's J (`DIK_J`).
    const J: u16 = 0x24;

    /// `GroupedInputMappings::SetKey` 0x00894CC0: a key no action held reports "Key remapped" (0x00894E44); one another
    /// action held is taken from it (`TakeKey` 0x00893BA0) and the report names that action (0x00894D98); one the same
    /// action held in its other slot moves and reports "Key remapped" (the name compared with its own, 0x00894D8B).
    #[test]
    fn set_key_0x00894cc0_reports_the_action_that_lost_the_key() {
        let mut keys = ActionKeys::default();
        let f1 = InputWord::key(F1);
        assert_eq!(keys.set_key(Action::SelectPartyMember1, 0, f1), Some(Report::Remapped));
        assert_eq!(
            keys.set_key(Action::ToggleJournal, 0, f1),
            Some(Report::Cleared(Action::SelectPartyMember1))
        );
        assert_eq!(keys.get(Action::SelectPartyMember1, 0), InputWord::NONE);
        assert_eq!(keys.set_key(Action::ToggleJournal, 1, f1), Some(Report::Remapped));
        assert_eq!(
            keys.get(Action::ToggleJournal, 0),
            InputWord::NONE,
            "taken from its own first slot"
        );
        assert_eq!(keys.get(Action::ToggleJournal, 1), f1);
    }

    /// `SetKey` 0x00894CC0 refuses, changing nothing, a key `IsKeyValid` 0x00893840 refuses (the jump at 0x00894D30).
    #[test]
    fn set_key_0x00894cc0_refuses_a_key_the_action_does_not_take() {
        let mut keys = ActionKeys::default();
        let j = InputWord::key(J);
        assert_eq!(keys.set_key(Action::ToggleJournal, 0, j), Some(Report::Remapped));
        let movement = InputWord::mouse(mouse::MOVE_X);
        assert_eq!(keys.set_key(Action::ToggleJournal, 0, movement), None);
        assert_eq!(keys.get(Action::ToggleJournal, 0), j);
    }

    /// A refused key (0x00894D30) marks no slot changed: `SaveToConfig` 0x00895980 after it writes nothing.
    #[test]
    fn set_key_0x00894cc0_refusal_marks_nothing_changed() {
        let mut keys = ActionKeys::default();
        assert!(keys.set_key(Action::ToggleJournal, 0, InputWord::key(J)).is_some());
        let saved = keys.save_to_config("");
        assert_eq!(
            keys.set_key(Action::ToggleJournal, 1, InputWord::mouse(mouse::MOVE_X)),
            None
        );
        assert_eq!(keys.get(Action::ToggleJournal, 1), InputWord::NONE);
        assert_eq!(keys.save_to_config(&saved), saved, "nothing changed");
    }

    /// A key taken (0x00894D59): the given slot holds it and is marked changed (`GroupedInputs::SetKey` 0x00893A40), the
    /// other slot is left; SetKey answers true (0x00894E9A).
    #[test]
    fn set_key_0x00894cc0_sets_the_slot_and_marks_it_changed() {
        let mut keys = ActionKeys::default();
        let (j, f1) = (InputWord::key(J), InputWord::key(F1));
        assert!(keys.set_key(Action::ToggleJournal, 0, f1).is_some());
        let saved = keys.save_to_config("");
        assert!(keys.set_key(Action::ToggleJournal, 1, j).is_some());
        assert_eq!(keys.get(Action::ToggleJournal, 1), j);
        assert_eq!(keys.get(Action::ToggleJournal, 0), f1);
        assert_eq!(
            keys.save_to_config(&saved),
            write_ini_value(&saved, INI_SECTION, "ToggleJournal_1", &ini_text(j)),
            "only the slot set is written"
        );
    }

    /// The report reaches `RemappingError` only through `HandleRawInput` 0x00894ED0, which asks for it (0x00894D5E): a set
    /// key records it and ends the remapping; a refused key records nothing and leaves it waiting.
    #[test]
    fn set_key_0x00894cc0_report_goes_to_remapping_error_only_when_set() {
        let mut keys = ActionKeys::default();
        let f1 = InputWord::key(F1);
        assert!(keys.set_key(Action::SelectPartyMember1, 0, f1).is_some());
        let mut remap = Remapping::default();
        remap.enable(Action::ToggleJournal, 0);
        assert!(!remap.raw_input(&mut keys, InputWord::mouse(mouse::MOVE_X)));
        assert_eq!(remap.error, None);
        assert!(remap.is_on());
        assert!(remap.raw_input(&mut keys, f1));
        assert_eq!(remap.error, Some(Report::Cleared(Action::SelectPartyMember1)));
        assert!(!remap.is_on());
        assert_eq!(keys.get(Action::ToggleJournal, 0), f1);
        assert_eq!(keys.get(Action::SelectPartyMember1, 0), InputWord::NONE);
    }

    /// The report's text (0x00894E1E): the losing action's description, a space (0x00AF0CA4) and "cleared" (0x5EAB5); else
    /// "Key remapped" (0x5EAB4).
    #[test]
    fn set_key_0x00894cc0_report_text() {
        let string = |id: u32| match id {
            KEY_REMAPPED_TEXT => "Key remapped".to_owned(),
            KEY_CLEARED_TEXT => "cleared".to_owned(),
            id if Some(id) == Action::ToggleJournal.description() => "Toggle Journal".to_owned(),
            _ => String::new(),
        };
        assert_eq!(Report::Remapped.text(string), "Key remapped");
        assert_eq!(
            Report::Cleared(Action::ToggleJournal).text(string),
            "Toggle Journal cleared"
        );
    }

    /// `GroupedInputs::IsKeyValid` 0x00893840 over the game's mappings: a keyboard-pressed message (ToggleJournal) takes a
    /// key, a mouse button and the wheel and not the mouse's movement (`MergeEvent` 0x008807E0); an input mapping alone
    /// (RunCharacterForward, `Validated` 0x00880C40) takes a key and a button but not the wheel; ZoomIn's mappings are ORed
    /// (+0x118), so the wheel (its wheel message) and a key (its input) both do; no key is always taken.
    #[test]
    fn is_key_valid_0x00893840_asks_each_mapping() {
        let key = InputWord::key(J);
        let middle = InputWord::mouse(mouse::MIDDLE);
        let wheel = InputWord::mouse(mouse::WHEEL_UP);
        let movement = InputWord::mouse(mouse::MOVE_X);
        assert!(is_key_valid(Action::ToggleJournal, key.with(Modifiers::SHIFT)));
        assert!(is_key_valid(Action::ToggleJournal, middle));
        assert!(is_key_valid(Action::ToggleJournal, wheel));
        assert!(!is_key_valid(Action::ToggleJournal, movement));
        assert!(is_key_valid(Action::RunCharacterForward, key));
        assert!(is_key_valid(Action::RunCharacterForward, middle));
        assert!(!is_key_valid(Action::RunCharacterForward, wheel));
        assert!(is_key_valid(Action::ZoomIn, wheel));
        assert!(is_key_valid(Action::ZoomIn, key));
        assert!(!is_key_valid(Action::ZoomIn, movement));
        assert!(is_key_valid(Action::RunCharacterForward, InputWord::NONE));
    }

    /// `InputMapper::MergeEvent` 0x008807E0: the cross-device cases make the state the key's device's.
    #[test]
    fn merge_event_0x008807e0_moves_the_state_to_the_keys_device() {
        let key = InputWord::key(J);
        let press = |device: u32| InputWord(device | PRESS_STATE);
        // A key with the wheel's state is the key's press (0x00880AC6).
        assert_eq!(
            merge_event(key, InputWord(MOUSE_DEVICE | SCROLL_STATE)),
            (key, press(KEYBOARD_DEVICE))
        );
        // The wheel with a keyboard press is the wheel's state (0x00880B9C).
        let wheel = InputWord::mouse(mouse::WHEEL_DOWN);
        assert_eq!(
            merge_event(wheel, press(KEYBOARD_DEVICE)),
            (wheel, InputWord(MOUSE_DEVICE | SCROLL_STATE))
        );
        // A button with the wheel's state is the button's press (0x008808D5).
        let left = InputWord::mouse(mouse::LEFT);
        assert_eq!(
            merge_event(left, InputWord(MOUSE_DEVICE | SCROLL_STATE)),
            (left, press(MOUSE_DEVICE))
        );
        // A double-click has no keyboard counterpart (0x00880BCA).
        assert_eq!(
            merge_event(key, InputWord(MOUSE_DEVICE | DOUBLE_CLICK_STATE)),
            (InputWord::NONE, InputWord::NONE)
        );
    }

    /// The Controls tab's remap: `EnableKeyRemappingMessage` 0x008947F0 waits with the slot's flag set; `HandleRawInput`
    /// 0x00894ED0 passes over the left button and the Windows keys, leaves a refused key waiting, and sets a taken one in
    /// the flagged slot, which ends the wait (`DisableKeyRemappingMessage` 0x00894880 clears the flags) and keeps the
    /// report.
    #[test]
    fn handle_raw_input_0x00894ed0_sets_the_waiting_slot_once() {
        let mut keys = ActionKeys::default();
        let f1 = InputWord::key(F1);
        keys.set_key(Action::SelectPartyMember1, 0, f1);
        let mut remap = Remapping::default();
        remap.handle(RemapMessage::parse("InputMappings.EnableKeyRemappingMessage ToggleJournal 1").unwrap());
        assert!(remap.is_on());
        assert!(remap.flag(Action::ToggleJournal, 1) && !remap.flag(Action::ToggleJournal, 0));
        assert!(!remap.raw_input(&mut keys, InputWord::mouse(mouse::LEFT).with(Modifiers::SHIFT)));
        assert!(!remap.raw_input(&mut keys, InputWord::key(DIK_LWIN)));
        assert!(
            !remap.raw_input(&mut keys, InputWord::mouse(mouse::MOVE_Y)),
            "refused by IsKeyValid"
        );
        assert!(remap.is_on(), "still waiting");
        assert!(remap.raw_input(&mut keys, f1));
        assert_eq!(keys.get(Action::ToggleJournal, 1), f1);
        assert_eq!(keys.get(Action::SelectPartyMember1, 0), InputWord::NONE);
        assert_eq!(remap.error, Some(Report::Cleared(Action::SelectPartyMember1)));
        assert!(!remap.is_on() && !remap.flag(Action::ToggleJournal, 1));
        assert!(!remap.raw_input(&mut keys, InputWord::key(J)), "nothing waits");
        assert_eq!(
            RemapMessage::parse("InputMappings.EnableKeyRemappingMessage NoSuchAction 0"),
            None
        );
    }

    /// `StripModifiers` 0x008805F0 through its callers: `HandleRawInput` 0x00894ED0 refuses the left and right buttons and
    /// the Windows and Apps keys under every combination of modifiers, and an entry `AddEntry` 0x0087D480 keys whatever is
    /// held (the left button's `GUICursorLeftButtonDownMessage`) is found by its event under any modifiers.
    #[test]
    fn strip_modifiers_0x008805f0_lets_callers_match_a_word_under_any_modifiers() {
        let mut keys = ActionKeys::default();
        for m in Modifiers::every() {
            for word in REFUSED_RAW_INPUTS {
                let mut remap = Remapping::default();
                remap.enable(Action::ToggleJournal, 0);
                assert!(!remap.raw_input(&mut keys, word.with(m)), "{:#x}", word.with(m).0);
                assert!(remap.is_on(), "still waiting");
            }
        }
        let mapper = Mapper::build(&ActionKeys::default());
        for m in Modifiers::every() {
            let event = Event {
                word: InputWord::mouse(mouse::LEFT).with(m),
                trigger: Trigger::Press,
            };
            assert!(
                mapper.texts(event).any(|t| t == "GUICursorLeftButtonDownMessage"),
                "{:#x}",
                event.word.0
            );
        }
    }

    /// Whether the mapper sends `text` on the event.
    fn sends(mapper: &Mapper, word: InputWord, trigger: Trigger, text: &str) -> bool {
        mapper.texts(Event { word, trigger }).any(|t| t == text)
    }

    /// `AddMapping` 0x00894BB0 makes one entry per slot (AddEntry at 0x00894BDA and 0x00894BFA, filed in +0xF0 and +0x100):
    /// a key in either slot sends the mapping's text on its trigger.
    #[test]
    fn add_mapping_0x00894bb0_maps_the_text_under_both_keys() {
        let (first, second) = (InputWord::key(0x1E), InputWord::key(0x30));
        let mut keys = ActionKeys::default();
        assert!(keys.set_key(Action::Screenshot, 1, second).is_some());
        let mapper = Mapper::build(&keys);
        assert!(
            sends(&mapper, second, Trigger::Press, "TakeScreenshotMessage"),
            "slot 1 alone"
        );
        assert!(!sends(&mapper, first, Trigger::Press, "TakeScreenshotMessage"));
        assert!(keys.set_key(Action::Screenshot, 0, first).is_some());
        let mapper = Mapper::build(&keys);
        assert!(sends(&mapper, first, Trigger::Press, "TakeScreenshotMessage"));
        assert!(sends(&mapper, second, Trigger::Press, "TakeScreenshotMessage"));
        assert!(
            !sends(&mapper, first, Trigger::Release, "TakeScreenshotMessage"),
            "only on its trigger"
        );
    }

    /// The entries start with no key (0x00894BCB, 0x00894BEB): with both slots empty, nothing sends the text.
    #[test]
    fn add_mapping_0x00894bb0_sends_nothing_from_an_empty_slot() {
        let mapper = Mapper::build(&ActionKeys::default());
        for trigger in [Trigger::Press, Trigger::Release] {
            assert!(!sends(&mapper, InputWord::NONE, trigger, "TakeScreenshotMessage"));
        }
        for code in 0..0x100 {
            assert!(
                !sends(&mapper, InputWord::key(code), Trigger::Press, "TakeScreenshotMessage"),
                "{code:#x}"
            );
        }
    }

    /// Flag 0 files the entry in the exact map (+0x14; AddEntry's strip at 0x0087D4C6 not taken): only the key's own
    /// modifiers send it.
    #[test]
    fn add_mapping_0x00894bb0_keys_the_entry_with_exactly_its_modifiers() {
        let plain = InputWord::key(0x1E);
        let ctrl = InputWord::key(0x30).with(Modifiers::CTRL);
        let mut keys = ActionKeys::default();
        assert!(keys.set_key(Action::Screenshot, 0, plain).is_some());
        assert!(keys.set_key(Action::Screenshot, 1, ctrl).is_some());
        let mapper = Mapper::build(&keys);
        assert!(sends(&mapper, plain, Trigger::Press, "TakeScreenshotMessage"));
        assert!(!sends(
            &mapper,
            plain.with(Modifiers::SHIFT),
            Trigger::Press,
            "TakeScreenshotMessage"
        ));
        assert!(sends(&mapper, ctrl, Trigger::Press, "TakeScreenshotMessage"));
        assert!(
            !sends(&mapper, InputWord::key(0x30), Trigger::Press, "TakeScreenshotMessage"),
            "Ctrl missing"
        );
        for m in Modifiers::every().filter(|&m| m != Modifiers::CTRL) {
            assert!(
                !sends(&mapper, ctrl.with(m), Trigger::Press, "TakeScreenshotMessage"),
                "{m:?}"
            );
        }
    }

    /// When an action is given a key, the mapper shall send the action's message on the event that key's own device
    /// makes: a keyboard key given to the wheel's zoom on its press, the wheel given to a key's action on a notch, a
    /// mouse button given to a key's action on its press, and never on the trigger the mapping was registered with
    /// where the key cannot make it. [GroupedInputs::SetKey 0x00893A40; InputMapper::SetMappingValue 0x0087D5A0;
    /// MergeEvent 0x008807E0: a keyboard key under the wheel's state 0x00880A31, a wheel code under a keyboard press
    /// 0x00880AE1]
    #[test]
    fn an_actions_message_is_sent_on_the_event_its_keys_device_makes() {
        let (page_down, wheel, button) = (
            InputWord::key(0xD1),
            InputWord::mouse(mouse::WHEEL_UP),
            InputWord::mouse(mouse::LEFT),
        );
        let mut keys = ActionKeys::default();
        assert!(keys.set_key(Action::ZoomIn, 1, page_down).is_some());
        assert!(keys.set_key(Action::Screenshot, 0, wheel).is_some());
        assert!(keys.set_key(Action::ToggleJournal, 0, button).is_some());
        let mapper = Mapper::build(&keys);
        assert!(sends(&mapper, page_down, Trigger::Press, "CameraZoomInMessage"));
        assert!(
            !sends(&mapper, page_down, Trigger::Scroll, "CameraZoomInMessage"),
            "a keyboard key makes no wheel event"
        );
        assert!(sends(&mapper, wheel, Trigger::Scroll, "TakeScreenshotMessage"));
        assert!(
            !sends(&mapper, wheel, Trigger::Press, "TakeScreenshotMessage"),
            "the wheel makes no press"
        );
        assert!(
            sends(&mapper, button, Trigger::Press, "ToggleFullScreenGUIMessage Journal"),
            "a button keeps the key mapping's press"
        );
        assert!(!sends(
            &mapper,
            button,
            Trigger::Scroll,
            "ToggleFullScreenGUIMessage Journal"
        ));
    }

    /// When the mouse is read, each wheel record shall make its data's whole notches by itself, cut toward zero: a
    /// record of less than a notch makes none, two of them make none together, and a record of two and a half makes
    /// two, down as up. [RawInputWin32::ReadMouse 0x0087FF40: the record's data over WHEEL_DELTA]
    #[test]
    fn a_wheel_records_notches_are_its_own_whole_ones() {
        assert_eq!(wheel_record_notches(WHEEL_DELTA), 1);
        assert_eq!(wheel_record_notches(-WHEEL_DELTA), -1);
        assert_eq!(wheel_record_notches(WHEEL_DELTA / 2), 0);
        assert_eq!(
            wheel_record_notches(WHEEL_DELTA / 2) + wheel_record_notches(WHEEL_DELTA / 2),
            0,
            "two half notches are not one"
        );
        assert_eq!(wheel_record_notches(WHEEL_DELTA * 5 / 2), 2);
        assert_eq!(wheel_record_notches(-WHEEL_DELTA * 5 / 2), -2);
    }

    /// The game's own keys: the wheel zooms on its notch and the zoom's second keys on their press.
    /// [SetDefaultKeyBindings 0x006E9510; RegisterActions 0x006E30D0]
    #[test]
    fn the_default_zoom_keys_send_the_zoom_messages_on_their_press() {
        let mapper = Mapper::build(&ActionKeys::load(Vec::new(), None));
        assert!(sends(
            &mapper,
            InputWord::mouse(mouse::WHEEL_UP),
            Trigger::Scroll,
            "CameraZoomInMessage"
        ));
        assert!(sends(
            &mapper,
            InputWord::key(0xD1),
            Trigger::Press,
            "CameraZoomInMessage"
        ));
        assert!(sends(
            &mapper,
            InputWord::key(0xC9),
            Trigger::Press,
            "CameraZoomOutMessage"
        ));
    }

    /// The entry's state word (its trigger with the mapping's device) is what IsKeyValid 0x00893840 puts a key with:
    /// a keyboard mapping refuses the mouse's movement, and ZoomIn's wheel mapping takes the wheel.
    #[test]
    fn add_mapping_0x00894bb0_state_word_decides_which_keys_the_action_takes() {
        assert!(!is_key_valid(Action::Screenshot, InputWord::mouse(mouse::MOVE_X)));
        assert!(is_key_valid(Action::Screenshot, InputWord::key(0x1E)));
        assert!(is_key_valid(Action::ZoomIn, InputWord::mouse(mouse::WHEEL_UP)));
        let mut keys = ActionKeys::default();
        assert_eq!(
            keys.set_key(Action::Screenshot, 0, InputWord::mouse(mouse::MOVE_X)),
            None
        );
        assert_eq!(keys.get(Action::Screenshot, 0), InputWord::NONE);
        assert!(
            keys.set_key(Action::ZoomIn, 0, InputWord::mouse(mouse::WHEEL_UP))
                .is_some()
        );
        let mapper = Mapper::build(&keys);
        assert!(sends(
            &mapper,
            InputWord::mouse(mouse::WHEEL_UP),
            Trigger::Scroll,
            "CameraZoomInMessage"
        ));
    }

    /// An action with two message mappings (HighlightObjects: press and release) has both under its key, each on its own
    /// trigger.
    #[test]
    fn add_mapping_0x00894bb0_keeps_every_mapping_of_an_action() {
        let key = InputWord::key(0x1E);
        let mut keys = ActionKeys::default();
        assert!(keys.set_key(Action::HighlightObjects, 0, key).is_some());
        let mapper = Mapper::build(&keys);
        assert!(sends(&mapper, key, Trigger::Press, "EnableObjectGlowMessage"));
        assert!(sends(&mapper, key, Trigger::Release, "DisableObjectGlowMessage"));
        assert!(!sends(&mapper, key, Trigger::Press, "DisableObjectGlowMessage"));
        assert!(!sends(&mapper, key, Trigger::Release, "EnableObjectGlowMessage"));
    }

    /// `SaveToConfig` 0x00895980 writes only the slots changed since `LoadFromConfig` 0x00895580 (which leaves set the
    /// slots its file lacks), `(UNASSIGNED)` for no key, and clears the bits; what it writes reads back.
    #[test]
    fn save_to_config_0x00895980_writes_the_changed_slots() {
        // A file that lacks a slot leaves its bit set, so the save into it writes every other shown slot, none of them
        // bound; the slot the file had is left as the file has it.
        let file = "[Key Bindings]\nToggleJournal_0=Keyboard::Button_J\n";
        let mut keys = ActionKeys::default();
        keys.load_from_config(file);
        let alone = keys.save_to_config("");
        assert_eq!(
            ini_value(&alone, INI_SECTION, "ToggleJournal_0"),
            None,
            "the file had it"
        );
        assert_eq!(ini_value(&alone, INI_SECTION, "ToggleJournal_1"), Some(UNASSIGNED));
        let mut keys = ActionKeys::default();
        keys.load_from_config(file);
        let ini = keys.save_to_config(file);
        assert_eq!(
            ini_value(&ini, INI_SECTION, "ToggleJournal_0"),
            Some("Keyboard::Button_J"),
            "not written: the file had it"
        );
        assert_eq!(ini_value(&ini, INI_SECTION, "ToggleJournal_1"), Some(UNASSIGNED));
        assert_eq!(
            ini_value(&ini, INI_SECTION, "PerformPrimaryAction_0"),
            None,
            "given in code"
        );
        assert_eq!(keys.save_to_config(&ini), ini, "the bits were cleared");
        let f1 = InputWord::key(F1);
        keys.set_key(Action::ToggleJournal, 1, f1);
        let written = keys.save_to_config(&ini);
        assert_eq!(
            ini_value(&written, INI_SECTION, "ToggleJournal_1"),
            Some("Keyboard::Button_F1")
        );
        assert_eq!(
            ini_value(&written, INI_SECTION, "SwapWeaponSets_0"),
            Some(UNASSIGNED),
            "left as it was"
        );
        let mut read = ActionKeys::default();
        read.load_from_config(&written);
        assert_eq!(read.get(Action::ToggleJournal, 1), f1);
        assert_eq!(
            read.save_to_config(&written),
            written,
            "nothing the file lacks, nothing changed"
        );
    }

    /// `TakeKey` 0x00893BA0: no key (the word 0, the test at 0x00893BF4) takes nothing: setting a slot to none leaves
    /// every other action's key, and marks only that slot changed; the report names no action.
    #[test]
    fn take_key_0x00893ba0_no_key_takes_nothing() {
        let mut keys = ActionKeys::default();
        let j = InputWord::key(J);
        assert!(keys.set_key(Action::SwapWeaponSets, 0, j).is_some());
        let cleared = keys.save_to_config("");
        assert_eq!(
            keys.set_key(Action::ToggleJournal, 0, InputWord::NONE),
            Some(Report::Remapped)
        );
        assert_eq!(keys.get(Action::SwapWeaponSets, 0), j);
        let written = keys.save_to_config(&cleared);
        assert_eq!(ini_value(&written, INI_SECTION, "ToggleJournal_0"), Some(UNASSIGNED));
        assert_eq!(
            written,
            write_ini_value(&cleared, INI_SECTION, "ToggleJournal_0", UNASSIGNED),
            "nothing else written"
        );
    }

    /// `TakeKey` 0x00893BA0: the key is set to none in whichever action's slot held it (0x00893CB2), the second slot as
    /// well as the first, and the action that lost it is answered (0x00893CF2).
    #[test]
    fn take_key_0x00893ba0_takes_the_key_from_the_slot_that_held_it() {
        let j = InputWord::key(J);
        for slot in 0..2 {
            let mut keys = ActionKeys::default();
            assert!(keys.set_key(Action::SwapWeaponSets, slot, j).is_some());
            assert_eq!(
                keys.set_key(Action::ToggleJournal, 0, j),
                Some(Report::Cleared(Action::SwapWeaponSets)),
                "slot {slot}"
            );
            assert_eq!(keys.get(Action::SwapWeaponSets, slot), InputWord::NONE, "slot {slot}");
            assert_eq!(keys.get(Action::ToggleJournal, 0), j);
        }
    }

    /// `TakeKey` 0x00893BA0: only a slot holding the very word is taken (the whole word compared at 0x00893C7B): the same
    /// key with other modifiers, and another key, stay.
    #[test]
    fn take_key_0x00893ba0_leaves_other_words() {
        let mut keys = ActionKeys::default();
        let j = InputWord::key(J);
        let shift_j = j.with(Modifiers::SHIFT);
        let f1 = InputWord::key(F1);
        assert!(keys.set_key(Action::SwapWeaponSets, 0, shift_j).is_some());
        assert!(keys.set_key(Action::SwapWeaponSets, 1, f1).is_some());
        assert_eq!(keys.set_key(Action::ToggleJournal, 0, j), Some(Report::Remapped));
        assert_eq!(keys.get(Action::SwapWeaponSets, 0), shift_j);
        assert_eq!(keys.get(Action::SwapWeaponSets, 1), f1);
    }

    /// `TakeKey` 0x00893BA0: a slot the key is taken from is marked changed (`GroupedInputs::SetKey` 0x00893A40, +0x138
    /// `|= 1 << slot`), so `SaveToConfig` 0x00895980 writes it unassigned; the slot it was not taken from is not written.
    #[test]
    fn take_key_0x00893ba0_marks_the_taken_slot_changed() {
        let mut keys = ActionKeys::default();
        let j = InputWord::key(J);
        let f1 = InputWord::key(F1);
        assert!(keys.set_key(Action::SwapWeaponSets, 0, f1).is_some());
        assert!(keys.set_key(Action::SwapWeaponSets, 1, j).is_some());
        let cleared = keys.save_to_config("");
        assert!(keys.set_key(Action::ToggleJournal, 0, j).is_some());
        let written = keys.save_to_config(&cleared);
        assert_eq!(ini_value(&written, INI_SECTION, "SwapWeaponSets_1"), Some(UNASSIGNED));
        assert_eq!(
            ini_value(&written, INI_SECTION, "SwapWeaponSets_0"),
            ini_value(&cleared, INI_SECTION, "SwapWeaponSets_0"),
            "not taken, not written again"
        );
        assert_eq!(
            ini_value(&written, INI_SECTION, "ToggleJournal_0"),
            Some("Keyboard::Button_J")
        );
    }

    /// `TakeKey` 0x00893BA0: the answer is the action that held the key (`GetName`, 0x00893CF2), or the empty name when
    /// none did; `LoadFromConfig` 0x00895580 takes the file's key from its holder the same way.
    #[test]
    fn take_key_0x00893ba0_answers_the_action_that_held_it() {
        let mut keys = ActionKeys::default();
        let j = InputWord::key(J);
        assert_eq!(
            keys.set_key(Action::SwapWeaponSets, 0, j),
            Some(Report::Remapped),
            "no holder"
        );
        assert_eq!(
            keys.set_key(Action::ToggleJournal, 1, j),
            Some(Report::Cleared(Action::SwapWeaponSets))
        );
        keys.load_from_config("[Key Bindings]\nSwapWeaponSets_1=Keyboard::Button_J\n");
        assert_eq!(keys.get(Action::ToggleJournal, 1), InputWord::NONE);
        assert_eq!(keys.get(Action::SwapWeaponSets, 1), j);
    }

    /// `SaveToConfig` 0x00895980: a set bit 0 (0x00895AD0) writes `<Action>_0` and bit 1 (0x00895BB8) `<Action>_1`, in
    /// "Key Bindings" (`WriteIniString` at 0x00895B6A and 0x00895C54).
    #[test]
    fn save_to_config_0x00895980_writes_each_changed_slot_under_its_label() {
        let mut keys = ActionKeys::default();
        assert!(keys.set_key(Action::ToggleJournal, 0, InputWord::key(F1)).is_some());
        assert!(keys.set_key(Action::SwapWeaponSets, 1, InputWord::key(J)).is_some());
        let saved = keys.save_to_config("");
        assert_eq!(
            ini_value(&saved, INI_SECTION, "ToggleJournal_0"),
            Some("Keyboard::Button_F1")
        );
        assert_eq!(
            ini_value(&saved, INI_SECTION, "SwapWeaponSets_1"),
            Some("Keyboard::Button_J")
        );
        assert_eq!(ini_value(&saved, INI_SECTION, "ToggleJournal_1"), None, "not changed");
        assert_eq!(ini_value(&saved, INI_SECTION, "SwapWeaponSets_0"), None, "not changed");
    }

    /// `SaveToConfig` 0x00895980: a slot whose bit is clear is not written; the file's value stays as it was.
    #[test]
    fn save_to_config_0x00895980_leaves_an_unchanged_slot_as_the_file_has_it() {
        let mut keys = ActionKeys::default();
        assert!(keys.set_key(Action::ToggleJournal, 0, InputWord::key(F1)).is_some());
        let file = "[Key Bindings]\nToggleJournal_1=Keyboard::Button_J\n";
        let saved = keys.save_to_config(file);
        assert_eq!(
            ini_value(&saved, INI_SECTION, "ToggleJournal_1"),
            Some("Keyboard::Button_J")
        );
        assert_eq!(
            ini_value(&saved, INI_SECTION, "ToggleJournal_0"),
            Some("Keyboard::Button_F1")
        );
    }

    /// `SaveToConfig` 0x00895980: the text written is `InputWord::ToIniText` 0x0088E560's: the modifiers as `Shift + `,
    /// `Alt + `, `Control + ` in that order, then the key's name; it reads back as the key.
    #[test]
    fn save_to_config_0x00895980_writes_the_keys_ini_text() {
        let key = InputWord::key(F1).with(Modifiers::CTRL | Modifiers::ALT | Modifiers::SHIFT);
        let mut keys = ActionKeys::default();
        assert!(keys.set_key(Action::ToggleJournal, 0, key).is_some());
        let saved = keys.save_to_config("");
        assert_eq!(
            ini_value(&saved, INI_SECTION, "ToggleJournal_0"),
            Some("Shift + Alt + Control + Keyboard::Button_F1")
        );
        let mut read = ActionKeys::default();
        read.load_from_config(&saved);
        assert_eq!(read.get(Action::ToggleJournal, 0), key);
    }

    /// `SaveToConfig` 0x00895980: a slot with no key is written as [`UNASSIGNED`] (`ToIniText` empty, `WriteIniString`
    /// 0x004E1CD0 writing the literal at 0x00BF4890 for it), over the file's key.
    #[test]
    fn save_to_config_0x00895980_writes_no_key_as_unassigned() {
        let mut keys = ActionKeys::default();
        assert!(keys.set_key(Action::ToggleJournal, 0, InputWord::NONE).is_some());
        let file = "[Key Bindings]\nToggleJournal_0=Keyboard::Button_J\n";
        let saved = keys.save_to_config(file);
        assert_eq!(ini_value(&saved, INI_SECTION, "ToggleJournal_0"), Some(UNASSIGNED));
    }

    /// `SaveToConfig` 0x00895980: each shown action's bits are cleared after its write (0x00895CC3), so a second save
    /// with nothing changed writes nothing.
    #[test]
    fn save_to_config_0x00895980_clears_the_bits_it_wrote() {
        let mut keys = ActionKeys::default();
        assert!(keys.set_key(Action::ToggleJournal, 0, InputWord::key(F1)).is_some());
        let saved = keys.save_to_config("");
        assert_eq!(keys.save_to_config(""), "", "nothing changed since");
        assert_eq!(keys.save_to_config(&saved), saved);
    }

    /// `SaveToConfig` 0x00895980: the actions given in code (+0x119, the test at 0x00895A30) are never written, whatever
    /// their keys.
    #[test]
    fn save_to_config_0x00895980_never_writes_the_actions_given_in_code() {
        let mut keys = ActionKeys::default();
        keys.set_default_key_bindings();
        assert_ne!(
            keys.get(Action::PerformPrimaryAction, 0),
            InputWord::NONE,
            "set in code"
        );
        let saved = keys.save_to_config("");
        for action in [Action::PerformPrimaryAction, Action::PerformSecondaryAction] {
            for slot in 0..2 {
                let label = format!("{}_{slot}", action.name());
                assert_eq!(ini_value(&saved, INI_SECTION, &label), None, "{label}");
            }
        }
        assert!(
            ini_value(&saved, INI_SECTION, "ToggleJournal_1").is_some(),
            "a shown slot is"
        );
    }

    /// `SaveToConfig` 0x00895980 through `WritePrivateProfileStringW`: a written key replaces its line, and the file's
    /// other keys and sections stay as they were.
    #[test]
    fn save_to_config_0x00895980_keeps_the_rest_of_the_file() {
        let mut keys = ActionKeys::default();
        assert!(keys.set_key(Action::ToggleJournal, 0, InputWord::key(F1)).is_some());
        let file = "[Other]\nToggleJournal_0=x\n[Key Bindings]\nToggleJournal_0=Keyboard::Button_J\nSomething=y\n";
        let saved = keys.save_to_config(file);
        assert_eq!(
            ini_value(&saved, INI_SECTION, "ToggleJournal_0"),
            Some("Keyboard::Button_F1")
        );
        assert_eq!(ini_value(&saved, INI_SECTION, "Something"), Some("y"));
        assert_eq!(ini_value(&saved, "Other", "ToggleJournal_0"), Some("x"));
        assert_eq!(saved.matches("ToggleJournal_0=").count(), 2, "replaced, not added");
    }

    /// The fixtures' keys, each a name the tables know.
    fn ini_keys() -> [InputWord; 3] {
        let keys = ["Keyboard::Button_F1", "Keyboard::Button_F2", "Keyboard::Button_F3"].map(parse);
        assert!(keys.iter().all(|k| !k.is_none()), "the fixture's keys parse");
        keys
    }

    /// `LoadFromConfig` 0x00895580: `<Action>_0` is slot 0's key and `<Action>_1` slot 1's, in "Key Bindings"
    /// (`GroupedInputs::SetKey` at 0x00895783 and 0x008958AA).
    #[test]
    fn load_from_config_0x00895580_reads_each_slot_under_its_label() {
        let [f1, f2, _] = ini_keys();
        let mut keys = ActionKeys::default();
        keys.load_from_config(
            "[Key Bindings]\nToggleJournal_0=Keyboard::Button_F1\nToggleJournal_1=Keyboard::Button_F2\n",
        );
        assert_eq!(keys.get(Action::ToggleJournal, 0), f1);
        assert_eq!(keys.get(Action::ToggleJournal, 1), f2);
        let mut other = ActionKeys::default();
        other.load_from_config("[Other]\nToggleJournal_0=Keyboard::Button_F1\n");
        assert_eq!(other.get(Action::ToggleJournal, 0), InputWord::NONE, "another section");
    }

    /// `LoadFromConfig` 0x00895580: the actions given in code (+0x119, the test at 0x00895620) are passed over, their
    /// keys left and the file's key not taken from its holder.
    #[test]
    fn load_from_config_0x00895580_passes_over_the_actions_given_in_code() {
        let [f1, _, _] = ini_keys();
        let mut keys = ActionKeys::default();
        assert!(keys.set_key(Action::SwapWeaponSets, 0, f1).is_some());
        keys.load_from_config("[Key Bindings]\nPerformPrimaryAction_0=Keyboard::Button_F1\n");
        assert_eq!(keys.get(Action::PerformPrimaryAction, 0), InputWord::NONE);
        assert_eq!(keys.get(Action::SwapWeaponSets, 0), f1, "not taken");
    }

    /// `LoadFromConfig` 0x00895580: a slot whose entry is absent or empty (`ReadIniString` 0x004E1BF0 false for a zero
    /// length) keeps its key, and stays marked changed.
    #[test]
    fn load_from_config_0x00895580_keeps_a_slot_the_file_lacks() {
        let [f1, f2, _] = ini_keys();
        let mut keys = ActionKeys::default();
        assert!(keys.set_key(Action::ToggleJournal, 0, f1).is_some());
        assert!(keys.set_key(Action::ToggleJournal, 1, f2).is_some());
        keys.load_from_config("[Key Bindings]\nToggleJournal_0=\n");
        assert_eq!(keys.get(Action::ToggleJournal, 0), f1, "empty");
        assert_eq!(keys.get(Action::ToggleJournal, 1), f2, "absent");
        let saved = keys.save_to_config("");
        assert_eq!(
            ini_value(&saved, INI_SECTION, "ToggleJournal_0"),
            Some("Keyboard::Button_F1")
        );
        assert_eq!(
            ini_value(&saved, INI_SECTION, "ToggleJournal_1"),
            Some("Keyboard::Button_F2")
        );
    }

    /// `LoadFromConfig` 0x00895580: `(UNASSIGNED)` reads as the empty text (`ReadIniString` 0x004E1C8B) but is present:
    /// the slot gets no key, and its changed bit is clear.
    #[test]
    fn load_from_config_0x00895580_reads_unassigned_as_no_key() {
        let [f1, _, _] = ini_keys();
        let mut keys = ActionKeys::default();
        assert!(keys.set_key(Action::ToggleJournal, 0, f1).is_some());
        keys.load_from_config(&format!("[Key Bindings]\nToggleJournal_0={UNASSIGNED}\n"));
        assert_eq!(keys.get(Action::ToggleJournal, 0), InputWord::NONE);
        let saved = keys.save_to_config("");
        assert_eq!(
            ini_value(&saved, INI_SECTION, "ToggleJournal_0"),
            None,
            "the file had it"
        );
        assert_eq!(ini_value(&saved, INI_SECTION, "ToggleJournal_1"), Some(UNASSIGNED));
    }

    /// `LoadFromConfig` 0x00895580: the file's key is taken from every action that held it (`TakeKey` at 0x0089573A and
    /// 0x00895863) before it is set.
    #[test]
    fn load_from_config_0x00895580_takes_the_key_from_its_holder() {
        let [f1, f2, _] = ini_keys();
        let mut keys = ActionKeys::default();
        assert!(keys.set_key(Action::ToggleMap, 1, f1).is_some());
        assert!(keys.set_key(Action::SwapWeaponSets, 0, f2).is_some());
        keys.load_from_config(
            "[Key Bindings]\nToggleJournal_0=Keyboard::Button_F1\nToggleJournal_1=Keyboard::Button_F2\n",
        );
        assert_eq!(keys.get(Action::ToggleMap, 1), InputWord::NONE);
        assert_eq!(keys.get(Action::SwapWeaponSets, 0), InputWord::NONE);
        assert_eq!(keys.get(Action::ToggleJournal, 0), f1);
        assert_eq!(keys.get(Action::ToggleJournal, 1), f2);
    }

    /// `LoadFromConfig` 0x00895580: each shown action's changed bits are set to the slots the file lacks (0x0089578A,
    /// 0x008958B1, stored at 0x008958DF), not ORed: a slot changed before and read from the file is no longer changed.
    #[test]
    fn load_from_config_0x00895580_marks_changed_only_the_slots_the_file_lacks() {
        let [f1, f2, _] = ini_keys();
        let mut keys = ActionKeys::default();
        assert!(keys.set_key(Action::ToggleJournal, 0, f1).is_some());
        assert!(keys.set_key(Action::ToggleJournal, 1, f2).is_some());
        keys.load_from_config("[Key Bindings]\nToggleJournal_1=Keyboard::Button_F3\n");
        let saved = keys.save_to_config("");
        assert_eq!(
            ini_value(&saved, INI_SECTION, "ToggleJournal_0"),
            Some("Keyboard::Button_F1")
        );
        assert_eq!(
            ini_value(&saved, INI_SECTION, "ToggleJournal_1"),
            None,
            "the file had it"
        );
    }

    /// `LoadFromConfig` 0x00895580: the bits are stored once per action, as the loop reaches it (0x008958DF), so a key
    /// a later action's slot takes from an earlier action leaves the earlier one's slot marked changed.
    #[test]
    fn load_from_config_0x00895580_leaves_changed_a_slot_taken_by_a_later_action() {
        let [f1, f2, f3] = ini_keys();
        let mut keys = ActionKeys::default();
        let swap = Action::ALL.iter().position(|a| *a == Action::SwapWeaponSets);
        let journal = Action::ALL.iter().position(|a| *a == Action::ToggleJournal);
        assert!(swap < journal, "the fixture's earlier action");
        keys.load_from_config(
            "[Key Bindings]\nSwapWeaponSets_0=Keyboard::Button_F1\nSwapWeaponSets_1=Keyboard::Button_F2\n\
             ToggleJournal_0=Keyboard::Button_F1\nToggleJournal_1=Keyboard::Button_F3\n",
        );
        assert_eq!(keys.get(Action::SwapWeaponSets, 0), InputWord::NONE);
        assert_eq!(keys.get(Action::SwapWeaponSets, 1), f2);
        assert_eq!(keys.get(Action::ToggleJournal, 0), f1);
        assert_eq!(keys.get(Action::ToggleJournal, 1), f3);
        let saved = keys.save_to_config("");
        assert_eq!(
            ini_value(&saved, INI_SECTION, "SwapWeaponSets_0"),
            Some(UNASSIGNED),
            "taken after its store"
        );
        assert_eq!(ini_value(&saved, INI_SECTION, "SwapWeaponSets_1"), None);
        assert_eq!(ini_value(&saved, INI_SECTION, "ToggleJournal_0"), None);
        assert_eq!(ini_value(&saved, INI_SECTION, "ToggleJournal_1"), None);
    }

    /// `ClearKeys` 0x00893D70 (the CALL at 0x006E9546 of `SetDefaultKeyBindings` 0x006E9510): every action's two slots
    /// set to no key first, so a key the defaults do not give is held by no action after, and a slot the defaults do not
    /// set is none.
    #[test]
    fn clear_keys_0x00893d70_leaves_no_key_the_defaults_do_not_give() {
        let odd = InputWord::key(F1).with(Modifiers::SHIFT | Modifiers::CTRL | Modifiers::ALT);
        assert!(
            DEFAULT_KEYS.iter().all(|(_, key, _)| *key != odd),
            "the fixture's key is no default"
        );
        let defaulted = |action: Action, slot: usize| {
            DEFAULT_KEYS.iter().any(|(a, _, s)| *a == action && *s == slot)
                || matches!(
                    (action, slot),
                    (Action::PerformPrimaryAction | Action::PerformSecondaryAction, 0)
                )
        };
        let mut keys = ActionKeys::default();
        assert!(keys.set_key(Action::ToggleJournal, 1, odd).is_some());
        assert!(keys.set_key(Action::SwapWeaponSets, 1, InputWord::key(J)).is_some());
        keys.set_default_key_bindings();
        let mut bare = 0;
        for action in Action::ALL {
            for slot in 0..2 {
                assert_ne!(keys.get(action, slot), odd, "{action:?} {slot}");
                if !defaulted(action, slot) {
                    assert_eq!(keys.get(action, slot), InputWord::NONE, "{action:?} {slot}");
                    bare += 1;
                }
            }
        }
        assert!(bare > 0, "some slot has no default");
    }

    /// `ClearKeys` 0x00893D70: every action's two slots are marked changed (`GroupedInputs::SetKey` 0x00893A40, +0x138
    /// `|= 1 << slot`), so the save after the defaults writes every shown action's both slots, those without a default
    /// `(UNASSIGNED)`.
    #[test]
    fn clear_keys_0x00893d70_marks_every_slot_changed() {
        let mut keys = ActionKeys::default();
        let cleared = keys.save_to_config("");
        assert!(
            ini_value(&cleared, INI_SECTION, "ToggleJournal_1").is_none(),
            "nothing changed yet"
        );
        keys.set_default_key_bindings();
        let written = keys.save_to_config("");
        let defaulted = |action: Action, slot: usize| DEFAULT_KEYS.iter().any(|(a, _, s)| *a == action && *s == slot);
        for action in Action::ALL.iter().copied().filter(|a| !a.flags().1) {
            for slot in 0..2 {
                let label = format!("{}_{slot}", action.name());
                let value = ini_value(&written, INI_SECTION, &label);
                assert!(value.is_some(), "{label} written");
                if !defaulted(action, slot) {
                    assert_eq!(value, Some(UNASSIGNED), "{label}");
                }
            }
        }
    }

    /// `ResetKeys` 0x006EA9F0 then `LoadFromConfig` 0x00895580: a keymap row's key goes over the default's, the debug
    /// teleport's row is passed over, and the ini's key is taken from the action that held it; an empty ini value leaves
    /// the key as it was (0x0089571F) and `(UNASSIGNED)` clears it.
    #[test]
    fn load_takes_the_keymap_over_the_defaults_and_the_ini_over_both() {
        let row = |label: &str, text: &str| (label.to_owned(), text.to_owned());
        let keymap = [
            row("ToggleMap_0", "Keyboard::Button_F9"),
            row("TeleportPlayer--DEBUG_0", "Keyboard::Button_F10"),
        ];
        let f9 = parse("Keyboard::Button_F9");
        assert!(!f9.is_none(), "the fixture's key has a name the tables know");
        let keys = ActionKeys::load(keymap.clone(), None);
        assert_eq!(keys.get(Action::ToggleMap, 0), f9);
        let ini = "[Key Bindings]\nToggleJournal_0=Keyboard::Button_F9\nToggleMap_1=\nToggleJournal_1=(UNASSIGNED)\n";
        let with_ini = ActionKeys::load(keymap, Some(ini));
        assert_eq!(with_ini.get(Action::ToggleJournal, 0), f9);
        assert_eq!(
            with_ini.get(Action::ToggleMap, 0),
            InputWord::NONE,
            "taken from the map's action"
        );
        assert_eq!(
            with_ini.get(Action::ToggleMap, 1),
            keys.get(Action::ToggleMap, 1),
            "an empty value"
        );
        assert_eq!(with_ini.get(Action::ToggleJournal, 1), InputWord::NONE);
    }

    /// `IsDown` 0x00892340 through the gate: an input the groups bar is neither down nor answers its pair.
    #[test]
    fn a_barred_input_is_not_down_and_has_no_pair() {
        let bindings = Bindings::build(&ActionKeys::default());
        let held = Held::default();
        let devices = Devices {
            cursor: (640, 360),
            ..devices(&held, Modifiers::NONE)
        };
        let open = bindings.read(&devices, |_| true);
        assert!(
            open.pairs.contains(&(NumberedInput::CursorPosition, (640, 360))),
            "{:?}",
            open.pairs
        );
        let barred = bindings.read(&devices, |input| input != NumberedInput::CursorPosition);
        assert!(
            barred
                .pairs
                .iter()
                .all(|(input, _)| *input != NumberedInput::CursorPosition)
        );
        assert!(open.down.is_empty() && barred.down.is_empty(), "nothing is held");
    }

    /// Fixture: `MoveCameraRight`'s bindings with the scancode 0x20 in slot 0 and, if given, a second key in slot 1.
    fn camera_right(second: Option<InputWord>) -> Bindings {
        let mut keys = ActionKeys::default();
        assert!(keys.set_key(Action::MoveCameraRight, 0, InputWord::key(0x20)).is_some());
        if let Some(second) = second {
            assert!(keys.set_key(Action::MoveCameraRight, 1, second).is_some());
        }
        Bindings::build(&keys)
    }

    /// Fixture: whether `input` is down with `keys` held and no modifiers.
    fn input_down(bindings: &Bindings, keys: Vec<u16>, input: NumberedInput) -> bool {
        let held = Held {
            keys,
            ..Held::default()
        };
        down_with(bindings, &held, Modifiers::NONE, input)
    }

    /// `AddInputMapping` (0x00894C40): two bindings are appended to the input (`AppendBinding` 0x00892210, CALLs at
    /// 0x00894C60 and 0x00894C7E) and tied to the action's slot 0 and slot 1 (`AddInputBindingEntries` 0x008944E0), so
    /// the input is down while either slot's key is, and not with neither.
    #[test]
    fn add_input_mapping_0x00894c40_drives_the_input_by_both_of_the_actions_keys() {
        let bindings = camera_right(Some(InputWord::key(0x21)));
        assert!(
            input_down(&bindings, vec![0x20], NumberedInput::MoveCameraRight),
            "slot 0"
        );
        assert!(
            input_down(&bindings, vec![0x21], NumberedInput::MoveCameraRight),
            "slot 1"
        );
        assert!(
            !input_down(&bindings, vec![0x22], NumberedInput::MoveCameraRight),
            "no slot's key"
        );
    }

    /// `AddInputMapping` (0x00894C40): the bindings start with no key (the 0 stored at 0x00894C51 and 0x00894C6F), and a
    /// slot left empty is never down, whatever is held.
    #[test]
    fn add_input_mapping_0x00894c40_an_empty_slot_is_never_down() {
        let bindings = Bindings::build(&ActionKeys::default());
        let held = Held {
            keys: vec![0x20, 0x21, 0x2A],
            buttons: vec![mouse::LEFT],
        };
        for m in Modifiers::every() {
            assert!(!down_with(&bindings, &held, m, NumberedInput::MoveCameraRight), "{m:?}");
        }
        let one = camera_right(None);
        assert!(
            !input_down(&one, vec![0x21], NumberedInput::MoveCameraRight),
            "slot 1 empty"
        );
    }

    /// `AddInputMapping` (0x00894C40): each call appends the action's bindings to its input after those it has, so an
    /// action mapped to two inputs (`HighlightObjects`, `ObjectGlowEnabled` then `DisplayHealthBarFloaties`) drives both,
    /// and neither mapping takes the other's place.
    #[test]
    fn add_input_mapping_0x00894c40_appends_to_each_input_mapped() {
        let mut keys = ActionKeys::default();
        assert!(
            keys.set_key(Action::HighlightObjects, 0, InputWord::key(0x20))
                .is_some()
        );
        let bindings = Bindings::build(&keys);
        assert!(input_down(&bindings, vec![0x20], NumberedInput::ObjectGlowEnabled));
        assert!(input_down(
            &bindings,
            vec![0x20],
            NumberedInput::DisplayHealthBarFloaties
        ));
    }

    /// `AddInputMapping` (0x00894C40): the action holds the bindings' indices (`AddInputBindingEntries` 0x008944E0), so
    /// the input follows the action's keys: a key changed in a slot drives the input in the old one's place, and a key
    /// taken by another action (`TakeKey` 0x00893BA0) leaves the binding empty.
    #[test]
    fn add_input_mapping_0x00894c40_follows_the_actions_keys() {
        let mut keys = ActionKeys::default();
        assert!(keys.set_key(Action::MoveCameraRight, 0, InputWord::key(0x20)).is_some());
        assert!(keys.set_key(Action::MoveCameraRight, 0, InputWord::key(0x21)).is_some());
        let changed = Bindings::build(&keys);
        assert!(input_down(&changed, vec![0x21], NumberedInput::MoveCameraRight));
        assert!(!input_down(&changed, vec![0x20], NumberedInput::MoveCameraRight));

        assert!(keys.set_key(Action::MoveCameraLeft, 0, InputWord::key(0x21)).is_some());
        let taken = Bindings::build(&keys);
        assert!(!input_down(&taken, vec![0x21], NumberedInput::MoveCameraRight));
        assert!(input_down(&taken, vec![0x21], NumberedInput::MoveCameraLeft));
    }

    /// `IsDown` 0x00892340: an input the groups bar (`AllowsInput` 0x0088EDE0 false, the return at 0x00892360) is not
    /// down even with its key held.
    #[test]
    fn is_down_0x00892340_a_barred_input_is_not_down_though_held() {
        let bindings = camera_right(None);
        let held = Held {
            keys: vec![0x20],
            ..Held::default()
        };
        let devices = devices(&held, Modifiers::NONE);
        assert!(
            bindings
                .read(&devices, |_| true)
                .down
                .contains(&NumberedInput::MoveCameraRight)
        );
        let barred = bindings.read(&devices, |input| input != NumberedInput::MoveCameraRight);
        assert!(!barred.down.contains(&NumberedInput::MoveCameraRight));
    }

    /// `IsDown` 0x00892340: any one binding down makes the input down, whichever it is (0x008924C0); one that is up does
    /// not clear it.
    #[test]
    fn is_down_0x00892340_any_binding_down_is_enough() {
        let bindings = camera_right(Some(InputWord::key(0x21)));
        for key in [0x20, 0x21] {
            let held = Held {
                keys: vec![key],
                ..Held::default()
            };
            let frame = bindings.read(&devices(&held, Modifiers::NONE), |_| true);
            assert!(frame.down.contains(&NumberedInput::MoveCameraRight), "key {key:#x}");
        }
    }

    /// `IsDown` 0x00892340: a single-key binding is down when its key's state answers true, the key held with exactly
    /// the word's modifiers (`GetInputState` 0x0087DA50, `FUN_008973f0` at 0x008924B0).
    #[test]
    fn is_down_0x00892340_a_single_key_needs_its_key_with_exactly_its_modifiers() {
        let bindings = camera_right(Some(InputWord::key(0x20).with(Modifiers::SHIFT)));
        let held = Held {
            keys: vec![0x20],
            ..Held::default()
        };
        let down = |modifiers| {
            bindings
                .read(&devices(&held, modifiers), |_| true)
                .down
                .contains(&NumberedInput::MoveCameraRight)
        };
        assert!(down(Modifiers::NONE), "slot 0's plain key");
        assert!(down(Modifiers::SHIFT), "slot 1's Shift with it");
        assert!(!down(Modifiers::CTRL), "no binding names Ctrl");
    }

    /// `IsDown` 0x00892340: a binding with no key (0, the compare at 0x00892482) is skipped, even where a word of no
    /// code would answer the modifiers held.
    #[test]
    fn is_down_0x00892340_a_binding_with_no_key_is_not_down() {
        let bindings = Bindings::build(&ActionKeys::default());
        let held = Held {
            keys: vec![0x20],
            ..Held::default()
        };
        let frame = bindings.read(&devices(&held, Modifiers::NONE), |_| true);
        assert!(
            !frame.down.contains(&NumberedInput::MoveCameraRight),
            "{:?}",
            frame.down
        );
    }

    /// `IsDown` 0x00892340: a chord (the flag at binding +9) is down only with both its keys answering true
    /// (0x0089245E and 0x008924B0): `LookAndRunForward`'s two mouse buttons, under any modifiers.
    #[test]
    fn is_down_0x00892340_a_chord_needs_both_keys() {
        let bindings = Bindings::build(&ActionKeys::default());
        let down = |buttons: Vec<u16>, modifiers| {
            let held = Held {
                buttons,
                ..Held::default()
            };
            bindings
                .read(&devices(&held, modifiers), |_| true)
                .down
                .contains(&NumberedInput::LookAndRunForward)
        };
        assert!(!down(vec![mouse::LEFT], Modifiers::NONE));
        assert!(!down(vec![mouse::RIGHT], Modifiers::NONE));
        assert!(down(vec![mouse::LEFT, mouse::RIGHT], Modifiers::NONE));
        assert!(down(vec![mouse::LEFT, mouse::RIGHT], Modifiers::SHIFT));
    }

    /// `IsDown` 0x00892340: an input with no bindings is not down (false at 0x0089238A, the loop over at once).
    #[test]
    fn is_down_0x00892340_an_input_with_no_bindings_is_not_down() {
        let held = Held {
            keys: vec![0x20],
            buttons: vec![mouse::LEFT, mouse::RIGHT],
        };
        let frame = Bindings::default().read(&devices(&held, Modifiers::NONE), |_| true);
        assert!(frame.down.is_empty());
    }

    /// `IsDown` 0x00892340: a key the devices leave unanswered (a keyboard key up, the state's tag left at 3 by
    /// `FUN_008973e0`) is not down (`FUN_008973f0` false for tag 3), though the modifiers held match the word's.
    #[test]
    fn is_down_0x00892340_an_unanswered_key_is_not_down() {
        let bindings = camera_right(None);
        let held = Held::default();
        let frame = bindings.read(&devices(&held, Modifiers::NONE), |_| true);
        assert!(!frame.down.contains(&NumberedInput::MoveCameraRight));
    }

    /// Fixture: a scancode.
    const FIRST_KEY: u16 = 0x1E;
    /// Fixture: another scancode.
    const SECOND_KEY: u16 = 0x30;
    /// `EmitKeyReleases` 0x0087F210 at 0x0087F242 with `EmitKeyPresses` 0x0087F2A0: every release under the old modifiers comes
    /// before any press under the new: R(k1) R(k2) P(k1) P(k2).
    #[test]
    fn emit_key_releases_0x0087f210_queues_all_releases_before_the_presses() {
        let (k1, k2) = (InputWord::key(FIRST_KEY), InputWord::key(SECOND_KEY));
        let held = emit_key_releases([SECOND_KEY, FIRST_KEY]);
        let events = modifier_change_events(&held, Modifiers::NONE, Modifiers::SHIFT);
        let at = |word: InputWord, trigger| Event { word, trigger };
        assert_eq!(
            events,
            vec![
                at(k1.with(Modifiers::NONE), Trigger::Release),
                at(k2.with(Modifiers::NONE), Trigger::Release),
                at(k1.with(Modifiers::SHIFT), Trigger::Press),
                at(k2.with(Modifiers::SHIFT), Trigger::Press),
            ]
        );
    }

    /// The releases `EmitKeyReleases` 0x0087F210 queues under these old modifiers, through its caller's pair.
    fn releases(down: &[u16], old: Modifiers) -> Vec<Event> {
        modifier_change_events(&emit_key_releases(down.iter().copied()), old, Modifiers::NONE)
            .into_iter()
            .filter(|e| e.trigger == Trigger::Release)
            .collect()
    }

    /// `EmitKeyReleases` 0x0087F210: a held key's release is the keyboard word of its scancode with the old modifiers
    /// ORed in (`MakeKeyboard` 0x00880570), state 0x10000 (0x0087F24F).
    #[test]
    fn emit_key_releases_0x0087f210_releases_a_held_key_under_the_old_modifiers() {
        let ctrl_alt = Modifiers::CTRL | Modifiers::ALT;
        let events = releases(&[FIRST_KEY], ctrl_alt);
        assert_eq!(
            events,
            vec![Event {
                word: InputWord::key(FIRST_KEY).with(ctrl_alt),
                trigger: Trigger::Release,
            }]
        );
        assert_eq!(events[0].word.0, 0x1000_0000 | 0x0060_0000 | u32::from(FIRST_KEY));
        assert_eq!(events[0].word.device(), Some(Device::Keyboard));
    }

    /// `EmitKeyReleases` 0x0087F210: the pass walks the scancodes from 0 up (0x0087F286), so the releases come in
    /// scancode order, whatever order the keys are handed in.
    #[test]
    fn emit_key_releases_0x0087f210_walks_the_scancodes_upward() {
        let words = emit_key_releases([0xD1, 0x02, SECOND_KEY, 0x9C, FIRST_KEY]);
        assert_eq!(
            words,
            [0x02, FIRST_KEY, SECOND_KEY, 0x9C, 0xD1].map(InputWord::key).to_vec()
        );
        let codes: Vec<u16> = releases(&[0xD1, SECOND_KEY, 0x02], Modifiers::NONE)
            .iter()
            .map(|e| e.word.code())
            .collect();
        assert_eq!(codes, vec![0x02, SECOND_KEY, 0xD1]);
    }

    /// `EmitKeyReleases` 0x0087F210: the six modifier keys are skipped even while down (`IsModifierScancode`
    /// 0x0087DF60, 0x0087F230): Shift 0x36/0x2A, Alt 0xB8/0x38, Ctrl 0x9D/0x1D.
    #[test]
    fn emit_key_releases_0x0087f210_skips_the_modifier_keys() {
        assert_eq!(MODIFIER_SCANCODES, [0x36, 0x2A, 0xB8, 0x38, 0x9D, 0x1D]);
        assert!(emit_key_releases(MODIFIER_SCANCODES).is_empty());
        let mut down = MODIFIER_SCANCODES.to_vec();
        down.push(FIRST_KEY);
        assert_eq!(emit_key_releases(down), vec![InputWord::key(FIRST_KEY)]);
        // Their neighbours are plain keys.
        assert_eq!(emit_key_releases([0x1C, 0x1E, 0x29, 0x2B, 0x37, 0x39]).len(), 6);
    }

    /// `EmitKeyReleases` 0x0087F210: a key up queues nothing (0x0087F240); none down, or modifiers alone, no event.
    #[test]
    fn emit_key_releases_0x0087f210_queues_nothing_for_no_key_down() {
        assert!(emit_key_releases([]).is_empty());
        assert!(releases(&[], Modifiers::SHIFT).is_empty());
        assert!(modifier_change_events(&emit_key_releases([0x2A, 0x1D]), Modifiers::NONE, Modifiers::SHIFT).is_empty());
    }

    /// `EmitKeyReleases` 0x0087F210: the pass visits each scancode once, so a key down is released once however often
    /// it is handed in.
    #[test]
    fn emit_key_releases_0x0087f210_releases_each_key_once() {
        let events = releases(&[FIRST_KEY, SECOND_KEY, FIRST_KEY, FIRST_KEY], Modifiers::SHIFT);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].word, InputWord::key(FIRST_KEY).with(Modifiers::SHIFT));
        assert_eq!(events[1].word, InputWord::key(SECOND_KEY).with(Modifiers::SHIFT));
    }

    /// `PollKeyboard` 0x0087FCF0 runs `EmitKeyReleases` 0x0087F210 then `EmitKeyPresses` 0x0087F2A0, both walking the
    /// scancodes up: the presses repeat the releases' keys in the same order, under the new modifiers.
    #[test]
    fn emit_key_releases_0x0087f210_and_the_presses_walk_the_same_keys() {
        let held = emit_key_releases([0xC8, SECOND_KEY, 0x2A, FIRST_KEY]);
        let events = modifier_change_events(&held, Modifiers::SHIFT, Modifiers::NONE);
        let (released, pressed) = events.split_at(3);
        assert!(
            released
                .iter()
                .all(|e| e.trigger == Trigger::Release && e.word.modifiers() == Modifiers::SHIFT)
        );
        assert!(
            pressed
                .iter()
                .all(|e| e.trigger == Trigger::Press && e.word.modifiers() == Modifiers::NONE)
        );
        let codes = |events: &[Event]| events.iter().map(|e| e.word.code()).collect::<Vec<_>>();
        assert_eq!(codes(released), vec![FIRST_KEY, SECOND_KEY, 0xC8]);
        assert_eq!(codes(pressed), codes(released));
    }

    /// The presses `EmitKeyPresses` 0x0087F2A0 queues under these new modifiers, through its caller's pair.
    fn presses(down: &[u16], new: Modifiers) -> Vec<Event> {
        modifier_change_events(&emit_key_releases(down.iter().copied()), Modifiers::NONE, new)
            .into_iter()
            .filter(|e| e.trigger == Trigger::Press)
            .collect()
    }

    /// `EmitKeyPresses` 0x0087F2A0: a held key's press is the keyboard word of its scancode with the new modifiers
    /// ORed in (`MakeKeyboard` 0x00880570), state 0x20000 (0x0087F2DF).
    #[test]
    fn emit_key_presses_0x0087f2a0_presses_a_held_key_under_the_new_modifiers() {
        let shift_alt = Modifiers::SHIFT | Modifiers::ALT;
        let events = presses(&[FIRST_KEY], shift_alt);
        assert_eq!(
            events,
            vec![Event {
                word: InputWord::key(FIRST_KEY).with(shift_alt),
                trigger: Trigger::Press,
            }]
        );
        assert_eq!(events[0].word.0, 0x1000_0000 | 0x0050_0000 | u32::from(FIRST_KEY));
    }

    /// `EmitKeyPresses` 0x0087F2A0: the pass walks the scancodes from 0 up (0x0087F316), so the presses come in
    /// scancode order, whatever order the keys are handed in.
    #[test]
    fn emit_key_presses_0x0087f2a0_walks_the_scancodes_upward() {
        let codes: Vec<u16> = presses(&[0xD1, SECOND_KEY, 0x02, 0x9C, FIRST_KEY], Modifiers::CTRL)
            .iter()
            .map(|e| e.word.code())
            .collect();
        assert_eq!(codes, vec![0x02, FIRST_KEY, SECOND_KEY, 0x9C, 0xD1]);
    }

    /// `EmitKeyPresses` 0x0087F2A0: the six modifier keys are not pressed by the pass even while down
    /// (`IsModifierScancode` 0x0087DF60, 0x0087F2C0).
    #[test]
    fn emit_key_presses_0x0087f2a0_skips_the_modifier_keys() {
        assert!(presses(&MODIFIER_SCANCODES, Modifiers::SHIFT).is_empty());
        let mut down = MODIFIER_SCANCODES.to_vec();
        down.push(SECOND_KEY);
        let events = presses(&down, Modifiers::SHIFT);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].word, InputWord::key(SECOND_KEY).with(Modifiers::SHIFT));
    }

    /// `EmitKeyPresses` 0x0087F2A0: a key up queues nothing (0x0087F2D0); none down, no press.
    #[test]
    fn emit_key_presses_0x0087f2a0_queues_nothing_for_no_key_down() {
        assert!(presses(&[], Modifiers::ALT).is_empty());
        assert!(presses(&[0x38, 0xB8], Modifiers::ALT).is_empty());
    }

    /// `EmitKeyPresses` 0x0087F2A0: the pass visits each scancode once, so a key down is pressed once.
    #[test]
    fn emit_key_presses_0x0087f2a0_presses_each_key_once() {
        let events = presses(&[SECOND_KEY, SECOND_KEY, FIRST_KEY, SECOND_KEY], Modifiers::NONE);
        assert_eq!(
            events.iter().map(|e| e.word).collect::<Vec<_>>(),
            vec![InputWord::key(FIRST_KEY), InputWord::key(SECOND_KEY)]
        );
    }

    /// `PollKeyboard` 0x0087FCF0 calls `EmitKeyPresses` 0x0087F2A0 straight after `EmitKeyReleases` 0x0087F210 over the
    /// same key state: every press follows every release, and the n-th press is the n-th release's key with only the
    /// trigger and the modifiers changed.
    #[test]
    fn emit_key_presses_0x0087f2a0_follow_the_releases_key_for_key() {
        let held = emit_key_releases([0xC8, FIRST_KEY, 0x1D, SECOND_KEY]);
        let events = modifier_change_events(&held, Modifiers::CTRL, Modifiers::CTRL | Modifiers::SHIFT);
        assert_eq!(events.len(), 6);
        let (released, pressed) = events.split_at(3);
        assert!(released.iter().all(|e| e.trigger == Trigger::Release));
        assert!(pressed.iter().all(|e| e.trigger == Trigger::Press));
        for (r, p) in released.iter().zip(pressed) {
            assert_eq!(p.word, r.word.with(Modifiers::CTRL | Modifiers::SHIFT));
            assert_eq!(r.word, p.word.with(Modifiers::CTRL));
        }
    }

    /// The mouse's held buttons as `EmitMouseButtonReleases` 0x0087F330 reads them: the eight codes from 0x0C, in
    /// button order, the first two swapped under `SwapMouseButtons`.
    fn held_buttons(swapped: bool) -> Vec<InputWord> {
        (mouse::LEFT..=LAST_MOUSE_BUTTON)
            .map(|code| InputWord::mouse(swapped_mouse_code(code, swapped)))
            .collect()
    }

    /// `EmitMouseButtonReleases` 0x0087F330 #1: a held button's release is the mouse word of its code with the old
    /// modifiers (state 0x10000, `MakeMouse` 0x00880590 ORing the code with them).
    #[test]
    fn emit_mouse_button_releases_releases_a_held_button_under_the_old_modifiers() {
        let events = modifier_change_events(&[InputWord::mouse(mouse::LEFT)], Modifiers::CTRL, Modifiers::NONE);
        let release = events[0];
        assert_eq!(release.trigger, Trigger::Release);
        assert_eq!(release.word.device(), Some(Device::Mouse));
        assert_eq!(release.word.code(), mouse::LEFT);
        assert_eq!(release.word.modifiers(), Modifiers::CTRL);
        assert_eq!(release.word, InputWord::mouse(mouse::LEFT).with(Modifiers::CTRL));
    }

    /// `EmitMouseButtonReleases` 0x0087F330 #2: a button not held queues nothing; none held, no event.
    #[test]
    fn emit_mouse_button_releases_queues_nothing_with_no_button_held() {
        assert!(modifier_change_events(&[], Modifiers::NONE, Modifiers::SHIFT).is_empty());
        let events = modifier_change_events(&[InputWord::mouse(mouse::MIDDLE)], Modifiers::NONE, Modifiers::SHIFT);
        let releases: Vec<_> = events.iter().filter(|e| e.trigger == Trigger::Release).collect();
        assert_eq!(releases.len(), 1);
        assert_eq!(releases[0].word.code(), mouse::MIDDLE);
    }

    /// `EmitMouseButtonReleases` 0x0087F330 #3: the releases go out in button order, codes 0x0C to 0x13.
    #[test]
    fn emit_mouse_button_releases_goes_in_button_order_from_0x0c_to_0x13() {
        let events = modifier_change_events(&held_buttons(false), Modifiers::SHIFT, Modifiers::NONE);
        let codes: Vec<u16> = events
            .iter()
            .filter(|e| e.trigger == Trigger::Release)
            .map(|e| e.word.code())
            .collect();
        assert_eq!(codes, vec![0x0C, 0x0D, 0x0E, 0x0F, 0x10, 0x11, 0x12, 0x13]);
    }

    /// `EmitMouseButtonReleases` 0x0087F330 #4: under `SwapMouseButtons` button 0 releases 0x0D and button 1 0x0C
    /// (`0x0C + option`, `0x0D - option`); the other six keep their codes.
    #[test]
    fn emit_mouse_button_releases_swaps_only_the_first_two_under_the_option() {
        let events = modifier_change_events(&held_buttons(true), Modifiers::SHIFT, Modifiers::NONE);
        let codes: Vec<u16> = events
            .iter()
            .filter(|e| e.trigger == Trigger::Release)
            .map(|e| e.word.code())
            .collect();
        assert_eq!(codes, vec![0x0D, 0x0C, 0x0E, 0x0F, 0x10, 0x11, 0x12, 0x13]);
        for code in mouse::MIDDLE..=LAST_MOUSE_BUTTON {
            assert_eq!(swapped_mouse_code(code, true), code);
        }
    }

    /// `EmitMouseButtonReleases` 0x0087F330 then `EmitMouseButtonPresses` 0x0087F5E0 (ReadMouse 0x0088005C, 0x00880069):
    /// every button's release under the old modifiers precedes any press under the new.
    #[test]
    fn emit_mouse_button_releases_precede_the_presses() {
        let (left, right) = (InputWord::mouse(mouse::LEFT), InputWord::mouse(mouse::RIGHT));
        let events = modifier_change_events(&[left, right], Modifiers::NONE, Modifiers::ALT);
        let at = |word: InputWord, trigger| Event { word, trigger };
        assert_eq!(
            events,
            vec![
                at(left.with(Modifiers::NONE), Trigger::Release),
                at(right.with(Modifiers::NONE), Trigger::Release),
                at(left.with(Modifiers::ALT), Trigger::Press),
                at(right.with(Modifiers::ALT), Trigger::Press),
            ]
        );
    }

    /// The eight modifier combinations, each by its bits (`MakeKeyboard` / `MakeMouse` ORs 0, 0x100000, 0x400000,
    /// 0x200000, 0x500000, 0x600000, 0x300000, 0x700000 into the code).
    const VARIANT_BITS: [u32; 8] = [
        0, 0x10_0000, 0x40_0000, 0x20_0000, 0x50_0000, 0x60_0000, 0x30_0000, 0x70_0000,
    ];

    fn sorted(words: Vec<InputWord>) -> Vec<u32> {
        let mut bits: Vec<u32> = words.into_iter().map(|w| w.0).collect();
        bits.sort_unstable();
        bits
    }

    /// 0x00892858: without the flag the key is bound once, as given, its modifiers kept.
    #[test]
    fn bind_with_modifier_variants_0x00892850_without_the_flag_binds_the_key_as_given() {
        for key in [
            InputWord(0x1000_00C7),
            InputWord(0x1010_0000),
            InputWord(0x2040_000D),
            InputWord(0x4000_0003),
        ] {
            assert_eq!(bind_with_modifier_variants(key, false), vec![key]);
        }
    }

    /// 0x00892B1A: with the flag a keyboard key is bound under all eight modifier combinations of its code.
    #[test]
    fn bind_with_modifier_variants_0x00892850_binds_a_key_under_every_modifier() {
        let mut want: Vec<u32> = VARIANT_BITS.iter().map(|m| 0x1000_001E | m).collect();
        want.sort_unstable();
        assert_eq!(sorted(bind_with_modifier_variants(InputWord(0x1000_001E), true)), want);
    }

    /// 0x0089289C: with the flag a mouse word is bound under the same eight combinations.
    #[test]
    fn bind_with_modifier_variants_0x00892850_binds_a_mouse_button_under_every_modifier() {
        let mut want: Vec<u32> = VARIANT_BITS.iter().map(|m| 0x2000_000E | m).collect();
        want.sort_unstable();
        assert_eq!(sorted(bind_with_modifier_variants(InputWord(0x2000_000E), true)), want);
    }

    /// 0x0089287F, 0x00892D64: with the flag an axis or a numbered-input word is still bound once, as given.
    #[test]
    fn bind_with_modifier_variants_0x00892850_binds_an_axis_or_numbered_word_once() {
        for key in [InputWord(0x3000_0001), InputWord(0x4000_0003)] {
            assert_eq!(bind_with_modifier_variants(key, true), vec![key]);
        }
    }

    /// Through `Bindings::build` and `IsDown`: the any-modifier Bind of FlyCamMoveLeft (0x1000001E) and of
    /// FlyCamDollyMode (the middle button) is down under every modifier held; up when the key is not.
    #[test]
    fn bind_with_modifier_variants_0x00892850_any_modifier_binds_are_down_whatever_is_held() {
        let bindings = Bindings::build(&ActionKeys::default());
        let key = Held {
            keys: vec![0x1E],
            ..Held::default()
        };
        let button = Held {
            buttons: vec![mouse::MIDDLE],
            ..Held::default()
        };
        for m in Modifiers::every() {
            let down = bindings.read(&devices(&key, m), |_| true).down;
            assert!(down.contains(&NumberedInput::FlyCamMoveLeft), "{m:?}");
            let down = bindings.read(&devices(&button, m), |_| true).down;
            assert!(down.contains(&NumberedInput::FlyCamDollyMode), "{m:?}");
            let none = Held::default();
            let down = bindings.read(&devices(&none, m), |_| true).down;
            assert!(!down.contains(&NumberedInput::FlyCamMoveLeft) && !down.contains(&NumberedInput::FlyCamDollyMode));
        }
    }

    /// Through `Bindings::build`: a Bind without the flag (ControlCameraIncreasePitch, 0x100000C7) is down only with
    /// no modifier held, the key's own.
    #[test]
    fn bind_with_modifier_variants_0x00892850_an_exact_bind_needs_its_own_modifiers() {
        let bindings = Bindings::build(&ActionKeys::default());
        let key = Held {
            keys: vec![0xC7],
            ..Held::default()
        };
        for m in Modifiers::every() {
            let down = bindings.read(&devices(&key, m), |_| true).down;
            assert_eq!(
                down.contains(&NumberedInput::ControlCameraIncreasePitch),
                m == Modifiers::NONE,
                "{m:?}"
            );
        }
    }

    /// 0x00893796: without the flag the pair is bound once, as given, each word with its own modifiers, first first.
    #[test]
    fn bind_pair_with_modifier_variants_0x00892dc0_without_the_flag_binds_the_pair_as_given() {
        let (first, second) = (InputWord(0x2010_000C), InputWord(0x2040_000D));
        assert_eq!(
            bind_pair_with_modifier_variants(first, second, false),
            vec![(first, second)]
        );
        let (x, y) = (InputWord(0x1000_001E), InputWord(0x2000_000D));
        assert_eq!(bind_pair_with_modifier_variants(x, y, false), vec![(x, y)]);
    }

    /// 0x00892E0E, 0x008932C6: with the flag a mouse or keyboard pair is bound under all eight combinations, the same
    /// modifiers on both words.
    #[test]
    fn bind_pair_with_modifier_variants_0x00892dc0_binds_the_pair_under_every_modifier() {
        for (first, second) in [
            (InputWord(0x2000_000C), InputWord(0x2000_000D)),
            (InputWord(0x1000_001E), InputWord(0x1000_0020)),
        ] {
            let mut got: Vec<(u32, u32)> = bind_pair_with_modifier_variants(first, second, true)
                .into_iter()
                .map(|(a, b)| (a.0, b.0))
                .collect();
            got.sort_unstable();
            let mut want: Vec<(u32, u32)> = VARIANT_BITS.iter().map(|m| (first.0 | m, second.0 | m)).collect();
            want.sort_unstable();
            assert_eq!(got, want);
        }
    }

    /// 0x00892DF0, 0x00893763: with the flag an axis or numbered-input first word binds the pair once, as given.
    #[test]
    fn bind_pair_with_modifier_variants_0x00892dc0_binds_an_axis_or_numbered_pair_once() {
        for (first, second) in [
            (InputWord(0x3000_0000), InputWord(0x3000_0001)),
            (InputWord(0x4000_0000), InputWord(0x4000_0001)),
        ] {
            assert_eq!(
                bind_pair_with_modifier_variants(first, second, true),
                vec![(first, second)]
            );
        }
    }

    /// `IsDown` 0x00892340 over the chord: LookAndRunForward (left and right button) is down only with both held,
    /// under any modifiers; one button alone is not enough.
    #[test]
    fn bind_pair_with_modifier_variants_0x00892dc0_the_chord_needs_both_words_down() {
        let bindings = Bindings::build(&ActionKeys::default());
        for m in Modifiers::every() {
            for (buttons, want) in [
                (vec![mouse::LEFT, mouse::RIGHT], true),
                (vec![mouse::LEFT], false),
                (vec![mouse::RIGHT], false),
                (vec![], false),
            ] {
                let held = Held {
                    buttons: buttons.clone(),
                    ..Held::default()
                };
                let down = bindings.read(&devices(&held, m), |_| true).down;
                assert_eq!(
                    down.contains(&NumberedInput::LookAndRunForward),
                    want,
                    "{m:?} {buttons:?}"
                );
            }
        }
    }

    /// `AxisPair` 0x00892670 reads the input's first binding: the chord's modifier-free variant, first word then
    /// second. With no modifier held, the left and right buttons answer in that order; under Shift that variant is up.
    #[test]
    fn bind_pair_with_modifier_variants_0x00892dc0_the_first_binding_is_the_modifier_free_pair() {
        let first = bind_pair_with_modifier_variants(InputWord(0x2000_000C), InputWord(0x2000_000D), true)[0];
        assert_eq!(first, (InputWord(0x2000_000C), InputWord(0x2000_000D)));
        let bindings = Bindings::build(&ActionKeys::default());
        let pair = |buttons: Vec<u16>, m| {
            let held = Held {
                buttons,
                ..Held::default()
            };
            bindings
                .read(&devices(&held, m), |_| true)
                .pairs
                .into_iter()
                .find(|(input, _)| *input == NumberedInput::LookAndRunForward)
                .map(|(_, v)| v)
        };
        assert_eq!(pair(vec![mouse::LEFT], Modifiers::NONE), Some((1, 0)));
        assert_eq!(pair(vec![mouse::RIGHT], Modifiers::NONE), Some((0, 1)));
        assert_eq!(pair(vec![mouse::LEFT, mouse::RIGHT], Modifiers::SHIFT), Some((0, 0)));
    }

    /// `AppendBinding` 0x00892210 and `AppendBindingPair` 0x008922A0 (0x00892DC0): the variants and the chord join the
    /// input's other bindings. FlyCamMoveForward is down by its
    /// key 0x11 under any modifier and, apart, by its left-and-right-button chord.
    #[test]
    fn bind_with_modifier_variants_0x00892850_appends_beside_the_inputs_other_bindings() {
        let bindings = Bindings::build(&ActionKeys::default());
        let key = Held {
            keys: vec![0x11],
            ..Held::default()
        };
        let chord = Held {
            buttons: vec![mouse::LEFT, mouse::RIGHT],
            ..Held::default()
        };
        for m in [Modifiers::NONE, Modifiers::SHIFT | Modifiers::ALT] {
            assert!(
                bindings
                    .read(&devices(&key, m), |_| true)
                    .down
                    .contains(&NumberedInput::FlyCamMoveForward)
            );
            assert!(
                bindings
                    .read(&devices(&chord, m), |_| true)
                    .down
                    .contains(&NumberedInput::FlyCamMoveForward)
            );
        }
    }
}
