//! First-class modding hooks installed in [`crate::world::World`].
//!
//! All hooks have zero overhead when unused: no command gates registered, `damage_scale_multiplier == 1.0`,
//! `suppress_script_pause == false`, and `EffectClockControl::held == false`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy_ecs::resource::Resource;

use crate::game::commands::CommandData;
use crate::game::data_arrays::Float;
use crate::game::effects::EffectData;
use crate::math::Vec3;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::World;
use crate::world::game::Data;

/// Decision returned by a [`ScriptCommandInterceptor`] before a built-in NWScript engine command runs.
#[derive(Clone, Debug, PartialEq)]
pub enum ScriptCallDecision {
    /// Proceed to the next interceptor and then the built-in command handler.
    Allow,
    /// Skip the built-in command handler, pop `pop_args` cells from the VM stack, and optionally push `return_value`.
    Block {
        pop_args: usize,
        return_value: Option<Value>,
    },
    /// The interceptor already consumed the arguments from [`Machine`] and pushed any return value.
    Handled,
}

/// Prioritized NWScript engine-call interceptor installed on [`ModHooks`].
pub trait ScriptCommandInterceptor: Send + Sync {
    fn on_call(&self, world: &World, machine: &mut Machine, command: u16, args: u8) -> ScriptCallDecision;
}

/// Keyed, prioritized script-command interceptor entry for multi-mod composition.
#[derive(Clone)]
struct KeyedScriptInterceptor {
    id: String,
    priority: i32,
    interceptor: Arc<dyn ScriptCommandInterceptor>,
}

/// Where a queued command originated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CommandSource {
    /// Player click, quickbar activation, or direct movement steering.
    Player,
    /// NSS script `AddCommand` call (AI, party tactics, auto-attack continuation, plot scripts).
    Script,
    /// Engine-internal command queueing (effect animations, weapon draws, jumps, deactivation).
    #[default]
    Engine,
}

/// Decision returned by a [`CommandGate`] when an object attempts to queue a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandDecision {
    /// Let the command enter the object's queue normally.
    Allow,
    /// Refuse the command before it fires `PLAYER_COMMAND_ADDED` or clears existing commands.
    Block,
    /// Let the command enter the queue, and hold its spell conjure sub-action until released via
    /// [`EffectClockControl::release_conjure`].
    HoldConjure,
}

/// Synchronous command-queue interceptor called before a command is added to an object's queue.
pub trait CommandGate: Send + Sync {
    /// Evaluates whether `command` may enter `object`'s queue.
    ///
    /// Implementations should avoid committing irreversible gameplay state here because a later
    /// gate may still veto the command with [`CommandDecision::Block`]; commit accepted state in
    /// [`Self::on_command_accepted`] instead.
    fn on_command(
        &self,
        world: &World,
        tables: &dyn Data,
        object: u32,
        command: &CommandData,
        source: CommandSource,
    ) -> CommandDecision;

    /// Called once all registered gates have accepted `command` (none returned
    /// [`CommandDecision::Block`]).
    fn on_command_accepted(
        &self,
        _world: &World,
        _tables: &dyn Data,
        _object: u32,
        _command: &CommandData,
        _source: CommandSource,
        _decision: CommandDecision,
    ) {
    }
}

/// Decision returned by an [`EffectGate`] before an effect is applied to an object.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum EffectDecision {
    /// Let the effect apply unchanged.
    #[default]
    Allow,
    /// Refuse the effect before engine/script apply handlers run (`Applied::Refused`).
    Block,
    /// Modify the effect before application (`amount` replaces `script.float[0]`, e.g. damage/heal;
    /// `duration_ms` replaces `effect.duration_ms`).
    Modify {
        amount: Option<f32>,
        duration_ms: Option<i32>,
    },
}

/// Synchronous effect-application interceptor called before an effect's engine or script handler runs.
pub trait EffectGate: Send + Sync {
    fn on_effect(&self, world: &World, tables: &dyn Data, holder: u32, effect: &EffectData) -> EffectDecision;
}

/// Keyed, prioritized effect-gate entry for multi-mod composition.
#[derive(Clone)]
struct KeyedEffectGate {
    id: String,
    priority: i32,
    gate: Arc<dyn EffectGate>,
}

/// Keyed, prioritized command-gate entry for multi-mod composition.
#[derive(Clone)]
struct KeyedGate {
    id: String,
    priority: i32,
    gate: Arc<dyn CommandGate>,
}

/// Global gameplay hook state installed in [`World`].
///
/// Supports multi-mod composition via keyed/prioritized command & effect gates, keyed pause suppression,
/// and multiplicative per-mod damage scaling factors.
#[derive(Resource)]
pub struct ModHooks {
    gates: Vec<KeyedGate>,
    effect_gates: Vec<KeyedEffectGate>,
    script_interceptors: Vec<KeyedScriptInterceptor>,
    /// Legacy global flag; combined with [`Self::script_pause_suppressors`].
    pub suppress_script_pause: bool,
    script_pause_suppressors: HashSet<String>,
    /// Legacy global multiplier; combined with [`Self::damage_scale_factors`].
    pub damage_scale_multiplier: f32,
    damage_scale_factors: HashMap<String, f32>,
}

impl Default for ModHooks {
    fn default() -> Self {
        Self {
            gates: Vec::new(),
            effect_gates: Vec::new(),
            script_interceptors: Vec::new(),
            suppress_script_pause: false,
            script_pause_suppressors: HashSet::new(),
            damage_scale_multiplier: 1.0,
            damage_scale_factors: HashMap::new(),
        }
    }
}

impl ModHooks {
    /// Registers an anonymous synchronous command gate at priority `0`.
    pub fn add_command_gate(&mut self, gate: Arc<dyn CommandGate>) {
        let id = format!("__anon_{}", self.gates.len());
        self.add_command_gate_keyed(id, 0, gate);
    }

    /// Registers or replaces a keyed command gate with an explicit `priority` (lower runs first).
    pub fn add_command_gate_keyed(&mut self, id: impl Into<String>, priority: i32, gate: Arc<dyn CommandGate>) {
        let id = id.into();
        self.gates.retain(|entry| entry.id != id);
        self.gates.push(KeyedGate { id, priority, gate });
        self.gates.sort_by_key(|entry| entry.priority);
    }

    /// Removes a previously registered keyed command gate.
    pub fn remove_command_gate(&mut self, id: &str) {
        self.gates.retain(|entry| entry.id != id);
    }

    /// Removes all registered command gates.
    pub fn clear_command_gates(&mut self) {
        self.gates.clear();
    }

    /// Whether any command gate is currently installed.
    pub fn has_command_gates(&self) -> bool {
        !self.gates.is_empty()
    }

    /// Clones the active command gate handles in priority order so evaluation can read `&World` without holding a
    /// borrow on `ModHooks`.
    pub(crate) fn gates_snapshot(&self) -> Vec<Arc<dyn CommandGate>> {
        self.gates.iter().map(|entry| entry.gate.clone()).collect()
    }

    /// Registers or replaces a keyed effect gate with an explicit `priority` (lower runs first).
    pub fn add_effect_gate_keyed(&mut self, id: impl Into<String>, priority: i32, gate: Arc<dyn EffectGate>) {
        let id = id.into();
        self.effect_gates.retain(|entry| entry.id != id);
        self.effect_gates.push(KeyedEffectGate { id, priority, gate });
        self.effect_gates.sort_by_key(|entry| entry.priority);
    }

    /// Removes a previously registered keyed effect gate.
    pub fn remove_effect_gate(&mut self, id: &str) {
        self.effect_gates.retain(|entry| entry.id != id);
    }

    /// Removes all registered effect gates.
    pub fn clear_effect_gates(&mut self) {
        self.effect_gates.clear();
    }

    /// Whether any effect gate is currently installed.
    pub fn has_effect_gates(&self) -> bool {
        !self.effect_gates.is_empty()
    }

    /// Returns registered effect gate `(id, priority)` entries for inspection/debugging.
    pub fn effect_gate_descriptors(&self) -> Vec<(String, i32)> {
        self.effect_gates.iter().map(|e| (e.id.clone(), e.priority)).collect()
    }

    pub(crate) fn effect_gates_snapshot(&self) -> Vec<Arc<dyn EffectGate>> {
        self.effect_gates.iter().map(|entry| entry.gate.clone()).collect()
    }

    /// Registers or replaces a keyed NWScript command interceptor with `priority` (lower runs first).
    pub fn add_script_interceptor_keyed(
        &mut self,
        id: impl Into<String>,
        priority: i32,
        interceptor: Arc<dyn ScriptCommandInterceptor>,
    ) {
        let id = id.into();
        self.script_interceptors.retain(|entry| entry.id != id);
        self.script_interceptors.push(KeyedScriptInterceptor {
            id,
            priority,
            interceptor,
        });
        self.script_interceptors.sort_by_key(|entry| entry.priority);
    }

    /// Removes a previously registered keyed NWScript command interceptor.
    pub fn remove_script_interceptor(&mut self, id: &str) {
        self.script_interceptors.retain(|entry| entry.id != id);
    }

    /// Removes all registered NWScript command interceptors.
    pub fn clear_script_interceptors(&mut self) {
        self.script_interceptors.clear();
    }

    /// Whether any NWScript command interceptor is currently installed.
    pub fn has_script_interceptors(&self) -> bool {
        !self.script_interceptors.is_empty()
    }

    /// Returns registered command gate `(id, priority)` entries for inspection/debugging.
    pub fn gate_descriptors(&self) -> Vec<(String, i32)> {
        self.gates.iter().map(|e| (e.id.clone(), e.priority)).collect()
    }

    /// Returns registered NWScript interceptor `(id, priority)` entries for inspection/debugging.
    pub fn script_interceptor_descriptors(&self) -> Vec<(String, i32)> {
        self.script_interceptors
            .iter()
            .map(|e| (e.id.clone(), e.priority))
            .collect()
    }

    pub(crate) fn script_interceptors_snapshot(&self) -> Vec<Arc<dyn ScriptCommandInterceptor>> {
        self.script_interceptors
            .iter()
            .map(|entry| entry.interceptor.clone())
            .collect()
    }

    /// Enables or disables script `ToggleGamePause` suppression for `mod_id`.
    pub fn set_suppress_script_pause(&mut self, mod_id: impl Into<String>, suppress: bool) {
        let id = mod_id.into();
        if suppress {
            self.script_pause_suppressors.insert(id);
        } else {
            self.script_pause_suppressors.remove(&id);
        }
        self.suppress_script_pause = !self.script_pause_suppressors.is_empty();
    }

    /// Returns whether any mod currently suppresses script `ToggleGamePause`.
    pub fn is_script_pause_suppressed(&self) -> bool {
        self.suppress_script_pause || !self.script_pause_suppressors.is_empty()
    }

    /// Sets or clears a multiplicative damage-scale factor for `mod_id` (`1.0` clears it).
    pub fn set_damage_scale_factor(&mut self, mod_id: impl Into<String>, factor: f32) {
        let id = mod_id.into();
        if !factor.is_finite() || (factor - 1.0).abs() < 1e-6 {
            self.damage_scale_factors.remove(&id);
        } else {
            self.damage_scale_factors.insert(id, factor);
        }
    }

    /// Effective combined damage multiplier across all active mods.
    pub fn effective_damage_scale(&self) -> f32 {
        let mut combined = if self.damage_scale_multiplier.is_finite() {
            self.damage_scale_multiplier
        } else {
            1.0
        };
        for &factor in self.damage_scale_factors.values() {
            if factor.is_finite() {
                combined *= factor;
            }
        }
        combined
    }

    /// Applies the combined mod damage scaling to a `PROPERTY_ATTRIBUTE_DAMAGE_SCALE` read.
    pub fn apply_damage_scale(&self, base_scale: f32) -> f32 {
        let combined = self.effective_damage_scale();
        if (combined - 1.0).abs() < 1e-6 || !combined.is_finite() {
            return base_scale;
        }
        base_scale.max(1.0) * combined
    }
}

/// Record emitted when any object's current command completes, fails, or is cleared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandEndedRecord {
    pub object: u32,
    pub kind: i32,
    pub status: i32,
    pub ability: i32,
    pub target: u32,
    pub player_issued: bool,
}

/// Record emitted when the engine/script starts or resets a creature ability cooldown.
#[derive(Clone, Debug, PartialEq)]
pub struct CooldownSetRecord {
    pub creature: u32,
    pub ability: i32,
    pub item_tag: String,
    pub duration: f32,
}

/// Record emitted when a damage effect is applied to an object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamageDealtRecord {
    pub attacker: u32,
    pub target: u32,
    pub amount: f32,
    pub damage_type: i32,
    pub ability_id: i32,
}

/// Record emitted when a creature begins executing an ability/spell (`USE_ABILITY`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpellCastRecord {
    pub caster: u32,
    pub ability: i32,
    pub target: Option<u32>,
    pub location: Option<Vec3>,
}

/// Record emitted when an effect is successfully applied to an object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectAppliedRecord {
    pub holder: u32,
    pub creator: u32,
    pub effect_id: i32,
    pub effect_type: i32,
    pub duration_type: i32,
    pub duration: f32,
    pub ability_id: i32,
}

/// Record emitted when an active effect is removed or expires on an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectRemovedRecord {
    pub holder: u32,
    pub creator: u32,
    pub effect_id: i32,
    pub effect_type: i32,
    pub ability_id: i32,
}

/// Record emitted when a creature finishes dying (`EVENT_TYPE_DEATH`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CreatureDiedRecord {
    pub creature: u32,
    pub killer: u32,
}

/// Core event ring drained each frame by the mod host into Bevy `Message`s.
#[derive(Resource, Default, Debug)]
pub struct ModCoreEvents {
    command_ended: Vec<CommandEndedRecord>,
    cooldown_set: Vec<CooldownSetRecord>,
    damage_dealt: Vec<DamageDealtRecord>,
    spell_cast: Vec<SpellCastRecord>,
    effect_applied: Vec<EffectAppliedRecord>,
    effect_removed: Vec<EffectRemovedRecord>,
    creature_died: Vec<CreatureDiedRecord>,
    game_loaded: bool,
}

impl ModCoreEvents {
    pub fn push_command_ended(&mut self, record: CommandEndedRecord) {
        self.command_ended.push(record);
    }

    pub fn take_command_ended(&mut self) -> Vec<CommandEndedRecord> {
        std::mem::take(&mut self.command_ended)
    }

    pub fn push_cooldown_set(&mut self, record: CooldownSetRecord) {
        self.cooldown_set.push(record);
    }

    pub fn take_cooldown_set(&mut self) -> Vec<CooldownSetRecord> {
        std::mem::take(&mut self.cooldown_set)
    }

    pub fn push_damage_dealt(&mut self, record: DamageDealtRecord) {
        self.damage_dealt.push(record);
    }

    pub fn take_damage_dealt(&mut self) -> Vec<DamageDealtRecord> {
        std::mem::take(&mut self.damage_dealt)
    }

    pub fn push_spell_cast(&mut self, record: SpellCastRecord) {
        self.spell_cast.push(record);
    }

    pub fn take_spell_cast(&mut self) -> Vec<SpellCastRecord> {
        std::mem::take(&mut self.spell_cast)
    }

    pub fn push_effect_applied(&mut self, record: EffectAppliedRecord) {
        self.effect_applied.push(record);
    }

    pub fn take_effect_applied(&mut self) -> Vec<EffectAppliedRecord> {
        std::mem::take(&mut self.effect_applied)
    }

    pub fn push_effect_removed(&mut self, record: EffectRemovedRecord) {
        self.effect_removed.push(record);
    }

    pub fn take_effect_removed(&mut self) -> Vec<EffectRemovedRecord> {
        std::mem::take(&mut self.effect_removed)
    }

    pub fn push_creature_died(&mut self, record: CreatureDiedRecord) {
        self.creature_died.push(record);
    }

    pub fn take_creature_died(&mut self) -> Vec<CreatureDiedRecord> {
        std::mem::take(&mut self.creature_died)
    }

    pub fn mark_game_loaded(&mut self) {
        self.game_loaded = true;
    }

    pub fn take_game_loaded(&mut self) -> bool {
        std::mem::replace(&mut self.game_loaded, false)
    }
}

use bevy_ecs::reflect::ReflectResource;

/// Minimum delay (in milliseconds) for script timers (`DelayEvent` and `AreaOfEffect` destroy
/// timers) to be paused onto the mod-controlled clock while [`EffectClockControl::is_held`] is
/// active. Shorter delays (`< 1000 ms`) are sequencing hand-offs (e.g. shapeshifting, follow-up
/// hit events) and stay on the world clock.
pub const SCRIPT_TIMER_HOLD_MIN_MS: i64 = 1000;

/// A delayed script or AoE-destroy event paused on [`EffectClockControl`] until its owner's
/// (or the shared round) clock has advanced past `remaining_ms`.
#[derive(Clone, Debug)]
pub struct HeldScriptTimer {
    pub to: u32,
    pub caller: u32,
    pub remaining_ms: i64,
    pub queued: crate::scripting::events::Queued,
}

fn take_shared_delta_ms(seen_map: &mut HashMap<u32, u64>, shared_total_ms: u64, object: u32) -> u64 {
    let seen = seen_map.entry(object).or_insert(0);
    let delta = shared_total_ms.saturating_sub(*seen);
    *seen = shared_total_ms;
    delta
}

/// Controls temporary effect aging, creature regeneration, ability cooldowns, delayed script
/// timers, and held spell conjures for mods that manage combat time (such as turn-based combat).
#[derive(Resource, Default, Debug, bevy_reflect::Reflect)]
#[reflect(Resource)]
pub struct EffectClockControl {
    held: bool,
    own_clocks: HashSet<u32>,
    shared_total_ms: u64,
    #[reflect(ignore)]
    shared_seen_effects: HashMap<u32, u64>,
    #[reflect(ignore)]
    shared_seen_regen: HashMap<u32, u64>,
    #[reflect(ignore)]
    shared_seen_cooldowns: HashMap<u32, u64>,
    #[reflect(ignore)]
    own_effect_ms: HashMap<u32, u32>,
    #[reflect(ignore)]
    own_regen_ms: HashMap<u32, u32>,
    /// `(holder, effect_step_ms, natural_ms)` cached for the active effect-aging pass.
    #[reflect(ignore)]
    active_effect_step: Option<(u32, u32, u32)>,
    held_conjures: HashSet<u32>,
    #[reflect(ignore)]
    release_conjures: HashSet<u32>,
    #[reflect(ignore)]
    timers_captured: bool,
    #[reflect(ignore)]
    held_script_timers: Vec<HeldScriptTimer>,
}

impl EffectClockControl {
    /// Holds or releases temporary effect aging, regeneration, cooldown ticking, and delayed
    /// script timers. Releasing clears all per-creature clock assignments and held conjures;
    /// any held script timers are restored to `EventQueue` on the next sync.
    pub fn set_held(&mut self, held: bool) {
        if self.held == held {
            return;
        }
        self.held = held;
        self.shared_total_ms = 0;
        self.shared_seen_effects.clear();
        self.shared_seen_regen.clear();
        self.shared_seen_cooldowns.clear();
        self.own_effect_ms.clear();
        self.own_regen_ms.clear();
        self.active_effect_step = None;
        self.timers_captured = false;
        if !held {
            self.own_clocks.clear();
            self.held_conjures.clear();
            self.release_conjures.clear();
        }
    }

    pub fn is_held(&self) -> bool {
        self.held
    }

    /// Assigns a creature to its own clock (advanced via [`Self::advance_object_ms`]) or returns it
    /// to the shared round clock (advanced via [`Self::advance_shared_ms`]).
    pub fn set_own_clock(&mut self, object: u32, own: bool) {
        if own {
            self.own_clocks.insert(object);
        } else {
            self.own_clocks.remove(&object);
            self.own_effect_ms.remove(&object);
            self.own_regen_ms.remove(&object);
            self.shared_seen_effects.insert(object, self.shared_total_ms);
            self.shared_seen_regen.insert(object, self.shared_total_ms);
            self.shared_seen_cooldowns.insert(object, self.shared_total_ms);
        }
    }

    pub fn has_own_clock(&self, object: u32) -> bool {
        self.own_clocks.contains(&object)
    }

    /// Advances the shared clock (areas, bystanders, objects not on an own clock) by `ms`.
    pub fn advance_shared_ms(&mut self, ms: u32) {
        if self.held && ms > 0 {
            self.shared_total_ms = self.shared_total_ms.saturating_add(u64::from(ms));
            let step = i64::from(ms);
            for timer in &mut self.held_script_timers {
                if !self.own_clocks.contains(&timer.to) {
                    timer.remaining_ms = timer.remaining_ms.saturating_sub(step);
                }
            }
        }
    }

    /// Advances one creature's own clock (its temporary effects, regeneration, and held script
    /// timers) by `ms`.
    pub fn advance_object_ms(&mut self, object: u32, ms: u32) {
        if self.held && ms > 0 {
            let eff = self.own_effect_ms.entry(object).or_default();
            *eff = eff.saturating_add(ms);
            let reg = self.own_regen_ms.entry(object).or_default();
            *reg = reg.saturating_add(ms);
            if self.own_clocks.contains(&object) {
                let step = i64::from(ms);
                for timer in &mut self.held_script_timers {
                    if timer.to == object {
                        timer.remaining_ms = timer.remaining_ms.saturating_sub(step);
                    }
                }
            }
        }
    }

    /// Begins an effect-aging pass for `holder`, consuming its pending step once and caching it for
    /// any re-entrant [`crate::game::effects::age`] callbacks on the same holder.
    pub(crate) fn begin_holder_effect_step(&mut self, holder: u32, natural_ms: u32) -> u32 {
        let step = self.take_effect_step_ms(holder, natural_ms);
        self.active_effect_step = Some((holder, step, natural_ms));
        step
    }

    /// Reads the cached effect-aging step for `holder` during an active pass, or `natural_ms` when
    /// not held.
    pub(crate) fn current_holder_effect_step(&self, holder: u32, natural_ms: u32) -> u32 {
        if !self.held {
            return natural_ms;
        }
        match self.active_effect_step {
            Some((active, step, _)) if active == holder => step,
            _ => 0,
        }
    }

    /// Effect-aging step for a spell's conjure visual effect (`HELD_MARK != 0`): pauses while the
    /// caster's conjure is held across turns, and ages in real time otherwise so conjure visuals
    /// stay in sync with the conjure animation.
    pub(crate) fn conjure_visual_step_ms(&self, holder: u32, natural_ms: u32) -> u32 {
        if !self.held {
            return natural_ms;
        }
        if self.held_conjures.contains(&holder) {
            return 0;
        }
        match self.active_effect_step {
            Some((active, _, cached_natural)) if active == holder => cached_natural,
            _ => natural_ms,
        }
    }

    /// Ends the active effect-aging pass for `holder`.
    pub(crate) fn end_holder_effect_step(&mut self, holder: u32) {
        if self.active_effect_step.is_some_and(|(active, _, _)| active == holder) {
            self.active_effect_step = None;
        }
    }

    /// Computes the effect-aging step in milliseconds for `holder` during an update tick.
    pub(crate) fn take_effect_step_ms(&mut self, holder: u32, natural_ms: u32) -> u32 {
        if !self.held {
            return natural_ms;
        }
        if self.own_clocks.contains(&holder) {
            return self.own_effect_ms.remove(&holder).unwrap_or(0);
        }
        let delta = take_shared_delta_ms(&mut self.shared_seen_effects, self.shared_total_ms, holder);
        u32::try_from(delta).unwrap_or(u32::MAX)
    }

    /// Computes the regeneration step in milliseconds for `creature` during an update tick.
    pub(crate) fn take_regen_step_ms(&mut self, creature: u32, natural_ms: f32) -> f32 {
        if !self.held {
            return natural_ms;
        }
        if self.own_clocks.contains(&creature) {
            return self.own_regen_ms.remove(&creature).unwrap_or(0) as f32;
        }
        take_shared_delta_ms(&mut self.shared_seen_regen, self.shared_total_ms, creature) as f32
    }

    /// Computes the cooldown tick in seconds for `creature` during an update tick.
    ///
    /// Creatures on their own clock return `0.0` so real-time ticks never drain their cooldowns
    /// (the mod advances them explicitly on turn clocks via `set_cooldown`). Bystanders not on an
    /// own clock tick on the shared round clock.
    pub(crate) fn take_cooldown_step_secs(&mut self, creature: u32, natural_secs: f32) -> f32 {
        if !self.held {
            return natural_secs;
        }
        if self.own_clocks.contains(&creature) {
            return 0.0;
        }
        take_shared_delta_ms(&mut self.shared_seen_cooldowns, self.shared_total_ms, creature) as f32 / 1000.0
    }

    /// Keeps a bystander with no active cooldowns synced to `shared_total_ms` so a cooldown started
    /// in a later round is not retroactively docked earlier rounds' elapsed time.
    pub(crate) fn sync_shared_cooldown(&mut self, creature: u32) {
        if self.held && !self.own_clocks.contains(&creature) {
            self.shared_seen_cooldowns.insert(creature, self.shared_total_ms);
        }
    }

    /// Parks a delayed script or AoE-destroy event while the clock is held.
    pub(crate) fn hold_script_timer(&mut self, timer: HeldScriptTimer) {
        self.held_script_timers.push(timer);
    }

    pub(crate) fn needs_timer_capture(&self) -> bool {
        self.held && !self.timers_captured
    }

    pub(crate) fn mark_timers_captured(&mut self) {
        self.timers_captured = true;
    }

    /// Removes and returns all held script timers whose countdown has reached `<= 0`.
    pub(crate) fn take_due_script_timers(&mut self) -> Vec<HeldScriptTimer> {
        let mut due = Vec::new();
        let mut i = 0;
        while i < self.held_script_timers.len() {
            if self.held_script_timers[i].remaining_ms <= 0 {
                due.push(self.held_script_timers.remove(i));
            } else {
                i += 1;
            }
        }
        due
    }

    /// Drains all held script timers (used when releasing the clock back to real time).
    pub(crate) fn take_all_held_script_timers(&mut self) -> Vec<HeldScriptTimer> {
        std::mem::take(&mut self.held_script_timers)
    }

    /// Read-only view of currently held script timers (for save serialization and tests).
    pub fn held_script_timers(&self) -> &[HeldScriptTimer] {
        &self.held_script_timers
    }

    /// Holds or releases a caster's spell conjure animation so it waits across turns until paid.
    pub fn set_conjure_held(&mut self, caster: u32, held: bool) {
        if held {
            self.held_conjures.insert(caster);
            self.release_conjures.remove(&caster);
        } else {
            self.held_conjures.remove(&caster);
            self.release_conjures.remove(&caster);
        }
    }

    /// Marks a held conjure ready to complete on its next update step.
    pub fn release_conjure(&mut self, caster: u32) -> bool {
        if self.held_conjures.contains(&caster) {
            self.release_conjures.insert(caster);
            true
        } else {
            false
        }
    }

    pub fn is_conjure_held(&self, caster: u32) -> bool {
        self.held_conjures.contains(&caster)
    }

    pub(crate) fn take_conjure_release(&mut self, caster: u32) -> bool {
        if self.release_conjures.remove(&caster) {
            self.held_conjures.remove(&caster);
            true
        } else {
            false
        }
    }
}

impl World {
    pub fn mod_hooks(&self) -> &ModHooks {
        self.ecs().resource::<ModHooks>()
    }

    pub fn mod_hooks_mut(&mut self) -> &mut ModHooks {
        self.ecs_mut().resource_mut::<ModHooks>().into_inner()
    }

    pub fn mod_core_events(&self) -> &ModCoreEvents {
        self.ecs().resource::<ModCoreEvents>()
    }

    pub fn mod_core_events_mut(&mut self) -> &mut ModCoreEvents {
        self.ecs_mut().resource_mut::<ModCoreEvents>().into_inner()
    }

    pub fn effect_clock(&self) -> &EffectClockControl {
        self.ecs().resource::<EffectClockControl>()
    }

    pub fn effect_clock_mut(&mut self) -> &mut EffectClockControl {
        self.ecs_mut().resource_mut::<EffectClockControl>().into_inner()
    }

    /// Evaluates all registered command gates for an incoming command, then notifies every gate
    /// via [`CommandGate::on_command_accepted`] only if no gate vetoed the command.
    pub fn evaluate_command_gates(
        &self,
        tables: &dyn Data,
        object: u32,
        command: &CommandData,
        source: CommandSource,
    ) -> CommandDecision {
        if !self.mod_hooks().has_command_gates() {
            return CommandDecision::Allow;
        }
        let gates = self.mod_hooks().gates_snapshot();
        let mut decision = CommandDecision::Allow;
        for gate in &gates {
            match gate.on_command(self, tables, object, command, source) {
                CommandDecision::Allow => {}
                CommandDecision::Block => return CommandDecision::Block,
                CommandDecision::HoldConjure => decision = CommandDecision::HoldConjure,
            }
        }
        for gate in &gates {
            gate.on_command_accepted(self, tables, object, command, source, decision);
        }
        decision
    }

    /// Evaluates all registered effect gates for an incoming effect in priority order.
    /// Returns `false` if any gate blocks the effect; applies any [`EffectDecision::Modify`]
    /// overrides directly to `effect`.
    pub fn evaluate_effect_gates(&self, tables: &dyn Data, holder: u32, effect: &mut EffectData) -> bool {
        if !self.mod_hooks().has_effect_gates() {
            return true;
        }
        let gates = self.mod_hooks().effect_gates_snapshot();
        for gate in &gates {
            match gate.on_effect(self, tables, holder, effect) {
                EffectDecision::Allow => {}
                EffectDecision::Block => return false,
                EffectDecision::Modify { amount, duration_ms } => {
                    if let Some(val) = amount
                        && val.is_finite()
                    {
                        effect.script.set(Float::at(0), val);
                    }
                    if let Some(ms) = duration_ms {
                        effect.duration_ms = ms.max(0);
                    }
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct BlockAll(Arc<AtomicUsize>);

    impl CommandGate for BlockAll {
        fn on_command(
            &self,
            _world: &World,
            _tables: &dyn Data,
            _object: u32,
            _command: &CommandData,
            _source: CommandSource,
        ) -> CommandDecision {
            self.0.fetch_add(1, Ordering::Relaxed);
            CommandDecision::Block
        }
    }

    #[test]
    fn damage_scale_preserves_floor_and_multiplies() {
        let mut hooks = ModHooks::default();
        assert_eq!(hooks.apply_damage_scale(0.5), 0.5);
        assert_eq!(hooks.apply_damage_scale(1.0), 1.0);
        hooks.damage_scale_multiplier = 2.0;
        assert_eq!(hooks.apply_damage_scale(0.5), 2.0);
        assert_eq!(hooks.apply_damage_scale(1.0), 2.0);
        assert_eq!(hooks.apply_damage_scale(1.5), 3.0);
    }

    #[test]
    fn effect_clock_separates_shared_and_own_clocks() {
        let mut clock = EffectClockControl::default();
        assert_eq!(clock.take_effect_step_ms(10, 50), 50);

        clock.set_held(true);
        clock.set_own_clock(10, true);
        assert_eq!(clock.take_effect_step_ms(10, 50), 0);
        assert_eq!(clock.take_effect_step_ms(20, 50), 0);

        clock.advance_shared_ms(4000);
        assert_eq!(clock.take_effect_step_ms(10, 50), 0);
        assert_eq!(clock.take_effect_step_ms(20, 50), 4000);
        assert_eq!(clock.take_effect_step_ms(20, 50), 0);

        clock.advance_object_ms(10, 1500);
        assert_eq!(clock.take_effect_step_ms(10, 50), 1500);
        assert_eq!(clock.take_effect_step_ms(10, 50), 0);

        clock.set_held(false);
        assert_eq!(clock.take_effect_step_ms(10, 33), 33);
    }

    #[test]
    fn command_gate_blocks_enqueued_commands() {
        let mut world = World::default();
        let hero = world.hero();
        let calls = Arc::new(AtomicUsize::new(0));
        world
            .mod_hooks_mut()
            .add_command_gate(Arc::new(BlockAll(calls.clone())));

        let cmd = CommandData {
            kind: crate::game::commands::WAIT,
            ..CommandData::default()
        };
        assert!(!world.add_command(hero, cmd));
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert!(world.idle(hero));
    }

    struct RecordingGate {
        decision: CommandDecision,
        evaluated: Arc<AtomicUsize>,
        accepted: Arc<AtomicUsize>,
    }

    impl CommandGate for RecordingGate {
        fn on_command(
            &self,
            _world: &World,
            _tables: &dyn Data,
            _object: u32,
            _command: &CommandData,
            _source: CommandSource,
        ) -> CommandDecision {
            self.evaluated.fetch_add(1, Ordering::Relaxed);
            self.decision
        }

        fn on_command_accepted(
            &self,
            _world: &World,
            _tables: &dyn Data,
            _object: u32,
            _command: &CommandData,
            _source: CommandSource,
            _decision: CommandDecision,
        ) {
            self.accepted.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn later_gate_veto_prevents_earlier_gate_commit_and_conjure_hold() {
        let mut world = World::default();
        let hero = world.hero();
        let first_eval = Arc::new(AtomicUsize::new(0));
        let first_acc = Arc::new(AtomicUsize::new(0));
        let veto_calls = Arc::new(AtomicUsize::new(0));

        world.mod_hooks_mut().add_command_gate_keyed(
            "first",
            0,
            Arc::new(RecordingGate {
                decision: CommandDecision::HoldConjure,
                evaluated: first_eval.clone(),
                accepted: first_acc.clone(),
            }),
        );
        world
            .mod_hooks_mut()
            .add_command_gate_keyed("veto", 10, Arc::new(BlockAll(veto_calls.clone())));

        let cmd = CommandData {
            kind: crate::game::commands::ATTACK,
            ..CommandData::default()
        };
        assert!(!world.add_command(hero, cmd));
        assert_eq!(first_eval.load(Ordering::Relaxed), 1);
        assert_eq!(veto_calls.load(Ordering::Relaxed), 1);
        assert_eq!(first_acc.load(Ordering::Relaxed), 0);
        assert!(!world.effect_clock().is_conjure_held(hero));
        assert!(world.idle(hero));

        // Removing the vetoing gate lets the earlier gate commit normally.
        world.mod_hooks_mut().remove_command_gate("veto");
        let cmd2 = CommandData {
            kind: crate::game::commands::ATTACK,
            ..CommandData::default()
        };
        assert!(world.add_command(hero, cmd2));
        assert_eq!(first_acc.load(Ordering::Relaxed), 1);
        assert!(world.effect_clock().is_conjure_held(hero));
    }

    struct InterceptCmd {
        target_cmd: u16,
        calls: Arc<AtomicUsize>,
    }

    impl ScriptCommandInterceptor for InterceptCmd {
        fn on_call(&self, _world: &World, _machine: &mut Machine, command: u16, args: u8) -> ScriptCallDecision {
            if command == self.target_cmd {
                self.calls.fetch_add(1, Ordering::Relaxed);
                return ScriptCallDecision::Block {
                    pop_args: usize::from(args),
                    return_value: Some(Value::Int(42)),
                };
            }
            ScriptCallDecision::Allow
        }
    }

    #[test]
    fn script_interceptor_blocks_and_returns_value() {
        use crate::scripting::commands::Functions;
        use crate::scripting::machine::Host;

        let mut world = World::default();
        let calls = Arc::new(AtomicUsize::new(0));
        world.mod_hooks_mut().add_script_interceptor_keyed(
            "test_intercept",
            0,
            Arc::new(InterceptCmd {
                target_cmd: 7,
                calls: calls.clone(),
            }),
        );
        let mut machine = Machine::default();
        // Block consumes exactly the command arguments. Earlier VM cells must survive the call.
        machine.push(Value::Int(99));
        machine.push(Value::Int(123));
        {
            let mut f = Functions::new(crate::game::Game::bare(&mut world));
            f.call(&mut machine, 7, 1).expect("intercepted call succeeds");
        }
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert_eq!(machine.stack(), &[Value::Int(99), Value::Int(42)]);
    }

    #[test]
    fn effect_clock_freezes_own_clock_cooldowns_and_steps_bystanders_on_shared_clock() {
        let mut clock = EffectClockControl::default();
        assert_eq!(clock.take_cooldown_step_secs(10, 0.5), 0.5);

        clock.set_held(true);
        clock.set_own_clock(10, true);
        assert_eq!(clock.take_cooldown_step_secs(10, 0.5), 0.0);
        assert_eq!(clock.take_cooldown_step_secs(20, 0.5), 0.0);

        // Even advancing object 10's own clock leaves cooldown stepping at 0.0 (mod drives
        // combatant cooldowns explicitly via set_cooldown).
        clock.advance_object_ms(10, 4000);
        assert_eq!(clock.take_cooldown_step_secs(10, 0.5), 0.0);

        // Bystander 20 ticks on the shared round clock; bystander 30 synced before round end
        // does not get retroactively charged when it later acquires a cooldown.
        clock.sync_shared_cooldown(30);
        clock.advance_shared_ms(4000);
        clock.sync_shared_cooldown(30);
        assert_eq!(clock.take_cooldown_step_secs(20, 0.5), 4.0);
        assert_eq!(clock.take_cooldown_step_secs(20, 0.5), 0.0);
        assert_eq!(clock.take_cooldown_step_secs(30, 0.5), 0.0);

        clock.set_held(false);
        assert_eq!(clock.take_cooldown_step_secs(10, 0.25), 0.25);
    }

    #[test]
    fn effect_clock_conjure_visual_step_follows_conjure_hold() {
        let mut clock = EffectClockControl::default();
        clock.set_held(true);
        clock.set_own_clock(10, true);
        clock.begin_holder_effect_step(10, 33);
        // Active conjure (not held across turns) ages in real time.
        assert_eq!(clock.conjure_visual_step_ms(10, 33), 33);
        // Held conjure pauses its visual.
        clock.set_conjure_held(10, true);
        assert_eq!(clock.conjure_visual_step_ms(10, 33), 0);
        // Releasing lets it age in real time again.
        clock.set_conjure_held(10, false);
        assert_eq!(clock.conjure_visual_step_ms(10, 33), 33);
        clock.end_holder_effect_step(10);
    }

    #[test]
    fn held_script_timers_respect_threshold_own_vs_shared_clock_and_restore_on_release() {
        use crate::scripting::events::EventData;
        use crate::world::state::object::ObjectType;

        let mut world = World::default();
        let fighter = world.hero();
        let area = world.module();
        let aoe = world.add(ObjectType::AreaOfEffect, "inferno", "", area, Vec3::ZERO);

        // Pre-existing 3s timer queued before combat enters turn-based mode should be captured.
        assert!(world.add_event_delta_time(fighter, 0, 3000, EventData::new(901), Some("dot".into())));

        world.effect_clock_mut().set_held(true);
        world.effect_clock_mut().set_own_clock(fighter, true);
        world.sync_held_script_timers();

        // Newly queued < 1000ms timer stays live in EventQueue; >= 1000ms timers are held.
        assert!(world.add_event_delta_time(fighter, 0, 500, EventData::new(902), None));
        assert!(world.add_event_delta_time(area, 0, 4000, EventData::new(903), Some("plot".into())));
        assert!(world.add_event_delta_time(
            aoe,
            0,
            8000,
            crate::scripting::event_types::plain::event(crate::world::destroy::DESTROY_EVENT, fighter, aoe),
            None,
        ));
        assert_eq!(world.queue_len(), 1, "only <1000ms event should remain on EventQueue");
        assert_eq!(world.effect_clock().held_script_timers().len(), 3);

        // Advancing world time alone must NOT fire any held timers.
        world.advance_clock(60.0);
        world.sync_held_script_timers();
        assert_eq!(world.effect_clock().held_script_timers().len(), 3);

        // Advancing shared clock 4000ms fires the area plot timer (4000ms) and reduces the AoE
        // destroy timer (8000 -> 4000ms), while leaving the own-clock fighter timer untouched.
        world.effect_clock_mut().advance_shared_ms(4000);
        world.sync_held_script_timers();
        assert_eq!(world.effect_clock().held_script_timers().len(), 2);
        let due_events = world.pending_events();
        assert!(
            due_events
                .iter()
                .any(|&(to, q)| to == area && q.event.kind == 903 && q.script.as_deref() == Some("plot"))
        );

        // Advancing fighter's own clock 3000ms fires fighter's DoT timer.
        world.effect_clock_mut().advance_object_ms(fighter, 3000);
        world.sync_held_script_timers();
        assert_eq!(world.effect_clock().held_script_timers().len(), 1);
        assert!(
            world
                .pending_events()
                .iter()
                .any(|&(to, q)| to == fighter && q.event.kind == 901 && q.script.as_deref() == Some("dot"))
        );

        // Releasing the clock restores the remaining AoE destroy timer with 4000ms left.
        let now = world.world_ms();
        world.effect_clock_mut().set_held(false);
        world.sync_held_script_timers();
        assert!(world.effect_clock().held_script_timers().is_empty());
        assert!(world.pending_events().iter().any(|&(to, q)| {
            to == aoe && q.event.plain == Some(crate::world::destroy::DESTROY_EVENT) && q.at == now + 4000
        }));
    }

    #[test]
    fn effect_gates_can_modify_and_block_effects_in_priority_order() {
        use crate::game::effects::{DURATION_TEMPORARY, TYPE_DAMAGE, engine_adds};
        use crate::world::state::object::ObjectType;

        struct ScaleDamage;
        impl EffectGate for ScaleDamage {
            fn on_effect(&self, _: &World, _: &dyn Data, _: u32, effect: &EffectData) -> EffectDecision {
                if effect.kind == TYPE_DAMAGE {
                    let cur = effect.script.floats().first().copied().unwrap_or(0.0);
                    EffectDecision::Modify {
                        amount: Some(cur * 0.5),
                        duration_ms: Some(2500),
                    }
                } else {
                    EffectDecision::Allow
                }
            }
        }

        struct BlockStun;
        impl EffectGate for BlockStun {
            fn on_effect(&self, _: &World, _: &dyn Data, _: u32, effect: &EffectData) -> EffectDecision {
                if effect.kind == paragon_types::constants::effect::STUN {
                    EffectDecision::Block
                } else {
                    EffectDecision::Allow
                }
            }
        }

        let mut world = World::default();
        let target = world.add(ObjectType::Creature, "npc", "", world.module(), Vec3::ZERO);
        let attacker = world.hero();
        world
            .mod_hooks_mut()
            .add_effect_gate_keyed("scale", 0, Arc::new(ScaleDamage));
        world
            .mod_hooks_mut()
            .add_effect_gate_keyed("block", 10, Arc::new(BlockStun));

        // 1. Damage effect is halved and duration updated before reaching DamageDealtRecord.
        {
            let mut f = crate::scripting::delivery::functions(&mut world);
            engine_adds::apply_mod_effect(
                &mut f.game,
                target,
                attacker,
                TYPE_DAMAGE,
                DURATION_TEMPORARY,
                5.0,
                10001,
                &[1],
                &[40.0],
                &[],
            );
        }
        let dmg = world.mod_core_events_mut().take_damage_dealt();
        assert_eq!(dmg.len(), 1);
        assert!((dmg[0].amount - 20.0).abs() < 1e-4);
        assert_eq!(dmg[0].damage_type, 1);
        let applied = world.mod_core_events_mut().take_effect_applied();
        assert_eq!(applied.len(), 1);
        assert!((applied[0].duration - 2.5).abs() < 1e-4);

        // 2. Stun effect is blocked (marked invalid, never emitted as applied).
        {
            let mut f = crate::scripting::delivery::functions(&mut world);
            engine_adds::apply_mod_effect(
                &mut f.game,
                target,
                attacker,
                paragon_types::constants::effect::STUN,
                DURATION_TEMPORARY,
                3.0,
                0,
                &[],
                &[],
                &[],
            );
        }
        assert!(world.mod_core_events_mut().take_effect_applied().is_empty());
        assert!(
            world
                .effects(target)
                .unwrap()
                .valid()
                .all(|e| e.kind != paragon_types::constants::effect::STUN)
        );
    }
}
