//! Gameplay hooks, Bevy event messages, and save lifecycle conditions for Paragon mods.

use std::collections::{BTreeMap, BTreeSet};

use bevy_ecs::message::Message;
use bevy_ecs::resource::Resource;
use bevy_ecs::system::Res;
use paragon_math::math::Vec3;

pub use paragon_core::modding::{
    CommandDecision, CommandEndedRecord, CommandGate, CommandSource, CooldownSetRecord, CreatureDiedRecord,
    DamageDealtRecord, EffectAppliedRecord, EffectClockControl, EffectRemovedRecord, ModCoreEvents, ModHooks,
    ScriptCallDecision, ScriptCommandInterceptor, SpellCastRecord,
};

/// Bevy message emitted whenever any object's current command completes, fails, or is cleared.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandEnded {
    pub object: u32,
    pub kind: i32,
    pub status: i32,
    pub ability: i32,
    pub target: u32,
    pub player_issued: bool,
}

impl From<CommandEndedRecord> for CommandEnded {
    fn from(r: CommandEndedRecord) -> Self {
        Self {
            object: r.object,
            kind: r.kind,
            status: r.status,
            ability: r.ability,
            target: r.target,
            player_issued: r.player_issued,
        }
    }
}

/// Bevy message emitted whenever the engine or a script starts or resets a creature's cooldown.
#[derive(Message, Clone, Debug, PartialEq)]
pub struct CooldownStarted {
    pub creature: u32,
    pub ability: i32,
    pub item_tag: String,
    pub duration: f32,
}

impl From<CooldownSetRecord> for CooldownStarted {
    fn from(r: CooldownSetRecord) -> Self {
        Self {
            creature: r.creature,
            ability: r.ability,
            item_tag: r.item_tag,
            duration: r.duration,
        }
    }
}

/// Bevy message emitted when a saved game finishes loading or a new campaign begins.
#[derive(Message, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GameLoaded;

/// Bevy message emitted when the player presses the game's pause key while [`ModPauseGate`] is active.
#[derive(Message, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PauseKeyPressed;

/// Bevy message emitted whenever a mod-registered keybinding action fires through `ActionKeys` + `InputModes`.
#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub struct ModKeyActionFired {
    pub action: String,
}

/// Bevy message emitted when a damage effect is applied to an object.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct DamageDealt {
    pub attacker: u32,
    pub target: u32,
    pub amount: f32,
    pub damage_type: i32,
    pub ability_id: i32,
}

impl From<DamageDealtRecord> for DamageDealt {
    fn from(r: DamageDealtRecord) -> Self {
        Self {
            attacker: r.attacker,
            target: r.target,
            amount: r.amount,
            damage_type: r.damage_type,
            ability_id: r.ability_id,
        }
    }
}

/// Bevy message emitted when a creature begins using an ability or casting a spell.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct SpellCast {
    pub caster: u32,
    pub ability: i32,
    pub target: Option<u32>,
    pub location: Option<Vec3>,
}

impl From<SpellCastRecord> for SpellCast {
    fn from(r: SpellCastRecord) -> Self {
        Self {
            caster: r.caster,
            ability: r.ability,
            target: r.target,
            location: r.location,
        }
    }
}

/// Bevy message emitted when an effect is applied to an object.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct EffectApplied {
    pub holder: u32,
    pub creator: u32,
    pub effect_id: i32,
    pub effect_type: i32,
    pub duration_type: i32,
    pub duration: f32,
    pub ability_id: i32,
}

impl From<EffectAppliedRecord> for EffectApplied {
    fn from(r: EffectAppliedRecord) -> Self {
        Self {
            holder: r.holder,
            creator: r.creator,
            effect_id: r.effect_id,
            effect_type: r.effect_type,
            duration_type: r.duration_type,
            duration: r.duration,
            ability_id: r.ability_id,
        }
    }
}

/// Bevy message emitted when an active effect is removed or expires on an object.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectRemoved {
    pub holder: u32,
    pub creator: u32,
    pub effect_id: i32,
    pub effect_type: i32,
    pub ability_id: i32,
}

impl From<EffectRemovedRecord> for EffectRemoved {
    fn from(r: EffectRemovedRecord) -> Self {
        Self {
            holder: r.holder,
            creator: r.creator,
            effect_id: r.effect_id,
            effect_type: r.effect_type,
            ability_id: r.ability_id,
        }
    }
}

/// Bevy message emitted when a creature finishes dying (`EVENT_TYPE_DEATH`).
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CreatureDied {
    pub creature: u32,
    pub killer: u32,
}

impl From<CreatureDiedRecord> for CreatureDied {
    fn from(r: CreatureDiedRecord) -> Self {
        Self {
            creature: r.creature,
            killer: r.killer,
        }
    }
}

/// Bevy message emitted when the hero enters a different area.
#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub struct AreaChanged {
    pub previous_area: Option<u32>,
    pub area: u32,
    pub area_tag: String,
}

/// Bevy message emitted when a dialogue line begins speaking.
#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub struct DialogueLine {
    pub speaker: u32,
    pub text: String,
}

/// Bevy message emitted when the party enters or leaves combat mode.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CombatStateChanged {
    pub in_combat: bool,
}

/// Currently held mod custom keybinding actions (refreshed every frame by `ActionKeys` + `InputModes`).
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct ModHeldActions {
    held: BTreeSet<String>,
}

impl ModHeldActions {
    pub fn set_held(&mut self, actions: impl IntoIterator<Item = String>) {
        self.held.clear();
        self.held.extend(actions);
    }

    pub fn is_held(&self, action: &str) -> bool {
        self.held.contains(action)
    }

    pub fn held(&self) -> &BTreeSet<String> {
        &self.held
    }
}

/// Composable pause-key interceptor registry. Multiple mods can register intercept requests by mod ID without
/// overwriting each other.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct ModPauseGate {
    pub intercept_pause_key: bool,
    interceptors: BTreeSet<String>,
}

impl ModPauseGate {
    /// Enables or disables pause-key interception for `mod_id`.
    pub fn set_intercept(&mut self, mod_id: impl Into<String>, intercept: bool) {
        let id = mod_id.into();
        if intercept {
            self.interceptors.insert(id);
        } else {
            self.interceptors.remove(&id);
        }
        self.intercept_pause_key = !self.interceptors.is_empty();
    }

    /// True if any mod is currently intercepting the pause key.
    pub fn is_intercepted(&self) -> bool {
        self.intercept_pause_key || !self.interceptors.is_empty()
    }
}

/// Composable world & animation speed override registry. Multiple mods can register prioritized speed multipliers
/// (`lower priority wins`, or multiplicative composition via [`Self::multiplier`]).
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct ModSpeedOverride {
    multiplier: Option<f32>,
    layers: BTreeMap<(i32, String), f32>,
}

impl ModSpeedOverride {
    /// Sets a default-layer speed multiplier clamped to `[0.1, 8.0]`, or `None` to clear it.
    pub fn set(&mut self, speed: Option<f32>) {
        self.multiplier = speed.filter(|v| v.is_finite() && *v > 0.0).map(|v| v.clamp(0.1, 8.0));
    }

    /// Sets or clears a keyed, prioritized speed override for `mod_id`.
    pub fn set_for(&mut self, mod_id: impl Into<String>, priority: i32, speed: Option<f32>) {
        let id = mod_id.into();
        self.layers.retain(|(_, existing_id), _| existing_id != &id);
        if let Some(v) = speed.filter(|v| v.is_finite() && *v > 0.0) {
            self.layers.insert((priority, id), v.clamp(0.1, 8.0));
        }
    }

    pub fn clear(&mut self) {
        self.multiplier = None;
        self.layers.clear();
    }

    /// Effective speed multiplier (highest-priority keyed layer, else legacy default layer, else `1.0`).
    pub fn multiplier(&self) -> f32 {
        if let Some((_, &v)) = self.layers.iter().next() {
            return v;
        }
        self.multiplier.unwrap_or(1.0)
    }

    pub fn is_active(&self) -> bool {
        !self.layers.is_empty() || self.multiplier.is_some()
    }
}

/// Composable HUD visibility overrides keyed by mod ID.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct ModHudOverrides {
    /// Legacy global flag; combined with [`Self::pause_indicator_suppressors`].
    pub suppress_pause_indicator: bool,
    pause_indicator_suppressors: BTreeSet<String>,
    hud_hiders: BTreeSet<String>,
}

impl ModHudOverrides {
    /// Suppresses or restores the vanilla `PauseIndicator_mc` banner for `mod_id`.
    pub fn set_suppress_pause_indicator(&mut self, mod_id: impl Into<String>, suppress: bool) {
        let id = mod_id.into();
        if suppress {
            self.pause_indicator_suppressors.insert(id);
        } else {
            self.pause_indicator_suppressors.remove(&id);
        }
        self.suppress_pause_indicator = !self.pause_indicator_suppressors.is_empty();
    }

    /// True if any mod currently suppresses the vanilla pause indicator.
    pub fn is_pause_indicator_suppressed(&self) -> bool {
        self.suppress_pause_indicator || !self.pause_indicator_suppressors.is_empty()
    }

    /// Hides or restores all vanilla HUD movies and `is_hud: true` mod movies for `mod_id` (e.g., Photo Cam).
    pub fn set_hide_hud(&mut self, mod_id: impl Into<String>, hide: bool) {
        let id = mod_id.into();
        if hide {
            self.hud_hiders.insert(id);
        } else {
            self.hud_hiders.remove(&id);
        }
    }

    /// True if any mod currently requests hiding the HUD.
    pub fn is_hud_hidden(&self) -> bool {
        !self.hud_hiders.is_empty()
    }
}

/// Host-driven lifecycle flags for [`crate::ModStage::OnSaveCapture`] and
/// [`crate::ModStage::OnSaveRestore`].
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModSaveLifecycle {
    pub capturing: bool,
    pub restoring: bool,
}

/// Run condition for systems registered in [`crate::ModStage::OnSaveCapture`].
pub fn on_save_capture(lifecycle: Option<Res<ModSaveLifecycle>>) -> bool {
    lifecycle.is_some_and(|l| l.capturing)
}

/// Run condition for systems registered in [`crate::ModStage::OnSaveRestore`].
pub fn on_save_restore(lifecycle: Option<Res<ModSaveLifecycle>>) -> bool {
    lifecycle.is_some_and(|l| l.restoring)
}
