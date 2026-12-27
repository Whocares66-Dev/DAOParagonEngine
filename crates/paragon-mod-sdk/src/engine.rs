//! Typed reflected views for core Paragon ECS resources and components.
//!
//! All views deserialize from the generic `host-ecs` Bevy `Reflect` JSON payloads (no extra WIT surface),
//! giving Rust mods compile-time type paths and ergonomic helpers instead of hand-written JSON mirror structs.

use std::collections::{BTreeMap, HashMap};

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

/// What is currently under the mouse cursor in the 3D viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum CursorTarget {
    #[default]
    Nothing,
    Ground {
        at: Vec3,
        walkable: bool,
    },
    Object(u32),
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
    #[serde(default)]
    pub any_screen_open: bool,
    /// Physical window dimensions `[width, height]` in pixels.
    #[serde(default)]
    pub viewport_physical: [u32; 2],
    /// UI-scaled virtual HUD stage dimensions `[width, height]` (`UiScale::stage_size_for`).
    /// For `ScaleformScaleMode::NoScale` SWFs (recommended), this matches `(Stage.width, Stage.height)`.
    #[serde(default)]
    pub viewport_ui: [u32; 2],
    /// Active UI scale factor (`physical_px / logical_ui_px`). `NoScale` SWFs receive this automatically.
    #[serde(default)]
    pub ui_scale: f32,
    #[serde(default)]
    pub cursor_kind: String,
    #[serde(default)]
    pub cursor_ground: [f32; 3],
    #[serde(default)]
    pub cursor_walkable: bool,
    #[serde(default)]
    pub cursor_object: u32,
}

impl InputFrame {
    /// Returns `true` if `action` fired during this frame.
    pub fn fired(&self, action: &str) -> bool {
        self.fired_actions.iter().any(|a| a == action)
    }

    /// Returns the UI-scaled virtual HUD viewport `(width, height)`, falling back to physical dimensions.
    pub fn ui_viewport(&self) -> (i32, i32) {
        if self.viewport_ui[0] > 0 && self.viewport_ui[1] > 0 {
            (self.viewport_ui[0] as i32, self.viewport_ui[1] as i32)
        } else if self.viewport_physical[0] > 0 && self.viewport_physical[1] > 0 {
            (self.viewport_physical[0] as i32, self.viewport_physical[1] as i32)
        } else {
            (1280, 720)
        }
    }

    /// Returns the structured 3D hover target under the cursor for this frame.
    pub fn cursor_target(&self) -> CursorTarget {
        match self.cursor_kind.as_str() {
            "Ground" => CursorTarget::Ground {
                at: Vec3::new(self.cursor_ground[0], self.cursor_ground[1], self.cursor_ground[2]),
                walkable: self.cursor_walkable,
            },
            "Object" if self.cursor_object != 0 => CursorTarget::Object(self.cursor_object),
            _ => CursorTarget::Nothing,
        }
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

/// Reflected view of `paragon_core::world::ActiveModule`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ActiveModule(#[serde(default)] pub u32);

impl EcsResource for ActiveModule {
    const TYPE_PATH: &'static str = "ActiveModule";
}

/// Reflected view of `paragon_core::world::ActiveHero`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ActiveHero(#[serde(default)] pub u32);

impl EcsResource for ActiveHero {
    const TYPE_PATH: &'static str = "ActiveHero";
}

/// Reflected view of `paragon_core::world::ActiveParty`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ActiveParty(#[serde(default)] pub u32);

impl EcsResource for ActiveParty {
    const TYPE_PATH: &'static str = "ActiveParty";
}

/// Reflected view of `paragon_core::game::party::membership::Membership`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct PartyMembership {
    #[serde(default)]
    pub active: Vec<u32>,
    #[serde(default)]
    pub pool: Vec<u32>,
    #[serde(default)]
    pub non_party: Vec<u32>,
}

/// Reflected view of `paragon_core::game::party::selection::Selection`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct PartySelection {
    #[serde(default)]
    pub ids: Vec<u32>,
    #[serde(default)]
    pub controlled: u32,
}

/// Reflected view of `paragon_core::game::party::PartyData`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct PartyData {
    #[serde(default)]
    pub membership: PartyMembership,
    #[serde(default)]
    pub selection: PartySelection,
    #[serde(default)]
    pub leader: u32,
    #[serde(default)]
    pub hold: bool,
    #[serde(default)]
    pub run: bool,
}

impl PartyData {
    /// Active party member IDs in party order.
    pub fn members(&self) -> &[u32] {
        &self.membership.active
    }

    /// All recruited party pool member IDs (active + camp), deduplicated in party order.
    pub fn pool_members(&self) -> Vec<u32> {
        let mut ids = self.membership.active.clone();
        for &id in &self.membership.pool {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        ids
    }

    /// Currently controlled party member's object ID.
    pub fn controlled(&self) -> u32 {
        self.selection.controlled
    }

    /// Returns `true` if `id` is in the active party.
    pub fn in_party(&self, id: u32) -> bool {
        self.membership.active.contains(&id)
    }
}

impl EcsResource for PartyData {
    const TYPE_PATH: &'static str = "PartyData";
}

/// Reflected view of `paragon_plugin::gui::PortraitNames`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct PortraitNames(#[serde(default)] pub HashMap<u32, String>);

impl PortraitNames {
    pub fn get(&self, creature_id: u32) -> Option<&str> {
        self.0.get(&creature_id).map(String::as_str)
    }
}

impl EcsResource for PortraitNames {
    const TYPE_PATH: &'static str = "PortraitNames";
}

/// Reflected view of `paragon_core::modding::EffectClockControl`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct EffectClockControl {
    #[serde(default)]
    pub held: bool,
    #[serde(default)]
    pub own_clocks: Vec<u32>,
    #[serde(default)]
    pub shared_total_ms: u64,
    #[serde(default)]
    pub held_conjures: Vec<u32>,
}

impl EffectClockControl {
    pub fn is_conjure_held(&self, creature_id: u32) -> bool {
        self.held_conjures.contains(&creature_id)
    }
}

impl EcsResource for EffectClockControl {
    const TYPE_PATH: &'static str = "EffectClockControl";
}

/// Reflected view of `paragon_core::world::state::object::TlkString`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct TlkString {
    #[serde(default)]
    pub strref: Option<i32>,
    #[serde(default)]
    pub text: Option<String>,
}

impl TlkString {
    /// Resolves the localized string using an explicit override text or `talk_string(strref)`.
    pub fn resolve(&self, lookup: impl FnOnce(u32) -> Option<String>) -> String {
        if let Some(ref text) = self.text {
            return text.clone();
        }
        self.strref
            .and_then(|id| u32::try_from(id).ok())
            .and_then(lookup)
            .unwrap_or_default()
    }
}

/// Reflected view of `paragon_core::world::state::object::Object`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Object {
    #[serde(default)]
    pub id: u32,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub resref: String,
    #[serde(default)]
    pub list: String,
    #[serde(default)]
    pub name: TlkString,
}

impl Object {
    /// True if this object is a `Creature`.
    pub fn is_creature(&self) -> bool {
        self.kind == "Creature"
    }

    /// Resolves display name from `name` (override or talk table), falling back to `tag`.
    pub fn display_name(&self, lookup: impl FnOnce(u32) -> Option<String>) -> String {
        let resolved = self.name.resolve(lookup);
        if resolved.is_empty() {
            self.tag.clone()
        } else {
            resolved
        }
    }
}

impl EcsComponent for Object {
    const TYPE_PATH: &'static str = "Object";
}

/// Reflected view of `paragon_core::world::state::activity::Activity`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Activity {
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub deactivating: bool,
    #[serde(default)]
    pub destroy_pending: bool,
}

impl Activity {
    pub fn is_active(&self) -> bool {
        self.active && !self.deactivating
    }
}

impl EcsComponent for Activity {
    const TYPE_PATH: &'static str = "Activity";
}

/// Reflected view of `paragon_core::world::state::object::model_state::ModelState`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct ModelState {
    #[serde(default)]
    pub appearance: i32,
    #[serde(default)]
    pub shown_in_room: bool,
    #[serde(default)]
    pub highlighted: bool,
    #[serde(default)]
    pub gore: f32,
    #[serde(default)]
    pub fade_scale: f32,
}

impl EcsComponent for ModelState {
    const TYPE_PATH: &'static str = "ModelState";
}

/// Reflected view of `paragon_core::game::combat::combat_data::CombatState`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum CombatState {
    #[default]
    Out,
    InCombat,
    Other(i32),
}

impl CombatState {
    pub fn is_in_combat(self) -> bool {
        self == Self::InCombat
    }
}

/// Reflected view of `paragon_core::game::combat::combat_data::CombatData`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct CombatData {
    #[serde(default)]
    pub state: CombatState,
    #[serde(default)]
    pub attack_target: Option<u32>,
    #[serde(default)]
    pub main_hand_drawn: bool,
    #[serde(default)]
    pub off_hand_drawn: bool,
    #[serde(default)]
    pub keeps_weapons_drawn: bool,
}

/// Reflected view of `paragon_core::world::creature::records::Profile`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct CreatureProfile {
    #[serde(default)]
    pub rank: i32,
    #[serde(default)]
    pub combatant: i32,
    #[serde(default)]
    pub no_permanent_death: bool,
    #[serde(default)]
    pub char_type: i32,
    #[serde(default)]
    pub importance: i32,
}

/// Reflected view of `paragon_core::world::creature::records::Identity`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct CreatureIdentity {
    #[serde(default)]
    pub gender: i32,
    #[serde(default)]
    pub race: i32,
}

/// Reflected view of `paragon_core::world::creature::records::Concealment`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct CreatureConcealment {
    #[serde(default)]
    pub stealth_mode: i32,
    #[serde(default)]
    pub trackable: i32,
}

/// Reflected view of `paragon_core::game::combat::CreatureData`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct CreatureData {
    #[serde(default)]
    pub combat: CombatData,
    #[serde(default)]
    pub animation_paused: bool,
    #[serde(default)]
    pub movement_state: u8,
    #[serde(default)]
    pub seen_by_party: bool,
    #[serde(default)]
    pub modal: Vec<i32>,
    #[serde(default)]
    pub ability_upkeep_cost: f32,
    #[serde(default)]
    pub profile: CreatureProfile,
    #[serde(default)]
    pub identity: CreatureIdentity,
    #[serde(default)]
    pub concealment: CreatureConcealment,
}

impl CreatureData {
    pub fn is_in_combat(&self) -> bool {
        self.combat.state.is_in_combat()
    }

    pub fn is_moving(&self) -> bool {
        self.movement_state == 1 || self.movement_state == 2
    }
}

impl EcsComponent for CreatureData {
    const TYPE_PATH: &'static str = "CreatureData";
}

/// Reflected view of `paragon_core::game::commands::CommandData`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct CommandData {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub kind: i32,
    #[serde(default)]
    pub ints: Vec<i32>,
    #[serde(default)]
    pub floats: Vec<f32>,
    #[serde(default)]
    pub objects: Vec<u32>,
    #[serde(default)]
    pub strings: Vec<String>,
    #[serde(default)]
    pub flags: Vec<bool>,
    #[serde(default)]
    pub player_issued: bool,
    #[serde(default)]
    pub silent: bool,
}

/// Reflected view of `paragon_core::game::commands::queue::Orders`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Orders {
    #[serde(default)]
    pub commands: Vec<CommandData>,
    #[serde(default)]
    pub current: Option<CommandData>,
    #[serde(default)]
    pub previous: Option<CommandData>,
    #[serde(default)]
    pub command_result: i32,
}

impl Orders {
    pub fn current_kind(&self) -> i32 {
        self.current.as_ref().map_or(0, |c| c.kind)
    }
}

impl EcsComponent for Orders {
    const TYPE_PATH: &'static str = "Orders";
}

/// Reflected view of `paragon_core::game::data_arrays::Lists`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct DataLists {
    #[serde(default)]
    pub ints: Vec<i32>,
    #[serde(default)]
    pub floats: Vec<f32>,
    #[serde(default)]
    pub flags: Vec<i32>,
    #[serde(default)]
    pub objects: Vec<u32>,
    #[serde(default)]
    pub strings: Vec<String>,
    #[serde(default)]
    pub vectors: Vec<Vec3>,
}

/// Reflected view of `paragon_core::game::data_arrays::DataArrays`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct DataArrays(#[serde(default)] pub DataLists);

/// Reflected view of `paragon_core::game::effects::EffectData`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct EffectData {
    #[serde(default)]
    pub id: i32,
    #[serde(default)]
    pub kind: i32,
    #[serde(default)]
    pub creator: u32,
    #[serde(default)]
    pub ability: i32,
    #[serde(default)]
    pub duration_type: i32,
    #[serde(default)]
    pub duration_ms: i32,
    #[serde(default)]
    pub elapsed_ms: i32,
    #[serde(default)]
    pub flags: i32,
    #[serde(default)]
    pub script: DataArrays,
    #[serde(default)]
    pub engine: DataArrays,
    #[serde(default)]
    pub invalid: bool,
    #[serde(default)]
    pub started: bool,
}

impl EffectData {
    /// Remaining duration in milliseconds if this is a temporary effect.
    pub fn remaining_ms(&self) -> Option<i32> {
        (self.duration_type == crate::effect::DURATION_TEMPORARY).then(|| (self.duration_ms - self.elapsed_ms).max(0))
    }
}

/// Reflected view of `paragon_core::game::effects::EffectList`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct EffectList {
    #[serde(default)]
    pub list: Vec<EffectData>,
}

/// Reflected view of `paragon_core::world::state::effects_holder::Effects`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Effects(#[serde(default)] pub EffectList);

impl Effects {
    /// Iterates all valid (non-invalid) effects currently held on this object.
    pub fn valid(&self) -> impl Iterator<Item = &EffectData> {
        self.0.list.iter().filter(|e| !e.invalid)
    }
}

impl EcsComponent for Effects {
    const TYPE_PATH: &'static str = "Effects";
}

/// Reflected view of `paragon_core::game::abilities::cooldowns::CooldownEntry`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct CooldownEntry {
    #[serde(default)]
    pub ability: i32,
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub duration: f32,
    #[serde(default)]
    pub left: f32,
    #[serde(default)]
    pub fraction: f32,
    #[serde(default)]
    pub standing: String,
}

impl CooldownEntry {
    pub fn is_running(&self) -> bool {
        self.standing == "Running" && self.left > 0.0
    }
}

/// Reflected view of `paragon_core::game::abilities::cooldowns::Cooldowns`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Cooldowns {
    #[serde(default)]
    pub entries: Vec<CooldownEntry>,
    #[serde(default)]
    pub active: usize,
}

/// Reflected view of `paragon_core::game::abilities::held::Abilities`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Abilities {
    #[serde(default)]
    pub lists: Option<[Vec<i32>; 4]>,
    #[serde(default)]
    pub cooldowns: Cooldowns,
}

impl Abilities {
    /// Returns `true` if the creature holds `ability_id` in any ability category.
    pub fn holds(&self, ability_id: i32) -> bool {
        self.lists
            .as_ref()
            .is_some_and(|lists| lists.iter().any(|list| list.contains(&ability_id)))
    }
}

impl EcsComponent for Abilities {
    const TYPE_PATH: &'static str = "Abilities";
}

/// Reflected view of `paragon_core::game::items::list_item_location::Holdings`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Holdings {
    #[serde(default)]
    pub equipped: BTreeMap<i32, u32>,
    #[serde(default)]
    pub inventory: Vec<u32>,
    #[serde(default)]
    pub recipes: Vec<i32>,
}

impl EcsComponent for Holdings {
    const TYPE_PATH: &'static str = "Holdings";
}

/// Reflected view of `paragon_core::game::items::ItemData`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ItemData {
    #[serde(default)]
    pub base_item: i32,
    #[serde(default)]
    pub variation: i32,
    #[serde(default)]
    pub material: i32,
    #[serde(default)]
    pub stack: i32,
    #[serde(default)]
    pub owner: u32,
    #[serde(default)]
    pub plot: bool,
    #[serde(default)]
    pub unique: bool,
    #[serde(default)]
    pub ability: i32,
}

impl EcsComponent for ItemData {
    const TYPE_PATH: &'static str = "ItemData";
}

/// Reflected view of `paragon_core::world::state::script_variables::Vars<T>`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Vars<T> {
    #[serde(default)]
    pub entries: Vec<(String, T, bool)>,
}

impl<T> Default for Vars<T> {
    fn default() -> Self {
        Self { entries: Vec::new() }
    }
}

impl<T> Vars<T> {
    pub fn get(&self, name: &str) -> Option<&T> {
        self.entries.iter().find(|(k, _, _)| k == name).map(|(_, v, _)| v)
    }
}

/// Reflected view of `paragon_core::world::state::script_variables::Locals`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Locals {
    #[serde(default)]
    pub ints: Vars<i32>,
    #[serde(default)]
    pub floats: Vars<f32>,
    #[serde(default)]
    pub strings: Vars<String>,
    #[serde(default)]
    pub objects: Vars<u32>,
    #[serde(default)]
    pub resources: Vars<String>,
}

/// Reflected view of `paragon_core::world::state::script_variables::ScriptState`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct ScriptState {
    #[serde(default)]
    pub script: String,
    #[serde(default)]
    pub locals: Locals,
    #[serde(default)]
    pub disabled_events: Vec<i32>,
    #[serde(default)]
    pub event_listeners: BTreeMap<i32, Vec<u32>>,
}

impl ScriptState {
    pub fn int(&self, name: &str) -> Option<i32> {
        self.locals.ints.get(name).copied()
    }

    pub fn float(&self, name: &str) -> Option<f32> {
        self.locals.floats.get(name).copied()
    }

    pub fn string(&self, name: &str) -> Option<&str> {
        self.locals.strings.get(name).map(String::as_str)
    }

    pub fn object(&self, name: &str) -> Option<u32> {
        self.locals.objects.get(name).copied()
    }

    pub fn resource(&self, name: &str) -> Option<&str> {
        self.locals.resources.get(name).map(String::as_str)
    }
}

impl EcsComponent for ScriptState {
    const TYPE_PATH: &'static str = "ScriptState";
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
