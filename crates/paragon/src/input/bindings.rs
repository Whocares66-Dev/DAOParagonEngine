//! The keys' devices, files and messages for core's rules ([`paragon_core::input::bindings`]: the actions' keys, a key's
//! messages, a numbered input's bindings and the state query): the install's keymap and the player's `KeyBindings.ini`
//! read for [`ActionKeys`], Bevy's keys and buttons as the frame's events and the devices' state ([`Held`]), the
//! messages core's dispatch lets through sent as [`KeyMessage`]s and the frame's numbered inputs kept ([`Inputs`]).

use super::word::{held, mouse_code, scancode};
use bevy::input::mouse::{AccumulatedMouseMotion, MouseScrollUnit, MouseWheel};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use paragon_core::input::bindings::{
    Bindings, Devices, Event, Mapper, Pressed, WHEEL_DELTA, emit_key_releases, held_cursor_point,
    modifier_change_events, swapped_mouse_code, wheel_record_notches,
};
use paragon_core::input::clicks::ClickTimes;
use paragon_core::input::tables::{NumberedInput, Trigger};
use paragon_core::input::word::{InputWord, Modifiers};

/// Each action's two keys (core's [`paragon_core::input::bindings::ActionKeys`]).
#[derive(Resource, Clone, Debug, Default, Deref, DerefMut)]
pub struct ActionKeys(pub paragon_core::input::bindings::ActionKeys);

/// The key bindings' file's name (`SaveKeyBindings` 0x006EA970 and `LoadKeyBindings` 0x006EA8F0 append it to the
/// settings folder).
const KEY_BINDINGS_FILE: &str = "KeyBindings.ini";

/// keymap.gda's rows (table 292), each row's `Label` and its `en-us` text; a row with no label is passed over.
pub fn keymap_rows(install: &daolib_sys::Index) -> Vec<(String, String)> {
    let rows = install.worksheet_rows(292).unwrap_or_default();
    rows.into_iter()
        .filter_map(|row| {
            let cell = |column: &str| {
                install
                    .worksheet_cell(292, row, column)
                    .ok()
                    .and_then(|c| c.text().map(str::to_owned))
            };
            Some((cell("Label")?, cell("en-us").unwrap_or_default()))
        })
        .collect()
}

/// The key bindings' files as Paragon reads them, in order: the player's `KeyBindings.ini` (the game's, never written), then
/// Paragon's own, which the Options screen's OK writes (as options.rs keeps Paragon's options over DragonAge.ini).
fn key_binding_files() -> impl Iterator<Item = String> {
    [
        crate::ui::options::settings_file(KEY_BINDINGS_FILE),
        crate::ui::options::own_settings_file(KEY_BINDINGS_FILE),
    ]
    .into_iter()
    .flatten()
    .filter_map(|p| std::fs::read_to_string(p).ok())
}

impl ActionKeys {
    /// The keys as the game starts with them (core's `load`, `ResetKeys` then `LoadKeyBindings`): keymap.gda's rows and the
    /// key bindings' files.
    pub fn load(install: &daolib_sys::Index) -> Self {
        let mut keys = Self(paragon_core::input::bindings::ActionKeys::load(
            keymap_rows(install),
            None,
        ));
        keys.load_key_bindings();
        keys
    }

    /// `LoadKeyBindings` (0x006EA8F0): `LoadFromConfig` over the keys as they are, from each of the key bindings' files.
    pub fn load_key_bindings(&mut self) {
        for ini in key_binding_files() {
            self.load_from_config(&ini);
        }
    }

    /// `SaveKeyBindings` (0x006EA970): `SaveToConfig` into Paragon's own file, the slots changed since the last read or
    /// write. The Options screen's OK is its one caller.
    #[cfg(feature = "gui")]
    pub fn save_key_bindings(&mut self) {
        let Some(path) = crate::ui::options::own_settings_file(KEY_BINDINGS_FILE) else {
            return;
        };
        let ini = std::fs::read_to_string(&path).unwrap_or_default();
        let text = self.save_to_config(&ini);
        crate::ui::options::write_file(&path, &text);
    }
}

/// The Controls tab's remapping (core's [`paragon_core::input::bindings::Remapping`]): set by the movie's messages
/// (options_menu.rs), fed the frame's events by [`read`] while a key is waited for.
#[derive(Resource, Clone, Debug, Default, Deref, DerefMut)]
pub struct KeyRemap(pub paragon_core::input::bindings::Remapping);

/// A mouse button's code as the engine numbers it ([`swapped_mouse_code`] of Bevy's button's).
fn engine_mouse_code(button: MouseButton, swapped: bool) -> Option<u16> {
    mouse_code(button).map(|code| swapped_mouse_code(code, swapped))
}

/// Bevy's keys and buttons as the state query's devices.
struct Held<'a> {
    keys: &'a ButtonInput<KeyCode>,
    buttons: &'a ButtonInput<MouseButton>,
    /// `SwapMouseButtons`.
    swapped: bool,
}

impl Pressed for Held<'_> {
    fn key_down(&self, code: u16) -> bool {
        self.keys.get_pressed().any(|k| scancode(*k) == Some(code))
    }
    fn button_down(&self, code: u16) -> bool {
        self.buttons
            .get_pressed()
            .any(|b| engine_mouse_code(*b, self.swapped) == Some(code))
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
    /// `PreMoveCharacterToLocationMessage`: the act button's press over bare ground.
    PreMoveCharacterToLocation,
    /// `MoveCharacterToLocationMessage`: its release.
    MoveCharacterToLocation,
    /// `SelectPartyMemberUnderCursorMessage <0|1>`, 1 adding to the selection.
    SelectPartyMemberUnderCursor {
        inclusive: bool,
    },
    SelectHostileUnderCursor,
    /// `CenterOnObjectUnderCursorMessage`: the select button's double click on a party member.
    CenterOnObjectUnderCursor,
    /// `PerformAbilityOnTargetUnderCursorMessage`: the select button's release while an ability is aimed.
    PerformAbilityOnTargetUnderCursor,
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
            ("PreMoveCharacterToLocationMessage", []) => Self::PreMoveCharacterToLocation,
            ("MoveCharacterToLocationMessage", []) => Self::MoveCharacterToLocation,
            ("SelectPartyMemberUnderCursorMessage", [_]) => match n(0) {
                Some(inclusive) => Self::SelectPartyMemberUnderCursor {
                    inclusive: inclusive != 0,
                },
                None => Self::Other(text),
            },
            ("SelectHostileUnderCursorMessage", []) => Self::SelectHostileUnderCursor,
            ("CenterOnObjectUnderCursorMessage", []) => Self::CenterOnObjectUnderCursor,
            ("PerformAbilityOnTargetUnderCursorMessage", []) => Self::PerformAbilityOnTargetUnderCursor,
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

    /// A test's input held down, as `read` keeps one whose key is down and the groups let through.
    #[cfg(test)]
    pub fn hold(&mut self, input: NumberedInput) {
        self.down.insert(input);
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
    /// Each mouse button's last press, which makes a quick second press a double click (0x0087FF40).
    clicks: ClickTimes,
}

/// Rebuilds the mapper and the bindings from the actions' keys.
pub fn register(keys: Res<ActionKeys>, mut registered: ResMut<Registered>) {
    if keys.is_changed() {
        registered.mapper = Mapper::build(&keys);
        registered.bindings = Bindings::build(&keys);
    }
}

/// The frame's input: the devices' events, each event's messages through the gate, sent, or while a key is waited for on
/// the Controls tab each event as a raw input to the remap (core's `Mapper::dispatch`); each numbered input's state
/// through the gate. A mouse button's press is a double click where core's [`ClickTimes`] says so, timed by the real
/// clock's milliseconds as DirectInput stamps its records.
pub fn read(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut wheel: MessageReader<MouseWheel>,
    motion: Res<AccumulatedMouseMotion>,
    time: Res<Time<Real>>,
    world: Res<crate::scripting::ScriptWorld>,
    mut registered: ResMut<Registered>,
    mut inputs: ResMut<Inputs>,
    mut messages: MessageWriter<KeyMessage>,
    pointer: super::controls::Pointer,
    mouse_buttons: Option<Res<super::controls::MouseButtons>>,
    camera: Option<Res<crate::camera::GameCamera>>,
    (mut action_keys, mut remap): (ResMut<ActionKeys>, ResMut<KeyRemap>),
) {
    // `MouseButtons` has the left button act exactly when `SwapMouseButtons` is set (controls.rs).
    let swapped = mouse_buttons.is_some_and(|b| b.act == MouseButton::Left);
    let modifiers = held(&keys);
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
            .filter(|k| !keys.just_pressed(**k))
            .filter_map(|k| scancode(*k));
        let held = emit_key_releases(held_keys)
            .into_iter()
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
                let trigger = if pressed {
                    registered.clicks.press(code, time.elapsed().as_millis() as u32)
                } else {
                    trigger
                };
                events.push(Event {
                    word: InputWord::mouse(code).with(modifiers),
                    trigger,
                });
            }
        }
    }
    // The wheel, record by record (`RawInputWin32::ReadMouse` 0x0087FF40): each of the frame's wheel messages stands for
    // one of DirectInput's records, its lines the record's data over a notch, and makes its own whole notches (core's
    // `wheel_record_notches`), in the messages' order. Lost against the exe: DirectInput's own records (winit hands on
    // the window's wheel messages, which need not be cut where the device's records are) and their place among the
    // buttons' records (the wheel's events here come after the frame's presses and releases). A pixel-unit scroll (a
    // touchpad's, which DirectInput has none of) is Paragon's own: one notch a frame, by the sign of the frame's sum.
    let mut pixels = 0.0;
    // The frame's notches, summed, for the camera's own read of the wheel (`Inputs::wheel`).
    let mut notches = 0;
    for record in wheel.read() {
        match record.unit {
            MouseScrollUnit::Line => {
                let data = (record.y * WHEEL_DELTA as f32).round() as i32;
                let made = wheel_record_notches(data);
                notches += made;
                events.extend(Event::wheel(made));
            }
            MouseScrollUnit::Pixel => pixels += record.y,
        }
    }
    if pixels != 0.0 {
        let made = pixels.signum() as i32;
        notches += made;
        events.extend(Event::wheel(made));
    }
    // The wheel's and the motion's words take no modifiers, and an axis that did not move makes no event (core's
    // `Event::wheel` and `Event::motion`).
    events.extend(Event::motion(motion.delta.x != 0.0, motion.delta.y != 0.0));
    let modes = &world.0.input.modes;
    let dispatched = registered.mapper.dispatch(
        &events,
        modes,
        remap.bypass_change_detection(),
        action_keys.bypass_change_detection(),
    );
    if dispatched.remapped {
        action_keys.set_changed();
        remap.set_changed();
    }
    for text in dispatched.messages {
        messages.write(KeyMessage::from_text(text));
    }

    let pressed = Held {
        keys: &keys,
        buttons: &buttons,
        swapped,
    };
    let moved = motion.delta.as_ivec2();
    let devices = Devices {
        pressed: &pressed,
        modifiers,
        motion: (moved.x, moved.y),
        cursor: held_cursor_point(
            camera.is_some_and(|c| c.cursor_held),
            pointer.physical().map(|p| (p.x, p.y)),
        ),
    };
    let frame = registered.bindings.read(&devices, |input| modes.allows_input(input));
    inputs.down = frame.down.into_iter().collect();
    inputs.pairs = frame.pairs.into_iter().collect();
    inputs.wheel = notches as f32;
    inputs.motion = motion.delta;
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::input::bindings::{Answer, NO_CURSOR_POINT};
    use paragon_core::input::word::mouse;

    /// `QueryMouseState` 0x0087E0E0 #2 over Bevy's buttons: `SwapMouseButtons` swaps the codes 0x0C and 0x0D.
    #[test]
    fn query_mouse_state_swaps_the_first_two_buttons_under_the_option() {
        let keys = ButtonInput::default();
        let mut buttons = ButtonInput::default();
        buttons.press(MouseButton::Left);
        let state = |swapped: bool, word: InputWord| {
            let pressed = Held {
                keys: &keys,
                buttons: &buttons,
                swapped,
            };
            Devices {
                pressed: &pressed,
                modifiers: Modifiers::NONE,
                motion: (0, 0),
                cursor: NO_CURSOR_POINT,
            }
            .state(word)
        };
        let (left, right) = (InputWord::mouse(mouse::LEFT), InputWord::mouse(mouse::RIGHT));
        assert_eq!(state(false, left), Some(Answer::Bool(true)));
        assert_eq!(state(false, right), Some(Answer::Bool(false)));
        assert_eq!(state(true, left), Some(Answer::Bool(false)));
        assert_eq!(state(true, right), Some(Answer::Bool(true)));
        assert_eq!(engine_mouse_code(MouseButton::Middle, true), Some(mouse::MIDDLE));
    }

    /// `Input::AxisPair` 0x00892670: `Inputs::axis_pair` holds what `read` stored; an input it did not store (barred, or
    /// no pair) is (0, 0).
    #[test]
    fn input_axis_pair_answers_what_the_frame_stored_else_zero() {
        let mut inputs = Inputs::default();
        inputs.pairs.insert(NumberedInput::CursorPosition, (640, 360));
        assert_eq!(inputs.axis_pair(NumberedInput::CursorPosition), (640, 360));
        assert_eq!(inputs.axis_pair(NumberedInput::ControlCameraYaw), (0, 0));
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
}
