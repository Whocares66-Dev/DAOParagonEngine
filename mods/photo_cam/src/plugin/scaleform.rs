//! Native Scaleform movie registration and ExternalInterface bridge for `photocam.swf` and `photocam_navbar.swf`.

use std::sync::{Arc, Mutex};

use paragon_plugin::prelude::*;

pub const MOVIE_PHOTOCAM: &str = "photocam";
const MOVIE_NAVBAR: &str = "navbar";
const CLIP_NAVBAR_HOST: &str = "PhotoCamNav_mc";
const SWF_NAVBAR_CHILD: &str = "photocam_navbar.swf";

const PANEL_SWF: &[u8] = include_bytes!("../../ui/photocam.swf");
const NAVBAR_SWF: &[u8] = include_bytes!("../../ui/photocam_navbar.swf");

/// User action arriving from `photocam.swf` or `photocam_navbar.swf` via `ExternalInterface.call`.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum PanelCommand {
    Toggle,
    Exit,
    Capture,
    SetLocked(bool),
    SetFov(f32),
    SetSpeed(f32),
}

struct BridgeInner {
    state_string: String,
    commands: Vec<PanelCommand>,
}

impl Default for BridgeInner {
    fn default() -> Self {
        Self {
            state_string: "off".to_owned(),
            commands: Vec::new(),
        }
    }
}

/// Shared synchronization handle between Scaleform `ExternalInterface` callbacks and Photo Cam's ECS controller.
#[derive(Resource, Clone, Default)]
pub(super) struct PhotoCamPanelBridge {
    installed: bool,
    inner: Arc<Mutex<BridgeInner>>,
}

impl PhotoCamPanelBridge {
    pub(super) fn set_state_string(&self, text: String) {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .state_string = text;
    }

    pub(super) fn drain_commands(&self) -> Vec<PanelCommand> {
        std::mem::take(
            &mut self
                .inner
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .commands,
        )
    }
}

fn parse_bool(val: Option<&ScaleformValue>) -> bool {
    match val {
        Some(ScaleformValue::Bool(b)) => *b,
        Some(ScaleformValue::Number(n)) => *n != 0.0,
        Some(ScaleformValue::String(s)) => {
            let t = s.trim();
            t == "1" || t.eq_ignore_ascii_case("true")
        }
        _ => false,
    }
}

/// Registers `photocam.swf`, injects `photocam_navbar.swf` into `navbar`, and wires all `PhotoCam_*` calls.
pub(super) fn install_scaleform_bridge(scaleform: Res<ModScaleform>, mut bridge: ResMut<PhotoCamPanelBridge>) {
    if bridge.installed {
        return;
    }
    bridge.installed = true;

    scaleform.register_movie(ModMovieSpec {
        name: MOVIE_PHOTOCAM.to_owned(),
        swf: PANEL_SWF.to_vec(),
        scale_mode: ScaleformScaleMode::NoScale,
        visible: false,
        is_hud: false,
        hide_in_screenshots: true,
    });
    scaleform.register_child_swf(SWF_NAVBAR_CHILD, NAVBAR_SWF.to_vec());
    scaleform.load_into(MOVIE_NAVBAR, CLIP_NAVBAR_HOST, SWF_NAVBAR_CHILD);

    let shared = bridge.inner.clone();
    scaleform.add_external_handler(
        "photo_cam_external",
        0,
        Arc::new(move |_movie, call, args| match call {
            "PhotoCam_GetState" => {
                let s = shared
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .state_string
                    .clone();
                Some(ScaleformValue::String(s))
            }
            "PhotoCam_Toggle" => {
                shared
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .commands
                    .push(PanelCommand::Toggle);
                Some(ScaleformValue::Undefined)
            }
            "PhotoCam_Exit" => {
                shared
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .commands
                    .push(PanelCommand::Exit);
                Some(ScaleformValue::Undefined)
            }
            "PhotoCam_Capture" => {
                shared
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .commands
                    .push(PanelCommand::Capture);
                Some(ScaleformValue::Undefined)
            }
            "PhotoCam_SetLocked" => {
                let locked = parse_bool(args.first());
                shared
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .commands
                    .push(PanelCommand::SetLocked(locked));
                Some(ScaleformValue::Undefined)
            }
            "PhotoCam_SetFov" => {
                if let Some(v) = args.first().and_then(ScaleformValue::as_f64) {
                    shared
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .commands
                        .push(PanelCommand::SetFov(v as f32));
                }
                Some(ScaleformValue::Undefined)
            }
            "PhotoCam_SetSpeed" => {
                if let Some(v) = args.first().and_then(ScaleformValue::as_f64) {
                    shared
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .commands
                        .push(PanelCommand::SetSpeed(v as f32));
                }
                Some(ScaleformValue::Undefined)
            }
            "PhotoCam_Log" => {
                if let Some(msg) = args.first().and_then(ScaleformValue::as_str) {
                    debug!("photo_cam ui: {msg}");
                }
                Some(ScaleformValue::Undefined)
            }
            _ => None,
        }),
    );
}
