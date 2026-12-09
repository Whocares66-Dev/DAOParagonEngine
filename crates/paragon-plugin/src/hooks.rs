//! Gameplay hooks, Bevy event messages, and save lifecycle conditions for Paragon mods.

use bevy_ecs::message::Message;
use bevy_ecs::resource::Resource;
use bevy_ecs::system::Res;

pub use paragon_core::modding::{
    CommandDecision, CommandEndedRecord, CommandGate, CommandSource, CooldownSetRecord, EffectClockControl,
    ModCoreEvents, ModHooks,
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

/// Bevy message emitted when the player presses the game's pause key while [`ModPauseGate::intercept_pause_key`]
/// is enabled.
#[derive(Message, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PauseKeyPressed;

/// Allows a mod to intercept the player's pause key (`Space` / `TogglePause`) so it can manage
/// combat pausing cleanly without fighting the engine's default toggle.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModPauseGate {
    pub intercept_pause_key: bool,
}

/// Allows a mod to scale world & animation playback speed cleanly (e.g., 0.5x–3x turn-based fight
/// speed) while cooperating with the engine's own `TimeScale` (such as deathblow slow-motion).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct ModSpeedOverride {
    multiplier: Option<f32>,
}

impl ModSpeedOverride {
    /// Sets a speed multiplier clamped to `[0.1, 8.0]`, or `None` to restore normal speed.
    pub fn set(&mut self, speed: Option<f32>) {
        self.multiplier = speed.filter(|v| v.is_finite() && *v > 0.0).map(|v| v.clamp(0.1, 8.0));
    }

    pub fn clear(&mut self) {
        self.multiplier = None;
    }

    pub fn multiplier(&self) -> f32 {
        self.multiplier.unwrap_or(1.0)
    }

    pub fn is_active(&self) -> bool {
        self.multiplier.is_some()
    }
}

/// Clean overrides for vanilla HUD elements so mods never need to patch Scaleform SWFs.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModHudOverrides {
    /// Suppresses the vanilla `PauseIndicator_mc` / pause border banner while still allowing the
    /// engine clock to pause.
    pub suppress_pause_indicator: bool,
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
