//! High-level engine action queue executed by the host with full access to tables, scripts, and
//! talk tables.

use bevy_ecs::resource::Resource;
use paragon_math::math::Vec3;

/// Typed value stored in an object's `ScriptState::locals` table via [`ModAction::SetLocalVar`].
#[derive(Clone, Debug, PartialEq)]
pub enum LocalVarValue {
    Int(i32),
    Float(f32),
    String(String),
    Object(u32),
}

/// Specification of a gameplay effect applied through the full rules pipeline (`apply_effect_on_object`).
#[derive(Clone, Debug, PartialEq)]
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

/// One engine action requested by a mod.
#[derive(Clone, Debug, PartialEq)]
pub enum ModAction {
    /// Clears all non-static commands on `creature` (`hard = true` interrupts the current step).
    ClearCommands { creature: u32, hard: bool },
    /// Switches the player's primary controlled party member.
    SelectControlled { creature: u32 },
    /// Immediately delivers a synthetic `EVENT_TYPE_COMMAND_COMPLETE` (wait succeeded) so standard
    /// and custom combat AI scripts run right away.
    PokeAi { creature: u32 },
    /// Queues a script-level plain attack from `attacker` on `target` (front of queue).
    QueueAttack { attacker: u32, target: u32 },
    /// Queues a script-level ability use from `caster` (front of queue).
    QueueUseAbility {
        caster: u32,
        ability: i32,
        target: Option<u32>,
        position: Option<Vec3>,
        conjure_secs: f32,
    },
    /// Queues a script-level move-to-object command stopping `within_meters` of `target`.
    QueueMoveToObject {
        creature: u32,
        target: u32,
        within_meters: f32,
    },
    /// Displays floating text above `target` (`color` is RGB hex, e.g., `0xFFD700`).
    DisplayFloaty { target: u32, text: String, color: u32 },
    /// Queues a module-level script event (for mod/script interoperability).
    SignalModuleEvent {
        event_id: i32,
        object: Option<u32>,
        int0: i32,
        int1: i32,
    },
    /// Sets an ability cooldown record to an exact `(remaining_secs, total_secs)` ratio (`0.0` ends
    /// the cooldown).
    SetCooldown {
        creature: u32,
        ability: i32,
        item_tag: String,
        remaining_secs: f32,
        total_secs: f32,
    },
    /// Removes all standing effects of `effect_type` on `creature`.
    RemoveEffectType { creature: u32, effect_type: i32 },
    /// Freezes or unfreezes a creature's animation playback.
    SetAnimationFrozen { creature: u32, frozen: bool },
    /// Pauses or unpauses the game world (`by_player` controls `UserPaused`).
    SetPaused { paused: bool, by_player: bool },
    /// Immediately turns `creature` to face `target`.
    FaceTarget { creature: u32, target: u32 },
    /// Spawns a native Dragon Age `vfx_base` visual effect (`vfx_row`) on `target` (or at `location`).
    /// Pass `duration_secs = None` for an instant one-shot VFX, `Some(0.0)` for permanent, or `Some(secs)` for timed.
    SpawnVfx {
        target: u32,
        vfx_row: i32,
        duration_secs: Option<f32>,
        location: Option<Vec3>,
        tag: i32,
    },
    /// Removes previously spawned `vfx_base` effects matching `vfx_row` (and optional `tag`) from `target`.
    RemoveVfx {
        target: u32,
        vfx_row: i32,
        tag: Option<i32>,
    },
    /// Queues a native `PLAY_ANIMATION` command (`animation_id` from `anim_base.gda`) on `creature`.
    PlayCreatureAnimation {
        creature: u32,
        animation_id: i32,
        interruptible: bool,
    },
    /// Sets a local variable on `object`'s `ScriptState` (updating lookup index and save dirty bit).
    SetLocalVar {
        object: u32,
        name: String,
        value: LocalVarValue,
    },
    /// Sets a plot flag through the full plot pipeline (plot script, map assists, journal, codex).
    SetPlotFlag {
        plot: String,
        flag: i32,
        value: bool,
        call_script: bool,
    },
    /// Applies a gameplay effect (damage, heal, stun, buff, debuff, etc.) through `apply_effect_on_object`.
    ApplyEffect(EffectSpec),
    /// Spawns a creature/placeable from a `.utc`/`.utp` template via `create_object`.
    SpawnObject {
        object_type: i32,
        template: String,
        position: Vec3,
        facing: f32,
        override_script: String,
    },
    /// Destroys a game object through vanilla `DestroyObject` semantics (`delay_ms` in milliseconds).
    DestroyObject { object: u32, delay_ms: i32 },
    /// Creates `count` items from `resref` (`.uti`) in `target`'s inventory.
    GiveItem {
        target: u32,
        resref: String,
        count: i32,
        tag: String,
    },
    /// Grants (`granted = true`) or removes (`granted = false`) an ability on `creature`.
    SetAbility { creature: u32, ability: i32, granted: bool },
    /// Executes a compiled `.ncs` script with `OBJECT_SELF = target`.
    RunScript { script: String, target: u32 },
}

/// Buffered engine actions flushed by the mod host after [`crate::ModStage::PreWorldTick`] and
/// [`crate::ModStage::PostWorldTick`].
#[derive(Resource, Default, Debug)]
pub struct ModActions {
    pending: Vec<ModAction>,
}

impl ModActions {
    pub fn push(&mut self, action: ModAction) {
        self.pending.push(action);
    }

    pub fn clear_commands(&mut self, creature: u32, hard: bool) {
        self.push(ModAction::ClearCommands { creature, hard });
    }

    pub fn select_controlled(&mut self, creature: u32) {
        self.push(ModAction::SelectControlled { creature });
    }

    pub fn poke_ai(&mut self, creature: u32) {
        self.push(ModAction::PokeAi { creature });
    }

    pub fn queue_attack(&mut self, attacker: u32, target: u32) {
        self.push(ModAction::QueueAttack { attacker, target });
    }

    pub fn queue_use_ability(
        &mut self,
        caster: u32,
        ability: i32,
        target: Option<u32>,
        position: Option<Vec3>,
        conjure_secs: f32,
    ) {
        self.push(ModAction::QueueUseAbility {
            caster,
            ability,
            target,
            position,
            conjure_secs,
        });
    }

    pub fn queue_move_to_object(&mut self, creature: u32, target: u32, within_meters: f32) {
        self.push(ModAction::QueueMoveToObject {
            creature,
            target,
            within_meters,
        });
    }

    pub fn display_floaty(&mut self, target: u32, text: impl Into<String>, color: u32) {
        self.push(ModAction::DisplayFloaty {
            target,
            text: text.into(),
            color,
        });
    }

    pub fn signal_module_event(&mut self, event_id: i32, object: Option<u32>, int0: i32, int1: i32) {
        self.push(ModAction::SignalModuleEvent {
            event_id,
            object,
            int0,
            int1,
        });
    }

    pub fn set_cooldown(
        &mut self,
        creature: u32,
        ability: i32,
        item_tag: impl Into<String>,
        remaining_secs: f32,
        total_secs: f32,
    ) {
        self.push(ModAction::SetCooldown {
            creature,
            ability,
            item_tag: item_tag.into(),
            remaining_secs,
            total_secs,
        });
    }

    pub fn remove_effect_type(&mut self, creature: u32, effect_type: i32) {
        self.push(ModAction::RemoveEffectType { creature, effect_type });
    }

    pub fn set_animation_frozen(&mut self, creature: u32, frozen: bool) {
        self.push(ModAction::SetAnimationFrozen { creature, frozen });
    }

    pub fn set_paused(&mut self, paused: bool, by_player: bool) {
        self.push(ModAction::SetPaused { paused, by_player });
    }

    pub fn face_target(&mut self, creature: u32, target: u32) {
        self.push(ModAction::FaceTarget { creature, target });
    }

    pub fn spawn_vfx(
        &mut self,
        target: u32,
        vfx_row: i32,
        duration_secs: Option<f32>,
        location: Option<Vec3>,
        tag: i32,
    ) {
        self.push(ModAction::SpawnVfx {
            target,
            vfx_row,
            duration_secs,
            location,
            tag,
        });
    }

    pub fn remove_vfx(&mut self, target: u32, vfx_row: i32, tag: Option<i32>) {
        self.push(ModAction::RemoveVfx { target, vfx_row, tag });
    }

    pub fn play_creature_animation(&mut self, creature: u32, animation_id: i32, interruptible: bool) {
        self.push(ModAction::PlayCreatureAnimation {
            creature,
            animation_id,
            interruptible,
        });
    }

    pub fn set_local_var(&mut self, object: u32, name: impl Into<String>, value: LocalVarValue) {
        self.push(ModAction::SetLocalVar {
            object,
            name: name.into(),
            value,
        });
    }

    pub fn set_plot_flag(&mut self, plot: impl Into<String>, flag: i32, value: bool, call_script: bool) {
        self.push(ModAction::SetPlotFlag {
            plot: plot.into(),
            flag,
            value,
            call_script,
        });
    }

    pub fn apply_effect(&mut self, spec: EffectSpec) {
        self.push(ModAction::ApplyEffect(spec));
    }

    pub fn spawn_object(
        &mut self,
        object_type: i32,
        template: impl Into<String>,
        position: Vec3,
        facing: f32,
        override_script: impl Into<String>,
    ) {
        self.push(ModAction::SpawnObject {
            object_type,
            template: template.into(),
            position,
            facing,
            override_script: override_script.into(),
        });
    }

    pub fn destroy_object(&mut self, object: u32, delay_ms: i32) {
        self.push(ModAction::DestroyObject { object, delay_ms });
    }

    pub fn give_item(&mut self, target: u32, resref: impl Into<String>, count: i32, tag: impl Into<String>) {
        self.push(ModAction::GiveItem {
            target,
            resref: resref.into(),
            count,
            tag: tag.into(),
        });
    }

    pub fn set_ability(&mut self, creature: u32, ability: i32, granted: bool) {
        self.push(ModAction::SetAbility {
            creature,
            ability,
            granted,
        });
    }

    pub fn run_script(&mut self, script: impl Into<String>, target: u32) {
        self.push(ModAction::RunScript {
            script: script.into(),
            target,
        });
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    pub fn drain(&mut self) -> Vec<ModAction> {
        std::mem::take(&mut self.pending)
    }
}
