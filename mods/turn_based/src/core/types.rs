//! Core data types shared between the pure turn-based state machine and the Bevy ECS plugin.

use paragon_plugin::prelude::{CreatureSnapshot, Vec3};
use serde::{Deserialize, Serialize};

/// Whether companions follow player commands or their tactics slots during combat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartyControl {
    /// Player controls every party member manually on their turns.
    #[default]
    Manual,
    /// Companions run their DAO tactics scripts on their turns; hero stays manual.
    Tactics,
}

/// User-configurable mod settings synchronized with `ModOptionsRegistry`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModSettings {
    pub enabled: bool,
    /// Index into `SPEED_CHOICES` (`0.5x`, `1x`, `1.5x`, `2x`, `3x`).
    pub fight_speed_index: usize,
    /// Index into `DAMAGE_CHOICES` (`1x`, `1.25x`, `1.5x`, `2x`, `3x`).
    pub damage_scale_index: usize,
    pub party_control: PartyControl,
    pub camera_follow: bool,
}

impl Default for ModSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            fight_speed_index: 1,  // 1x
            damage_scale_index: 0, // 1x
            party_control: PartyControl::Manual,
            camera_follow: true,
        }
    }
}

/// One combatant tracked in the turn order.
#[derive(Clone, Debug, PartialEq)]
pub struct Fighter {
    pub id: u32,
    pub name: String,
    pub tag: String,
    pub is_party: bool,
    pub is_hero: bool,
    pub initiative: i32,
    pub tactics_rank: i32,
    pub carry_ms: i32,
    pub delayed_this_round: bool,
    pub last_snapshot: CreatureSnapshot,
}

impl Fighter {
    pub fn from_snapshot(snap: CreatureSnapshot, initiative: i32, tactics_rank: i32) -> Self {
        Self {
            id: snap.id,
            name: snap.name.clone(),
            tag: snap.tag.clone(),
            is_party: snap.in_party,
            is_hero: snap.hero,
            initiative,
            tactics_rank,
            carry_ms: 0,
            delayed_this_round: false,
            last_snapshot: snap,
        }
    }
}

/// Current phase of the turn-based combat state machine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TurnPhase {
    /// Out of combat (or mod disabled): real-time exploration runs untouched.
    #[default]
    Idle,
    /// Active fighter is player-controlled and waiting for orders (world paused).
    AwaitingPlayer,
    /// Active player fighter is executing an ordered move/attack/ability (world unpaused).
    ExecutingPlayer,
    /// Active player fighter's action just ended; world runs briefly (`450 ms`, matching `DAOTurnBased`'s
    /// `settleMs`) so the character finishes decelerating and blends into combat idle before pausing.
    Settling,
    /// Active AI or tactics-controlled fighter is taking its turn (world unpaused).
    AiTurn,
    /// All fighters in one pass through the turn order were incapacitated (or spent their turn on
    /// pending debt); world runs unpaused for one host tick to apply queued effect advances and
    /// refresh snapshots before trying the next turn.
    Advancing,
}

/// Reason a fighter's turn ended, governing rollover eligibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnEndReason {
    /// Player clicked End Turn / pressed Enter, or AI finished voluntarily.
    Voluntary,
    /// Fighter spent its full bar or completed its turn normally.
    Completed,
    /// Fighter chose Delay to move to the end of the current round.
    Delayed,
    /// Fighter was stunned/paralyzed/asleep/knocked down and skipped.
    Disabled,
    /// Fighter died or left the area.
    Gone,
    /// Safety timeout on an unresponsive AI turn.
    TimedOut,
}

impl TurnEndReason {
    /// Rollover carries ONLY when a fighter ended its own turn cleanly — never when skipped,
    /// stunned, dead, delayed, or timed out (exact `DAOTurnBased` rule).
    pub const fn grants_rollover(self) -> bool {
        matches!(self, Self::Voluntary | Self::Completed)
    }
}

/// An action whose cost overflowed the fighter's remaining bar and owes time into the next turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingAction {
    pub command_kind: i32,
    pub ability: i32,
    pub target: u32,
    pub owed_ms: i32,
    pub held_conjure: bool,
}

/// One visual slot in the Turn Order Bar (either a fighter card or a round divider).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderSlot {
    Fighter { id: u32, is_active: bool },
    RoundDivider { round: u32 },
}

/// Snapshot of the active turn's time & movement budget for HUD rendering.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TurnBudgetView {
    pub active_id: u32,
    pub round: u32,
    pub phase: TurnPhase,
    pub total_ms: i32,
    pub remaining_ms: i32,
    pub carry_in_ms: i32,
    pub rollover_cap_ms: i32,
    pub free_step_left_m: f32,
    pub pace_mps: f32,
    pub can_delay: bool,
    pub player_paused: bool,
    pub pending_owed_ms: i32,
}

impl TurnBudgetView {
    pub fn remaining_secs(self) -> f32 {
        (self.remaining_ms.max(0) as f32) / 1000.0
    }

    pub fn total_secs(self) -> f32 {
        (self.total_ms.max(1) as f32) / 1000.0
    }

    pub fn remaining_meters(self) -> f32 {
        self.free_step_left_m.max(0.0) + self.remaining_secs() * self.pace_mps.max(0.1)
    }
}

/// Live hover preview readout computed from the cursor + navmesh pathfinder.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HoverPreview {
    pub active: bool,
    pub label: String,
    pub distance_m: f32,
    pub cost_ms: i32,
    pub affordable: bool,
    pub reachable: bool,
    pub overflows: bool,
    pub waypoints: Vec<Vec3>,
    pub target_pos: Option<Vec3>,
    pub target_radius: f32,
}

/// Side-effect directive emitted by [`super::machine::TurnMachine`] for the Bevy plugin layer.
#[derive(Clone, Debug, PartialEq)]
pub enum MachineDirective {
    SetPaused { paused: bool },
    SelectControlled { creature: u32 },
    FocusCamera { creature: u32 },
    ReleaseCamera,
    ClearCommands { creature: u32, hard: bool },
    PokeAi { creature: u32 },
    FreezeAnimation { creature: u32, frozen: bool },
    HoldEffects { held: bool },
    SetOwnClock { creature: u32, own: bool },
    AdvanceSharedEffectsMs { ms: u32 },
    AdvanceCreatureEffectsMs { creature: u32, ms: u32 },
    ReleaseConjure { creature: u32 },
    DisplayFloaty { target: u32, text: String, color: u32 },
    SetSpeedMultiplier { speed: Option<f32> },
    SetDamageMultiplier { mult: f32 },
    InterceptPauseKey { intercept: bool },
    SuppressPauseBanner { suppress: bool },
    SuppressScriptPause { suppress: bool },
}
