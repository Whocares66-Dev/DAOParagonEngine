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
//!   word of modifiers alone answers whether exactly those are held); a mouse button likewise, with the first two
//!   swapped under `SwapMouseButtons` (`QueryMouseState` 0x0087E0E0, the option at `ClientOptions` +0x350).
//! - **`AxisPair`** (0x00892670): [`Inputs::axis_pair`], a numbered input's first binding's two keys as ints.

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
    /// The keys as the game starts with them: `ResetKeys` (called at 0x006418B2 by `GameModeController::Initialize`, which
    /// names each keymap row's action and slot and then calls `SetPerformActionKeys` at 0x006EAC6A), then `LoadKeyBindings`
    /// (whose CALL of `LoadFromConfig` is 0x006EA947).
    pub fn load(install: &daolib_sys::Index) -> Self {
        let mut keys = Self::default();
        // The defaults (0x006E9510).
        for (action, key, slot) in DEFAULT_KEYS {
            keys.set_key(*action, *slot, *key);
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
            // `ResetKeys` (called at 0x006418B2) names each row's action and slot.
            if let Some((action, slot)) = keymap_label(&label) {
                keys.set_key(action, slot, parse(&text));
            }
        }
        // `SetPerformActionKeys` after the keymap's rows (the CALL at 0x006EAC6A).
        keys.set_perform_action_keys();
        // KeyBindings.ini (`LoadFromConfig` 0x00895580): the actions in table order (the loop over the actions vector,
        // 0x008955E0), skipping the actions the game gives in code (the hidden byte +0x119), each action's slot 0 then slot 1 looked up as the ini
        // names it, `<Action>_0` and `<Action>_1` in "Key Bindings"; each key present taken from any other action, then
        // set.
        if let Some(ini) =
            crate::ui::options::settings_file("KeyBindings.ini").and_then(|p| std::fs::read_to_string(p).ok())
        {
            for action in Action::ALL.iter().filter(|a| !a.flags().1) {
                for slot in 0..2 {
                    let label = format!("{}_{slot}", action.name());
                    // An empty value is no value (`ReadIniString` returns false for a zero length, 0x0089571F): the
                    // key stays as the defaults and the keymap left it.
                    // `LoadFromConfig`'s reads (CALL at 0x006EA947 from `LoadKeyBindings`).
                    let Some(value) = ini_value(&ini, INI_SECTION, &label).filter(|v| !v.is_empty()) else {
                        continue;
                    };
                    let key = if value == UNASSIGNED {
                        InputWord::NONE
                    } else {
                        parse(value)
                    };
                    keys.take_key(key);
                    keys.set(*action, slot, key);
                }
            }
        }
        keys
    }

    /// `SetPerformActionKeys` (0x006E2FD0, called after the keymap's rows, 0x006EAC6A): the right mouse button
    /// (`PerformPrimaryAction`, no modifier) and Shift with it (`PerformSecondaryAction`) are those two actions' first keys,
    /// each taken from whatever action the keymap gave it to (the actions are registered by then, `s_actionsRegistered`).
    fn set_perform_action_keys(&mut self) {
        let button = InputWord::mouse(mouse::RIGHT);
        self.set_key(Action::PerformPrimaryAction, 0, button); // SetKey's CALL at 0x006E304D
        self.set_key(Action::PerformSecondaryAction, 0, button.with(Modifiers::SHIFT)); // the second CALL, 0x006E30A8
    }

    /// The action's key in a slot (0 the primary, 1 the secondary).
    pub fn get(&self, action: Action, slot: usize) -> InputWord {
        self.0.get(&action).map_or(InputWord::NONE, |k| k[slot])
    }

    /// A key bound as the game's SetKey binds it, without its report: taken from every action that holds it, then
    /// set, so the last action given a key is the one that holds it. Its validity for the action is not checked:
    /// Paragon has no key-remap screen and takes only the game's own keys.
    fn set_key(&mut self, action: Action, slot: usize, key: InputWord) {
        self.take_key(key);
        self.set(action, slot, key);
    }

    fn set(&mut self, action: Action, slot: usize, key: InputWord) {
        self.0.entry(action).or_default()[slot] = key;
    }

    /// `TakeKey` (0x00893BA0): the key cleared from every action that holds it.
    fn take_key(&mut self, key: InputWord) {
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

/// The ini's section of the keys (`LoadFromConfig` 0x00895580, the literal at 0x008956E3).
const INI_SECTION: &str = "Key Bindings";

/// The ini's text for a slot with no key (the literal `ReadIniString` turns to an empty value, 0x00895580).
const UNASSIGNED: &str = "(UNASSIGNED)";

/// A keymap.gda row's action and slot (`ResetKeys` 0x006EA9F0, 0x006EABBD): the action is the label less its last two
/// characters, the slot 0 when those are `_0` and 1 for anything else. None for a name no action of Paragon's has (the
/// exe adds an action of that name; none is known to Paragon's code, and the stock keymap has no such row).
fn keymap_label(label: &str) -> Option<(Action, usize)> {
    let cut = label.char_indices().rev().nth(1).map_or(0, |(i, _)| i);
    let (name, suffix) = label.split_at(cut);
    let slot = usize::from(suffix != "_0");
    Action::ALL.iter().find(|a| a.name() == name).map(|a| (*a, slot))
}

/// The first value of a key in a section of an ini file, as `GetPrivateProfileStringW` finds it: section and key
/// names compared without regard to case (0x008956E3), the value trimmed.
fn ini_value<'a>(ini: &'a str, section: &str, key: &str) -> Option<&'a str> {
    let mut current = "";
    ini.lines().find_map(|line| {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            current = name;
            return None;
        }
        let (k, value) = line.split_once('=')?;
        (current.eq_ignore_ascii_case(section) && k.trim().eq_ignore_ascii_case(key)).then(|| value.trim())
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

/// A mouse button's code as the engine numbers it: the first two swapped when `SwapMouseButtons` is set (0x0087E0E0
/// compares the word's code with `0x0C + option` and `0x0D - option`; the event read swaps the same two, 0x0087FF40).
fn engine_mouse_code(button: MouseButton, swapped: bool) -> Option<u16> {
    mouse_code(button).map(|code| match (swapped, code) {
        (true, mouse::LEFT) => mouse::RIGHT,
        (true, mouse::RIGHT) => mouse::LEFT,
        _ => code,
    })
}

/// A device's answer to the state query: a bool (0x00897420) or an int (0x00897430).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Bool(bool),
    Int(i32),
}

/// The devices' state this frame, as the state query reads it.
struct Devices<'a> {
    keys: &'a ButtonInput<KeyCode>,
    buttons: &'a ButtonInput<MouseButton>,
    modifiers: Modifiers,
    /// `SwapMouseButtons`.
    swapped: bool,
    /// The mouse's movement this frame, in whole pixels (+0x14, +0x18).
    motion: IVec2,
    /// The cursor's point as the window procedure keeps it on the device (the axes 0 and 1, +0x04, +0x08):
    /// [`held_cursor_point`].
    cursor: IVec2,
}

/// The cursor point the device holds when the window has none to give: both -1, the two words `OnWindowMessage` ORs
/// in at 0x00414F2B (the cursor held) and 0x00414FC2 (the cursor gone from the client area).
pub const NO_CURSOR_POINT: IVec2 = IVec2::NEG_ONE;

/// The cursor point `Eclipse::PlatformWin32::OnWindowMessage` (0x00414970) keeps on the raw input device (+0x04,
/// +0x08, `SetHeldCursorPoint` 0x0087DF00), which the axes answer (0x0087DE70):
///
/// - WM_MOUSEMOVE (0x200, 0x00414F10-0x00414F58): the client point, lParam's two signed words (`at`: the window's
///   cursor, which Bevy keeps from the same message), or [`NO_CURSOR_POINT`] while the cursor is `held` (+0x5E,
///   0x00414F16). So the hold (`HoldCursor` 0x00414630, which writes the same -1s as it starts) hides the point for
///   as long as it lasts, and its release (`ReleaseCursor` 0x00414700) gives back the last client point (+0x94,
///   +0x98), where the cursor was held.
/// - WM_MOUSELEAVE (0x2A3, 0x00414FBE-0x00414FE3): [`NO_CURSOR_POINT`], until the next WM_MOUSEMOVE in the client
///   area: Bevy's window has no cursor (`at` none) for exactly that time.
///
/// Left: past the window's edge while the left button's capture lasts (`SetCapture`, 0x00414F82) the exe goes on
/// taking WM_MOUSEMOVE's point, negative or beyond the client's size; Bevy's window answers no cursor there, so the
/// point is [`NO_CURSOR_POINT`].
pub fn held_cursor_point(held: bool, at: Option<IVec2>) -> IVec2 {
    match at {
        Some(at) if !held => at,
        _ => NO_CURSOR_POINT,
    }
}

impl Devices<'_> {
    /// The state query (slot 2, 0x0087E350 over the devices, 0x0087DA50): none when no device answers.
    ///
    /// - Keyboard (0x0087E080): a bool, the key down and exactly its modifiers held; no code answers the modifiers alone.
    /// - Mouse (0x0087E0E0): the codes 0x14 and 0x15 the movement as ints; a button code a bool, the button down and the
    ///   word's modifiers exactly the held ones.
    /// - Axes (0x0087DE70): the codes 0 and 1 the cursor's x and y as ints.
    fn state(&self, word: InputWord) -> Option<Answer> {
        match word.device()? {
            Device::Keyboard if word.code() == 0 => Some(Answer::Bool(word.modifiers() == self.modifiers)),
            Device::Keyboard => Some(Answer::Bool(
                word.modifiers() == self.modifiers
                    && self.keys.get_pressed().any(|k| scancode(*k) == Some(word.code())),
            )),
            Device::Mouse => match word.code() {
                mouse::MOVE_X => Some(Answer::Int(self.motion.x)),
                mouse::MOVE_Y => Some(Answer::Int(self.motion.y)),
                code @ 0x0C..=0x13 => Some(Answer::Bool(
                    word.modifiers() == self.modifiers
                        && self
                            .buttons
                            .get_pressed()
                            .any(|b| engine_mouse_code(*b, self.swapped) == Some(code)),
                )),
                _ => None,
            },
            Device::Axis => match word.code() {
                0 => Some(Answer::Int(self.cursor.x)),
                1 => Some(Answer::Int(self.cursor.y)),
                _ => None,
            },
            Device::Numbered => None,
        }
    }

    /// The answer as a bool, as `IsDown` takes it: an int or none is not down.
    fn down(&self, word: InputWord) -> bool {
        self.state(word) == Some(Answer::Bool(true))
    }

    /// The answer as an int (`FUN_00897400`: none is 0, a bool its 0 or 1).
    fn value(&self, word: InputWord) -> i32 {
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
    /// `SelectNextCharacterMessage` (true) or `SelectPreviousCharacterMessage` (false).
    SelectAdjacentCharacter(bool),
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
            ("SelectNextCharacterMessage", []) => Self::SelectAdjacentCharacter(true),
            ("SelectPreviousCharacterMessage", []) => Self::SelectAdjacentCharacter(false),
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
    /// Each pair-bound input's `AxisPair` this frame.
    pairs: HashMap<NumberedInput, (i32, i32)>,
}

impl Inputs {
    /// `IsDown` (0x00892340).
    pub fn is_down(&self, input: NumberedInput) -> bool {
        self.down.contains(&input)
    }

    /// `Input::AxisPair` (0x00892670): the input's first binding's two keys' values as ints; (0, 0) when the groups on
    /// bar the input (`AllowsInput`), or the binding has no second key or no first. The chord flag is not read.
    pub fn axis_pair(&self, input: NumberedInput) -> (i32, i32) {
        self.pairs.get(&input).copied().unwrap_or((0, 0))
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

/// The prefix `InputWord::ToIniText` (0x0088E560) writes for the Shift bit (0x0088E5C1: 0x100000), the literal at 0x00B30F44.
const INI_SHIFT: &str = "Shift + ";
/// The prefix for the Alt bit (0x0088E5DF: 0x400000), the literal at 0x00B30F34.
const INI_ALT: &str = "Alt + ";
/// The prefix for the Control bit (0x0088E5F5: 0x200000), the literal at 0x00B30F1C.
const INI_CONTROL: &str = "Control + ";

/// A word's text as the ini writes it (`InputWord::ToIniText` 0x0088E560, `SaveToConfig` 0x00895980's): empty for no word
/// (0x0088E5AA), else the modifiers as `Shift + `, `Alt + `, `Control + ` in that order (0x0088E5CF, 0x0088E5E5, 0x0088E5FB), then
/// the key's name, [`super::tables::UNREGISTERED_NAME`] where there is none (`NameOf` 0x00882070). [`parse`] reads it back.
pub fn ini_text(word: InputWord) -> String {
    if word.is_none() {
        return String::new();
    }
    let modifiers = word.modifiers();
    let mut text = String::new();
    for (modifier, prefix) in [
        (Modifiers::SHIFT, INI_SHIFT),
        (Modifiers::ALT, INI_ALT),
        (Modifiers::CTRL, INI_CONTROL),
    ] {
        if modifiers.contains(modifier) {
            text.push_str(prefix);
        }
    }
    text.push_str(super::tables::key_name(word));
    text
}

/// A modifier change's events (`PollKeyboard` calls `EmitKeyReleases` 0x0087F210 and then `EmitKeyPresses`
/// 0x0087F2A0 for it): every held key's release under the old modifiers is queued before any press under the new
/// (0x0087F242: one pass over the keys pushes only releases), so with two held keys the order is release, release, press,
/// press. The exe does this for each modifier event in its buffer, with the key state as the earlier events left it; the
/// frame's `ButtonInput` has the net change alone and no order between a key and a modifier, so the pass is made once for
/// the frame, over the keys held before it (a key pressed in it is pressed under the new modifiers below).
fn modifier_change_events(held: &[InputWord], old: Modifiers, new: Modifiers) -> Vec<Event> {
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
    pointer: super::controls::Pointer,
    mouse_buttons: Option<Res<super::controls::MouseButtons>>,
    camera: Option<Res<crate::camera::GameCamera>>,
) {
    // `MouseButtons` has the left button act exactly when `SwapMouseButtons` is set (controls.rs).
    let swapped = mouse_buttons.is_some_and(|b| b.act == MouseButton::Left);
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
                    .filter_map(|b| engine_mouse_code(*b, swapped).map(InputWord::mouse)),
            )
            .collect::<Vec<_>>();
        events.extend(modifier_change_events(&held, old, modifiers)); // the releases then the presses, 0x0087F242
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
            if let Some(code) = engine_mouse_code(b, swapped) {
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
        swapped,
        motion: motion.delta.as_ivec2(),
        cursor: held_cursor_point(camera.is_some_and(|c| c.cursor_held), pointer.physical()),
    };
    inputs.down.clear();
    inputs.pairs.clear();
    for (input, list) in &registered.bindings.0 {
        if !modes.allows_input(*input) {
            continue;
        }
        if list.iter().any(|b| devices.binding_down(b)) {
            inputs.down.insert(*input);
        }
        if let Some(Binding {
            first,
            second: Some(second),
        }) = list.first()
            && !first.is_none()
            && !second.is_none()
        {
            inputs
                .pairs
                .insert(*input, (devices.value(*first), devices.value(*second)));
        }
    }
    inputs.wheel = notches;
    inputs.motion = motion.delta;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pressed_buttons(buttons: &[MouseButton]) -> ButtonInput<MouseButton> {
        let mut input = ButtonInput::default();
        for b in buttons {
            input.press(*b);
        }
        input
    }

    /// `QueryMouseState` 0x0087E0E0 #1: a button is down only when the word's modifiers equal the held ones.
    #[test]
    fn query_mouse_state_counts_a_button_down_only_under_the_held_modifiers() {
        let keys = ButtonInput::default();
        let buttons = pressed_buttons(&[MouseButton::Left]);
        let devices = |modifiers| Devices {
            keys: &keys,
            buttons: &buttons,
            modifiers,
            swapped: false,
            motion: IVec2::ZERO,
            cursor: NO_CURSOR_POINT,
        };
        let left = InputWord::mouse(mouse::LEFT);
        assert_eq!(devices(Modifiers::NONE).state(left), Some(Answer::Bool(true)));
        assert_eq!(devices(Modifiers::SHIFT).state(left), Some(Answer::Bool(false)));
        assert_eq!(
            devices(Modifiers::SHIFT).state(left.with(Modifiers::SHIFT)),
            Some(Answer::Bool(true))
        );
        assert_eq!(
            devices(Modifiers::NONE).state(left.with(Modifiers::CTRL)),
            Some(Answer::Bool(false))
        );
        // The movement codes answer ints, whatever is held.
        let moving = Devices {
            motion: IVec2::new(3, -2),
            ..devices(Modifiers::ALT)
        };
        assert_eq!(moving.state(InputWord::mouse(mouse::MOVE_X)), Some(Answer::Int(3)));
        assert_eq!(moving.state(InputWord::mouse(mouse::MOVE_Y)), Some(Answer::Int(-2)));
    }

    /// `QueryMouseState` 0x0087E0E0 #2: `SwapMouseButtons` swaps the codes 0x0C and 0x0D.
    #[test]
    fn query_mouse_state_swaps_the_first_two_buttons_under_the_option() {
        let keys = ButtonInput::default();
        let buttons = pressed_buttons(&[MouseButton::Left]);
        let devices = |swapped| Devices {
            keys: &keys,
            buttons: &buttons,
            modifiers: Modifiers::NONE,
            swapped,
            motion: IVec2::ZERO,
            cursor: NO_CURSOR_POINT,
        };
        let (left, right) = (InputWord::mouse(mouse::LEFT), InputWord::mouse(mouse::RIGHT));
        assert_eq!(devices(false).state(left), Some(Answer::Bool(true)));
        assert_eq!(devices(false).state(right), Some(Answer::Bool(false)));
        assert_eq!(devices(true).state(left), Some(Answer::Bool(false)));
        assert_eq!(devices(true).state(right), Some(Answer::Bool(true)));
        assert_eq!(engine_mouse_code(MouseButton::Middle, true), Some(mouse::MIDDLE));
    }

    /// `Input::AxisPair` 0x00892670: (0, 0) when the groups bar the input; else the first binding's two keys as ints.
    #[test]
    fn input_axis_pair_answers_the_first_bindings_two_keys_unless_barred() {
        let keys = ButtonInput::default();
        let buttons = ButtonInput::default();
        let devices = Devices {
            keys: &keys,
            buttons: &buttons,
            modifiers: Modifiers::NONE,
            swapped: false,
            motion: IVec2::ZERO,
            cursor: IVec2::new(640, 360),
        };
        let (x, y) = (InputWord(0x3000_0000), InputWord(0x3000_0001));
        assert_eq!((devices.value(x), devices.value(y)), (640, 360));
        // No device answers an axis code past the cursor's two: 0.
        assert_eq!(devices.value(InputWord(0x3000_0002)), 0);
        // `Inputs::axis_pair` holds what `read` stored; an input it did not store (barred, or no pair) is (0, 0).
        let mut inputs = Inputs::default();
        inputs.pairs.insert(NumberedInput::CursorPosition, (640, 360));
        assert_eq!(inputs.axis_pair(NumberedInput::CursorPosition), (640, 360));
        assert_eq!(inputs.axis_pair(NumberedInput::ControlCameraYaw), (0, 0));
    }

    /// `OnWindowMessage` 0x00414970, WM_MOUSEMOVE with the cursor not held (0x00414F3D-0x00414F58): the device takes the
    /// client point, lParam's two signed words.
    #[test]
    fn a_mouse_move_gives_the_device_the_client_point() {
        assert_eq!(
            held_cursor_point(false, Some(IVec2::new(640, 360))),
            IVec2::new(640, 360)
        );
        assert_eq!(held_cursor_point(false, Some(IVec2::ZERO)), IVec2::ZERO);
    }

    /// `OnWindowMessage` 0x00414970, WM_MOUSEMOVE with the cursor held (+0x5E, 0x00414F16-0x00414F3A): the device takes
    /// -1 on both, whatever the client point.
    #[test]
    fn a_mouse_move_while_the_cursor_is_held_gives_the_device_minus_one() {
        assert_eq!(held_cursor_point(true, Some(IVec2::new(640, 360))), NO_CURSOR_POINT);
        assert_eq!(NO_CURSOR_POINT, IVec2::new(-1, -1));
        // The hold over, the point is the client's again (`ReleaseCursor` 0x00414700 gives back +0x94, +0x98).
        assert_eq!(
            held_cursor_point(false, Some(IVec2::new(640, 360))),
            IVec2::new(640, 360)
        );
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
        let keys = ButtonInput::default();
        let buttons = ButtonInput::default();
        let (x, y) = (InputWord(0x3000_0000), InputWord(0x3000_0001));
        for (held, at) in [(true, Some(IVec2::new(640, 360))), (false, None)] {
            let devices = Devices {
                keys: &keys,
                buttons: &buttons,
                modifiers: Modifiers::NONE,
                swapped: false,
                motion: IVec2::ZERO,
                cursor: held_cursor_point(held, at),
            };
            assert_eq!(devices.state(x), Some(Answer::Int(-1)));
            assert_eq!(devices.state(y), Some(Answer::Int(-1)));
            assert_eq!((devices.value(x), devices.value(y)), (-1, -1));
        }
    }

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

    #[test]
    fn the_ini_value_is_found_without_regard_to_case() {
        let ini = "[Other]
A_0=x
[key bindings]
TOGGLEJOURNAL_0 = Keyboard::Button_J
ToggleMap_1=(UNASSIGNED)
ToggleMap_0=
";
        assert_eq!(
            ini_value(ini, INI_SECTION, "ToggleJournal_0"),
            Some("Keyboard::Button_J")
        );
        assert_eq!(ini_value(ini, INI_SECTION, "ToggleMap_1"), Some(UNASSIGNED));
        assert_eq!(ini_value(ini, INI_SECTION, "A_0"), None);
        assert_eq!(ini_value(ini, INI_SECTION, "ToggleMap_0"), Some(""));
    }

    /// `ResetKeys` 0x006EABBD: the slot is 0 for a `_0` suffix and 1 for any other.
    #[test]
    fn reset_keys_slot_rule() {
        assert_eq!(keymap_label("ToggleMap_1"), Some((Action::ToggleMap, 1)));
        assert_eq!(keymap_label("ToggleMap_0"), Some((Action::ToggleMap, 0)));
        assert_eq!(keymap_label("ToggleMap_x"), Some((Action::ToggleMap, 1)));
        assert_eq!(keymap_label("NoSuchAction_0"), None);
    }

    /// `Input::SetPerformActionKeys` 0x006E2FD0: the two perform actions' keys are taken from any other action
    /// (the binds at 0x006E304D and 0x006E30A8).
    #[test]
    fn set_perform_action_keys_takes_the_mouse_keys() {
        let mut keys = ActionKeys::default();
        let right = InputWord::mouse(mouse::RIGHT);
        keys.set_key(Action::ToggleMap, 1, right.with(Modifiers::SHIFT));
        keys.set_key(Action::ToggleJournal, 0, right);
        keys.set_perform_action_keys();
        assert_eq!(keys.get(Action::PerformPrimaryAction, 0), right);
        assert_eq!(
            keys.get(Action::PerformSecondaryAction, 0),
            right.with(Modifiers::SHIFT)
        );
        assert_eq!(keys.get(Action::ToggleMap, 1), InputWord::NONE);
        assert_eq!(keys.get(Action::ToggleJournal, 0), InputWord::NONE);
    }

    /// Fixture: a scancode.
    const FIRST_KEY: u16 = 0x1E;
    /// Fixture: another scancode.
    const SECOND_KEY: u16 = 0x30;
    /// Fixture: a scancode in no key-name table.
    const UNBOUND_CODE: u16 = 0xFFFF;

    /// `InputWord::ToIniText` 0x0088E560: empty for no word (0x0088E5AA); Shift, Alt, Control in that order (0x0088E5CF,
    /// 0x0088E5E5, 0x0088E5FB) whatever order they are set in; then the name, or the unregistered text of `NameOf` 0x00882070
    /// (0x008820AD). What it writes [`parse`] reads back.
    #[test]
    fn input_word_to_ini_text_0x0088e560() {
        let f1 = parse("Keyboard::Button_F1");
        assert_ne!(f1, InputWord::NONE);
        assert_eq!(ini_text(InputWord::NONE), "");
        assert_eq!(ini_text(f1), "Keyboard::Button_F1");
        let all = Modifiers::CTRL | Modifiers::ALT | Modifiers::SHIFT;
        assert_eq!(ini_text(f1.with(all)), "Shift + Alt + Control + Keyboard::Button_F1");
        assert_eq!(ini_text(f1.with(Modifiers::CTRL)), "Control + Keyboard::Button_F1");
        assert_eq!(parse(&ini_text(f1.with(all))), f1.with(all));
        assert_eq!(
            ini_text(InputWord::key(UNBOUND_CODE)),
            super::super::tables::UNREGISTERED_NAME
        );
    }

    /// `EmitKeyReleases` 0x0087F210 at 0x0087F242 with `EmitKeyPresses` 0x0087F2A0: every release under the old modifiers comes
    /// before any press under the new: R(k1) R(k2) P(k1) P(k2).
    #[test]
    fn emit_key_releases_0x0087f210_queues_all_releases_before_the_presses() {
        let (k1, k2) = (InputWord::key(FIRST_KEY), InputWord::key(SECOND_KEY));
        let events = modifier_change_events(&[k1, k2], Modifiers::NONE, Modifiers::SHIFT);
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
}
