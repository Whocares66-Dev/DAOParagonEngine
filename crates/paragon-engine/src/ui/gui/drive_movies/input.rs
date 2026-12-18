//! Window input collection and external drag callbacks.

use super::{Kept, Raw};
use crate::input::KeyMessage;
use crate::ui::gui::{SharedTree, remote_hooks::GuiInput};
use crate::ui::hud::GuiTaken;
use bevy::ecs::system::{InMut, SystemParam};
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use bevy::window::{Ime, WindowEvent};
use paragon_gui::ime::{Message, ResultString};
use paragon_gui::keys::{self, RawKey};
use paragon_gui::player::{ExternalValue, Gui};

pub(super) struct WindowInput {
    /// `Input::IsDown` of the left, right and middle buttons.
    pub(super) pointer_buttons: [bool; 3],
    /// Physical button index in GuiTaken and GuiInput for each movie button ID.
    pub(super) physical_buttons: [usize; 3],
    /// The remote control is at the window (`GuiInput::attend`): the movies keep their focus flag.
    pub(super) remote_focus: bool,
    pub(super) layout: u16,
    pub(super) taken: GuiTaken,
}

/// The interface's cursor as the game's input tells it (the `GUICursor*Message` registrations, `Input.cpp`, each to its
/// `ScaleformManager::HandleMessage`): a button's press (a double click's too) or release, or a turn of the wheel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Cursor {
    /// `DispatchMouseDown` 0x00512340 (`down`, with the double click) or `DispatchMouseUp` 0x00512480 of the engine's
    /// button (0 left, 1 right, 2 middle; the handlers 0x00512960 to 0x005129E0).
    Button { id: u8, down: bool, double: bool },
    /// The wheel's event to the front movie, +3 a notch up and -3 down (the scroll handlers 0x005125E0, 0x005126F0).
    Wheel(f64),
}

/// The interface's cursor event a message of the game's input is, none for any other message.
fn cursor(message: &KeyMessage) -> Option<Cursor> {
    let KeyMessage::Other(text) = message else {
        return None;
    };
    let name = text.strip_prefix("GUICursor")?.strip_suffix("Message")?;
    match name {
        "ScrollUp" => return Some(Cursor::Wheel(3.0)),
        "ScrollDown" => return Some(Cursor::Wheel(-3.0)),
        _ => {}
    }
    let (button, kind) = name.split_once("Button")?;
    let id = ["Left", "Right", "Middle"].iter().position(|b| *b == button)? as u8;
    let (down, double) = match kind {
        "Down" => (true, false),
        "DblClick" => (true, true),
        "Up" => (false, false),
        _ => return None,
    };
    Some(Cursor::Button { id, down, double })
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
    buttons: Option<Res<'w, crate::input::controls::MouseButtons>>,
    messages: Res<'w, Messages<KeyMessage>>,
    window: Res<'w, Messages<WindowEvent>>,
    ime: Res<'w, Messages<Ime>>,
}

fn collect_input(
    (InMut(raw), InMut(keep)): (InMut<Raw>, InMut<Kept>),
    streams: InputStreams,
    mut down: Local<HashSet<KeyCode>>,
    mut remote: ResMut<GuiInput>,
    taken: Res<GuiTaken>,
) -> WindowInput {
    // The game's input's messages for the interface's cursor, in the order its mouse records made them: the swap of
    // `SwapMouseButtons` and the double click's 200 ms are its own (`RawInputWin32::ReadMouse` 0x0087FF40).
    let events = &mut keep.cursor;
    events.clear();
    events.extend(raw.messages.read(&streams.messages).filter_map(cursor));
    let typed = &mut keep.typed;
    typed.clear();
    typed.extend(remote.typed.drain(..));
    // `Input::IsDown` of the three mouse inputs (0x36 left, 0x37 middle, 0x38 right) are the logical buttons, the
    // physical ones (the mouse's and the remote control's) swapped under `SwapMouseButtons`: the button that selects
    // is the GUI's left, the one that acts its right.
    let mouse = [MouseButton::Left, MouseButton::Right, MouseButton::Middle];
    let mut physical_buttons = [0, 1, 2];
    if streams.buttons.is_some_and(|buttons| buttons.act == MouseButton::Left) {
        physical_buttons.swap(0, 1);
    }
    let pointer_buttons = physical_buttons.map(|i| streams.mouse.pressed(mouse[i]) || remote.down[i]);
    let remote_focus = remote.at_window();
    // The raw input `SendKeysAndText` 0x00514C90 reads: the typed characters (the keys' text, an input method's
    // commits, a test's typing) and the key records, the modifiers being what is held as each key goes.
    let records = &mut keep.records;
    records.clear();
    let focus_events = &mut keep.focus_events;
    focus_events.clear();
    // A shortcut and the release of its modifier can arrive in the same frame.
    for event in raw.window.read(&streams.window) {
        let k = match event {
            WindowEvent::WindowFocused(f) => {
                focus_events.push(f.focused);
                if !f.focused {
                    down.clear();
                }
                continue;
            }
            WindowEvent::KeyboardInput(k) => k,
            _ => continue,
        };
        if k.state.is_pressed() {
            down.insert(k.key_code);
        } else {
            down.remove(&k.key_code);
        }
        let held = |a, b| down.contains(&a) || down.contains(&b);
        let ctrl = held(KeyCode::ControlLeft, KeyCode::ControlRight)
            || (cfg!(target_os = "macos") && held(KeyCode::SuperLeft, KeyCode::SuperRight));
        let alt = held(KeyCode::AltLeft, KeyCode::AltRight);
        if let Some(code) = vk_of(k.key_code) {
            records.push(RawKey {
                code,
                state: if k.state.is_pressed() { keys::KEY_DOWN } else { 0 },
                flags: keys::modifier_flags(held(KeyCode::ShiftLeft, KeyCode::ShiftRight), ctrl, alt),
            });
        }
        // winit supplies printable text even for Command/Ctrl shortcuts. Keep AltGr text.
        if k.state.is_pressed()
            && (!ctrl || alt)
            && let Some(text) = &k.text
        {
            typed.extend(text.chars());
        }
    }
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
    // ClickMessages has already checked the preceding press for this release.
    // A new press belongs to the world until a movie takes it.
    let mut taken = GuiTaken(taken.0, taken.1);
    for event in &keep.cursor {
        if let Cursor::Button { id, .. } = *event {
            taken.1[physical_buttons[usize::from(id)]] = false;
        }
    }
    WindowInput {
        pointer_buttons,
        physical_buttons,
        remote_focus,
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
                    StartDraggingCall::Step(dt) => {
                        gui.tick(super::movie_ms(dt));
                        gui.process_observer_batches();
                    }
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
    use bevy::window::WindowFocused;

    fn world() -> World {
        let mut world = World::new();
        init_input(&mut world);
        world
    }

    fn init_input(world: &mut World) {
        world.init_resource::<ButtonInput<MouseButton>>();
        world.init_resource::<Messages<KeyMessage>>();
        world.init_resource::<Messages<WindowEvent>>();
        world.init_resource::<Messages<Ime>>();
        world.init_resource::<GuiInput>();
        world.init_resource::<GuiTaken>();
    }

    /// RawInputWin32::ReadMouse 0x0087FF40 swaps left and right before the GUI mapping: a physical left held under
    /// `SwapMouseButtons` is the GUI's right (`Input::IsDown` 0x38). The movies' buttons are the game's input's
    /// `GUICursor*Message`s (ScaleformManager::HandleMessage 0x00512960-0x005129E0), in their order, a double click
    /// its own; the wheel a notch each, +3 up and -3 down (0x005125E0, 0x005126F0).
    #[test]
    fn proof_bridge_swapped_left_becomes_gui_right() {
        let mut world = world();
        world.insert_resource(crate::input::controls::MouseButtons {
            act: MouseButton::Left,
            select: MouseButton::Right,
        });
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        for text in [
            "GUICursorRightButtonDownMessage",
            "GUICursorScrollUpMessage",
            "GUICursorRightButtonUpMessage",
            "GUICursorRightButtonDblClickMessage",
            "GUICursorScrollDownMessage",
            "CameraZoomInMessage",
        ] {
            world.write_message(KeyMessage::from_text(text).unwrap());
        }
        let mut keep = Kept::default();
        let input = read(&mut world, &mut Raw::default(), &mut keep);
        let button = |down, double| Cursor::Button { id: 1, down, double };
        assert_eq!(input.pointer_buttons, [false, true, false]);
        assert_eq!(
            keep.cursor,
            [
                button(true, false),
                Cursor::Wheel(3.0),
                button(false, false),
                button(true, true),
                Cursor::Wheel(-3.0)
            ]
        );
    }

    /// ClickMessages runs before movie input. A completed HUD click must not consume
    /// the next world click if its press and release arrive together in the next poll.
    #[test]
    fn a_completed_gui_press_does_not_own_the_next_click() {
        let mut world = world();
        world.insert_resource(GuiTaken(true, [true, false, false]));
        world.write_message(KeyMessage::from_text("GUICursorLeftButtonUpMessage").unwrap());
        let input = read(&mut world, &mut Raw::default(), &mut Kept::default());
        assert!(!input.taken.took_press(MouseButton::Left));
    }

    /// ReadMouse swaps the physical left before the mapper emits GUI right and the
    /// primary action. A fresh press in the world must retire the *same* button's GUI claim.
    #[test]
    fn swapped_world_attack_after_gui_click_reaches_the_selected_creature() {
        use crate::input::{UnderCursor, clicks, controls::MouseButtons};
        use crate::scripting::rules;
        use paragon_core::game::{combat::HEALTH, commands::ATTACK};
        use paragon_core::input::bindings::{ActionKeys, Mapper, RawInput, Record};
        use paragon_core::input::modes::{InputModes, Slot};
        use paragon_core::input::tables::Group;
        use paragon_core::input::word::mouse;
        use paragon_core::world::{properties::PropertyValue, state::object::ObjectType};

        let (mut app, hero, _) = clicks::tests::click_app();
        let world = app.world_mut();
        init_input(world);
        let w = rules::rules_mut(world);
        let area = w.place(hero).unwrap().area;
        let foe = w.add(ObjectType::Creature, "foe", "foe", area, default());
        w.creature_mut(foe).unwrap().hostility.is_hostile = true;
        w.store_property(foe, HEALTH, PropertyValue::Current, 5.0);
        world.insert_resource(UnderCursor::Object(foe));
        world.insert_resource(MouseButtons {
            act: MouseButton::Left,
            select: MouseButton::Right,
        });

        // Both buttons were last pressed over the HUD. This time the press hits no movie.
        world.insert_resource(GuiTaken(false, [true, true, false]));
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        modes.activate(Slot::Cursor, Group::CursorOverHostileNPC);
        let mapper = Mapper::build(&ActionKeys::load(Vec::new(), None));
        let mut raw = RawInput::default();
        let mut keep = Kept::default();
        for down in [true, false] {
            let mut buttons = world.resource_mut::<ButtonInput<MouseButton>>();
            if down {
                buttons.press(MouseButton::Left);
            } else {
                buttons.release(MouseButton::Left);
            }
            let record = Record::Button {
                code: mouse::LEFT,
                down,
            };
            for event in raw.poll(&[record], true, (false, false), 1000) {
                for message in mapper.collect_messages(event, &modes).filter_map(KeyMessage::from_text) {
                    world.write_message(message);
                }
            }
            world.run_schedule(PreUpdate);
            if down {
                let input = read(world, &mut Raw::default(), &mut keep);
                assert_eq!(input.taken.1, [false, true, false]);
                world.insert_resource(input.taken);
            }
        }
        let orders = rules::rules(world).orders(hero).unwrap();
        assert!(orders.commands.iter().any(|c| c.kind == ATTACK && c.object(0) == foe));
    }

    /// The movies' focus as the drive is given it: the window's own changes, SetFocus and KillFocus as the system
    /// reports them, and the remote control at the window, which holds the flag over an unfocused window from its
    /// first input on. A player's frames carry only the window's.
    #[test]
    fn the_remote_at_the_window_is_reported_beside_the_windows_focus() {
        let mut world = world();
        let window = world.spawn_empty().id();
        let (mut raw, mut keep) = (Raw::default(), Kept::default());
        world.write_message(WindowEvent::WindowFocused(WindowFocused { window, focused: false }));
        let frame = read(&mut world, &mut raw, &mut keep);
        assert!(!frame.remote_focus, "a player's window: its focus alone");
        assert_eq!(keep.focus_events, [false]);

        world.resource_mut::<GuiInput>().point(640.0, 360.0);
        let frame = read(&mut world, &mut raw, &mut keep);
        assert!(frame.remote_focus);
        assert!(keep.focus_events.is_empty(), "the window is told nothing");

        // Kept on the frames after, whatever the window's focus does.
        world.write_message(WindowEvent::WindowFocused(WindowFocused { window, focused: true }));
        world.write_message(WindowEvent::WindowFocused(WindowFocused { window, focused: false }));
        let frame = read(&mut world, &mut raw, &mut keep);
        assert!(frame.remote_focus);
        assert_eq!(keep.focus_events, [true, false]);
    }
}
