//! The remote control's and the tests' way into the movies: a pointer in place of the window's, a message sent,
//! a variable set or read, a method called.

use crate::ui::gui::Messages;
use crate::ui::gui::movies::Movies;
use bevy::input::ButtonState;
use bevy::input::mouse::{MouseButtonInput, MouseScrollUnit, MouseWheel};
use bevy::input::touch::TouchPhase;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowEvent};
use paragon_gui::player::{ExternalValue, Gui};

// The remote control's creation (remote.rs's `paragon/chargen_create`) and the tests'.
#[cfg(any(feature = "remote", test))]
mod creation;
#[cfg(feature = "remote")]
pub(crate) use creation::{Creation, create_hero};

/// What the remote control gives the movies in place of a person at the window (paragon/gui).
#[derive(Resource, Default)]
pub struct GuiInput {
    /// The remote control's pointer, in the window's physical pixels: read before the window's until a person moves the
    /// real mouse ([`release_remote_pointer`]), so a test's last point does not take the player's clicks.
    pub cursor: Option<(f64, f64)>,
    /// Where the window's own cursor was when the remote's pointer took over (none until the next frame looks).
    real_at: Option<Option<(f64, f64)>>,
    /// The remote control's last left press, for what the world takes of it (the party picker's scene).
    pub last_press: Option<(f64, f64)>,
    /// A test's typing not yet given to the movies.
    pub(super) typed: String,
    /// The remote control's buttons as they stand (left, right, middle, as a mouse's are before `SwapMouseButtons`),
    /// what the device's state answers of them beside the mouse's.
    pub(super) down: [bool; 3],
    /// The remote control's hands are at the window ([`GuiInput::attend`]): set by its first input and kept.
    at_window: bool,
}

#[cfg_attr(not(feature = "remote"), allow(dead_code))] // the remote control's (remote.rs)
impl GuiInput {
    /// The remote control puts its hands to the window: from now the movies have their focus whatever the system's.
    /// A movie without its focus flag takes no event but SetFocus (`HandleEvent` 0x009503F0, the flag at +0xAE9), and
    /// the flag follows the window's focus (SetFocus and KillFocus, types 8 and 9, from `WindowFocused`); a player's
    /// input comes only to a focused window, the remote's to any. So the drive tells SetFocus to each movie found
    /// without the flag while the remote is at the window ([`GuiInput::at_window`]), before the frame's input, and
    /// the remote's click, key, move and wheel are admitted as a player's are at a focused window.
    ///
    /// The window is not asked to be focused for it: `Window::focused` set is a request to the system (bevy_winit's
    /// `changed_windows` calls winit's `focus_window`), which takes the focus from the application the person is
    /// using. (A remote-control rule; the game has only the window's focus.)
    pub fn attend(&mut self) {
        self.at_window = true;
    }

    /// Whether the remote control has sent the window any input ([`GuiInput::attend`]).
    pub fn at_window(&self) -> bool {
        self.at_window
    }

    /// The remote control's pointer set: it stands for the window's until the real mouse moves.
    pub fn point(&mut self, x: f64, y: f64) {
        self.attend();
        self.cursor = Some((x, y));
        self.real_at = None;
    }

    /// A test's typing: the text, as keys.
    pub fn type_text(&mut self, text: &str) {
        self.attend();
        self.typed.push_str(text);
    }

    /// A test's pointer move, press, release or wheel notch, as the device's events to the `window` (the mouse's
    /// records the game's input reads, `RawInputWin32::ReadMouse` 0x0087FF40: the swap of `SwapMouseButtons`, a double
    /// click's 200 ms, the interface's cursor messages all come of them there).
    pub fn push(
        &mut self,
        action: &str,
        (x, y): (f64, f64),
        button: u8,
        amount: f32,
        window: Entity,
    ) -> Result<Vec<WindowEvent>, String> {
        self.point(x, y);
        let mouse = [MouseButton::Left, MouseButton::Right, MouseButton::Middle][usize::from(button.min(2))];
        let press = |down: bool| {
            WindowEvent::MouseButtonInput(MouseButtonInput {
                button: mouse,
                state: if down {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                },
                window,
            })
        };
        let events = match action {
            "move" | "type" => Vec::new(),
            "press" | "release" => {
                let down = action == "press";
                if down && button == 0 {
                    self.last_press = Some((x, y));
                }
                self.down[usize::from(button.min(2))] = down;
                vec![press(down)]
            }
            "wheel" => vec![WindowEvent::MouseWheel(MouseWheel {
                unit: MouseScrollUnit::Line,
                x: 0.0,
                y: amount,
                window,
                phase: TouchPhase::Moved,
            })],
            // A double click: two presses within the game's 200 ms, in one frame.
            "double" => [true, false, true, false].map(press).into(),
            other => return Err(format!("no gui action {other}")),
        };
        Ok(events)
    }
}

/// [`GuiInput::push`] on the app's, its device events sent to the primary window as the window's own are (the remote
/// control's input and the scripted click's).
pub fn act(world: &mut World, action: &str, at: (f64, f64), button: u8, amount: f32) -> Result<(), String> {
    let window = world
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(world)
        .map_err(|e| e.to_string())?;
    for event in world
        .resource_mut::<GuiInput>()
        .push(action, at, button, amount, window)?
    {
        world.write_message(event);
    }
    Ok(())
}

/// The remote control's pointer given up once a person moves the window's real mouse: the first frame after it is set
/// records where the real cursor is, and any later frame that finds it elsewhere drops the remote's, so the window's is
/// read again. (A remote-control rule; the game has no such pointer.)
pub(super) fn release_remote_pointer(windows: Query<&Window, With<PrimaryWindow>>, mut remote: ResMut<GuiInput>) {
    if remote.cursor.is_none() {
        return;
    }
    let real = windows
        .single()
        .ok()
        .and_then(Window::physical_cursor_position)
        .map(|c| (f64::from(c.x), f64::from(c.y)));
    match remote.real_at {
        None => remote.real_at = Some(real),
        Some(at) if at != real => {
            remote.cursor = None;
            remote.real_at = None;
        }
        Some(_) => {}
    }
}

/// A message as a movie sends it, for a test (the remote control's `gui` action `send`).
#[cfg_attr(not(feature = "remote"), allow(dead_code))] // the remote control's (remote.rs)
pub fn send(world: &World, text: &str) {
    world.resource::<Messages>().0.lock().unwrap().push(text.to_owned());
}

/// `call` on the player of the movie named `movie`, none where it is not played.
fn with_movie<R>(world: &mut World, movie: &str, call: impl FnOnce(&mut Gui) -> R) -> Option<R> {
    let mut movies = world.non_send_mut::<Movies>();
    movies
        .list
        .iter_mut()
        .find(|m| m.name == movie)
        .and_then(|m| m.gui.as_mut())
        .map(call)
}

/// A variable of a movie, read by its path in the movie (`_root.ButtonContainer_mc._visible`), for a test.
#[cfg_attr(not(feature = "remote"), allow(dead_code))] // the remote control's (remote.rs)
pub fn variable(world: &mut World, movie: &str, path: &str) -> String {
    with_movie(world, movie, |gui| format!("{:?}", gui.get_variable(path))).unwrap_or_else(|| NO_MOVIE.to_owned())
}

/// What [`variable`] and [`invoke`] answer for a movie not played.
const NO_MOVIE: &str = "(no such movie)";

/// A method of an object in a movie called, for a test (the remote control's `gui` action `invoke`).
#[cfg_attr(not(feature = "remote"), allow(dead_code))] // the remote control's (remote.rs)
pub fn invoke(world: &mut World, movie: &str, object: &str, method: &str, args: &[ExternalValue]) -> String {
    with_movie(world, movie, |gui| format!("{:?}", gui.invoke(object, method, args)))
        .unwrap_or_else(|| NO_MOVIE.to_owned())
}

/// A variable of a movie set by its path, for a test (the remote control's `gui` action `set`): a number, a bool or a
/// string.
#[cfg_attr(not(feature = "remote"), allow(dead_code))] // the remote control's (remote.rs)
pub fn set_variable(world: &mut World, movie: &str, path: &str, value: ExternalValue) -> bool {
    with_movie(world, movie, |gui| gui.set_variable(path, value)).is_some()
}

/// What each movie's `Mouse.getTopMostEntity` answers at the pointer: (movie, any clip, a clip that takes the mouse),
/// as target paths; for a test to see the pointer is where it thinks.
#[cfg_attr(not(feature = "remote"), allow(dead_code))] // the remote control's (remote.rs)
pub fn probe(world: &mut World) -> Vec<(String, String, String)> {
    let mut movies = world.non_send_mut::<Movies>();
    movies
        .list
        .iter_mut()
        .filter_map(|m| {
            let gui = m.gui.as_mut()?;
            Some((m.name.clone(), gui.top_entity(true), gui.top_entity(false)))
        })
        .collect()
}

#[cfg(test)]
mod tests {

    use super::*;

    /// The remote control's pointer stands for the window's only until a person moves the real mouse: a test's last
    /// point must not take the player's clicks in the same window.
    #[test]
    fn the_remote_pointer_gives_way_once_the_real_mouse_moves() {
        let mut app = App::new();
        let mut window = Window::default();
        window.set_physical_cursor_position(Some(bevy::math::DVec2::new(100.0, 100.0)));
        app.world_mut().spawn((window, PrimaryWindow));
        app.init_resource::<GuiInput>()
            .add_systems(Update, release_remote_pointer);
        app.world_mut().resource_mut::<GuiInput>().point(912.0, 16.0);
        app.update();
        app.update();
        assert_eq!(
            app.world().resource::<GuiInput>().cursor,
            Some((912.0, 16.0)),
            "kept while the mouse is still"
        );
        let mut windows = app.world_mut().query::<&mut Window>();
        windows
            .single_mut(app.world_mut())
            .unwrap()
            .set_physical_cursor_position(Some(bevy::math::DVec2::new(300.0, 200.0)));
        app.update();
        assert_eq!(
            app.world().resource::<GuiInput>().cursor,
            None,
            "the person's mouse is read again"
        );
        // A new point from the remote takes over again.
        app.world_mut().resource_mut::<GuiInput>().point(5.0, 5.0);
        app.update();
        assert_eq!(app.world().resource::<GuiInput>().cursor, Some((5.0, 5.0)));
    }

    /// The remote control's buttons are the device's: its press, release and double click are the window's button
    /// events (the game's input makes the swap, the double click and the cursor's messages of them), its wheel a line
    /// scroll, and its held buttons are kept for `Input::IsDown`.
    #[test]
    fn the_remote_controls_buttons_are_the_windows_events() {
        let window = Entity::PLACEHOLDER;
        let mut remote = GuiInput::default();
        let buttons = |events: Vec<WindowEvent>| {
            events
                .into_iter()
                .map(|e| match e {
                    WindowEvent::MouseButtonInput(b) => (b.button, b.state.is_pressed()),
                    other => panic!("{other:?}"),
                })
                .collect::<Vec<_>>()
        };
        let pressed = remote.push("press", (1.0, 2.0), 1, 0.0, window).unwrap();
        assert_eq!(buttons(pressed), [(MouseButton::Right, true)]);
        assert_eq!(remote.down, [false, true, false]);
        let double = remote.push("double", (1.0, 2.0), 0, 0.0, window).unwrap();
        assert_eq!(
            buttons(double),
            [true, false, true, false].map(|down| (MouseButton::Left, down))
        );
        let wheel = remote.push("wheel", (1.0, 2.0), 0, -2.0, window).unwrap();
        assert!(matches!(&wheel[..], [WindowEvent::MouseWheel(w)] if w.y == -2.0 && w.unit == MouseScrollUnit::Line));
    }

    /// The remote control is at the window from its first input of any kind (the pointer, a button, the wheel,
    /// typing), and stays: its pointer given up to the person's mouse does not take the movies' focus back, since the
    /// remote's next key or click may come at any time. A player's game, never sent any, has none.
    #[test]
    fn the_remote_is_at_the_window_from_its_first_input() {
        assert!(!GuiInput::default().at_window());
        let inputs: [fn(&mut GuiInput); 5] = [
            |g| g.attend(),
            |g| g.point(1.0, 2.0),
            |g| g.type_text("a"),
            |g| drop(g.push("press", (1.0, 2.0), 0, 1.0, Entity::PLACEHOLDER).unwrap()),
            |g| drop(g.push("wheel", (1.0, 2.0), 0, 1.0, Entity::PLACEHOLDER).unwrap()),
        ];
        for send in inputs {
            let mut remote = GuiInput::default();
            send(&mut remote);
            assert!(remote.at_window());
        }

        let mut app = App::new();
        let mut window = Window::default();
        window.set_physical_cursor_position(Some(bevy::math::DVec2::new(100.0, 100.0)));
        let window = app.world_mut().spawn((window, PrimaryWindow)).id();
        app.init_resource::<GuiInput>()
            .add_systems(Update, release_remote_pointer);
        app.world_mut().resource_mut::<GuiInput>().point(912.0, 16.0);
        app.update();
        app.world_mut()
            .get_mut::<Window>(window)
            .unwrap()
            .set_physical_cursor_position(Some(bevy::math::DVec2::new(300.0, 200.0)));
        app.update();
        let remote = app.world().resource::<GuiInput>();
        assert_eq!(remote.cursor, None);
        assert!(remote.at_window());
    }
}
