//! Mouse, hit-testing, keyboard, focus, text input, and IME event handling for [`Gui`].

use super::Gui;
use super::key_map::{LOCKS, key_of};
use crate::bridge;
use crate::ime;
use crate::input::EventKind;
use ruffle_core::PlayerEvent;
use ruffle_core::events::{ImeEvent, KeyDescriptor, MouseButton};
use ruffle_core::external::Value;

impl Gui {
    pub fn mouse_move(&mut self, x: f64, y: f64) {
        if !self.input.admit(EventKind::Mouse, 0) {
            return;
        }
        let moved = self.last_mouse != Some((x, y));
        self.last_mouse = Some((x, y));
        let event_dirty = {
            let mut player = self.player.lock().unwrap();
            player.set_mouse_in_stage(true);
            player.handle_event(PlayerEvent::MouseMove { x, y })
        };
        if moved || event_dirty {
            self.dirty = true;
        }
        self.sync_mouse_cursor();
    }

    /// A button (0 left, 1 right, 2 middle, as the engine numbers them) pressed or released.
    pub fn mouse_button(&mut self, x: f64, y: f64, button: u8, down: bool) -> bool {
        if !self.input.admit(EventKind::Mouse, 0) {
            return false;
        }
        let handled = {
            let mut player = self.player.lock().unwrap();
            player.set_mouse_in_stage(true);
            let button = match button {
                0 => MouseButton::Left,
                1 => MouseButton::Right,
                _ => MouseButton::Middle,
            };
            let event = if down {
                PlayerEvent::MouseDown {
                    x,
                    y,
                    button,
                    index: None,
                }
            } else {
                PlayerEvent::MouseUp { x, y, button }
            };
            player.handle_event(event)
        };
        self.dirty = true;
        self.sync_mouse_cursor();
        handled
    }

    /// The wheel, in notches (the engine gives the front movie 3.0 a notch).
    pub fn mouse_wheel(&mut self, notches: f64) {
        if !self.input.admit(EventKind::Mouse, 0) {
            return;
        }
        self.dirty = true;
        self.player.lock().unwrap().handle_event(PlayerEvent::MouseWheel {
            delta: ruffle_core::events::MouseWheelDelta::Lines(notches),
        });
    }

    /// The engine's mouse event to the movie's `Mouse` listeners (`GFxMovieView::HandleEvent`'s down and up): `kind` is
    /// `onMouseDown` or `onMouseUp`, `button` 0 left, 1 right, 2 middle, +4 for a double click. The movies' listeners
    /// (`GUI.Element`'s) turn right and middle presses into `onPress(button)` on the topmost entity.
    pub fn mouse_event(&mut self, kind: &str, button: u8) {
        if !self.input.admit(EventKind::Mouse, 0) {
            return;
        }
        self.dirty = true;
        self.call_bridge(
            bridge::MOUSE,
            [Value::String(kind.into()), Value::Number(f64::from(button))],
        );
    }

    /// Whether the mouse is over something of the movie that takes it (`Mouse.getTopMostEntity(false)` is one): the
    /// click is the interface's and not the world's.
    pub fn over(&mut self) -> bool {
        matches!(self.call_bridge(bridge::OVER, []), Value::Bool(true))
    }

    /// The path of the topmost entity under the mouse (`Mouse.getTopMostEntity`), any clip with `all`, else one that
    /// takes the mouse; empty for none.
    pub fn top_entity(&mut self, all: bool) -> String {
        match self.call_bridge(bridge::TARGET, [Value::Bool(all)]) {
            Value::String(s) => s,
            _ => String::new(),
        }
    }

    /// Whether a visible shape of the movie is under the point, in the viewport's coordinates: the view's `HitTest(x,
    /// y, 3)` that `MoviesUnderPoint` (0x00515560) asks of each movie. The mouse is not moved to ask.
    pub fn hit_test(&mut self, x: i32, y: i32) -> bool {
        let hit = {
            let mut player = self.player.lock().unwrap();
            let inverse = player.mutate_with_update_context(|context| context.stage.inverse_view_matrix());
            let stage = inverse * ruffle_core::swf::Point::from_pixels(f64::from(x), f64::from(y));
            player.call_internal_interface(
                bridge::HIT,
                [Value::Number(stage.x.to_pixels()), Value::Number(stage.y.to_pixels())],
            )
        };
        self.executor.run();
        matches!(hit, Value::Bool(true))
    }

    /// A viewport point in the stage's pixels. `GFxMovieRoot::HitTest` (vtable +0xA4, 0x00950870) maps the viewport
    /// point it is given through the view's own viewport transform (scale +0x70, +0x74, offset +0x78, +0x7C: 0x0095087E
    /// to 0x00950896) before it tests the levels, as a mouse event's point is mapped. Ruffle's is the stage's view
    /// matrix: the view's scale and, the view being NoScale and centred, the offset of a movie whose own frame is not
    /// the viewport's.
    pub fn viewport_to_stage(&mut self, x: f64, y: f64) -> (f64, f64) {
        let inverse = self
            .player
            .lock()
            .unwrap()
            .mutate_with_update_context(|context| context.stage.inverse_view_matrix());
        let stage = inverse * ruffle_core::swf::Point::from_pixels(x, y);
        (stage.x.to_pixels(), stage.y.to_pixels())
    }

    /// A key event of `SendKeysAndText` (0x00514C90), as the player takes it: the mapped code's key goes down or up,
    /// and a key that edits or moves in a text field is also the text control Ruffle takes for it (GFx edits from the
    /// key itself). Ruffle's key event carries no modifiers: Shift, Ctrl and Alt reach `Key.isDown` as keys of their
    /// own, which the raw input's records carry as the exe's do.
    pub fn key(&mut self, event: crate::keys::KeyEvent) {
        // `HandleEvent` 0x009503F0 takes every key code, not only the editing ones (0x009505CD): the focus flag's gate
        // and the toggle keys from the event's modifier byte (0x00950407, 0x00950438), then the key's bit in the
        // keyboard state (0x009505A1, 0x009505FD) before the movie is told.
        if !self.input.admit(EventKind::Key, event.modifiers) {
            return;
        }
        if event.down {
            self.input.key_down(event.code);
        } else {
            self.input.key_up(event.code);
        }
        if let Some((physical, logical, location, text)) = key_of(event.code) {
            let key = KeyDescriptor {
                physical_key: physical,
                logical_key: logical,
                key_location: location,
            };
            if event.down {
                self.send(PlayerEvent::KeyDown { key }, event.code, true);
                if let Some(code) = text {
                    self.player
                        .lock()
                        .unwrap()
                        .handle_event(PlayerEvent::TextControl { code });
                }
            } else {
                self.send(PlayerEvent::KeyUp { key }, event.code, false);
            }
        }
        self.sync_locks();
    }

    /// A key event to the player, with what the host keeps of it: the code held down, and the toggle key Ruffle flips
    /// on its press.
    fn send(&mut self, event: PlayerEvent, code: u32, down: bool) {
        self.dirty = true;
        self.player.lock().unwrap().handle_event(event);
        if down {
            if let Err(at) = self.sent_down.binary_search(&code) {
                self.sent_down.insert(at, code);
            }
        } else if let Ok(at) = self.sent_down.binary_search(&code) {
            self.sent_down.remove(at);
        }
        if let Some(i) = LOCKS.iter().position(|&l| l == code) {
            let (toggled, held) = &mut self.locks[i];
            if down && !*held {
                *toggled = !*toggled;
            }
            *held = down;
        }
    }

    /// The toggle keys of the movie root's keyboard state (`FUN_009B3CD0`) put into the player's: Ruffle flips one on
    /// each press of its key (the exe's `SetKeyDown` does not), so a toggle that differs while its key is up is pressed
    /// and let go. Ruffle gives an embedder no way to set `Key.isToggled` (its input state is private,
    /// `UpdateContext::input` a shared reference): the closest public way is this key event pair, which also tells a
    /// movie's `Key` listeners of the lock key, and a lock key held is toggled for the time it is down.
    fn sync_locks(&mut self) {
        for (i, code) in LOCKS.into_iter().enumerate() {
            let (toggled, held) = self.locks[i];
            if held || toggled == self.input.toggled(code) {
                continue;
            }
            if let Some((physical, logical, location, _)) = key_of(code) {
                let key = KeyDescriptor {
                    physical_key: physical,
                    logical_key: logical,
                    key_location: location,
                };
                self.send(PlayerEvent::KeyDown { key }, code, true);
                self.send(PlayerEvent::KeyUp { key }, code, false);
            }
        }
    }

    /// `OnFocus` (0x0094EAB0), what `HandleEvent` does for SetFocus (type 8, 0x0095047B) and KillFocus (type 9,
    /// 0x009506A2): the focus flag is kept, and a loss of focus resets the keyboard state, so `Key.isDown` and
    /// `Key.isToggled` answer false after it (the exe clears the bits and its queue of key events not yet told, without
    /// telling the listeners; Ruffle's input state being private, each key held is let go by a key up, which the
    /// movie's `Key` listeners are told). The player's own focus events are not sent: the exe's `OnFocus` leaves a text
    /// field's focus as it is.
    pub fn set_focus(&mut self, set: bool) {
        let kind = if set { EventKind::SetFocus } else { EventKind::KillFocus };
        if !self.input.admit(kind, 0) {
            return;
        }
        self.input.on_focus(set);
        if set {
            return;
        }
        while !self.sent_down.is_empty() {
            let code = self.sent_down.remove(0);
            if let Some((physical, logical, location, _)) = key_of(code) {
                let key = KeyDescriptor {
                    physical_key: physical,
                    logical_key: logical,
                    key_location: location,
                };
                self.send(PlayerEvent::KeyUp { key }, code, false);
            }
        }
        self.sync_locks();
    }

    /// Whether the movie takes the engine's events: the focus flag (+0xAE9).
    pub fn focused(&self) -> bool {
        self.input.focused()
    }

    /// `Key.isDown(code)` as the movie root's keyboard state has it (the movie's own is Ruffle's).
    pub fn key_is_down(&self, code: u32) -> bool {
        self.input.is_down(code)
    }

    /// An IME message for the movie (`HandleEvent`'s type 14, 0x00950690, no IME manager being set: `FUN_009D64C0`),
    /// under the keyboard layout's language `layout`; `result` is what the input method gave as the result string when
    /// the message carries one. Answers 2 when it handled the message and 0 when not; asks of the focused text field
    /// what the exe does, as Ruffle's `ImeEvent` takes them: a composition set or cleared (`Preedit`) and text inserted
    /// over the selection (`Commit`).
    pub fn ime(&mut self, message: ime::Message, layout: u16, result: ime::ResultString) -> u32 {
        if !self.input.admit(EventKind::Ime, 0) {
            return 0;
        }
        let focus = self.player.lock().unwrap().mutate_with_update_context(|context| {
            // The focused character: an edit text (slot 0x94 answers 4), some other, or none (`FUN_009AE9F0`).
            if let Some(text) = context.focus_tracker.get_as_edit_text() {
                ime::Focus::Text {
                    editable: text.is_editable(),
                }
            } else if context.focus_tracker.get().is_some() {
                ime::Focus::Other
            } else {
                ime::Focus::Nothing
            }
        });
        let outcome = self.imm.handle(message, layout, focus, result);
        if let Some(code) = outcome.log {
            self.shared
                .traces
                .borrow_mut()
                .push(format!("Error: IMM32.DLL is not available, error code = 0x{code:X}"));
        }
        let mut player = self.player.lock().unwrap();
        let mut applied_ime = false;
        for action in outcome.actions {
            let event = match action {
                ime::Action::ReplaceSelectionWithEmpty => ImeEvent::Commit(String::new()),
                ime::Action::BeginComposition => continue,
                ime::Action::ClearComposition | ime::Action::EndComposition => ImeEvent::Preedit(String::new(), None),
                ime::Action::Insert(text) => ImeEvent::Commit(text),
                ime::Action::SetComposition(c) => ImeEvent::Preedit(c.to_string(), Some((c.len_utf8(), c.len_utf8()))),
            };
            player.handle_event(PlayerEvent::Ime(event));
            applied_ime = true;
        }
        drop(player);
        if applied_ime {
            self.dirty = true;
        }
        outcome.answer
    }

    /// A typed character, for the movie's text fields.
    pub fn text_input(&mut self, c: char) {
        if !self.input.admit(EventKind::Char, 0) {
            return;
        }
        // The character messages of the editing keys (backspace, tab, enter, escape, delete) are the keys' text
        // controls above.
        if c.is_control() {
            return;
        }
        self.dirty = true;
        self.player
            .lock()
            .unwrap()
            .handle_event(PlayerEvent::TextInput { codepoint: c });
    }
}
