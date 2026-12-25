//! The keys' devices, files and messages for core's rules ([`paragon_core::input::bindings`]: the actions' keys, a
//! key's messages, a numbered input's bindings and the state query): the install's keymap and the player's
//! `KeyBindings.ini` read for [`ActionKeys`], the window's records of the keys and buttons as the frame's events
//! ([`records`]) and Bevy's keys and buttons as the devices' state ([`Held`]), the messages core's dispatch lets
//! through sent as core's [`KeyMessage`]s and the frame's numbered inputs kept ([`Inputs`]).

use super::word::{held, mouse_code, scancode};
use bevy::input::ButtonState;
use bevy::input::mouse::{AccumulatedMouseMotion, MouseScrollUnit};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::window::WindowEvent;
use paragon_core::input::bindings::{
    Answer, Bindings, Devices, KeyMessage, Mapper, Pressed, RawInput, Record, WHEEL_DELTA, held_cursor_point,
    swapped_mouse_code,
};
use paragon_core::input::tables::NumberedInput;
use paragon_core::input::word::Modifiers;
use paragon_data::tables::Tables;

/// Each action's two keys (core's [`paragon_core::input::bindings::ActionKeys`]).
#[derive(Resource, Clone, Debug, Default, Deref, DerefMut)]
pub struct ActionKeys(pub paragon_core::input::bindings::ActionKeys);

/// The key bindings' file's name (`SaveKeyBindings` 0x006EA970 and `LoadKeyBindings` 0x006EA8F0 append it to the
/// settings folder).
const KEY_BINDINGS_FILE: &str = "KeyBindings.ini";

fn active_locale(options_file: Option<&std::path::Path>) -> String {
    let locale = crate::ui::options::load_from(options_file).locale().trim().to_owned();
    if locale.is_empty() {
        paragon_assets::language()
    } else {
        locale
    }
}

/// keymap.gda's rows (table 292) for `locale` (matched case-insensitively by GDA column hash), falling back to `EN-US`
/// when `locale` has no column in the worksheet (as `ResetKeys` 0x006EA9F0 queries `GameOptions.Locale`). Rows missing
/// either `Label` or the selected key column cell are skipped.
pub fn keymap_rows_for_locale(install: &paragon_assets::Index, locale: &str) -> Vec<(String, String)> {
    let columns = install.worksheet_columns(292).unwrap_or_default();
    let locale_hash = paragon_formats::gda::hash(locale);
    let key_column = if columns.contains(&locale_hash) && !locale.is_empty() {
        locale_hash
    } else {
        paragon_formats::gda::hash("EN-US")
    };
    let label_column = paragon_formats::gda::hash("Label");
    let rows = install.worksheet_rows(292).unwrap_or_default();
    rows.into_iter()
        .filter_map(|row| {
            let cell = |column: u32| {
                install
                    .worksheet_cell_hashed(292, row, column)
                    .ok()
                    .and_then(|c| c.text().map(str::to_owned))
            };
            Some((cell(label_column)?, cell(key_column)?))
        })
        .collect()
}

/// keymap.gda's rows (table 292) for the active `GameOptions.Locale`, falling back to `EN-US`.
pub fn keymap_rows(install: &paragon_assets::Index) -> Vec<(String, String)> {
    keymap_rows_for_locale(
        install,
        &active_locale(crate::ui::options::env_options_file().as_deref()),
    )
}

/// The key bindings' files as Paragon reads them, in order: the player's `KeyBindings.ini` (the game's, never written),
/// then Paragon's own, which the Options screen's OK writes (as options.rs keeps Paragon's options over DragonAge.ini).
fn key_binding_files(options_file: Option<&std::path::Path>) -> impl Iterator<Item = String> {
    let settings = crate::ui::options::settings_file(KEY_BINDINGS_FILE);
    let own = crate::ui::options::own_settings_file_at(KEY_BINDINGS_FILE, options_file)
        .filter(|p| settings.as_ref() != Some(p));
    [settings, own]
        .into_iter()
        .flatten()
        .filter_map(|p| std::fs::read_to_string(p).ok())
}

impl ActionKeys {
    /// The keys as the game starts with them (core's `load`, `ResetKeys` then `LoadKeyBindings`): keymap.gda's rows and
    /// the key bindings' files.
    pub fn load(install: &paragon_assets::Index) -> Self {
        Self::load_with_options(install, crate::ui::options::env_options_file().as_deref())
    }

    pub(crate) fn load_with_options(install: &paragon_assets::Index, options_file: Option<&std::path::Path>) -> Self {
        let locale = active_locale(options_file);
        let mut keys = Self(paragon_core::input::bindings::ActionKeys::load(
            keymap_rows_for_locale(install, &locale),
            None,
        ));
        keys.load_key_bindings_at(options_file);
        keys
    }

    /// `LoadKeyBindings` (0x006EA8F0): `LoadFromConfig` over the keys as they are, from each of the key bindings'
    /// files.
    pub(crate) fn load_key_bindings_at(&mut self, options_file: Option<&std::path::Path>) {
        for ini in key_binding_files(options_file) {
            self.load_from_config(&ini);
        }
    }

    /// `SaveKeyBindings` (0x006EA970): `SaveToConfig` into Paragon's own file, the slots changed since the last read or
    /// write. The Options screen's OK is its one caller.
    #[cfg(feature = "gui")]
    pub(crate) fn save_key_bindings_at(&mut self, options_file: Option<&std::path::Path>) {
        if let Err(err) = self.try_save_key_bindings_at(options_file) {
            warn!("key bindings: failed to persist key bindings: {err}");
        }
    }

    #[cfg(feature = "gui")]
    pub(crate) fn try_save_key_bindings_at(
        &mut self,
        options_file: Option<&std::path::Path>,
    ) -> std::io::Result<std::path::PathBuf> {
        let path = crate::ui::options::own_settings_file_at(KEY_BINDINGS_FILE, options_file).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "no persistent per-user settings directory available",
            )
        })?;
        let ini = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(err) => return Err(err),
        };
        let text = self.format_for_config(&ini);
        crate::ui::options::try_write_file(&path, &text)?;
        self.clear_changed_for_config();
        Ok(path)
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
    pad: Option<&'a Gamepad>,
    deadzone_left: f32,
    deadzone_right: f32,
    /// Suppresses left-stick movement while the radial wheel is open or waiting to return to center after closing.
    suppress_left_stick: bool,
    /// `SwapMouseButtons`.
    swapped: bool,
    /// False on a focus-loss frame after `ReleaseHeldKeys`/`ReleaseHeldMouseButtons` cleared the device states.
    focused: bool,
}

impl Pressed for Held<'_> {
    fn gamepad(&self, code: u16) -> Option<Answer> {
        let pad = self.pad?;
        // InputWord gamepad codes (0x00882680): ThumbLX, ThumbLY, ThumbRX, ThumbRY.
        // Apply radial deadzone so resting stick drift above Bevy's 0.05 default never causes ghost walking.
        match code {
            32 | 33 => {
                if self.suppress_left_stick {
                    return Some(Answer::Float(0.0));
                }
                let left = pad.left_stick();
                let (lx, ly) = paragon_core::gui::controller::apply_radial_deadzone(left.x, left.y, self.deadzone_left);
                Some(Answer::Float(if code == 32 { lx } else { ly }))
            }
            34 | 35 => {
                let right = pad.right_stick();
                let (rx, ry) =
                    paragon_core::gui::controller::apply_radial_deadzone(right.x, right.y, self.deadzone_right);
                Some(Answer::Float(if code == 34 { rx } else { ry }))
            }
            // Digital gamepad buttons are owned exclusively by `input::controller` rather than PC's legacy
            // `RegisterActions` gamepad entries.
            _ => None,
        }
    }

    fn key_down(&self, code: u16) -> bool {
        self.focused && self.keys.get_pressed().any(|k| scancode(*k) == Some(code))
    }
    fn button_down(&self, code: u16) -> bool {
        self.focused
            && self
                .buttons
                .get_pressed()
                .any(|b| engine_mouse_code(*b, self.swapped) == Some(code))
    }
}

/// The numbered inputs this frame, already through the groups' gate: what systems read in place of the keyboard.
#[derive(Resource, Debug, Default)]
pub struct Inputs {
    down: HashSet<NumberedInput>,
    ints: Vec<(NumberedInput, i32)>,
    floats: Vec<(NumberedInput, f32)>,
    /// Each pair-bound input's `AxisPair` this frame.
    pairs: HashMap<NumberedInput, (i32, i32)>,
    /// Mod-registered custom action names whose chord is currently held this frame.
    custom_down: HashSet<String>,
}

impl Inputs {
    /// `IsDown` (0x00892340).
    pub fn is_down(&self, input: NumberedInput) -> bool {
        self.down.contains(&input)
    }

    /// Whether a registered custom/mod action (e.g. `"PhotoCamForward"`) is currently held down this frame.
    pub fn is_custom_down(&self, action: &str) -> bool {
        self.custom_down.contains(action)
    }

    /// `Input::IntValue` (0x008924F0): the input's first binding's value as an int; 0 when the groups on bar the input
    /// (`AllowsInput`) or the input has no binding.
    pub fn int_value(&self, input: NumberedInput) -> i32 {
        self.ints.iter().find(|(i, _)| *i == input).map_or(0, |&(_, v)| v)
    }

    pub fn float_value(&self, input: NumberedInput) -> f32 {
        self.floats.iter().find(|(i, _)| *i == input).map_or(0.0, |&(_, f)| f)
    }

    /// A test's input held down, as `read` keeps one whose key is down and the groups let through.
    #[cfg(test)]
    pub fn hold(&mut self, input: NumberedInput) {
        self.down.insert(input);
    }

    /// Releases a test's held input.
    #[cfg(test)]
    pub fn release(&mut self, input: NumberedInput) {
        self.down.remove(&input);
    }

    /// `Input::AxisPair` (0x00892670): the input's first binding's two keys' values as ints; (0, 0) when the groups on
    /// bar the input (`AllowsInput`), or the binding has no second key or no first. The chord flag is not read.
    pub fn axis_pair(&self, input: NumberedInput) -> (i32, i32) {
        self.pairs.get(&input).copied().unwrap_or((0, 0))
    }
}

pub(super) fn add_systems(app: &mut App) {
    app.init_resource::<Registered>()
        .init_resource::<Inputs>()
        .init_resource::<KeyRemap>()
        .add_message::<KeyMessage>()
        .configure_sets(PreUpdate, super::InputSet::Read.after(bevy::input::InputSystems))
        .add_systems(PreUpdate, (register, read).chain().in_set(super::InputSet::Read));
}

#[cfg(test)]
pub(crate) fn test_bindings(app: &mut App) {
    app.add_message::<WindowEvent>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<AccumulatedMouseMotion>()
        .init_resource::<Time<Real>>()
        .init_resource::<paragon_core::input::InputState>()
        .init_resource::<ActionKeys>();
    add_systems(app);
}

/// The mapper and the bindings, rebuilt when the actions' keys change, and the devices' state between frames.
#[derive(Resource, Debug, Default)]
pub struct Registered {
    mapper: Mapper,
    bindings: Bindings,
    /// The keyboard's and the buttons' state as the last frame's read left them, the modifiers of its mouse read and
    /// the buttons' last presses (core's [`RawInput`]).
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
/// pixel-unit scroll (a touchpad's, which DirectInput has none of) is Paragon's own: one notch a frame by the sign of
/// the frame's sum, after the other records.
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
/// input to the remap (core's `Mapper::dispatch`); each numbered input's state through the gate. A mouse button's press
/// is stamped with the real clock's milliseconds, as DirectInput stamps its records.
#[expect(
    clippy::too_many_arguments,
    reason = "reads window input, action keys, remap, and mod keymap state"
)]
pub fn read(
    keys: Res<ButtonInput<KeyCode>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    pads: Query<&Gamepad>,
    mut window: MessageReader<WindowEvent>,
    motion: Res<AccumulatedMouseMotion>,
    time: Res<Time<Real>>,
    input: Res<paragon_core::input::InputState>,
    mut registered: ResMut<Registered>,
    mut inputs: ResMut<Inputs>,
    mut messages: MessageWriter<KeyMessage>,
    mod_actions: Option<MessageWriter<paragon_plugin::hooks::ModKeyActionFired>>,
    mod_options: Option<Res<paragon_plugin::options::ModOptionsRegistry>>,
    pointer: super::controls::Pointer,
    mouse_buttons: Option<Res<super::controls::MouseButtons>>,
    (camera, controller, controller_config): (
        Option<Res<crate::camera::GameCamera>>,
        Option<Res<super::controller::ControllerState>>,
        Option<Res<super::controller::ControllerConfig>>,
    ),
    (mut action_keys, mut remap): (ResMut<ActionKeys>, ResMut<KeyRemap>),
) {
    // Sync active modal keymaps from `ModOptionsRegistry` into `ActionKeys` before dispatching events.
    if let Some(opts) = mod_options.as_deref() {
        let desired = opts.active_keymaps();
        if action_keys.active_keymaps() != desired {
            let current: Vec<String> = action_keys.active_keymaps().iter().cloned().collect();
            for km in current {
                if !desired.contains(&km) {
                    action_keys.bypass_change_detection().set_keymap_active(&km, false);
                }
            }
            for km in desired {
                action_keys.bypass_change_detection().set_keymap_active(km, true);
            }
        }
    }

    // `MouseButtons` has the left button act exactly when `SwapMouseButtons` is set (controls.rs).
    let swapped = mouse_buttons.is_some_and(|b| b.act == MouseButton::Left);
    let mut focus_lost = false;
    let mut window_events = Vec::new();
    for event in window.read() {
        if matches!(event, WindowEvent::WindowFocused(focused) if !focused.focused) {
            focus_lost = true;
        }
        window_events.push(event);
    }
    let raw = &mut registered.raw;
    let events = if focus_lost {
        // `ReleaseHeldKeys` (0x0087EE80) and `ReleaseHeldMouseButtons` (0x0087EF30) run on acquisition loss so held
        // keys (such as Tab glow) and mouse buttons emit synthetic releases instead of sticking across Alt+Tab.
        raw.release_held(swapped)
    } else {
        let records = records(window_events);
        // The wheel's and the motion's words take no modifiers, and an axis that did not move makes no event.
        let moved = (motion.delta.x != 0.0, motion.delta.y != 0.0);
        raw.poll(&records, swapped, moved, time.elapsed().as_millis() as u32)
    };
    // The Win32 poll has no gamepad. Supply analog stick axes from one Bevy device, with radial deadzones applied,
    // only while the game owns focus, controller input is enabled, and the console radial quickbar wheel is not
    // capturing the pad. Digital gamepad buttons are owned exclusively by `input::controller`.
    let defaults = super::controller::ControllerConfig::default();
    let deadzone_left = controller_config
        .as_deref()
        .map_or(defaults.deadzone_left, |c| c.deadzone_left);
    let deadzone_right = controller_config
        .as_deref()
        .map_or(defaults.deadzone_right, |c| c.deadzone_right);
    let controller_disabled = controller_config
        .as_deref()
        .is_some_and(|c| c.preference == paragon_core::gui::controller::ControllerPreference::Disabled);
    let radial_captures_pad = controller.as_deref().is_some_and(|c| c.radial_open);
    let suppress_left_stick = controller
        .as_deref()
        .is_some_and(|c| c.radial_open || c.require_left_stick_neutral);
    let pad = if pointer.focused() && !focus_lost && !radial_captures_pad && !controller_disabled {
        pads.iter().find(|pad| {
            let left = pad.left_stick();
            let right = pad.right_stick();
            paragon_core::gui::controller::apply_radial_deadzone(left.x, left.y, deadzone_left) != (0.0, 0.0)
                || paragon_core::gui::controller::apply_radial_deadzone(right.x, right.y, deadzone_right) != (0.0, 0.0)
        })
    } else {
        None
    };
    // `RefreshDeviceStates` (0x0087DDC0), `Poll`'s end: the state as Bevy's keys and buttons hold it after the frame's.
    if focus_lost {
        // Bevy lets go of its keys as the window loses the keyboard (`keyboard_input_system`, on `KeyboardFocusLost`)
        // and keeps its mouse buttons, whose releases go to the window that took the focus. Let go here too, no frame
        // that follows takes them as held again, here or in the state query.
        buttons.release_all();
        raw.refresh_device_states([], []);
    } else {
        raw.refresh_device_states(
            keys.get_pressed().filter_map(|k| scancode(*k)),
            buttons.get_pressed().filter_map(|b| mouse_code(*b)),
        );
    }
    let modifiers = if focus_lost { Modifiers::NONE } else { held(&keys) };
    let modes = &input.modes;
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
    let mode_switched = controller.as_deref().is_some_and(|c| c.mode_switched_this_frame);
    if !mode_switched {
        messages.write_batch(dispatched.messages.into_iter().filter_map(KeyMessage::from_text));
        if let Some(mut mod_actions) = mod_actions {
            for action in dispatched.custom_actions {
                mod_actions.write(paragon_plugin::hooks::ModKeyActionFired { action });
            }
        }
    }

    let pressed = Held {
        keys: &keys,
        buttons: &buttons,
        pad,
        deadzone_left,
        deadzone_right,
        suppress_left_stick,
        swapped,
        focused: !focus_lost,
    };
    let moved = if focus_lost {
        IVec2::ZERO
    } else {
        motion.delta.round().as_ivec2()
    };
    let devices = Devices {
        pressed: &pressed,
        modifiers,
        motion: (moved.x, moved.y),
        cursor: held_cursor_point(
            camera.is_some_and(|c| c.cursor_held),
            pointer.physical().map(|p| (p.x, p.y)),
        ),
    };
    inputs.custom_down = action_keys
        .held_custom_actions(|word| {
            matches!(
                devices.state(word),
                Some(paragon_core::input::bindings::Answer::Bool(true))
            )
        })
        .into_iter()
        .collect();
    let modal_active = action_keys.has_active_keymap();
    let frame = registered.bindings.read(&devices, |input| {
        if modal_active
            && !matches!(
                input,
                NumberedInput::CursorPosition
                    | NumberedInput::GUILeftCursorButton
                    | NumberedInput::GUIMiddleCursorButton
                    | NumberedInput::GUIRightCursorButton
            )
        {
            return false;
        }
        modes.allows_input(input)
    });
    inputs.ints = frame.ints;
    inputs.floats = frame.floats;
    inputs.down = frame.down.into_iter().collect();
    inputs.pairs = frame.pairs.into_iter().collect();
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::input::bindings::{Answer, NO_CURSOR_POINT};
    use paragon_core::input::word::{InputWord, mouse};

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
                pad: None,
                deadzone_left: 0.24,
                deadzone_right: 0.27,
                suppress_left_stick: false,
                swapped,
                focused: true,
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

    /// `Input::AxisPair` 0x00892670: `Inputs::axis_pair` holds what `read` stored; an input it did not store (barred,
    /// or no pair) is (0, 0).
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

    /// The window's records are DirectInput's, in the order they came (`Poll` 0x008804F0 reads buffered records): a key
    /// by its scancode, a button by its code before the swap, a wheel's line as a notch's data; a held key's repeat and
    /// a key the game has no scancode for make none.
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

    #[cfg(feature = "gui")]
    #[test]
    fn failed_keybinding_write_preserves_dirty_flags_for_subsequent_retry() {
        use paragon_core::input::tables::Action;

        let dir = std::env::temp_dir().join(format!("paragon-keybind-retry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Block the target directory with a regular file so the first write fails.
        let blocked_dir = dir.join("settings");
        std::fs::write(&blocked_dir, b"not-a-dir").unwrap();
        let options_file = blocked_dir.join("options.ini");

        let mut keys = ActionKeys::default();
        let new_key = InputWord::key(0x21); // DIK_F
        keys.set_key(Action::QuickSave, 0, new_key);

        assert!(
            keys.try_save_key_bindings_at(Some(&options_file)).is_err(),
            "first write must fail when settings dir is blocked"
        );

        // Unblock the directory and retry without modifying the key again.
        std::fs::remove_file(&blocked_dir).unwrap();
        let written_path = keys
            .try_save_key_bindings_at(Some(&options_file))
            .expect("retry after unblocking must succeed");
        let contents = std::fs::read_to_string(&written_path).unwrap();
        assert!(
            contents.contains("QuickSave_0="),
            "retry must persist the pending keybinding change, got: {contents}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Losing window focus (Alt+Tab) releases held keys and mouse buttons (`ReleaseHeldKeys` 0x0087EE80,
    /// `ReleaseHeldMouseButtons` 0x0087EF30) so Tab object glow and held mouse actions do not stick.
    #[test]
    fn window_focus_loss_releases_held_tab_glow_and_mouse_buttons() {
        use paragon_core::input::{InputState, modes::Slot, tables::Group};

        let mut app = App::new();
        test_bindings(&mut app);
        app.insert_resource(ActionKeys(paragon_core::input::bindings::ActionKeys::load(
            Vec::<(String, String)>::new(),
            None,
        )));
        let world = app.world_mut();
        world
            .resource_mut::<InputState>()
            .modes
            .activate(Slot::Cursor, Group::CursorOverStaticGeometry);

        // Frame 1: hold Tab (HighlightObjects) and RMB (PreMoveCharacterToLocation).
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Tab);
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        world.write_message(key(KeyCode::Tab, ButtonState::Pressed, false));
        world.write_message(WindowEvent::MouseButtonInput(bevy::input::mouse::MouseButtonInput {
            button: MouseButton::Right,
            state: ButtonState::Pressed,
            window: Entity::PLACEHOLDER,
        }));
        world.run_schedule(PreUpdate);
        let pressed: Vec<KeyMessage> = world.resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert!(pressed.contains(&KeyMessage::ObjectGlow(true)));
        assert!(pressed.contains(&KeyMessage::PreMoveCharacterToLocation));
        assert!(world.resource::<Inputs>().is_down(NumberedInput::ObjectGlowEnabled));

        // Frame 2: Alt+Tab focus loss without key/button release records must emit synthetic releases.
        world.write_message(WindowEvent::WindowFocused(bevy::window::WindowFocused {
            window: Entity::PLACEHOLDER,
            focused: false,
        }));
        world.run_schedule(PreUpdate);
        let released: Vec<KeyMessage> = world.resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert!(released.contains(&KeyMessage::ObjectGlow(false)));
        assert!(released.contains(&KeyMessage::MoveCharacterToLocation));
        assert!(!world.resource::<Inputs>().is_down(NumberedInput::ObjectGlowEnabled));
        // The button's own release went to the window that took the focus: the read lets go of it, as Bevy's keyboard
        // system lets go of the keys on `KeyboardFocusLost` (that system is not in this schedule, so the test does it).
        assert_eq!(world.resource::<ButtonInput<MouseButton>>().get_pressed().count(), 0);
        world.resource_mut::<ButtonInput<KeyCode>>().release_all();

        // Frame 3: nothing is held, so no release is sent twice and no input reads as down again.
        world.run_schedule(PreUpdate);
        let next: Vec<KeyMessage> = world.resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert!(next.is_empty());
        assert!(!world.resource::<Inputs>().is_down(NumberedInput::ObjectGlowEnabled));
        assert_eq!(world.resource::<ButtonInput<MouseButton>>().get_pressed().count(), 0);
    }

    /// `Inputs::int_value` (0x008924F0) returns rounded mouse delta for `CameraControlModeYaw` when allowed and 0 when
    /// barred by an active blocking group.
    #[test]
    fn inputs_int_value_reads_camera_yaw_only_when_allowed() {
        use paragon_core::input::{InputState, tables::Group};

        let mut app = App::new();
        test_bindings(&mut app);
        let world = app.world_mut();
        world.resource_mut::<AccumulatedMouseMotion>().delta = Vec2::new(11.6, -4.0);
        world.run_schedule(PreUpdate);
        assert_eq!(
            world
                .resource::<Inputs>()
                .int_value(NumberedInput::CameraControlModeYaw),
            12
        );

        world.resource_mut::<InputState>().modes.push(Group::Console);
        world.run_schedule(PreUpdate);
        assert_eq!(
            world
                .resource::<Inputs>()
                .int_value(NumberedInput::CameraControlModeYaw),
            0
        );
    }

    /// `keymap_rows_for_locale` selects the active `GameOptions.Locale` column (matched case-insensitively by GDA
    /// column hash) and falls back to `EN-US` when the locale column is missing or empty (0x006EA9F0).
    #[test]
    fn keymap_rows_for_locale_uses_active_locale_with_en_us_fallback() {
        use crate::scripting::install_data::test_table;
        use paragon_core::input::tables::Action;
        use paragon_formats::gda::Cell::{Int, Text};

        let dir = std::env::temp_dir().join(format!("paragon-keymap-locale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let install = paragon_assets::Index::build(&dir, None, None).unwrap();
        install.add_virtual_file(
            "test",
            "m2da_base.gda",
            test_table(&["ID", "Worksheet"], &[&[Int(292), Text("keymap".into())]]),
        );
        install.add_virtual_file(
            "test",
            "keymap.gda",
            test_table(
                &["ID", "Label", "EN-US", "FR-FR"],
                &[
                    &[
                        Int(0),
                        Text("RunCharacterForward_0".into()),
                        Text("Keyboard::Button_W".into()),
                        Text("Keyboard::Button_Z".into()),
                    ],
                    &[
                        Int(1),
                        Text("RunCharacterLeft_0".into()),
                        Text("Keyboard::Button_Q".into()),
                        Text("Keyboard::Button_A".into()),
                    ],
                ],
            ),
        );

        assert_eq!(
            keymap_rows_for_locale(&install, "fr-fr"),
            [
                ("RunCharacterForward_0".into(), "Keyboard::Button_Z".into()),
                ("RunCharacterLeft_0".into(), "Keyboard::Button_A".into()),
            ]
        );
        assert_eq!(
            keymap_rows_for_locale(&install, "FR-FR"),
            [
                ("RunCharacterForward_0".into(), "Keyboard::Button_Z".into()),
                ("RunCharacterLeft_0".into(), "Keyboard::Button_A".into()),
            ]
        );
        assert_eq!(
            keymap_rows_for_locale(&install, "ja-jp"),
            [
                ("RunCharacterForward_0".into(), "Keyboard::Button_W".into()),
                ("RunCharacterLeft_0".into(), "Keyboard::Button_Q".into()),
            ]
        );
        assert_eq!(
            keymap_rows_for_locale(&install, ""),
            [
                ("RunCharacterForward_0".into(), "Keyboard::Button_W".into()),
                ("RunCharacterLeft_0".into(), "Keyboard::Button_Q".into()),
            ]
        );

        let options_file = dir.join("options.ini");
        std::fs::write(&options_file, "[GameOptions]\nLocale=fr-fr\n").unwrap();
        let locale = active_locale(Some(&options_file));
        assert_eq!(locale, "fr-fr");
        let keys = paragon_core::input::bindings::ActionKeys::load(keymap_rows_for_locale(&install, &locale), None);
        assert_eq!(keys.get(Action::RunCharacterForward, 0), InputWord::key(0x2C));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gamepad_stick_drift_below_radial_deadzone_reads_zero() {
        let keys = ButtonInput::default();
        let buttons = ButtonInput::default();
        let mut pad = Gamepad::default();
        // Resting drift above Bevy's 0.05 default but below our 0.24 radial deadzone must stay zero.
        pad.analog_mut().set(GamepadAxis::LeftStickX, 0.12);
        pad.analog_mut().set(GamepadAxis::LeftStickY, -0.08);
        let pressed = Held {
            keys: &keys,
            buttons: &buttons,
            pad: Some(&pad),
            deadzone_left: 0.24,
            deadzone_right: 0.27,
            suppress_left_stick: false,
            swapped: false,
            focused: true,
        };
        assert_eq!(pressed.gamepad(32), Some(Answer::Float(0.0)));
        assert_eq!(pressed.gamepad(33), Some(Answer::Float(0.0)));

        // Full deflection still reads exact -1.0, and LB/RB are not bound to legacy PC targeting inputs.
        pad.analog_mut().set(GamepadAxis::LeftStickX, -1.0);
        pad.analog_mut().set(GamepadAxis::LeftStickY, 0.0);
        pad.analog_mut().set(GamepadAxis::RightStickX, 0.8);
        pad.digital_mut().press(GamepadButton::LeftTrigger);
        pad.digital_mut().press(GamepadButton::RightTrigger);
        let pressed = Held {
            keys: &keys,
            buttons: &buttons,
            pad: Some(&pad),
            deadzone_left: 0.24,
            deadzone_right: 0.27,
            suppress_left_stick: false,
            swapped: false,
            focused: true,
        };
        assert_eq!(pressed.gamepad(32), Some(Answer::Float(-1.0)));
        assert_eq!(pressed.gamepad(33), Some(Answer::Float(0.0)));
        assert_eq!(pressed.gamepad(8), None);
        assert_eq!(pressed.gamepad(9), None);

        // Post-radial neutral latch suppresses left-stick movement while leaving right-stick camera free.
        let latched = Held {
            keys: &keys,
            buttons: &buttons,
            pad: Some(&pad),
            deadzone_left: 0.24,
            deadzone_right: 0.27,
            suppress_left_stick: true,
            swapped: false,
            focused: true,
        };
        assert_eq!(latched.gamepad(32), Some(Answer::Float(0.0)));
        assert_eq!(latched.gamepad(33), Some(Answer::Float(0.0)));
        assert!(matches!(latched.gamepad(34), Some(Answer::Float(v)) if v > 0.5));
    }
}
