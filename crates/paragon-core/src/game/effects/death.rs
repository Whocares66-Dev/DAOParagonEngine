//! A creature's death, as the effect that outranks every other.
//!
//! A creature dies by being given a death effect (type 7): its health reaching 0 gives it one of its own, a deathblow
//! gives it one whose creator is the killer, a spawn flagged dead gives it one or a simulated death. The death effect
//! is a death-duration effect of priority 999, so it owns the creature's animation over anything else, and no removal
//! by a script takes it: only the creature's health rising ends it.
//!
//! What happens, in order:
//! 1. **Given** ([`apply_death_effect`], [`deathblow_death`], [`spawn_dead`]): a second
//!    death on a creature that has one is refused unapplied ([`super::life`]).
//! 2. **Applied** (the death's step of [`super::life`]): its animation is read from the death tables, the creature's
//!    script hears APPLY_EFFECT and may refuse it; standing, it stops the creature's innate visuals (kept listed),
//!    begins the creature's dying ([`apply_death_natively`]) and is queued as its animation.
//! 3. **Played** (sub-action 51 of the execute-effect command, the host's clip): the death's row and how it is played
//!    ([`death_step`], [`execute_effect_holds_dead`]); each update brings the health down to 0
//!    ([`drop_dying_health`]) and, once the step is out, finishes the death ([`finish_death`]): DEATH runs on
//!    the creature's script, the party lets it go, its collision goes.
//! 4. **Ended** by the health rising
//!    ([`life::remove_death_effects`](crate::world::creature::life::remove_death_effects)): REMOVE_EFFECT, and the
//!    innate visuals shown again ([`restart_innate_visuals`]).
//!
//! The holder's two hooks ([`on_death`], [`on_revive`]) are the creature's: the look-at, the obstacle, the trigger
//! membership and the AI level follow its life.
//!
//! In the exe: `SEffectsHolder::ApplyDeathEffect` 0x007A1A40, `EffectsManager::ApplyDeathEffectHandler` 0x007A12E0,
//! `RemoveDeathEffectHandler` 0x007A1410, `SEffectsHolder::RemoveDeathEffects` 0x007A0D30, `HasTopDeathEffect`
//! 0x0079F4A0, `CSSubActionHandler::ExecuteEffect` 0x007AAC10 (its death branch), `CCCreature::ApplySpawnDead`
//! 0x006BF710, `SEffectsHolder_OnDeath` 0x006B3620 and `SEffectsHolder_OnRevive` 0x006B3690.
//!
//! Where Paragon departs: the exe times a death by its sub-action's clip; here
//! [`PendingDeath`] keeps each dying creature with its killer and the time its
//! death is due, which the host's clip sets ([`play_death`]).

mod animation;

pub(crate) use animation::{DEAD, ENGINE_INT_UNSYNC, get_death_animation};
pub use animation::{DeathPlay, death_placement, death_shown, death_step, execute_effect_holds_dead, killer_rows};

use super::life::Notify;
use super::{
    DURATION_DEATH, DURATION_INNATE, DURATION_PERMANENT, EffectData, EffectList, TYPE_DEATH, TYPE_VISUAL_EFFECT,
};
use crate::ai::movement::creature_stamps::{lift_on_death, place_current_obstacle};
use crate::game::Game;
use crate::game::data_arrays::{Flag, Int};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::death_effect::PendingDeath;
use crate::world::state::object::ObjectType;

/// A creature's death hook ran ([`on_death`], `SEffectsHolder_OnDeath` 0x006B3620): told on its entity, for the host's
/// part of the hook, the look-at neutral and the movement stopped.
#[derive(bevy_ecs::event::EntityEvent, Clone, Copy, Debug)]
pub struct DeathNotice {
    pub entity: bevy_ecs::entity::Entity,
}

/// A dying creature's ExecuteEffect begun again after it was cleared ([`death_command_started`]): told on its entity,
/// for the host to play the step's first tick once more and give its time with [`play_death`].
#[derive(bevy_ecs::event::EntityEvent, Clone, Copy, Debug)]
pub struct DeathRestart {
    pub entity: bevy_ecs::entity::Entity,
}

/// A creature's physics controller destroyed at its DEATH (`DestroyPhysicsController`, sub-action 51 after the event,
/// 0x007AAC10, with a decay behaviour other than 2; [`finish_death`]): told on its entity, for the host to take its
/// collision body away.
#[derive(bevy_ecs::event::EntityEvent, Clone, Copy, Debug)]
pub struct PhysicsReleased {
    pub entity: bevy_ecs::entity::Entity,
}

/// How long a death takes, in seconds, where the host plays no death animation: its creature's death is finished this
/// long after the death effect took it. The deadline uses the world clock so it stays precise in long sessions.
pub(crate) const DEATH_DELAY: f64 = 2.0;

/// anim_base's Die, the death's animation where its table has no cell or a 0 (`MOV EAX, 0xfa` at 0x005CA79A).
pub(super) const DIE_ANIMATION: i32 = 0xFA;

/// A creature's death hook, the holder's slot 0x78 (`SEffectsHolder_OnDeath` 0x006B3620), from both its callers (a
/// death without a SimulateDeath held, and a SimulateDeath with no death on top): the look-at back to neutral
/// (`GetLookAt` 0x0069E9D0, `ResetToNeutralNoRestart` 0x006CAB40) and the movement controller hard-stopped
/// (0x00A63AF0) are the host's, from [`DeathNotice`]. Lift the obstacle unless DecayBehaviour is 2 (0x006B364A), then
/// where the creature has an area (slot 0xA0, the JZ at 0x006B3671), `RefreshTriggerMembership` (CALL 0x006B367D)
/// inside the call; and last, area or none, the creature's slot 0x154 (the tail jump at 0x006B368E: `UpdateAILevel`
/// 0x006A53E0), which chooses its AI level again: a creature now dead is listed one level under its base (0x007C49B0).
pub(crate) fn on_death(world: &mut World, tables: &dyn Data, creature: u32) {
    if world.get(creature).is_none_or(|o| o.kind != ObjectType::Creature) {
        return;
    }
    world.tell_on(creature, |entity| DeathNotice { entity });
    lift_on_death(world, tables, creature); // CALL 0x00A627D0 at 0x006B365E
    // `refresh_trigger_membership` itself returns for a creature with no area (slot 0xA0).
    crate::game::combat::aoe::refresh_trigger_membership(world, creature); // CALL 0x006B367D
    crate::ai::ai_level::update_ai_level(world, creature); // JMP EDX at 0x006B368E, slot 0x154
}

/// `CCCreature::SEffectsHolder_OnRevive` (0x006B3690), the holder's slot 0x7C, from both its callers (a health change
/// from dead to alive without a SimulateDeath held, 0x006BC586's tail, and a SimulateDeath removed with no death
/// left, 0x007A09B0): its look-at enabled (`GetLookAt` 0x0069E9D0, `LookAt::Enable` 0x006CAB00 at 0x006B369D: the
/// host's, called on [`World::look_at`], as the death's `ResetToNeutralNoRestart` left it off); `PlaceObstacle`
/// (0x006A3BC0 at 0x006B36A4); `CreatePhysicsController(-1.0,
/// -1.0)` (0x006B1ED0 at 0x006B36BB, [`World::create_physics_controller`]): the creature risen where its corpse lay
/// is moved to the nearest safe place when that spot is not one (another creature stands there, the body was thrown
/// off the walk mesh); and last the creature's slot 0x154 (the tail jump at 0x006B36CB: `UpdateAILevel` 0x006A53E0),
/// its AI level chosen again for a living creature.
pub(crate) fn on_revive(world: &mut World, tables: &dyn Data, creature: u32) {
    if world.get(creature).is_none_or(|o| o.kind != ObjectType::Creature) {
        return;
    }
    if let Some(look) = world.look_at(creature) {
        look.enable(); // LookAt::Enable CALL 0x006CAB00 at 0x006B369D
    }
    world.create_physics_controller(tables, creature); // CALL 0x006B1ED0 at 0x006B36BB
    // The exe places before creating the controller, then OnPositionChanged places again if the
    // capsule snaps to safety. Write the settled footprint once, before the next creature searches.
    place_current_obstacle(world, tables, creature);
    crate::ai::ai_level::update_ai_level(world, creature); // JMP EDX at 0x006B36CB, slot 0x154
}

/// A death's animation begun by the host, `seconds` long: the death is finished
/// ([`finish_death`], on the object's update) when it ends instead of [`DEATH_DELAY`] after it began.
/// A creature not dying is left alone.
pub fn play_death(world: &mut World, creature: u32, seconds: f32) {
    let now = world.clock().now;
    if let Some(d) = world.part_mut::<PendingDeath>(creature) {
        d.due = Some(now + f64::from(seconds));
    }
}

/// The effect's flag 3 (`CDataArrays::SetFlag(3, 1)` on the effect's +0x54 arrays): sub-action 51 sets it as it raises
/// DEATH (0x007AB42A) and reads it each tick of a death (0x007AB3BD..0x007AB3D6, its own flag 1 then set, which holds
/// DEATH back at 0x007AB40F), so a death effect raises DEATH once whatever becomes of its command. The apply sets it as
/// well on an effect whose type has effects.gda's `CameraFollow` (0x007A0ED7). The index is the `push 0x3` of
/// `CSSubActionHandler::ExecuteEffect` (0x007AAC10).
pub(crate) const DEATH_RAISED_MARK: Flag = Flag::at(3);

/// Sub-action 51's flag 1 mirrors the effect's DEATH mark (0x007AB3BD–0x007AB404).
pub(super) const STEP_DEATH_RAISED: Flag = Flag::at(1);

/// A loaded ExecuteEffect already timed this step. Drawing the body must preserve its deadline.
pub fn resumes_death_step(world: &World, creature: u32) -> bool {
    world
        .effects(creature)
        .and_then(top_death_effect)
        .and_then(|effect| {
            super::animation::kept_effect_step(
                world.orders(creature).filter(|o| o.sub_actions.resumed_effect())?,
                effect,
            )
        })
        .is_some()
}

/// Rebuild the runtime deadline after a creature's effects and commands have been loaded.
/// A command that has no step under way starts its timer when ExecuteEffect begins.
pub fn restore_pending_death(world: &mut World, creature: u32) {
    world.remove_part::<PendingDeath>(creature);
    let Some(effect) = world.effects(creature).and_then(top_death_effect) else {
        return;
    };
    if effect.engine.get(DEATH_RAISED_MARK) == 1 {
        return;
    }
    let orders = world.orders(creature);
    let step = orders.and_then(|orders| super::animation::kept_effect_step(orders, effect));
    if step.is_some_and(|s| s.data.get(STEP_DEATH_RAISED) == 1) {
        // As ExecuteEffect does, copy the sub-action's mark back onto its effect.
        mark_death_raised(world, creature);
        return;
    }
    let now = world.clock().now;
    let due = match step {
        Some(step) => {
            // RemainingMs (0x007A1AE0) gives a zero-duration step no time. Older Paragon saves
            // used that same representation for all synthesized ExecuteEffect steps.
            let remaining_ms = step.length_ms.saturating_sub(step.elapsed_ms.max(0)).max(0);
            Some(now + f64::from(remaining_ms) / 1000.0)
        }
        None if orders.is_some_and(super::animation::effect_command_running) => Some(now + DEATH_DELAY),
        None => None,
    };
    let killer = effect.creator;
    world.set_pending_death(creature, killer, due);
}

/// Cancels any pending death record for `holder` once no valid death effect remains on it
/// (e.g. when a creature is revived during the death delay).
pub(super) fn cancel_pending_death_if_unheld(world: &mut World, holder: u32) {
    let still_dying = world
        .effects(holder)
        .is_some_and(|effects| effects.valid().any(is_valid_death_effect));
    if !still_dying {
        world.remove_part::<PendingDeath>(holder);
    }
}

/// The creature's ExecuteEffect (32) ended before its step was out (any end but success: a clear that takes static
/// commands, `ClearCurrentCommand` 0x0073C730 from `ClearAllCommands(_, 1)`, or a deactivation): its death waits for
/// the command again, which the creature's update queues for the death effect still on top (0x006BE6FF,
/// `crate::game::effects::animation::update_execute_effect`).
pub(crate) fn death_command_ended(world: &mut World, creature: u32) {
    if let Some(d) = world.part_mut::<PendingDeath>(creature) {
        d.due = None;
    }
}

/// The creature's ExecuteEffect (32) begun (`StepCommands` 0x0073D320 starting it): a death waiting for it starts its
/// step afresh, its sub-action's first tick (0x007AACD3..0x007AB30B) the host's to play again (a [`DeathRestart`]
/// told), whose [`play_death`] gives the step's time; [`DEATH_DELAY`] stands where the host plays none.
pub(crate) fn death_command_started(world: &mut World, creature: u32) {
    let now = world.clock().now;
    if let Some(d) = world.part_mut::<PendingDeath>(creature)
        && d.due.is_none()
    {
        d.due = Some(now + DEATH_DELAY);
        world.tell_on(creature, |entity| DeathRestart { entity });
    }
}

/// A creature's death finished, as the exe's death sub-action does when its death animation ends: EVENT_TYPE_DEATH (4)
/// run at once on the creature's own script with the effect's creator as killer. Remove [`PendingDeath`] first
/// so a reentrant update cannot deliver it twice.
/// The object's update calls this when the death is due (after [`DEATH_DELAY`], or when the animation the host gave
/// [`play_death`] ends). Then, as sub-action 51 does after raising it
/// (0x007AAC10, read): a creature in the party (`IsInParty`, +0x504) is deselected (`CCParty::Deselect` 0x00639DB0,
/// [`crate::game::party::selection::on_death`]: control passes on where it was the only one selected), so a dying hero
/// stays selected and controlled through the fall; and unless its decay behaviour is 2 its physics controller is
/// destroyed (`DestroyPhysicsController`: a [`PhysicsReleased`] told for the host to take its collision body away,
/// which from here on stops blocking rays and the projectiles' mask).
fn finish_death(game: &mut Game<'_>, creature: u32, killer: u32) {
    game.world.remove_part::<PendingDeath>(creature);
    game.world
        .mod_core_events_mut()
        .push_creature_died(crate::modding::CreatureDiedRecord { creature, killer });
    // The death effect remembers that DEATH was raised (its flag 3, 0x007AB42A), so a 32 begun again over it raises
    // none.
    mark_death_raised(game.world, creature);
    let event = crate::scripting::event_types::death::finished(killer);
    if let Err(error) = crate::scripting::delivery::run_on_object(game, creature, event) {
        game.note(format!("death of {creature}: {error}"));
    }
    if game.world.get(creature).is_some_and(|o| o.kind == ObjectType::Creature) {
        crate::game::party::selection::on_death(game.world, creature);
        if crate::game::combat::decay::behaviour(game.world, game.tables, creature) != 2 {
            game.world.destroy_physics_controller(creature);
            game.world.tell_on(creature, |entity| PhysicsReleased { entity });
        }
    }
}

fn mark_death_raised(world: &mut World, creature: u32) {
    if let Some(effects) = world.effects_mut(creature)
        && let Some(at) = super::animation::top_animation_index(effects)
        && is_valid_death_effect(&effects.list[at])
    {
        effects.list[at].engine.set(DEATH_RAISED_MARK, 1);
    }
}

/// A dying creature's death taken a step on at its update, after its effects' ageing: brought down to health 0
/// ([`drop_dying_health`]) where time runs for it, and finished ([`finish_death`]) once its step is out and its
/// own update runs.
pub(super) fn advance_death(game: &mut Game<'_>, creature: u32) {
    let Some(death) = game.world.pending_death(creature).copied() else {
        return;
    };
    if !game.world.update_held(creature) {
        drop_dying_health(game, creature);
    }
    let runs = crate::game::creature_update::object_updates(game.world, creature); // the tick 0x007AB313
    if death.due.is_some_and(|t| game.world.clock().now >= t) && runs {
        finish_death(game, creature, death.killer);
    }
}

/// The creature local the engine reads for a creature placed dead (its well-known variable 4, key
/// {0,4}: lib-agent-2-spawndead.md).
pub const SPAWN_DEAD: &str = "CREATURE_SPAWN_DEAD";
/// script.ldf's `EFFECT_TYPE_SIMULATE_DEATH`.
pub(crate) const TYPE_SIMULATE_DEATH: i32 = 1045;
/// `HasSimulateDeath` (0x0079FD80) of an object: a held SimulateDeath effect (type 0x415) not removed. A creature
/// playing dead has its stamp lifted by `SEffectsHolder_OnDeath` (0x006B3620: `LiftObstacle`,
/// `RefreshTriggerMembership`).
pub(crate) fn has_simulate_death(effects: &EffectList) -> bool {
    effects.valid().any(|e| e.kind == TYPE_SIMULATE_DEATH)
}

/// The mark the spawn's SimulateDeath carries: `CDataArrays::SetFlag(4, 1)` (0x00A5B890), the DWORD at index 4 of the
/// effect's flag list (`CDataArrays+0xC`), apart from the flags word `+0x3C` that GetEffectFlags and GetEffectsFlags
/// read; the test is `HasSimulateDeath(flagOnly)` (0x0079FD80), matcher 0x0079F2E0 `EngineFlagIs(effect, 4)`:
/// `CDataArrays::GetFlag(4) == 1`; DAOLib dev/script_commands/effect_access.md, "Read for DAOParagonEngine #169".
pub(crate) const SPAWNED_DEAD_MARK: Flag = Flag::at(4);

/// Whether `creature` currently holds a spawn-dead `EFFECT_TYPE_SIMULATE_DEATH` (`CREATURE_SPAWN_DEAD = 2`),
/// matching `HasSimulateDeath(1)` (`0x0079FD80`).
pub fn is_spawned_dead(world: &World, creature: u32) -> bool {
    world.effects(creature).is_some_and(|effects| {
        effects
            .valid()
            .any(|e| e.kind == TYPE_SIMULATE_DEATH && e.engine.get(SPAWNED_DEAD_MARK) == 1)
    })
}

/// The death effect's engine flag 0: set, its first tick plays its row from the start; clear, through `SkipToStateLoop`
/// (0x00696060 at 0x007AACFD), which a held step leaves it ([`DeathPlay::Held`]).
pub(crate) const DEATH_HELD_MARK: Flag = Flag::at(0);

/// A death effect's script integer 0: its death's row (table 102 for a sync death, else 103), read by the type-7
/// handler (0x007A12E0).
pub(crate) const DEATH_ROW: Int = Int::at(0);
/// A death effect's script integer 1: 1 for a sync death, a deathblow's; 0 makes its death unsync
/// ([`ENGINE_INT_UNSYNC`]).
pub(crate) const DEATH_SYNC: Int = Int::at(1);

/// The death effect's apply removes the creature's innate visual effects, its crust
/// (`EffectsManager::ApplyDeathEffectHandler` 0x007A12E0): the effects that pass three ANDed matchers
/// (0x007A137D-0x007A13D2, evaluator 0x00A64770), duration type 5, type 4 and not invalid (invalid word 0); an already
/// invalid one stays. The matchers' callback 0x007A0C50 runs the type's remove handler (type 4: 0x007A0150 kills the
/// visual handle at +0x74) and returns 3, so the effect stays listed and valid (EFFECTS.md, 06c6d5b): here its visual
/// is stopped ([`super::visuals::stop`]), the host plays its cessation, and the death effect's removal starts it again.
pub(super) fn stop_innate_visuals(world: &mut World, holder: u32) {
    let Some(effects) = world.effects(holder) else { return };
    for at in 0..effects.list.len() {
        let Some(e) = world
            .effects(holder)
            .and_then(|o| o.list.get(at))
            .filter(|e| !e.invalid && e.is_innate_visual())
        else {
            continue;
        };
        // The callback 0x007A0C50's type-4 handler, RemoveVisualEffect 0x007A0150 (CALL 0x007A0C5F).
        super::visuals::stop(world, holder, e.id);
        // Its answer 1 (0x007A018C) has the callback run the holder's slot 0x34 (CALL EDX at 0x007A0C70).
        crate::game::creature_update::mark_effects_dirty(world, holder);
    }
}

/// `SEffectsHolder::HasTopDeathEffect(requireFlag3)` (0x0079F4A0): the holder's top effect (its slot 17's list,
/// +0x158), chosen over every effect listed, invalid ones too, is there (0x0079F4B4), of the death duration
/// (0x0079F4BA, +0x28 == 6) and valid (0x0079F4C0, +0x48 == 0); with `require_flag3` (0x0079F4C9) its flag 3 must also
/// be 1 (0x0079F4CB `CDataArrays::GetFlag(+0x54, 3)`), which the death's end sets as DEATH is raised
/// ([`DEATH_RAISED_MARK`]).
pub(crate) fn has_top_death_effect(effects: &EffectList, require_flag3: bool) -> bool {
    top_death_effect(effects).is_some_and(|e| !require_flag3 || e.engine.get(DEATH_RAISED_MARK) == 1)
}

fn top_death_effect(effects: &EffectList) -> Option<&EffectData> {
    super::animation::top_animation_effect(effects).filter(|e| is_valid_death_effect(e))
}

fn is_valid_death_effect(effect: &EffectData) -> bool {
    effect.duration_type == DURATION_DEATH && !effect.invalid
}

/// The death effect's removal putting a creature's crust back (`EffectsManager::RemoveDeathEffectHandler` 0x007A1410,
/// after its REMOVE_EFFECT, `Functions::raise_remove_effect`): each valid innate visual effect applied again, by its
/// walk over the effects of duration type 5 and type 4 that are not invalid (the matchers pushed at
/// 0x007A1460..0x007A14BC), with the apply 0x007A0E30 as the callback (PUSH at 0x007A14C1;
/// [`apply_listed_effect`](crate::game::effects::suspend::apply_listed_effect): a visual stopped by the death's apply
/// is made again, 0x007A00A0). The apply reads the holder's events byte (+4, [`Notify`]) as any apply does: a quiet
/// removal's (0x007A16F0) leaves it off for the walk too.
pub(super) fn restart_innate_visuals(game: &mut Game<'_>, holder: u32, notify: Notify) {
    let filter = |e: &EffectData| e.duration_type == DURATION_INNATE && e.kind == TYPE_VISUAL_EFFECT && !e.invalid;
    super::manager::for_each_matching_effect(game, holder, &filter, super::manager::Callback::Apply, notify);
}

/// A creature placed dead, as the engine reads CREATURE_SPAWN_DEAD (0x006BF710, after the
/// creature's instance is read, and again at a conversation's or staged scene's release,
/// 0x007F2B12; lib-agent-2's reading, 2026-10-19, lib-agent-2-spawndead.md):
/// - 1: its current health set to 0 (SetCurrent of property 7 with the handler's flag); the
///   health-change handler (0x006BC4B0) sees it reach 0 and, the creature not immortal, applies
///   a death effect of its own (slot 0x50, 0x007A1A40: type 7, duration type 6, the creature its
///   own creator) through the effects' ordinary apply (0x007A1920 to the native handler
///   0x007A12E0). So it dies the ordinary way, with no killer: APPLY_EFFECT, the death command,
///   the die clip and the dead loop, DEATH (lib-agent-2-deadpose.md);
/// - 2: unless it has one already, a permanent EFFECT_TYPE_SIMULATE_DEATH, the spawn's flag on
///   it, health untouched (a creature playing dead; utility_h's combat start removes it),
///   then the holder's slot 0x78 run once more ([`on_death`], CALL at 0x006BF816), after the apply's own;
/// - -1: the death effects removed (the holder's slot 0x54, `RemoveDeathEffects` 0x007A0D30, CALL at 0x006BF83A), then
///   every SimulateDeath (`TypeIs` 0x415 the one matcher, 0x006BF842) with the protection off (`PUSH 0x1` at
///   0x006BF850);
/// - anything else: nothing.
///
/// Throughout, the creature reads active (`CCCreature::ApplySpawnDead` 0x006BF710: +0x2C5 set to 1 and +0x421 to 0 at
/// 0x006BF759, both put back as they were at 0x006BF877), so the trigger refresh of a death hook inside it finds the
/// regions of an inactive creature's place. The holder's byte +5 (the creature's +0x75) set round the -1 removals has
/// `EndEffect` (0x007A0A90) answer 1, so the walk takes each ended effect off the list at once: what an ended effect
/// does here always (manager.rs), so there is no byte to hold. The obstacle and physics controller dropped are the
/// host's. The corpse decay the variable refuses (0x006A3AD0) is decay.rs's, which reads it. A save's load does not run
/// it (#20).
///
/// Answers whether the variable was set (not 0): `ApplySpawnDead` returns it (0x006BF710's `iVar7 != 0`), and a release
/// passes it to `ReplayEffectAnimation` as its playPause (0x007F2B17).
pub fn spawn_dead(game: &mut Game<'_>, o: u32) -> bool {
    if game.world.get(o).is_none_or(|c| c.kind != ObjectType::Creature) {
        return false;
    }
    let Some(s) = game.world.script_state(o) else {
        return false;
    };
    let value = s.locals.ints.get(SPAWN_DEAD).copied().unwrap_or(0);
    let Some(c) = game.world.activity_mut(o) else {
        return false;
    };
    let saved = (c.active, c.deactivating);
    c.active = true; // 0x006BF759
    c.deactivating = false; // 0x006BF760
    match value {
        1 => {
            // Slot 0x124 (`SetCurrentHealth` 0x006A7DD0) with 0 and the flag 1: the health handler's death branch
            // applies the death effect unless the creature is immortal (combat.rs `health_changed`).
            crate::world::creature::life::set_property(
                game,
                o,
                crate::game::combat::HEALTH,
                crate::world::properties::CURRENT,
                0.0,
            );
        }
        2 => {
            // `HasSimulateDeath(1)` (CALL 0x0079FD80 at 0x006BF7A6): a SimulateDeath with the spawn's flag.
            let has = game.world.effects(o).is_some_and(|c| {
                c.valid()
                    .any(|e| e.kind == TYPE_SIMULATE_DEATH && e.engine.get(SPAWNED_DEAD_MARK) == 1)
            });
            if !has {
                let mut e = super::record::new_effect(game.world, game.tables, TYPE_SIMULATE_DEATH, o);
                e.duration_type = DURATION_PERMANENT;
                e.engine.set(SPAWNED_DEAD_MARK, 1);
                super::life::hold_effect(game, o, e); // CALL 0x007A1A20 at 0x006BF80A
                on_death(game.world, game.tables, o); // slot 0x78, CALL at 0x006BF816
            }
        }
        -1 => {
            crate::world::creature::life::remove_death_effects(game, o); // slot 0x54, CALL at 0x006BF83A
            super::life::remove_matching_effects(game, o, &|e| e.kind == TYPE_SIMULATE_DEATH, true); // CALL 0x007A0C90 at 0x006BF85D
        }
        _ => {}
    }
    if let Some(c) = game.world.activity_mut(o) {
        (c.active, c.deactivating) = saved; // 0x006BF877, 0x006BF881
    }
    value != 0
}

/// `SEffectsHolder::ApplyDeathEffect` (slot 0x50, 0x007A1A40): a death effect (type 7) of duration type 6, the holder
/// its own creator, int 0 = 1 (table 103's plain death), added through 0x007A1A20.
pub(crate) fn apply_death_effect(game: &mut Game<'_>, o: u32) {
    let mut death = super::record::new_effect(game.world, game.tables, TYPE_DEATH, o);
    death.duration_type = DURATION_DEATH;
    death.script.set(DEATH_ROW, 1);
    super::life::hold_effect(game, o, death);
}

/// A deathblow's kill, as CommandDeathBlow's start (0x00745E10) makes it when the attacker's command 38 begins
/// (0x007461A6-0x00746234; DAOLib dev/ANIMATION.md, "The deathblow"): a death effect (type 7, `0xA652A0(7)` at
/// 0x007461C3), duration type 6, the attacker its creator, its ints the table-102 row and 1 (a sync death), or 1 and 0
/// where there is no row (a plain death, table 103's row 1), added to the target through 0x007A1A20 (at 0x00746234).
/// That add goes to 0x007A1920, which refuses an effect of duration type 6 (marked invalid, listed, not applied) when
/// the target holds one already (0x007A1983-0x007A19A3; `hold_effect` tests it), and else to the native handler
/// 0x007A12E0: APPLY_EFFECT on the target's script, then ExecuteEffect (command 32), whose sub-action plays the death's
/// animation (here the host's, from [`death_shown`]). Not ApplyEffectOnObject (0x0065CA20), so the immortal flag is
/// neither read nor cleared. No scripted damage is dealt. A blow at a large creature's spot (`placement` not 0:
/// 0x0074621D) also sets the effect's engine int 3 to 1 ([`ENGINE_INT_UNSYNC`], `SetInteger(3, 1)` on +0x54 at
/// 0x0074622B) before the add, so sub-action 51 plays its death unplaced.
pub(crate) fn deathblow_death(game: &mut Game<'_>, attacker: u32, target: u32, row: i32, placement: i32) {
    if game.world.get(target).is_none() {
        return;
    }
    let mut death = super::record::new_effect(game.world, game.tables, TYPE_DEATH, attacker);
    death.duration_type = DURATION_DEATH;
    let (row, sync) = if row != 0 { (row, 1) } else { (1, 0) };
    death.script.set(DEATH_ROW, row);
    death.script.set(DEATH_SYNC, sync);
    if placement != 0 {
        death.engine.set(ENGINE_INT_UNSYNC, 1);
    }
    super::life::hold_effect(game, target, death);
}

/// The engine's own work for a death effect (EFFECT_TYPE_DEATH, 7) its script left valid (the exe's 0x007A12E0, read by
/// lib-agent-2): for a creature, its death handed to the host, and its health 0 not yet: the apply handler writes none
/// (0x007A12E0 has no health write, though its old citation said so), the death command's sub-action does
/// ([`drop_dying_health`], each update of `expire_effects`). A placeable's health is its state's, written at the death
/// command's tick as a creature's is (`ExecuteEffect` 0x007AB31D-0x007AB33B through the object's slots +0x120 and
/// +0x124, [`drop_dying_health`]). What else the native side removes is still to be read in the exe: the scripts remove
/// the effects they choose. A placeable's death the scripts send DEATH for themselves, so it is not handed on; a
/// ghost's is, and its deactivation ends it.
pub(super) fn apply_death_natively(world: &mut World, target: u32, killer: u32) {
    if world.get(target).is_none() {
        return;
    }
    let now = world.clock().now;
    stop_innate_visuals(world, target);
    // The handler's last step queues the death command (ExecuteEffect, static, at the front), which clears the queue
    // (commands.gda's override 2, lib-agent-2's reading): what was queued is dropped with no COMMAND_COMPLETE, and the
    // command under way ends as cleared, its COMMAND_COMPLETE queued with COMMAND_FAILED_COMMAND_CLEARED (-2). The dead
    // do nothing more until the scripts resurrect them. (The death command is ExecuteEffect, queued by the slot 0x1C
    // `hold_effect` calls after this, as the handler's last call at 0x007A13EC; its add behaviour's ClearAllCommands(1,
    // 0) does the clearing, static commands kept. A creature already in ExecuteEffect queues none and keeps its queue:
    // its 32 shows the death, the top effect at 999.) A ghost too: the type-7 apply (0x007A12E0) has no ghost test, so
    // its death command is queued as anyone's; sub-action 51 (0x007AAC10, read whole) makes no ability query and raises
    // DEATH once its step's time is out. Its scripts send DEATH themselves (effect_death_h, ABILITY_TRAIT_GHOST), and
    // creature_core's DEATH for a ghost deactivates it at once (SetObjectActive(self, 0, 0, 0): no animation, so slot
    // +0x140(0) directly, 0x006618B0), whose ClearAllCommands(1, 1) (0x00698CD0 -> 0x0073C930 -> ClearCurrentCommand
    // 0x0073C730, a static current command ended when its second flag is set) ends the death command before sub-action
    // 51 (0x007AAC10) raises its own DEATH: one DEATH (with creature_core's vfx 93095 at its place), as deactivation
    // suspends the pending step. A ghost in the active party is not deactivated (CCCreature
    // 0x006B5D90 only clears +0x421), so it gets both DEATHs, the script's and the engine's. Any object: the sub-action
    // 51 raises DEATH for a placeable as for a creature (0x007AB313 on, `RunEventScript`).
    if world.pending_death(target).is_none() {
        world.set_pending_death(target, killer, Some(now + DEATH_DELAY));
    }
    // The party's Deselect is not here: it runs at DEATH, after the event script (`finish_death`).
}

/// The death command's write of the health (ExecuteEffect, sub-action 51, 0x007AAC10: in its duration type 6 branch,
/// each update, `if (owner->GetHealth() > 0) owner->SetCurrentHealth(0, 0)`, slots 0x120 and 0x124 at
/// 0x007AB313-0x007AB33B; DAOLib dev/COMBAT.md), so an object the death effect has been applied to reads dead from the
/// command's first update on, not before, and one the scripts healed meanwhile is brought down again. The write is the
/// object's own ([`life::set_current_health`](crate::world::creature::life::set_current_health)): a creature's held
/// within Health's minimum (an immortal's at 1) with its health handler told, a placeable's with its death's
/// interactivity and walk patch. Inferred: that the update (0x007AB313) is each `expire_effects`'s, as the command
/// reaches its first tick in the frame it was queued or the next.
pub(crate) fn drop_dying_health(game: &mut Game<'_>, object: u32) {
    if game.world.health_of(object) > 0 {
        crate::world::creature::life::set_current_health(game, object, 0, false); // 0x007AB33B
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_interrupted_death_keeps_its_creator_until_restart_or_cancellation() {
        let mut w = World::default();
        let id = w.add(ObjectType::Creature, "", "", w.module(), Default::default());
        let killer = w.hero();
        apply_death_natively(&mut w, id, killer);
        death_command_ended(&mut w, id);
        w.clock_mut().now = 10.0;
        apply_death_natively(&mut w, id, id);
        let pending = w.pending_death(id).unwrap();
        assert_eq!((pending.killer, pending.due), (killer, None));
        death_command_started(&mut w, id);
        play_death(&mut w, id, 1.25);
        death_command_started(&mut w, id);
        assert_eq!(w.told_on::<DeathRestart>(), [id]);
        assert_eq!(w.pending_death(id).unwrap().due, Some(11.25));
        cancel_pending_death_if_unheld(&mut w, id);
        w.clock_mut().now = 12.0;
        advance_death(&mut Game::bare(&mut w), id);
        assert!(w.pending_death(id).is_none());
        assert!(w.mod_core_events_mut().take_creature_died().is_empty());
    }

    #[test]
    fn release_callback_can_reenter_and_destroy_the_holder_without_a_second_death() {
        use bevy_ecs::prelude::{Commands, On, Query};
        let mut w = World::default();
        let id = w.add(ObjectType::Creature, "", "", w.module(), Default::default());
        let killer = w.hero();
        w.set_pending_death(id, killer, Some(0.0));
        w.ecs_mut().add_observer(
            move |event: On<PhysicsReleased>, pending: Query<&PendingDeath>, mut commands: Commands| {
                assert!(pending.get(event.entity).is_err());
                commands.queue(move |ecs: &mut bevy_ecs::world::World| {
                    let world = World::from_ecs_mut(ecs);
                    advance_death(&mut Game::bare(world), id);
                    world.destroy(id).unwrap();
                });
            },
        );
        finish_death(&mut Game::bare(&mut w), id, killer);
        w.ecs_mut().flush();
        assert!(w.get(id).is_none());
        assert_eq!(
            w.mod_core_events_mut().take_creature_died(),
            [crate::modding::CreatureDiedRecord { creature: id, killer }]
        );
    }

    #[test]
    fn placeable_can_hold_a_pending_death_without_creature_advancement() {
        let mut w = World::default();
        let id = w.add(ObjectType::Placeable, "", "", w.module(), Default::default());
        let killer = w.hero();
        apply_death_natively(&mut w, id, killer);
        play_death(&mut w, id, 0.0);
        super::super::age::age_effects(&mut Game::bare(&mut w), id);
        assert_eq!(w.pending_death(id).unwrap().killer, killer);
        assert!(w.mod_core_events_mut().take_creature_died().is_empty());
    }
}
