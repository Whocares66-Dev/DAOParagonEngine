//! Bevy-native controller plugin: reads Bevy `Gamepad` components (`GilrsPlugin`), tracks active
//! input modality (`KeyboardMouse` vs `Gamepad`) and PlayStation/Xbox glyph style, produces
//! Scaleform `_global.Gamepad` button/direction repeat events, drives the console radial wheel &
//! Battle Menu quickslot triggers, and exposes analog stick axes to the camera and GUI data tree.

use crate::camera::CameraTarget;
use crate::input::KeyMessage;
use crate::input::controls::Pointer;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::GameMode;
use paragon_core::gui::controller::{
    ControllerAnalog, ControllerGlyphs, ControllerPreference, DirectionRepeater, GamepadMovieEvent, InputDeviceMode,
    apply_radial_deadzone, button_id,
};
use std::sync::{Arc, Mutex};

/// Tuning parameters for Bevy controller input, sticks, and triggers.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct ControllerConfig {
    pub preference: ControllerPreference,
    pub deadzone_left: f32,
    pub deadzone_right: f32,
    pub trigger_threshold: f32,
    pub yaw_speed: f32,
    pub pitch_speed: f32,
}

impl Default for ControllerConfig {
    fn default() -> Self {
        Self {
            preference: ControllerPreference::Auto,
            deadzone_left: 0.24,
            deadzone_right: 0.27,
            trigger_threshold: 0.50,
            yaw_speed: 2.2,
            pitch_speed: 1.3,
        }
    }
}

/// Emitted whenever the active input modality or button glyph family changes.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GamepadModeChanged {
    pub mode: InputDeviceMode,
    pub glyphs: ControllerGlyphs,
}

/// Shared state between Scaleform movie hooks (`EnableGamepadEvents`, `DisableGamepadEvents`,
/// `ForwardGamepadInput`, `LockGamepadInput`) and [`ControllerState`].
#[derive(Resource, Clone, Default)]
pub struct GamepadGuiBridge(pub Arc<Mutex<GamepadGuiBridgeInner>>);

#[derive(Default)]
pub struct GamepadGuiBridgeInner {
    /// Logical names of movies that currently have `_global.Gamepad` listeners registered.
    pub listeners: HashSet<String>,
    /// Set by `LockGamepadInput` while a console movie animates a transition.
    pub locked: bool,
    /// Single per-dispatch forward flag set by `ForwardGamepadInput` (matching vanilla Scaleform's
    /// boolean fallthrough model: the active movie did not consume the current event, so forward
    /// that event once to the next lower listening movie).
    pub forward_current: bool,
}

impl GamepadGuiBridge {
    pub fn enable_events(&self, movie: &str) {
        self.0.lock().unwrap().listeners.insert(movie.to_owned());
    }

    pub fn disable_events(&self, movie: &str) {
        self.0.lock().unwrap().listeners.remove(movie);
    }

    pub fn forget_movie(&self, movie: &str) {
        self.0.lock().unwrap().listeners.remove(movie);
    }

    pub fn has_listener(&self, movie: &str) -> bool {
        self.0.lock().unwrap().listeners.contains(movie)
    }

    pub fn lock_input(&self) {
        self.0.lock().unwrap().locked = true;
    }

    pub fn take_locked(&self) -> bool {
        let mut inner = self.0.lock().unwrap();
        std::mem::take(&mut inner.locked)
    }

    pub fn request_forward(&self) {
        self.0.lock().unwrap().forward_current = true;
    }

    pub fn take_forward(&self) -> bool {
        let mut inner = self.0.lock().unwrap();
        std::mem::take(&mut inner.forward_current)
    }
}

/// Runtime Bevy controller state updated every frame in `PreUpdate`.
#[derive(Resource, Debug)]
pub struct ControllerState {
    pub mode: InputDeviceMode,
    pub glyphs: ControllerGlyphs,
    pub active_gamepad: Option<Entity>,
    pub analog: ControllerAnalog,
    /// Scaleform `_global.Gamepad` button events generated this frame.
    pub movie_events: Vec<GamepadMovieEvent>,
    /// True while text is entered with the pad ([`crate::ui::text_entry`]): the keyboard types into it then, and
    /// neither it nor the mouse takes the screens back from the pad.
    pub entering_text: bool,
    /// True while console `.gfx` movies are active (`Gamepad` mode + console movies installed).
    pub console_ui_active: bool,
    /// True while the console radial quickbar wheel is open in Explore/Combat.
    pub radial_open: bool,
    /// True when opening the radial wheel paused the world clock (so closing it restores play).
    pub radial_paused_world: bool,
    /// Whether the player is holding right trigger (Battle Menu page 2 shift).
    pub right_trigger_held: bool,
    /// Whether the left trigger was above threshold on the prior frame.
    left_trigger_held: bool,
    /// Whether the left/right trigger analog edge fired this frame.
    left_trigger_just_pressed: bool,
    left_trigger_just_released: bool,
    /// Whether L3 object highlight toggle is currently latched on.
    pub glow_toggled: bool,
    dpad_repeater: DirectionRepeater,
    left_stick_repeater: DirectionRepeater,
    right_stick_repeater: DirectionRepeater,
    /// Target auto-selected by proximity in Gamepad mode so leaving Gamepad mode clears only auto-targets.
    auto_target: Option<u32>,
    /// Seconds remaining where a manually D-Pad-cycled target is preserved over proximity auto-targeting.
    manual_target_timer: f32,
    /// Brief post-transition grace (seconds) after leaving Dialog/Cutscene/Movie/FullScreen/Popup/Radial
    /// so mashing B/X/Y to close a screen or skip dialogue does not fire a Battle Menu quickslot on return.
    world_action_grace: f32,
    /// Latched when the radial wheel closes so trailing left-stick deflection from picking a wedge does
    /// not inject `DirectMove` and immediately cancel the ability cast from the wheel; cleared once the
    /// left stick returns inside `deadzone_left`.
    pub require_left_stick_neutral: bool,
    /// Latched when `radialquickbar.gfx` closes itself in Hold-LT mode (e.g. entering AoE ground targeting)
    /// so holding LT does not immediately reopen the wheel on the same frame; cleared once LT is released.
    require_lt_release_for_radial: bool,
    /// True on the single frame `mode` transitioned (`KeyboardMouse <-> Gamepad`) so the triggering input only
    /// switches the UI modality without also executing an action (such as `B` closing Inventory or `Esc` closing a
    /// console menu).
    pub mode_switched_this_frame: bool,
    /// Digital button IDs pressed on the `KeyboardMouse -> Gamepad` switch frame whose matching release should also
    /// be swallowed so movies never see an orphan `RELEASED` event.
    suppressed_release_buttons: Vec<u8>,
    /// Per-gamepad `[left, right]` flags recording whether `GamepadAxis::LeftZ` / `RightZ` has been
    /// observed resting negative (`< -0.5`), indicating gilrs's bipolar `[-1.0, 1.0]` default axis
    /// range rather than a `[0.0, 1.0]` axis.
    trigger_axis_bipolar: HashMap<Entity, [bool; 2]>,
}

impl Default for ControllerState {
    fn default() -> Self {
        Self {
            mode: InputDeviceMode::KeyboardMouse,
            glyphs: ControllerGlyphs::Xbox,
            active_gamepad: None,
            analog: ControllerAnalog::default(),
            movie_events: Vec::new(),
            entering_text: false,
            console_ui_active: false,
            radial_open: false,
            radial_paused_world: false,
            right_trigger_held: false,
            left_trigger_held: false,
            left_trigger_just_pressed: false,
            left_trigger_just_released: false,
            glow_toggled: false,
            dpad_repeater: DirectionRepeater::default(),
            left_stick_repeater: DirectionRepeater::default(),
            right_stick_repeater: DirectionRepeater::default(),
            auto_target: None,
            manual_target_timer: 0.0,
            world_action_grace: 0.0,
            require_left_stick_neutral: false,
            require_lt_release_for_radial: false,
            mode_switched_this_frame: false,
            suppressed_release_buttons: Vec::new(),
            trigger_axis_bipolar: HashMap::new(),
        }
    }
}

impl ControllerState {
    fn trigger_axis_bipolar(&self, entity: Entity) -> [bool; 2] {
        self.trigger_axis_bipolar.get(&entity).copied().unwrap_or([false; 2])
    }

    pub fn is_gamepad(&self) -> bool {
        self.mode == InputDeviceMode::Gamepad
    }

    /// Right-stick camera yaw rate (radians/sec normalized to controller scale).
    pub fn camera_yaw(&self, config: &ControllerConfig) -> f32 {
        if self.is_gamepad() && !self.radial_open {
            self.analog.thumb_rx * config.yaw_speed
        } else {
            0.0
        }
    }

    /// Right-stick camera pitch rate (radians/sec normalized to controller scale).
    pub fn camera_pitch(&self, config: &ControllerConfig) -> f32 {
        if self.is_gamepad() && !self.radial_open {
            -self.analog.thumb_ry * config.pitch_speed
        } else {
            0.0
        }
    }
}

/// Digital Bevy `GamepadButton` -> Scaleform `_global.Gamepad` button ID table.
/// D-pad buttons are handled separately through [`DirectionRepeater`] so held menus scroll smoothly.
const DIGITAL_MOVIE_BUTTONS: [(GamepadButton, u8); 10] = [
    (GamepadButton::Start, button_id::START),
    (GamepadButton::Select, button_id::BACK),
    (GamepadButton::LeftThumb, button_id::LEFT_THUMB),
    (GamepadButton::RightThumb, button_id::RIGHT_THUMB),
    (GamepadButton::LeftTrigger, button_id::LEFT_SHOULDER),
    (GamepadButton::RightTrigger, button_id::RIGHT_SHOULDER),
    (GamepadButton::South, button_id::BOTTOM_ACTION),
    (GamepadButton::East, button_id::RIGHT_ACTION),
    (GamepadButton::West, button_id::LEFT_ACTION),
    (GamepadButton::North, button_id::TOP_ACTION),
];

const DPAD_BUTTONS: [u8; 4] = [
    button_id::DPAD_UP,
    button_id::DPAD_DOWN,
    button_id::DPAD_LEFT,
    button_id::DPAD_RIGHT,
];

const LEFT_STICK_BUTTONS: [u8; 4] = [
    button_id::LEFT_THUMB_UP,
    button_id::LEFT_THUMB_DOWN,
    button_id::LEFT_THUMB_LEFT,
    button_id::LEFT_THUMB_RIGHT,
];

const RIGHT_STICK_BUTTONS: [u8; 4] = [
    button_id::RIGHT_THUMB_UP,
    button_id::RIGHT_THUMB_DOWN,
    button_id::RIGHT_THUMB_LEFT,
    button_id::RIGHT_THUMB_RIGHT,
];

/// Minimum physical mouse movement delta (pixels) in a frame before switching back to Keyboard/Mouse mode.
const MOUSE_SWITCH_THRESHOLD: f32 = 6.0;

/// Detects PlayStation vs Xbox glyph style from Bevy's `Gamepad` entity `Name`.
pub fn detect_glyphs_from_name(name: Option<&str>) -> ControllerGlyphs {
    let Some(name) = name else {
        return ControllerGlyphs::Xbox;
    };
    let lower = name.to_ascii_lowercase();
    if lower.contains("playstation")
        || lower.contains("dualshock")
        || lower.contains("dualsense")
        || lower.contains("ps3")
        || lower.contains("ps4")
        || lower.contains("ps5")
        || lower.contains("sony")
    {
        ControllerGlyphs::PlayStation
    } else {
        ControllerGlyphs::Xbox
    }
}

/// Minimum negative axis reading on `LeftZ` / `RightZ` that identifies a bipolar (`-1.0..=1.0`)
/// analog trigger axis (as produced by gilrs's default mapping on Linux `evdev`, where `ABS_Z` /
/// `ABS_RZ` rest near `-1.0`, cross `0.0` at 50% pull, and reach `+1.0` at full pull).
const BIPOLAR_TRIGGER_AXIS_THRESHOLD: f32 = -0.5;
/// Tiny residual floor after remapping `[-1.0, 1.0]` -> `[0.0, 1.0]` (gilrs maps `0..=255` rest `0`
/// to `-0.9921875`, which remaps to `0.0039`).
const TRIGGER_AXIS_REST_EPSILON: f32 = 0.01;

/// Reads an analog trigger value in `0.0..=1.0`, falling back to its digital press state and, for
/// pads with no gilrs SDL mapping (which report `ABS_Z` / `ABS_RZ` on `LeftZ` / `RightZ`), the
/// matching Z axis. When `axis_bipolar` is true, remaps gilrs's `[-1.0, 1.0]` axis range to
/// `[0.0, 1.0]` so actuation matches the 50% threshold of mapped triggers instead of 75%.
fn trigger_value(pad: &Gamepad, button: GamepadButton, axis_bipolar: bool) -> f32 {
    let button_value = pad
        .get(button)
        .unwrap_or_else(|| if pad.pressed(button) { 1.0 } else { 0.0 });
    let axis = match button {
        GamepadButton::LeftTrigger2 => pad.get(GamepadAxis::LeftZ),
        GamepadButton::RightTrigger2 => pad.get(GamepadAxis::RightZ),
        _ => None,
    };
    let axis_value = match axis {
        Some(v) if axis_bipolar => {
            let normalized = (v + 1.0) * 0.5;
            if normalized < TRIGGER_AXIS_REST_EPSILON {
                0.0
            } else {
                normalized
            }
        }
        Some(v) => v,
        None => 0.0,
    };
    button_value.max(axis_value).clamp(0.0, 1.0)
}

/// Whether `pad` produced any meaningful input this frame (button press, trigger pull, or stick past deadzone).
fn gamepad_has_activity(pad: &Gamepad, config: &ControllerConfig, trigger_axis_bipolar: [bool; 2]) -> bool {
    let any_digital = pad.get_just_pressed().next().is_some()
        || pad.get_pressed().next().is_some()
        || pad.get_just_released().next().is_some();
    if any_digital {
        return true;
    }
    let left = pad.left_stick();
    let right = pad.right_stick();
    apply_radial_deadzone(left.x, left.y, config.deadzone_left) != (0.0, 0.0)
        || apply_radial_deadzone(right.x, right.y, config.deadzone_right) != (0.0, 0.0)
        || trigger_value(pad, GamepadButton::LeftTrigger2, trigger_axis_bipolar[0]) >= config.trigger_threshold
        || trigger_value(pad, GamepadButton::RightTrigger2, trigger_axis_bipolar[1]) >= config.trigger_threshold
}

/// Bevy plugin registering native controller polling, mode switching, and gameplay action dispatch.
pub struct ControllerPlugin;

impl Plugin for ControllerPlugin {
    fn build(&self, app: &mut App) {
        let preference = crate::settings::Settings::in_world(app.world()).controller;
        let config = ControllerConfig {
            preference,
            ..ControllerConfig::default()
        };
        let initial_state = match preference {
            ControllerPreference::ForceGamepad(glyphs) => ControllerState {
                mode: InputDeviceMode::Gamepad,
                glyphs,
                ..ControllerState::default()
            },
            ControllerPreference::Auto | ControllerPreference::Disabled => ControllerState::default(),
        };
        app.insert_resource(config)
            .insert_resource(initial_state)
            .init_resource::<GamepadGuiBridge>()
            .add_message::<GamepadModeChanged>()
            .add_systems(
                PreUpdate,
                poll_controller
                    .after(bevy::input::InputSystems)
                    .before(super::InputSet::Read),
            )
            .add_systems(
                Update,
                (controller_proximity_target, dispatch_world_actions)
                    .chain()
                    .in_set(crate::frame::InputDispatchSet),
            )
            .add_systems(PostUpdate, sync_controller_cursor_visibility);
    }
}

/// Hides the OS mouse pointer whenever Gamepad mode is active on a focused window (including during AoE ability
/// targeting), and restores it as soon as the user switches back to Keyboard/Mouse or unfocuses the window, without
/// overriding mouse-drag orbit holds (`cursor_held`).
fn sync_controller_cursor_visibility(
    state: Res<ControllerState>,
    camera: Option<Res<crate::camera::GameCamera>>,
    mut windows: Query<(&Window, &mut bevy::window::CursorOptions), With<bevy::window::PrimaryWindow>>,
) {
    if camera.as_deref().is_some_and(|c| c.cursor_held) {
        return;
    }
    let Ok((window, mut cursor)) = windows.single_mut() else {
        return;
    };
    let want_visible = !window.focused || !state.is_gamepad();
    if cursor.visible != want_visible {
        cursor.visible = want_visible;
    }
}

/// Polls Bevy `Gamepad`s each frame, switches active input modality, and produces Scaleform button/repeat events.
#[expect(
    clippy::too_many_arguments,
    reason = "reads Bevy keyboard, mouse, gamepad, window focus, and controller config/state"
)]
pub fn poll_controller(
    pads: Query<(Entity, &Gamepad, Option<&Name>)>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    mouse_motion: Res<AccumulatedMouseMotion>,
    time: Res<Time<Real>>,
    pointer: Pointer,
    config: Res<ControllerConfig>,
    mut state: ResMut<ControllerState>,
    mut mode_changed: MessageWriter<GamepadModeChanged>,
) {
    state.movie_events.clear();
    state.left_trigger_just_pressed = false;
    state.left_trigger_just_released = false;
    state.mode_switched_this_frame = false;

    let dt = time.delta_secs().min(0.1);
    let focused = pointer.focused();
    let prev_mode = state.mode;
    let prev_glyphs = state.glyphs;

    state.trigger_axis_bipolar.retain(|&entity, _| pads.contains(entity));
    for (entity, pad, _) in pads.iter() {
        let left_neg = pad
            .get(GamepadAxis::LeftZ)
            .is_some_and(|v| v < BIPOLAR_TRIGGER_AXIS_THRESHOLD);
        let right_neg = pad
            .get(GamepadAxis::RightZ)
            .is_some_and(|v| v < BIPOLAR_TRIGGER_AXIS_THRESHOLD);
        if left_neg || right_neg {
            let entry = state.trigger_axis_bipolar.entry(entity).or_default();
            entry[0] |= left_neg;
            entry[1] |= right_neg;
        }
    }
    // Pick the active gamepad: keep the previously active one if it still exists and has activity,
    // otherwise switch to whichever connected gamepad moved or pressed a button this frame.
    let active_entry = if focused && config.preference != ControllerPreference::Disabled {
        pads.iter()
            .find(|(entity, pad, _)| gamepad_has_activity(pad, &config, state.trigger_axis_bipolar(*entity)))
            .or_else(|| {
                state
                    .active_gamepad
                    .and_then(|e| pads.get(e).ok())
                    .or_else(|| pads.iter().next())
            })
    } else {
        None
    };

    let pad_active_now = active_entry
        .is_some_and(|(entity, pad, _)| gamepad_has_activity(pad, &config, state.trigger_axis_bipolar(entity)));
    let kbm_active_now = focused
        && !state.entering_text
        && (keys.get_just_pressed().next().is_some()
            || mouse_buttons.get_just_pressed().next().is_some()
            || mouse_motion.delta.length() >= MOUSE_SWITCH_THRESHOLD);

    match config.preference {
        ControllerPreference::Disabled => {
            state.mode = InputDeviceMode::KeyboardMouse;
        }
        ControllerPreference::ForceGamepad(forced_glyphs) => {
            state.glyphs = forced_glyphs;
            if kbm_active_now && !pad_active_now {
                state.mode = InputDeviceMode::KeyboardMouse;
            } else if pad_active_now {
                state.mode = InputDeviceMode::Gamepad;
            }
        }
        ControllerPreference::Auto => {
            if pad_active_now {
                state.mode = InputDeviceMode::Gamepad;
            } else if kbm_active_now {
                state.mode = InputDeviceMode::KeyboardMouse;
            }
        }
    }

    let mode_switched = state.mode != prev_mode;
    state.mode_switched_this_frame = mode_switched;

    if let Some((entity, pad, name)) = active_entry {
        state.active_gamepad = Some(entity);
        if !matches!(config.preference, ControllerPreference::ForceGamepad(_)) {
            state.glyphs = detect_glyphs_from_name(name.map(Name::as_str));
        }

        let left_raw = pad.left_stick();
        let right_raw = pad.right_stick();
        let (lx, ly) = apply_radial_deadzone(left_raw.x, left_raw.y, config.deadzone_left);
        let (rx, ry) = apply_radial_deadzone(right_raw.x, right_raw.y, config.deadzone_right);
        let bipolar = state.trigger_axis_bipolar(entity);
        let lt = trigger_value(pad, GamepadButton::LeftTrigger2, bipolar[0]);
        let rt = trigger_value(pad, GamepadButton::RightTrigger2, bipolar[1]);

        state.analog = if mode_switched {
            ControllerAnalog::default()
        } else {
            ControllerAnalog {
                thumb_lx: lx,
                thumb_ly: ly,
                thumb_rx: rx,
                thumb_ry: ry,
                left_trigger: lt,
                right_trigger: rt,
            }
        };
        if state.require_left_stick_neutral && !state.radial_open && lx == 0.0 && ly == 0.0 {
            state.require_left_stick_neutral = false;
        }

        if state.mode == InputDeviceMode::Gamepad {
            let lt_down = lt >= config.trigger_threshold;
            let rt_down = rt >= config.trigger_threshold;
            let dpad = [
                pad.pressed(GamepadButton::DPadUp),
                pad.pressed(GamepadButton::DPadDown),
                pad.pressed(GamepadButton::DPadLeft),
                pad.pressed(GamepadButton::DPadRight),
            ];
            if mode_switched {
                // Consume the press/deflection that switched from Keyboard/Mouse to Gamepad so the first input
                // only transitions the UI modality instead of also triggering an action (e.g. B closing Inventory).
                state.suppressed_release_buttons.clear();
                for (button, id) in DIGITAL_MOVIE_BUTTONS {
                    if pad.pressed(button) || pad.just_pressed(button) {
                        state.suppressed_release_buttons.push(id);
                    }
                }
                state.left_trigger_held = lt_down;
                state.right_trigger_held = rt_down;
                if lt_down {
                    state.require_lt_release_for_radial = true;
                }
                let mut discarded = Vec::new();
                state.dpad_repeater.update(dpad, DPAD_BUTTONS, dt, &mut discarded);
                state
                    .left_stick_repeater
                    .update_stick(lx, ly, LEFT_STICK_BUTTONS, dt, &mut discarded);
                state
                    .right_stick_repeater
                    .update_stick(rx, ry, RIGHT_STICK_BUTTONS, dt, &mut discarded);
            } else {
                let mut events = Vec::new();
                for (button, id) in DIGITAL_MOVIE_BUTTONS {
                    if pad.just_pressed(button) {
                        state.suppressed_release_buttons.retain(|&b| b != id);
                        events.push(GamepadMovieEvent::pressed(id));
                    }
                    if pad.just_released(button) {
                        if let Some(pos) = state.suppressed_release_buttons.iter().position(|&b| b == id) {
                            state.suppressed_release_buttons.swap_remove(pos);
                        } else {
                            events.push(GamepadMovieEvent::released(id));
                        }
                    }
                }

                if lt_down && !state.left_trigger_held {
                    state.left_trigger_just_pressed = true;
                    events.push(GamepadMovieEvent::pressed(button_id::LEFT_TRIGGER));
                } else if !lt_down && state.left_trigger_held {
                    state.left_trigger_just_released = true;
                    events.push(GamepadMovieEvent::released(button_id::LEFT_TRIGGER));
                }
                state.left_trigger_held = lt_down;
                if !lt_down {
                    state.require_lt_release_for_radial = false;
                }

                if rt_down && !state.right_trigger_held {
                    events.push(GamepadMovieEvent::pressed(button_id::RIGHT_TRIGGER));
                } else if !rt_down && state.right_trigger_held {
                    events.push(GamepadMovieEvent::released(button_id::RIGHT_TRIGGER));
                }
                state.right_trigger_held = rt_down;

                state.dpad_repeater.update(dpad, DPAD_BUTTONS, dt, &mut events);
                state
                    .left_stick_repeater
                    .update_stick(lx, ly, LEFT_STICK_BUTTONS, dt, &mut events);
                state
                    .right_stick_repeater
                    .update_stick(rx, ry, RIGHT_STICK_BUTTONS, dt, &mut events);
                state.movie_events = events;
            }
        } else {
            state.suppressed_release_buttons.clear();
            release_held_repeaters(&mut state);
        }
    } else {
        state.active_gamepad = None;
        state.analog = ControllerAnalog::default();
        state.suppressed_release_buttons.clear();
        release_held_repeaters(&mut state);
    }

    if state.mode != prev_mode || state.glyphs != prev_glyphs {
        mode_changed.write(GamepadModeChanged {
            mode: state.mode,
            glyphs: state.glyphs,
        });
    }
}

fn release_held_repeaters(state: &mut ControllerState) {
    let mut released = Vec::new();
    state.dpad_repeater.release_all(DPAD_BUTTONS, &mut released);
    state.left_stick_repeater.release_all(LEFT_STICK_BUTTONS, &mut released);
    state
        .right_stick_repeater
        .release_all(RIGHT_STICK_BUTTONS, &mut released);
    state.left_trigger_held = false;
    state.right_trigger_held = false;
    state.require_left_stick_neutral = false;
    state.require_lt_release_for_radial = false;
    if state.mode == InputDeviceMode::Gamepad {
        state.movie_events.extend(released);
    }
}

/// In Gamepad mode during Explore/Combat, automatically selects the nearest interactable NPC,
/// placeable (chest, door, lever, area transition), lootable corpse, or enemy in front of the
/// controlled character so its highlight/nameplate appears and pressing A (`BottomAction`) interacts
/// immediately via `PerformDefaultActionOnTargetMessage`.
fn controller_proximity_target(
    mut access: ParamSet<(
        &World,
        (ResMut<ControllerState>, Option<ResMut<paragon_core::input::InputState>>),
    )>,
) {
    let decision = {
        let world = access.p0();
        let Some(state) = world.get_resource::<ControllerState>() else {
            return;
        };
        let dt = world
            .get_resource::<Time<Real>>()
            .map_or(0.0, |t| t.delta_secs().min(0.1));
        if state.is_gamepad() {
            let in_explore = world
                .get_resource::<GameModeController>()
                .is_some_and(|m| m.mode().is_explore_or_combat());
            let in_combat = world
                .get_resource::<GameModeController>()
                .is_some_and(|m| m.mode() == GameMode::Combat);
            #[cfg(feature = "gui")]
            let blocked_by_gui = world.get_resource::<crate::ui::gui::SharedTree>().is_some_and(|t| {
                let guard = t.lock();
                !guard.full_screens.is_empty() || guard.popup
            });
            #[cfg(not(feature = "gui"))]
            let blocked_by_gui = false;
            let aiming = world
                .get_resource::<paragon_core::input::InputState>()
                .is_some_and(|i| i.aim.is_in_targeting_mode());
            if !in_explore
                || state.radial_open
                || blocked_by_gui
                || aiming
                || !crate::scripting::rules::has_rules(world)
            {
                return;
            }
            let Some(install) = world.get_resource::<crate::world::level::Install>() else {
                return;
            };
            let w = crate::scripting::rules::rules(world);
            let hero = paragon_core::game::party::selection::controlled(w.party_state());
            let Some(hero_place) = w.place(hero) else {
                return;
            };
            let hero_pos = hero_place.position;
            let fwd_xy = Vec2::new(hero_place.orientation.x, hero_place.orientation.y);
            let forward = if fwd_xy.length_squared() > 1e-4 {
                fwd_xy.normalize()
            } else {
                Vec2::Y
            };
            let data = crate::scripting::install_data::InstallData::new(&install.0, None);
            let current_selected = world
                .get_resource::<paragon_core::input::InputState>()
                .and_then(|i| i.explore.selected_target);

            // Preserve a manually D-Pad-cycled target while the timer is active and the target stays valid/nearby.
            let next_timer = (state.manual_target_timer - dt).max(0.0);
            if next_timer > 0.0
                && let Some(locked) = current_selected
                && locked != hero
                && w.activity(locked)
                    .is_some_and(paragon_core::world::state::activity::Activity::is_active)
                && paragon_core::gui::explore_actions::get_primary_action_kind(w, &data, locked) != 0
                && w.place(locked).is_some_and(|p| {
                    let dx = p.position.x - hero_pos.x;
                    let dy = p.position.y - hero_pos.y;
                    (dx * dx + dy * dy).sqrt() <= 18.0
                })
            {
                (current_selected, next_timer, false, true)
            } else {
                let in_area = paragon_core::gui::target_cycle::AreaObjectsIterator::new(w).collect_candidates(w);
                let mut best: Option<(u32, f32)> = None;
                for id in in_area {
                    if id == hero {
                        continue;
                    }
                    let Some(obj) = w.get(id) else {
                        continue;
                    };
                    if !w
                        .activity(id)
                        .is_some_and(paragon_core::world::state::activity::Activity::is_active)
                    {
                        continue;
                    }
                    let is_creature = obj.kind == paragon_core::world::state::object::ObjectType::Creature;
                    let visible = if is_creature {
                        crate::render::glow::creature_can_glow(w, &install.0, id)
                    } else {
                        w.model_state(id).is_some_and(|m| m.shown_in_room)
                    };
                    if !visible {
                        continue;
                    }
                    if paragon_core::gui::explore_actions::get_primary_action_kind(w, &data, id) == 0 {
                        continue;
                    }
                    let Some(place) = w.place(id) else {
                        continue;
                    };
                    let dz = (place.position.z - hero_pos.z).abs();
                    if dz > 3.5 {
                        continue;
                    }
                    let delta = Vec2::new(place.position.x - hero_pos.x, place.position.y - hero_pos.y);
                    let dist = delta.length();
                    let is_hostile = w.creature(id).is_some_and(|c| c.hostility.is_hostile);
                    let is_party = w.party_state().membership.active().contains(&id);
                    if is_party && in_combat {
                        continue;
                    }
                    let max_range = if is_hostile {
                        if in_combat { 14.0 } else { 9.0 }
                    } else if is_party {
                        3.0
                    } else {
                        5.5 + place.interaction_radius.clamp(0.0, 2.5)
                    };
                    if dist > max_range {
                        continue;
                    }
                    let dot = if dist > 0.25 { forward.dot(delta / dist) } else { 1.0 };
                    if dist > 2.4 && dot < 0.0 {
                        continue;
                    }
                    let mut score = dist + (1.0 - dot) * 2.5;
                    if is_hostile && in_combat {
                        score -= 1.5;
                    }
                    if is_party {
                        score += 2.5;
                    }
                    if state.auto_target == Some(id) {
                        score -= 0.6;
                    }
                    if best.is_none_or(|(_, best_score)| score < best_score) {
                        best = Some((id, score));
                    }
                }
                (best.map(|(id, _)| id), 0.0, false, false)
            }
        } else {
            let clear = state.auto_target.is_some();
            if !clear {
                return;
            }
            (None, 0.0, true, false)
        }
    };

    let (chosen, next_timer, leaving_gamepad, keep_manual) = decision;
    let (mut state, mut input) = access.p1();
    state.manual_target_timer = next_timer;
    if leaving_gamepad {
        if let Some(ref mut input) = input
            && input.explore.selected_target == state.auto_target
        {
            input.explore.selected_target = None;
        }
        state.auto_target = None;
        return;
    }
    if keep_manual {
        return;
    }
    state.auto_target = chosen;
    if let Some(ref mut input) = input
        && input.explore.selected_target != chosen
    {
        input.explore.selected_target = chosen;
    }
}

/// Dispatches console gameplay controls in Explore/Combat when no full-screen GUI or popup owns the pad:
/// - LT opens/closes the Radial Quickbar (pausing/resuming the world clock cleanly);
/// - RT shifts the Battle Menu between slot pages 0 and 1;
/// - X / Y / B trigger Battle Menu quickslots (when not aiming an ability);
/// - Start opens the pause menu, Back opens the area map (the console notifications' own to answer while they are up),
///   LB/RB cycle party members, D-Pad Left/Right cycle targets, L3 toggles glow, R3 snaps camera.
#[expect(
    clippy::too_many_arguments,
    reason = "coordinates controller state, game mode, pause clock, targeting, and output messages"
)]
fn dispatch_world_actions(
    mut state: ResMut<ControllerState>,
    time: Option<Res<Time<Real>>>,
    mode: Option<Res<GameModeController>>,
    input_state: Option<Res<paragon_core::input::InputState>>,
    #[cfg(feature = "gui")] tree: Option<Res<crate::ui::gui::SharedTree>>,
    #[cfg(feature = "gui")] bridge: Option<Res<GamepadGuiBridge>>,
    clock: Option<Res<paragon_core::world::state::timer::WorldClock>>,
    mut commands: Commands,
    mut key_messages: MessageWriter<KeyMessage>,
    mut camera_targets: MessageWriter<CameraTarget>,
) {
    const WORLD_ACTION_TRANSITION_GRACE_SECONDS: f32 = 0.25;
    let dt = time.as_deref().map_or(0.0, |t| t.delta_secs().min(0.1));
    let current_mode = mode.as_deref().map(GameModeController::mode);
    let in_explore = current_mode.is_some_and(GameMode::is_explore_or_combat);
    let mut radial_toggle = false;
    let mut console_ui_active = false;
    #[cfg(feature = "gui")]
    if let Some(tree) = tree.as_deref() {
        let t = tree.lock();
        radial_toggle = t.options.number("GameOptions.RadialToggle") != 0.0;
        console_ui_active = t.controller.console_ui_active();
    }
    state.console_ui_active = console_ui_active;

    let request_pause = |commands: &mut Commands, paused: bool| {
        commands.queue(move |world: &mut World| {
            if crate::scripting::rules::has_rules(world) {
                crate::scripting::rules::rules_mut(world).set_paused(paused, false);
            }
        });
    };

    // Check if a modal screen, popup, or tutorial box is currently open over Explore/Combat, and whether
    // `radialquickbar` dismissed itself via `HideGUIScreen RadialQuickbar`.
    #[cfg(feature = "gui")]
    let (screen_blocks_world, top_full_screen, popup_open, examine_open, tutorial_open, radial_dismissed_by_movie) =
        tree.as_deref().map_or(
            (
                false,
                paragon_core::gui::full_screen::Screen::None,
                false,
                false,
                false,
                false,
            ),
            |t| {
                let guard = t.lock();
                let popup_open = guard.popup;
                let examine_open = guard.controller.examine.open
                    || !guard.controller.examine.text.is_empty()
                    || guard
                        .written
                        .get("GUIPopupLayer.ExamineText")
                        .is_some_and(|s| !s.is_empty());
                let tutorial_open = guard.tutorials.enabled
                    && !guard.tutorials.entries.is_empty()
                    && !popup_open
                    && !examine_open
                    && guard.full_screens.is_empty();
                (
                    !guard.full_screens.is_empty() || popup_open,
                    guard.full_screens.top(),
                    popup_open,
                    examine_open,
                    tutorial_open,
                    state.radial_open && !guard.controller.radial_open,
                )
            },
        );
    #[cfg(not(feature = "gui"))]
    let (screen_blocks_world, top_full_screen, popup_open, examine_open, tutorial_open, radial_dismissed_by_movie) = (
        false,
        paragon_core::gui::full_screen::Screen::None,
        false,
        false,
        false,
        false,
    );

    // Close the radial wheel automatically if we leave Explore/Combat, leave Gamepad mode,
    // open a full-screen panel/tutorial (e.g. selecting Inventory from the radial wheel), or the movie dismissed itself.
    if state.radial_open
        && (!in_explore || !state.is_gamepad() || screen_blocks_world || tutorial_open || radial_dismissed_by_movie)
    {
        state.radial_open = false;
        #[cfg(feature = "gui")]
        if let Some(tree) = tree.as_deref() {
            tree.lock().controller.radial_open = false;
        }
        state.require_left_stick_neutral = true;
        if radial_dismissed_by_movie && !radial_toggle && state.left_trigger_held {
            state.require_lt_release_for_radial = true;
        }
        if state.radial_paused_world {
            state.radial_paused_world = false;
            commands.queue(move |world: &mut World| {
                if !crate::scripting::rules::has_rules(world) {
                    return;
                }
                let rules = crate::scripting::rules::rules_mut(world);
                match rules.game_mode_controller().mode() {
                    // Matches `DAOrigins.exe` `0x006930BE`: unpause only in Explore/Combat, and clear `was_paused`
                    // for pause-saving modal modes / dialogue so leaving them resumes play instead of sticking paused.
                    GameMode::Explore | GameMode::Combat => {
                        rules.set_paused(false, false);
                    }
                    GameMode::Gui => rules.interface_mut().gui_was_paused = false,
                    GameMode::CharGen => rules.interface_mut().chargen.was_paused = false,
                    GameMode::PartyPicker => rules.interface_mut().picker_was_paused = false,
                    GameMode::Dialog => rules.mode_states_mut().clear_dialog_was_paused(),
                    _ => {}
                }
            });
        }
    }

    if !state.is_gamepad() {
        return;
    }

    // Allow Back/Start to close the Book menu / Map / MainMenu cleanly, and LT/RT to cycle console Book tabs
    // (`Journal <-> Map <-> Inventory <-> CharacterRecord <-> Skills <-> SpellsTalents`) whenever no popup or
    // examine overlay is on top and the active movie's input contexts allow cycling.
    if screen_blocks_world {
        use paragon_core::gui::full_screen::{CONSOLE_CYCLE, Screen};
        state.world_action_grace = WORLD_ACTION_TRANSITION_GRACE_SECONDS;
        if popup_open || examine_open {
            return;
        }
        #[cfg(feature = "gui")]
        let triggers_disabled = matches!(top_full_screen, Screen::Skills | Screen::SpellsTalents)
            && tree.as_deref().is_some_and(|t| {
                t.lock()
                    .get("GUIBookback.DisableTriggers")
                    .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            });
        #[cfg(not(feature = "gui"))]
        let triggers_disabled = false;
        let in_console_book = console_ui_active && CONSOLE_CYCLE.contains(&top_full_screen) && !triggers_disabled;
        let can_cycle_left = in_console_book
            && input_state
                .as_deref()
                .is_none_or(|i| i.modes.allows_text("CycleFullScreenGUILeftMessage"));
        let can_cycle_right = in_console_book
            && input_state
                .as_deref()
                .is_none_or(|i| i.modes.allows_text("CycleFullScreenGUIRightMessage"));
        for event in &state.movie_events {
            if event.event_type != paragon_core::gui::controller::event_type::PRESSED {
                continue;
            }
            match (event.button, top_full_screen) {
                (button_id::BACK, top)
                    if console_ui_active
                        && (CONSOLE_CYCLE.contains(&top) || top == Screen::WorldMap)
                        && !(triggers_disabled && top == Screen::SpellsTalents) =>
                {
                    key_messages.write(KeyMessage::Other("HideFullScreenGUIMessage"));
                }
                (button_id::BACK, Screen::Map) => {
                    key_messages.write(KeyMessage::ToggleScreen("Map"));
                }
                (button_id::LEFT_TRIGGER, _) if can_cycle_left => {
                    key_messages.write(KeyMessage::CycleScreen(false));
                }
                (button_id::RIGHT_TRIGGER, _) if can_cycle_right => {
                    key_messages.write(KeyMessage::CycleScreen(true));
                }
                (button_id::START, Screen::MainMenu) => {
                    key_messages.write(KeyMessage::ToggleScreen("MainMenu"));
                }
                _ => {}
            }
        }
        return;
    }

    // Console `gp_popuplayer.gfx`'s `PopupLayer.DoAction` only dispatches `BottomAction` to dialog boxes
    // (`ms_mcPopup`); tutorial boxes (`Tutorial_mc`) rely on the `TutorialActive` context / host consuming the
    // head tutorial entry on A / Cross (`PopupLayer.ConsumeTutorial` -> `Tutorials.ConsumeTutorial 0`).
    if tutorial_open {
        state.world_action_grace = WORLD_ACTION_TRANSITION_GRACE_SECONDS;
        for event in &state.movie_events {
            if event.event_type == paragon_core::gui::controller::event_type::PRESSED
                && event.button == button_id::BOTTOM_ACTION
            {
                commands.queue(|world: &mut World| {
                    if crate::scripting::rules::has_rules(world) {
                        crate::scripting::rules::rules_mut(world)
                            .consume_tutorial(paragon_core::gui::tutorials::Consume::Head);
                    }
                });
            }
        }
        return;
    }

    // In dialogue, cutscenes, and full-screen movies, face buttons / Start skip cleanly.
    if matches!(
        current_mode,
        Some(GameMode::Dialog | GameMode::Cutscene | GameMode::Movie)
    ) {
        state.world_action_grace = WORLD_ACTION_TRANSITION_GRACE_SECONDS;
        for event in &state.movie_events {
            if event.event_type != paragon_core::gui::controller::event_type::PRESSED {
                continue;
            }
            match (current_mode, event.button) {
                (Some(GameMode::Dialog), button_id::RIGHT_ACTION | button_id::LEFT_ACTION) => {
                    key_messages.write(KeyMessage::SkipDialog);
                }
                (Some(GameMode::Cutscene), button_id::RIGHT_ACTION | button_id::LEFT_ACTION) => {
                    key_messages.write(KeyMessage::SkipCutscene);
                }
                (
                    Some(GameMode::Movie),
                    button_id::RIGHT_ACTION | button_id::LEFT_ACTION | button_id::BOTTOM_ACTION | button_id::START,
                ) => {
                    key_messages.write(KeyMessage::SkipMovie);
                }
                _ => {}
            }
        }
        return;
    }

    if !in_explore {
        state.world_action_grace = WORLD_ACTION_TRANSITION_GRACE_SECONDS;
        return;
    }

    // Tick down the post-transition quickslot grace once back in Explore/Combat.
    let suppress_quickslots = state.world_action_grace > 0.0;
    state.world_action_grace = (state.world_action_grace - dt).max(0.0);

    // 1. Radial Quickbar open/close via Left Trigger (hold by default, or toggle when `RadialToggle` is on).
    if console_ui_active {
        let want_radial = if radial_toggle {
            if state.left_trigger_just_pressed {
                !state.radial_open
            } else {
                state.radial_open
            }
        } else {
            state.left_trigger_held && !state.require_lt_release_for_radial
        };
        if want_radial != state.radial_open {
            state.radial_open = want_radial;
            #[cfg(feature = "gui")]
            if let Some(tree) = tree.as_deref() {
                tree.lock().controller.radial_open = want_radial;
            }
            if !want_radial {
                state.require_left_stick_neutral = true;
            }
            if let Some(clock) = clock.as_deref() {
                if want_radial {
                    if !clock.paused() {
                        request_pause(&mut commands, true);
                        state.radial_paused_world = true;
                    }
                } else if state.radial_paused_world {
                    request_pause(&mut commands, false);
                    state.radial_paused_world = false;
                }
            }
        }
    }

    // Sync Battle Menu page shift with Right Trigger hold in Explore/Combat (including while the radial
    // wheel is open so assigning an ability from the radial menu can flip the centered Battle Menu
    // between slot trios 1..3 and 4..6), and invoke `BattleMenu.TogglePage(1|2)` so `battlemenu.gfx`
    // animates cleanly between pages.
    #[cfg(feature = "gui")]
    if let Some(tree) = tree.as_deref()
        && console_ui_active
    {
        let desired_page = i32::from(state.right_trigger_held);
        let mut t = tree.lock();
        if t.controller.radial_page != desired_page {
            t.controller.radial_page = desired_page;
            let page_arg = if desired_page != 0 { "2" } else { "1" };
            t.invokes.push(paragon_core::gui::tree::Invoke {
                movie: "battlemenu".into(),
                object: "BattleMenu".into(),
                method: "TogglePage".into(),
                argument: Some(page_arg.into()),
            });
        }
    }

    // While the radial wheel is open, all buttons belong to `radialquickbar.gfx`.
    if state.radial_open {
        state.world_action_grace = WORLD_ACTION_TRANSITION_GRACE_SECONDS;
        return;
    }

    let aimed_ability = input_state.as_deref().and_then(|i| i.aim.aim().map(|a| a.ability));
    let aiming = aimed_ability.is_some();
    let fallback_page = usize::from(state.right_trigger_held);
    let battle_slot_for = |button_idx: usize| -> usize {
        #[cfg(feature = "gui")]
        if let Some(tree) = tree.as_deref() {
            return tree.lock().controller.quickslot_for_button(button_idx);
        }
        fallback_page * 3 + button_idx
    };
    let slot_matches_aim = |button_idx: usize| -> bool {
        let Some(target_ability) = aimed_ability.filter(|&a| a != 0) else {
            return false;
        };
        #[cfg(feature = "gui")]
        if let Some(tree) = tree.as_deref() {
            let guard = tree.lock();
            let idx = guard.controller.quickslot_for_button(button_idx);
            return guard.slots.get(idx).is_some_and(|s| s.ability == target_ability);
        }
        let _ = (button_idx, target_ability);
        false
    };

    #[cfg(feature = "gui")]
    let alerts_take_back = bridge
        .as_deref()
        .is_some_and(|bridge| bridge.has_listener("notifications"))
        && tree.as_deref().is_some_and(|t| t.lock().screen_open("notifications"));
    #[cfg(not(feature = "gui"))]
    let alerts_take_back = false;

    for event in state.movie_events.clone() {
        if event.event_type != paragon_core::gui::controller::event_type::PRESSED {
            continue;
        }
        match event.button {
            button_id::START => {
                key_messages.write(KeyMessage::ToggleScreen("MainMenu"));
            }
            // The console's notifications.gfx takes Back itself: it opens what the first alert is about, or the map.
            button_id::BACK => {
                if !alerts_take_back {
                    key_messages.write(KeyMessage::ToggleScreen("Map"));
                }
            }
            button_id::LEFT_SHOULDER => {
                key_messages.write(KeyMessage::SelectAdjacentCharacter(false));
            }
            button_id::RIGHT_SHOULDER => {
                key_messages.write(KeyMessage::SelectAdjacentCharacter(true));
            }
            // D-Pad Left / Right: cycle through all interactable targets in view sorted left-to-right by screen X.
            button_id::DPAD_LEFT => {
                state.manual_target_timer = 4.0;
                key_messages.write(KeyMessage::Other("SelectPreviousHostileTargetMessage"));
            }
            button_id::DPAD_RIGHT => {
                state.manual_target_timer = 4.0;
                key_messages.write(KeyMessage::Other("SelectNextHostileTargetMessage"));
            }
            // D-Pad Up: toggle tactical pause (Spacebar equivalent).
            button_id::DPAD_UP => {
                key_messages.write(KeyMessage::UserTogglePause);
            }
            // D-Pad Down: toggle between overhead tactical camera and close over-the-shoulder view.
            button_id::DPAD_DOWN => {
                camera_targets.write(CameraTarget::ToggleTactical);
            }
            button_id::LEFT_THUMB => {
                state.glow_toggled = !state.glow_toggled;
                key_messages.write(KeyMessage::ObjectGlow(state.glow_toggled));
            }
            button_id::RIGHT_THUMB => {
                camera_targets.write(CameraTarget::CenterBehind);
            }
            // Targeting mode: A always confirms & casts at the aimed ground/object target (`UnderCursor`);
            // pressing the same Battle Menu button (X or Y) again also confirms & casts; B cancels targeting.
            button_id::BOTTOM_ACTION if aiming => {
                key_messages.write(KeyMessage::PerformAbilityOnTargetUnderCursor);
            }
            button_id::LEFT_ACTION if aiming && (!console_ui_active || slot_matches_aim(0)) => {
                key_messages.write(KeyMessage::PerformAbilityOnTargetUnderCursor);
            }
            button_id::TOP_ACTION if aiming && slot_matches_aim(1) => {
                key_messages.write(KeyMessage::PerformAbilityOnTargetUnderCursor);
            }
            button_id::RIGHT_ACTION if aiming => {
                key_messages.write(KeyMessage::CancelAbilityTargeting);
            }
            // Default interact / attack (A).
            button_id::BOTTOM_ACTION => {
                key_messages.write(KeyMessage::Other("PerformDefaultActionOnTargetMessage"));
            }
            // Battle Menu face-button quickslots (X = 1/4, Y = 2/5, B = 3/6 in 1-based ActivateQuickslot numbering)
            // when console HUD is up; in PC UI fallback, B performs secondary action.
            // Suppressed briefly right after leaving Dialog/Cutscene/Movie/FullScreen/Radial so a trailing B/X/Y
            // press used to exit a menu or skip dialogue does not accidentally fire a combat ability.
            button_id::LEFT_ACTION if console_ui_active && !suppress_quickslots => {
                key_messages.write(KeyMessage::ActivateQuickslot((battle_slot_for(0) + 1) as u8));
            }
            button_id::TOP_ACTION if console_ui_active && !suppress_quickslots => {
                key_messages.write(KeyMessage::ActivateQuickslot((battle_slot_for(1) + 1) as u8));
            }
            button_id::RIGHT_ACTION if console_ui_active && !suppress_quickslots => {
                key_messages.write(KeyMessage::ActivateQuickslot((battle_slot_for(2) + 1) as u8));
            }
            button_id::RIGHT_ACTION if !console_ui_active && !suppress_quickslots => {
                key_messages.write(KeyMessage::Other("PerformSecondaryActionOnTargetMessage"));
            }
            _ => {}
        }
    }

    // Ensure `Mode` matches Explore/Combat only if mode resource is present.
    let _ = GameMode::Explore;
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::window::PrimaryWindow;

    fn test_app(preference: ControllerPreference) -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<Time<Real>>()
            .insert_resource(ControllerConfig {
                preference,
                ..ControllerConfig::default()
            })
            .init_resource::<ControllerState>()
            .init_resource::<GamepadGuiBridge>()
            .add_message::<GamepadModeChanged>()
            .add_systems(PreUpdate, poll_controller);
        app.world_mut().spawn((
            Window {
                focused: true,
                ..default()
            },
            PrimaryWindow,
        ));
        app
    }

    /// Test app already in Gamepad mode for testing controller actions after switching modality.
    fn gamepad_test_app() -> App {
        let mut app = test_app(ControllerPreference::Auto);
        app.world_mut().resource_mut::<ControllerState>().mode = InputDeviceMode::Gamepad;
        app
    }

    #[test]
    fn auto_switches_between_gamepad_and_keyboard_mouse() {
        let mut app = test_app(ControllerPreference::Auto);
        let mut pad = Gamepad::default();
        pad.digital_mut().press(GamepadButton::South);
        let pad_entity = app
            .world_mut()
            .spawn((pad, Name::new("DualSense Wireless Controller")))
            .id();

        app.world_mut().run_schedule(PreUpdate);
        let state = app.world().resource::<ControllerState>();
        assert_eq!(state.mode, InputDeviceMode::Gamepad);
        assert_eq!(state.glyphs, ControllerGlyphs::PlayStation);
        assert!(state.mode_switched_this_frame);
        assert!(
            state.movie_events.is_empty(),
            "first press that switches from Keyboard/Mouse to Gamepad must not execute an action"
        );

        // Releasing the button that triggered the switch must not emit an orphan RELEASED event.
        let mut pad = app.world_mut().get_mut::<Gamepad>(pad_entity).unwrap();
        pad.digital_mut().clear();
        pad.digital_mut().release(GamepadButton::South);
        app.world_mut().run_schedule(PreUpdate);
        let state = app.world().resource::<ControllerState>();
        assert!(!state.mode_switched_this_frame);
        assert!(
            state.movie_events.is_empty(),
            "release of mode-switching button must also be suppressed"
        );

        // A subsequent press while already in Gamepad mode fires normally.
        let mut pad = app.world_mut().get_mut::<Gamepad>(pad_entity).unwrap();
        pad.digital_mut().clear();
        pad.digital_mut().press(GamepadButton::East);
        app.world_mut().run_schedule(PreUpdate);
        let state = app.world().resource::<ControllerState>();
        assert_eq!(
            state.movie_events,
            [GamepadMovieEvent::pressed(button_id::RIGHT_ACTION)]
        );

        // Clear gamepad press, then press a keyboard key -> switches back to KeyboardMouse with mode_switched_this_frame.
        let mut pad = app.world_mut().get_mut::<Gamepad>(pad_entity).unwrap();
        pad.digital_mut().clear();
        pad.digital_mut().release(GamepadButton::East);
        app.world_mut().run_schedule(PreUpdate);
        app.world_mut()
            .get_mut::<Gamepad>(pad_entity)
            .unwrap()
            .digital_mut()
            .clear();

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        app.world_mut().run_schedule(PreUpdate);
        let state = app.world().resource::<ControllerState>();
        assert_eq!(state.mode, InputDeviceMode::KeyboardMouse);
        assert!(state.mode_switched_this_frame);
    }

    #[test]
    fn disabled_preference_never_enters_gamepad_mode() {
        let mut app = test_app(ControllerPreference::Disabled);
        let mut pad = Gamepad::default();
        pad.digital_mut().press(GamepadButton::Start);
        app.world_mut().spawn(pad);

        app.world_mut().run_schedule(PreUpdate);
        let state = app.world().resource::<ControllerState>();
        assert_eq!(state.mode, InputDeviceMode::KeyboardMouse);
        assert!(state.movie_events.is_empty());
    }

    #[test]
    fn detect_glyphs_recognizes_playstation_and_xbox_names() {
        assert_eq!(
            detect_glyphs_from_name(Some("Sony DualSense Wireless Controller")),
            ControllerGlyphs::PlayStation
        );
        assert_eq!(
            detect_glyphs_from_name(Some("Xbox Series X Controller")),
            ControllerGlyphs::Xbox
        );
        assert_eq!(detect_glyphs_from_name(None), ControllerGlyphs::Xbox);
    }

    #[test]
    fn explore_gamepad_controls_drive_radial_pause_and_battle_menu_quickslots() {
        let mut app = gamepad_test_app();
        let mut w = paragon_core::world::World::default();
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        crate::scripting::rules::rules_into(app.world_mut(), w);
        app.add_message::<KeyMessage>()
            .add_message::<CameraTarget>()
            .add_systems(Update, dispatch_world_actions);
        #[cfg(feature = "gui")]
        {
            let tree = crate::ui::gui::SharedTree::default();
            tree.lock().controller.console_movies_available = true;
            tree.lock().controller.active = true;
            app.insert_resource(tree);
        }

        // Spawn gamepad and press West (X) + North (Y) + LB/RB + Start.
        let mut pad = Gamepad::default();
        pad.digital_mut().press(GamepadButton::West);
        pad.digital_mut().press(GamepadButton::North);
        pad.digital_mut().press(GamepadButton::LeftTrigger);
        pad.digital_mut().press(GamepadButton::RightTrigger);
        pad.digital_mut().press(GamepadButton::DPadLeft);
        pad.digital_mut().press(GamepadButton::Start);
        let pad_id = app.world_mut().spawn(pad).id();
        app.update();
        let msgs: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert!(msgs.contains(&KeyMessage::ToggleScreen("MainMenu")));
        assert!(msgs.contains(&KeyMessage::SelectAdjacentCharacter(false)));
        assert!(msgs.contains(&KeyMessage::SelectAdjacentCharacter(true)));
        assert!(msgs.contains(&KeyMessage::Other("SelectPreviousHostileTargetMessage")));
        #[cfg(feature = "gui")]
        {
            assert!(msgs.contains(&KeyMessage::ActivateQuickslot(1)));
            assert!(msgs.contains(&KeyMessage::ActivateQuickslot(2)));
        }

        // Pull LeftTrigger2 -> opens radial quickbar and pauses the world clock.
        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.digital_mut().clear();
            pad.digital_mut().release(GamepadButton::West);
            pad.digital_mut().release(GamepadButton::North);
            pad.digital_mut().release(GamepadButton::LeftTrigger);
            pad.digital_mut().release(GamepadButton::RightTrigger);
            pad.digital_mut().release(GamepadButton::DPadLeft);
            pad.digital_mut().release(GamepadButton::Start);
            pad.analog_mut().set(GamepadButton::LeftTrigger2, 0.9);
        }
        app.update();
        #[cfg(feature = "gui")]
        {
            assert!(app.world().resource::<ControllerState>().radial_open);
            assert!(
                app.world()
                    .resource::<crate::ui::gui::SharedTree>()
                    .lock()
                    .controller
                    .radial_open
            );
            assert!(
                app.world()
                    .resource::<paragon_core::world::state::timer::WorldClock>()
                    .paused()
            );
        }

        // Release LeftTrigger2 -> closes radial quickbar and resumes the world clock.
        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.digital_mut().clear();
            pad.analog_mut().set(GamepadButton::LeftTrigger2, 0.0);
        }
        app.update();
        #[cfg(feature = "gui")]
        {
            assert!(!app.world().resource::<ControllerState>().radial_open);
            assert!(
                !app.world()
                    .resource::<crate::ui::gui::SharedTree>()
                    .lock()
                    .controller
                    .radial_open
            );
            assert!(
                !app.world()
                    .resource::<paragon_core::world::state::timer::WorldClock>()
                    .paused()
            );
        }
    }

    #[test]
    fn gamepad_b_and_x_skip_dialogue_and_b_skips_cutscene() {
        let mut app = gamepad_test_app();
        let mut w = paragon_core::world::World::default();
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Dialog);
        crate::scripting::rules::rules_into(app.world_mut(), w);
        app.add_message::<KeyMessage>()
            .add_message::<CameraTarget>()
            .add_systems(Update, dispatch_world_actions);

        let pad_id = app.world_mut().spawn(Gamepad::default()).id();
        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.digital_mut().press(GamepadButton::East);
        }
        app.update();
        let msgs: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert_eq!(msgs, vec![KeyMessage::SkipDialog]);

        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.digital_mut().clear();
            pad.digital_mut().release(GamepadButton::East);
            pad.digital_mut().press(GamepadButton::West);
        }
        app.update();
        let msgs: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert_eq!(msgs, vec![KeyMessage::SkipDialog]);

        {
            let mut w = paragon_core::world::World::default();
            w.game_mode_controller_mut().set_mode_for_test(GameMode::Cutscene);
            crate::scripting::rules::rules_into(app.world_mut(), w);
        }
        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.digital_mut().clear();
            pad.digital_mut().release(GamepadButton::West);
            pad.digital_mut().press(GamepadButton::East);
        }
        app.update();
        let msgs: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert_eq!(msgs, vec![KeyMessage::SkipCutscene]);
    }

    #[cfg(feature = "gui")]
    #[test]
    fn gamepad_back_opens_and_closes_book_and_triggers_cycle_tabs() {
        use paragon_core::gui::full_screen::Screen;

        let mut app = gamepad_test_app();
        let mut w = paragon_core::world::World::default();
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        crate::scripting::rules::rules_into(app.world_mut(), w);
        let tree = crate::ui::gui::SharedTree::default();
        {
            let mut t = tree.lock();
            t.controller.console_movies_available = true;
            t.controller.active = true;
            t.front_end = 2;
            t.game_mode = GameMode::Explore;
        }
        app.insert_resource(tree.clone())
            .add_message::<KeyMessage>()
            .add_message::<CameraTarget>()
            .add_systems(Update, dispatch_world_actions);

        let pad_id = app.world_mut().spawn(Gamepad::default()).id();

        // Back (View) in Explore is the console notifications' own once their movie listens.
        app.init_resource::<GamepadGuiBridge>();
        app.world()
            .resource::<GamepadGuiBridge>()
            .enable_events("notifications");
        app.world_mut()
            .get_mut::<Gamepad>(pad_id)
            .unwrap()
            .digital_mut()
            .press(GamepadButton::Select);
        app.update();
        let msgs: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert_eq!(msgs, vec![]);
        app.world()
            .resource::<GamepadGuiBridge>()
            .disable_events("notifications");
        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.digital_mut().clear();
            pad.digital_mut().release(GamepadButton::Select);
        }
        app.update();

        // With no such movie Back opens the map.
        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.digital_mut().press(GamepadButton::Select);
        }
        app.update();
        let msgs: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert_eq!(msgs, vec![KeyMessage::ToggleScreen("Map")]);

        // With Inventory open in console Book mode (`GameModeGUI`), RT cycles right, LT cycles left,
        // and Back closes the book.
        tree.lock().full_screens.show_only(Screen::Inventory);
        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Gui);
        app.world_mut()
            .resource_mut::<paragon_core::input::InputState>()
            .modes
            .activate(
                paragon_core::input::modes::Slot::GameMode,
                paragon_core::input::tables::Group::GameModeGUI,
            );
        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.digital_mut().clear();
            pad.digital_mut().release(GamepadButton::Select);
            pad.analog_mut().set(GamepadButton::RightTrigger2, 0.9);
        }
        app.update();
        let msgs: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert_eq!(msgs, vec![KeyMessage::CycleScreen(true)]);

        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.analog_mut().set(GamepadButton::RightTrigger2, 0.0);
            pad.analog_mut().set(GamepadButton::LeftTrigger2, 0.9);
        }
        app.update();
        let msgs: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert_eq!(msgs, vec![KeyMessage::CycleScreen(false)]);

        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.analog_mut().set(GamepadButton::LeftTrigger2, 0.0);
            pad.digital_mut().press(GamepadButton::Select);
        }
        app.update();
        let msgs: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert_eq!(msgs, vec![KeyMessage::Other("HideFullScreenGUIMessage")]);
    }

    /// A pad gilrs only has the default mapping for reports its triggers as the `LeftZ` / `RightZ`
    /// axes instead of the `LeftTrigger2` / `RightTrigger2` buttons; a pull on either must still
    /// cycle the console Book tabs.
    #[cfg(feature = "gui")]
    #[test]
    fn gamepad_trigger_axes_cycle_the_book_tabs() {
        use paragon_core::gui::full_screen::Screen;

        let mut app = gamepad_test_app();
        let mut w = paragon_core::world::World::default();
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        crate::scripting::rules::rules_into(app.world_mut(), w);
        let tree = crate::ui::gui::SharedTree::default();
        {
            let mut t = tree.lock();
            t.controller.console_movies_available = true;
            t.controller.active = true;
        }
        app.insert_resource(tree.clone())
            .add_message::<KeyMessage>()
            .add_message::<CameraTarget>()
            .add_systems(Update, dispatch_world_actions);

        let pad_id = app.world_mut().spawn(Gamepad::default()).id();
        tree.lock().full_screens.show_only(Screen::Inventory);
        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Gui);
        app.world_mut()
            .resource_mut::<paragon_core::input::InputState>()
            .modes
            .activate(
                paragon_core::input::modes::Slot::GameMode,
                paragon_core::input::tables::Group::GameModeGUI,
            );

        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.analog_mut().set(GamepadAxis::RightZ, 0.9);
        }
        app.update();
        let msgs: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert_eq!(msgs, vec![KeyMessage::CycleScreen(true)]);

        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.analog_mut().set(GamepadAxis::RightZ, 0.0);
            pad.analog_mut().set(GamepadAxis::LeftZ, 0.9);
        }
        app.update();
        let msgs: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert_eq!(msgs, vec![KeyMessage::CycleScreen(false)]);
    }

    /// On Linux evdev, gilrs's `axis_value` normalizes `ABS_Z` / `ABS_RZ` (`0..=255`) to
    /// `[-0.9921875, +1.0]` (`0.0` at 50% pull). Once observed resting negative, `LeftZ`/`RightZ`
    /// must remap to `[0.0, 1.0]` so rest reads `0.0` without switching modes and actuation fires
    /// at 50% pull (`0.0`) rather than requiring 75% pull (`+0.5`).
    #[cfg(feature = "gui")]
    #[test]
    fn gamepad_bipolar_trigger_axes_rest_at_zero_and_actuate_at_half_pull() {
        use paragon_core::gui::full_screen::Screen;

        let mut app = gamepad_test_app();
        app.world_mut().resource_mut::<ControllerState>().mode = InputDeviceMode::KeyboardMouse;
        let mut w = paragon_core::world::World::default();
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        crate::scripting::rules::rules_into(app.world_mut(), w);
        let tree = crate::ui::gui::SharedTree::default();
        {
            let mut t = tree.lock();
            t.controller.console_movies_available = true;
            t.controller.active = true;
        }
        app.insert_resource(tree.clone())
            .add_message::<KeyMessage>()
            .add_message::<CameraTarget>()
            .add_systems(Update, dispatch_world_actions);

        let pad_id = app.world_mut().spawn(Gamepad::default()).id();
        tree.lock().full_screens.show_only(Screen::Inventory);
        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Gui);
        app.world_mut()
            .resource_mut::<paragon_core::input::InputState>()
            .modes
            .activate(
                paragon_core::input::modes::Slot::GameMode,
                paragon_core::input::tables::Group::GameModeGUI,
            );

        // Resting evdev 0/255 (-0.9921875): must map to exact 0.0 and stay in KeyboardMouse mode.
        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.analog_mut().set(GamepadAxis::LeftZ, -0.992_187_5);
            pad.analog_mut().set(GamepadAxis::RightZ, -0.992_187_5);
        }
        app.update();
        let ctrl = app.world().resource::<ControllerState>();
        assert_eq!(ctrl.mode, InputDeviceMode::KeyboardMouse);
        assert_eq!(ctrl.analog.left_trigger, 0.0);
        assert_eq!(ctrl.analog.right_trigger, 0.0);

        // Switch into Gamepad mode cleanly so subsequent trigger pulls dispatch Book actions.
        app.world_mut().resource_mut::<ControllerState>().mode = InputDeviceMode::Gamepad;

        // 25% physical pull (-0.5): maps to 0.25, below 0.50 threshold.
        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.analog_mut().set(GamepadAxis::RightZ, -0.5);
        }
        app.update();
        assert!((app.world().resource::<ControllerState>().analog.right_trigger - 0.25).abs() < 1e-5);
        let msgs: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert!(msgs.is_empty());

        // 50% physical pull (0.0): maps to 0.50, crosses threshold and cycles Book right.
        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.analog_mut().set(GamepadAxis::RightZ, 0.0);
        }
        app.update();
        assert!((app.world().resource::<ControllerState>().analog.right_trigger - 0.50).abs() < 1e-5);
        let msgs: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert_eq!(msgs, vec![KeyMessage::CycleScreen(true)]);

        // Release RT back to rest (-0.9921875) and pull LT to 50% (0.0): cycles Book left.
        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.analog_mut().set(GamepadAxis::RightZ, -0.992_187_5);
            pad.analog_mut().set(GamepadAxis::LeftZ, 0.0);
        }
        app.update();
        let ctrl = app.world().resource::<ControllerState>();
        assert_eq!(ctrl.analog.right_trigger, 0.0);
        assert!((ctrl.analog.left_trigger - 0.50).abs() < 1e-5);
        let msgs: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert_eq!(msgs, vec![KeyMessage::CycleScreen(false)]);
    }

    #[test]
    fn gamepad_right_thumb_emits_smooth_camera_center_behind() {
        let mut app = gamepad_test_app();
        let mut w = paragon_core::world::World::default();
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        crate::scripting::rules::rules_into(app.world_mut(), w);
        app.add_message::<KeyMessage>()
            .add_message::<CameraTarget>()
            .add_systems(Update, dispatch_world_actions);

        let pad_id = app.world_mut().spawn(Gamepad::default()).id();
        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.digital_mut().press(GamepadButton::RightThumb);
        }
        app.update();
        let targets: Vec<CameraTarget> = app
            .world_mut()
            .resource_mut::<Messages<CameraTarget>>()
            .drain()
            .collect();
        assert_eq!(targets, vec![CameraTarget::CenterBehind]);

        // D-Pad Left / Right cycle targets in view, D-Pad Up toggles pause (Spacebar), D-Pad Down toggles
        // tactical / over-the-shoulder camera, and A performs the default action.
        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.digital_mut().clear();
            pad.digital_mut().release(GamepadButton::RightThumb);
            pad.digital_mut().press(GamepadButton::DPadLeft);
        }
        app.update();
        let msgs: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert_eq!(msgs, vec![KeyMessage::Other("SelectPreviousHostileTargetMessage")]);

        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.digital_mut().clear();
            pad.digital_mut().release(GamepadButton::DPadLeft);
            pad.digital_mut().press(GamepadButton::DPadRight);
        }
        app.update();
        let msgs: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert_eq!(msgs, vec![KeyMessage::Other("SelectNextHostileTargetMessage")]);

        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.digital_mut().clear();
            pad.digital_mut().release(GamepadButton::DPadRight);
            pad.digital_mut().press(GamepadButton::DPadUp);
        }
        app.update();
        let msgs: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert_eq!(msgs, vec![KeyMessage::UserTogglePause]);

        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.digital_mut().clear();
            pad.digital_mut().release(GamepadButton::DPadUp);
            pad.digital_mut().press(GamepadButton::DPadDown);
        }
        app.update();
        let targets: Vec<CameraTarget> = app
            .world_mut()
            .resource_mut::<Messages<CameraTarget>>()
            .drain()
            .collect();
        assert_eq!(targets, vec![CameraTarget::ToggleTactical]);

        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.digital_mut().clear();
            pad.digital_mut().release(GamepadButton::DPadDown);
            pad.digital_mut().press(GamepadButton::South);
        }
        app.update();
        let msgs: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert_eq!(msgs, vec![KeyMessage::Other("PerformDefaultActionOnTargetMessage")]);

        // `ForwardGamepadInput` is a single per-dispatch boolean flag (naturally idempotent when a movie's
        // `SelectNextNode` and `DoAction_Private` both call it on the same directional event).
        let bridge = GamepadGuiBridge::default();
        bridge.request_forward();
        bridge.request_forward();
        assert!(bridge.take_forward());
        assert!(!bridge.take_forward());
    }

    #[test]
    fn controller_mode_hides_mouse_pointer_and_restores_on_mouse_or_unfocus() {
        let mut app = test_app(ControllerPreference::Auto);
        app.add_systems(PostUpdate, sync_controller_cursor_visibility);
        let window_entity = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        app.world_mut()
            .entity_mut(window_entity)
            .insert(bevy::window::CursorOptions::default());

        let pad_id = app.world_mut().spawn(Gamepad::default()).id();
        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.digital_mut().press(GamepadButton::South);
        }
        app.update();
        assert!(app.world().resource::<ControllerState>().is_gamepad());
        assert!(
            !app.world()
                .get::<bevy::window::CursorOptions>(window_entity)
                .unwrap()
                .visible
        );

        // Unfocusing the window restores the OS cursor even while in Gamepad mode.
        app.world_mut().get_mut::<Window>(window_entity).unwrap().focused = false;
        app.update();
        assert!(
            app.world()
                .get::<bevy::window::CursorOptions>(window_entity)
                .unwrap()
                .visible
        );

        // Refocusing hides it again while still in Gamepad mode.
        app.world_mut().get_mut::<Window>(window_entity).unwrap().focused = true;
        app.update();
        assert!(
            !app.world()
                .get::<bevy::window::CursorOptions>(window_entity)
                .unwrap()
                .visible
        );

        // Moving the mouse on an idle gamepad frame switches back to KeyboardMouse and restores the cursor.
        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.digital_mut().release(GamepadButton::South);
            pad.digital_mut().clear();
        }
        app.world_mut().resource_mut::<AccumulatedMouseMotion>().delta = Vec2::new(12.0, 0.0);
        app.update();
        assert!(!app.world().resource::<ControllerState>().is_gamepad());
        assert!(
            app.world()
                .get::<bevy::window::CursorOptions>(window_entity)
                .unwrap()
                .visible
        );
    }

    #[cfg(feature = "gui")]
    #[test]
    fn opening_inventory_from_radial_wheel_keeps_world_paused_and_clears_gui_was_paused() {
        use paragon_core::gui::full_screen::Screen;

        let mut app = gamepad_test_app();
        let mut w = paragon_core::world::World::default();
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        crate::scripting::rules::rules_into(app.world_mut(), w);
        let tree = crate::ui::gui::SharedTree::default();
        {
            let mut t = tree.lock();
            t.controller.console_movies_available = true;
            t.controller.active = true;
        }
        app.insert_resource(tree.clone())
            .add_message::<KeyMessage>()
            .add_message::<CameraTarget>()
            .add_systems(Update, dispatch_world_actions);

        let pad_id = app.world_mut().spawn(Gamepad::default()).id();
        // Pull LeftTrigger2 -> opens radial wheel and pauses world.
        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.analog_mut().set(GamepadButton::LeftTrigger2, 0.9);
        }
        app.update();
        assert!(app.world().resource::<ControllerState>().radial_open);
        assert!(app.world().resource::<ControllerState>().radial_paused_world);
        assert!(
            app.world()
                .resource::<paragon_core::world::state::timer::WorldClock>()
                .paused()
        );

        // Selecting Inventory from the radial wheel enters `GameMode::Gui` (which records `gui_was_paused = true`
        // because the radial wheel had paused the world).
        tree.lock().full_screens.show_only(Screen::Inventory);
        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Gui);
        app.world_mut()
            .resource_mut::<paragon_core::gui::Interface>()
            .gui_was_paused = true;
        app.update();

        assert!(!app.world().resource::<ControllerState>().radial_open);
        assert!(!app.world().resource::<ControllerState>().radial_paused_world);
        assert!(
            app.world()
                .resource::<paragon_core::world::state::timer::WorldClock>()
                .paused(),
            "world must remain fully paused while Inventory opened from radial wheel is active"
        );
        assert!(
            !app.world().resource::<paragon_core::gui::Interface>().gui_was_paused,
            "gui_was_paused must be cleared so closing Inventory resumes play"
        );
    }

    #[test]
    fn gamepad_cursor_stays_hidden_while_aiming_ability() {
        let mut app = App::new();
        app.insert_resource(ControllerState {
            mode: InputDeviceMode::Gamepad,
            ..ControllerState::default()
        })
        .init_resource::<paragon_core::input::InputState>()
        .add_systems(PostUpdate, sync_controller_cursor_visibility);
        let win = app
            .world_mut()
            .spawn((
                Window {
                    focused: true,
                    ..default()
                },
                bevy::window::CursorOptions::default(),
                PrimaryWindow,
            ))
            .id();

        app.update();
        assert!(
            !app.world().get::<bevy::window::CursorOptions>(win).unwrap().visible,
            "normal Gamepad mode hides OS cursor"
        );

        app.world_mut()
            .resource_mut::<paragon_core::input::InputState>()
            .aim
            .begin_script_targeting(paragon_core::gui::explore_targeting::ScriptTarget {
                target_type: 1,
                event: 1,
                caller: 1,
                receiver: 1,
                text: String::new(),
                size: 0.0,
            });
        app.update();
        assert!(
            !app.world().get::<bevy::window::CursorOptions>(win).unwrap().visible,
            "mouse cursor stays hidden during AoE/script targeting while Gamepad mode is active"
        );
    }

    #[test]
    fn gamepad_aoe_targeting_confirms_on_a_or_repressing_spell_and_cancels_on_b() {
        let mut app = gamepad_test_app();
        let mut w = paragon_core::world::World::default();
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        crate::scripting::rules::rules_into(app.world_mut(), w);
        app.add_message::<KeyMessage>()
            .add_message::<CameraTarget>()
            .add_systems(Update, dispatch_world_actions);
        #[cfg(feature = "gui")]
        {
            let tree = crate::ui::gui::SharedTree::default();
            {
                let mut guard = tree.lock();
                guard.controller.console_movies_available = true;
                guard.controller.active = true;
                guard.slots.push(paragon_core::gui::views::Slot {
                    ability: 10002,
                    ..Default::default()
                });
                guard.slots.push(paragon_core::gui::views::Slot {
                    ability: 10003,
                    ..Default::default()
                });
            }
            app.insert_resource(tree);
        }
        {
            let mut iface = app.world_mut().resource_mut::<paragon_core::gui::Interface>().clone();
            app.world_mut()
                .resource_mut::<paragon_core::input::InputState>()
                .aim
                .begin_targeting(&mut iface, &|_, _, _| None, 10002, 1, u32::MAX, 0x20);
        }

        // Pressing A confirms ground/AoE targeting via PerformAbilityOnTargetUnderCursor.
        let mut pad = Gamepad::default();
        pad.digital_mut().press(GamepadButton::South);
        let pad_id = app.world_mut().spawn(pad).id();
        app.update();
        let msgs: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert_eq!(msgs, [KeyMessage::PerformAbilityOnTargetUnderCursor]);

        // Re-pressing X (mapped to the same aimed ability 10002) also confirms & casts.
        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.digital_mut().clear();
            pad.digital_mut().release(GamepadButton::South);
            pad.digital_mut().press(GamepadButton::West);
        }
        app.update();
        let msgs: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert_eq!(msgs, [KeyMessage::PerformAbilityOnTargetUnderCursor]);

        // Pressing B cancels targeting.
        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.digital_mut().clear();
            pad.digital_mut().release(GamepadButton::West);
            pad.digital_mut().press(GamepadButton::East);
        }
        app.update();
        let msgs: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert_eq!(msgs, [KeyMessage::CancelAbilityTargeting]);
    }

    #[test]
    fn post_transition_grace_suppresses_quickslots_immediately_after_leaving_dialog() {
        let mut app = test_app(ControllerPreference::Auto);
        let mut w = paragon_core::world::World::default();
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Dialog);
        crate::scripting::rules::rules_into(app.world_mut(), w);
        app.add_message::<KeyMessage>()
            .add_message::<CameraTarget>()
            .add_systems(Update, dispatch_world_actions);
        #[cfg(feature = "gui")]
        {
            let tree = crate::ui::gui::SharedTree::default();
            tree.lock().controller.console_movies_available = true;
            tree.lock().controller.active = true;
            app.insert_resource(tree);
        }

        let pad_id = app.world_mut().spawn(Gamepad::default()).id();
        // Press East (B) in Dialog -> sets transition grace and emits SkipDialog.
        app.world_mut()
            .get_mut::<Gamepad>(pad_id)
            .unwrap()
            .digital_mut()
            .press(GamepadButton::East);
        app.update();
        let _ = app
            .world_mut()
            .resource_mut::<Messages<KeyMessage>>()
            .drain()
            .collect::<Vec<_>>();

        // Return to Explore immediately and press East (B) within the grace window -> quickslot suppressed.
        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Explore);
        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.digital_mut().clear();
            pad.digital_mut().release(GamepadButton::East);
        }
        app.update();
        app.world_mut()
            .resource_mut::<Time<Real>>()
            .advance_by(std::time::Duration::from_millis(16));
        app.world_mut()
            .get_mut::<Gamepad>(pad_id)
            .unwrap()
            .digital_mut()
            .press(GamepadButton::East);
        app.update();
        let during_grace: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert!(
            !during_grace
                .iter()
                .any(|m| matches!(m, KeyMessage::ActivateQuickslot(_))),
            "trailing B press right after leaving dialogue must not fire a Battle Menu quickslot: {during_grace:?}"
        );

        // Once the grace period elapses (0.3s), pressing East (B) activates quickslot 3 again.
        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.digital_mut().clear();
            pad.digital_mut().release(GamepadButton::East);
        }
        for _ in 0..4 {
            app.world_mut()
                .resource_mut::<Time<Real>>()
                .advance_by(std::time::Duration::from_millis(80));
            app.update();
        }
        app.world_mut()
            .get_mut::<Gamepad>(pad_id)
            .unwrap()
            .digital_mut()
            .press(GamepadButton::East);
        app.update();
        let after_grace: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        #[cfg(feature = "gui")]
        assert!(
            after_grace.contains(&KeyMessage::ActivateQuickslot(3)),
            "B quickslot must fire normally after grace expires: {after_grace:?}"
        );
    }

    #[cfg(feature = "gui")]
    #[test]
    fn bottom_action_dismisses_active_tutorial_without_triggering_world_interact() {
        let mut app = gamepad_test_app();
        let mut w = paragon_core::world::World::default();
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        w.interface_mut().tutorials.enabled = true;
        w.interface_mut().tutorials.add_tutorial(
            paragon_core::gui::tutorials::Tutorial {
                title: 1,
                text: 2,
                codex: "tut_fatigue".into(),
                allow_pausing: true,
            },
            GameMode::Explore,
        );
        w.set_paused(true, false);
        crate::scripting::rules::rules_into(app.world_mut(), w);
        let tree = crate::ui::gui::SharedTree::default();
        {
            let mut t = tree.lock();
            t.controller.console_movies_available = true;
            t.controller.active = true;
            t.tutorials.enabled = true;
            t.tutorials.entries.push(paragon_core::gui::panels::tutorials::Entry {
                title: "Fatigue".into(),
                text: "Armor increases fatigue.".into(),
                codex: "tut_fatigue".into(),
            });
        }
        app.insert_resource(tree)
            .add_message::<KeyMessage>()
            .add_message::<CameraTarget>()
            .add_systems(Update, dispatch_world_actions);

        let pad_id = app.world_mut().spawn(Gamepad::default()).id();
        app.world_mut()
            .get_mut::<Gamepad>(pad_id)
            .unwrap()
            .digital_mut()
            .press(GamepadButton::South);
        app.update();

        let msgs: Vec<KeyMessage> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert!(
            msgs.is_empty(),
            "pressing A on an active tutorial must not emit world interact/quickslot messages: {msgs:?}"
        );
        let rules = crate::scripting::rules::rules(app.world());
        assert!(
            rules.interface().tutorials.entries.is_empty(),
            "pressing A must consume the active tutorial page"
        );
        assert!(
            !rules.clock().paused(),
            "consuming the final pausing tutorial must unpause the world"
        );
    }

    #[cfg(feature = "gui")]
    #[test]
    fn closing_radial_latches_left_stick_until_neutral() {
        let mut app = gamepad_test_app();
        let mut w = paragon_core::world::World::default();
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        crate::scripting::rules::rules_into(app.world_mut(), w);
        let tree = crate::ui::gui::SharedTree::default();
        {
            let mut t = tree.lock();
            t.controller.console_movies_available = true;
            t.controller.active = true;
        }
        app.insert_resource(tree)
            .add_message::<KeyMessage>()
            .add_message::<CameraTarget>()
            .add_systems(Update, dispatch_world_actions);

        let pad_id = app.world_mut().spawn(Gamepad::default()).id();
        // Hold LT + tilt left stick to select a radial wedge (e.g. War Cry).
        {
            let mut pad = app.world_mut().get_mut::<Gamepad>(pad_id).unwrap();
            pad.analog_mut().set(GamepadButton::LeftTrigger2, 1.0);
            pad.analog_mut().set(GamepadAxis::LeftStickX, 0.9);
        }
        app.update();
        assert!(app.world().resource::<ControllerState>().radial_open);

        // Release LT while left stick is still tilted from picking the wedge: radial closes and latches left stick.
        app.world_mut()
            .get_mut::<Gamepad>(pad_id)
            .unwrap()
            .analog_mut()
            .set(GamepadButton::LeftTrigger2, 0.0);
        app.update();
        {
            let state = app.world().resource::<ControllerState>();
            assert!(!state.radial_open);
            assert!(
                state.require_left_stick_neutral,
                "closing radial must latch left stick until it returns inside deadzone"
            );
        }

        // Next frame with left stick still tilted: latch remains engaged so DirectMove cannot cancel the cast.
        app.update();
        assert!(app.world().resource::<ControllerState>().require_left_stick_neutral);

        // Once left stick returns to center, the latch clears immediately.
        app.world_mut()
            .get_mut::<Gamepad>(pad_id)
            .unwrap()
            .analog_mut()
            .set(GamepadAxis::LeftStickX, 0.0);
        app.update();
        assert!(!app.world().resource::<ControllerState>().require_left_stick_neutral);
    }

    #[cfg(feature = "gui")]
    #[test]
    fn right_trigger_shifts_battle_menu_page_while_radial_is_open() {
        let mut app = gamepad_test_app();
        let mut w = paragon_core::world::World::default();
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        crate::scripting::rules::rules_into(app.world_mut(), w);
        let tree = crate::ui::gui::SharedTree::default();
        {
            let mut t = tree.lock();
            t.controller.console_movies_available = true;
            t.controller.active = true;
        }
        app.insert_resource(tree.clone())
            .add_message::<KeyMessage>()
            .add_message::<CameraTarget>()
            .add_systems(Update, dispatch_world_actions);

        let pad_id = app.world_mut().spawn(Gamepad::default()).id();
        // Hold LT to open the radial wheel (e.g. assigning an ability from the radial menu).
        app.world_mut()
            .get_mut::<Gamepad>(pad_id)
            .unwrap()
            .analog_mut()
            .set(GamepadButton::LeftTrigger2, 1.0);
        app.update();
        assert!(app.world().resource::<ControllerState>().radial_open);
        assert_eq!(tree.lock().controller.radial_page, 0);

        // Hold RT while radial is open: Battle Menu must shift to page 1 (slots 4..6) and invoke TogglePage("2").
        app.world_mut()
            .get_mut::<Gamepad>(pad_id)
            .unwrap()
            .analog_mut()
            .set(GamepadButton::RightTrigger2, 1.0);
        app.update();
        {
            let mut t = tree.lock();
            assert_eq!(t.controller.radial_page, 1);
            assert!(
                t.invokes.iter().any(|inv| inv.movie == "battlemenu"
                    && inv.object == "BattleMenu"
                    && inv.method == "TogglePage"
                    && inv.argument.as_deref() == Some("2")),
                "holding RT in radial assign mode must invoke BattleMenu.TogglePage(2)"
            );
            t.invokes.clear();
        }

        // Release RT while radial is still open: shifts back to page 0 (slots 1..3) and invokes TogglePage("1").
        app.world_mut()
            .get_mut::<Gamepad>(pad_id)
            .unwrap()
            .analog_mut()
            .set(GamepadButton::RightTrigger2, 0.0);
        app.update();
        {
            let t = tree.lock();
            assert_eq!(t.controller.radial_page, 0);
            assert!(
                t.invokes.iter().any(|inv| inv.movie == "battlemenu"
                    && inv.object == "BattleMenu"
                    && inv.method == "TogglePage"
                    && inv.argument.as_deref() == Some("1")),
                "releasing RT in radial assign mode must invoke BattleMenu.TogglePage(1)"
            );
        }
    }

    #[cfg(feature = "gui")]
    #[test]
    fn bookback_disable_triggers_blocks_console_book_tab_cycling() {
        use paragon_core::gui::full_screen::Screen;

        let mut app = test_app(ControllerPreference::Auto);
        let mut w = paragon_core::world::World::default();
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Gui);
        crate::scripting::rules::rules_into(app.world_mut(), w);
        let tree = crate::ui::gui::SharedTree::default();
        {
            let mut t = tree.lock();
            t.controller.console_movies_available = true;
            t.controller.active = true;
            t.full_screens.show_only(Screen::SpellsTalents);
            t.set_attribute("GUIBookback.DisableTriggers", "1");
        }
        app.insert_resource(tree)
            .add_message::<KeyMessage>()
            .add_message::<CameraTarget>()
            .add_systems(Update, dispatch_world_actions);

        let pad_id = app.world_mut().spawn(Gamepad::default()).id();
        app.world_mut()
            .get_mut::<Gamepad>(pad_id)
            .unwrap()
            .analog_mut()
            .set(GamepadButton::RightTrigger2, 1.0);
        app.update();
        let msgs: Vec<_> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert!(
            !msgs.iter().any(|m| matches!(m, KeyMessage::CycleScreen(_))),
            "RT must not cycle Book tabs while GUIBookback.DisableTriggers=1 (e.g. gp_abilities MiniBattleMenu)"
        );

        // Back (Select/View) must also pass through to `gp_abilities.gfx`'s `MiniBattleMenu` instead of closing the
        // whole Book.
        app.world_mut()
            .get_mut::<Gamepad>(pad_id)
            .unwrap()
            .digital_mut()
            .press(GamepadButton::Select);
        app.update();
        let msgs: Vec<_> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
        assert!(
            !msgs.contains(&KeyMessage::Other("HideFullScreenGUIMessage")),
            "Back must not close the Book while GUIBookback.DisableTriggers=1 on SpellsTalents"
        );
    }

    #[cfg(feature = "gui")]
    #[test]
    fn radial_self_dismiss_latches_lt_release_until_trigger_released() {
        let mut app = gamepad_test_app();
        let mut w = paragon_core::world::World::default();
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        crate::scripting::rules::rules_into(app.world_mut(), w);
        let tree = crate::ui::gui::SharedTree::default();
        {
            let mut t = tree.lock();
            t.controller.console_movies_available = true;
            t.controller.active = true;
        }
        app.insert_resource(tree.clone())
            .add_message::<KeyMessage>()
            .add_message::<CameraTarget>()
            .add_systems(Update, dispatch_world_actions);

        // Open radial wheel via Hold-LT.
        let pad_id = app.world_mut().spawn(Gamepad::default()).id();
        app.world_mut()
            .get_mut::<Gamepad>(pad_id)
            .unwrap()
            .analog_mut()
            .set(GamepadButton::LeftTrigger2, 0.9);
        app.update();
        assert!(app.world().resource::<ControllerState>().radial_open);
        assert!(tree.lock().controller.radial_open);

        // Simulate Hold-LT AoE spell selection firing `ToggleRadialTargetingMessage` (which clears
        // `tree.controller.radial_open`). `controller.rs` closes radial and latches LT release so holding LT
        // does not reopen it while level-triggered `sync_radial_quickbar` hides Flash's wheel.
        tree.lock().controller.radial_open = false;

        app.update();
        let state = app.world().resource::<ControllerState>();
        assert!(!state.radial_open);
        assert!(!tree.lock().controller.radial_open);
        assert!(state.require_lt_release_for_radial);
    }

    #[cfg(feature = "gui")]
    #[test]
    fn popup_and_examine_overlays_block_book_back_and_trigger_shortcuts() {
        use paragon_core::gui::full_screen::Screen;

        for is_popup in [true, false] {
            let mut app = test_app(ControllerPreference::Auto);
            let mut w = paragon_core::world::World::default();
            w.game_mode_controller_mut().set_mode_for_test(GameMode::Gui);
            crate::scripting::rules::rules_into(app.world_mut(), w);
            let tree = crate::ui::gui::SharedTree::default();
            {
                let mut t = tree.lock();
                t.controller.console_movies_available = true;
                t.controller.active = true;
                t.full_screens.show_only(Screen::Inventory);
                if is_popup {
                    t.popup = true;
                } else {
                    t.controller.examine.open = true;
                }
            }
            app.insert_resource(tree)
                .add_message::<KeyMessage>()
                .add_message::<CameraTarget>()
                .add_systems(Update, dispatch_world_actions);

            let mut pad = Gamepad::default();
            pad.digital_mut().press(GamepadButton::Select);
            pad.analog_mut().set(GamepadButton::LeftTrigger2, 1.0);
            pad.analog_mut().set(GamepadButton::RightTrigger2, 1.0);
            app.world_mut().spawn(pad);
            app.update();

            let msgs: Vec<_> = app.world_mut().resource_mut::<Messages<KeyMessage>>().drain().collect();
            assert!(
                msgs.is_empty(),
                "overlay (popup={is_popup}) over Inventory must block Back/LT/RT Book shortcuts, got {msgs:?}"
            );
        }
    }

    #[cfg(feature = "gui")]
    #[test]
    fn radial_paused_world_clears_was_paused_for_chargen_picker_and_dialog() {
        struct AcceptDialogHost;
        impl paragon_core::game_modes::game_mode_controller::FrameHost for AcceptDialogHost {
            fn accept_conversation(
                &mut self,
                _world: &mut paragon_core::world::World,
                _request: paragon_core::gui::ConversationRequest,
            ) -> bool {
                true
            }
        }

        for mode in [GameMode::CharGen, GameMode::PartyPicker, GameMode::Dialog] {
            let mut app = test_app(ControllerPreference::Auto);
            let mut w = paragon_core::world::World::default();
            w.game_mode_controller_mut().set_mode_for_test(mode);
            w.set_paused(mode != GameMode::Dialog, false);
            match mode {
                GameMode::CharGen => w.interface_mut().chargen.was_paused = true,
                GameMode::PartyPicker => w.interface_mut().picker_was_paused = true,
                GameMode::Dialog => {
                    // Enter dialogue from a paused Explore state so `GameModeDialog::Enter` records `was_paused = true`.
                    w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
                    w.set_paused(true, false);
                    w.ask_conversation(paragon_core::gui::ConversationRequest {
                        owner: 1,
                        other: 2,
                        tag: String::new(),
                        file: String::new(),
                        forced: true,
                    });
                    w.update_game_mode(&mut AcceptDialogHost);
                    assert_eq!(w.game_mode_controller().mode(), GameMode::Dialog);
                    assert!(w.mode_states().dialog_was_paused());
                }
                _ => unreachable!(),
            }
            crate::scripting::rules::rules_into(app.world_mut(), w);

            let tree = crate::ui::gui::SharedTree::default();
            {
                let mut t = tree.lock();
                t.controller.console_movies_available = true;
                t.controller.active = true;
                t.controller.radial_open = true;
            }
            app.insert_resource(tree)
                .add_message::<KeyMessage>()
                .add_message::<CameraTarget>()
                .add_systems(Update, dispatch_world_actions);
            {
                let mut state = app.world_mut().resource_mut::<ControllerState>();
                state.mode = InputDeviceMode::Gamepad;
                state.radial_open = true;
                state.radial_paused_world = true;
            }

            app.update();

            let rules = crate::scripting::rules::rules(app.world());
            match mode {
                GameMode::CharGen => {
                    assert!(rules.paused(), "CharGen must stay paused while open");
                    assert!(!rules.interface().chargen.was_paused);
                }
                GameMode::PartyPicker => {
                    assert!(rules.paused(), "PartyPicker must stay paused while open");
                    assert!(!rules.interface().picker_was_paused);
                }
                GameMode::Dialog => {
                    assert!(!rules.mode_states().dialog_was_paused());
                }
                _ => unreachable!(),
            }
        }
    }
}
