//! The player's hands through the remote control (`paragon/input`): keys, mouse buttons, the mouse's motion, the wheel
//! and the pointer's place, written as the window's own input messages (KeyboardInput, MouseButtonInput, MouseMotion,
//! MouseWheel, CursorMoved), each beside its record in the window's ordered stream (`WindowEvent`, as bevy_winit writes
//! both, which the input's read takes), and a pointer of its own, so Bevy's input systems make of them what they make of a player's: the camera,
//! the walk, the quickbar and the interface take them by the same path. A test or a helper drives the hero with the
//! controls instead of around them.
//!
//! The parameters, any together, applied in this order:
//! - `cursor`: [x, y], the pointer's place in the window's logical pixels (from its top left).
//! - `key` or `keys`: a key or keys by Bevy's KeyCode names ("KeyW", "Space", "Digit1", "F5", "ArrowUp", "ShiftLeft"),
//!   pressed now and released after `seconds` (absent or 0: at the next frame, a tap); `action` "press" or "release"
//!   instead holds or lets go without a timed release.
//! - `button`: "Left", "Right" or "Middle", the same way (with `seconds` and `action`).
//! - `motion`: [dx, dy] of the mouse (the raw motion the camera's orbit reads), spread evenly over `frames` (default 1).
//! - `wheel`: notches (positive away from the player: in toward the close view), as lines.

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::input::mouse::{MouseButtonInput, MouseMotion, MouseScrollUnit, MouseWheel};
use bevy::input::touch::TouchPhase;
use bevy::prelude::*;
use bevy::remote::{BrpError, BrpResult};
use bevy::window::{CursorMoved, PrimaryWindow, WindowEvent};
use serde_json::{Value, json};

/// What is still to be sent: timed releases and the rest of a spread motion.
#[derive(Resource, Default)]
pub struct PendingInput {
    releases: Vec<(f64, Release)>,
    motion: Option<(Vec2, u32)>,
    /// Buttons pressed the frame after the cursor set in the same call, each with a tap's hold (none for a press): the
    /// pick reads the cursor's place of the frame before, so a click sent with its cursor acted where the cursor had been.
    presses: Vec<(MouseButton, Option<f64>)>,
}

#[derive(Clone, Copy)]
enum Release {
    Key(KeyCode),
    Button(MouseButton),
}

fn bad(message: impl Into<String>) -> BrpError {
    BrpError {
        code: -32602,
        message: message.into(),
        data: None,
    }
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

fn send_key(world: &mut World, window: Entity, code: KeyCode, name: &str, state: ButtonState) {
    // The key's logical value: its character for a letter or digit (with its text when pressed), else unidentified
    // (Paragon reads the key codes; the interface's text fields read the text). A letter is a capital while a Shift is held
    // (pressed by an earlier call), as the system's keyboard layout gives it.
    let shift = world
        .get_resource::<ButtonInput<KeyCode>>()
        .is_some_and(|keys| keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]));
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
    send(
        world,
        KeyboardInput {
            key_code: code,
            logical_key,
            state,
            text,
            repeat: false,
            window,
        },
    );
}

fn send_button(world: &mut World, window: Entity, button: MouseButton, state: ButtonState) {
    send(world, MouseButtonInput { button, state, window });
}

/// A typed input message and its record in the window's ordered stream, as bevy_winit writes the two
/// (`bevy_winit::system`'s pairs of writes).
fn send<M: Message + Clone + Into<WindowEvent>>(world: &mut World, message: M) {
    let record: WindowEvent = message.clone().into();
    world.write_message(record);
    world.write_message(message);
}

/// `paragon/input`: see the module's head.
pub fn input(In(params): In<Option<Value>>, world: &mut World) -> BrpResult {
    let get = |name: &str| params.as_ref().and_then(|p| p.get(name));
    let Some(window) = world.query_filtered::<Entity, With<PrimaryWindow>>().iter(world).next() else {
        return Err(bad("no window"));
    };
    let now = world.resource::<Time<Real>>().elapsed_secs_f64();
    let seconds = get("seconds").and_then(Value::as_f64).unwrap_or(0.0).max(0.0);
    let action = get("action").and_then(Value::as_str).unwrap_or("tap");
    if !matches!(action, "tap" | "press" | "release") {
        return Err(bad("action: tap, press or release"));
    }
    let mut done = Vec::new();

    if let Some(at) = get("cursor").and_then(Value::as_array) {
        let f = |i: usize| at.get(i).and_then(Value::as_f64).map(|v| v as f32);
        let (Some(x), Some(y)) = (f(0), f(1)) else {
            return Err(bad("cursor: [x, y]"));
        };
        // A pointer of its own, not the window's: setting the window's moves the player's mouse (#311). The readers
        // take it before the window's (controls.rs `Pointer`, gui.rs), Bevy's own from the message.
        let scale = world.get::<Window>(window).map_or(1.0, Window::scale_factor);
        // The interface reads this pointer first; without the interface there is none to give it to.
        #[cfg(feature = "gui")]
        {
            world.init_resource::<crate::ui::gui::remote_hooks::GuiInput>();
            world
                .resource_mut::<crate::ui::gui::remote_hooks::GuiInput>()
                .point(f64::from(x * scale), f64::from(y * scale));
        }
        send(
            world,
            CursorMoved {
                window,
                position: Vec2::new(x, y),
                delta: None,
            },
        );
        done.push(json!({ "cursor": [x, y] }));
    }

    let mut names: Vec<String> = Vec::new();
    if let Some(k) = get("key").and_then(Value::as_str) {
        names.push(k.to_owned());
    }
    if let Some(ks) = get("keys").and_then(Value::as_array) {
        names.extend(ks.iter().filter_map(Value::as_str).map(str::to_owned));
    }
    for name in &names {
        let code = key_code(name).ok_or_else(|| bad(format!("unknown key {name}")))?;
        if action != "release" {
            send_key(world, window, code, name, ButtonState::Pressed);
        }
        match action {
            "release" => send_key(world, window, code, name, ButtonState::Released),
            "tap" => world
                .resource_mut::<PendingInput>()
                .releases
                .push((now + seconds, Release::Key(code))),
            _ => {}
        }
        done.push(json!({ "key": name, "action": action, "seconds": seconds }));
    }

    if let Some(name) = get("button").and_then(Value::as_str) {
        let b = button(name).ok_or_else(|| bad("button: Left, Right or Middle"))?;
        let with_cursor = get("cursor").is_some();
        match action {
            "release" => send_button(world, window, b, ButtonState::Released),
            _ if with_cursor => {
                let hold = (action == "tap").then_some(seconds);
                world.resource_mut::<PendingInput>().presses.push((b, hold));
            }
            "tap" => {
                send_button(world, window, b, ButtonState::Pressed);
                world
                    .resource_mut::<PendingInput>()
                    .releases
                    .push((now + seconds, Release::Button(b)));
            }
            _ => send_button(world, window, b, ButtonState::Pressed),
        }
        done.push(json!({ "button": name, "action": action, "seconds": seconds }));
    }

    if let Some(m) = get("motion").and_then(Value::as_array) {
        let f = |i: usize| m.get(i).and_then(Value::as_f64).map(|v| v as f32);
        let (Some(x), Some(y)) = (f(0), f(1)) else {
            return Err(bad("motion: [dx, dy]"));
        };
        let frames = get("frames").and_then(Value::as_u64).unwrap_or(1).clamp(1, 600) as u32;
        world.resource_mut::<PendingInput>().motion = Some((Vec2::new(x, y), frames));
        done.push(json!({ "motion": [x, y], "frames": frames }));
    }

    if let Some(n) = get("wheel").and_then(Value::as_f64) {
        send(
            world,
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

    if done.is_empty() {
        return Err(bad("nothing to send: cursor, key, keys, button, motion or wheel"));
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
                records.write(WindowEvent::KeyboardInput(key.clone()));
                keys.write(key);
            }
            Release::Button(button) => {
                let button = MouseButtonInput {
                    button,
                    state: ButtonState::Released,
                    window,
                };
                records.write(button.into());
                buttons.write(button);
            }
        }
        false
    });
    // After the releases, so a tap's release comes a frame after its press, as one sent without a cursor does.
    for (button, hold) in std::mem::take(&mut pending.presses) {
        let press = MouseButtonInput {
            button,
            state: ButtonState::Pressed,
            window,
        };
        records.write(press.into());
        buttons.write(press);
        if let Some(seconds) = hold {
            pending.releases.push((now + seconds, Release::Button(button)));
        }
    }
    if let Some((left, frames)) = pending.motion.take() {
        let share = left / frames as f32;
        let moved = MouseMotion { delta: share };
        records.write(moved.into());
        motion.write(moved);
        if frames > 1 {
            pending.motion = Some((left - share, frames - 1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_found_by_their_names() {
        assert_eq!(key_code("KeyW"), Some(KeyCode::KeyW));
        assert_eq!(key_code("Digit3"), Some(KeyCode::Digit3));
        assert_eq!(key_code("F5"), Some(KeyCode::F5));
        assert_eq!(key_code("F13"), None);
        assert_eq!(key_code("Space"), Some(KeyCode::Space));
        assert_eq!(key_code("Nonsense"), None);
    }
}
