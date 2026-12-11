//! Pure deterministic turn-based combat state machine ([`TurnMachine`]).

use std::collections::{HashMap, HashSet};

use paragon_plugin::combat::AbilityInfo;
use paragon_plugin::hooks::{CommandDecision, CommandSource};
use paragon_plugin::prelude::{CreatureSnapshot, Vec3};

use crate::core::party_tactics::PartyTactics;
use crate::core::rules::{
    AI_SAFETY_TIMEOUT_SECS, BASE_TURN_MS, FREE_STEP_METERS, OBJECT_ACTION_MS, PLAYER_EXEC_SAFETY_SECS, ability_cost_ms,
    attack_cost_ms, base_turn_budget_ms, damage_multiplier, effective_pace_mps, rollover_cap_ms, speed_multiplier,
};
use crate::core::turn_order::TurnOrder;
use crate::core::types::{
    MachineDirective, ModSettings, OrderSlot, PartyControl, PendingAction, TurnBudgetView, TurnEndReason, TurnPhase,
};

/// Command type IDs matching `script.ldf` / `paragon_core::game::commands`.
const CMD_ATTACK: i32 = 1;
const CMD_MOVE_TO_LOCATION: i32 = 2;
const CMD_WAIT: i32 = 13;
const CMD_USE_OBJECT: i32 = 19;
const CMD_MOVE_TO_OBJECT: i32 = 21;
const CMD_USE_ABILITY: i32 = 25;
const CMD_MOVE_TO_MULTI: i32 = 26;
const CMD_EQUIP: i32 = 29;
const CMD_UNEQUIP: i32 = 30;
const CMD_SHEATHE: i32 = 39;

/// Brief unpaused settle window (`DAOTurnBased`'s `settleMs = 400`) after a player action ends
/// so the character finishes decelerating and blends into combat idle before pausing for the next order.
const PLAYER_SETTLE_SECS: f32 = 0.45;

/// Read-only result of evaluating a command before all gates have accepted it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandCheck {
    pub decision: CommandDecision,
    pub out_of_movement: bool,
}

/// Complete state of a turn-based encounter, driven by world snapshots and command gate callbacks.
#[derive(Debug)]
pub struct TurnMachine {
    pub settings: ModSettings,
    pub order: TurnOrder,
    pub party_tactics: PartyTactics,
    phase: TurnPhase,
    total_ms: i32,
    remaining_ms: i32,
    carry_in_ms: i32,
    free_step_left_m: f32,
    pace_mps: f32,
    last_active_pos: Option<Vec3>,
    active_command_kind: i32,
    phase_elapsed_secs: f32,
    ai_idle_secs: f32,
    ai_acted: bool,
    turn_acted: bool,
    player_manual_pause: bool,
    pending: HashMap<u32, PendingAction>,
    directives: Vec<MachineDirective>,
}

impl Default for TurnMachine {
    fn default() -> Self {
        Self::new(0xDA07_0B5D_1234_5678)
    }
}

impl TurnMachine {
    pub fn new(seed: u64) -> Self {
        Self {
            settings: ModSettings::default(),
            order: TurnOrder::new(seed),
            party_tactics: PartyTactics::default(),
            phase: TurnPhase::Idle,
            total_ms: BASE_TURN_MS,
            remaining_ms: BASE_TURN_MS,
            carry_in_ms: 0,
            free_step_left_m: FREE_STEP_METERS,
            pace_mps: 4.66,
            last_active_pos: None,
            active_command_kind: 0,
            phase_elapsed_secs: 0.0,
            ai_idle_secs: 0.0,
            ai_acted: false,
            turn_acted: false,
            player_manual_pause: false,
            pending: HashMap::new(),
            directives: Vec::new(),
        }
    }

    pub fn in_combat(&self) -> bool {
        self.phase != TurnPhase::Idle
    }

    pub fn phase(&self) -> TurnPhase {
        self.phase
    }

    pub fn active_id(&self) -> Option<u32> {
        self.order.active_id()
    }

    pub fn is_active_player_controlled(&self) -> bool {
        let Some(f) = self.order.active() else {
            return false;
        };
        f.is_party
            && self
                .party_tactics
                .effective_control(&f.tag, f.is_hero, self.settings.party_control)
                == PartyControl::Manual
    }

    fn can_delay_active(&self) -> bool {
        matches!(self.phase, TurnPhase::AwaitingPlayer | TurnPhase::Settling)
            && self.order.can_delay_active()
            && !self.turn_acted
            && self.remaining_ms == self.total_ms
            && self.free_step_left_m >= FREE_STEP_METERS - 1e-3
            && self.active_id().is_none_or(|id| !self.pending.contains_key(&id))
    }

    pub fn budget_view(&self) -> Option<TurnBudgetView> {
        if !self.in_combat() {
            return None;
        }
        let active = self.order.active()?;
        let pending_owed_ms = self.pending.get(&active.id).map_or(0, |p| p.owed_ms);
        Some(TurnBudgetView {
            active_id: active.id,
            round: self.order.round,
            phase: self.phase,
            total_ms: self.total_ms,
            remaining_ms: self.remaining_ms.max(0),
            carry_in_ms: self.carry_in_ms,
            rollover_cap_ms: rollover_cap_ms(active.tactics_rank),
            free_step_left_m: self.free_step_left_m.max(0.0),
            pace_mps: self.pace_mps,
            can_delay: self.can_delay_active(),
            player_paused: self.player_manual_pause,
            pending_owed_ms,
        })
    }

    pub fn upcoming_slots(&self, max_slots: usize) -> Vec<OrderSlot> {
        self.order.upcoming_slots(max_slots)
    }

    pub fn pending_action(&self, creature_id: u32) -> Option<PendingAction> {
        self.pending.get(&creature_id).copied()
    }

    pub fn take_directives(&mut self) -> Vec<MachineDirective> {
        std::mem::take(&mut self.directives)
    }

    /// Updates mod settings live (adjusting speed/damage multipliers immediately if in combat).
    pub fn apply_settings(&mut self, settings: ModSettings) {
        let was_enabled = self.settings.enabled;
        self.settings = settings;
        if self.in_combat() {
            if !settings.enabled && was_enabled {
                self.end_combat();
            } else {
                self.directives.push(MachineDirective::SetSpeedMultiplier {
                    speed: Some(speed_multiplier(settings.fight_speed_index)),
                });
                self.directives.push(MachineDirective::SetDamageMultiplier {
                    mult: damage_multiplier(settings.damage_scale_index),
                });
            }
        }
    }

    /// Resets encounter state cleanly when a saved game loads or area unloads.
    pub fn reset_for_load(&mut self) {
        if self.in_combat() {
            self.end_combat();
        } else {
            self.order.clear();
            self.pending.clear();
        }
    }

    /// Evaluates a command enqueue attempt without mutating turn state (safe to call while
    /// later [`paragon_plugin::hooks::CommandGate`]s may still veto the command).
    pub fn check_command(
        &self,
        actor: u32,
        cmd_kind: i32,
        source: CommandSource,
        ability_info: Option<&AbilityInfo>,
        ranged_attack: bool,
    ) -> CommandCheck {
        let allow = CommandCheck {
            decision: CommandDecision::Allow,
            out_of_movement: false,
        };
        let block = CommandCheck {
            decision: CommandDecision::Block,
            out_of_movement: false,
        };
        if !self.in_combat() {
            return allow;
        }
        // Harmless visual/bookkeeping commands always pass.
        if matches!(cmd_kind, CMD_WAIT | CMD_SHEATHE | CMD_EQUIP | CMD_UNEQUIP) {
            return allow;
        }
        if self.phase == TurnPhase::Advancing {
            return block;
        }
        // Sustained toggle OFF is always allowed & free for party members on their turn.
        if cmd_kind == CMD_USE_ABILITY
            && let Some(info) = ability_info
            && info.is_sustained
            && info.is_modal_active
            && self.active_id() == Some(actor)
        {
            return allow;
        }

        // Only the active combatant may act during combat!
        if self.active_id() != Some(actor) {
            return block;
        }

        // During player's turn, only allow player orders (block stray tactics/follow scripts unless
        // already in AiTurn).
        if matches!(self.phase, TurnPhase::AwaitingPlayer | TurnPhase::Settling) && source == CommandSource::Script {
            return block;
        }

        match cmd_kind {
            CMD_MOVE_TO_LOCATION | CMD_MOVE_TO_OBJECT | CMD_MOVE_TO_MULTI => {
                if self.pending.contains_key(&actor) || (self.remaining_ms <= 0 && self.free_step_left_m <= 0.05) {
                    return CommandCheck {
                        decision: CommandDecision::Block,
                        out_of_movement: true,
                    };
                }
                allow
            }
            CMD_ATTACK => self.check_timed_action(actor, attack_cost_ms(ranged_attack), false),
            CMD_USE_OBJECT => self.check_timed_action(actor, OBJECT_ACTION_MS, false),
            CMD_USE_ABILITY => {
                let (cost, can_hold_conjure) = match ability_info {
                    Some(info) => (ability_cost_ms(info), info.conjure_anim != 0 && info.conjure_loops > 0),
                    None => (1600, false),
                };
                self.check_timed_action(actor, cost, can_hold_conjure)
            }
            _ => allow,
        }
    }

    fn check_timed_action(&self, actor: u32, cost_ms: i32, can_hold_conjure: bool) -> CommandCheck {
        if cost_ms <= 0 {
            return CommandCheck {
                decision: CommandDecision::Allow,
                out_of_movement: false,
            };
        }
        // Once the turn's budget is exhausted (or an overflowing action is already pending), block
        // follow-up timed actions rather than allowing unbounded chained attacks/abilities.
        if self.remaining_ms <= 0 || self.pending.contains_key(&actor) {
            return CommandCheck {
                decision: CommandDecision::Block,
                out_of_movement: false,
            };
        }
        let decision = if cost_ms > self.remaining_ms && can_hold_conjure {
            CommandDecision::HoldConjure
        } else {
            CommandDecision::Allow
        };
        CommandCheck {
            decision,
            out_of_movement: false,
        }
    }

    /// Emits user-visible feedback when a movement command is blocked for lacking movement budget.
    pub fn notify_out_of_movement(&mut self, actor: u32) {
        self.directives.push(MachineDirective::DisplayFloaty {
            target: actor,
            text: "Out of movement".to_owned(),
            color: 0xFF9966,
        });
    }

    /// Commits turn-budget, phase, and pending-debt changes for a command accepted by all gates.
    pub fn commit_command(
        &mut self,
        actor: u32,
        cmd_kind: i32,
        source: CommandSource,
        ability_info: Option<&AbilityInfo>,
        ranged_attack: bool,
        target: u32,
    ) {
        if !self.in_combat() || self.phase == TurnPhase::Advancing {
            return;
        }
        if matches!(cmd_kind, CMD_WAIT | CMD_SHEATHE | CMD_EQUIP | CMD_UNEQUIP) {
            return;
        }
        if cmd_kind == CMD_USE_ABILITY
            && let Some(info) = ability_info
            && info.is_sustained
            && info.is_modal_active
            && self.active_id() == Some(actor)
        {
            return;
        }
        if self.active_id() != Some(actor) {
            return;
        }

        match cmd_kind {
            CMD_MOVE_TO_LOCATION | CMD_MOVE_TO_OBJECT | CMD_MOVE_TO_MULTI => {
                self.active_command_kind = cmd_kind;
                self.turn_acted = true;
                if matches!(self.phase, TurnPhase::AwaitingPlayer | TurnPhase::Settling) {
                    self.begin_player_execution();
                } else if self.phase == TurnPhase::AiTurn {
                    self.ai_acted = true;
                }
            }
            CMD_ATTACK => {
                let cost = attack_cost_ms(ranged_attack);
                self.commit_timed_action(actor, cmd_kind, 0, target, cost, false);
            }
            CMD_USE_OBJECT => {
                self.commit_timed_action(actor, cmd_kind, 0, target, OBJECT_ACTION_MS, false);
            }
            CMD_USE_ABILITY => {
                let (cost, can_hold_conjure, ab_id) = match ability_info {
                    Some(info) => (
                        ability_cost_ms(info),
                        info.conjure_anim != 0 && info.conjure_loops > 0,
                        info.id,
                    ),
                    None => (1600, false, 0),
                };
                self.commit_timed_action(actor, cmd_kind, ab_id, target, cost, can_hold_conjure);
            }
            _ => {
                if matches!(self.phase, TurnPhase::AwaitingPlayer | TurnPhase::Settling)
                    && source == CommandSource::Player
                {
                    self.active_command_kind = cmd_kind;
                    self.turn_acted = true;
                    self.begin_player_execution();
                }
            }
        }
    }

    /// Evaluates and immediately commits a command enqueue attempt (convenience helper for single-gate callers/tests).
    pub fn evaluate_command(
        &mut self,
        actor: u32,
        cmd_kind: i32,
        source: CommandSource,
        ability_info: Option<&AbilityInfo>,
        ranged_attack: bool,
        target: u32,
    ) -> CommandDecision {
        let check = self.check_command(actor, cmd_kind, source, ability_info, ranged_attack);
        if check.out_of_movement {
            self.notify_out_of_movement(actor);
        }
        if check.decision != CommandDecision::Block {
            self.commit_command(actor, cmd_kind, source, ability_info, ranged_attack, target);
        }
        check.decision
    }

    fn commit_timed_action(
        &mut self,
        actor: u32,
        cmd_kind: i32,
        ability: i32,
        target: u32,
        cost_ms: i32,
        can_hold_conjure: bool,
    ) {
        if cost_ms <= 0 {
            return;
        }
        self.active_command_kind = cmd_kind;
        self.turn_acted = true;
        if matches!(self.phase, TurnPhase::AwaitingPlayer | TurnPhase::Settling) {
            self.begin_player_execution();
        } else if self.phase == TurnPhase::AiTurn {
            self.ai_acted = true;
        }

        if cost_ms <= self.remaining_ms {
            self.remaining_ms -= cost_ms;
        } else {
            let owed = cost_ms - self.remaining_ms.max(0);
            self.remaining_ms = 0;
            let hold = can_hold_conjure && owed > 0;
            self.pending.insert(
                actor,
                PendingAction {
                    command_kind: cmd_kind,
                    ability,
                    target,
                    owed_ms: owed,
                    held_conjure: hold,
                },
            );
            if hold {
                self.directives.push(MachineDirective::DisplayFloaty {
                    target: actor,
                    text: format!("Conjuring ({:.1}s next turn)", owed as f32 / 1000.0),
                    color: 0x88CCFF,
                });
            }
        }
    }

    fn begin_player_execution(&mut self) {
        self.phase = TurnPhase::ExecutingPlayer;
        self.phase_elapsed_secs = 0.0;
        self.player_manual_pause = false;
        self.directives.push(MachineDirective::SetPaused { paused: false });
    }

    /// Notification from the host that `object`'s current command finished/failed/cleared.
    pub fn on_command_ended(&mut self, object: u32, kind: i32) {
        if !self.in_combat() || self.active_id() != Some(object) {
            return;
        }
        if kind == CMD_WAIT || kind == CMD_SHEATHE {
            return;
        }
        self.active_command_kind = 0;
        match self.phase {
            TurnPhase::ExecutingPlayer => {
                // Let the character finish decelerating and blend into combat idle before pausing
                // (`DAOTurnBased`'s `StepSettling` / `settleMs`).
                self.phase = TurnPhase::Settling;
                self.phase_elapsed_secs = 0.0;
            }
            TurnPhase::AiTurn => {
                if self.remaining_ms <= 250 || self.pending.contains_key(&object) {
                    self.end_active_turn(TurnEndReason::Completed);
                } else {
                    // Let AI pick a follow-up action if it still has plenty of time left.
                    self.ai_idle_secs = 0.0;
                    self.directives.push(MachineDirective::PokeAi { creature: object });
                }
            }
            TurnPhase::Idle | TurnPhase::AwaitingPlayer | TurnPhase::Settling | TurnPhase::Advancing => {}
        }
    }

    /// Player pressed End Turn (`Enter` or HUD button).
    pub fn request_end_turn(&mut self) {
        if !self.in_combat() {
            return;
        }
        if matches!(
            self.phase,
            TurnPhase::AwaitingPlayer | TurnPhase::ExecutingPlayer | TurnPhase::Settling
        ) {
            if let Some(id) = self.active_id() {
                self.directives.push(MachineDirective::ClearCommands {
                    creature: id,
                    hard: true,
                });
            }
            self.end_active_turn(TurnEndReason::Voluntary);
        }
    }

    /// Player pressed Delay (`Delay` button or keybind). Only available before spending any of the
    /// active turn's budget, preserving any rollover carried into this turn.
    pub fn request_delay_turn(&mut self) {
        if !self.can_delay_active() {
            return;
        }
        if let Some(f) = self.order.active_mut() {
            f.carry_ms = self.carry_in_ms;
        }
        if let Some(id) = self.active_id() {
            self.directives.push(MachineDirective::DisplayFloaty {
                target: id,
                text: "Delayed".to_owned(),
                color: 0xE8C870,
            });
            self.directives.push(MachineDirective::FreezeAnimation {
                creature: id,
                frozen: true,
            });
            self.directives.push(MachineDirective::SetOwnClock {
                creature: id,
                own: false,
            });
        }
        if self.order.delay_active() {
            self.start_active_turn();
        }
    }

    /// Player pressed Space while `ModPauseGate` is active during combat.
    pub fn toggle_player_pause(&mut self) {
        if !self.in_combat() {
            return;
        }
        match self.phase {
            TurnPhase::AwaitingPlayer => {
                // Already paused waiting for orders.
            }
            TurnPhase::ExecutingPlayer | TurnPhase::Settling | TurnPhase::AiTurn => {
                self.player_manual_pause = !self.player_manual_pause;
                self.directives.push(MachineDirective::SetPaused {
                    paused: self.player_manual_pause,
                });
            }
            TurnPhase::Idle | TurnPhase::Advancing => {}
        }
    }

    /// Toggles Manual/Tactics for a companion card clicked in the Turn Order Bar.
    pub fn toggle_companion_control(&mut self, creature_id: u32) {
        let Some(f) = self.order.fighter(creature_id) else {
            return;
        };
        if !f.is_party || f.is_hero {
            return;
        }
        let tag = f.tag.clone();
        let next = self.party_tactics.toggle(&tag, false, self.settings.party_control);
        let label = match next {
            PartyControl::Manual => "Manual",
            PartyControl::Tactics => "Tactics",
        };
        self.directives.push(MachineDirective::DisplayFloaty {
            target: creature_id,
            text: label.to_owned(),
            color: 0xE8D080,
        });
        // If toggled on the currently active companion while awaiting player, switch immediately!
        if self.active_id() == Some(creature_id) {
            if next == PartyControl::Tactics && matches!(self.phase, TurnPhase::AwaitingPlayer | TurnPhase::Settling) {
                self.phase = TurnPhase::AiTurn;
                self.phase_elapsed_secs = 0.0;
                self.ai_idle_secs = 0.0;
                self.ai_acted = false;
                self.directives.push(MachineDirective::SetPaused { paused: false });
                self.directives.push(MachineDirective::PokeAi { creature: creature_id });
            } else if next == PartyControl::Manual && self.phase == TurnPhase::AiTurn {
                self.phase = TurnPhase::AwaitingPlayer;
                self.phase_elapsed_secs = 0.0;
                self.directives
                    .push(MachineDirective::SelectControlled { creature: creature_id });
                self.directives.push(MachineDirective::SetPaused { paused: true });
            }
        }
    }

    /// Main per-frame update driven by live creature snapshots (party + relevant hostiles).
    pub fn tick(&mut self, dt_real_secs: f32, party: &[CreatureSnapshot], hostiles: &[CreatureSnapshot]) {
        if !self.settings.enabled {
            if self.in_combat() {
                self.end_combat();
            }
            return;
        }

        let living_party: Vec<&CreatureSnapshot> = party.iter().filter(|c| c.exists && !c.dead).collect();
        let living_hostiles: Vec<&CreatureSnapshot> =
            hostiles.iter().filter(|c| c.exists && c.active && !c.dead).collect();

        if !self.in_combat() {
            // Start combat as soon as any party member or hostile is actively in combat.
            let combat_engaged =
                living_party.iter().any(|c| c.in_combat) || living_hostiles.iter().any(|c| c.in_combat);
            if combat_engaged && !living_party.is_empty() && !living_hostiles.is_empty() {
                let mut participants: Vec<CreatureSnapshot> = living_party.into_iter().cloned().collect();
                participants.extend(living_hostiles.into_iter().cloned());
                self.start_combat(participants);
            }
            return;
        }

        // Refresh snapshots for existing combatants.
        let mut all_snaps: Vec<CreatureSnapshot> = Vec::with_capacity(party.len() + hostiles.len());
        all_snaps.extend(party.iter().cloned());
        all_snaps.extend(hostiles.iter().cloned());
        self.order.refresh_snapshots(&all_snaps);

        // Reconcile the roster against current living party/hostile snapshots so dead, despawned,
        // inactive, out-of-area, or newly friendly fighters are removed immediately.
        let living_party_ids: HashSet<u32> = living_party.iter().map(|c| c.id).collect();
        let living_hostile_ids: HashSet<u32> = living_hostiles.iter().map(|c| c.id).collect();
        let removal = self.order.remove_where(|f| {
            if f.is_party {
                !living_party_ids.contains(&f.id)
            } else {
                !living_hostile_ids.contains(&f.id)
            }
        });
        for id in removal.removed_ids {
            self.release_fighter_state(id);
        }

        let has_party = self.order.fighters().iter().any(|f| f.is_party) || !living_party.is_empty();
        let has_hostiles =
            self.order.fighters().iter().any(|f| !f.is_party) || living_hostiles.iter().any(|h| h.in_combat);
        if !has_party || !has_hostiles {
            self.end_combat();
            return;
        }

        if removal.new_round {
            self.directives.push(MachineDirective::AdvanceSharedEffectsMs {
                ms: BASE_TURN_MS as u32,
            });
        }

        // Admit revived/new party members and newly engaged hostiles into the ongoing encounter.
        for p in &living_party {
            if !self.order.contains(p.id) {
                self.order.join_mid_fight((*p).clone());
                self.directives.push(MachineDirective::FreezeAnimation {
                    creature: p.id,
                    frozen: true,
                });
                self.directives.push(MachineDirective::ClearCommands {
                    creature: p.id,
                    hard: true,
                });
            }
        }
        for h in &living_hostiles {
            if h.in_combat && !self.order.contains(h.id) {
                self.order.join_mid_fight((*h).clone());
                self.directives.push(MachineDirective::FreezeAnimation {
                    creature: h.id,
                    frozen: true,
                });
                self.directives.push(MachineDirective::ClearCommands {
                    creature: h.id,
                    hard: true,
                });
            }
        }

        if removal.active_removed || self.phase == TurnPhase::Advancing {
            self.start_active_turn();
            return;
        }

        if self.player_manual_pause {
            return;
        }

        // Update active fighter's live pace and meter distance walked.
        let Some(active) = self.order.active().cloned() else {
            return;
        };
        let snap = &active.last_snapshot;
        self.pace_mps = effective_pace_mps(snap.combat_speed, &snap.movement_effects);

        if matches!(
            self.phase,
            TurnPhase::ExecutingPlayer | TurnPhase::Settling | TurnPhase::AiTurn
        ) {
            if self.phase != TurnPhase::Settling
                && let Some(prev_pos) = self.last_active_pos
            {
                let dx = snap.position.x - prev_pos.x;
                let dy = snap.position.y - prev_pos.y;
                let moved = (dx * dx + dy * dy).sqrt();
                if moved > 0.005 && moved < 25.0 {
                    let from_free = moved.min(self.free_step_left_m.max(0.0));
                    self.free_step_left_m = (self.free_step_left_m - from_free).max(0.0);
                    let paid = (moved - from_free).max(0.0);
                    if paid > 0.001 {
                        let cost_ms = ((paid / self.pace_mps.max(0.5)) * 1000.0).round() as i32;
                        self.remaining_ms = (self.remaining_ms - cost_ms).max(0);
                    }
                }
            }
            self.last_active_pos = Some(snap.position);
            self.phase_elapsed_secs += dt_real_secs;
        }

        match self.phase {
            TurnPhase::Idle | TurnPhase::AwaitingPlayer | TurnPhase::Advancing => {}
            TurnPhase::ExecutingPlayer => {
                // Stop movement as soon as the bar hits 0, then settle cleanly into combat idle.
                let is_pure_move = matches!(
                    self.active_command_kind,
                    CMD_MOVE_TO_LOCATION | CMD_MOVE_TO_OBJECT | CMD_MOVE_TO_MULTI
                );
                if is_pure_move && self.remaining_ms <= 0 && self.free_step_left_m <= 0.05 {
                    self.directives.push(MachineDirective::ClearCommands {
                        creature: active.id,
                        hard: true,
                    });
                    self.phase = TurnPhase::Settling;
                    self.phase_elapsed_secs = 0.0;
                    return;
                }
                // If command finished and creature is idle, settle into standing combat idle before pausing.
                let idle = !snap.moving && (snap.current_command == 0 || snap.current_command == CMD_WAIT);
                if idle && self.phase_elapsed_secs > 0.15 {
                    self.phase = TurnPhase::Settling;
                    self.phase_elapsed_secs = 0.0;
                    return;
                }
                if self.phase_elapsed_secs >= PLAYER_EXEC_SAFETY_SECS {
                    self.directives.push(MachineDirective::ClearCommands {
                        creature: active.id,
                        hard: true,
                    });
                    self.end_active_turn(TurnEndReason::TimedOut);
                }
            }
            TurnPhase::Settling => {
                // If the player started another command mid-settle, resume executing immediately.
                let busy = snap.moving || (snap.current_command != 0 && snap.current_command != CMD_WAIT);
                if busy && self.active_command_kind != 0 {
                    self.phase = TurnPhase::ExecutingPlayer;
                    self.phase_elapsed_secs = 0.0;
                    return;
                }
                // Wait for the character to finish decelerating and stand in combat idle before pausing.
                let settled = (!snap.moving && self.phase_elapsed_secs >= PLAYER_SETTLE_SECS)
                    || self.phase_elapsed_secs >= PLAYER_SETTLE_SECS * 2.5;
                if settled {
                    if self.remaining_ms > 200 && !self.pending.contains_key(&active.id) {
                        self.phase = TurnPhase::AwaitingPlayer;
                        self.phase_elapsed_secs = 0.0;
                        self.directives.push(MachineDirective::SetPaused { paused: true });
                    } else {
                        self.end_active_turn(TurnEndReason::Completed);
                    }
                }
            }
            TurnPhase::AiTurn => {
                let effective_cmd = if snap.current_command != 0 {
                    snap.current_command
                } else {
                    self.active_command_kind
                };
                let is_pure_move = matches!(
                    effective_cmd,
                    CMD_MOVE_TO_LOCATION | CMD_MOVE_TO_OBJECT | CMD_MOVE_TO_MULTI
                );
                // Only cut pure movement short when the bar hits 0; let an admitted attack/ability
                // finish executing while `check_command` blocks any follow-up actions.
                if is_pure_move && self.remaining_ms <= 0 && self.free_step_left_m <= 0.05 {
                    self.directives.push(MachineDirective::ClearCommands {
                        creature: active.id,
                        hard: true,
                    });
                    self.end_active_turn(TurnEndReason::Completed);
                    return;
                }
                let idle = !snap.moving
                    && (snap.current_command == 0 || snap.current_command == CMD_WAIT)
                    && snap.command_queue_len == 0;
                if idle {
                    if self.remaining_ms <= 0 && !snap.conjure_held {
                        self.end_active_turn(TurnEndReason::Completed);
                        return;
                    }
                    self.ai_idle_secs += dt_real_secs;
                    if self.ai_acted && self.ai_idle_secs >= 0.45 {
                        self.end_active_turn(TurnEndReason::Voluntary);
                        return;
                    }
                    if !self.ai_acted && self.ai_idle_secs >= 1.2 {
                        self.end_active_turn(TurnEndReason::Voluntary);
                        return;
                    }
                } else {
                    self.ai_idle_secs = 0.0;
                    self.ai_acted = true;
                }
                if self.phase_elapsed_secs >= AI_SAFETY_TIMEOUT_SECS {
                    self.directives.push(MachineDirective::ClearCommands {
                        creature: active.id,
                        hard: true,
                    });
                    self.end_active_turn(TurnEndReason::TimedOut);
                }
            }
        }
    }

    fn start_combat(&mut self, participants: Vec<CreatureSnapshot>) {
        self.pending.clear();
        self.order.start_fight(participants);
        self.directives.push(MachineDirective::HoldEffects { held: true });
        self.directives
            .push(MachineDirective::SuppressPauseBanner { suppress: true });
        self.directives
            .push(MachineDirective::SuppressScriptPause { suppress: true });
        self.directives
            .push(MachineDirective::InterceptPauseKey { intercept: true });
        self.directives.push(MachineDirective::SetSpeedMultiplier {
            speed: Some(speed_multiplier(self.settings.fight_speed_index)),
        });
        self.directives.push(MachineDirective::SetDamageMultiplier {
            mult: damage_multiplier(self.settings.damage_scale_index),
        });
        // Freeze & clear all fighters before starting turn 1.
        for f in self.order.fighters() {
            self.directives.push(MachineDirective::ClearCommands {
                creature: f.id,
                hard: true,
            });
            self.directives.push(MachineDirective::FreezeAnimation {
                creature: f.id,
                frozen: true,
            });
        }
        self.start_active_turn();
    }

    fn start_active_turn(&mut self) {
        let max_skips = self.order.len();
        let mut skips = 0usize;

        loop {
            let Some(active) = self.order.active().cloned() else {
                self.end_combat();
                return;
            };

            // Bound synchronous advancement to one full pass through the turn order so an
            // all-incapacitated encounter yields to the host to apply effect advances and refresh
            // snapshots instead of recursing unboundedly.
            if skips >= max_skips {
                self.phase = TurnPhase::Advancing;
                self.phase_elapsed_secs = 0.0;
                self.player_manual_pause = false;
                self.directives.push(MachineDirective::SetPaused { paused: false });
                return;
            }

            let snap = &active.last_snapshot;
            let base_ms = base_turn_budget_ms(active.tactics_rank);

            // Disabled creatures skip their turn cleanly and age their debuffs by one full turn.
            if snap.disabled {
                skips += 1;
                self.directives.push(MachineDirective::DisplayFloaty {
                    target: active.id,
                    text: "Incapacitated".to_owned(),
                    color: 0xFF8866,
                });
                self.directives.push(MachineDirective::AdvanceCreatureEffectsMs {
                    creature: active.id,
                    ms: base_ms as u32,
                });
                self.finish_active_turn(TurnEndReason::Disabled);
                continue;
            }

            let cap = rollover_cap_ms(active.tactics_rank);
            let carry = active.carry_ms.clamp(0, cap);
            if let Some(f) = self.order.active_mut() {
                f.carry_ms = 0;
            }

            self.carry_in_ms = carry;
            self.total_ms = base_ms + carry;
            self.remaining_ms = self.total_ms;
            self.free_step_left_m = FREE_STEP_METERS;
            self.pace_mps = effective_pace_mps(snap.combat_speed, &snap.movement_effects);
            self.last_active_pos = Some(snap.position);
            self.active_command_kind = 0;
            self.phase_elapsed_secs = 0.0;
            self.ai_idle_secs = 0.0;
            self.ai_acted = false;
            self.turn_acted = false;
            self.player_manual_pause = false;

            // Unfreeze active fighter, freeze everyone else.
            for f in self.order.fighters() {
                let is_active = f.id == active.id;
                self.directives.push(MachineDirective::FreezeAnimation {
                    creature: f.id,
                    frozen: !is_active,
                });
                self.directives.push(MachineDirective::SetOwnClock {
                    creature: f.id,
                    own: is_active,
                });
            }

            if self.settings.camera_follow {
                self.directives
                    .push(MachineDirective::FocusCamera { creature: active.id });
            }

            // Pay off any pending overflow action owed from last turn.
            if let Some(mut pend) = self.pending.remove(&active.id) {
                let pay = pend.owed_ms.min(self.remaining_ms);
                self.remaining_ms -= pay;
                pend.owed_ms -= pay;
                if pend.owed_ms > 0 {
                    // Still owes more time into next turn!
                    skips += 1;
                    self.pending.insert(active.id, pend);
                    self.finish_active_turn(TurnEndReason::Completed);
                    continue;
                }
                if pend.held_conjure {
                    self.directives
                        .push(MachineDirective::ReleaseConjure { creature: active.id });
                    self.phase = if self.is_active_player_controlled() {
                        TurnPhase::ExecutingPlayer
                    } else {
                        TurnPhase::AiTurn
                    };
                    self.directives.push(MachineDirective::SetPaused { paused: false });
                    return;
                }
            }

            if self.is_active_player_controlled() {
                self.directives
                    .push(MachineDirective::SelectControlled { creature: active.id });
                if snap.moving {
                    self.phase = TurnPhase::Settling;
                    self.directives.push(MachineDirective::SetPaused { paused: false });
                } else {
                    self.phase = TurnPhase::AwaitingPlayer;
                    self.directives.push(MachineDirective::SetPaused { paused: true });
                }
            } else {
                self.phase = TurnPhase::AiTurn;
                self.directives.push(MachineDirective::SetPaused { paused: false });
                self.directives.push(MachineDirective::PokeAi { creature: active.id });
            }
            return;
        }
    }

    fn finish_active_turn(&mut self, reason: TurnEndReason) {
        if let Some(active) = self.order.active().cloned() {
            let base_ms = base_turn_budget_ms(active.tactics_rank);
            if reason.grants_rollover() {
                let cap = rollover_cap_ms(active.tactics_rank);
                let carry = self.remaining_ms.clamp(0, cap);
                if let Some(f) = self.order.active_mut() {
                    f.carry_ms = carry;
                }
            } else if let Some(f) = self.order.active_mut() {
                f.carry_ms = 0;
            }
            if reason != TurnEndReason::Disabled {
                self.directives.push(MachineDirective::AdvanceCreatureEffectsMs {
                    creature: active.id,
                    ms: base_ms as u32,
                });
            }
            self.directives.push(MachineDirective::SetOwnClock {
                creature: active.id,
                own: false,
            });
            self.directives.push(MachineDirective::FreezeAnimation {
                creature: active.id,
                frozen: true,
            });
        }

        let new_round = self.order.advance();
        if new_round {
            // Advance shared/area effects (AoEs, glyphs, etc.) by one round (4.0 s).
            self.directives.push(MachineDirective::AdvanceSharedEffectsMs {
                ms: BASE_TURN_MS as u32,
            });
        }
    }

    fn end_active_turn(&mut self, reason: TurnEndReason) {
        self.finish_active_turn(reason);
        self.start_active_turn();
    }

    fn release_fighter_state(&mut self, id: u32) {
        self.pending.remove(&id);
        self.directives.push(MachineDirective::FreezeAnimation {
            creature: id,
            frozen: false,
        });
        self.directives.push(MachineDirective::SetOwnClock {
            creature: id,
            own: false,
        });
        self.directives.push(MachineDirective::ReleaseConjure { creature: id });
    }

    fn end_combat(&mut self) {
        let survivor_ids: Vec<u32> = self.order.fighters().iter().map(|f| f.id).collect();
        for id in survivor_ids {
            self.release_fighter_state(id);
        }
        self.phase = TurnPhase::Idle;
        self.player_manual_pause = false;
        self.turn_acted = false;
        self.order.clear();
        self.pending.clear();
        self.directives.push(MachineDirective::HoldEffects { held: false });
        self.directives.push(MachineDirective::ReleaseCamera);
        self.directives.push(MachineDirective::SetPaused { paused: false });
        self.directives
            .push(MachineDirective::SuppressPauseBanner { suppress: false });
        self.directives
            .push(MachineDirective::SuppressScriptPause { suppress: false });
        self.directives
            .push(MachineDirective::InterceptPauseKey { intercept: false });
        self.directives
            .push(MachineDirective::SetSpeedMultiplier { speed: None });
        self.directives
            .push(MachineDirective::SetDamageMultiplier { mult: 1.0 });
    }
}
