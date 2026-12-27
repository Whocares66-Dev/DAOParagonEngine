//! Core data types shared between the pure turn-based state machine and the Bevy ECS plugin.

use paragon_mod_sdk::Vec3;

/// Running cooldown snapshot on a creature (assembled from reflected `Abilities`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunningCooldownInfo {
    pub ability: i32,
    pub item_tag: String,
    pub remaining: f32,
    pub total: f32,
}

/// Movement rate modifier effects standing on a creature (assembled from reflected `Effects`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MovementEffectValues {
    pub rates: Vec<f32>,
    pub debuffs: Vec<f32>,
}

/// Read-only snapshot of a creature's combat, stats, and command state assembled from reflected ECS components.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CreatureSnapshot {
    pub id: u32,
    pub name: String,
    pub tag: String,
    pub hero: bool,
    pub in_party: bool,
    pub exists: bool,
    pub active: bool,
    pub dead: bool,
    pub hostile: bool,
    pub in_combat: bool,
    pub rank: i32,
    pub dexterity: f32,
    pub combat_speed: f32,
    pub health_current: f32,
    pub health_total: f32,
    pub energy_current: f32,
    pub energy_total: f32,
    pub energy_reserved: f32,
    pub is_mage: bool,
    pub tactics_rank: i32,
    pub survival_rank: i32,
    pub position: Vec3,
    pub moving: bool,
    pub current_command: i32,
    pub command_queue_len: usize,
    pub attack_target: Option<u32>,
    pub disabled: bool,
    pub disabled_remaining_secs: f32,
    pub movement_effects: MovementEffectValues,
    pub running_cooldowns: Vec<RunningCooldownInfo>,
    pub conjure_held: bool,
    /// Precomputed plain weapon attack cost in ms (`0` falls back to default melee/ranged cost).
    pub attack_cost_ms: i32,
    /// Whether the creature currently holds a mage staff in its main hand.
    pub has_staff: bool,
    /// Active sustained modal ability holding this creature in `EXECUTE_EFFECT` (e.g. Captivating
    /// Song, Feign Death), detected via `DAOTurnBased`'s 4-part `OwnModeAtItsCommand` rule.
    pub own_mode_ability: Option<i32>,
}

impl CreatureSnapshot {
    /// Whether the creature is currently executing or queuing a command, or physically walking.
    pub fn is_busy(&self) -> bool {
        self.moving || self.current_command != 0 || self.command_queue_len > 0
    }
}

/// Weapon category for character sheet formatting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WeaponKind {
    #[default]
    None,
    Melee,
    Ranged,
    Magic,
}

/// Property row with live creature values for the turnorder character sheet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SheetPropertyValue {
    pub id: i32,
    pub label: String,
    pub precision: i32,
    pub ui_mapping: i32,
    pub total: f32,
    pub modifier: f32,
    pub current: f32,
}

/// Full dynamically-read creature stat sheet facts assembled from reflected ECS + 2DA tables.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CreatureSheetFacts {
    pub id: u32,
    pub name: String,
    pub level: i32,
    pub rank: i32,
    pub is_mage: bool,
    pub energy_word: String,
    pub crit_word: String,
    pub penetration_word: String,
    pub classes: Vec<(String, String)>,
    pub properties: Vec<SheetPropertyValue>,
    pub main_hand_kind: WeaponKind,
    pub off_hand_kind: WeaponKind,
}

/// Whether companions follow player commands or their tactics slots during combat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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
    /// Fallen party members stay in the turn order marked `down` so they can be revived mid-fight.
    pub down: bool,
    pub last_snapshot: CreatureSnapshot,
}

impl Fighter {
    pub fn from_snapshot(snap: CreatureSnapshot, initiative: i32, tactics_rank: i32) -> Self {
        let down = snap.dead;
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
            down,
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
    /// Active fighter is player-controlled and waiting for orders.
    AwaitingPlayer,
    /// Active player fighter is executing an ordered move/attack/ability (or action-owned effect).
    ExecutingPlayer,
    /// Active player fighter's action just ended; world runs briefly (`400 ms`) before pausing/awaiting.
    Settling,
    /// Active AI or tactics-controlled fighter is taking its turn.
    AiTurn,
    /// Fight temporarily suspended during a mid-combat conversation, cutscene, or movie.
    Suspended,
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
    /// Fighter was stunned/paralyzed/asleep/knocked down or held by another's grab and skipped.
    Disabled,
    /// Fighter froze its multi-turn grab/overwhelm at the end of its bar (`DAOTurnBased` issue 119).
    Frozen,
    /// Fighter died or left the area.
    Gone,
    /// Safety timeout on an unresponsive AI turn (or repeated failed AI actions).
    TimedOut,
}

impl TurnEndReason {
    /// Rollover carries ONLY when a fighter ended its own turn cleanly — never when skipped,
    /// stunned, dead, delayed, frozen, or timed out (exact `DAOTurnBased` rule).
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
    SetPaused {
        paused: bool,
    },
    SelectControlled {
        creature: u32,
    },
    FocusCamera {
        creature: u32,
    },
    ReleaseCamera,
    ClearCommands {
        creature: u32,
        hard: bool,
    },
    PokeAi {
        creature: u32,
    },
    FreezeAnimation {
        creature: u32,
        frozen: bool,
    },
    HoldEffects {
        held: bool,
    },
    SetOwnClock {
        creature: u32,
        own: bool,
    },
    AdvanceSharedEffectsMs {
        ms: u32,
    },
    AdvanceCreatureEffectsMs {
        creature: u32,
        ms: u32,
    },
    ReleaseConjure {
        creature: u32,
    },
    SetCooldown {
        creature: u32,
        ability: i32,
        item_tag: String,
        remaining_secs: f32,
        total_secs: f32,
    },
    RemoveEffectType {
        creature: u32,
        effect_type: i32,
    },
    DisplayFloaty {
        target: u32,
        text: String,
        color: u32,
    },
    SetSpeedMultiplier {
        speed: Option<f32>,
    },
    SetDamageMultiplier {
        mult: f32,
    },
    InterceptPauseKey {
        intercept: bool,
    },
    SuppressPauseBanner {
        suppress: bool,
    },
    SuppressScriptPause {
        suppress: bool,
    },
}
