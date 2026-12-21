//! Pure deterministic turn-based combat state machine ([`TurnMachine`]).

use std::collections::HashMap;

use paragon_mod_sdk::{AbilityInfo, CommandDecision, CommandSource, Vec3, command};

use crate::core::party_tactics::PartyTactics;
use crate::core::rules::{
    AI_SAFETY_TIMEOUT_SECS, BASE_TURN_MS, FREE_STEP_METERS, OBJECT_ACTION_MS, PLAYER_EXEC_SAFETY_SECS, ability_cost_ms,
    attack_cost_ms, base_turn_budget_ms, damage_multiplier, effective_pace_mps, rollover_cap_ms, speed_multiplier,
};
use crate::core::turn_order::TurnOrder;
use crate::core::types::{
    CreatureSnapshot, MachineDirective, ModSettings, OrderSlot, PartyControl, PendingAction, TurnBudgetView,
    TurnEndReason, TurnPhase,
};

/// Brief unpaused settle window (`DAOTurnBased`'s `settleMs = 400`) after a player action ends
/// so the character finishes decelerating and blends into combat idle before the next order.
const PLAYER_SETTLE_SECS: f32 = 0.45;

/// Minimum interval between repeated refusal floaty messages (`"Not <name>'s turn"`,
/// `"Out of movement"`) so holding WASD or clicking repeatedly never stacks overlapping text
/// (`DAOTurnBased` `TurnMachine::Refuse` 1 s throttle).
const REFUSAL_FLOATY_COOLDOWN_SECS: f32 = 1.0;

/// Floaty colour for command refusals (`DAOTurnBased` `kGrey`).
const REFUSAL_FLOATY_COLOR: u32 = 0xC0C0C0;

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
    walked_this_command_m: f32,
    active_command_kind: i32,
    phase_elapsed_secs: f32,
    ai_idle_secs: f32,
    ai_acted: bool,
    player_manual_pause: bool,
    refusal_floaty_cooldown: f32,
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
            walked_this_command_m: 0.0,
            active_command_kind: 0,
            phase_elapsed_secs: 0.0,
            ai_idle_secs: 0.0,
            ai_acted: false,
            player_manual_pause: false,
            refusal_floaty_cooldown: 0.0,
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
            can_delay: matches!(self.phase, TurnPhase::AwaitingPlayer | TurnPhase::Settling)
                && self.order.can_delay_active(),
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
            self.refusal_floaty_cooldown = 0.0;
        }
    }

    fn emit_refusal_floaty(&mut self, target: u32, text: String, color: u32) {
        if self.refusal_floaty_cooldown <= 0.0 {
            self.refusal_floaty_cooldown = REFUSAL_FLOATY_COOLDOWN_SECS;
            self.directives
                .push(MachineDirective::DisplayFloaty { target, text, color });
        }
    }

    /// Evaluates a command enqueue attempt synchronously from `CommandGate`.
    pub fn evaluate_command(
        &mut self,
        actor: u32,
        cmd_kind: i32,
        source: CommandSource,
        ability_info: Option<&AbilityInfo>,
        ranged_attack: bool,
        target: u32,
    ) -> CommandDecision {
        if !self.in_combat() {
            return CommandDecision::Allow;
        }
        // Harmless visual/bookkeeping/involuntary commands always pass.
        if matches!(
            cmd_kind,
            command::WAIT | command::SHEATHING | command::EQUIP_ITEM | command::UNEQUIP_ITEM | command::EXECUTE_EFFECT
        ) {
            return CommandDecision::Allow;
        }
        // Camera-follow facing turn on the active combatant is free and keeps AwaitingPlayer.
        if cmd_kind == command::TURN && self.active_id() == Some(actor) {
            return CommandDecision::Allow;
        }
        // Sustained toggle OFF is always allowed & free for party members on their turn.
        if cmd_kind == command::USE_ABILITY
            && let Some(info) = ability_info
            && info.is_sustained
            && info.is_modal_active
            && self.active_id() == Some(actor)
        {
            return CommandDecision::Allow;
        }

        // Creatures outside the active turn order (e.g. unengaged ambient creatures or nearby
        // bystanders not yet in combat) keep running normally until they enter combat.
        if !self.order.contains(actor) {
            return CommandDecision::Allow;
        }

        // Only the active combatant may act during combat!
        if self.active_id() != Some(actor) {
            if source == CommandSource::Player {
                let text = self
                    .order
                    .fighter(actor)
                    .map(|f| f.name.trim())
                    .filter(|n| !n.is_empty())
                    .map_or_else(|| "Not their turn".to_owned(), |name| format!("Not {name}'s turn"));
                self.emit_refusal_floaty(actor, text, REFUSAL_FLOATY_COLOR);
            }
            return CommandDecision::Block;
        }

        // During a player-controlled fighter's turn, only allow player orders (block stray tactics,
        // follow scripts, and rules_core auto-attack re-queuing across all player phases).
        if self.is_active_player_controlled() && source == CommandSource::Script {
            return CommandDecision::Block;
        }

        match cmd_kind {
            k if command::is_movement(k) => {
                if self.remaining_ms <= 0 && self.free_step_left_m <= 0.05 {
                    if self.is_active_player_controlled() {
                        self.emit_refusal_floaty(actor, "Out of movement".to_owned(), 0xFF9966);
                    }
                    return CommandDecision::Block;
                }
                self.active_command_kind = cmd_kind;
                self.walked_this_command_m = 0.0;
                if matches!(self.phase, TurnPhase::AwaitingPlayer | TurnPhase::Settling) {
                    self.begin_player_execution();
                } else if self.phase == TurnPhase::AiTurn {
                    self.ai_acted = true;
                }
                CommandDecision::Allow
            }
            command::ATTACK => {
                let cost = attack_cost_ms(ranged_attack);
                self.commit_timed_action(actor, cmd_kind, 0, target, cost, false)
            }
            command::USE_OBJECT | command::INTERACT => {
                self.commit_timed_action(actor, cmd_kind, 0, target, OBJECT_ACTION_MS, false)
            }
            command::USE_ABILITY => {
                let (cost, can_hold_conjure, ab_id) = match ability_info {
                    Some(info) => (
                        ability_cost_ms(info),
                        info.conjure_anim != 0 && info.conjure_loops > 0,
                        info.id,
                    ),
                    None => (1600, false, 0),
                };
                self.commit_timed_action(actor, cmd_kind, ab_id, target, cost, can_hold_conjure)
            }
            _ => {
                if matches!(self.phase, TurnPhase::AwaitingPlayer | TurnPhase::Settling)
                    && source == CommandSource::Player
                {
                    self.active_command_kind = cmd_kind;
                    self.begin_player_execution();
                }
                CommandDecision::Allow
            }
        }
    }

    fn commit_timed_action(
        &mut self,
        actor: u32,
        cmd_kind: i32,
        ability: i32,
        target: u32,
        cost_ms: i32,
        can_hold_conjure: bool,
    ) -> CommandDecision {
        if cost_ms <= 0 {
            return CommandDecision::Allow;
        }
        self.active_command_kind = cmd_kind;
        if matches!(self.phase, TurnPhase::AwaitingPlayer | TurnPhase::Settling) {
            self.begin_player_execution();
        } else if self.phase == TurnPhase::AiTurn {
            self.ai_acted = true;
        }

        if cost_ms <= self.remaining_ms {
            self.remaining_ms -= cost_ms;
            CommandDecision::Allow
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
                CommandDecision::HoldConjure
            } else {
                CommandDecision::Allow
            }
        }
    }

    fn begin_player_execution(&mut self) {
        self.phase = TurnPhase::ExecutingPlayer;
        self.phase_elapsed_secs = 0.0;
        self.walked_this_command_m = 0.0;
        self.player_manual_pause = false;
        self.directives.push(MachineDirective::SetPaused { paused: false });
    }

    /// Notification from the host that `object`'s current command finished/failed/cleared.
    pub fn on_command_ended(&mut self, object: u32, kind: i32) {
        if !self.in_combat() || self.active_id() != Some(object) {
            return;
        }
        if kind == command::WAIT || kind == command::SHEATHING {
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
            TurnPhase::Idle | TurnPhase::AwaitingPlayer | TurnPhase::Settling => {}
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

    /// Player pressed Delay (`Delay` button or keybind).
    pub fn request_delay_turn(&mut self) {
        if !matches!(self.phase, TurnPhase::AwaitingPlayer | TurnPhase::Settling) || !self.order.can_delay_active() {
            return;
        }
        if let Some(id) = self.active_id() {
            self.directives.push(MachineDirective::DisplayFloaty {
                target: id,
                text: "Delayed".to_owned(),
                color: 0xE8C870,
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
        if matches!(
            self.phase,
            TurnPhase::AwaitingPlayer | TurnPhase::ExecutingPlayer | TurnPhase::Settling | TurnPhase::AiTurn
        ) {
            self.player_manual_pause = !self.player_manual_pause;
            self.directives.push(MachineDirective::SetPaused {
                paused: self.player_manual_pause,
            });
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
            }
        }
    }

    /// Main per-frame update driven by live creature snapshots (party + relevant hostiles).
    pub fn tick(&mut self, dt_real_secs: f32, party: &[CreatureSnapshot], hostiles: &[CreatureSnapshot]) {
        self.refusal_floaty_cooldown = (self.refusal_floaty_cooldown - dt_real_secs.max(0.0)).max(0.0);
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
            // Start combat only with hostiles that are actually engaged (`in_combat`), matching
            // mid-combat joins and avoiding pulling unengaged nearby bystanders into the turn order.
            let engaged_hostiles: Vec<&CreatureSnapshot> =
                living_hostiles.iter().copied().filter(|c| c.in_combat).collect();
            if !living_party.is_empty() && !engaged_hostiles.is_empty() {
                let mut participants: Vec<CreatureSnapshot> = living_party.into_iter().cloned().collect();
                participants.extend(engaged_hostiles.into_iter().cloned());
                self.start_combat(participants);
            }
            return;
        }

        // Refresh snapshots & add mid-combat hostile newcomers.
        let mut all_snaps: Vec<CreatureSnapshot> = Vec::with_capacity(party.len() + hostiles.len());
        all_snaps.extend(party.iter().cloned());
        all_snaps.extend(hostiles.iter().cloned());
        self.order.refresh_snapshots(&all_snaps);

        for h in &living_hostiles {
            if h.in_combat && !self.order.contains(h.id) {
                self.order.join_mid_fight((*h).clone());
                self.directives.push(MachineDirective::ClearCommands {
                    creature: h.id,
                    hard: true,
                });
            }
        }

        // Remove dead or vanished fighters.
        let active_removed = self.order.remove_where(|f| {
            !f.last_snapshot.exists || f.last_snapshot.dead || (!f.is_party && !f.last_snapshot.active)
        });

        let any_party_alive = self.order.fighters().iter().any(|f| f.is_party);
        let any_hostile_alive = self.order.fighters().iter().any(|f| !f.is_party);
        if !any_party_alive || !any_hostile_alive {
            self.end_combat();
            return;
        }

        if active_removed {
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

        // Ensure no non-active combatant keeps executing a lingering move/attack/ability command
        // from before combat started or from a previous turn.
        for f in self.order.fighters() {
            if f.id == active.id || f.last_snapshot.conjure_held {
                continue;
            }
            let s = &f.last_snapshot;
            let active_non_idle_cmd = s.current_command != 0
                && !matches!(
                    s.current_command,
                    command::WAIT
                        | command::SHEATHING
                        | command::EQUIP_ITEM
                        | command::UNEQUIP_ITEM
                        | command::EXECUTE_EFFECT
                );
            if s.moving || s.command_queue_len > 0 || active_non_idle_cmd {
                self.directives.push(MachineDirective::ClearCommands {
                    creature: f.id,
                    hard: true,
                });
            }
        }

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
                    self.walked_this_command_m += moved;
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
        } else if self.phase == TurnPhase::AwaitingPlayer {
            self.last_active_pos = Some(snap.position);
        }

        match self.phase {
            TurnPhase::Idle | TurnPhase::AwaitingPlayer => {}
            TurnPhase::ExecutingPlayer => {
                // Stop movement as soon as the bar hits 0 (for pure moves immediately, and for
                // attack/ability approaches once the walker has walked beyond a brief shuffle).
                let is_pure_move = command::is_movement(self.active_command_kind);
                let out_of_budget = self.remaining_ms <= 0 && self.free_step_left_m <= 0.05;
                let overwalked_approach = snap.moving && self.walked_this_command_m > 0.6;
                if out_of_budget && (is_pure_move || overwalked_approach) {
                    self.directives.push(MachineDirective::ClearCommands {
                        creature: active.id,
                        hard: true,
                    });
                    self.phase = TurnPhase::Settling;
                    self.phase_elapsed_secs = 0.0;
                    return;
                }
                // If command finished and creature is idle, settle into standing combat idle.
                let idle = !snap.moving && (snap.current_command == 0 || snap.current_command == command::WAIT);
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
                let busy = snap.moving || (snap.current_command != 0 && snap.current_command != command::WAIT);
                if busy && self.active_command_kind != 0 {
                    self.phase = TurnPhase::ExecutingPlayer;
                    self.phase_elapsed_secs = 0.0;
                    return;
                }
                // Wait for the character to finish decelerating and stand in combat idle, staying unpaused
                // (`DAOTurnBased` `WantsPaused`: world idles on while the player chooses orders).
                let settled = (!snap.moving && self.phase_elapsed_secs >= PLAYER_SETTLE_SECS)
                    || self.phase_elapsed_secs >= PLAYER_SETTLE_SECS * 2.5;
                if settled {
                    if self.remaining_ms > 200 && !self.pending.contains_key(&active.id) {
                        self.phase = TurnPhase::AwaitingPlayer;
                        self.phase_elapsed_secs = 0.0;
                    } else {
                        self.end_active_turn(TurnEndReason::Completed);
                    }
                }
            }
            TurnPhase::AiTurn => {
                if self.remaining_ms <= 0 && !snap.conjure_held {
                    self.directives.push(MachineDirective::ClearCommands {
                        creature: active.id,
                        hard: true,
                    });
                    self.end_active_turn(TurnEndReason::Completed);
                    return;
                }
                let idle = !snap.moving && (snap.current_command == 0 || snap.current_command == command::WAIT);
                if idle {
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
        // Clear all fighters' queued real-time commands before starting turn 1 (everyone idles naturally).
        for f in self.order.fighters() {
            self.directives.push(MachineDirective::ClearCommands {
                creature: f.id,
                hard: true,
            });
        }
        self.start_active_turn();
    }

    fn start_active_turn(&mut self) {
        let Some(active) = self.order.active().cloned() else {
            self.end_combat();
            return;
        };
        let snap = &active.last_snapshot;
        let base_ms = base_turn_budget_ms(active.tactics_rank);

        // Disabled creatures skip their turn cleanly and age their debuffs by one full turn.
        if snap.disabled {
            self.directives.push(MachineDirective::DisplayFloaty {
                target: active.id,
                text: "Incapacitated".to_owned(),
                color: 0xFF8866,
            });
            self.directives.push(MachineDirective::AdvanceCreatureEffectsMs {
                creature: active.id,
                ms: base_ms as u32,
            });
            self.end_active_turn(TurnEndReason::Disabled);
            return;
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
        self.walked_this_command_m = 0.0;
        self.active_command_kind = 0;
        self.phase_elapsed_secs = 0.0;
        self.ai_idle_secs = 0.0;
        self.ai_acted = false;
        self.player_manual_pause = false;
        self.refusal_floaty_cooldown = 0.0;

        // Assign the active fighter to its own effect clock while keeping everyone idling naturally.
        for f in self.order.fighters() {
            let is_active = f.id == active.id;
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
                self.pending.insert(active.id, pend);
                self.end_active_turn(TurnEndReason::Completed);
                return;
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
            self.phase = if snap.moving {
                TurnPhase::Settling
            } else {
                TurnPhase::AwaitingPlayer
            };
            // Keep the world running while the player chooses orders (`DAOTurnBased` `WantsPaused`:
            // characters breathe/idle naturally and WASD movement works immediately).
            self.directives.push(MachineDirective::SetPaused { paused: false });
        } else {
            self.phase = TurnPhase::AiTurn;
            self.directives.push(MachineDirective::SetPaused { paused: false });
            self.directives.push(MachineDirective::PokeAi { creature: active.id });
        }
    }

    fn end_active_turn(&mut self, reason: TurnEndReason) {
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
            let keeping_conjure = self.pending.get(&active.id).is_some_and(|p| p.held_conjure);
            if !keeping_conjure {
                self.directives.push(MachineDirective::ClearCommands {
                    creature: active.id,
                    hard: true,
                });
            }
        }

        let new_round = self.order.advance();
        if new_round {
            // Advance shared/area effects (AoEs, glyphs, etc.) by one round (4.0 s).
            self.directives.push(MachineDirective::AdvanceSharedEffectsMs {
                ms: BASE_TURN_MS as u32,
            });
        }
        self.start_active_turn();
    }

    fn end_combat(&mut self) {
        for f in self.order.fighters() {
            self.directives.push(MachineDirective::FreezeAnimation {
                creature: f.id,
                frozen: false,
            });
            self.directives.push(MachineDirective::SetOwnClock {
                creature: f.id,
                own: false,
            });
            self.directives
                .push(MachineDirective::ReleaseConjure { creature: f.id });
        }
        self.phase = TurnPhase::Idle;
        self.player_manual_pause = false;
        self.refusal_floaty_cooldown = 0.0;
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
