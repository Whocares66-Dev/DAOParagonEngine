//! Mouse, hit-testing, keyboard, focus, text input, and IME event handling for [`Gui`].

use super::Gui;
use super::key_map::key_of;
use crate::bridge;
use crate::ime;
use crate::input::EventKind;
use ruffle_core::PlayerEvent;
use ruffle_core::events::{ImeEvent, KeyDescriptor, MouseButton, TextControlCode as Control};
use ruffle_core::external::Value;
use ruffle_core::focus_tracker::{BoundsMode, DisplayObject, TDisplayObject, TDisplayObjectContainer};
use ruffle_core::swf::{Point, Twips};

fn text_control(player: &mut ruffle_core::Player, code: Control) {
    // GFx (0x0099A2D0) takes Home/End from the caret even with a selection.
    // Ruffle would only collapse the selection, so do that first at its active end.
    if matches!(
        code,
        Control::MoveLeftLine | Control::MoveRightLine | Control::MoveLeftDocument | Control::MoveRightDocument
    ) {
        player.mutate_with_update_context(|context| {
            if let Some(field) = context.focus_tracker.get_as_edit_text()
                && let Some(range) = field.selection()
                && !range.is_caret()
            {
                let side = if range.to() < range.from() {
                    Control::MoveLeft
                } else {
                    Control::MoveRight
                };
                field.text_control_input(side, context);
            }
        });
    }
    player.handle_event(PlayerEvent::TextControl { code });
}

impl Gui {
    pub fn mouse_move(&mut self, x: f64, y: f64) {
        if !self.shared.input.borrow_mut().admit(EventKind::Mouse, 0) {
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
        if !self.shared.input.borrow_mut().admit(EventKind::Mouse, 0) {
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
        if !self.shared.input.borrow_mut().admit(EventKind::Mouse, 0) {
            return;
        }
        self.dirty = true;
        self.player.lock().unwrap().handle_event(PlayerEvent::MouseWheel {
            delta: ruffle_core::events::MouseWheelDelta::Lines(notches),
        });
    }

    /// The engine's mouse event to the movie's `Mouse` listeners (`GFxMovieView::HandleEvent`'s down and up): `kind` is
    /// `onMouseDown` or `onMouseUp`, `button` is the engine's 0-based button index (0 left, 1 right, 2 middle, +4 for
    /// a double click), converted to Scaleform's 1-based button ID (`button + 1`: `Mouse.LEFT = 1`, `Mouse.RIGHT = 2`,
    /// `Mouse.MIDDLE = 3`, double-clicks `5`/`6`/`7`, `GFxMovieRoot::Advance` 0x00959590).
    pub fn mouse_event(&mut self, kind: &str, button: u8) {
        if !self.shared.input.borrow_mut().admit(EventKind::Mouse, 0) {
            return;
        }
        self.dirty = true;
        self.call_bridge(
            bridge::MOUSE,
            [
                Value::String(kind.into()),
                Value::Number(f64::from(button.saturating_add(1))),
            ],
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
        self.player
            .lock()
            .unwrap()
            .top_most_entity_target(all)
            .unwrap_or_default()
    }

    /// Whether a visible shape of the movie is under the point, in the viewport's coordinates: the view's `HitTest(x,
    /// y, 3)` that `MoviesUnderPoint` (0x00515560) asks of each movie. The mouse is not moved to ask.
    pub fn hit_test(&mut self, x: i32, y: i32) -> bool {
        self.player.lock().unwrap().hit_test_stage(f64::from(x), f64::from(y))
    }

    /// Returns the `<a href="...">` URL under viewport coordinates `(x, y)` inside any visible HTML `EditText`
    /// field (used by Detailed Stats formula hover tooltips on parchment ability/level-up screens).
    pub fn hovered_link_url(&mut self, x: i32, y: i32) -> Option<String> {
        fn walk<'gc>(obj: DisplayObject<'gc>, stage_pt: Point<Twips>) -> Option<String> {
            if !obj.visible() {
                return None;
            }
            if let Some(et) = obj.as_edit_text()
                && let Some(local) = obj.global_to_local(stage_pt)
                && let Some(idx) = et.char_index_at_point(local)
            {
                let tf = et.text_format(idx, idx + 1);
                if let Some(url) = tf.url
                    && !url.is_empty()
                {
                    return Some(url.to_utf8_lossy().into_owned());
                }
            }
            if let Some(container) = obj.as_container() {
                for child in container.iter_render_list().rev() {
                    if let Some(url) = walk(child, stage_pt) {
                        return Some(url);
                    }
                }
            }
            None
        }

        self.player.lock().unwrap().mutate_with_update_context(|context| {
            let inverse = context.stage.inverse_view_matrix();
            let stage_pt = inverse * Point::from_pixels(f64::from(x), f64::from(y));
            let root = context.stage.root_clip()?;
            walk(root, stage_pt)
        })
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
        // keyboard state (0x009505A1, 0x009505FD) before the movie is told. `Key.isDown` and `Key.isToggled` read that
        // state (`bridge.as`), so Ruffle's own (which flips a toggle on each press of its key) is never asked.
        {
            let mut input = self.shared.input.borrow_mut();
            if !input.admit(EventKind::Key, event.modifiers) {
                return;
            }
            if event.down {
                input.key_down(event.code);
            } else {
                input.key_up(event.code);
            }
        }
        if let Some((physical, logical, location, text)) = key_of(event.code, event.modifiers) {
            let key = KeyDescriptor {
                physical_key: physical,
                logical_key: logical,
                key_location: location,
            };
            self.dirty = true;
            let mut player = self.player.lock().unwrap();
            if event.down {
                player.handle_event(PlayerEvent::KeyDown { key });
                if let Some(code) = text {
                    text_control(&mut player, code);
                }
            } else {
                player.handle_event(PlayerEvent::KeyUp { key });
            }
        }
    }

    /// The focus events of `GFxMovieRoot::HandleEvent` 0x009503F0: SetFocus (type 8, 0x0095047B) and KillFocus (type 9,
    /// 0x009506A2), which call `OnFocus` (0x0094EAB0, `MovieInput::on_focus`): the focus flag is kept, and a loss of
    /// focus resets the keyboard state (`GFxKeyboardState::ResetState` 0x009B3C00), so `Key.isDown` and `Key.isToggled`
    /// answer false after it, with no listener told: no key up is sent.
    /// The player's own focus events are not sent: the exe's `OnFocus` leaves a text field's focus as it is.
    pub fn set_focus(&mut self, set: bool) {
        let kind = if set { EventKind::SetFocus } else { EventKind::KillFocus };
        let mut input = self.shared.input.borrow_mut();
        if input.admit(kind, 0) {
            input.on_focus(set);
        }
    }

    /// Whether the movie takes the engine's events: the focus flag (+0xAE9).
    pub fn focused(&self) -> bool {
        self.shared.input.borrow().focused()
    }

    /// `Key.isDown(code)` as the movie root's keyboard state has it.
    pub fn key_is_down(&self, code: u32) -> bool {
        self.shared.input.borrow().is_down(code)
    }

    /// An IME message for the movie (`HandleEvent`'s type 14, 0x00950690, no IME manager being set: `FUN_009D64C0`),
    /// under the keyboard layout's language `layout`; `result` is what the input method gave as the result string when
    /// the message carries one. Answers 2 when it handled the message and 0 when not; asks of the focused text field
    /// what the exe does, as Ruffle's `ImeEvent` takes them: a composition set or cleared (`Preedit`) and text inserted
    /// over the selection (`Commit`).
    pub fn ime(&mut self, message: ime::Message, layout: u16, result: ime::ResultString) -> u32 {
        if !self.shared.input.borrow_mut().admit(EventKind::Ime, 0) {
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

    /// Viewport pixel position `(x, y)` of the currently focused editable text field's caret (or the field's
    /// bottom-left corner when empty), or `None` when no editable text field has focus.
    pub fn ime_target(&self) -> Option<(f64, f64)> {
        if !self.preloaded {
            return None;
        }
        self.player.lock().unwrap().mutate_with_update_context(|context| {
            let text = context.focus_tracker.get_as_edit_text()?;
            if !text.is_editable() {
                return None;
            }
            let world = text.world_bounds(BoundsMode::Engine);
            // Undo `char_bounds`'s Flash hscroll adjustment so scrolled fields anchor inside the visible box.
            let caret_stage = text.selection().and_then(|sel| {
                let caret = sel.to();
                let hscroll = Twips::from_pixels(text.hscroll());
                let local = if let Some(b) = text.char_bounds(caret) {
                    Point::new(b.x_min - hscroll, b.y_max)
                } else if let Some(prev) = caret.checked_sub(1)
                    && let Some(b) = text.char_bounds(prev)
                {
                    Point::new(b.x_max - hscroll, b.y_max)
                } else {
                    return None;
                };
                Some(text.local_to_global_matrix() * local)
            });
            let stage = match caret_stage {
                Some(p) if world.is_valid() => {
                    Point::new(p.x.clamp(world.x_min, world.x_max), p.y.clamp(world.y_min, world.y_max))
                }
                Some(p) => p,
                None if world.is_valid() => Point::new(world.x_min, world.y_max),
                None => Point::ZERO,
            };
            let viewport = context.stage.view_matrix() * stage;
            Some((viewport.x.to_pixels(), viewport.y.to_pixels()))
        })
    }

    /// A typed character, for the movie's text fields.
    pub fn text_input(&mut self, c: char) {
        if !self.shared.input.borrow_mut().admit(EventKind::Char, 0) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::{MovieScaleMode, ViewportDimensions};

    fn empty_swf(w: u32, h: u32) -> Vec<u8> {
        const BITS: u32 = 16;
        const TWIPS: u32 = 20;
        let mut bits: Vec<bool> = (0..5).rev().map(|i| BITS >> i & 1 == 1).collect();
        for v in [0, w * TWIPS, 0, h * TWIPS] {
            bits.extend((0..BITS).rev().map(|i| v >> i & 1 == 1));
        }
        let mut swf = b"FWS\x08\0\0\0\0".to_vec();
        swf.extend(bits.chunks(8).map(|c| {
            c.iter()
                .enumerate()
                .fold(0u8, |b, (i, &on)| b | u8::from(on) << (7 - i))
        }));
        swf.extend_from_slice(&[0, 30, 1, 0, 0x40, 0x00, 0, 0]);
        let len = swf.len() as u32;
        swf[4..8].copy_from_slice(&len.to_le_bytes());
        swf
    }

    #[test]
    fn ime_target_tracks_editable_text_field_focus_and_bounds() {
        let view = (400, 300);
        let renderer = ruffle_render::backend::null::NullRenderer::new(ViewportDimensions {
            width: view.0,
            height: view.1,
            scale_factor: 1.0,
        });
        let mut gui = Gui::new_with_scale_factor(
            Box::new(renderer),
            &empty_swf(view.0, view.1),
            "ime_focus_test",
            view,
            Box::new(|_| None),
            None,
            &[],
            MovieScaleMode::NoScale,
            1.0,
        )
        .unwrap();
        assert_eq!(gui.ime_target(), None, "unpreloaded movie has no IME target");

        gui.tick(0.0);
        assert_eq!(gui.ime_target(), None, "no focused field");

        // Dynamic (non-editable) text field must not enable IME when focused.
        gui.invoke(
            "_root",
            "createTextField",
            &[
                Value::String("ro".into()),
                Value::Number(1.0),
                Value::Number(20.0),
                Value::Number(30.0),
                Value::Number(120.0),
                Value::Number(24.0),
            ],
        );
        gui.invoke("Selection", "setFocus", &[Value::String("_root.ro".into())]);
        assert_eq!(
            gui.ime_target(),
            None,
            "read-only dynamic text field must not request IME"
        );

        // Editable input text field activates IME at its viewport bounds.
        gui.invoke(
            "_root",
            "createTextField",
            &[
                Value::String("input_box".into()),
                Value::Number(2.0),
                Value::Number(100.0),
                Value::Number(50.0),
                Value::Number(200.0),
                Value::Number(30.0),
            ],
        );
        gui.set_variable("_root.input_box.type", Value::String("input".into()));
        gui.invoke("Selection", "setFocus", &[Value::String("_root.input_box".into())]);
        let target = gui.ime_target().expect("focused input field reports an IME target");
        assert!((target.0 - 100.0).abs() < 1.0, "expected x near 100, got {}", target.0);
        assert!((target.1 - 80.0).abs() < 1.0, "expected y near 80, got {}", target.1);

        // Clearing focus turns IME back off.
        gui.invoke("Selection", "setFocus", &[Value::Null]);
        assert_eq!(gui.ime_target(), None, "clearing focus disables IME");
    }

    #[test]
    fn home_and_end_collapse_selection_and_move_to_boundary() {
        use crate::keys::{CTRL, KeyEvent, SHIFT};
        use ruffle_core::events::KeyCode;

        let view = (400, 300);
        let renderer = ruffle_render::backend::null::NullRenderer::new(ViewportDimensions {
            width: view.0,
            height: view.1,
            scale_factor: 1.0,
        });
        let mut gui = Gui::new_with_scale_factor(
            Box::new(renderer),
            &empty_swf(view.0, view.1),
            "text_control_test",
            view,
            Box::new(|_| None),
            None,
            &[],
            MovieScaleMode::NoScale,
            1.0,
        )
        .unwrap();
        gui.tick(0.0);
        gui.invoke(
            "_root",
            "createTextField",
            &[
                Value::String("input_box".into()),
                Value::Number(1.0),
                Value::Number(10.0),
                Value::Number(10.0),
                Value::Number(200.0),
                Value::Number(30.0),
            ],
        );
        gui.set_variable("_root.input_box.type", Value::String("input".into()));
        gui.invoke("Selection", "setFocus", &[Value::String("_root.input_box".into())]);

        let text = |gui: &mut Gui| gui.get_variable("_root.input_box.text");
        let press = |gui: &mut Gui, key: KeyCode, modifiers| {
            for down in [true, false] {
                gui.key(KeyEvent {
                    code: key.value(),
                    modifiers,
                    down,
                });
            }
        };

        for c in "ABC".chars() {
            gui.text_input(c);
        }
        assert_eq!(text(&mut gui), "ABC".into());
        // Select "C", copy, then Home must collapse selection and jump to start of line.
        press(&mut gui, KeyCode::LEFT, SHIFT);
        press(&mut gui, KeyCode::C, CTRL);
        press(&mut gui, KeyCode::HOME, 0);
        press(&mut gui, KeyCode::V, CTRL);
        assert_eq!(text(&mut gui), "CABC".into());
        // Shift+End selects "ABC", Ctrl+X cuts it leaving "C", Ctrl+A + Shift+Insert pastes "ABC".
        press(&mut gui, KeyCode::END, SHIFT);
        press(&mut gui, KeyCode::X, CTRL);
        assert_eq!(text(&mut gui), "C".into());
        press(&mut gui, KeyCode::A, CTRL);
        press(&mut gui, KeyCode::INSERT, SHIFT);
        assert_eq!(text(&mut gui), "ABC".into());
        // Select "A" from start, then End must move all the way to the end of the line.
        press(&mut gui, KeyCode::HOME, 0);
        press(&mut gui, KeyCode::RIGHT, SHIFT);
        press(&mut gui, KeyCode::END, 0);
        gui.text_input('Z');
        assert_eq!(text(&mut gui), "ABCZ".into());
    }
}
