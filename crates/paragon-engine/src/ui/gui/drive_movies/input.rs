//! Window input collection and external drag callbacks.

use super::{Kept, Raw};
use crate::ui::gui::{
    SharedTree,
    remote_hooks::{GuiInput, RemoteEvent},
};
use crate::ui::hud::GuiTaken;
use bevy::ecs::system::{InMut, SystemParam};
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::window::{Ime, WindowFocused};
use paragon_gui::ime::{Message, ResultString};
use paragon_gui::keys::{self, RawKey};
use paragon_gui::player::{ExternalValue, Gui};

pub(super) struct WindowInput {
    pub(super) notches: f32,
    pub(super) pointer_buttons: [bool; 3],
    pub(super) remote_down: [bool; 3],
    /// The remote control is at the window (`GuiInput::attend`): the movies keep their focus flag.
    pub(super) remote_focus: bool,
    pub(super) shift: bool,
    pub(super) layout: u16,
    pub(super) taken: GuiTaken,
}

// The movie driver is exclusive while ActionScript can call back into the world.
pub(super) fn read(world: &mut World, raw: &mut Raw, keep: &mut Kept) -> WindowInput {
    world
        .run_system_cached_with(collect_input, (raw, keep))
        .expect("movie input resources")
}

#[derive(SystemParam)]
struct InputStreams<'w> {
    mouse: Res<'w, ButtonInput<MouseButton>>,
    keyboard: Res<'w, ButtonInput<KeyCode>>,
    wheel: Res<'w, Messages<MouseWheel>>,
    keys: Res<'w, Messages<KeyboardInput>>,
    focus: Res<'w, Messages<WindowFocused>>,
    ime: Res<'w, Messages<Ime>>,
}

fn collect_input(
    (InMut(raw), InMut(keep)): (InMut<Raw>, InMut<Kept>),
    streams: InputStreams,
    mut remote: ResMut<GuiInput>,
    mut taken: ResMut<GuiTaken>,
) -> WindowInput {
    let mut notches: f32 = raw
        .wheel
        .read(&streams.wheel)
        .map(|e| {
            if e.unit == MouseScrollUnit::Line {
                e.y
            } else {
                e.y / 40.0
            }
        })
        .sum();
    let button_events = &mut keep.button_events;
    button_events.clear();
    let typed = &mut keep.typed;
    typed.clear();
    let mouse = &streams.mouse;
    let mouse_buttons = [MouseButton::Left, MouseButton::Right, MouseButton::Middle];
    let pointer_buttons = mouse_buttons.map(|button| mouse.pressed(button));
    for (id, button) in (0u8..).zip(mouse_buttons) {
        let pressed = mouse.just_pressed(button);
        let released = mouse.just_released(button);
        if pressed {
            button_events.push((id, true));
        }
        if released {
            button_events.push((id, false));
        }
    }
    let remote_focus = remote.at_window();
    let remote_down = {
        let GuiInput { events, down, .. } = &mut *remote;
        for event in events.drain(..) {
            match event {
                RemoteEvent::Button(id, pressed) => {
                    button_events.push((id, pressed));
                    if let Some(state) = down.get_mut(usize::from(id)) {
                        *state = pressed;
                    }
                }
                RemoteEvent::Wheel(n) => notches += n,
                RemoteEvent::Text(t) => typed.extend(t.chars()),
            }
        }
        *down
    };
    // The raw input `SendKeysAndText` 0x00514C90 reads: the typed characters (the keys' text, an input method's
    // commits, a test's typing) and the key records, the modifiers being what is held as each key goes.
    let keyboard = &streams.keyboard;
    let held = |a: KeyCode, b: KeyCode| keyboard.pressed(a) || keyboard.pressed(b);
    let shift = held(KeyCode::ShiftLeft, KeyCode::ShiftRight);
    let modifiers = keys::modifier_flags(
        shift,
        held(KeyCode::ControlLeft, KeyCode::ControlRight),
        held(KeyCode::AltLeft, KeyCode::AltRight),
    );
    let records = &mut keep.records;
    records.clear();
    for k in raw.keys.read(&streams.keys) {
        if let Some(code) = vk_of(k.key_code) {
            records.push(RawKey {
                code,
                state: if k.state.is_pressed() { keys::KEY_DOWN } else { 0 },
                flags: modifiers,
            });
        }
        if k.state.is_pressed()
            && let Some(text) = &k.text
        {
            typed.extend(text.chars());
        }
    }
    // The window's focus, as `HandleEvent` 0x009503F0 is told it: SetFocus (type 8) and KillFocus (type 9), to every
    // movie.
    let focus_events = &mut keep.focus_events;
    focus_events.clear();
    focus_events.extend(raw.focus.read(&streams.focus).map(|f| f.focused));
    // An input method's events. Under the Korean layout they are the exe's IME messages (type 14, `FUN_009D64C0`: a
    // composition shows in the text field and a result string is inserted); under another the exe leaves them
    // (answers 0) and a result is typed text.
    let layout = keyboard_layout();
    let korean = layout == paragon_gui::ime::KOREAN;
    let ime_messages = &mut keep.ime_messages;
    ime_messages.clear();
    for event in raw.ime.read(&streams.ime) {
        use paragon_gui::ime;
        let message = |message, wparam, lparam| Message {
            kind: 0,
            message,
            wparam,
            lparam,
        };
        match event {
            bevy::window::Ime::Enabled { .. } if korean => {
                ime_messages.push((
                    message(ime::WM_IME_STARTCOMPOSITION, 0, 0),
                    ResultString::Text(String::new()),
                ));
            }
            bevy::window::Ime::Preedit { value, .. } if korean => {
                if let Some(unit) = value.encode_utf16().next() {
                    let lparam = ime::CS_INSERTCHAR | ime::CS_NOMOVECARET;
                    ime_messages.push((
                        message(ime::WM_IME_COMPOSITION, u32::from(unit), lparam),
                        ResultString::Text(String::new()),
                    ));
                }
            }
            bevy::window::Ime::Commit { value, .. } if korean => {
                ime_messages.push((
                    message(ime::WM_IME_COMPOSITION, 0, ime::GCS_RESULTSTR),
                    ResultString::Text(value.clone()),
                ));
            }
            bevy::window::Ime::Disabled { .. } if korean => {
                ime_messages.push((
                    message(ime::WM_IME_ENDCOMPOSITION, 0, 0),
                    ResultString::Text(String::new()),
                ));
            }
            bevy::window::Ime::Commit { value, .. } => typed.extend(value.chars()),
            _ => {}
        }
    }
    // A press begins: whether the interface takes it is told below, by the movie it is over.
    let taken = {
        for &(id, down) in button_events.iter() {
            if down && let Some(took) = taken.1.get_mut(usize::from(id)) {
                *took = false;
            }
        }
        GuiTaken(taken.0, taken.1)
    };
    WindowInput {
        notches,
        pointer_buttons,
        remote_down,
        remote_focus,
        shift,
        layout,
        taken,
    }
}

pub(super) fn external_drag(tree: &SharedTree, name: &str, gui: &mut Gui, cursor: Option<(f64, f64)>) {
    // The external drag's calls into the movies: Tooltips follows the pointer (`Tooltips.StartDragging(x, y)`
    // after a move to it, 0x0060F3D0), and the movie the drag began in is told it is over (0x0060F5E0).
    {
        let mut t = tree.lock();
        let start = name == "tooltips" && std::mem::take(&mut t.drag.tell_tooltips);
        let stop = t.drag.end.as_deref() == Some(name);
        let end_value = t.drag.end_value;
        let drag_at = t.drag.at;
        if stop {
            t.drag.end = None;
        }
        drop(t);
        if start {
            // The handler's calls on Tooltips, in its order (0x0060F4F6-0x0060F56E), at the pointer.
            use paragon_core::gui::views::StartDraggingCall;
            let (x, y) = cursor.unwrap_or((0.0, 0.0));
            for call in paragon_core::gui::views::handle_message_start_dragging_message(drag_at) {
                match call {
                    StartDraggingCall::Press(button) => {
                        // As a press is given a movie below: Ruffle's hit areas, then the movies' listeners.
                        let _ = gui.mouse_button(x, y, button, true);
                        gui.mouse_event("onMouseDown", button);
                    }
                    StartDraggingCall::Move => gui.mouse_move(x, y),
                    StartDraggingCall::Step(dt) => gui.tick(f64::from(dt)),
                    StartDraggingCall::Invoke([a, b]) => {
                        gui.invoke(
                            "Tooltips",
                            "StartDragging",
                            &[ExternalValue::Number(a), ExternalValue::Number(b)],
                        );
                    }
                }
            }
        }
        if stop {
            // With the message's bool, its one argument (0x0060F648-0x0060F669).
            gui.invoke(
                "Behaviour.DragAndDropable",
                "StopExternalDrag",
                &[ExternalValue::Bool(end_value)],
            );
        }
    }
}

/// The language of the keyboard layout in use (`GetKeyboardLayout(0)`'s low word, 0x009D655F): 0 where there is none to
/// ask.
fn keyboard_layout() -> u16 {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetKeyboardLayout(thread: u32) -> isize;
        }
        // SAFETY: a plain query of the calling thread's layout; no pointer is passed or kept.
        (unsafe { GetKeyboardLayout(0) } & 0xFFFF) as u16
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// The engine's key code (the Windows virtual key) of a key, for the raw input's key records.
fn vk_of(key: KeyCode) -> Option<u32> {
    use KeyCode::*;
    const LETTERS: [KeyCode; 26] = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR,
        KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    ];
    const DIGITS: [KeyCode; 10] = [
        Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
    ];
    const PADS: [KeyCode; 10] = [
        Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8, Numpad9,
    ];
    const FUNCTION: [KeyCode; 15] = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12, F13, F14, F15];
    if let Some(i) = LETTERS.iter().position(|k| *k == key) {
        return Some(0x41 + i as u32);
    }
    if let Some(i) = DIGITS.iter().position(|k| *k == key) {
        return Some(0x30 + i as u32);
    }
    if let Some(i) = PADS.iter().position(|k| *k == key) {
        return Some(0x60 + i as u32);
    }
    if let Some(i) = FUNCTION.iter().position(|k| *k == key) {
        return Some(0x70 + i as u32);
    }
    Some(match key {
        Backspace => 0x08,
        Tab => 0x09,
        Enter | NumpadEnter => 0x0D,
        ShiftLeft | ShiftRight => 0x10,
        ControlLeft | ControlRight => 0x11,
        AltLeft | AltRight => 0x12,
        Pause => 0x13,
        CapsLock => 0x14,
        Escape => 0x1B,
        Space => 0x20,
        PageUp => 0x21,
        PageDown => 0x22,
        End => 0x23,
        Home => 0x24,
        ArrowLeft => 0x25,
        ArrowUp => 0x26,
        ArrowRight => 0x27,
        ArrowDown => 0x28,
        Insert => 0x2D,
        Delete => 0x2E,
        NumpadMultiply => 0x6A,
        NumpadAdd => 0x6B,
        NumpadSubtract => 0x6D,
        NumpadDecimal => 0x6E,
        NumpadDivide => 0x6F,
        NumLock => 0x90,
        ScrollLock => 0x91,
        Semicolon => 0xBA,
        Equal => 0xBB,
        Comma => 0xBC,
        Minus => 0xBD,
        Period => 0xBE,
        Slash => 0xBF,
        Backquote => 0xC0,
        BracketLeft => 0xDB,
        Backslash => 0xDC,
        BracketRight => 0xDD,
        Quote => 0xDE,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        let mut world = World::new();
        world.init_resource::<ButtonInput<MouseButton>>();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<Messages<MouseWheel>>();
        world.init_resource::<Messages<KeyboardInput>>();
        world.init_resource::<Messages<WindowFocused>>();
        world.init_resource::<Messages<Ime>>();
        world.init_resource::<GuiInput>();
        world.init_resource::<GuiTaken>();
        world
    }

    /// The movies' focus as the drive is given it: the window's own changes, SetFocus and KillFocus as the system
    /// reports them, and the remote control at the window, which holds the flag over an unfocused window from its
    /// first input on (its press is a frame's button event beside it). A player's frames carry only the window's.
    #[test]
    fn the_remote_at_the_window_is_reported_beside_the_windows_focus() {
        let mut world = world();
        let window = world.spawn_empty().id();
        let (mut raw, mut keep) = (Raw::default(), Kept::default());
        world.write_message(WindowFocused { window, focused: false });
        let frame = read(&mut world, &mut raw, &mut keep);
        assert!(!frame.remote_focus, "a player's window: its focus alone");
        assert_eq!(keep.focus_events, [false]);

        world
            .resource_mut::<GuiInput>()
            .push("press", 640.0, 360.0, 0, 1.0)
            .unwrap();
        let frame = read(&mut world, &mut raw, &mut keep);
        assert!(frame.remote_focus);
        assert_eq!(keep.button_events, [(0, true)]);
        assert!(keep.focus_events.is_empty(), "the window is told nothing");

        // Kept on the frames after, whatever the window's focus does.
        world.write_message(WindowFocused { window, focused: true });
        world.write_message(WindowFocused { window, focused: false });
        let frame = read(&mut world, &mut raw, &mut keep);
        assert!(frame.remote_focus);
        assert_eq!(keep.focus_events, [true, false]);
        assert!(keep.button_events.is_empty());
    }
}
