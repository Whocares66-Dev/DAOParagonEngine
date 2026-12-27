//! Ergonomic guest-side types shared across all Paragon WASM mods.

use std::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};

use serde::{Deserialize, Serialize};

/// 3D vector in Dragon Age world coordinates (meters, Z-up).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0, z: 0.0 };
    pub const Z: Self = Self { x: 0.0, y: 0.0, z: 1.0 };

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn length_squared(self) -> f32 {
        self.x * self.x + self.y * self.y + self.z * self.z
    }

    pub fn length(self) -> f32 {
        self.length_squared().sqrt()
    }

    pub fn normalize_or_zero(self) -> Self {
        let len = self.length();
        if len > 0.0 && len.is_finite() {
            Self::new(self.x / len, self.y / len, self.z / len)
        } else {
            Self::ZERO
        }
    }
}

impl Add for Vec3 {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z)
    }
}

impl AddAssign for Vec3 {
    fn add_assign(&mut self, rhs: Self) {
        self.x += rhs.x;
        self.y += rhs.y;
        self.z += rhs.z;
    }
}

impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }
}

impl SubAssign for Vec3 {
    fn sub_assign(&mut self, rhs: Self) {
        self.x -= rhs.x;
        self.y -= rhs.y;
        self.z -= rhs.z;
    }
}

impl Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, rhs: f32) -> Self {
        Self::new(self.x * rhs, self.y * rhs, self.z * rhs)
    }
}

impl Mul<Vec3> for f32 {
    type Output = Vec3;
    fn mul(self, rhs: Vec3) -> Vec3 {
        Vec3::new(self * rhs.x, self * rhs.y, self * rhs.z)
    }
}

impl Neg for Vec3 {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y, -self.z)
    }
}

/// 2D vector (logical pixels or deltas).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// Unit quaternion `(x, y, z, w)` matching `paragon_math::math::Quat`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Default for Quat {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Quat {
    pub const IDENTITY: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 1.0,
    };

    /// The quaternion's rotated `+Y` axis (Dragon Age camera forward direction).
    pub fn y_axis(self) -> Vec3 {
        Vec3::new(
            2.0 * (self.x * self.y - self.w * self.z),
            1.0 - 2.0 * (self.x * self.x + self.z * self.z),
            2.0 * (self.y * self.z + self.w * self.x),
        )
    }
}

/// RGBA colour in `[0.0, 1.0]`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ColorRgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl ColorRgba {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }
}

/// Ordered extension points in Paragon's Bevy `Update` schedule (plus `Startup`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModStage {
    Startup,
    PreInput,
    InputDispatch,
    PreWorldTick,
    WorldTick,
    PostWorldTick,
    ModeUpdate,
    FrameStep,
    InterfaceUpdate,
    OnSaveCapture,
    OnSaveRestore,
}

/// Structured log severity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

/// Stage scaling mode for a standalone mod SWF movie.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ScaleformScaleMode {
    #[default]
    NoScale,
    ShowAll,
}

/// ActionScript 2 value passed across `ExternalInterface` / `fscommand` / `queue_invoke`.
#[derive(Clone, Debug, PartialEq)]
pub enum ScaleformValue {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    StrList(Vec<String>),
    NumList(Vec<f64>),
}

impl ScaleformValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(*n),
            Self::String(s) => s.trim().parse().ok(),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> bool {
        match self {
            Self::Bool(b) => *b,
            Self::Number(n) => *n != 0.0,
            Self::String(s) => {
                let t = s.trim();
                t == "1" || t.eq_ignore_ascii_case("true")
            }
            _ => false,
        }
    }
}

impl From<bool> for ScaleformValue {
    fn from(v: bool) -> Self {
        Self::Bool(v)
    }
}

impl From<f64> for ScaleformValue {
    fn from(v: f64) -> Self {
        Self::Number(v)
    }
}

impl From<f32> for ScaleformValue {
    fn from(v: f32) -> Self {
        Self::Number(f64::from(v))
    }
}

impl From<i32> for ScaleformValue {
    fn from(v: i32) -> Self {
        Self::Number(f64::from(v))
    }
}

impl From<String> for ScaleformValue {
    fn from(v: String) -> Self {
        Self::String(v)
    }
}

impl From<&str> for ScaleformValue {
    fn from(v: &str) -> Self {
        Self::String(v.to_owned())
    }
}

/// Builder descriptor for registering a standalone Scaleform SWF movie via [`crate::scaleform::register_movie_spec`].
#[derive(Clone, Copy, Debug)]
pub struct MovieSpec<'a> {
    pub name: &'a str,
    pub swf: &'a [u8],
    pub scale_mode: ScaleformScaleMode,
    pub visible: bool,
    pub is_hud: bool,
    pub hide_in_screenshots: bool,
}

impl<'a> MovieSpec<'a> {
    pub const fn new(name: &'a str, swf: &'a [u8]) -> Self {
        Self {
            name,
            swf,
            scale_mode: ScaleformScaleMode::NoScale,
            visible: false,
            is_hud: false,
            hide_in_screenshots: false,
        }
    }

    pub const fn scale_mode(mut self, mode: ScaleformScaleMode) -> Self {
        self.scale_mode = mode;
        self
    }

    pub const fn visible(mut self) -> Self {
        self.visible = true;
        self
    }

    pub const fn is_hud(mut self) -> Self {
        self.is_hud = true;
        self
    }

    pub const fn hide_in_screenshots(mut self) -> Self {
        self.hide_in_screenshots = true;
        self
    }
}

/// Direct free-camera pose in Dragon Age coordinates (meters, Z-up).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FreeCameraPose {
    pub eye: Vec3,
    pub heading: f32,
    pub pitch: f32,
    pub fov_degrees: f32,
    pub hold_cursor: bool,
}

/// Descriptor for a remote / MCP tool registered via [`crate::remote::register_tool`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema_json: String,
    pub read_only: bool,
}

impl RemoteToolSpec {
    pub fn new(name: impl Into<String>, description: impl Into<String>, input_schema_json: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            input_schema_json: input_schema_json.into(),
            read_only: false,
        }
    }

    pub fn read_only(mut self) -> Self {
        self.read_only = true;
        self
    }
}

/// Options tab inside `optionsmenu.swf`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OptionsTab {
    #[default]
    Game,
    Video,
    Paragon,
}

/// Column placement inside an Options tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OptionsColumn {
    Left,
    Right,
}

/// Keybinding chord (canonical key name such as `"F8"`, `"W"`, `"Escape"`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyChord {
    pub key: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl KeyChord {
    pub fn key(name: impl Into<String>) -> Self {
        Self {
            key: name.into(),
            ctrl: false,
            alt: false,
            shift: false,
        }
    }

    pub fn with_modifiers(name: impl Into<String>, ctrl: bool, alt: bool, shift: bool) -> Self {
        Self {
            key: name.into(),
            ctrl,
            alt,
            shift,
        }
    }
}

/// Declarative option value kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OptionValue {
    Toggle(bool),
    Choice { selected: u32, labels: Vec<String> },
    Keybind(KeyChord),
}

/// One declarative option or keybinding entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionEntry {
    pub key: String,
    pub label: String,
    pub description: String,
    pub value: OptionValue,
    pub dropdown: bool,
    pub out_of_combat_only: bool,
    pub keymap: Option<String>,
}

impl OptionEntry {
    pub fn toggle(
        key: impl Into<String>,
        label: impl Into<String>,
        description: impl Into<String>,
        default: bool,
    ) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            description: description.into(),
            value: OptionValue::Toggle(default),
            dropdown: false,
            out_of_combat_only: false,
            keymap: None,
        }
    }

    pub fn choice(
        key: impl Into<String>,
        label: impl Into<String>,
        description: impl Into<String>,
        labels: Vec<String>,
        selected: u32,
    ) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            description: description.into(),
            value: OptionValue::Choice { selected, labels },
            dropdown: false,
            out_of_combat_only: false,
            keymap: None,
        }
    }

    pub fn keybind(
        key: impl Into<String>,
        label: impl Into<String>,
        description: impl Into<String>,
        default: KeyChord,
    ) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            description: description.into(),
            value: OptionValue::Keybind(default),
            dropdown: false,
            out_of_combat_only: false,
            keymap: None,
        }
    }

    pub fn keybind_in_keymap(
        key: impl Into<String>,
        label: impl Into<String>,
        description: impl Into<String>,
        default: KeyChord,
        keymap: impl Into<String>,
    ) -> Self {
        let mut entry = Self::keybind(key, label, description, default);
        entry.keymap = Some(keymap.into());
        entry
    }

    pub fn dropdown(mut self) -> Self {
        self.dropdown = true;
        self
    }

    pub fn out_of_combat_only(mut self) -> Self {
        self.out_of_combat_only = true;
        self
    }
}

/// All options declared by this mod.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OptionSection {
    pub title: String,
    pub tab: OptionsTab,
    pub column: Option<OptionsColumn>,
    pub entries: Vec<OptionEntry>,
}

/// Ground-projected 3D decal sprite kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GroundDecalKind {
    TrailRing,
    MoveTarget,
}

/// Host-evaluated run condition gating entry into a registered WASM system.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SystemRunCondition(pub u32);

impl SystemRunCondition {
    pub const ALWAYS: Self = Self(1 << 0);
    pub const EXPLORE_OR_COMBAT: Self = Self(1 << 1);
    pub const ON_SAVE_CAPTURE: Self = Self(1 << 2);
    pub const ON_SAVE_RESTORE: Self = Self(1 << 3);
}

/// Non-reflected host capabilities & multi-mod conflict coordinators requested by a WASM system.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CapabilityFlags(pub u32);

impl CapabilityFlags {
    pub const EMPTY: Self = Self(0);
    pub const INPUT: Self = Self(1 << 0);
    pub const OBJECTS: Self = Self(1 << 1);
    pub const TABLES: Self = Self(1 << 2);
    pub const EVENTS: Self = Self(1 << 3);
    pub const CAMERA_DIRECTOR: Self = Self(1 << 4);
    pub const HUD: Self = Self(1 << 5);
    pub const ACTIONS: Self = Self(1 << 6);
    pub const OPTIONS_READ: Self = Self(1 << 7);
    pub const OPTIONS_WRITE: Self = Self(1 << 8);
    pub const SCALEFORM: Self = Self(1 << 9);
    pub const WORLD_DRAW: Self = Self(1 << 10);
    pub const SHARED_STATE: Self = Self(1 << 11);
    pub const COMBAT_QUERY: Self = Self(1 << 12);
    pub const HOOKS: Self = Self(1 << 13);

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl std::ops::BitOr for CapabilityFlags {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl std::ops::BitOrAssign for CapabilityFlags {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

/// Declarative registration of a named ECS system belonging to this mod.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemSpec {
    pub name: String,
    pub stage: ModStage,
    pub condition: SystemRunCondition,
    pub read_resources: Vec<String>,
    pub read_components: Vec<String>,
    pub capabilities: CapabilityFlags,
}

impl SystemSpec {
    pub fn new(name: impl Into<String>, stage: ModStage) -> Self {
        Self {
            name: name.into(),
            stage,
            condition: SystemRunCondition::ALWAYS,
            read_resources: Vec::new(),
            read_components: Vec::new(),
            capabilities: CapabilityFlags::EMPTY,
        }
    }

    pub fn with_condition(mut self, condition: SystemRunCondition) -> Self {
        self.condition = condition;
        self
    }

    pub fn read_resource(mut self, type_path: impl Into<String>) -> Self {
        self.read_resources.push(type_path.into());
        self
    }

    pub fn read_component(mut self, type_path: impl Into<String>) -> Self {
        self.read_components.push(type_path.into());
        self
    }

    /// Declares read access to a typed reflected engine resource ([`crate::engine::EcsResource`]).
    pub fn read_res<T: crate::engine::EcsResource>(self) -> Self {
        self.read_resource(T::TYPE_PATH)
    }

    /// Declares read access to a typed reflected engine component ([`crate::engine::EcsComponent`]).
    pub fn read_comp<T: crate::engine::EcsComponent>(self) -> Self {
        self.read_component(T::TYPE_PATH)
    }

    pub fn with_capabilities(mut self, capabilities: CapabilityFlags) -> Self {
        self.capabilities |= capabilities;
        self
    }

    pub fn with_input(self) -> Self {
        self.with_capabilities(CapabilityFlags::INPUT)
    }

    pub fn with_objects(self) -> Self {
        self.with_capabilities(CapabilityFlags::OBJECTS)
    }

    pub fn with_tables(self) -> Self {
        self.with_capabilities(CapabilityFlags::TABLES)
    }

    pub fn with_events(self) -> Self {
        self.with_capabilities(CapabilityFlags::EVENTS)
    }

    pub fn with_camera(self) -> Self {
        self.with_capabilities(CapabilityFlags::CAMERA_DIRECTOR)
    }

    pub fn with_hud(self) -> Self {
        self.with_capabilities(CapabilityFlags::HUD)
    }

    pub fn with_actions(self) -> Self {
        self.with_capabilities(CapabilityFlags::ACTIONS)
    }

    pub fn with_options_read(self) -> Self {
        self.with_capabilities(CapabilityFlags::OPTIONS_READ)
    }

    pub fn with_options_write(self) -> Self {
        self.with_capabilities(CapabilityFlags::OPTIONS_WRITE)
    }

    pub fn with_scaleform(self) -> Self {
        self.with_capabilities(CapabilityFlags::SCALEFORM)
    }

    pub fn with_world_draw(self) -> Self {
        self.with_capabilities(CapabilityFlags::WORLD_DRAW)
    }

    pub fn with_shared_state(self) -> Self {
        self.with_capabilities(CapabilityFlags::SHARED_STATE)
    }

    pub fn with_combat_query(self) -> Self {
        self.with_capabilities(CapabilityFlags::COMBAT_QUERY)
    }

    pub fn with_hooks(self) -> Self {
        self.with_capabilities(CapabilityFlags::HOOKS)
    }
}

/// Typed gameplay events bridged from `paragon-core` and `paragon-plugin`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamageDealtEvent {
    pub attacker: u32,
    pub target: u32,
    pub amount: f32,
    pub damage_type: i32,
    pub ability_id: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpellCastEvent {
    pub caster: u32,
    pub ability: i32,
    pub target: Option<u32>,
    pub location: Option<Vec3>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectAppliedEvent {
    pub holder: u32,
    pub creator: u32,
    pub effect_id: i32,
    pub effect_type: i32,
    pub duration_type: i32,
    pub duration: f32,
    pub ability_id: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectRemovedEvent {
    pub holder: u32,
    pub creator: u32,
    pub effect_id: i32,
    pub effect_type: i32,
    pub ability_id: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CreatureDiedEvent {
    pub creature: u32,
    pub killer: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandEndedEvent {
    pub object_id: u32,
    pub kind: i32,
    pub status: i32,
    pub ability: i32,
    pub target: u32,
    pub player_issued: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CooldownStartedEvent {
    pub creature: u32,
    pub ability: i32,
    pub item_tag: String,
    pub duration: f32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AreaChangedEvent {
    pub previous_area: Option<u32>,
    pub area: u32,
    pub area_tag: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CombatStateChangedEvent {
    pub in_combat: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogueLineEvent {
    pub speaker: u32,
    pub text: String,
}

/// Where a queued command originated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandSource {
    Player,
    Script,
    Engine,
}

/// Decision returned by a synchronous command gate ([`crate::ParagonWasmMod::on_command_gate`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CommandDecision {
    #[default]
    Allow,
    Block,
    HoldConjure,
}

/// Ability metadata resolved from `abi_base.gda` + creature state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AbilityInfo {
    pub id: i32,
    pub name: String,
    pub ability_type: i32,
    pub use_type: i32,
    pub is_sustained: bool,
    pub is_modal_active: bool,
    pub conjure_anim: i32,
    pub conjure_loops: i32,
    pub flags: i32,
}

/// All four Dragon Age property values for one `properties.gda` row (`base`, `modifier`, `total`, `current`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PropertyValues {
    pub base: f32,
    pub modifier: f32,
    pub total: f32,
    pub current: f32,
}

/// Evaluates melee or ranged approach reach for an attacker against a target.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AttackApproach {
    pub ranged: bool,
    pub in_reach: bool,
    pub line_of_sight: bool,
    pub strike_distance: f32,
    pub straight_distance: f32,
    pub walk_needed: f32,
}

/// Navmesh pathfinding result in Dragon Age world coordinates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PathResult {
    pub reachable: bool,
    pub waypoints: Vec<Vec3>,
    pub length: f32,
}

/// Context passed synchronously to [`crate::ParagonWasmMod::on_command_gate`].
#[derive(Clone, Debug, PartialEq)]
pub struct CommandGateRequest {
    pub object: u32,
    pub command_kind: i32,
    pub source: CommandSource,
    pub ability: Option<AbilityInfo>,
    pub ranged: bool,
    pub target: u32,
    pub target_location: Option<Vec3>,
    pub wait_seconds: f32,
    pub approach: Option<AttackApproach>,
}

/// Context passed synchronously to [`crate::ParagonWasmMod::on_effect_apply`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectGateRequest {
    pub holder: u32,
    pub creator: u32,
    pub effect_type: i32,
    pub duration_type: i32,
    pub duration_secs: f32,
    pub ability_id: i32,
    /// First script float (`script.float[0]`): damage/heal amount for `TYPE_DAMAGE` / `TYPE_HEAL`.
    pub amount: f32,
    /// First script int (`script.int[0]`): damage type for `TYPE_DAMAGE`, property/param for others.
    pub param_int: i32,
}

/// Decision returned by a synchronous effect gate ([`crate::ParagonWasmMod::on_effect_apply`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum EffectDecision {
    #[default]
    Allow,
    Block,
    Modify {
        amount: Option<f32>,
        duration_secs: Option<f32>,
    },
}

/// Timing of an object's currently executing front command sub-action (`Orders::sub_actions`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ActiveStepTiming {
    pub step_kind: u32,
    pub spent_ms: i32,
    pub length_ms: i32,
    pub uninterruptible: bool,
}

impl ActiveStepTiming {
    pub fn remaining_ms(self) -> i32 {
        if self.length_ms > 0 {
            (self.length_ms - self.spent_ms).max(0)
        } else {
            0
        }
    }
}

/// Typed value written to an object's `ScriptState::locals` table via [`crate::actions::set_local_var`].
#[derive(Clone, Debug, PartialEq)]
pub enum LocalValue {
    Int(i32),
    Float(f32),
    String(String),
    Object(u32),
}

/// Specification of a gameplay effect applied via [`crate::actions::apply_effect`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EffectSpec {
    pub target: u32,
    pub creator: u32,
    pub effect_type: i32,
    pub duration_type: i32,
    pub duration_secs: f32,
    pub ability_id: i32,
    pub ints: Vec<i32>,
    pub floats: Vec<f32>,
    pub strings: Vec<String>,
}
