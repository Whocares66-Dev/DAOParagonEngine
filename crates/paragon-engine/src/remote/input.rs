//! The player's hands through the remote control (`paragon/input`): keys, mouse buttons, the mouse's motion, the wheel
//! and the pointer's place, written as the window's own input messages (KeyboardInput, MouseButtonInput, MouseMotion,
//! MouseWheel, CursorMoved), each beside its record in the window's ordered stream (`WindowEvent`, as bevy_winit writes
//! both, which the input's read takes), and a pointer of its own, so Bevy's input systems make of them what they make
//! of a player's: the camera, the walk, the quickbar and the interface take them by the same path. A test or a helper
//! drives the hero with the controls instead of around them.
//!
//! The parameters, any together, applied in this order:
//! - `cursor`: [x, y], the pointer's place in the window's logical pixels (from its top left).
//! - `key` or `keys`: a key or keys by Bevy's KeyCode names ("KeyW", "Space", "Digit1", "F5", "ArrowUp", "ShiftLeft"),
//!   pressed now and released after `seconds` (absent or 0: at the next frame, a tap); `action` "press" or "release"
//!   instead holds or lets go without a timed release.
//! - `button`: "Left", "Right" or "Middle", the same way (with `seconds` and `action`).
//! - `pad` or `pads`: a controller's button or buttons by Bevy's GamepadButton names ("South", "DPadUp",
//!   "LeftTrigger2", "Start"), the same way, on a controller of the remote's own that its first button connects.
//! - `stick`: [x, y] of that controller's left stick, and `look`: of its right, -1 to 1 (up and right positive), the same
//!   way: a release lets it go to its middle.
//! - `motion`: [dx, dy] of the mouse (the raw motion the camera's orbit reads), spread evenly over `frames` (default
//!   1).
//! - `wheel`: notches (positive away from the player: in toward the close view), as lines.
//!
//! The remote's input needs no focus and never asks the system for one. An unfocused window's movies take no event
//! (`HandleEvent` 0x009503F0 answers 0 to a movie without its focus flag, paragon-gui's `MovieInput::admit`), and a
//! player's never reaches one, since the player's click itself activates the window; the remote's reached the world
//! but no movie while another application's window was in front (the party picker's Accept refused, its stage's
//! followers still chosen). So its hands at the window are the movies' focus ([`GuiInput::attend`]): the drive tells
//! each movie SetFocus where the window's KillFocus took the flag, and the movies admit what follows. The window is
//! left as the system has it: `Window::focused` set is a request bevy_winit answers with winit's `focus_window`
//! (`changed_windows`), which on macOS activates the app over the one the person is using, and `WindowFocused` is the
//! system's word, which the cursor's clip (`on_window_message`), the exclusive device and the sound's mute follow.

use crate::remote::{bad, float3, param, param_f64, param_str, param_u64};
#[cfg(feature = "gui")]
use crate::ui::gui::remote_hooks::GuiInput;
use bevy::ecs::system::SystemParam;
use bevy::input::ButtonState;
use bevy::input::gamepad::{
    Gamepad, GamepadAxis, GamepadButton, RawGamepadAxisChangedEvent, RawGamepadButtonChangedEvent, RawGamepadEvent,
};
use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::input::mouse::{MouseButtonInput, MouseMotion, MouseScrollUnit, MouseWheel};
use bevy::input::touch::TouchPhase;
use bevy::prelude::*;
use bevy::remote::BrpResult;
use bevy::window::{CursorMoved, PrimaryWindow, WindowEvent};
use serde_json::{Value, json};

/// What is still to be sent: timed releases and the rest of a spread motion.
#[derive(Resource, Default)]
pub struct PendingInput {
    releases: Vec<(f64, Release)>,
    motion: Option<(Vec2, u32)>,
    /// Buttons pressed the frame after the cursor set in the same call, each with a tap's hold (none for a press): the
    /// pick reads the cursor's place of the frame before, so a click sent with its cursor acted where the cursor had
    /// been.
    presses: Vec<(MouseButton, Option<f64>)>,
    /// The remote's own controller, once one of its buttons was asked for.
    pad: Option<Entity>,
}

impl PendingInput {
    /// The remote's own controller, connected by the first of its buttons or sticks used.
    fn controller(&mut self, commands: &mut Commands) -> Entity {
        *self.pad.get_or_insert_with(|| {
            commands
                .spawn((Gamepad::default(), Name::new("Remote controller")))
                .id()
        })
    }
}

#[derive(Clone, Copy)]
enum Release {
    Key(KeyCode),
    Button(MouseButton),
    Pad(GamepadButton),
    Axis(GamepadAxis),
}

/// A key by its KeyCode name.
fn key_code(name: &str) -> Option<KeyCode> {
    use KeyCode::*;
    const LETTERS: [KeyCode; 26] = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR,
        KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    ];
    const DIGITS: [KeyCode; 10] = [
        Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
    ];
    const FUNCTIONS: [KeyCode; 12] = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12];
    if let Some(c) = name.strip_prefix("Key").filter(|c| c.len() == 1) {
        let c = c.chars().next()?.to_ascii_uppercase();
        return c.is_ascii_uppercase().then(|| LETTERS[(c as u8 - b'A') as usize]);
    }
    if let Some(d) = name.strip_prefix("Digit").and_then(|d| d.parse::<usize>().ok()) {
        return DIGITS.get(d).copied();
    }
    if let Some(f) = name.strip_prefix('F').and_then(|f| f.parse::<usize>().ok()) {
        return f.checked_sub(1).and_then(|i| FUNCTIONS.get(i).copied());
    }
    Some(match name {
        "Space" => Space,
        "Enter" => Enter,
        "Escape" => Escape,
        "Tab" => Tab,
        "Backspace" => Backspace,
        "ShiftLeft" => ShiftLeft,
        "ShiftRight" => ShiftRight,
        "ControlLeft" => ControlLeft,
        "ControlRight" => ControlRight,
        "AltLeft" => AltLeft,
        "AltRight" => AltRight,
        "ArrowUp" => ArrowUp,
        "ArrowDown" => ArrowDown,
        "ArrowLeft" => ArrowLeft,
        "ArrowRight" => ArrowRight,
        "PageUp" => PageUp,
        "PageDown" => PageDown,
        "Home" => Home,
        "End" => End,
        "Insert" => Insert,
        "Delete" => Delete,
        "Backquote" => Backquote,
        "Minus" => Minus,
        "Equal" => Equal,
        "BracketLeft" => BracketLeft,
        "BracketRight" => BracketRight,
        "Comma" => Comma,
        "Period" => Period,
        "Slash" => Slash,
        "NumpadDivide" => NumpadDivide,
        "NumpadMultiply" => NumpadMultiply,
        "NumpadSubtract" => NumpadSubtract,
        "NumpadAdd" => NumpadAdd,
        "NumpadEnter" => NumpadEnter,
        _ => return None,
    })
}

fn button(name: &str) -> Option<MouseButton> {
    match name {
        "Left" => Some(MouseButton::Left),
        "Right" => Some(MouseButton::Right),
        "Middle" => Some(MouseButton::Middle),
        _ => None,
    }
}

/// A controller's button by its GamepadButton name.
fn pad_button(name: &str) -> Option<GamepadButton> {
    use GamepadButton::*;
    [
        South,
        East,
        North,
        West,
        LeftTrigger,
        LeftTrigger2,
        RightTrigger,
        RightTrigger2,
        Select,
        Start,
        LeftThumb,
        RightThumb,
        DPadUp,
        DPadDown,
        DPadLeft,
        DPadRight,
    ]
    .into_iter()
    .find(|b| format!("{b:?}") == name)
}

/// The change of a button of the remote's controller, as the system's controllers' changes come.
fn pad_message(gamepad: Entity, button: GamepadButton, state: ButtonState) -> RawGamepadEvent {
    let value = if state.is_pressed() { 1.0 } else { 0.0 };
    RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(gamepad, button, value))
}

/// The change of a stick of the remote's controller along one of its axes.
fn axis_message(gamepad: Entity, axis: GamepadAxis, value: f32) -> RawGamepadEvent {
    RawGamepadEvent::Axis(RawGamepadAxisChangedEvent::new(gamepad, axis, value))
}

fn key_message(window: Entity, code: KeyCode, name: &str, state: ButtonState, shift: bool) -> KeyboardInput {
    // The key's logical value: its character for a letter or digit (with its text when pressed), else unidentified
    // (Paragon reads the key codes; the interface's text fields read the text). A letter is a capital while a Shift is
    // held (pressed by an earlier call), as the system's keyboard layout gives it.
    let c = name
        .strip_prefix("Key")
        .or_else(|| name.strip_prefix("Digit"))
        .filter(|c| c.len() == 1)
        .map(|c| {
            if shift {
                c.to_ascii_uppercase()
            } else {
                c.to_ascii_lowercase()
            }
        });
    let (logical_key, text) = match &c {
        Some(c) => (
            Key::Character(c.as_str().into()),
            (state == ButtonState::Pressed).then(|| c.as_str().into()),
        ),
        None => (Key::Unidentified(NativeKey::Unidentified), None),
    };
    KeyboardInput {
        key_code: code,
        logical_key,
        state,
        text,
        repeat: false,
        window,
    }
}

/// A typed input message and its record in the window's ordered stream, as bevy_winit writes the two.
fn send<M: Message + Clone + Into<WindowEvent>>(
    records: &mut MessageWriter<WindowEvent>,
    messages: &mut MessageWriter<M>,
    message: M,
) {
    records.write(message.clone().into());
    messages.write(message);
}

#[derive(SystemParam)]
pub(super) struct InputMessages<'w> {
    records: MessageWriter<'w, WindowEvent>,
    keys: MessageWriter<'w, KeyboardInput>,
    buttons: MessageWriter<'w, MouseButtonInput>,
    cursor: MessageWriter<'w, CursorMoved>,
    wheel: MessageWriter<'w, MouseWheel>,
    pads: MessageWriter<'w, RawGamepadEvent>,
}

/// `paragon/input`: see the module's head.
pub(super) fn input(
    In(params): In<Option<Value>>,
    windows: Query<(Entity, Option<&Window>), With<PrimaryWindow>>,
    time: Res<Time<Real>>,
    mut pending: ResMut<PendingInput>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mut messages: InputMessages,
    #[cfg(feature = "gui")] mut gui: Option<ResMut<GuiInput>>,
    mut commands: Commands,
) -> BrpResult {
    let params = params.as_ref();
    let get = |name: &str| param(params, name);
    let Some((window, _window)) = windows.iter().next() else {
        return Err(bad("no window"));
    };
    let now = time.elapsed_secs_f64();
    let seconds = param_f64(params, "seconds").unwrap_or(0.0).max(0.0);
    let action = param_str(params, "action").unwrap_or("tap");
    if !matches!(action, "tap" | "press" | "release") {
        return Err(bad("action: tap, press or release"));
    }
    let state = if action == "release" {
        ButtonState::Released
    } else {
        ButtonState::Pressed
    };
    let mut done = Vec::new();
    // The interface's part of the remote's hands: its pointer and the movies' focus. Without the interface there is
    // none to give them to.
    #[cfg(feature = "gui")]
    let mut made = None;
    #[cfg(feature = "gui")]
    let hands: &mut GuiInput = match gui.as_deref_mut() {
        Some(gui) => gui,
        None => made.insert(GuiInput::default()),
    };
    #[cfg(feature = "gui")]
    hands.attend();

    if let Some(at @ Value::Array(_)) = get("cursor") {
        let Some([x, y, _]) = float3(Some(at)) else {
            return Err(bad("cursor: [x, y]"));
        };
        // A pointer of its own, not the window's: setting the window's moves the player's mouse (#311). The readers
        // take it before the window's (controls.rs `Pointer`, gui.rs), Bevy's own from the message.
        // The interface reads this pointer first.
        #[cfg(feature = "gui")]
        {
            let scale = _window.map_or(1.0, Window::scale_factor);
            hands.point(f64::from(x * scale), f64::from(y * scale));
        }
        send(
            &mut messages.records,
            &mut messages.cursor,
            CursorMoved {
                window,
                position: Vec2::new(x, y),
                delta: None,
            },
        );
        done.push(json!({ "cursor": [x, y] }));
    }

    let shift = keys.is_some_and(|keys| keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]));
    let keys = get("keys")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    for name in param_str(params, "key").into_iter().chain(keys) {
        let code = key_code(name).ok_or_else(|| bad(format!("unknown key {name}")))?;
        send(
            &mut messages.records,
            &mut messages.keys,
            key_message(window, code, name, state, shift),
        );
        if action == "tap" {
            pending.releases.push((now + seconds, Release::Key(code)));
        }
        done.push(json!({ "key": name, "action": action, "seconds": seconds }));
    }

    if let Some(name) = param_str(params, "button") {
        let button = button(name).ok_or_else(|| bad("button: Left, Right or Middle"))?;
        let hold = (action == "tap").then_some(seconds);
        if action != "release" && get("cursor").is_some() {
            pending.presses.push((button, hold));
        } else {
            send(
                &mut messages.records,
                &mut messages.buttons,
                MouseButtonInput { button, state, window },
            );
            if let Some(seconds) = hold {
                pending.releases.push((now + seconds, Release::Button(button)));
            }
        }
        done.push(json!({ "button": name, "action": action, "seconds": seconds }));
    }

    let pads = get("pads")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    for name in param_str(params, "pad").into_iter().chain(pads) {
        let button = pad_button(name).ok_or_else(|| bad(format!("unknown controller button {name}")))?;
        let gamepad = pending.controller(&mut commands);
        messages.pads.write(pad_message(gamepad, button, state));
        if action == "tap" {
            pending.releases.push((now + seconds, Release::Pad(button)));
        }
        done.push(json!({ "pad": name, "action": action, "seconds": seconds }));
    }

    for (name, across, up) in [
        ("stick", GamepadAxis::LeftStickX, GamepadAxis::LeftStickY),
        ("look", GamepadAxis::RightStickX, GamepadAxis::RightStickY),
    ] {
        let Some(tilt @ Value::Array(_)) = get(name) else {
            continue;
        };
        let Some([x, y, _]) = float3(Some(tilt)) else {
            return Err(bad(format!("{name}: [x, y]")));
        };
        let gamepad = pending.controller(&mut commands);
        for (axis, value) in [(across, x), (up, y)] {
            let value = if state.is_pressed() {
                value.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            messages.pads.write(axis_message(gamepad, axis, value));
            if action == "tap" {
                pending.releases.push((now + seconds, Release::Axis(axis)));
            }
        }
        done.push(json!({ (name): [x, y], "action": action, "seconds": seconds }));
    }

    if let Some(motion @ Value::Array(_)) = get("motion") {
        let Some([x, y, _]) = float3(Some(motion)) else {
            return Err(bad("motion: [dx, dy]"));
        };
        let frames = param_u64(params, "frames").unwrap_or(1).clamp(1, 600) as u32;
        pending.motion = Some((Vec2::new(x, y), frames));
        done.push(json!({ "motion": [x, y], "frames": frames }));
    }

    if let Some(n) = param_f64(params, "wheel") {
        send(
            &mut messages.records,
            &mut messages.wheel,
            MouseWheel {
                unit: MouseScrollUnit::Line,
                x: 0.0,
                y: n as f32,
                window,
                phase: TouchPhase::Moved,
            },
        );
        done.push(json!({ "wheel": n }));
    }

    #[cfg(feature = "gui")]
    if let Some(made) = made {
        commands.insert_resource(made);
    }
    if done.is_empty() {
        return Err(bad(
            "nothing to send: cursor, key, keys, button, pad, pads, motion or wheel",
        ));
    }
    Ok(json!({ "sent": done }))
}

/// Each frame: the releases whose time has come, the presses held back a frame for their cursor, and a frame's share
/// of a spread motion.
pub fn drain_input(
    time: Res<Time<Real>>,
    mut pending: ResMut<PendingInput>,
    windows: Query<Entity, With<PrimaryWindow>>,
    mut keys: MessageWriter<KeyboardInput>,
    mut buttons: MessageWriter<MouseButtonInput>,
    mut motion: MessageWriter<MouseMotion>,
    mut records: MessageWriter<WindowEvent>,
    mut pads: MessageWriter<RawGamepadEvent>,
) {
    let Ok(window) = windows.single() else { return };
    let now = time.elapsed_secs_f64();
    let pending = &mut *pending;
    // Each typed message is written beside its record in the window's ordered stream, as bevy_winit writes them.
    pending.releases.retain(|&(at, release)| {
        if at > now {
            return true;
        }
        match release {
            Release::Key(code) => {
                let key = KeyboardInput {
                    key_code: code,
                    logical_key: Key::Unidentified(NativeKey::Unidentified),
                    state: ButtonState::Released,
                    text: None,
                    repeat: false,
                    window,
                };
                send(&mut records, &mut keys, key);
            }
            Release::Button(button) => {
                let button = MouseButtonInput {
                    button,
                    state: ButtonState::Released,
                    window,
                };
                send(&mut records, &mut buttons, button);
            }
            Release::Pad(button) => {
                if let Some(gamepad) = pending.pad {
                    pads.write(pad_message(gamepad, button, ButtonState::Released));
                }
            }
            Release::Axis(axis) => {
                if let Some(gamepad) = pending.pad {
                    pads.write(axis_message(gamepad, axis, 0.0));
                }
            }
        }
        false
    });
    // After the releases, so a tap's release comes a frame after its press, as one sent without a cursor does.
    for (button, hold) in pending.presses.drain(..) {
        let press = MouseButtonInput {
            button,
            state: ButtonState::Pressed,
            window,
        };
        send(&mut records, &mut buttons, press);
        if let Some(seconds) = hold {
            pending.releases.push((now + seconds, Release::Button(button)));
        }
    }
    if let Some((left, frames)) = pending.motion.take() {
        let share = left / frames as f32;
        let moved = MouseMotion { delta: share };
        send(&mut records, &mut motion, moved);
        if frames > 1 {
            pending.motion = Some((left - share, frames - 1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::window::WindowFocused;

    #[test]
    fn keys_are_found_by_their_names() {
        assert_eq!(key_code("KeyW"), Some(KeyCode::KeyW));
        assert_eq!(key_code("Digit3"), Some(KeyCode::Digit3));
        assert_eq!(key_code("F5"), Some(KeyCode::F5));
        assert_eq!(key_code("F13"), None);
        assert_eq!(key_code("Space"), Some(KeyCode::Space));
        assert_eq!(key_code("Nonsense"), None);
        assert_eq!(pad_button("DPadUp"), Some(GamepadButton::DPadUp));
        assert_eq!(pad_button("LeftTrigger2"), Some(GamepadButton::LeftTrigger2));
        assert_eq!(pad_button("A"), None);
    }

    #[test]
    fn remote_input_keeps_message_order_and_delays_the_click_after_a_cursor_move() {
        let mut app = App::new();
        app.init_resource::<Time<Real>>()
            .init_resource::<PendingInput>()
            .add_message::<WindowEvent>()
            .add_message::<CursorMoved>()
            .add_message::<KeyboardInput>()
            .add_message::<MouseButtonInput>()
            .add_message::<MouseMotion>()
            .add_message::<MouseWheel>()
            .add_message::<RawGamepadEvent>();
        let world = app.world_mut();
        world.spawn((Window::default(), PrimaryWindow));
        world
            .run_system_once_with(
                input,
                Some(json!({ "cursor": [10, 20], "key": "KeyW", "button": "Left" })),
            )
            .unwrap()
            .unwrap();

        {
            let records = world.resource::<Messages<WindowEvent>>();
            let mut before = records.iter_current_update_messages();
            assert!(matches!(before.next(), Some(WindowEvent::CursorMoved(_))));
            assert!(matches!(before.next(), Some(WindowEvent::KeyboardInput(key)) if key.state.is_pressed()));
            assert!(before.next().is_none());
        }
        assert_eq!(world.resource::<Messages<CursorMoved>>().len(), 1);
        assert_eq!(world.resource::<Messages<KeyboardInput>>().len(), 1);
        assert!(world.resource::<Messages<MouseButtonInput>>().is_empty());

        world.run_system_once(drain_input).unwrap();
        let records = world.resource::<Messages<WindowEvent>>();
        let mut after = records.iter_current_update_messages().skip(2);
        assert!(matches!(after.next(), Some(WindowEvent::KeyboardInput(key)) if !key.state.is_pressed()));
        assert!(matches!(after.next(), Some(WindowEvent::MouseButtonInput(button)) if button.state.is_pressed()));
        assert!(after.next().is_none());
    }

    /// The app `paragon/input` is asked of in the tests below: a primary window, `focused` by the system or not, and
    /// the messages the handler writes, `WindowFocused` among them so that one written would be seen.
    fn app_with_window(focused: bool) -> (App, Entity) {
        let mut app = App::new();
        app.init_resource::<Time<Real>>()
            .init_resource::<PendingInput>()
            .add_message::<WindowEvent>()
            .add_message::<CursorMoved>()
            .add_message::<KeyboardInput>()
            .add_message::<MouseButtonInput>()
            .add_message::<MouseMotion>()
            .add_message::<MouseWheel>()
            .add_message::<RawGamepadEvent>()
            .add_message::<WindowFocused>();
        let window = Window { focused, ..default() };
        let window = app.world_mut().spawn((window, PrimaryWindow)).id();
        (app, window)
    }

    /// Every input the remote can send, each alone and all together.
    fn every_input() -> Vec<Value> {
        vec![
            json!({ "button": "Left" }),
            json!({ "button": "Right", "action": "press" }),
            json!({ "button": "Right", "action": "release" }),
            json!({ "cursor": [10, 20], "button": "Left" }),
            json!({ "cursor": [10, 20] }),
            json!({ "key": "KeyW" }),
            json!({ "motion": [4, 2], "frames": 2 }),
            json!({ "wheel": 1 }),
            json!({ "pad": "South" }),
            json!({ "stick": [0, 1], "look": [0.5, -1] }),
            json!({ "cursor": [640, 360], "keys": ["KeyA", "Space"], "button": "Left", "motion": [1, 1], "wheel": -1 }),
        ]
    }

    /// The remote's input shall never ask the system for the focus: a press (or anything else it sends) on a window
    /// without it leaves `Window::focused` false, which bevy_winit's `changed_windows` would answer with winit's
    /// `focus_window` (on macOS the app activated over the person's), and writes no `WindowFocused`, the window's own
    /// message, neither typed nor in the window's ordered stream. A focused window is left focused the same way.
    #[test]
    fn remote_input_never_sets_the_windows_focus() {
        for focused in [false, true] {
            let (mut app, window) = app_with_window(focused);
            let world = app.world_mut();
            world.clear_trackers();
            for call in every_input() {
                world.run_system_once_with(input, Some(call)).unwrap().unwrap();
                world.run_system_once(drain_input).unwrap();
                world.run_system_once(drain_input).unwrap();
            }
            let state = world.entity(window).get_ref::<Window>().unwrap();
            assert_eq!(state.focused, focused);
            assert!(!state.is_changed(), "the window is read, never written");
            assert!(world.resource::<Messages<WindowFocused>>().is_empty());
            let records = world.resource::<Messages<WindowEvent>>();
            assert!(
                !records
                    .iter_current_update_messages()
                    .any(|record| matches!(record, WindowEvent::WindowFocused(_)))
            );
            assert!(records.len() >= every_input().len(), "the input itself is sent");
        }
    }

    /// A press on a window without the system's focus shall still reach the movies (the party picker's Accept took
    /// none while another window was in front): the remote's hands at the window are the movies' focus, told through
    /// the interface's input and not through the window, and so are a key, a move and the wheel, which a player's
    /// unfocused window would never be sent. Until the remote sends something the movies' focus is the window's.
    #[cfg(feature = "gui")]
    #[test]
    fn remote_input_on_an_unfocused_window_is_the_movies_focus() {
        for call in every_input() {
            let (mut app, window) = app_with_window(false);
            app.init_resource::<GuiInput>();
            let world = app.world_mut();
            assert!(!world.resource::<GuiInput>().at_window());
            // A call refused sends nothing and takes nothing.
            assert!(
                world
                    .run_system_once_with(input, Some(json!({ "action": "hover" })))
                    .unwrap()
                    .is_err()
            );
            assert!(!world.resource::<GuiInput>().at_window());

            world.run_system_once_with(input, Some(call.clone())).unwrap().unwrap();
            assert!(world.resource::<GuiInput>().at_window(), "{call}");
            assert!(!world.get::<Window>(window).unwrap().focused, "{call}");
        }
        // Without the interface's input yet in the world the handler makes it, focus and pointer both.
        let (mut app, _) = app_with_window(false);
        let world = app.world_mut();
        world
            .run_system_once_with(input, Some(json!({ "cursor": [10, 20], "button": "Left" })))
            .unwrap()
            .unwrap();
        let hands = world.resource::<GuiInput>();
        assert!(hands.at_window());
        assert_eq!(hands.cursor, Some((10.0, 20.0)));
    }
}
