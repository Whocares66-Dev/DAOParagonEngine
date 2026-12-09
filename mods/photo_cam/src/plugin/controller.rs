//! Live ECS Photo Cam controller tying `Session`/`FlyCamera` to Paragon's camera, input, pause, HUD, and Scaleform.

use paragon_engine::camera::GameCamera;
use paragon_engine::input::Inputs;
use paragon_engine::render::screenshot::ScreenshotRequest;
use paragon_engine::ui::loadscreen::LoadScreen;
use paragon_plugin::prelude::*;

use crate::core::{FlyInput, FlyPose, GameCameraSnapshot, LockedResult, Session, ToggledResult};

use super::options::{
    ACTION_BACK, ACTION_DOWN, ACTION_EXIT, ACTION_FORWARD, ACTION_LEFT, ACTION_LOCK, ACTION_RIGHT, ACTION_TOGGLE,
    ACTION_UP, KEYMAP_PHOTO_CAM, MOD_ID,
};
use super::scaleform::{MOVIE_PHOTOCAM, PanelCommand, PhotoCamPanelBridge};

/// Priority for Photo Cam's direct free-view camera layer (beats turn-based framing at priority 0).
const CAMERA_PRIORITY: i32 = -100;
/// `SoundEvents.ST_CLOSE_BOOK` (same close sound as inventory/journal).
const CLOSE_BOOK_SOUND_ROW: i32 = 4;

/// Runtime ECS state for an active Photo Cam session.
#[derive(Resource, Default, Debug)]
pub struct PhotoCamState {
    session: Session,
    prior_pause: Option<(bool, bool)>,
    looking: bool,
    last_pushed_state: String,
}

impl PhotoCamState {
    pub fn is_active(&self) -> bool {
        self.session.active()
    }

    pub fn is_locked(&self) -> bool {
        self.session.is_locked()
    }
}

#[derive(SystemParam)]
pub(super) struct PhotoCamInput<'w, 's> {
    actions_fired: MessageReader<'w, 's, ModKeyActionFired>,
    inputs: Option<Res<'w, Inputs>>,
    keys: Res<'w, ButtonInput<KeyCode>>,
    mouse: Res<'w, ButtonInput<MouseButton>>,
    motion: Res<'w, AccumulatedMouseMotion>,
    wheel: MessageReader<'w, 's, MouseWheel>,
    pointer_over_gui: Option<Res<'w, PointerOverGui>>,
    time: Res<'w, Time<Real>>,
}

#[derive(SystemParam)]
pub(super) struct PhotoCamHost<'w> {
    mode: Option<Res<'w, State<GameMode>>>,
    clock: Option<Res<'w, WorldClock>>,
    game_camera: Option<Res<'w, GameCamera>>,
    load_screen: Option<Res<'w, LoadScreen>>,
    camera_director: ResMut<'w, ModCameraDirector>,
    hud_overrides: ResMut<'w, ModHudOverrides>,
    pause_gate: ResMut<'w, ModPauseGate>,
    options: ResMut<'w, ModOptionsRegistry>,
    scaleform: Res<'w, ModScaleform>,
    actions: ResMut<'w, ModActions>,
    screenshots: MessageWriter<'w, ScreenshotRequest>,
    bridge: Res<'w, PhotoCamPanelBridge>,
}

/// Main per-frame Photo Cam system (runs in [`ModStage::FrameStep`]).
pub(super) fn drive_photo_cam(mut state: ResMut<PhotoCamState>, mut input: PhotoCamInput, mut host: PhotoCamHost) {
    let in_explore_or_combat = host.mode.as_deref().is_some_and(|m| m.get().is_explore_or_combat());

    // Collect toggle/lock/exit triggers from both hotkeys and Scaleform UI.
    let mut want_toggle = false;
    let mut want_exit = false;
    let mut want_toggle_lock = false;
    let mut want_capture = false;
    let mut set_locked = None;
    let mut set_fov = None;
    let mut set_speed = None;

    for fired in input.actions_fired.read() {
        match fired.action.as_str() {
            ACTION_TOGGLE => want_toggle = true,
            ACTION_LOCK => want_toggle_lock = true,
            ACTION_EXIT => want_exit = true,
            _ => {}
        }
    }
    for cmd in host.bridge.drain_commands() {
        match cmd {
            PanelCommand::Toggle => want_toggle = true,
            PanelCommand::Exit => want_exit = true,
            PanelCommand::Capture => want_capture = true,
            PanelCommand::SetLocked(b) => set_locked = Some(b),
            PanelCommand::SetFov(v) => set_fov = Some(v),
            PanelCommand::SetSpeed(v) => set_speed = Some(v),
        }
    }

    // Drain wheel events every frame so notches never pile up while inactive.
    let wheel_notches: i32 = input
        .wheel
        .read()
        .map(|ev| match ev.unit {
            MouseScrollUnit::Line => ev.y.round() as i32,
            MouseScrollUnit::Pixel => {
                if ev.y.abs() > 0.5 {
                    ev.y.signum() as i32
                } else {
                    0
                }
            }
        })
        .sum();

    let loading = host.load_screen.as_deref().is_some_and(LoadScreen::world_hidden);

    // Auto-exit if the game left explore/combat mode (menu, dialogue, cutscene, load screen) while active.
    if state.session.active() && (!in_explore_or_combat || loading) {
        info!("photo_cam: stopped (game left explore/combat mode)");
        stop_session(&mut state, &mut host, false);
        return;
    }

    if want_exit && state.session.active() {
        info!("photo_cam: stopped by exit");
        stop_session(&mut state, &mut host, true);
        return;
    }

    if want_toggle {
        if state.session.active() {
            info!("photo_cam: stopped by toggle");
            stop_session(&mut state, &mut host, true);
            return;
        } else if in_explore_or_combat {
            let snap = if let Some(cam) = host.game_camera.as_deref() {
                GameCameraSnapshot {
                    present: cam.is_on() && cam.is_placed(),
                    tactical: cam.is_tactical_view(),
                    loading,
                    view: FlyPose {
                        eye: cam.eye(),
                        heading: cam.heading(),
                        pitch: cam.pitch(),
                    },
                    fov_degrees: if cam.fov_degrees() > 0.0 {
                        cam.fov_degrees()
                    } else {
                        50.0
                    },
                }
            } else {
                GameCameraSnapshot::default()
            };
            let result = state.session.toggle(snap);
            info!("photo_cam: {}", result.as_str());
            if result == ToggledResult::Started {
                start_session(&mut state, &mut host);
            }
        }
    }

    if !state.session.active() {
        return;
    }

    // Apply lock / slider / capture actions.
    if want_toggle_lock {
        let locked = state.session.toggle_lock();
        if matches!(locked, LockedResult::Locked | LockedResult::Unlocked) {
            info!("photo_cam: {locked:?}");
        }
    }
    if let Some(locked) = set_locked {
        state.session.set_locked(locked);
    }
    if let Some(fov) = set_fov
        && let Some(fly) = state.session.fly_mut()
    {
        fly.set_fov(fov);
    }
    if let Some(speed) = set_speed
        && let Some(fly) = state.session.fly_mut()
    {
        fly.set_speed(speed);
    }
    if want_capture {
        info!("photo_cam: capturing clean screenshot");
        host.screenshots.write(ScreenshotRequest { hide_mod_ui: true });
    }

    // Step flight camera when unlocked.
    let hold_cursor = if state.session.is_locked() {
        state.looking = false;
        false
    } else {
        let pointer_over_ui = input.pointer_over_gui.as_deref().is_some_and(|p| p.over);
        let right_down = input.mouse.pressed(MouseButton::Right);
        if right_down && !pointer_over_ui {
            state.looking = true;
        } else if !right_down {
            state.looking = false;
        }
        let shift = input.keys.pressed(KeyCode::ShiftLeft) || input.keys.pressed(KeyCode::ShiftRight);
        let held = |action: &str| input.inputs.as_deref().is_some_and(|i| i.is_custom_down(action));
        let fly_input = FlyInput {
            forward: held(ACTION_FORWARD),
            back: held(ACTION_BACK),
            left: held(ACTION_LEFT),
            right: held(ACTION_RIGHT),
            up: held(ACTION_UP),
            down: held(ACTION_DOWN),
            look: state.looking,
            mouse_x: input.motion.delta.x,
            mouse_y: input.motion.delta.y,
            wheel_notches: if pointer_over_ui { 0 } else { wheel_notches },
            shift,
            seconds: input.time.delta_secs(),
        };
        if let Some(fly) = state.session.fly_mut() {
            fly.step(fly_input);
        }
        state.looking
    };

    // Push live free-camera pose to Paragon's camera director.
    if let Some(fly) = state.session.fly() {
        let pose = fly.current();
        host.camera_director.set_free_view_for(
            MOD_ID,
            CAMERA_PRIORITY,
            FreeCameraPose {
                eye: pose.eye,
                heading: pose.heading,
                pitch: pose.pitch,
                fov_degrees: fly.fov_degrees(),
                hold_cursor,
            },
        );
    }

    // Sync state string to Scaleform panel whenever lock, FOV, or speed changed.
    let current_state = state.session.panel_state_string();
    host.bridge.set_state_string(current_state.clone());
    if state.last_pushed_state != current_state {
        state.last_pushed_state.clone_from(&current_state);
        host.scaleform.queue_invoke(
            MOVIE_PHOTOCAM,
            "_root",
            "refresh",
            vec![ScaleformValue::String(current_state)],
        );
    }
}

fn start_session(state: &mut PhotoCamState, host: &mut PhotoCamHost<'_>) {
    let prior = host
        .clock
        .as_deref()
        .map_or((false, false), |c| (c.paused(), c.user_paused()));
    state.prior_pause = Some(prior);
    state.looking = false;

    // Pause the world while Photo Cam is active without flashing the vanilla pause banner.
    host.actions.set_paused(true, false);
    host.pause_gate.set_intercept(MOD_ID, true);
    host.hud_overrides.set_suppress_pause_indicator(MOD_ID, true);
    host.hud_overrides.set_hide_hud(MOD_ID, true);
    host.options.set_keymap_active(KEYMAP_PHOTO_CAM, true);

    let panel_state = state.session.panel_state_string();
    host.bridge.set_state_string(panel_state.clone());
    state.last_pushed_state.clone_from(&panel_state);

    host.scaleform.set_movie_visible(MOVIE_PHOTOCAM, true);
    host.scaleform
        .queue_invoke(MOVIE_PHOTOCAM, "_root", "setShown", vec![ScaleformValue::Bool(true)]);
    host.scaleform
        .queue_invoke(MOVIE_PHOTOCAM, "_root", "place", Vec::new());
    host.scaleform.queue_invoke(
        MOVIE_PHOTOCAM,
        "_root",
        "refresh",
        vec![ScaleformValue::String(panel_state)],
    );
}

fn stop_session(state: &mut PhotoCamState, host: &mut PhotoCamHost<'_>, play_close_sound: bool) {
    state.session.end();
    state.looking = false;
    state.last_pushed_state.clear();

    host.camera_director.release_for(MOD_ID);
    host.options.set_keymap_active(KEYMAP_PHOTO_CAM, false);
    host.hud_overrides.set_hide_hud(MOD_ID, false);
    host.hud_overrides.set_suppress_pause_indicator(MOD_ID, false);
    host.pause_gate.set_intercept(MOD_ID, false);

    if let Some((was_paused, was_user_paused)) = state.prior_pause.take() {
        host.actions.set_paused(was_paused, was_user_paused);
    }

    host.bridge.set_state_string("off".to_owned());
    host.scaleform.set_movie_visible(MOVIE_PHOTOCAM, false);
    if play_close_sound {
        host.scaleform.play_gui_sound(CLOSE_BOOK_SOUND_ROW, "Click");
    }
}
