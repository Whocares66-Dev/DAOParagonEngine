//! The keys' devices, files and messages for core's rules ([`paragon_core::input::bindings`]: the actions' keys, a key's
//! messages, a numbered input's bindings and the state query): the install's keymap and the player's `KeyBindings.ini`
//! read for [`ActionKeys`], the window's records of the keys and buttons as the frame's events ([`records`]) and Bevy's
//! keys and buttons as the devices' state ([`Held`]), the messages core's dispatch lets through sent as [`KeyMessage`]s
//! and the frame's numbered inputs kept ([`Inputs`]).

use super::word::{held, mouse_code, scancode};
use bevy::input::ButtonState;
use bevy::input::mouse::{AccumulatedMouseMotion, MouseScrollUnit};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::window::WindowEvent;
use paragon_core::input::bindings::{
    Bindings, Devices, Mapper, Pressed, RawInput, Record, WHEEL_DELTA, held_cursor_point, swapped_mouse_code,
    wheel_record_notches,
};
use paragon_core::input::tables::NumberedInput;
use paragon_data::tables::Tables;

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

/// The mapper and the bindings, rebuilt when the actions' keys change, and the devices' state between frames.
#[derive(Resource, Debug, Default)]
pub struct Registered {
    mapper: Mapper,
    bindings: Bindings,
    /// The keyboard's and the buttons' state as the last frame's read left them, the modifiers of its mouse read and the
    /// buttons' last presses (core's [`RawInput`]).
    raw: RawInput,
}

/// Rebuilds the mapper and the bindings from the actions' keys.
pub fn register(keys: Res<ActionKeys>, mut registered: ResMut<Registered>) {
    if keys.is_changed() {
        registered.mapper = Mapper::build(&keys);
        registered.bindings = Bindings::build(&keys);
    }
}

/// The frame's records of the keys, the buttons and the wheel, in the order the window received them (Bevy's
/// [`WindowEvent`], which keeps the order its typed messages lose), as DirectInput buffers its records: a key by its
/// scancode (a key with none is none of the game's), a held key's repeats dropped (DirectInput's buffer has none), a
/// button by its code before the swap, a wheel's lines as the record's data. Lost against the exe: DirectInput's own
/// records (winit hands on the window's wheel messages, which need not be cut where the device's records are). A
/// pixel-unit scroll (a touchpad's, which DirectInput has none of) is Paragon's own: one notch a frame by the sign of the
/// frame's sum, after the other records.
fn records<'a>(events: impl IntoIterator<Item = &'a WindowEvent>) -> Vec<Record> {
    let mut records = Vec::new();
    let mut pixels = 0.0;
    for event in events {
        match event {
            WindowEvent::KeyboardInput(key) if !key.repeat => {
                if let Some(code) = scancode(key.key_code) {
                    records.push(Record::Key {
                        code,
                        down: key.state == ButtonState::Pressed,
                    });
                }
            }
            WindowEvent::MouseButtonInput(button) => {
                if let Some(code) = mouse_code(button.button) {
                    records.push(Record::Button {
                        code,
                        down: button.state == ButtonState::Pressed,
                    });
                }
            }
            WindowEvent::MouseWheel(wheel) => match wheel.unit {
                MouseScrollUnit::Line => records.push(Record::Wheel((wheel.y * WHEEL_DELTA as f32).round() as i32)),
                MouseScrollUnit::Pixel => pixels += wheel.y,
            },
            _ => {}
        }
    }
    if pixels != 0.0 {
        records.push(Record::Wheel(pixels.signum() as i32 * WHEEL_DELTA));
    }
    records
}

/// The frame's input: the devices' events in `Poll`'s order (core's [`RawInput::poll`] over the frame's [`records`]),
/// each event's messages through the gate, sent, or while a key is waited for on the Controls tab each event as a raw
/// input to the remap (core's `Mapper::dispatch`); each numbered input's state through the gate. A mouse button's press is
/// stamped with the real clock's milliseconds, as DirectInput stamps its records.
pub fn read(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut window: MessageReader<WindowEvent>,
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
    let records = records(window.read());
    // The frame's notches, summed, for the camera's own read of the wheel (`Inputs::wheel`).
    let notches: i32 = records
        .iter()
        .map(|record| match *record {
            Record::Wheel(data) => wheel_record_notches(data),
            _ => 0,
        })
        .sum();
    // The wheel's and the motion's words take no modifiers, and an axis that did not move makes no event.
    let moved = (motion.delta.x != 0.0, motion.delta.y != 0.0);
    let raw = &mut registered.raw;
    let events = raw.poll(&records, swapped, moved, time.elapsed().as_millis() as u32);
    // `RefreshDeviceStates` (0x0087DDC0), `Poll`'s end: the state as Bevy's keys and buttons hold it after the frame's.
    raw.refresh_device_states(
        keys.get_pressed().filter_map(|k| scancode(*k)),
        buttons.get_pressed().filter_map(|b| mouse_code(*b)),
    );
    let modifiers = held(&keys);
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
    use paragon_core::input::word::{InputWord, Modifiers, mouse};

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

    /// A key's window record, as the window entity Bevy's winit gives.
    fn key(key_code: KeyCode, state: ButtonState, repeat: bool) -> WindowEvent {
        WindowEvent::KeyboardInput(bevy::input::keyboard::KeyboardInput {
            key_code,
            logical_key: bevy::input::keyboard::Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
            state,
            text: None,
            repeat,
            window: Entity::PLACEHOLDER,
        })
    }

    /// The window's records are DirectInput's, in the order they came (`Poll` 0x008804F0 reads buffered records): a key by
    /// its scancode, a button by its code before the swap, a wheel's line as a notch's data; a held key's repeat and a
    /// key the game has no scancode for make none.
    #[test]
    fn the_windows_records_keep_their_order_and_drop_a_held_keys_repeats() {
        let window = Entity::PLACEHOLDER;
        let events = [
            WindowEvent::MouseButtonInput(bevy::input::mouse::MouseButtonInput {
                button: MouseButton::Left,
                state: ButtonState::Pressed,
                window,
            }),
            key(KeyCode::F1, ButtonState::Pressed, false),
            key(KeyCode::F1, ButtonState::Pressed, true),
            key(KeyCode::F13, ButtonState::Pressed, false),
            WindowEvent::MouseWheel(bevy::input::mouse::MouseWheel {
                unit: MouseScrollUnit::Line,
                x: 0.0,
                y: -1.0,
                window,
                phase: bevy::input::touch::TouchPhase::Moved,
            }),
            key(KeyCode::F1, ButtonState::Released, false),
        ];
        let f1 = scancode(KeyCode::F1).expect("F1 has a scancode");
        assert_eq!(
            records(&events),
            [
                Record::Button {
                    code: mouse::LEFT,
                    down: true
                },
                Record::Key { code: f1, down: true },
                Record::Wheel(-WHEEL_DELTA),
                Record::Key { code: f1, down: false },
            ]
        );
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
