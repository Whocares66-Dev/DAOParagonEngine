//! Pure deterministic turn-based combat state machine ([`TurnMachine`]), ported from `DAOTurnBased`.

use std::collections::HashMap;

use paragon_mod_sdk::engine::GameMode;
use paragon_mod_sdk::{AbilityInfo, CommandDecision, CommandSource, Vec3, command};

use crate::core::party_tactics::PartyTactics;
use crate::core::rules::{
    AI_FOLLOW_UP_SECS, AI_MAX_ACTION_SECS, AI_MAX_TURN_SECS, AI_THINK_SECS, BASE_TURN_MS, CMD_RESULT_CLEARED,
    CMD_RESULT_SUCCESS, FREE_STEP_METERS, HOLDING_EFFECT_TYPES, INSTANT_ABILITY_MS, OBJECT_ACTION_MS,
    OWN_EFFECT_STEP_MS, SETTLE_SECS, ability_cost_ms, attack_cost_ms, damage_multiplier, did_nothing_status,
    effective_pace_mps, is_involuntary_command, rollover_cap_ms, speed_multiplier, tactics_bonus_ms,
    uses_object_command,
};
use crate::core::turn_order::TurnOrder;
use crate::core::turn_time::{TurnBudget, TurnTime};
use crate::core::types::{
    CreatureSnapshot, Fighter, MachineDirective, ModSettings, OrderSlot, PartyControl, PendingAction,
    RunningCooldownInfo, TurnBudgetView, TurnEndReason, TurnPhase,
};

/// Minimum interval between repeated refusal floaty messages (`DAOTurnBased` 1 s throttle).
const REFUSAL_FLOATY_COOLDOWN_SECS: f32 = 1.0;

/// Floaty colour for command refusals (`DAOTurnBased` `kGrey`).
const REFUSAL_FLOATY_COLOR: u32 = 0xC0C0C0;
/// Floaty colour for turn-based gold callouts (`DAOTurnBased` `kGold`).
const GOLD_FLOATY_COLOR: u32 = 0xE8C870;

/// Tracked cooldown entry owned by `TurnMachine` for one combatant.
#[derive(Clone, Debug, PartialEq, Eq)]
struct HeldCooldown {
    ability: i32,
    item_tag: String,
    remaining_ms: u32,
    total_ms: u32,
}

/// Tracked incapacitating condition state for one combatant (`DAOTurnBased` `Held`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct HeldCondition {
    seen_disabled: bool,
    owed_ms: u32,
}

/// Multi-turn grab/overwhelm frozen across turns when it outlasted the actor's bar (`DAOTurnBased` issue 119).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FrozenAction {
    victim: u32,
    command_kind: i32,
    ability: i32,
}

/// Complete state of a turn-based encounter, driven by world snapshots, command gate callbacks,
/// and core engine events (`command_ended`, `cooldown_started`).
#[derive(Debug)]
pub struct TurnMachine {
    pub settings: ModSettings,
    pub order: TurnOrder,
    pub party_tactics: PartyTactics,
    phase: TurnPhase,
    suspended_return_phase: Option<TurnPhase>,
    budget: TurnBudget,
    carry_in_ms: i32,
    clock_seen_ms: u32,
    clock_runs: bool,
    aged_own_ms: u32,
    last_active_pos: Option<Vec3>,
    walked_this_command_m: f32,
    commands_this_turn: u32,
    active_command_kind: i32,
    last_cost_ms: u32,
    last_target: u32,
    last_ability: i32,
    pending_paid_ms: u32,
    idle_ticks: u8,
    own_effect_accum_ms: f32,
    own_effect_active: bool,
    own_effect_cover: Option<u32>,
    held_by_effect: bool,
    involuntary_hold_accum_ms: f32,
    phase_elapsed_secs: f32,
    turn_elapsed_secs: f32,
    ai_idle_secs: f32,
    ai_acted: bool,
    ai_pass_requested: bool,
    ai_refunds: u32,
    player_manual_pause: bool,
    refusal_floaty_cooldown: f32,
    pending: HashMap<u32, PendingAction>,
    cooldowns: HashMap<u32, Vec<HeldCooldown>>,
    conditions: HashMap<u32, HeldCondition>,
    frozen: HashMap<u32, FrozenAction>,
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
            suspended_return_phase: None,
            budget: TurnBudget::empty(),
            carry_in_ms: 0,
            clock_seen_ms: 0,
            clock_runs: false,
            aged_own_ms: 0,
            last_active_pos: None,
            walked_this_command_m: 0.0,
            commands_this_turn: 0,
            active_command_kind: 0,
            last_cost_ms: 0,
            last_target: 0,
            last_ability: 0,
            pending_paid_ms: 0,
            idle_ticks: 0,
            own_effect_accum_ms: 0.0,
            own_effect_active: false,
            own_effect_cover: None,
            held_by_effect: false,
            involuntary_hold_accum_ms: 0.0,
            phase_elapsed_secs: 0.0,
            turn_elapsed_secs: 0.0,
            ai_idle_secs: 0.0,
            ai_acted: false,
            ai_pass_requested: false,
            ai_refunds: 0,
            player_manual_pause: false,
            refusal_floaty_cooldown: 0.0,
            pending: HashMap::new(),
            cooldowns: HashMap::new(),
            conditions: HashMap::new(),
            frozen: HashMap::new(),
            directives: Vec::new(),
        }
    }

    pub fn in_combat(&self) -> bool {
        self.phase != TurnPhase::Idle
    }

    /// Whether the command gate should be active (in combat and not suspended for a cutscene/dialogue).
    pub fn gate_active(&self) -> bool {
        self.settings.enabled && self.in_combat() && self.phase != TurnPhase::Suspended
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
            && !f.down
            && self
                .party_tactics
                .effective_control(&f.tag, f.is_hero, self.settings.party_control)
                == PartyControl::Manual
    }

    /// Delay is allowed only before the active fighter has spent anything this turn (`DAOTurnBased`).
    fn can_delay_now(&self) -> bool {
        matches!(self.phase, TurnPhase::AwaitingPlayer | TurnPhase::Settling)
            && self.order.can_delay_active()
            && self.commands_this_turn == 0
            && self.pending_paid_ms == 0
            && self.budget.walked() < 0.5
            && self.budget.clock_elapsed_ms() == 0
    }

    pub fn budget_view(&self) -> Option<TurnBudgetView> {
        if !self.in_combat() || self.phase == TurnPhase::Suspended {
            return None;
        }
        let active = self.order.active()?;
        let pending_owed_ms = self.pending.get(&active.id).map_or(0, |p| p.owed_ms);
        Some(TurnBudgetView {
            active_id: active.id,
            round: self.order.round,
            phase: self.phase,
            total_ms: self.budget.capacity_ms() as i32,
            remaining_ms: self.budget.capacity_left_ms() as i32,
            carry_in_ms: self.carry_in_ms,
            rollover_cap_ms: rollover_cap_ms(active.tactics_rank),
            free_step_left_m: self.budget.free_step_left(),
            pace_mps: self.budget.pace_mps(),
            can_delay: self.can_delay_now(),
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

    /// Remaining cooldown milliseconds tracked for `(creature, ability)` (test & inspection helper).
    pub fn tracked_cooldown_ms(&self, creature: u32, ability: i32) -> Option<u32> {
        self.cooldowns
            .get(&creature)?
            .iter()
            .find(|c| c.ability == ability)
            .map(|c| c.remaining_ms)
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
            } else if self.phase != TurnPhase::Suspended {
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
            self.clear_runtime_state();
        }
    }

    fn clear_runtime_state(&mut self) {
        self.phase = TurnPhase::Idle;
        self.suspended_return_phase = None;
        self.budget = TurnBudget::empty();
        self.carry_in_ms = 0;
        self.clock_seen_ms = 0;
        self.clock_runs = false;
        self.aged_own_ms = 0;
        self.last_active_pos = None;
        self.walked_this_command_m = 0.0;
        self.commands_this_turn = 0;
        self.active_command_kind = 0;
        self.last_cost_ms = 0;
        self.last_target = 0;
        self.last_ability = 0;
        self.pending_paid_ms = 0;
        self.idle_ticks = 0;
        self.own_effect_accum_ms = 0.0;
        self.own_effect_active = false;
        self.own_effect_cover = None;
        self.held_by_effect = false;
        self.involuntary_hold_accum_ms = 0.0;
        self.phase_elapsed_secs = 0.0;
        self.turn_elapsed_secs = 0.0;
        self.ai_idle_secs = 0.0;
        self.ai_acted = false;
        self.ai_pass_requested = false;
        self.ai_refunds = 0;
        self.player_manual_pause = false;
        self.refusal_floaty_cooldown = 0.0;
        self.order.clear();
        self.pending.clear();
        self.cooldowns.clear();
        self.conditions.clear();
        self.frozen.clear();
    }

    fn emit_refusal_floaty(&mut self, target: u32, text: String, color: u32) {
        if self.refusal_floaty_cooldown <= 0.0 {
            self.refusal_floaty_cooldown = REFUSAL_FLOATY_COOLDOWN_SECS;
            self.directives
                .push(MachineDirective::DisplayFloaty { target, text, color });
        }
    }

    // -------------------------------------------------------------------------
    // Own-clock & Cooldown management (exact DAOTurnBased model)
    // -------------------------------------------------------------------------

    fn seed_cooldowns(&mut self, creature: u32, running: &[RunningCooldownInfo]) {
        if self.cooldowns.contains_key(&creature) {
            return;
        }
        let entries: Vec<HeldCooldown> = running
            .iter()
            .filter(|c| c.remaining > 0.0 && c.remaining.is_finite())
            .map(|c| {
                let rem = (c.remaining * 1000.0).round().max(1.0) as u32;
                let tot = (c.total.max(c.remaining) * 1000.0).round().max(rem as f32) as u32;
                HeldCooldown {
                    ability: c.ability,
                    item_tag: c.item_tag.clone(),
                    remaining_ms: rem,
                    total_ms: tot,
                }
            })
            .collect();
        if !entries.is_empty() {
            self.cooldowns.insert(creature, entries);
        }
    }

    /// Notification from `events::cooldown_started()` when the engine or a script sets a cooldown.
    pub fn on_cooldown_started(&mut self, creature: u32, ability: i32, item_tag: String, duration: f32) {
        if !self.in_combat() || !self.order.contains(creature) {
            return;
        }
        if !duration.is_finite() || duration <= 0.0 {
            if let Some(list) = self.cooldowns.get_mut(&creature) {
                list.retain(|c| !(c.ability == ability && c.item_tag == item_tag));
                if list.is_empty() {
                    self.cooldowns.remove(&creature);
                }
            }
            return;
        }
        let ms = (duration * 1000.0).round().max(1.0) as u32;
        let list = self.cooldowns.entry(creature).or_default();
        if let Some(existing) = list.iter_mut().find(|c| c.ability == ability && c.item_tag == item_tag) {
            existing.remaining_ms = ms;
            existing.total_ms = ms;
        } else {
            list.push(HeldCooldown {
                ability,
                item_tag,
                remaining_ms: ms,
                total_ms: ms,
            });
        }
    }

    /// Ages one combatant's cooldowns by `clock_ms` and syncs the exact remaining/total seconds
    /// back to the engine via `MachineDirective::SetCooldown`.
    fn age_cooldowns(&mut self, who: u32, clock_ms: u32) {
        if clock_ms == 0 {
            return;
        }
        let Some(list) = self.cooldowns.get_mut(&who) else {
            return;
        };
        for cd in list.iter_mut() {
            cd.remaining_ms = cd.remaining_ms.saturating_sub(clock_ms);
            self.directives.push(MachineDirective::SetCooldown {
                creature: who,
                ability: cd.ability,
                item_tag: cd.item_tag.clone(),
                remaining_secs: cd.remaining_ms as f32 / 1000.0,
                total_secs: cd.total_ms as f32 / 1000.0,
            });
        }
        list.retain(|cd| cd.remaining_ms > 0);
        if list.is_empty() {
            self.cooldowns.remove(&who);
        }
    }

    /// Advances the active creature's own clock by whatever share of its 4.0 s turn elapsed on
    /// `TurnBudget` since the last `move_clock` call.
    fn move_clock(&mut self) {
        let Some(active_id) = self.active_id() else {
            return;
        };
        let now = self.budget.clock_elapsed_ms();
        if now > self.clock_seen_ms {
            let delta = now - self.clock_seen_ms;
            self.clock_seen_ms = now;
            self.age_own_clock(active_id, delta);
        }
    }

    /// Advances one fighter's own cooldowns and (unless an action-owned `ExecuteEffect` is
    /// stepping its effects directly) its temporary effects / regen / held script timers.
    fn age_own_clock(&mut self, who: u32, clock_ms: u32) {
        if clock_ms == 0 {
            return;
        }
        self.age_cooldowns(who, clock_ms);
        if !self.own_effect_active {
            self.directives.push(MachineDirective::AdvanceCreatureEffectsMs {
                creature: who,
                ms: clock_ms,
            });
            self.aged_own_ms = self.aged_own_ms.saturating_add(clock_ms);
        }
    }

    fn frozen_by(&self, victim: u32) -> Option<u32> {
        self.frozen
            .iter()
            .find_map(|(&actor, f)| (f.victim == victim).then_some(actor))
    }

    fn unfreeze_pair(&mut self, actor: u32, victim: u32) {
        self.directives.push(MachineDirective::FreezeAnimation {
            creature: actor,
            frozen: false,
        });
        if victim != 0 {
            self.directives.push(MachineDirective::FreezeAnimation {
                creature: victim,
                frozen: false,
            });
        }
    }

    // -------------------------------------------------------------------------
    // Command Gate evaluation
    // -------------------------------------------------------------------------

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
        if !self.gate_active() {
            return CommandDecision::Allow;
        }
        // Harmless visual/bookkeeping/involuntary commands always pass.
        if matches!(
            cmd_kind,
            command::SHEATHING
                | command::SWITCH_WEAPON_SETS
                | command::EQUIP_ITEM
                | command::UNEQUIP_ITEM
                | command::EXECUTE_EFFECT
                | command::DEATHBLOW
                | command::PLAY_ANIMATION
                | command::JUMP_TO_OBJECT
                | command::JUMP_TO_LOCATION
                | command::START_CONVERSATION
        ) {
            return CommandDecision::Allow;
        }
        // Engine-issued WAIT (e.g. SetActive animations) is involuntary; script-issued WAIT is an
        // AI pass request handled below.
        if cmd_kind == command::WAIT && source != CommandSource::Script {
            return CommandDecision::Allow;
        }
        // Camera-follow facing turn on the active combatant is free and keeps AwaitingPlayer.
        if cmd_kind == command::TURN && self.active_id() == Some(actor) {
            return CommandDecision::Allow;
        }

        // Creatures outside the active turn order keep running normally until they enter combat.
        if !self.order.contains(actor) {
            return CommandDecision::Allow;
        }

        // Only the active combatant may act during combat.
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

        // During a player-controlled fighter's turn, block stray script/tactics/auto-attack orders.
        if self.is_active_player_controlled() && source == CommandSource::Script {
            return CommandDecision::Block;
        }

        // AI script issuing WAIT means "pass turn" — never let it stall real-time!
        if cmd_kind == command::WAIT && source == CommandSource::Script {
            self.ai_pass_requested = true;
            return CommandDecision::Block;
        }

        // Sustained abilities (toggling ON or OFF) are FREE in DAOTurnBased.
        if cmd_kind == command::USE_ABILITY
            && let Some(info) = ability_info
            && info.is_sustained
        {
            if self.phase == TurnPhase::AiTurn {
                self.ai_acted = true;
            }
            return CommandDecision::Allow;
        }

        match cmd_kind {
            k if command::is_movement(k) => {
                if !self.budget.time_left() && self.budget.free_step_left() <= 0.05 {
                    if self.is_active_player_controlled() {
                        self.emit_refusal_floaty(actor, "Out of movement".to_owned(), 0xFF9966);
                    }
                    return CommandDecision::Block;
                }
                self.active_command_kind = cmd_kind;
                self.walked_this_command_m = 0.0;
                self.last_cost_ms = 0;
                self.last_target = target;
                self.last_ability = 0;
                self.commands_this_turn += 1;
                self.idle_ticks = 0;
                if matches!(self.phase, TurnPhase::AwaitingPlayer | TurnPhase::Settling) {
                    self.begin_player_execution();
                } else if self.phase == TurnPhase::AiTurn {
                    self.ai_acted = true;
                    self.phase_elapsed_secs = 0.0;
                }
                CommandDecision::Allow
            }
            command::ATTACK => {
                let precomputed = self.order.fighter(actor).map_or(0, |f| f.last_snapshot.attack_cost_ms);
                let cost = if precomputed > 0 {
                    precomputed
                } else {
                    attack_cost_ms(ranged_attack)
                };
                self.commit_timed_action(actor, cmd_kind, 0, target, cost, false)
            }
            k if uses_object_command(k) => {
                self.commit_timed_action(actor, cmd_kind, 0, target, OBJECT_ACTION_MS, false)
            }
            command::USE_ABILITY => {
                let has_staff = self.order.fighter(actor).is_some_and(|f| f.last_snapshot.has_staff);
                let (cost, can_hold_conjure, ab_id) = match ability_info {
                    Some(info) => (
                        ability_cost_ms(info, has_staff),
                        info.conjure_anim > 0 && info.conjure_loops > 0,
                        info.id,
                    ),
                    None => (INSTANT_ABILITY_MS, false, 0),
                };
                self.commit_timed_action(actor, cmd_kind, ab_id, target, cost, can_hold_conjure)
            }
            _ => {
                if matches!(self.phase, TurnPhase::AwaitingPlayer | TurnPhase::Settling)
                    && source == CommandSource::Player
                {
                    self.active_command_kind = cmd_kind;
                    self.commands_this_turn += 1;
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
        if !self.budget.time_left() {
            if self.is_active_player_controlled() {
                self.emit_refusal_floaty(actor, "Not enough time".to_owned(), REFUSAL_FLOATY_COLOR);
            }
            return CommandDecision::Block;
        }
        let cost = cost_ms as u32;
        self.active_command_kind = cmd_kind;
        self.last_target = target;
        self.last_ability = ability;
        self.commands_this_turn += 1;
        self.idle_ticks = 0;
        self.own_effect_cover = None;
        self.own_effect_accum_ms = 0.0;

        if matches!(self.phase, TurnPhase::AwaitingPlayer | TurnPhase::Settling) {
            self.begin_player_execution();
        } else if self.phase == TurnPhase::AiTurn {
            self.ai_acted = true;
            self.phase_elapsed_secs = 0.0;
        }

        let owed = self.budget.spend_action(cost);
        let paid = cost - owed;
        self.last_cost_ms = paid;
        self.move_clock();

        if owed == 0 {
            CommandDecision::Allow
        } else {
            let hold = can_hold_conjure && owed > 0;
            self.pending.insert(
                actor,
                PendingAction {
                    command_kind: cmd_kind,
                    ability,
                    target,
                    owed_ms: owed as i32,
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
        self.idle_ticks = 0;
        self.player_manual_pause = false;
        self.directives.push(MachineDirective::SetPaused { paused: false });
    }

    // -------------------------------------------------------------------------
    // Core command completion / failure callbacks
    // -------------------------------------------------------------------------

    /// Notification from `events::command_ended()` when any object's command finishes, fails, or clears.
    pub fn on_command_ended(&mut self, object: u32, kind: i32, status: i32) {
        if !self.in_combat() {
            return;
        }
        // 1. If a frozen grabber's command ends early (e.g. broken by stun or death), unfreeze pair.
        if let Some(frozen) = self.frozen.remove(&object) {
            self.unfreeze_pair(object, frozen.victim);
        }

        // 2. If a held conjure's UseAbility ended with non-success (damage interruption / knockdown),
        //    drop the pending spell and tell the player.
        if kind == command::USE_ABILITY
            && status != CMD_RESULT_SUCCESS
            && self.pending.get(&object).is_some_and(|p| p.held_conjure)
        {
            self.pending.remove(&object);
            self.directives.push(MachineDirective::DisplayFloaty {
                target: object,
                text: "Spell lost".to_owned(),
                color: GOLD_FLOATY_COLOR,
            });
        }

        if self.active_id() != Some(object) || self.phase == TurnPhase::Suspended {
            return;
        }
        if kind == command::WAIT || kind == command::SHEATHING {
            return;
        }

        // Cleared commands (e.g. UseAbility hard-cleared by Flame Blast queuing ExecuteEffect!)
        // do NOT finish the active execution — `tick` watches `snap.is_busy()` and `ExecuteEffect`.
        if status == CMD_RESULT_CLEARED {
            return;
        }

        // 3. Failure that did nothing -> refund bar cost (`DAOTurnBased` `OnCommandFailed`).
        if did_nothing_status(status) {
            let refund = std::mem::take(&mut self.last_cost_ms);
            if refund > 0 {
                self.budget.give_action_back(refund);
                self.pending.remove(&object);
            }
            self.active_command_kind = 0;
            if self.is_active_player_controlled() {
                self.emit_refusal_floaty(object, "Blocked".to_owned(), REFUSAL_FLOATY_COLOR);
                self.phase = TurnPhase::Settling;
                self.phase_elapsed_secs = 0.0;
            } else if self.phase == TurnPhase::AiTurn {
                self.ai_refunds += 1;
                if self.ai_refunds >= 2 {
                    self.end_active_turn(TurnEndReason::TimedOut);
                } else {
                    self.ai_idle_secs = 0.0;
                    self.directives.push(MachineDirective::PokeAi { creature: object });
                }
            }
            return;
        }

        // 4. Successful completion of a command:
        if status == CMD_RESULT_SUCCESS {
            // AI move that succeeded without moving anywhere is a pass (`DAOTurnBased` issue 59).
            if self.phase == TurnPhase::AiTurn && command::is_movement(kind) && self.walked_this_command_m < 0.05 {
                self.active_command_kind = 0;
                self.end_active_turn(TurnEndReason::Voluntary);
                return;
            }
            if self.active_command_kind == kind {
                self.active_command_kind = 0;
            }
            // Note: Do NOT immediately transition `ExecutingPlayer -> Settling` here!
            // If `UseAbility` queued `ExecuteEffect` (e.g. Flame Blast cone), `snap.current_command`
            // is now `EXECUTE_EFFECT` and `tick()` will step it until 2 consecutive idle frames.
        }
    }

    // -------------------------------------------------------------------------
    // Player controls (End Turn, Delay, Pause, Companion Tactics)
    // -------------------------------------------------------------------------

    /// Player pressed End Turn (`Enter` or HUD button).
    pub fn request_end_turn(&mut self) {
        if !self.in_combat() || self.phase == TurnPhase::Suspended {
            return;
        }
        if matches!(
            self.phase,
            TurnPhase::AwaitingPlayer | TurnPhase::ExecutingPlayer | TurnPhase::Settling
        ) {
            if let Some(id) = self.active_id() {
                let keeping_conjure = self.pending.get(&id).is_some_and(|p| p.held_conjure);
                let at_own_mode = self
                    .order
                    .active()
                    .is_some_and(|f| f.last_snapshot.own_mode_ability.is_some());
                if !keeping_conjure && !at_own_mode {
                    self.directives.push(MachineDirective::ClearCommands {
                        creature: id,
                        hard: true,
                    });
                }
            }
            self.end_active_turn(TurnEndReason::Voluntary);
        }
    }

    /// Player pressed Delay (`Delay` button or keybind).
    pub fn request_delay_turn(&mut self) {
        if !self.can_delay_now() {
            return;
        }
        if let Some(id) = self.active_id() {
            self.directives.push(MachineDirective::DisplayFloaty {
                target: id,
                text: "Delayed".to_owned(),
                color: GOLD_FLOATY_COLOR,
            });
        }
        // Delay does NOT advance this creature's clock or clear its OwnClock; it simply moves to
        // the end of the current round with its full turn still ahead.
        self.clock_runs = false;
        self.clock_seen_ms = 0;
        self.aged_own_ms = 0;
        if self.order.delay_active() {
            self.start_active_turn();
        }
    }

    /// Player pressed Space while `ModPauseGate` is active during combat.
    pub fn toggle_player_pause(&mut self) {
        if !self.in_combat() || self.phase == TurnPhase::Suspended {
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
        if self.active_id() == Some(creature_id) && self.phase != TurnPhase::Suspended {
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

    // -------------------------------------------------------------------------
    // Main per-frame tick
    // -------------------------------------------------------------------------

    /// Main per-frame update driven by live creature snapshots, `GameMode`, and modal screen state.
    pub fn tick(
        &mut self,
        dt_real_secs: f32,
        mode: &GameMode,
        any_screen_open: bool,
        party: &[CreatureSnapshot],
        hostiles: &[CreatureSnapshot],
    ) {
        self.refusal_floaty_cooldown = (self.refusal_floaty_cooldown - dt_real_secs.max(0.0)).max(0.0);

        if !self.settings.enabled {
            if self.in_combat() {
                self.end_combat();
            }
            return;
        }

        // Out-of-world modes tear down any active fight cleanly.
        if matches!(mode, GameMode::Loading | GameMode::Pregame) {
            if self.in_combat() {
                self.end_combat();
            }
            return;
        }

        // Interlude modes (conversation, cutscene, movie) suspend an active fight and resume it
        // seamlessly afterwards without losing turn order, cooldowns, or rollover.
        if matches!(mode, GameMode::Conversation | GameMode::Cutscene | GameMode::Movie) {
            if self.in_combat() && self.phase != TurnPhase::Suspended {
                self.suspend_combat();
            }
            return;
        }

        // Resume suspended fight once back in Explore/Combat.
        if self.phase == TurnPhase::Suspended {
            if mode.is_explore_or_combat() {
                self.resume_combat();
            } else {
                return;
            }
        }

        // Modal GUI screen open (inventory, journal, options): hold turn timers still.
        if any_screen_open && self.in_combat() {
            return;
        }

        let living_party: Vec<&CreatureSnapshot> = party.iter().filter(|c| c.exists && c.active && !c.dead).collect();
        let living_hostiles: Vec<&CreatureSnapshot> = hostiles
            .iter()
            .filter(|c| c.exists && c.active && !c.dead && c.hostile)
            .collect();

        if !self.in_combat() {
            let engaged_hostiles: Vec<&CreatureSnapshot> =
                living_hostiles.iter().copied().filter(|c| c.in_combat).collect();
            if !living_party.is_empty() && !engaged_hostiles.is_empty() {
                let mut participants: Vec<CreatureSnapshot> = party.iter().filter(|c| c.exists).cloned().collect();
                participants.extend(engaged_hostiles.into_iter().cloned());
                self.start_combat(participants);
            }
            return;
        }

        // Refresh snapshots for everyone in the encounter.
        let mut all_snaps: Vec<CreatureSnapshot> = Vec::with_capacity(party.len() + hostiles.len());
        all_snaps.extend(party.iter().cloned());
        all_snaps.extend(hostiles.iter().cloned());
        self.order.refresh_snapshots(&all_snaps);

        // Add any mid-combat hostile newcomers (putting them on OwnClock immediately!).
        for h in &living_hostiles {
            if h.in_combat && !self.order.contains(h.id) {
                self.order.join_mid_fight((*h).clone());
                self.directives.push(MachineDirective::SetOwnClock {
                    creature: h.id,
                    own: true,
                });
                self.directives.push(MachineDirective::ClearCommands {
                    creature: h.id,
                    hard: true,
                });
                self.seed_cooldowns(h.id, &h.running_cooldowns);
                self.seed_condition(h.id, h.disabled, h.disabled_remaining_secs);
            }
        }

        // Remove dead enemies, deactivated/destroyed creatures, enemies that turned non-hostile,
        // and party members put out of the party. Active fallen party members STAY in `order`
        // marked `down` so they can be revived mid-fight (exact DAOTurnBased behavior).
        let (removed_ids, active_removed, wrapped_round) = self.order.remove_where(|f| {
            !f.last_snapshot.exists
                || !f.last_snapshot.active
                || (f.is_party && !f.last_snapshot.in_party)
                || (!f.is_party && (f.last_snapshot.dead || !f.last_snapshot.hostile))
        });
        for id in removed_ids {
            self.on_fighter_removed(id);
        }

        if !self.order.any_standing_party() || !self.order.any_standing_hostile() {
            self.end_combat();
            return;
        }

        if wrapped_round {
            self.directives.push(MachineDirective::AdvanceSharedEffectsMs {
                ms: BASE_TURN_MS as u32,
            });
        }

        // Sync incapacitating conditions for every fighter; check if active fighter was stunned mid-turn.
        let active_newly_disabled = self.sync_conditions();

        if active_removed {
            self.clock_runs = false;
            self.clock_seen_ms = 0;
            self.aged_own_ms = 0;
            self.start_active_turn();
            return;
        }

        // If the active party member just fell down mid-turn, advance to next fighter.
        if self.order.active().is_some_and(|f| f.down) {
            self.end_active_turn(TurnEndReason::Gone);
            return;
        }

        if self.player_manual_pause {
            return;
        }

        let Some(active) = self.order.active().cloned() else {
            return;
        };

        // Mid-turn stun on active fighter immediately ends its turn and deducts this turn's
        // remaining clock from the condition's owed time (`DAOTurnBased` rule).
        if active_newly_disabled {
            if let Some(cond) = self.conditions.get_mut(&active.id) {
                let left_clock = (BASE_TURN_MS as u32).saturating_sub(self.clock_seen_ms);
                cond.owed_ms = cond.owed_ms.saturating_sub(left_clock);
            }
            self.directives.push(MachineDirective::ClearCommands {
                creature: active.id,
                hard: true,
            });
            self.end_active_turn(TurnEndReason::Disabled);
            return;
        }

        // Ensure no non-active combatant keeps executing stray real-time commands (unless holding
        // a conjure across turns or frozen in a grab).
        self.clear_stray_non_active_commands(active.id);

        let snap = &active.last_snapshot;
        let pace = effective_pace_mps(snap.combat_speed, &snap.movement_effects);
        self.budget.set_pace(pace);

        // Track active movement & charge TurnBudget + MoveClock.
        if matches!(
            self.phase,
            TurnPhase::ExecutingPlayer | TurnPhase::Settling | TurnPhase::AiTurn
        ) {
            if self.phase != TurnPhase::Settling
                && let Some(prev_pos) = self.last_active_pos
            {
                let dx = snap.position.x - prev_pos.x;
                let dy = snap.position.y - prev_pos.y;
                let moved = dx.hypot(dy);
                if moved > 0.005 && moved < 25.0 {
                    self.walked_this_command_m += moved;
                    self.budget.walk(moved);
                    self.move_clock();
                }
            }
            self.last_active_pos = Some(snap.position);
            self.phase_elapsed_secs += dt_real_secs;
            self.turn_elapsed_secs += dt_real_secs;
        } else if self.phase == TurnPhase::AwaitingPlayer {
            self.last_active_pos = Some(snap.position);
        }

        let fight_speed = speed_multiplier(self.settings.fight_speed_index).max(0.1);
        let dt_world_ms = dt_real_secs * fight_speed * 1000.0;

        match self.phase {
            TurnPhase::Idle | TurnPhase::Suspended => {}
            TurnPhase::AwaitingPlayer => {
                // If an involuntary effect (e.g. knockback/knockdown get-up) grabbed the player
                // while awaiting orders, track it via `held_by_effect`.
                if snap.current_command == command::EXECUTE_EFFECT && snap.own_mode_ability.is_none() {
                    self.held_by_effect = true;
                    self.involuntary_hold_accum_ms = 0.0;
                    self.phase = TurnPhase::ExecutingPlayer;
                    self.phase_elapsed_secs = 0.0;
                    self.idle_ticks = 0;
                }
            }
            TurnPhase::ExecutingPlayer => {
                self.step_executing(&active, dt_world_ms, true);
            }
            TurnPhase::Settling => {
                self.step_settling(&active);
            }
            TurnPhase::AiTurn => {
                self.step_ai_turn(&active, dt_world_ms);
            }
        }
    }

    fn step_executing(&mut self, active: &Fighter, dt_world_ms: f32, is_player: bool) {
        let snap = &active.last_snapshot;

        // Held conjure waiting across turns: once the caster enters held-conjure state, finish turn.
        if snap.conjure_held && self.pending.get(&active.id).is_some_and(|p| p.held_conjure) {
            self.budget.spend_all_actions();
            self.move_clock();
            self.end_active_turn(TurnEndReason::Completed);
            return;
        }

        // At creature's own sustained modal command (Captivating Song, Feign Death, etc.):
        // never treat as a blocking action or timeout (`DAOTurnBased` issue 51).
        if snap.own_mode_ability.is_some() {
            self.own_effect_active = false;
            self.own_effect_accum_ms = 0.0;
            self.held_by_effect = false;
            if is_player {
                self.phase = TurnPhase::Settling;
                self.phase_elapsed_secs = 0.0;
            } else {
                self.end_active_turn(TurnEndReason::Completed);
            }
            return;
        }

        // Action's own `ExecuteEffect` (Flame Blast cone, Cone of Cold, Shock, Ogre Grab, Spider
        // Overwhelm): step its effects every 250 ms of world time so the effect & VFX expire cleanly!
        if snap.is_busy()
            && snap.current_command == command::EXECUTE_EFFECT
            && !self.held_by_effect
            && self.commands_this_turn > 0
        {
            self.idle_ticks = 0;
            self.own_effect_active = true;
            self.own_effect_accum_ms += dt_world_ms;
            if self.own_effect_accum_ms >= OWN_EFFECT_STEP_MS as f32 {
                let ran = self.own_effect_accum_ms.floor() as u32;
                self.own_effect_accum_ms -= ran as f32;

                let cover = *self.own_effect_cover.get_or_insert(self.last_cost_ms);
                let free = cover.min(ran);
                self.own_effect_cover = Some(cover - free);
                let over = ran - free;
                let mut bar_spent = false;
                if over > 0 {
                    bar_spent = self.budget.spend_action(over) > 0;
                    self.move_clock();
                }

                self.directives.push(MachineDirective::AdvanceCreatureEffectsMs {
                    creature: active.id,
                    ms: ran,
                });
                self.aged_own_ms = self.aged_own_ms.saturating_add(ran);

                // If another living combatant is held by this action (Ogre Grab / Overwhelm),
                // advance its effects in lockstep so the paired command ends cleanly.
                let victim = self.last_target;
                let has_victim = victim != 0 && victim != active.id && self.order.contains(victim);
                if has_victim {
                    self.directives.push(MachineDirective::AdvanceCreatureEffectsMs {
                        creature: victim,
                        ms: ran,
                    });
                }

                // Multi-turn grab ran past the bar -> freeze actor & victim until next turn!
                if bar_spent {
                    let frozen_victim = if has_victim { victim } else { 0 };
                    self.frozen.insert(
                        active.id,
                        FrozenAction {
                            victim: frozen_victim,
                            command_kind: self.active_command_kind,
                            ability: self.last_ability,
                        },
                    );
                    self.own_effect_active = false;
                    self.own_effect_accum_ms = 0.0;
                    self.directives.push(MachineDirective::FreezeAnimation {
                        creature: active.id,
                        frozen: true,
                    });
                    if frozen_victim != 0 {
                        self.directives.push(MachineDirective::FreezeAnimation {
                            creature: frozen_victim,
                            frozen: true,
                        });
                    }
                    self.end_active_turn(TurnEndReason::Frozen);
                    return;
                }
            }
            return;
        }
        self.own_effect_active = false;
        self.own_effect_accum_ms = 0.0;

        // Involuntary hold (e.g. knockdown get-up / knockback when no player/AI command ran yet):
        // charge elapsed world time against the bar via `hold_clock`.
        if self.held_by_effect {
            if snap.is_busy() && is_involuntary_command(snap.current_command) {
                self.idle_ticks = 0;
                self.involuntary_hold_accum_ms += dt_world_ms;
                let whole = self.involuntary_hold_accum_ms.floor() as u32;
                if whole >= 50 {
                    self.involuntary_hold_accum_ms -= whole as f32;
                    let _ = self.budget.hold_clock(whole);
                    self.move_clock();
                    if !self.budget.time_left() {
                        self.held_by_effect = false;
                        self.end_active_turn(TurnEndReason::Completed);
                        return;
                    }
                }
                return;
            }
            if !snap.is_busy() {
                self.idle_ticks = self.idle_ticks.saturating_add(1);
                if self.idle_ticks < 2 {
                    return;
                }
            }
            self.held_by_effect = false;
            self.involuntary_hold_accum_ms = 0.0;
            if is_player {
                self.phase = TurnPhase::Settling;
                self.phase_elapsed_secs = 0.0;
            } else if !self.budget.time_left() {
                self.end_active_turn(TurnEndReason::Completed);
            } else {
                self.ai_idle_secs = 0.0;
                self.directives.push(MachineDirective::PokeAi { creature: active.id });
            }
            return;
        }

        // Stop movement once the bar and free step are exhausted.
        let is_pure_move = command::is_movement(self.active_command_kind);
        let out_of_budget = !self.budget.time_left() && self.budget.free_step_left() <= 0.05;
        let overwalked_approach = snap.moving && self.walked_this_command_m > 0.6;
        if out_of_budget && (is_pure_move || overwalked_approach) {
            self.directives.push(MachineDirective::ClearCommands {
                creature: active.id,
                hard: true,
            });
            self.active_command_kind = 0;
            if is_player {
                self.phase = TurnPhase::Settling;
                self.phase_elapsed_secs = 0.0;
            } else {
                self.end_active_turn(TurnEndReason::Completed);
            }
            return;
        }

        // Stay in Executing while busy; require 2 consecutive idle frames before Settling so a
        // 1-frame handoff (e.g. UseAbility -> ExecuteEffect) never prematurely exits execution.
        let busy = snap.moving
            || (snap.current_command != 0 && snap.current_command != command::WAIT)
            || snap.command_queue_len > 0;
        if !busy {
            self.idle_ticks = self.idle_ticks.saturating_add(1);
            if self.idle_ticks >= 2 {
                self.active_command_kind = 0;
                if is_player {
                    self.phase = TurnPhase::Settling;
                    self.phase_elapsed_secs = 0.0;
                } else if !self.budget.time_left()
                    || self.budget.capacity_left_ms() <= 250
                    || self.pending.contains_key(&active.id)
                {
                    self.end_active_turn(TurnEndReason::Completed);
                } else {
                    self.ai_idle_secs = 0.0;
                    self.directives.push(MachineDirective::PokeAi { creature: active.id });
                }
            }
        } else {
            self.idle_ticks = 0;
        }
        // NOTE: Player turns have NO forced timeout (`DAOTurnBased` issue 51); the player can always
        // press End Turn to abort a stuck animation or wait for long animations to finish.
    }

    fn step_settling(&mut self, active: &Fighter) {
        let snap = &active.last_snapshot;
        // Resume Executing if the player or an involuntary effect started another command mid-settle.
        let busy = snap.moving
            || (snap.current_command != 0 && snap.current_command != command::WAIT)
            || snap.command_queue_len > 0;
        if busy && snap.own_mode_ability.is_none() {
            if snap.current_command == command::EXECUTE_EFFECT && self.commands_this_turn == 0 {
                self.held_by_effect = true;
                self.involuntary_hold_accum_ms = 0.0;
            }
            self.phase = TurnPhase::ExecutingPlayer;
            self.phase_elapsed_secs = 0.0;
            self.idle_ticks = 0;
            return;
        }

        let settled =
            (!snap.moving && self.phase_elapsed_secs >= SETTLE_SECS) || self.phase_elapsed_secs >= SETTLE_SECS * 2.5;
        if settled {
            if self.budget.capacity_left_ms() > 200 && !self.pending.contains_key(&active.id) {
                self.phase = TurnPhase::AwaitingPlayer;
                self.phase_elapsed_secs = 0.0;
            } else {
                self.end_active_turn(TurnEndReason::Completed);
            }
        }
    }

    fn step_ai_turn(&mut self, active: &Fighter, dt_world_ms: f32) {
        let snap = &active.last_snapshot;

        if self.ai_pass_requested {
            self.ai_pass_requested = false;
            self.end_active_turn(TurnEndReason::Voluntary);
            return;
        }

        // If AI is currently busy (including Flame Blast / Grab ExecuteEffect or involuntary hold),
        // delegate to shared `step_executing`.
        let busy = snap.moving
            || (snap.current_command != 0 && snap.current_command != command::WAIT)
            || snap.command_queue_len > 0;
        if busy || self.own_effect_active || self.held_by_effect {
            self.ai_idle_secs = 0.0;
            if snap.current_command == command::EXECUTE_EFFECT
                && self.commands_this_turn == 0
                && snap.own_mode_ability.is_none()
            {
                self.held_by_effect = true;
            }
            self.step_executing(active, dt_world_ms, false);
            // AI-only safety caps (`DAOTurnBased` `maxActionMs = 12 s`, `maxTurnMs = 30 s`).
            if self.phase == TurnPhase::AiTurn
                && (self.phase_elapsed_secs >= AI_MAX_ACTION_SECS || self.turn_elapsed_secs >= AI_MAX_TURN_SECS)
            {
                if !self.held_by_effect {
                    self.directives.push(MachineDirective::ClearCommands {
                        creature: active.id,
                        hard: true,
                    });
                }
                self.end_active_turn(TurnEndReason::TimedOut);
            }
            return;
        }

        if !self.budget.time_left() && !snap.conjure_held {
            self.directives.push(MachineDirective::ClearCommands {
                creature: active.id,
                hard: true,
            });
            self.end_active_turn(TurnEndReason::Completed);
            return;
        }

        self.ai_idle_secs += dt_world_ms / (speed_multiplier(self.settings.fight_speed_index).max(0.1) * 1000.0);
        if self.ai_acted && self.ai_idle_secs >= AI_FOLLOW_UP_SECS {
            self.end_active_turn(TurnEndReason::Voluntary);
            return;
        }
        if !self.ai_acted && self.ai_idle_secs >= AI_THINK_SECS {
            self.end_active_turn(TurnEndReason::Voluntary);
            return;
        }
        if self.turn_elapsed_secs >= AI_MAX_TURN_SECS {
            self.directives.push(MachineDirective::ClearCommands {
                creature: active.id,
                hard: true,
            });
            self.end_active_turn(TurnEndReason::TimedOut);
        }
    }

    // -------------------------------------------------------------------------
    // Conditions & stray-command hygiene
    // -------------------------------------------------------------------------

    fn seed_condition(&mut self, id: u32, disabled: bool, remaining_secs: f32) {
        if disabled {
            let ms = (remaining_secs * 1000.0).round() as u32;
            self.conditions.insert(
                id,
                HeldCondition {
                    seen_disabled: true,
                    owed_ms: if ms > 0 { ms } else { BASE_TURN_MS as u32 },
                },
            );
        } else {
            self.conditions.remove(&id);
        }
    }

    /// Synchronizes incapacitating conditions for every fighter in `order`.
    /// Returns `true` if the currently active fighter newly became disabled mid-turn.
    fn sync_conditions(&mut self) -> bool {
        let active_id = self.active_id();
        let mut active_newly_disabled = false;
        let snapshot_data: Vec<(u32, bool, f32)> = self
            .order
            .fighters()
            .iter()
            .map(|f| (f.id, f.last_snapshot.disabled, f.last_snapshot.disabled_remaining_secs))
            .collect();

        for (id, disabled, rem_secs) in snapshot_data {
            let entry = self.conditions.entry(id).or_default();
            if disabled && !entry.seen_disabled {
                let ms = (rem_secs * 1000.0).round() as u32;
                entry.owed_ms = entry.owed_ms.max(if ms > 0 { ms } else { BASE_TURN_MS as u32 });
                entry.seen_disabled = true;
                if Some(id) == active_id && self.clock_runs {
                    active_newly_disabled = true;
                }
            } else if !disabled && entry.seen_disabled {
                // Condition was dispelled/cured or expired.
                entry.seen_disabled = false;
                entry.owed_ms = 0;
            }
        }
        active_newly_disabled
    }

    fn clear_stray_non_active_commands(&mut self, active_id: u32) {
        let victims: Vec<u32> = self
            .order
            .fighters()
            .iter()
            .filter_map(|f| {
                if f.id == active_id
                    || f.down
                    || f.last_snapshot.conjure_held
                    || self.frozen.contains_key(&f.id)
                    || self.frozen_by(f.id).is_some()
                {
                    return None;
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
                            | command::DEATHBLOW
                    );
                (s.moving || s.command_queue_len > 0 || active_non_idle_cmd).then_some(f.id)
            })
            .collect();

        for id in victims {
            self.directives.push(MachineDirective::ClearCommands {
                creature: id,
                hard: true,
            });
        }
    }

    fn on_fighter_removed(&mut self, id: u32) {
        self.directives.push(MachineDirective::SetOwnClock {
            creature: id,
            own: false,
        });
        if let Some(frozen) = self.frozen.remove(&id) {
            self.unfreeze_pair(id, frozen.victim);
        }
        if let Some(actor) = self.frozen_by(id)
            && let Some(frozen) = self.frozen.remove(&actor)
        {
            self.unfreeze_pair(actor, frozen.victim);
        }
        self.pending.remove(&id);
        self.cooldowns.remove(&id);
        self.conditions.remove(&id);
    }

    // -------------------------------------------------------------------------
    // Combat lifecycle (start, suspend, resume, turn transitions, end)
    // -------------------------------------------------------------------------

    fn start_combat(&mut self, participants: Vec<CreatureSnapshot>) {
        self.clear_runtime_state();
        self.order.start_fight(participants);
        self.apply_combat_hooks(true);

        // Put EVERY combatant on its own clock from frame 1, seed cooldowns & conditions, and clear
        // pre-combat real-time commands so everyone starts standing cleanly.
        let fighters: Vec<Fighter> = self.order.fighters().to_vec();
        for f in &fighters {
            self.directives.push(MachineDirective::SetOwnClock {
                creature: f.id,
                own: true,
            });
            self.seed_cooldowns(f.id, &f.last_snapshot.running_cooldowns);
            self.seed_condition(f.id, f.last_snapshot.disabled, f.last_snapshot.disabled_remaining_secs);
            if !f.down {
                self.directives.push(MachineDirective::ClearCommands {
                    creature: f.id,
                    hard: true,
                });
            }
        }
        self.start_active_turn();
    }

    fn apply_combat_hooks(&mut self, active: bool) {
        if active {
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
        } else {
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

    fn suspend_combat(&mut self) {
        self.suspended_return_phase = Some(self.phase);
        self.phase = TurnPhase::Suspended;
        self.player_manual_pause = false;
        let ids: Vec<u32> = self.order.fighters().iter().map(|f| f.id).collect();
        for id in ids {
            self.directives.push(MachineDirective::SetOwnClock {
                creature: id,
                own: false,
            });
        }
        self.apply_combat_hooks(false);
    }

    fn resume_combat(&mut self) {
        self.apply_combat_hooks(true);
        let ids: Vec<u32> = self.order.fighters().iter().map(|f| f.id).collect();
        for id in ids {
            self.directives.push(MachineDirective::SetOwnClock {
                creature: id,
                own: true,
            });
        }
        let target_phase = self.suspended_return_phase.take().unwrap_or_else(|| {
            if self.is_active_player_controlled() {
                TurnPhase::AwaitingPlayer
            } else {
                TurnPhase::AiTurn
            }
        });
        self.phase = target_phase;
        self.idle_ticks = 0;
        self.last_active_pos = None;
        if let Some(active_id) = self.active_id() {
            if self.settings.camera_follow {
                self.directives
                    .push(MachineDirective::FocusCamera { creature: active_id });
            }
            if self.phase == TurnPhase::AiTurn {
                self.directives.push(MachineDirective::PokeAi { creature: active_id });
            }
        }
    }

    fn start_active_turn(&mut self) {
        // Bound consecutive skipped turns (e.g. if every fighter is stunned/down) so a single tick
        // can never recurse infinitely.
        let max_skips = self.order.len().saturating_add(2);
        for _ in 0..max_skips {
            let Some(active) = self.order.active().cloned() else {
                self.end_combat();
                return;
            };

            // Reset per-turn runtime counters.
            self.budget = TurnBudget::empty();
            self.carry_in_ms = 0;
            self.clock_seen_ms = 0;
            self.aged_own_ms = 0;
            self.walked_this_command_m = 0.0;
            self.commands_this_turn = 0;
            self.active_command_kind = 0;
            self.last_cost_ms = 0;
            self.last_target = 0;
            self.last_ability = 0;
            self.pending_paid_ms = 0;
            self.idle_ticks = 0;
            self.own_effect_accum_ms = 0.0;
            self.own_effect_active = false;
            self.own_effect_cover = None;
            self.held_by_effect = false;
            self.involuntary_hold_accum_ms = 0.0;
            self.phase_elapsed_secs = 0.0;
            self.turn_elapsed_secs = 0.0;
            self.ai_idle_secs = 0.0;
            self.ai_acted = false;
            self.ai_pass_requested = false;
            self.ai_refunds = 0;
            self.player_manual_pause = false;
            self.refusal_floaty_cooldown = 0.0;

            // 1. Fallen party member stays in order (revivable), skipped without aging clock.
            if active.down {
                self.clock_runs = false;
                if self.advance_order_after_skip() {
                    continue;
                }
                return;
            }

            // 2. Victim of a multi-turn grab frozen until the grabber's next turn skips its turn.
            if self.frozen_by(active.id).is_some() {
                self.clock_runs = true;
                self.directives.push(MachineDirective::DisplayFloaty {
                    target: active.id,
                    text: format!("{} loses the turn", active.name),
                    color: if active.is_party {
                        GOLD_FLOATY_COLOR
                    } else {
                        REFUSAL_FLOATY_COLOR
                    },
                });
                self.finish_clock_and_rollover(&active, TurnEndReason::Disabled);
                if self.advance_order_after_skip() {
                    continue;
                }
                return;
            }

            // 3. Full-turn incapacitating condition (`owed_ms >= 4000 ms`): lose turn and age clock 4s.
            let turn_ms = BASE_TURN_MS as u32;
            let loses_full_turn = self.conditions.get(&active.id).is_some_and(|c| c.owed_ms >= turn_ms);
            if loses_full_turn {
                if let Some(c) = self.conditions.get_mut(&active.id) {
                    c.owed_ms = c.owed_ms.saturating_sub(turn_ms);
                }
                self.clock_runs = true;
                self.directives.push(MachineDirective::DisplayFloaty {
                    target: active.id,
                    text: format!("{} loses the turn", active.name),
                    color: if active.is_party {
                        GOLD_FLOATY_COLOR
                    } else {
                        REFUSAL_FLOATY_COLOR
                    },
                });
                self.finish_clock_and_rollover(&active, TurnEndReason::Disabled);
                if self.advance_order_after_skip() {
                    continue;
                }
                return;
            }

            // 4. Build the fighter's TurnTime + TurnBudget (4000 ms clock, bonus + rollover capacity).
            let snap = &active.last_snapshot;
            let bonus_ms = tactics_bonus_ms(active.tactics_rank) as u32;
            let cap_ms = rollover_cap_ms(active.tactics_rank);
            let carry = active.carry_ms.clamp(0, cap_ms);
            if let Some(f) = self.order.active_mut() {
                f.carry_ms = 0;
            }
            let pace = effective_pace_mps(snap.combat_speed, &snap.movement_effects);
            let turn_time = TurnTime::new(turn_ms, bonus_ms, carry as u32);
            self.budget = TurnBudget::new_bar(turn_time, pace, FREE_STEP_METERS);
            self.carry_in_ms = carry;
            self.last_active_pos = Some(snap.position);
            self.clock_runs = true;

            // 5. Pay off any pending overflow action owed from last turn.
            if let Some(mut pend) = self.pending.remove(&active.id) {
                let owed = pend.owed_ms.max(0) as u32;
                let left = self.budget.capacity_left_ms();
                if owed > left {
                    // Whole turn spent continuing to charge/cast!
                    pend.owed_ms = (owed - left) as i32;
                    self.pending.insert(active.id, pend);
                    self.budget.spend_all_actions();
                    self.directives.push(MachineDirective::DisplayFloaty {
                        target: active.id,
                        text: "Casting".to_owned(),
                        color: GOLD_FLOATY_COLOR,
                    });
                    self.finish_clock_and_rollover(&active, TurnEndReason::Completed);
                    if self.advance_order_after_skip() {
                        continue;
                    }
                    return;
                }
                let _ = self.budget.spend_action(owed);
                self.pending_paid_ms = owed;
                self.move_clock();
                if pend.held_conjure {
                    if self.settings.camera_follow {
                        self.directives
                            .push(MachineDirective::FocusCamera { creature: active.id });
                    }
                    self.directives
                        .push(MachineDirective::ReleaseConjure { creature: active.id });
                    self.commands_this_turn = 1;
                    self.active_command_kind = pend.command_kind;
                    self.last_target = pend.target;
                    self.last_ability = pend.ability;
                    self.phase = if self.is_active_player_controlled() {
                        TurnPhase::ExecutingPlayer
                    } else {
                        TurnPhase::AiTurn
                    };
                    self.directives.push(MachineDirective::SetPaused { paused: false });
                    return;
                }
            }

            // 6. Partial-turn condition (`0 < owed_ms < 4000 ms`): dock proportional bar & clear effect.
            let partial_cond_ms = self
                .conditions
                .get_mut(&active.id)
                .map(|c| {
                    let ms = c.owed_ms;
                    c.owed_ms = 0;
                    c.seen_disabled = false;
                    ms
                })
                .unwrap_or(0);
            if partial_cond_ms > 0 {
                let _ = self.budget.hold_clock(partial_cond_ms);
                self.move_clock();
                for eff_type in HOLDING_EFFECT_TYPES {
                    self.directives.push(MachineDirective::RemoveEffectType {
                        creature: active.id,
                        effect_type: eff_type,
                    });
                }
            }

            if self.settings.camera_follow {
                self.directives
                    .push(MachineDirective::FocusCamera { creature: active.id });
            }

            // 7. Grabber frozen from last turn resumes its multi-turn grab on this turn's bar!
            if let Some(frozen) = self.frozen.remove(&active.id) {
                self.unfreeze_pair(active.id, frozen.victim);
                self.commands_this_turn = 1;
                self.active_command_kind = frozen.command_kind;
                self.last_target = frozen.victim;
                self.last_ability = frozen.ability;
                self.phase = if self.is_active_player_controlled() {
                    TurnPhase::ExecutingPlayer
                } else {
                    TurnPhase::AiTurn
                };
                self.directives.push(MachineDirective::SetPaused { paused: false });
                return;
            }

            // 8. Involuntary effect already holding this creature (e.g. knockdown get-up).
            if snap.current_command == command::EXECUTE_EFFECT && snap.own_mode_ability.is_none() {
                self.held_by_effect = true;
                self.involuntary_hold_accum_ms = 0.0;
                self.phase = if self.is_active_player_controlled() {
                    TurnPhase::ExecutingPlayer
                } else {
                    TurnPhase::AiTurn
                };
                self.directives.push(MachineDirective::SetPaused { paused: false });
                return;
            }

            // 9. Hand control over to player or AI.
            if self.is_active_player_controlled() {
                self.directives
                    .push(MachineDirective::SelectControlled { creature: active.id });
                self.phase = if snap.moving {
                    TurnPhase::Settling
                } else {
                    TurnPhase::AwaitingPlayer
                };
                self.directives.push(MachineDirective::SetPaused { paused: false });
            } else {
                self.phase = TurnPhase::AiTurn;
                self.directives.push(MachineDirective::SetPaused { paused: false });
                self.directives.push(MachineDirective::PokeAi { creature: active.id });
            }
            return;
        }
    }

    fn advance_order_after_skip(&mut self) -> bool {
        let new_round = self.order.advance();
        if new_round {
            self.directives.push(MachineDirective::AdvanceSharedEffectsMs {
                ms: BASE_TURN_MS as u32,
            });
        }
        !self.order.is_empty()
    }

    fn finish_clock_and_rollover(&mut self, active: &Fighter, reason: TurnEndReason) {
        if std::mem::replace(&mut self.clock_runs, false) {
            let turn_ms = BASE_TURN_MS as u32;
            let cd_rest = turn_ms.saturating_sub(self.clock_seen_ms);
            self.age_cooldowns(active.id, cd_rest);

            let eff_rest = turn_ms.saturating_sub(self.aged_own_ms);
            if eff_rest > 0 && !active.down {
                self.directives.push(MachineDirective::AdvanceCreatureEffectsMs {
                    creature: active.id,
                    ms: eff_rest,
                });
                self.aged_own_ms = self.aged_own_ms.saturating_add(eff_rest);
            }
        }
        self.clock_seen_ms = 0;
        self.aged_own_ms = 0;

        if self.budget.has_bar() {
            let cap = rollover_cap_ms(active.tactics_rank) as u32;
            let unspent = self.budget.finish(cap);
            if let Some(f) = self.order.active_mut() {
                f.carry_ms = if reason.grants_rollover() { unspent as i32 } else { 0 };
            }
        } else if let Some(f) = self.order.active_mut() {
            f.carry_ms = 0;
        }
    }

    fn end_active_turn(&mut self, reason: TurnEndReason) {
        if let Some(active) = self.order.active().cloned() {
            self.finish_clock_and_rollover(&active, reason);
            let keeping_conjure = self.pending.get(&active.id).is_some_and(|p| p.held_conjure);
            let keeping_frozen = self.frozen.contains_key(&active.id);
            let keeping_own_mode = active.last_snapshot.own_mode_ability.is_some();
            if !keeping_conjure && !keeping_frozen && !keeping_own_mode && reason != TurnEndReason::Gone {
                self.directives.push(MachineDirective::ClearCommands {
                    creature: active.id,
                    hard: true,
                });
            }
        }

        let new_round = self.order.advance();
        if new_round {
            // Advance shared/area/bystander effects, cooldowns, and AoE/plot timers by one round (4.0 s).
            self.directives.push(MachineDirective::AdvanceSharedEffectsMs {
                ms: BASE_TURN_MS as u32,
            });
        }
        self.start_active_turn();
    }

    fn end_combat(&mut self) {
        let fighter_ids: Vec<u32> = self.order.fighters().iter().map(|f| f.id).collect();
        for id in fighter_ids {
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
        self.clear_runtime_state();
        self.apply_combat_hooks(false);
    }
}
