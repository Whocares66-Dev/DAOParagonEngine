//! The remote control's and the tests' way into the movies: a pointer in place of the window's, a message sent,
//! a variable set or read, a method called.

use crate::ui::gui::Messages;
use crate::ui::gui::movies::Movies;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use paragon_gui::player::ExternalValue;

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
    pub(super) events: Vec<RemoteEvent>,
    /// The remote control's buttons as they stand (left, right, middle: the engine's numbers), what `Input::IsDown` answers of them.
    pub(super) down: [bool; 3],
}

#[cfg_attr(not(feature = "remote"), allow(dead_code))] // the remote control's (remote.rs)
pub(super) enum RemoteEvent {
    Button(u8, bool),
    Wheel(f32),
    Text(String),
}

#[cfg_attr(not(feature = "remote"), allow(dead_code))] // the remote control's (remote.rs)
impl GuiInput {
    /// The remote control's pointer set: it stands for the window's until the real mouse moves.
    pub fn point(&mut self, x: f64, y: f64) {
        self.cursor = Some((x, y));
        self.real_at = None;
    }

    /// A test's pointer move, press, release or wheel notch.
    /// A test's typing: the text, as keys.
    pub fn type_text(&mut self, text: &str) {
        self.events.push(RemoteEvent::Text(text.to_owned()));
    }

    pub fn push(&mut self, action: &str, x: f64, y: f64, button: u8, amount: f32) -> Result<(), String> {
        self.point(x, y);
        match action {
            "move" => {}
            "press" => {
                if button == 0 {
                    self.last_press = Some((x, y));
                }
                self.events.push(RemoteEvent::Button(button, true));
            }
            "release" => self.events.push(RemoteEvent::Button(button, false)),
            "wheel" => self.events.push(RemoteEvent::Wheel(amount)),
            // A double click in one frame (a test's calls a frame each can be further apart than a double click's 0.4 s).
            "double" => {
                for down in [true, false, true, false] {
                    self.events.push(RemoteEvent::Button(button, down));
                }
            }
            "type" => {}
            other => return Err(format!("no gui action {other}")),
        }
        Ok(())
    }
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
        .and_then(|w| w.physical_cursor_position())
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
pub fn send(world: &mut World, text: &str) {
    world.resource::<Messages>().0.lock().unwrap().push(text.to_owned());
}

/// What each movie's `Mouse.getTopMostEntity` answers at the pointer: (movie, any clip, a clip that takes the mouse), as
/// target paths; for a test to see the pointer is where it thinks.
/// A variable of a movie, read by its path in the movie (`_root.ButtonContainer_mc._visible`), for a test.
#[cfg_attr(not(feature = "remote"), allow(dead_code))] // the remote control's (remote.rs)
pub fn variable(world: &mut World, movie: &str, path: &str) -> String {
    let mut movies = world.non_send_mut::<Movies>();
    movies
        .0
        .iter_mut()
        .find(|m| m.name == movie)
        .and_then(|m| m.gui.as_mut())
        .map_or_else(
            || "(no such movie)".to_owned(),
            |gui| format!("{:?}", gui.get_variable(path)),
        )
}

/// A method of an object in a movie called, for a test (the remote control's `gui` action `invoke`).
#[cfg_attr(not(feature = "remote"), allow(dead_code))] // the remote control's (remote.rs)
pub fn invoke(world: &mut World, movie: &str, object: &str, method: &str, args: &[ExternalValue]) -> String {
    let mut movies = world.non_send_mut::<Movies>();
    movies
        .0
        .iter_mut()
        .find(|m| m.name == movie)
        .and_then(|m| m.gui.as_mut())
        .map_or_else(
            || "(no such movie)".to_owned(),
            |gui| format!("{:?}", gui.invoke(object, method, args)),
        )
}

/// A variable of a movie set by its path, for a test (the remote control's `gui` action `set`): a number, a bool or a string.
#[cfg_attr(not(feature = "remote"), allow(dead_code))] // the remote control's (remote.rs)
pub fn set_variable(world: &mut World, movie: &str, path: &str, value: ExternalValue) -> bool {
    let mut movies = world.non_send_mut::<Movies>();
    movies
        .0
        .iter_mut()
        .find(|m| m.name == movie)
        .and_then(|m| m.gui.as_mut())
        .map(|gui| gui.set_variable(path, value))
        .is_some()
}

#[cfg_attr(not(feature = "remote"), allow(dead_code))] // the remote control's (remote.rs)
pub fn probe(world: &mut World) -> Vec<(String, String, String)> {
    let mut movies = world.non_send_mut::<Movies>();
    movies
        .0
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

    /// The remote control's pointer stands for the window's only until a person moves the real mouse: a test's last point
    /// must not take the player's clicks in the same window.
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
}
