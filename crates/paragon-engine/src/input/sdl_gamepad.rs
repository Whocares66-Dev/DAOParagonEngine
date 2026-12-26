//! Controllers, read through SDL 3 (`paragon_native::gamepad`) on every platform and handed to Bevy as its `Gamepad`s.
//! Bevy's own backend, gilrs, is not built: it loses wired Xbox controllers on macOS, and on Linux it swaps X with Y and
//! misreads the triggers of a controller whose USB revision its database lacks (#652).

use bevy::input::InputSystems;
use bevy::input::gamepad::{
    GamepadAxis, GamepadButton, GamepadConnection, GamepadConnectionEvent, RawGamepadAxisChangedEvent,
    RawGamepadButtonChangedEvent, RawGamepadEvent,
};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::gui::controller::ControllerGlyphs;
use paragon_native::gamepad::{Axis, Button, Change, Family, GamepadEvent, Gamepads};

/// Reads the controllers each frame, before Bevy's input systems.
pub struct SdlGamepadPlugin;

impl Plugin for SdlGamepadPlugin {
    fn build(&self, app: &mut App) {
        app.init_non_send::<Sdl>()
            .init_resource::<PadEvents>()
            .init_resource::<PadEntities>()
            .add_systems(PreStartup, start)
            .add_systems(PreUpdate, (poll, send).chain().before(InputSystems));
    }
}

/// The glyphs printed on a controller's buttons, on the entity of a model SDL knows.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadGlyphs(pub ControllerGlyphs);

/// SDL, on the main thread; `None` where it did not start.
#[derive(Default)]
struct Sdl(Option<Gamepads>);

/// What the controllers did since the last frame.
#[derive(Resource, Default)]
struct PadEvents(Vec<GamepadEvent>);

/// The entity of each connected controller, by SDL's number for it.
#[derive(Resource, Default)]
struct PadEntities(HashMap<u32, Entity>);

fn start(mut sdl: NonSendMut<Sdl>) {
    match Gamepads::new() {
        Ok(pads) => sdl.0 = Some(pads),
        Err(error) => warn!("controllers are off, SDL did not start: {error}"),
    }
}

fn poll(mut sdl: NonSendMut<Sdl>, mut events: ResMut<PadEvents>) {
    if let Some(pads) = &mut sdl.0 {
        pads.poll(&mut events.0);
    }
}

/// Bevy applies the connections before the buttons and axes, so one frame can hold both.
fn send(
    mut commands: Commands,
    mut events: ResMut<PadEvents>,
    mut entities: ResMut<PadEntities>,
    mut raw: MessageWriter<RawGamepadEvent>,
    mut connections: MessageWriter<GamepadConnectionEvent>,
    mut buttons: MessageWriter<RawGamepadButtonChangedEvent>,
    mut axes: MessageWriter<RawGamepadAxisChangedEvent>,
) {
    for GamepadEvent { pad, change } in events.0.drain(..) {
        let entity = match &change {
            Change::Connected(info) => {
                info!("controller connected: {} ({:?})", info.name, info.family);
                let mut entity = commands.spawn_empty();
                if let Some(family) = info.family {
                    entity.insert(PadGlyphs(match family {
                        Family::Xbox => ControllerGlyphs::Xbox,
                        Family::PlayStation => ControllerGlyphs::PlayStation,
                    }));
                }
                entities.0.insert(pad, entity.id());
                Some(entity.id())
            }
            Change::Disconnected => entities.0.remove(&pad),
            Change::Button(..) | Change::Axis(..) => entities.0.get(&pad).copied(),
        };
        let Some(entity) = entity else { continue };
        let event = bevy_event(entity, change);
        match &event {
            RawGamepadEvent::Connection(event) => {
                connections.write(event.clone());
            }
            RawGamepadEvent::Button(event) => {
                buttons.write(*event);
            }
            RawGamepadEvent::Axis(event) => {
                axes.write(*event);
            }
        }
        raw.write(event);
    }
}

fn bevy_event(entity: Entity, change: Change) -> RawGamepadEvent {
    match change {
        Change::Connected(info) => {
            let connection = GamepadConnection::Connected {
                name: info.name,
                vendor_id: info.vendor,
                product_id: info.product,
            };
            GamepadConnectionEvent::new(entity, connection).into()
        }
        Change::Disconnected => GamepadConnectionEvent::new(entity, GamepadConnection::Disconnected).into(),
        Change::Button(button, down) => {
            RawGamepadButtonChangedEvent::new(entity, bevy_button(button), f32::from(u8::from(down))).into()
        }
        Change::Axis(axis, value) => bevy_axis(entity, axis, value),
    }
}

fn bevy_button(button: Button) -> GamepadButton {
    match button {
        Button::South => GamepadButton::South,
        Button::East => GamepadButton::East,
        Button::West => GamepadButton::West,
        Button::North => GamepadButton::North,
        Button::Back => GamepadButton::Select,
        Button::Guide => GamepadButton::Mode,
        Button::Start => GamepadButton::Start,
        Button::LeftStick => GamepadButton::LeftThumb,
        Button::RightStick => GamepadButton::RightThumb,
        Button::LeftShoulder => GamepadButton::LeftTrigger,
        Button::RightShoulder => GamepadButton::RightTrigger,
        Button::DPadUp => GamepadButton::DPadUp,
        Button::DPadDown => GamepadButton::DPadDown,
        Button::DPadLeft => GamepadButton::DPadLeft,
        Button::DPadRight => GamepadButton::DPadRight,
    }
}

/// Bevy has the triggers as buttons with a value.
fn bevy_axis(entity: Entity, axis: Axis, value: f32) -> RawGamepadEvent {
    let stick = |axis| RawGamepadAxisChangedEvent::new(entity, axis, value).into();
    let trigger = |button| RawGamepadButtonChangedEvent::new(entity, button, value).into();
    match axis {
        Axis::LeftX => stick(GamepadAxis::LeftStickX),
        Axis::LeftY => stick(GamepadAxis::LeftStickY),
        Axis::RightX => stick(GamepadAxis::RightStickX),
        Axis::RightY => stick(GamepadAxis::RightStickY),
        Axis::LeftTrigger => trigger(GamepadButton::LeftTrigger2),
        Axis::RightTrigger => trigger(GamepadButton::RightTrigger2),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::InputPlugin;
    use paragon_native::gamepad::PadInfo;

    /// The plugin's systems over events put in by hand: SDL is not started.
    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(InputPlugin)
            .init_resource::<PadEvents>()
            .init_resource::<PadEntities>()
            .add_systems(PreUpdate, send.before(InputSystems));
        app
    }

    fn frame(app: &mut App, changes: impl IntoIterator<Item = Change>) {
        let events = changes.into_iter().map(|change| GamepadEvent { pad: 7, change });
        app.world_mut().resource_mut::<PadEvents>().0.extend(events);
        app.update();
    }

    fn connected(family: Option<Family>) -> Change {
        Change::Connected(PadInfo {
            name: "Microsoft X-Box 360 pad".to_owned(),
            family,
            vendor: Some(0x045e),
            product: Some(0x028e),
        })
    }

    #[test]
    fn a_controller_becomes_a_bevy_gamepad_and_goes() {
        let mut app = app();
        frame(
            &mut app,
            [
                connected(Some(Family::Xbox)),
                Change::Button(Button::West, true),
                Change::Axis(Axis::LeftTrigger, 0.85),
                Change::Axis(Axis::LeftY, 0.75),
            ],
        );
        let (entity, pad, name, glyphs) = app
            .world_mut()
            .query::<(Entity, &Gamepad, &Name, &PadGlyphs)>()
            .single(app.world())
            .expect("the controller's entity");
        assert_eq!(name.as_str(), "Microsoft X-Box 360 pad");
        assert_eq!(pad.vendor_id(), Some(0x045e));
        assert_eq!(glyphs.0, ControllerGlyphs::Xbox);
        assert!(pad.just_pressed(GamepadButton::West));
        assert!(!pad.pressed(GamepadButton::North));
        assert_eq!(pad.get(GamepadButton::LeftTrigger2), Some(0.85));
        assert_eq!(pad.get(GamepadAxis::LeftStickY), Some(0.75));

        frame(&mut app, [Change::Button(Button::West, false)]);
        let pad = app.world().get::<Gamepad>(entity).expect("still connected");
        assert!(pad.just_released(GamepadButton::West));

        frame(&mut app, [Change::Disconnected]);
        assert!(app.world().get::<Gamepad>(entity).is_none());
    }

    /// A tap shorter than a frame is still a press.
    #[test]
    fn a_press_and_release_in_one_frame_are_both_seen() {
        let mut app = app();
        let tap = [true, false].map(|down| Change::Button(Button::South, down));
        frame(&mut app, [connected(None)].into_iter().chain(tap));
        let pad = app
            .world_mut()
            .query::<&Gamepad>()
            .single(app.world())
            .expect("connected");
        assert!(pad.just_pressed(GamepadButton::South));
        assert!(pad.just_released(GamepadButton::South));
    }
}
