//! Keys to the game's inputs and messages (DAOLib dev/INPUT.md, "Bindings", "Actions and their keys",
//! "`KeyBindings.ini` and the defaults"; the tables are tables.rs's):
//!
//! - **The actions' keys** ([`ActionKeys`]) as `ResetKeys` (0x006EA9F0) and `LoadKeyBindings` (0x00895580) make them:
//!   every key cleared, the defaults (0x006E9510), `keymap.gda` (table 292, the language's column or `EN-US`, its
//!   `TeleportPlayer--DEBUG` skipped), then the player's `KeyBindings.ini`, each of whose keys is taken from whatever
//!   action held it (`TakeKey` 0x00893BA0).
//! - **A key's messages** ([`Mapper`]): an action's message mappings under its two keys, and the fixed ones, looked up
//!   by the event's word with the modifiers held (the mapper's map +0x14) and, for an entry keyed without them, by the
//!   word without (+0x38); each message text is sent only if the groups on let it through (0x0087C950).
//! - **A numbered input's bindings** ([`Bindings`]): the fixed ones (a modifier-free one under every combination of
//!   Shift, Ctrl and Alt) and an action's input mappings under its keys. `IsDown` (0x00892340) is any of them down,
//!   a chord's both keys, and only if the groups let the input through.
//! - **A key down** (the state query, 0x0087E080, 0x0087E0E0): a keyboard key only with exactly its modifiers held (a
//!   word of modifiers alone answers whether exactly those are held); a mouse button whatever is held.

use super::modes::InputModes;
use super::tables::{Action, DEFAULT_KEYS, NumberedInput, REGISTRATIONS, Registration, Trigger};
use super::word::{Device, InputWord, Modifiers, mouse, mouse_code, scancode};
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;

/// Each action's two keys (`PrimaryMappedKey`, `SecondaryMappedKey`), [`InputWord::NONE`] for none.
#[derive(Resource, Clone, Debug, Default)]
pub struct ActionKeys(HashMap<Action, [InputWord; 2]>);

impl ActionKeys {
    /// The keys as the game starts with them: `ResetKeys`, then `LoadKeyBindings`.
    pub fn load(install: &daolib_sys::Index) -> Self {
        let mut keys = Self::default();
        // The defaults (0x006E9510).
        for (action, key, slot) in DEFAULT_KEYS {
            keys.set(*action, *slot, *key);
        }
        // keymap.gda (0x006EA9F0): the label less its last two characters is the action, `_0` or `_1` the slot. The
        // language's column is `en-us`'s, the one Paragon plays in (the exe falls back to it for a language without).
        for row in install.worksheet_rows(292).unwrap_or_default() {
            let cell = |column: &str| {
                install
                    .worksheet_cell(292, row, column)
                    .ok()
                    .and_then(|c| c.text().map(str::to_owned))
            };
            let Some(label) = cell("Label") else { continue };
            if label == "TeleportPlayer--DEBUG" {
                continue;
            }
            let text = cell("en-us").unwrap_or_default();
            if let Some((action, slot)) = action_slot(&label) {
                keys.set(action, slot, parse(&text));
            }
        }
        // KeyBindings.ini (0x00895580): each key present taken from any other action, then set; the hidden actions
        // (given in code) not read.
        if let Some(ini) =
            crate::ui::options::settings_file("KeyBindings.ini").and_then(|p| std::fs::read_to_string(p).ok())
        {
            for (label, value) in ini_section(&ini, "Key Bindings") {
                if let Some((action, slot)) = action_slot(label)
                    && !action.flags().1
                {
                    let key = if value == "(UNASSIGNED)" {
                        InputWord::NONE
                    } else {
                        parse(value)
                    };
                    keys.take(key);
                    keys.set(action, slot, key);
                }
            }
        }
        keys
    }

    /// The action's key in a slot (0 the primary, 1 the secondary).
    pub fn get(&self, action: Action, slot: usize) -> InputWord {
        self.0.get(&action).map_or(InputWord::NONE, |k| k[slot])
    }

    fn set(&mut self, action: Action, slot: usize, key: InputWord) {
        self.0.entry(action).or_default()[slot] = key;
    }

    /// `TakeKey` (0x00893BA0): the key cleared from every action that holds it.
    fn take(&mut self, key: InputWord) {
        if key.is_none() {
            return;
        }
        for k in self.0.values_mut().flatten() {
            if *k == key {
                *k = InputWord::NONE;
            }
        }
    }
}

/// `<Action>_<slot>` as keymap.gda and the ini name an action's key.
fn action_slot(label: &str) -> Option<(Action, usize)> {
    let (name, slot) = label.rsplit_once('_')?;
    let slot = match slot {
        "0" => 0,
        "1" => 1,
        _ => return None,
    };
    Action::ALL.iter().find(|a| a.name() == name).map(|a| (*a, slot))
}

/// An ini file's `key=value` lines in one section.
fn ini_section<'a>(ini: &'a str, section: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> + 'a {
    let mut current = "";
    ini.lines().filter_map(move |line| {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            current = name;
            return None;
        }
        let (key, value) = line.split_once('=')?;
        (current == section).then(|| (key.trim(), value.trim()))
    })
}

/// A key's text as the ini and keymap.gda write it (`Shift + Keyboard::Button_F1`), parsed as 0x008823C0 does: split
/// at `+`, each piece trimmed; every piece but the last a modifier (`shift`, `control`, `alt`, in any case and order;
/// anything else ignored); the last the key's name, matched exactly in the key names (0x00882680). An unknown name
/// is no key, its modifiers dropped.
pub fn parse(text: &str) -> InputWord {
    let pieces: Vec<&str> = text.split('+').map(str::trim).filter(|p| !p.is_empty()).collect();
    let Some((name, prefixes)) = pieces.split_last() else {
        return InputWord::NONE;
    };
    let Some(key) = super::tables::key_named(name) else {
        return InputWord::NONE;
    };
    let mut modifiers = Modifiers::NONE;
    for p in prefixes {
        match p.to_ascii_lowercase().as_str() {
            "shift" => modifiers |= Modifiers::SHIFT,
            "control" => modifiers |= Modifiers::CTRL,
            "alt" => modifiers |= Modifiers::ALT,
            _ => {}
        }
    }
    key.with(modifiers)
}

/// A key event: the word with the modifiers held, and its edge or motion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Event {
    word: InputWord,
    trigger: Trigger,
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
    fn build(keys: &ActionKeys) -> Self {
        let mut m = Self::default();
        for r in REGISTRATIONS {
            match *r {
                Registration::Message { action, trigger, text } => {
                    for slot in 0..2 {
                        let word = keys.get(action, slot);
                        if !word.is_none() {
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
    fn texts(&self, event: Event) -> impl Iterator<Item = &'static str> + '_ {
        let bare = Event {
            word: event.word.with(Modifiers::NONE),
            ..event
        };
        let exact = self.exact.get(&event).into_iter().flatten();
        let any = self.any.get(&bare).into_iter().flatten();
        exact.chain(any).copied()
    }
}

/// One binding of a numbered input: one key, or two held together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Binding {
    first: InputWord,
    second: Option<InputWord>,
}

/// Each numbered input's bindings.
#[derive(Clone, Debug, Default)]
pub struct Bindings(HashMap<NumberedInput, Vec<Binding>>);

impl Bindings {
    fn build(keys: &ActionKeys) -> Self {
        let mut b = Self::default();
        let mut add = |input, first: InputWord, second: Option<InputWord>, any_modifiers: bool| {
            let list = b.0.entry(input).or_default();
            let variants: Vec<Modifiers> =
                if any_modifiers && matches!(first.device(), Some(Device::Keyboard | Device::Mouse)) {
                    Modifiers::every().collect()
                } else {
                    vec![first.modifiers()]
                };
            for m in variants {
                list.push(Binding {
                    first: first.with(m),
                    second: second.map(|s| s.with(m)),
                });
            }
        };
        for r in REGISTRATIONS {
            match *r {
                Registration::Input { action, input } => {
                    for slot in 0..2 {
                        add(input, keys.get(action, slot), None, false);
                    }
                }
                Registration::Bind {
                    key,
                    input,
                    any_modifiers,
                } => add(input, key, None, any_modifiers),
                Registration::BindChord {
                    first,
                    second,
                    input,
                    any_modifiers,
                } => add(input, first, Some(second), any_modifiers),
                Registration::Binding { key, input } => add(input, key, None, false),
                Registration::BindingPair { first, second, input } => add(input, first, Some(second), false),
                _ => {}
            }
        }
        b
    }
}

/// The devices' state this frame, as the state query reads it.
struct Devices<'a> {
    keys: &'a ButtonInput<KeyCode>,
    buttons: &'a ButtonInput<MouseButton>,
    modifiers: Modifiers,
}

impl Devices<'_> {
    /// The state query (slot 2, 0x0087E350) as a bool: a key with exactly its modifiers, a button whatever is held.
    fn down(&self, word: InputWord) -> bool {
        match word.device() {
            Some(Device::Keyboard) if word.code() == 0 => word.modifiers() == self.modifiers,
            Some(Device::Keyboard) => {
                word.modifiers() == self.modifiers && self.keys.get_pressed().any(|k| scancode(*k) == Some(word.code()))
            }
            Some(Device::Mouse) => self.buttons.get_pressed().any(|b| mouse_code(*b) == Some(word.code())),
            _ => false,
        }
    }

    /// `IsDown` without the gate: any binding down, a chord's both.
    fn binding_down(&self, b: &Binding) -> bool {
        !b.first.is_none() && self.down(b.first) && b.second.is_none_or(|s| self.down(s))
    }
}

/// A key's message, sent when its key's event comes and the groups on let its text through. The text is the
/// engine's (what the groups compare); the variants are what Paragon acts on.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyMessage {
    /// `SelectPartyMemberIndexMessage <index> <inclusive>`.
    SelectPartyMember {
        index: u8,
        inclusive: bool,
    },
    ToggleFullPartySelect,
    ToggleHoldParty,
    ToggleRunWalk,
    /// `InvokeCallbackMessage Quickbar Quickbar.SwitchWeaponSet`.
    SwitchWeaponSet,
    /// `InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot <n>`, from 1.
    ActivateQuickslot(u8),
    CameraZoomIn,
    CameraZoomOut,
    UserTogglePause,
    /// `ToggleFullScreenGUIMessage <screen>`: the screen's name.
    ToggleScreen(&'static str),
    /// `CycleFullScreenGUIRightMessage` (true) or `...LeftMessage` (false): the next or previous menu of the ring.
    CycleScreen(bool),
    PerformPrimaryActionUnderCursor,
    PerformSecondaryActionUnderCursor,
    /// `SaveGameMessage -1 2`.
    QuickSave,
    /// `LoadGameMessage -1 2`.
    QuickLoad,
    /// `EnableObjectGlowMessage` or `DisableObjectGlowMessage`.
    ObjectGlow(bool),
    /// `ShowAllGuiLabelsMessage <1|0>`.
    ShowAllGuiLabels(bool),
    ToggleMainInterface,
    TakeScreenshot,
    OpenConsole,
    SkipCutscene,
    SkipDialog,
    SkipMovie,
    /// `PopGUIScreenMessage`: the screen on top closed.
    PopGUIScreen,
    /// `CancelAbilityTargetingMessage`.
    CancelAbilityTargeting,
    /// `SelectResponseMessage <n>`, from 0.
    SelectResponse(u8),
    /// Any other message text, as the engine names it.
    Other(&'static str),
}

impl KeyMessage {
    /// The message a text names.
    pub fn from_text(text: &'static str) -> Self {
        let mut words = text.split(' ');
        let name = words.next().unwrap_or("");
        let args: Vec<&'static str> = words.collect();
        let n = |i: usize| args.get(i).and_then(|a| a.parse::<u8>().ok());
        match (name, args.as_slice()) {
            ("SelectPartyMemberIndexMessage", _) => match (n(0), n(1)) {
                (Some(index), Some(inclusive)) => Self::SelectPartyMember {
                    index,
                    inclusive: inclusive != 0,
                },
                _ => Self::Other(text),
            },
            ("ToggleFullPartySelectMessage", []) => Self::ToggleFullPartySelect,
            ("ToggleHoldPartyMessage", []) => Self::ToggleHoldParty,
            ("ToggleRunWalkMessage", []) => Self::ToggleRunWalk,
            ("InvokeCallbackMessage", ["Quickbar", "Quickbar.SwitchWeaponSet"]) => Self::SwitchWeaponSet,
            ("InvokeCallbackMessage", ["Quickbar", "Quickbar.ActivateQuickslot", _]) => {
                n(2).map_or(Self::Other(text), Self::ActivateQuickslot)
            }
            ("CameraZoomInMessage", []) => Self::CameraZoomIn,
            ("CameraZoomOutMessage", []) => Self::CameraZoomOut,
            ("UserTogglePauseMessage", []) => Self::UserTogglePause,
            ("ToggleFullScreenGUIMessage", [screen]) => Self::ToggleScreen(screen),
            ("CycleFullScreenGUIRightMessage", []) => Self::CycleScreen(true),
            ("CycleFullScreenGUILeftMessage", []) => Self::CycleScreen(false),
            ("PerformPrimaryActionOnTargetUnderCursorMessage", []) => Self::PerformPrimaryActionUnderCursor,
            ("PerformSecondaryActionOnTargetUnderCursorMessage", []) => Self::PerformSecondaryActionUnderCursor,
            ("SaveGameMessage", ["-1", "2"]) => Self::QuickSave,
            ("LoadGameMessage", ["-1", "2"]) => Self::QuickLoad,
            ("EnableObjectGlowMessage", []) => Self::ObjectGlow(true),
            ("DisableObjectGlowMessage", []) => Self::ObjectGlow(false),
            ("ShowAllGuiLabelsMessage", [on]) => Self::ShowAllGuiLabels(*on != "0"),
            ("ToggleMainInterfaceMessage", []) => Self::ToggleMainInterface,
            ("TakeScreenshotMessage", []) => Self::TakeScreenshot,
            ("OpenConsoleMessage", []) => Self::OpenConsole,
            ("SkipCutsceneMessage", []) => Self::SkipCutscene,
            ("SkipDialogMessage", []) => Self::SkipDialog,
            ("SkipMovieMessage", []) => Self::SkipMovie,
            ("PopGUIScreenMessage", []) => Self::PopGUIScreen,
            ("CancelAbilityTargetingMessage", []) => Self::CancelAbilityTargeting,
            ("SelectResponseMessage", [_]) => n(0).map_or(Self::Other(text), Self::SelectResponse),
            _ => Self::Other(text),
        }
    }
}

/// The numbered inputs this frame, already through the groups' gate: what systems read in place of the keyboard.
#[derive(Resource, Debug, Default)]
pub struct Inputs {
    down: HashSet<NumberedInput>,
    /// The wheel's notches this frame, away from the player positive.
    pub wheel: f32,
    /// The mouse's movement this frame, in pixels.
    pub motion: Vec2,
}

impl Inputs {
    /// `IsDown` (0x00892340).
    pub fn down(&self, input: NumberedInput) -> bool {
        self.down.contains(&input)
    }
}

/// The mapper and the bindings, rebuilt when the actions' keys change.
#[derive(Resource, Debug, Default)]
pub struct Registered {
    mapper: Mapper,
    bindings: Bindings,
    /// The modifiers held last frame: a change releases the held keys under the old and presses them under the new
    /// (0x0087F210, 0x0087F2A0).
    modifiers: Modifiers,
}

/// Rebuilds the mapper and the bindings from the actions' keys.
pub fn register(keys: Res<ActionKeys>, mut registered: ResMut<Registered>) {
    if keys.is_changed() {
        registered.mapper = Mapper::build(&keys);
        registered.bindings = Bindings::build(&keys);
    }
}

/// The frame's input: each event's messages through the gate, sent; each numbered input's state through the gate.
pub fn read(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    scroll: Res<AccumulatedMouseScroll>,
    motion: Res<AccumulatedMouseMotion>,
    modes: Res<InputModes>,
    mut registered: ResMut<Registered>,
    mut inputs: ResMut<Inputs>,
    mut messages: MessageWriter<KeyMessage>,
) {
    let modifiers = Modifiers::held(&keys);
    let mut events = Vec::new();
    let is_modifier = |k: &KeyCode| {
        matches!(
            k,
            KeyCode::ShiftLeft
                | KeyCode::ShiftRight
                | KeyCode::ControlLeft
                | KeyCode::ControlRight
                | KeyCode::AltLeft
                | KeyCode::AltRight
        )
    };
    // A change of modifiers: the held keys and buttons released under the old, pressed under the new.
    if modifiers != registered.modifiers {
        let old = registered.modifiers;
        let held_keys = keys
            .get_pressed()
            .filter(|k| !is_modifier(k) && !keys.just_pressed(**k));
        let held = held_keys
            .filter_map(|k| scancode(*k).map(InputWord::key))
            .chain(
                buttons
                    .get_pressed()
                    .filter_map(|b| mouse_code(*b).map(InputWord::mouse)),
            )
            .collect::<Vec<_>>();
        for word in held {
            events.push(Event {
                word: word.with(old),
                trigger: Trigger::Release,
            });
            events.push(Event {
                word: word.with(modifiers),
                trigger: Trigger::Press,
            });
        }
        registered.modifiers = modifiers;
    }
    for (pressed, trigger) in [(true, Trigger::Press), (false, Trigger::Release)] {
        let changed: Vec<KeyCode> = if pressed {
            keys.get_just_pressed().copied().collect()
        } else {
            keys.get_just_released().copied().collect()
        };
        for k in changed.iter().filter(|k| !is_modifier(k)) {
            if let Some(code) = scancode(*k) {
                events.push(Event {
                    word: InputWord::key(code).with(modifiers),
                    trigger,
                });
            }
        }
        let changed: Vec<MouseButton> = if pressed {
            buttons.get_just_pressed().copied().collect()
        } else {
            buttons.get_just_released().copied().collect()
        };
        for b in changed {
            if let Some(code) = mouse_code(b) {
                events.push(Event {
                    word: InputWord::mouse(code).with(modifiers),
                    trigger,
                });
            }
        }
    }
    let notches = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y.round(),
        MouseScrollUnit::Pixel => scroll.delta.y.signum(),
    };
    if notches != 0.0 {
        let code = if notches > 0.0 {
            mouse::WHEEL_UP
        } else {
            mouse::WHEEL_DOWN
        };
        for _ in 0..notches.abs() as usize {
            events.push(Event {
                word: InputWord::mouse(code).with(modifiers),
                trigger: Trigger::Scroll,
            });
        }
    }
    if motion.delta != Vec2::ZERO {
        for code in [mouse::MOVE_X, mouse::MOVE_Y] {
            events.push(Event {
                word: InputWord::mouse(code).with(modifiers),
                trigger: Trigger::Move,
            });
        }
    }
    for event in events {
        for text in registered.mapper.texts(event) {
            if modes.allows_text(text) {
                messages.write(KeyMessage::from_text(text));
            }
        }
    }

    let devices = Devices {
        keys: &keys,
        buttons: &buttons,
        modifiers,
    };
    inputs.down.clear();
    for (input, list) in &registered.bindings.0 {
        if modes.allows_input(*input) && list.iter().any(|b| devices.binding_down(b)) {
            inputs.down.insert(*input);
        }
    }
    inputs.wheel = notches;
    inputs.motion = motion.delta;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_texts_name_their_messages() {
        assert_eq!(
            KeyMessage::from_text("SelectPartyMemberIndexMessage 2 1"),
            KeyMessage::SelectPartyMember {
                index: 2,
                inclusive: true
            }
        );
        assert_eq!(
            KeyMessage::from_text("InvokeCallbackMessage Quickbar Quickbar.ActivateQuickslot 10"),
            KeyMessage::ActivateQuickslot(10)
        );
        assert_eq!(
            KeyMessage::from_text("ToggleFullScreenGUIMessage Inventory"),
            KeyMessage::ToggleScreen("Inventory")
        );
        assert_eq!(KeyMessage::from_text("SaveGameMessage -1 2"), KeyMessage::QuickSave);
        assert_eq!(
            KeyMessage::from_text("NextPageMessage"),
            KeyMessage::Other("NextPageMessage")
        );
    }

    #[test]
    fn a_taken_key_leaves_its_old_action() {
        let mut keys = ActionKeys::default();
        let f1 = InputWord::key(0x3B);
        keys.set(Action::SelectPartyMember1, 0, f1);
        keys.take(f1);
        keys.set(Action::ToggleJournal, 0, f1);
        assert_eq!(keys.get(Action::SelectPartyMember1, 0), InputWord::NONE);
        assert_eq!(keys.get(Action::ToggleJournal, 0), f1);
    }

    #[test]
    fn the_ini_section_is_read() {
        let ini = "[Other]\nA_0=x\n[Key Bindings]\nToggleJournal_0 = Keyboard::Button_J\nToggleMap_1=(UNASSIGNED)\n";
        let lines: Vec<_> = ini_section(ini, "Key Bindings").collect();
        assert_eq!(
            lines,
            [
                ("ToggleJournal_0", "Keyboard::Button_J"),
                ("ToggleMap_1", "(UNASSIGNED)")
            ]
        );
        assert_eq!(action_slot("ToggleMap_1"), Some((Action::ToggleMap, 1)));
    }
}
