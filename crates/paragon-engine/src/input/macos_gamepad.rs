//! Native macOS gamepad backend powered by Apple's `GameController.framework` (`GCController`).
//!
//! `gilrs-core` on macOS uses low-level IOKit `IOHIDManager` and hard-requires `kIOHIDLocationIDKey`,
//! which rejects Apple's synthetic HID device (`GamePad-1`) created for wired USB Xbox controllers
//! while opening the raw USB GIP stub that reports zero standard buttons/axes. Reading `GCController`
//! directly supports wired USB and Bluetooth Xbox, DualShock/DualSense, Switch Pro, and MFi controllers
//! natively and feeds Bevy's standard [`RawGamepadEvent`] pipeline.

use bevy::input::InputSystems;
use bevy::input::gamepad::{
    GamepadAxis, GamepadButton, GamepadConnection, GamepadConnectionEvent, RawGamepadAxisChangedEvent,
    RawGamepadButtonChangedEvent, RawGamepadEvent,
};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

const BUTTON_COUNT: usize = 17;
const AXIS_COUNT: usize = 4;
const EPSILON: f32 = 1e-4;

const BUTTONS: [GamepadButton; BUTTON_COUNT] = [
    GamepadButton::South,
    GamepadButton::East,
    GamepadButton::West,
    GamepadButton::North,
    GamepadButton::LeftTrigger,
    GamepadButton::RightTrigger,
    GamepadButton::LeftTrigger2,
    GamepadButton::RightTrigger2,
    GamepadButton::LeftThumb,
    GamepadButton::RightThumb,
    GamepadButton::Start,
    GamepadButton::Select,
    GamepadButton::Mode,
    GamepadButton::DPadUp,
    GamepadButton::DPadDown,
    GamepadButton::DPadLeft,
    GamepadButton::DPadRight,
];

const AXES: [GamepadAxis; AXIS_COUNT] = [
    GamepadAxis::LeftStickX,
    GamepadAxis::LeftStickY,
    GamepadAxis::RightStickX,
    GamepadAxis::RightStickY,
];

/// Plugin replacing `bevy::gilrs::GilrsPlugin` on macOS with `GameController.framework` polling.
pub struct MacosGamepadPlugin;

impl Plugin for MacosGamepadPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MacosGamepads>()
            .add_systems(PreStartup, configure_background_monitoring)
            .add_systems(PreUpdate, poll_macos_gamepads.before(InputSystems));
    }
}

#[derive(Clone, Debug, PartialEq)]
struct ControllerSnapshot {
    id: usize,
    name: String,
    buttons: [f32; BUTTON_COUNT],
    axes: [f32; AXIS_COUNT],
}

#[derive(Debug)]
struct TrackedGamepad {
    entity: Entity,
    buttons: [f32; BUTTON_COUNT],
    axes: [f32; AXIS_COUNT],
}

/// Active macOS `GCController` instances mapped to Bevy gamepad entities and last-reported values.
#[derive(Debug, Default, Resource)]
struct MacosGamepads {
    tracked: HashMap<usize, TrackedGamepad>,
}

fn format_controller_name(vendor: Option<&str>, category: Option<&str>) -> String {
    let vendor = vendor.map(str::trim).filter(|s| !s.is_empty());
    let category = category.map(str::trim).filter(|s| !s.is_empty());
    match (vendor, category) {
        (Some(v), Some(c)) if !v.to_ascii_lowercase().contains(&c.to_ascii_lowercase()) => {
            format!("{v} ({c})")
        }
        (Some(v), _) => v.to_owned(),
        (None, Some(c)) => c.to_owned(),
        (None, None) => "Game Controller".to_owned(),
    }
}

fn sync_snapshots(
    snapshots: &[ControllerSnapshot],
    gamepads: &mut MacosGamepads,
    commands: &mut Commands,
    raw_events: &mut MessageWriter<RawGamepadEvent>,
    connection_events: &mut MessageWriter<GamepadConnectionEvent>,
    button_events: &mut MessageWriter<RawGamepadButtonChangedEvent>,
    axis_events: &mut MessageWriter<RawGamepadAxisChangedEvent>,
) {
    // Disconnect controllers that are no longer present in `+[GCController controllers]`.
    let removed: Vec<(usize, Entity)> = gamepads
        .tracked
        .iter()
        .filter(|(id, _)| !snapshots.iter().any(|s| s.id == **id))
        .map(|(&id, state)| (id, state.entity))
        .collect();
    for (id, entity) in removed {
        gamepads.tracked.remove(&id);
        let event = GamepadConnectionEvent::new(entity, GamepadConnection::Disconnected);
        raw_events.write(event.clone().into());
        connection_events.write(event);
    }

    // Connect new controllers and emit changed button/axis deltas for all active ones.
    for snap in snapshots {
        let entry = gamepads.tracked.entry(snap.id).or_insert_with(|| {
            let entity = commands.spawn_empty().id();
            info!("macos gamepad connected: {} ({entity:?})", snap.name);
            let event = GamepadConnectionEvent::new(
                entity,
                GamepadConnection::Connected {
                    name: snap.name.clone(),
                    vendor_id: None,
                    product_id: None,
                },
            );
            raw_events.write(event.clone().into());
            connection_events.write(event);
            TrackedGamepad {
                entity,
                buttons: [0.0; BUTTON_COUNT],
                axes: [0.0; AXIS_COUNT],
            }
        });
        let entity = entry.entity;
        for (i, (&button, &value)) in BUTTONS.iter().zip(&snap.buttons).enumerate() {
            if (value - entry.buttons[i]).abs() > EPSILON {
                entry.buttons[i] = value;
                let event = RawGamepadButtonChangedEvent::new(entity, button, value);
                raw_events.write(event.into());
                button_events.write(event);
            }
        }
        for (i, (&axis, &value)) in AXES.iter().zip(&snap.axes).enumerate() {
            if (value - entry.axes[i]).abs() > EPSILON {
                entry.axes[i] = value;
                let event = RawGamepadAxisChangedEvent::new(entity, axis, value);
                raw_events.write(event.into());
                axis_events.write(event);
            }
        }
    }
}

fn configure_background_monitoring() {
    ffi::enable_background_monitoring();
}

fn poll_macos_gamepads(
    mut commands: Commands,
    mut gamepads: ResMut<MacosGamepads>,
    mut raw_events: MessageWriter<RawGamepadEvent>,
    mut connection_events: MessageWriter<GamepadConnectionEvent>,
    mut button_events: MessageWriter<RawGamepadButtonChangedEvent>,
    mut axis_events: MessageWriter<RawGamepadAxisChangedEvent>,
) {
    let snapshots = ffi::read_controllers();
    sync_snapshots(
        &snapshots,
        &mut gamepads,
        &mut commands,
        &mut raw_events,
        &mut connection_events,
        &mut button_events,
        &mut axis_events,
    );
}

mod ffi {
    use super::{AXIS_COUNT, BUTTON_COUNT, ControllerSnapshot, format_controller_name};
    use objc2::rc::autoreleasepool;
    use objc2::runtime::{AnyClass, AnyObject, Sel};
    use objc2::{msg_send, sel};
    use std::ffi::{CStr, c_char};

    #[link(name = "GameController", kind = "framework")]
    unsafe extern "C" {}

    pub(super) fn enable_background_monitoring() {
        autoreleasepool(|_| {
            let Some(cls) = AnyClass::get(c"GCController") else {
                return;
            };
            // Allow non-bundled CLI launches (e.g. `target/release/paragon`) to discover and receive
            // `GCController` input immediately; `poll_controller` still gates gameplay input on window focus.
            // SAFETY: `cls` is a valid Objective-C class pointer checked via `respondsToSelector:`.
            unsafe {
                let responds: bool = msg_send![cls, respondsToSelector: sel!(setShouldMonitorBackgroundEvents:)];
                if responds {
                    let _: () = msg_send![cls, setShouldMonitorBackgroundEvents: true];
                }
                // Touch `controllers` once at startup so GameController initializes its HID/BT observers early.
                let _: *mut AnyObject = msg_send![cls, controllers];
            }
        });
    }

    /// `GCSystemGestureStateDisabled` (`GCControllerElement.h`, macOS 11+): tells macOS not to hold
    /// system-gesture-bound buttons (such as `buttonOptions` / Xbox View / DualSense Share) waiting
    /// for a long-press or double-press system gesture before forwarding the press to the game.
    const SYSTEM_GESTURE_STATE_DISABLED: isize = 2;

    /// Reads all currently connected `GCController` instances exposing an `extendedGamepad` profile.
    pub(super) fn read_controllers() -> Vec<ControllerSnapshot> {
        autoreleasepool(|_| {
            let Some(cls) = AnyClass::get(c"GCController") else {
                return Vec::new();
            };
            // SAFETY: Objective-C runtime calls on `GCController` and its `GCExtendedGamepad` sub-objects,
            // null-checked and selector-checked before dereferencing.
            unsafe {
                let array: *mut AnyObject = msg_send![cls, controllers];
                if array.is_null() {
                    return Vec::new();
                }
                let count: usize = msg_send![&*array, count];
                let mut out = Vec::with_capacity(count);
                for idx in 0..count {
                    let controller: *mut AnyObject = msg_send![&*array, objectAtIndex: idx];
                    if controller.is_null() {
                        continue;
                    }
                    let ext: *mut AnyObject = msg_send![&*controller, extendedGamepad];
                    if ext.is_null() {
                        continue;
                    }
                    disable_system_gesture(ext, sel!(buttonOptions));
                    disable_system_gesture(ext, sel!(buttonMenu));
                    disable_system_gesture(ext, sel!(buttonHome));
                    let vendor = nsstring_to_rust(msg_send![&*controller, vendorName]);
                    let category = nsstring_to_rust(msg_send![&*controller, productCategory]);
                    let name = format_controller_name(vendor.as_deref(), category.as_deref());

                    let dpad: *mut AnyObject = msg_send![&*ext, dpad];
                    let left_stick: *mut AnyObject = msg_send![&*ext, leftThumbstick];
                    let right_stick: *mut AnyObject = msg_send![&*ext, rightThumbstick];

                    let buttons: [f32; BUTTON_COUNT] = [
                        button_value(msg_send![&*ext, buttonA]),
                        button_value(msg_send![&*ext, buttonB]),
                        button_value(msg_send![&*ext, buttonX]),
                        button_value(msg_send![&*ext, buttonY]),
                        button_value(msg_send![&*ext, leftShoulder]),
                        button_value(msg_send![&*ext, rightShoulder]),
                        button_value(msg_send![&*ext, leftTrigger]),
                        button_value(msg_send![&*ext, rightTrigger]),
                        optional_button_value(ext, sel!(leftThumbstickButton)),
                        optional_button_value(ext, sel!(rightThumbstickButton)),
                        optional_button_value(ext, sel!(buttonMenu)),
                        optional_button_value(ext, sel!(buttonOptions)),
                        optional_button_value(ext, sel!(buttonHome)),
                        dpad_button_value(dpad, sel!(up)),
                        dpad_button_value(dpad, sel!(down)),
                        dpad_button_value(dpad, sel!(left)),
                        dpad_button_value(dpad, sel!(right)),
                    ];
                    let axes: [f32; AXIS_COUNT] = [
                        stick_axis_value(left_stick, sel!(xAxis)),
                        stick_axis_value(left_stick, sel!(yAxis)),
                        stick_axis_value(right_stick, sel!(xAxis)),
                        stick_axis_value(right_stick, sel!(yAxis)),
                    ];
                    out.push(ControllerSnapshot {
                        id: controller as usize,
                        name,
                        buttons,
                        axes,
                    });
                }
                out
            }
        })
    }

    unsafe fn nsstring_to_rust(obj: *mut AnyObject) -> Option<String> {
        if obj.is_null() {
            return None;
        }
        // SAFETY: `obj` is a non-null `NSString*`; `UTF8String` returns a NUL-terminated UTF-8 pointer
        // valid for the duration of the enclosing `autoreleasepool`.
        unsafe {
            let ptr: *const c_char = msg_send![&*obj, UTF8String];
            if ptr.is_null() {
                return None;
            }
            Some(CStr::from_ptr(ptr).to_string_lossy().into_owned())
        }
    }

    unsafe fn button_value(btn: *mut AnyObject) -> f32 {
        if btn.is_null() {
            return 0.0;
        }
        // SAFETY: `btn` is a non-null `GCControllerButtonInput*`.
        let v: f32 = unsafe { msg_send![&*btn, value] };
        if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }
    }

    unsafe fn disable_system_gesture(ext: *mut AnyObject, selector: Sel) {
        // SAFETY: `ext` is a non-null `GCExtendedGamepad*`; check selectors for macOS version safety.
        unsafe {
            let has_button: bool = msg_send![&*ext, respondsToSelector: selector];
            if !has_button {
                return;
            }
            let btn: *mut AnyObject = msg_send![&*ext, performSelector: selector];
            if btn.is_null() {
                return;
            }
            let has_pref: bool = msg_send![&*btn, respondsToSelector: sel!(setPreferredSystemGestureState:)];
            if !has_pref {
                return;
            }
            let current: isize = msg_send![&*btn, preferredSystemGestureState];
            if current != SYSTEM_GESTURE_STATE_DISABLED {
                let _: () = msg_send![&*btn, setPreferredSystemGestureState: SYSTEM_GESTURE_STATE_DISABLED];
            }
        }
    }

    unsafe fn optional_button_value(ext: *mut AnyObject, selector: Sel) -> f32 {
        // SAFETY: `ext` is a non-null `GCExtendedGamepad*`; check `respondsToSelector:` for macOS version safety.
        unsafe {
            let responds: bool = msg_send![&*ext, respondsToSelector: selector];
            if !responds {
                return 0.0;
            }
            let btn: *mut AnyObject = msg_send![&*ext, performSelector: selector];
            button_value(btn)
        }
    }

    unsafe fn dpad_button_value(dpad: *mut AnyObject, selector: Sel) -> f32 {
        if dpad.is_null() {
            return 0.0;
        }
        // SAFETY: `dpad` is a non-null `GCControllerDirectionPad*`.
        unsafe {
            let btn: *mut AnyObject = msg_send![&*dpad, performSelector: selector];
            button_value(btn)
        }
    }

    unsafe fn stick_axis_value(stick: *mut AnyObject, selector: Sel) -> f32 {
        if stick.is_null() {
            return 0.0;
        }
        // SAFETY: `stick` is a non-null `GCControllerDirectionPad*`; `xAxis`/`yAxis` returns `GCControllerAxisInput*`.
        unsafe {
            let axis: *mut AnyObject = msg_send![&*stick, performSelector: selector];
            if axis.is_null() {
                return 0.0;
            }
            let v: f32 = msg_send![&*axis, value];
            if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::InputPlugin;

    #[test]
    fn format_controller_name_preserves_glyph_family_hints() {
        assert_eq!(
            format_controller_name(Some("Controller"), Some("Xbox One")),
            "Controller (Xbox One)"
        );
        assert_eq!(
            format_controller_name(Some("DualSense Wireless Controller"), Some("DualSense")),
            "DualSense Wireless Controller"
        );
        assert_eq!(format_controller_name(None, Some("Xbox One")), "Xbox One");
        assert_eq!(format_controller_name(None, None), "Game Controller");
    }

    #[test]
    fn sync_snapshots_drives_bevy_gamepad_lifecycle_buttons_and_axes() {
        #[derive(Default, Resource)]
        struct Snapshots(Vec<ControllerSnapshot>);

        let mut app = App::new();
        app.add_plugins(InputPlugin)
            .init_resource::<MacosGamepads>()
            .init_resource::<Snapshots>();

        app.add_systems(
            PreUpdate,
            (move |mut commands: Commands,
                   snaps: Res<Snapshots>,
                   mut pads: ResMut<MacosGamepads>,
                   mut raw: MessageWriter<RawGamepadEvent>,
                   mut conn: MessageWriter<GamepadConnectionEvent>,
                   mut btn: MessageWriter<RawGamepadButtonChangedEvent>,
                   mut axis: MessageWriter<RawGamepadAxisChangedEvent>| {
                sync_snapshots(
                    &snaps.0,
                    &mut pads,
                    &mut commands,
                    &mut raw,
                    &mut conn,
                    &mut btn,
                    &mut axis,
                );
            })
            .before(InputSystems),
        );

        // 1. Connect wired USB Xbox One controller + press A (South) + tilt left stick right.
        let mut buttons = [0.0; BUTTON_COUNT];
        buttons[0] = 1.0; // South (A)
        buttons[6] = 0.85; // LeftTrigger2 (LT)
        let mut axes = [0.0; AXIS_COUNT];
        axes[0] = 0.75; // LeftStickX
        app.world_mut().resource_mut::<Snapshots>().0 = vec![ControllerSnapshot {
            id: 0x1000,
            name: "Controller (Xbox One)".to_owned(),
            buttons,
            axes,
        }];
        app.update();

        let (entity, pad, name) = app
            .world_mut()
            .query::<(Entity, &Gamepad, &Name)>()
            .single(app.world())
            .expect("connected gamepad entity");
        assert_eq!(name.as_str(), "Controller (Xbox One)");
        assert!(pad.pressed(GamepadButton::South));
        assert!(pad.just_pressed(GamepadButton::South));
        assert!((pad.get(GamepadButton::LeftTrigger2).unwrap_or(0.0) - 0.85).abs() < 0.05);
        assert!((pad.get(GamepadAxis::LeftStickX).unwrap_or(0.0) - 0.75).abs() < 0.05);

        // 2. Release A and return stick to center.
        app.world_mut().resource_mut::<Snapshots>().0 = vec![ControllerSnapshot {
            id: 0x1000,
            name: "Controller (Xbox One)".to_owned(),
            buttons: [0.0; BUTTON_COUNT],
            axes: [0.0; AXIS_COUNT],
        }];
        app.update();

        let pad = app.world().get::<Gamepad>(entity).unwrap();
        assert!(!pad.pressed(GamepadButton::South));
        assert!(pad.just_released(GamepadButton::South));
        assert!(pad.get(GamepadAxis::LeftStickX).unwrap_or(1.0).abs() < 0.01);

        // 3. Unplug controller -> Gamepad component removed.
        app.world_mut().resource_mut::<Snapshots>().0.clear();
        app.update();
        assert!(app.world().get::<Gamepad>(entity).is_none());
    }
}
