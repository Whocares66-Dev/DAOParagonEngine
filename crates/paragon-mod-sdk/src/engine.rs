//! Typed reflected views for core Paragon ECS resources and components.
//!
//! All views deserialize from the generic `host-ecs` Bevy `Reflect` JSON payloads (no extra WIT surface),
//! giving Rust mods compile-time type paths and ergonomic helpers instead of hand-written JSON mirror structs.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};

use crate::types::{Quat, Vec3};

/// A reflected Bevy ECS resource readable via [`crate::ecs::resource`] and [`crate::SystemSpec::read_res`].
pub trait EcsResource: DeserializeOwned {
    const TYPE_PATH: &'static str;
}

/// A reflected Bevy ECS component readable via [`crate::ecs::component`] and [`crate::SystemSpec::read_comp`].
pub trait EcsComponent: DeserializeOwned {
    const TYPE_PATH: &'static str;
}

/// Current top-level game mode (`State<GameMode>`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum GameMode {
    Explore,
    Combat,
    Pregame,
    Loading,
    Conversation,
    Cutscene,
    Movie,
    #[default]
    Unknown,
    Other(String),
}

impl GameMode {
    pub fn is_explore_or_combat(&self) -> bool {
        matches!(self, Self::Explore | Self::Combat)
    }
}

impl<'de> Deserialize<'de> for GameMode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Ok(match s.as_str() {
            "Explore" => Self::Explore,
            "Combat" => Self::Combat,
            "Pregame" => Self::Pregame,
            "Loading" => Self::Loading,
            "Conversation" => Self::Conversation,
            "Cutscene" => Self::Cutscene,
            "Movie" => Self::Movie,
            other => Self::Other(other.to_owned()),
        })
    }
}

impl EcsResource for GameMode {
    const TYPE_PATH: &'static str = "State<GameMode>";
}

/// Reflected view of `paragon_core::world::state::timer::WorldClock`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct WorldClock {
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub user_paused: bool,
}

impl EcsResource for WorldClock {
    const TYPE_PATH: &'static str = "WorldClock";
}

/// Reflected view of `paragon_wasm::WasmInputFrame`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct InputFrame {
    #[serde(default)]
    pub real_delta_secs: f32,
    #[serde(default)]
    pub pointer_over_gui: bool,
    #[serde(default)]
    pub text_input_focused: bool,
    #[serde(default)]
    pub mouse_delta: [f32; 2],
    #[serde(default)]
    pub wheel_notches: i32,
    #[serde(default)]
    pub shift_down: bool,
    #[serde(default)]
    pub ctrl_down: bool,
    #[serde(default)]
    pub alt_down: bool,
    #[serde(default)]
    pub left_mouse_down: bool,
    #[serde(default)]
    pub right_mouse_down: bool,
    #[serde(default)]
    pub middle_mouse_down: bool,
    #[serde(default)]
    pub pause_key_pressed: bool,
    #[serde(default)]
    pub fired_actions: Vec<String>,
}

impl InputFrame {
    /// Returns `true` if `action` fired during this frame.
    pub fn fired(&self, action: &str) -> bool {
        self.fired_actions.iter().any(|a| a == action)
    }
}

impl EcsResource for InputFrame {
    const TYPE_PATH: &'static str = "WasmInputFrame";
}

/// Reflected view of `paragon_camera::camera_rig::CameraRig`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct CameraRig {
    #[serde(default)]
    pub place: [f32; 4],
    #[serde(default)]
    pub orientation: Quat,
    #[serde(default)]
    pub fov: f32,
}

/// Reflected view of `paragon_camera::controller::CameraController`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct CameraController {
    #[serde(default)]
    pub tactical: bool,
}

/// Reflected view of `paragon_engine::camera::GameCamera`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct GameCamera {
    #[serde(default)]
    pub on: bool,
    #[serde(default)]
    pub placed: bool,
    #[serde(default)]
    pub rig: CameraRig,
    #[serde(default)]
    pub controller: CameraController,
}

impl GameCamera {
    /// Whether the explore/combat camera is active and has placed the rig at least once.
    pub fn is_present(&self) -> bool {
        self.on && self.placed
    }

    /// Whether the camera is currently in overhead tactical view.
    pub fn is_tactical(&self) -> bool {
        self.controller.tactical
    }

    /// Current eye position in Dragon Age world coordinates (metres, Z-up).
    pub fn eye(&self) -> Vec3 {
        Vec3::new(self.rig.place[0], self.rig.place[1], self.rig.place[2])
    }

    /// Current `(heading, pitch)` in radians (`heading` from `+X` toward `+Y`, `pitch` above horizon).
    pub fn heading_pitch(&self) -> (f32, f32) {
        let fwd = self.rig.orientation.y_axis();
        (fwd.y.atan2(fwd.x), fwd.z.clamp(-1.0, 1.0).asin())
    }

    /// Vertical field of view in degrees, falling back to `50.0` if unset.
    pub fn fov_degrees(&self) -> f32 {
        if self.rig.fov > 0.0 { self.rig.fov } else { 50.0 }
    }
}

impl EcsResource for GameCamera {
    const TYPE_PATH: &'static str = "GameCamera";
}

/// Reflected view of `paragon_engine::ui::loadscreen::LoadScreen`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct LoadScreen {
    #[serde(default)]
    pub up: bool,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub outro: bool,
    #[serde(default)]
    pub movie: bool,
}

impl LoadScreen {
    /// True while a full-screen loading cover hides the 3D world.
    pub fn is_world_hidden(&self) -> bool {
        self.up && self.kind != "WorldMap" && !(self.outro && self.movie)
    }
}

impl EcsResource for LoadScreen {
    const TYPE_PATH: &'static str = "LoadScreen";
}

/// Reflected view of `paragon_core::world::state::object::place::Place`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct Place {
    #[serde(default)]
    pub area: u32,
    #[serde(default)]
    pub position: Vec3,
    #[serde(default)]
    pub orientation: Vec3,
    #[serde(default)]
    pub rotation: Quat,
    #[serde(default)]
    pub interaction_radius: f32,
}

impl EcsComponent for Place {
    const TYPE_PATH: &'static str = "Place";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_mode_and_load_screen_helpers_match_engine_semantics() {
        let explore: GameMode = serde_json::from_str("\"Explore\"").unwrap();
        let combat: GameMode = serde_json::from_str("\"Combat\"").unwrap();
        let pregame: GameMode = serde_json::from_str("\"Pregame\"").unwrap();
        assert!(explore.is_explore_or_combat());
        assert!(combat.is_explore_or_combat());
        assert!(!pregame.is_explore_or_combat());

        let loading = LoadScreen {
            up: true,
            kind: "Loading".to_owned(),
            outro: false,
            movie: true,
        };
        assert!(loading.is_world_hidden());
        let world_map = LoadScreen {
            kind: "WorldMap".to_owned(),
            ..loading
        };
        assert!(!world_map.is_world_hidden());
    }
}
