//! Sandboxed WebAssembly port of `DAOPhotoCam` for Paragon using `paragon-mod-sdk`.
//!
//! Zero direct dependencies on `paragon-engine`, `paragon-plugin`, or `bevy`: all engine ECS
//! state (`GameMode`, `WorldClock`, `InputFrame`, `GameCamera`, `LoadScreen`, `Place`) is read
//! through `paragon_mod_sdk::engine` over Bevy `Reflect`, while camera overrides, modal keybindings,
//! HUD hiding, clean screenshots, native Scaleform UI, and MCP tools run across `paragon:modding@0.1.0`.

pub mod core;
mod i18n;
pub mod tools;

use paragon_mod_sdk::engine::{GameCamera, GameMode, InputFrame, LoadScreen, Place, WorldClock};
use paragon_mod_sdk::i18n::Catalog;
use paragon_mod_sdk::{
    FreeCameraPose, KeyChord, ModStage, MovieSpec, OptionEntry, OptionSection, OptionsTab, ParagonWasmMod,
    ScaleformScaleMode, ScaleformValue, SystemSpec, actions, assets, camera, ecs, export_paragon_mod, hud, log,
    options, remote, scaleform, schedule,
};

use crate::core::{FlyInput, FlyPose, GameCameraSnapshot, LockedResult, Session, ToggledResult};

const PANEL_SWF_EMBEDDED: &[u8] = include_bytes!("../ui/photocam.swf");
const NAVBAR_SWF_EMBEDDED: &[u8] = include_bytes!("../ui/photocam_navbar.swf");

const KEYMAP_PHOTO_CAM: &str = "photo_cam";

const ACTION_TOGGLE: &str = "PhotoCamToggle";
const ACTION_LOCK: &str = "PhotoCamLock";
const ACTION_EXIT: &str = "PhotoCamExit";
const ACTION_FORWARD: &str = "PhotoCamForward";
const ACTION_BACK: &str = "PhotoCamBack";
const ACTION_LEFT: &str = "PhotoCamLeft";
const ACTION_RIGHT: &str = "PhotoCamRight";
const ACTION_UP: &str = "PhotoCamUp";
const ACTION_DOWN: &str = "PhotoCamDown";

const MOVIE_PHOTOCAM: &str = "photocam";
const MOVIE_NAVBAR: &str = "navbar";
const CLIP_NAVBAR_HOST: &str = "PhotoCamNav_mc";
const SWF_NAVBAR_CHILD: &str = "photocam_navbar.swf";

const SYSTEM_DRIVE: &str = "drive_photo_cam";
const RESOURCE_ACTIVE: &str = "photo_cam:active";

/// Priority for Photo Cam's direct free-view camera layer (beats turn-based framing at priority 0).
const CAMERA_PRIORITY: i32 = -100;

#[derive(Clone, Debug, PartialEq)]
enum PanelCommand {
    Toggle,
    Exit,
    Capture,
    SetLocked(bool),
    SetFov(f32),
    SetSpeed(f32),
}

#[derive(Default)]
pub struct PhotoCamMod {
    catalog: Catalog,
    words_payload: String,
    session: Session,
    prior_pause: Option<(bool, bool)>,
    looking: bool,
    last_pushed_state: String,
    pending_commands: Vec<PanelCommand>,
}

impl PhotoCamMod {
    fn register_options(catalog: &Catalog) {
        let tr = |english| catalog.tr(english);
        let modal = |key, label, desc, chord| {
            OptionEntry::keybind_in_keymap(key, tr(label), tr(desc), KeyChord::key(chord), KEYMAP_PHOTO_CAM)
        };
        options::register_section(OptionSection {
            title: tr("Photo Cam").to_owned(),
            tab: OptionsTab::Game,
            column: None,
            entries: vec![
                OptionEntry::keybind(
                    ACTION_TOGGLE,
                    tr("Photo Cam"),
                    tr("Toggle free-fly Photo Cam on or off."),
                    KeyChord::key("F8"),
                ),
                modal(
                    ACTION_LOCK,
                    "Lock camera",
                    "Lock or unlock camera movement while in Photo Cam.",
                    "F7",
                ),
                modal(
                    ACTION_EXIT,
                    "Exit Photo Cam",
                    "Leave Photo Cam without opening the pause menu.",
                    "Escape",
                ),
                modal(ACTION_FORWARD, "Fly forward", "Move the Photo Cam forward.", "W"),
                modal(ACTION_BACK, "Fly backward", "Move the Photo Cam backward.", "S"),
                modal(ACTION_LEFT, "Fly left", "Strafe the Photo Cam left.", "A"),
                modal(ACTION_RIGHT, "Fly right", "Strafe the Photo Cam right.", "D"),
                modal(ACTION_UP, "Fly up", "Move the Photo Cam straight up.", "Q"),
                modal(ACTION_DOWN, "Fly down", "Move the Photo Cam straight down.", "E"),
            ],
        });
    }

    fn install_scaleform() {
        let panel_swf = assets::read_mod_file("ui/photocam.swf").unwrap_or_else(|_| PANEL_SWF_EMBEDDED.to_vec());
        scaleform::register_movie_spec(
            MovieSpec::new(MOVIE_PHOTOCAM, &panel_swf)
                .scale_mode(ScaleformScaleMode::NoScale)
                .hide_in_screenshots(),
        );

        let navbar_swf =
            assets::read_mod_file("ui/photocam_navbar.swf").unwrap_or_else(|_| NAVBAR_SWF_EMBEDDED.to_vec());
        scaleform::register_child_swf(SWF_NAVBAR_CHILD, &navbar_swf);
        scaleform::load_into(MOVIE_NAVBAR, CLIP_NAVBAR_HOST, SWF_NAVBAR_CHILD);

        scaleform::register_external_prefix("PhotoCam_", 0);
    }

    fn publish_active_flag(&self) {
        let _ = ecs::set_resource(RESOURCE_ACTIVE, &self.session.active());
    }

    fn read_camera_snapshot(loading: bool) -> GameCameraSnapshot {
        let cam = ecs::resource::<GameCamera>().unwrap_or_default();
        let (heading, pitch) = cam.heading_pitch();
        GameCameraSnapshot {
            present: cam.is_present(),
            tactical: cam.is_tactical(),
            loading,
            view: FlyPose {
                eye: cam.eye(),
                heading,
                pitch,
            },
            fov_degrees: cam.fov_degrees(),
        }
    }

    fn in_camera_mode() -> bool {
        ecs::resource::<GameMode>().is_some_and(|m| m.is_explore_or_combat())
    }

    fn is_loading() -> bool {
        ecs::resource::<LoadScreen>().is_some_and(|load| load.is_world_hidden())
    }

    fn camera_available(&self) -> bool {
        if !Self::in_camera_mode() {
            return false;
        }
        let snap = Self::read_camera_snapshot(Self::is_loading());
        snap.present && !snap.loading && !snap.tactical
    }

    fn start_session(&mut self) {
        let clock = ecs::resource::<WorldClock>().unwrap_or_default();
        self.prior_pause = Some((clock.paused, clock.user_paused));
        self.looking = false;

        // Pause the world while Photo Cam is active without flashing the vanilla pause banner.
        actions::set_paused(true, false);
        hud::set_pause_intercept(true);
        hud::set_suppress_pause_indicator(true);
        hud::set_hide_hud(true);
        options::set_keymap_active(KEYMAP_PHOTO_CAM, true);

        let panel_state = self.session.panel_state_string();
        self.last_pushed_state.clone_from(&panel_state);
        self.publish_active_flag();

        scaleform::set_movie_visible(MOVIE_PHOTOCAM, true);
        scaleform::invoke_root1(MOVIE_PHOTOCAM, "setShown", true);
        scaleform::invoke_root0(MOVIE_PHOTOCAM, "place");
        scaleform::invoke_root1(MOVIE_PHOTOCAM, "refresh", panel_state);
    }

    fn stop_session(&mut self, play_close_sound: bool) {
        self.session.end();
        self.looking = false;
        self.last_pushed_state.clear();

        camera::release();
        options::set_keymap_active(KEYMAP_PHOTO_CAM, false);
        hud::set_hide_hud(false);
        hud::set_suppress_pause_indicator(false);
        hud::set_pause_intercept(false);

        if let Some((was_paused, was_user_paused)) = self.prior_pause.take() {
            actions::set_paused(was_paused, was_user_paused);
        }

        self.publish_active_flag();
        scaleform::set_movie_visible(MOVIE_PHOTOCAM, false);
        if play_close_sound {
            scaleform::play_sound(scaleform::sound::CLOSE_BOOK);
        }
    }

    fn toggle_session(&mut self, in_camera_mode: bool, loading: bool, play_close_sound: bool) -> ToggledResult {
        if self.session.active() {
            self.stop_session(play_close_sound);
            return ToggledResult::Stopped;
        }
        if !in_camera_mode {
            return ToggledResult::NoCamera;
        }
        let result = self.session.toggle(Self::read_camera_snapshot(loading));
        if result == ToggledResult::Started {
            self.start_session();
        }
        result
    }

    fn sync_live_camera_and_panel(&mut self, hold_cursor: bool) {
        if let Some(fly) = self.session.fly() {
            let pose = fly.current();
            camera::set_free_view(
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
        let current_state = self.session.panel_state_string();
        if self.last_pushed_state != current_state {
            self.last_pushed_state.clone_from(&current_state);
            self.publish_active_flag();
            scaleform::invoke_root1(MOVIE_PHOTOCAM, "refresh", current_state);
        }
    }

    fn drive_photo_cam(&mut self) {
        let in_camera_mode = Self::in_camera_mode();
        let input = ecs::resource::<InputFrame>().unwrap_or_default();
        let loading = Self::is_loading();

        let mut want_toggle = input.fired(ACTION_TOGGLE);
        let mut want_exit = input.fired(ACTION_EXIT);
        let want_toggle_lock = input.fired(ACTION_LOCK);
        let mut want_capture = false;
        let mut set_locked = None;
        let mut set_fov = None;
        let mut set_speed = None;

        for cmd in std::mem::take(&mut self.pending_commands) {
            match cmd {
                PanelCommand::Toggle => want_toggle = true,
                PanelCommand::Exit => want_exit = true,
                PanelCommand::Capture => want_capture = true,
                PanelCommand::SetLocked(b) => set_locked = Some(b),
                PanelCommand::SetFov(v) => set_fov = Some(v),
                PanelCommand::SetSpeed(v) => set_speed = Some(v),
            }
        }

        // Auto-exit if the game left explore/combat mode (menu, dialogue, cutscene, load screen) while active.
        if self.session.active() && (!in_camera_mode || loading) {
            log::info("photo_cam: stopped (game left explore/combat mode)");
            self.stop_session(false);
            return;
        }

        if want_exit && self.session.active() {
            log::info("photo_cam: stopped by exit");
            self.stop_session(true);
            return;
        }

        if want_toggle {
            let result = self.toggle_session(in_camera_mode, loading, true);
            if in_camera_mode || result == ToggledResult::Stopped {
                log::info(&format!("photo_cam: {}", result.as_str()));
            }
            if result == ToggledResult::Stopped {
                return;
            }
        }

        if !self.session.active() {
            return;
        }

        if want_toggle_lock {
            let locked = self.session.toggle_lock();
            if matches!(locked, LockedResult::Locked | LockedResult::Unlocked) {
                log::info(&format!("photo_cam: {locked:?}"));
            }
        }
        if let Some(locked) = set_locked {
            self.session.set_locked(locked);
        }
        if let Some(fov) = set_fov
            && let Some(fly) = self.session.fly_mut()
        {
            fly.set_fov(fov);
        }
        if let Some(speed) = set_speed
            && let Some(fly) = self.session.fly_mut()
        {
            fly.set_speed(speed);
        }
        if want_capture {
            log::info("photo_cam: capturing clean screenshot");
            actions::take_screenshot(true);
        }

        let hold_cursor = if self.session.is_locked() {
            self.looking = false;
            false
        } else {
            if input.right_mouse_down && !input.pointer_over_gui {
                self.looking = true;
            } else if !input.right_mouse_down {
                self.looking = false;
            }
            if let Some(fly) = self.session.fly_mut() {
                fly.step(FlyInput {
                    forward: ecs::is_action_down(ACTION_FORWARD),
                    back: ecs::is_action_down(ACTION_BACK),
                    left: ecs::is_action_down(ACTION_LEFT),
                    right: ecs::is_action_down(ACTION_RIGHT),
                    up: ecs::is_action_down(ACTION_UP),
                    down: ecs::is_action_down(ACTION_DOWN),
                    look: self.looking,
                    mouse_x: input.mouse_delta[0],
                    mouse_y: input.mouse_delta[1],
                    wheel_notches: if input.pointer_over_gui { 0 } else { input.wheel_notches },
                    shift: input.shift_down,
                    seconds: input.real_delta_secs,
                });
            }
            self.looking
        };

        self.sync_live_camera_and_panel(hold_cursor);
    }

    fn require_active(&self, tool: &str) -> Result<(), String> {
        if self.session.active() {
            Ok(())
        } else {
            Err(format!(
                "{tool}: photo cam is off; turn it on with `photocam_toggle` first."
            ))
        }
    }

    fn state_reply(&self) -> Result<String, String> {
        Ok(tools::state_json(&self.session, self.camera_available()))
    }

    fn handle_remote_tool(&mut self, name: &str, args_json: &str) -> Result<String, String> {
        match name {
            tools::TOOL_STATE => self.state_reply(),
            tools::TOOL_TOGGLE => {
                let wanted = remote::parse_bool_switch(args_json, tools::TOOL_TOGGLE, "on")?;
                if wanted == Some(self.session.active()) {
                    return self.state_reply();
                }
                match self.toggle_session(Self::in_camera_mode(), Self::is_loading(), false) {
                    ToggledResult::Started => {
                        self.sync_live_camera_and_panel(false);
                        log::info("photo_cam: started by remote tool");
                        self.state_reply()
                    }
                    ToggledResult::Stopped => {
                        log::info("photo_cam: stopped by remote tool");
                        self.state_reply()
                    }
                    other => Err(tools::refusal_message(other).to_owned()),
                }
            }
            tools::TOOL_LOCK => {
                let wanted = remote::parse_bool_switch(args_json, tools::TOOL_LOCK, "locked")?;
                self.require_active(tools::TOOL_LOCK)?;
                match wanted {
                    Some(locked) => {
                        self.session.set_locked(locked);
                    }
                    None => {
                        self.session.toggle_lock();
                    }
                }
                self.sync_live_camera_and_panel(false);
                self.state_reply()
            }
            tools::TOOL_POSE => {
                let req = tools::parse_pose(args_json)?;
                self.require_active(tools::TOOL_POSE)?;
                let aim = match req.look_at {
                    None => None,
                    Some(remote::LookTarget::Point(p)) => Some(tools::aim_of(&req, p)),
                    Some(remote::LookTarget::Object(id)) => {
                        let place = ecs::object_component::<Place>(id).ok_or_else(|| {
                            format!("photocam_pose: no object with Place component found for id {id} (0x{id:x}).")
                        })?;
                        Some(tools::aim_of(&req, place.position))
                    }
                };
                if let Some(fly) = self.session.fly_mut() {
                    tools::apply_pose(fly, &req, aim)?;
                }
                self.sync_live_camera_and_panel(false);
                self.state_reply()
            }
            tools::TOOL_MOVE => {
                let req = tools::parse_move(args_json)?;
                self.require_active(tools::TOOL_MOVE)?;
                if let Some(fly) = self.session.fly_mut() {
                    tools::apply_move(fly, req);
                }
                self.sync_live_camera_and_panel(false);
                self.state_reply()
            }
            _ => Err(format!("unknown photo_cam remote tool {name:?}")),
        }
    }
}

impl ParagonWasmMod for PhotoCamMod {
    fn init(&mut self) {
        self.catalog = i18n::load_for_game();
        self.words_payload = self.catalog.encode_scaleform_words();

        Self::register_options(&self.catalog);
        Self::install_scaleform();
        for spec in tools::tool_specs() {
            remote::register_tool(spec);
        }
        self.publish_active_flag();

        schedule::register_system(
            SystemSpec::new(SYSTEM_DRIVE, ModStage::FrameStep)
                .read_res::<GameMode>()
                .read_res::<WorldClock>()
                .read_res::<GameCamera>()
                .read_res::<LoadScreen>()
                .write_resource(RESOURCE_ACTIVE)
                .with_input()
                .with_camera()
                .with_hud()
                .with_actions()
                .with_options_write()
                .with_scaleform(),
        );
        log::info("photo_cam: initialized WASM mod");
    }

    fn run_system(&mut self, name: &str) {
        if name == SYSTEM_DRIVE {
            self.drive_photo_cam();
        }
    }

    fn on_external_call(&mut self, _movie: &str, call_name: &str, args: &[ScaleformValue]) -> Option<ScaleformValue> {
        let cmd = match call_name {
            "PhotoCam_GetState" => return Some(ScaleformValue::String(self.session.panel_state_string())),
            "PhotoCam_GetWords" => return Some(ScaleformValue::String(self.words_payload.clone())),
            "PhotoCam_Toggle" => PanelCommand::Toggle,
            "PhotoCam_Exit" => PanelCommand::Exit,
            "PhotoCam_Capture" => PanelCommand::Capture,
            "PhotoCam_SetLocked" => PanelCommand::SetLocked(args.first().is_some_and(ScaleformValue::as_bool)),
            "PhotoCam_SetFov" => PanelCommand::SetFov(args.first().and_then(ScaleformValue::as_f64)? as f32),
            "PhotoCam_SetSpeed" => PanelCommand::SetSpeed(args.first().and_then(ScaleformValue::as_f64)? as f32),
            "PhotoCam_Log" => {
                if let Some(msg) = args.first().and_then(ScaleformValue::as_str) {
                    log::debug(&format!("photo_cam ui: {msg}"));
                }
                return Some(ScaleformValue::Undefined);
            }
            _ => return None,
        };
        self.pending_commands.push(cmd);
        Some(ScaleformValue::Undefined)
    }

    fn on_remote_tool(&mut self, name: &str, args_json: &str) -> Result<String, String> {
        self.handle_remote_tool(name, args_json)
    }
}

export_paragon_mod!(PhotoCamMod);
