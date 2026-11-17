//! A creature's death, as the effect that outranks every other.
//!
//! A creature dies by being given a death effect (type 7): its health reaching 0 gives it one of its own, a deathblow
//! gives it one whose creator is the killer, a spawn flagged dead gives it one or a simulated death. The death effect is
//! a death-duration effect of priority 999, so it owns the creature's animation over anything else, and no removal by a
//! script takes it: only the creature's health rising ends it.
//!
//! What happens, in order:
//! 1. **Given** ([`Functions::apply_death_effect`], [`Functions::deathblow_death`], [`Functions::spawn_dead`]): a second
//!    death on a creature that has one is refused unapplied ([`super::life`]).
//! 2. **Applied** (the death's step of [`super::life`]): its animation is read from the death tables, the creature's
//!    script hears APPLY_EFFECT and may refuse it; standing, it stops the creature's innate visuals (kept listed), begins
//!    the creature's dying ([`Functions::apply_death_natively`]) and is queued as its animation.
//! 3. **Played** (sub-action 51 of the execute-effect command, the host's clip): the death's row and how it is played
//!    ([`death_step`], [`execute_effect_holds_dead`]); each update brings the health down to 0
//!    ([`Functions::drop_dying_health`]) and, once the step is out, finishes the death ([`finish_death`]): DEATH runs on
//!    the creature's script, the party lets it go, its collision goes.
//! 4. **Ended** by the health rising ([`Functions::remove_death_effects`]): REMOVE_EFFECT, and the innate visuals shown
//!    again ([`Functions::restart_innate_visuals`]).
//!
//! The holder's two hooks ([`on_death`], [`on_revive`]) are the creature's: the look-at, the obstacle, the trigger
//! membership and the AI level follow its life.
//!
//! In the exe: `SEffectsHolder::ApplyDeathEffect` 0x007A1A40, `EffectsManager::ApplyDeathEffectHandler` 0x007A12E0,
//! `RemoveDeathEffectHandler` 0x007A1410, `SEffectsHolder::RemoveDeathEffects` 0x007A0D30, `HasTopDeathEffect`
//! 0x0079F4A0, `CSSubActionHandler::ExecuteEffect` 0x007AAC10 (its death branch), `CCCreature::ApplySpawnDead` 0x006BF710,
//! `SEffectsHolder_OnDeath` 0x006B3620 and `SEffectsHolder_OnRevive` 0x006B3690.
//!
//! Where Paragon departs: the exe times a death by its sub-action's clip; here [`World::dying`] keeps each dying creature
//! with its killer and the time its death is due, which the host's clip sets ([`play_death`]).

use super::life::Notify;
use super::manager::{EffectFilter, Test};
use super::{DURATION_DEATH, DURATION_INNATE, DURATION_PERMANENT, TYPE_DEATH, TYPE_VISUAL_EFFECT, put};
use crate::scripting::commands::Functions;
use crate::scripting::events::EventData;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// How long a death takes, in seconds, where the host plays no death animation: its creature's death is finished this
/// long after the death effect took it, where the exe finishes it at the end of its sub-action's clip.
pub const DEATH_DELAY: f64 = 2.0;

/// events_h's `EVENT_TYPE_DEATH`.
const EVENT_DEATH: i32 = 4;

/// A creature's death hook, the holder's slot 0x78 (`SEffectsHolder_OnDeath` 0x006B3620), from both its callers (a death
/// without a SimulateDeath held, and a SimulateDeath with no death on top): the look-at back to neutral (`GetLookAt` 0x0069E9D0,
/// `ResetToNeutralNoRestart` 0x006CAB40), the movement controller hard-stopped (0x00A63AF0) and the obstacle lifted unless
/// DecayBehaviour is 2 (0x006B364A) are the host's, from `World::death_notices`; then, where the creature has an area (slot
/// 0xA0, the JZ at 0x006B3671), `RefreshTriggerMembership` (CALL 0x006B367D) inside the call; and last, area or none, the
/// creature's slot 0x154 (the tail jump at 0x006B368E: `UpdateAILevel` 0x006A53E0), which chooses its AI level again: a
/// creature now dead is listed one level under its base (0x007C49B0).
pub(crate) fn on_death(world: &mut World, creature: u32) {
    if world.get(creature).is_none_or(|o| o.kind != ObjectType::Creature) {
        return;
    }
    world.death_notices.push(creature);
    // `refresh_trigger_membership` itself returns for a creature with no area (slot 0xA0).
    crate::game::combat::aoe::refresh_trigger_membership(world, creature); // CALL 0x006B367D
    crate::ai::ai_level::update_ai_level(world, creature); // JMP EDX at 0x006B368E, slot 0x154
}

/// A creature's revive hook, the holder's slot 0x7C (`CCCreature::SEffectsHolder_OnRevive` 0x006B3690), from both its callers
/// (a health change from dead to alive without a SimulateDeath held, 0x006BC586's tail, and a SimulateDeath removed with
/// no death left, 0x007A09B0): its look-at enabled (`GetLookAt` 0x0069E9D0, `LookAt::Enable` 0x006CAB00 at 0x006B369D: the
/// host's, from [`World::look_at_switches`], as the death's `ResetToNeutralNoRestart` left it off); `PlaceObstacle`
/// (0x006A3BC0 at 0x006B36A4) and `CreatePhysicsController(-1.0, -1.0)` (0x006B1ED0 at 0x006B36BB) the host's, from state
/// (`CreatureStamp::placed_again`, `Functions::has_controller`, which follow the creature's life); and last the creature's
/// slot 0x154 (the tail jump at 0x006B36CB: `UpdateAILevel` 0x006A53E0), its AI level chosen again for a living creature.
pub(crate) fn on_revive(world: &mut World, creature: u32) {
    if world.get(creature).is_none_or(|o| o.kind != ObjectType::Creature) {
        return;
    }
    world.look_at_switches.push((creature, true)); // LookAt::Enable CALL 0x006CAB00 at 0x006B369D
    crate::ai::ai_level::update_ai_level(world, creature); // JMP EDX at 0x006B36CB, slot 0x154
}

/// A death's animation begun by the host, `seconds` long: the death is finished
/// ([`finish_death`], by `expire_effects`) when it ends instead of [`DEATH_DELAY`] after it began.
/// A creature not dying is left alone.
pub fn play_death(world: &mut World, creature: u32, seconds: f32) {
    let now = world.now;
    if let Some(d) = world.dying.iter_mut().find(|d| d.creature == creature) {
        d.due = Some(now + f64::from(seconds));
    }
}

/// The effect's flag 3 (`CDataArrays::SetFlag(3, 1)` on the effect's +0x54 arrays): sub-action 51 sets it as it raises DEATH
/// (0x007AB42A) and reads it each tick of a death (0x007AB3BD..0x007AB3D6, its own flag 1 then set, which holds DEATH back at
/// 0x007AB40F), so a death effect raises DEATH once whatever becomes of its command. The apply sets it as well on an effect
/// whose type has effects.gda's `CameraFollow` (0x007A0ED7). The index is the `push 0x3` of
/// `CSSubActionHandler::ExecuteEffect` (0x007AAC10).
pub(crate) const DEATH_RAISED_MARK: usize = 3;

/// The creature's ExecuteEffect (32) ended before its step was out (any end but success: a clear that takes static commands,
/// `ClearCurrentCommand` 0x0073C730 from `ClearAllCommands(_, 1)`, or a deactivation): its death waits for the command again,
/// which the creature's update queues for the death effect still on top (0x006BE6FF, `crate::game::effects::animation::update_execute_effect`).
pub(crate) fn death_command_ended(world: &mut World, creature: u32) {
    if let Some(d) = world.dying.iter_mut().find(|d| d.creature == creature) {
        d.due = None;
    }
}

/// The creature's ExecuteEffect (32) begun (`StepCommands` 0x0073D320 starting it): a death waiting for it starts its step
/// afresh, its sub-action's first tick (0x007AACD3..0x007AB30B) the host's to play again (`World::death_restarts`), whose
/// [`play_death`] gives the step's time; [`DEATH_DELAY`] stands where the host plays none.
pub(crate) fn death_command_started(world: &mut World, creature: u32) {
    let now = world.now;
    if let Some(d) = world
        .dying
        .iter_mut()
        .find(|d| d.creature == creature && d.due.is_none())
    {
        d.due = Some(now + DEATH_DELAY);
        world.death_restarts.push(creature);
    }
}

/// A creature's death finished, as the exe's death sub-action does when its death animation ends:
/// EVENT_TYPE_DEATH (4) run at once on the creature's own script, its creator the killer (the
/// death effect's creator, as `World::dying` keeps it), and its entry taken out of
/// `World::dying`. `expire_effects` calls this when the death is due (after [`DEATH_DELAY`], or
/// when the animation the host gave [`play_death`] ends); a creature not there is finished with no
/// killer. Then, as sub-action 51 does after raising it (0x007AAC10, read): a creature in the party (`IsInParty`, +0x504) is
/// deselected (`CCParty::Deselect` 0x00639DB0, [`crate::game::party::selection::on_death`]: control passes on where it was the only one
/// selected), so a dying hero stays selected and controlled through the fall; and unless its decay behaviour is 2 its physics
/// controller is destroyed (`DestroyPhysicsController`: its id is put in `World::physics_released` for the host to take its
/// collision body away, which from here on stops blocking rays and the projectiles' mask).
pub fn finish_death(functions: &mut Functions<'_>, creature: u32) {
    let dying = &mut functions.world.dying;
    let killer = dying
        .iter()
        .find(|d| d.creature == creature)
        .map_or(OBJECT_INVALID, |d| d.killer);
    dying.retain(|d| d.creature != creature);
    // The death effect remembers that DEATH was raised (its flag 3, 0x007AB42A), so a 32 begun again over it raises none.
    if let Some(e) = functions.world.get_mut(creature).and_then(|o| {
        o.effects
            .list
            .iter_mut()
            .find(|e| e.duration_type == DURATION_DEATH && !e.invalid)
    }) {
        put(&mut e.engine.flags, DEATH_RAISED_MARK, 0, 1);
    }
    let mut event = EventData::new(EVENT_DEATH);
    event.creator = killer;
    event.target = creature;
    if let Err(error) = functions.run_on_object(creature, event) {
        functions.log.push(format!("death of {creature}: {error}"));
    }
    if functions
        .world
        .get(creature)
        .is_some_and(|o| o.kind == ObjectType::Creature)
    {
        crate::game::party::selection::on_death(functions.world, creature);
        if crate::game::combat::decay::behaviour(functions, creature) != 2 {
            functions.world.physics_released.push(creature);
        }
    }
}

/// A dying creature's death taken a step on at its update, after its effects' ageing: brought down to health 0
/// ([`Functions::drop_dying_health`]) where time runs for it, and finished ([`finish_death`]) once its step is out and its
/// own update runs.
pub(super) fn advance_death(functions: &mut Functions<'_>, creature: u32) {
    let Some(due) = functions
        .world
        .dying
        .iter()
        .find(|d| d.creature == creature)
        .map(|d| d.due)
    else {
        return;
    };
    if !functions.world.update_held(creature) {
        functions.drop_dying_health(creature);
    }
    let runs = crate::game::creature_update::object_updates(functions.world, creature); // the tick 0x007AB313
    if due.is_some_and(|t| functions.world.now >= t) && runs {
        finish_death(functions, creature);
    }
}

/// anim_base's Die, the death's animation where its table has no cell or a 0 (`MOV EAX, 0xfa` at 0x005CA79A).
pub(super) const DIE_ANIMATION: i32 = 0xFA;
/// The column a death animation is read from without the cast byte: the dying creature's `React` (the hash 0x2855ABEC,
/// `ADD ECX` at 0x005CA783).
const REACT_COLUMN: &str = "React";
/// The column with the cast byte set: the killer's `CastAnim` (the hash 0x2855ABEC + 0xD0FE5E09 = 0xF95409F5, `AND ECX` at
/// 0x005CA77D).
const CAST_COLUMN: &str = "CastAnim";

/// `GdaTables::GetDeathAnimation` (0x005CA740): the int at `row` of table 103 `UnsyncDeathAnimations` (`unsync`) or 102
/// `SyncDeathAnimations`, in the column `CastAnim` (`cast`, the deathblow's killer: `Commands::DeathblowStart` 0x00745E10) or
/// `React` (the dying creature: the type-7 apply handler 0x007A12E0, DAOLib dev/COMBAT.md, "The animation: Die, then Dead
/// held"). A missing table or cell reads 0 (the out word zeroed at 0x005CA748), and a 0 is Die (250); any other value, a
/// negative one too, is the answer. With no tables at all (`g_rules` null, the early return at 0x005CA751) it is 0.
///
/// The row is read as it is given. `Commands::DeathblowStart` asks for any row but 0 (`TEST EBP, EBP` / `JZ` at 0x007462FE and
/// 0x00746308, as at its kill, 0x007461F7), and so do Paragon's two gates there (`crate::game::combat::deathblow::deathblow_start`,
/// [`Functions::deathblow_death`]); -1, Paragon's own `DEATHBLOW_REFUSED`, reaches neither.
pub fn get_death_animation(data: Option<&dyn crate::world::game::Data>, row: i32, unsync: bool, cast: bool) -> i32 {
    let Some(data) = data else {
        return 0;
    };
    // 102 `SyncDeathAnimations` (`ADD EAX, 0x66` at 0x005CA75F) plus the unsync byte (`SETNZ` at 0x005CA75C): 103
    // `UnsyncDeathAnimations`.
    let table = crate::game::combat::attack::deathblow_start::TABLE_SYNC_DEATH + i32::from(unsync);
    let column = if cast { CAST_COLUMN } else { REACT_COLUMN };
    match data.m2da_int(table, column, row, "").unwrap_or(0) {
        0 => DIE_ANIMATION,
        animation => animation,
    }
}

/// The death effect's engine int (its +0x54 array's int 3) whose 1 makes its death unsync: set by the type-7 handler for a script
/// int 1 of 0 (0x007A12E0) and by a deathblow at a large creature's spot (0x0074622B); read by sub-action 51 (0x007AAC10).
pub(crate) const ENGINE_INT_UNSYNC: usize = 3;

/// A creature's death effect as sub-action 51 (0x007AAC10) plays it: its animation (+0x34) and whether it is a sync death (a
/// deathblow's, played through 0x007A7290), from the first valid death effect it holds. The sub-action reads engine int 3, which
/// the type-7 handler sets to 1 exactly when script int 1 is 0; both are read, so a death effect kept from before the handler
/// set it (a save made by an older Paragon) is still told apart.
pub fn death_shown(world: &World, creature: u32) -> Option<(i32, bool)> {
    world
        .get(creature)?
        .effects
        .list
        .iter()
        .find(|e| e.kind == TYPE_DEATH && !e.invalid)
        .map(|e| {
            let unsync =
                e.engine.ints.get(ENGINE_INT_UNSYNC) == Some(&1) || e.script.ints.get(1).copied().unwrap_or(0) == 0;
            (e.animation, !unsync)
        })
}

/// Where a sync death puts its creature as its clip begins: `PlayEffectOneShotPlaced` (0x007A7290) fills the record through
/// `SyncEffectPlacement` (0x007A6DA0) and plays the clip with it (`PlayClipTimed` 0x007A4D50, `ApplyAnimationPlacement`
/// 0x007A3370), the placement of [`crate::game::sync::placement`] for the first valid death effect the creature holds. None for a
/// creature with none, or one the effect's int 3 leaves unplaced (a death `Play` plays through slot 0xB0).
pub fn death_placement(
    world: &World,
    data: &dyn crate::world::game::Data,
    creature: u32,
) -> Option<crate::game::sync::Placement> {
    let e = world
        .get(creature)?
        .effects
        .list
        .iter()
        .find(|e| e.kind == TYPE_DEATH && !e.invalid)?;
    crate::game::sync::placement(world, data, creature, e)
}

/// What `AnimationStepLength`'s event branch (0x006957A0, at 0x006957EC) adds for a creature: its own deathblow attack row
/// (`GetDeathblowAttackAnimationId` 0x006A9140, from its weapon-set record) and the death row of its killer
/// (`GetKillerDeathAnimation` 0x006BF8A0: the creator of the first death effect (type 7) it holds, its weapon-set record; 0
/// where it holds none or the creator is no creature). The exe asks the object's slot 0x10 (0x0069584B, `CALL EDX` from `[vftable + 0x10]`) for the creature and takes the step
/// as it is where that is none, so this is `None` for anything but a creature.
pub fn killer_rows(world: &World, creature: u32) -> Option<(i32, i32)> {
    let record = |o: &crate::world::state::object::Object| {
        o.state
            .get(crate::world::creature::drawn_weapons::WEAPON_RECORD)
            .copied()
            .unwrap_or(-1)
    };
    let own = world.get(creature).filter(|o| o.kind == ObjectType::Creature)?;
    let killer = own
        .effects
        .list
        .iter()
        // CollectEffects is called with skip = 1 (0x006BF91A, the collection at 0x006BF931): no invalid-word matcher, only TypeIs(7), so an invalid
        // death effect is the first one too.
        .find(|e| e.kind == TYPE_DEATH)
        .and_then(|e| world.get(e.creator))
        .filter(|o| o.kind == ObjectType::Creature);
    Some((
        crate::animation::get_deathblow_attack_animation_id(record(own)),
        killer.map_or(0, |k| crate::animation::get_killer_death_animation(record(k))),
    ))
}

/// How sub-action 51's first tick plays its death's row (0x007AB18C..0x007AB30B).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeathPlay {
    /// A looping row (the creature already in the row's state: SkipToStateLoop gave its loop): played at blend -2.0, the
    /// float 0x00AFF63C (a fifth of its step's length, 0x00694FE0), the step's time 0, so DEATH comes at once
    /// (0x007AB2D9..0x007AB302).
    Loop,
    /// An unsync death's row played at blend 2.5 (the float 0x00B03B08), its step the row's AnimationStepLength
    /// (0x007AB1D4..0x007AB24A).
    Once,
    /// As `Once`, at blend -3.0 (the float 0x00AF553C: a twentieth of the step's length, 0x00694FE0) for a creature of
    /// appearance 0x4E29 (the appearance record's word +0x58, as the paperdoll reads it: 0x007AB1F0..0x007AB225).
    OnceShort,
    /// A sync death (its engine int 3 is 0, 0x007AB1B5): played through 0x007A7290 (the React at 3.0, scripting/death.rs).
    Sync,
    /// The effect's flag 0 set: no row played, the step the row's AnimationStepLength, the flag cleared
    /// (0x007AB24E..0x007AB26C).
    Held,
}

/// anim_base's Dead, which `CSSubActionHandler::ExecuteEffect` (0x007AAC10, `mov [esp+0x1c], 0x3` at 0x007AB09F) puts in the
/// effect's place, an id of the exe's own.
pub(crate) const DEAD: i32 = 3;

/// The appearance whose death is played at blend -3.0 (`cmp ax, 0x4E29` at 0x007AB1FA).
const SHORT_BLEND_APPEARANCE: i32 = 0x4E29;

/// The row sub-action 51's first tick plays for a creature's death and how (`CSSubActionHandler::ExecuteEffect` 0x007AAC10,
/// read whole from the disassembly): the death effect's animation (+0x34, 0x007AACD8) through `SkipToStateLoop` (0x00696060,
/// at 0x007AACFD) from the creature's next animation `current` (0x00695700) where the effect's flag 0 is 0, so a creature
/// already lying in the row's state goes to the state's loop and is finished at once. The loop test is `IsAnimationLooping`
/// (0x00695390, at 0x007AB193), made before the flag's; a [`DeathPlay::Held`] step clears the flag. None for a creature with no
/// valid death effect.
pub fn death_step(
    world: &mut World,
    data: &dyn crate::world::game::Data,
    creature: u32,
    current: i32,
) -> Option<(i32, DeathPlay)> {
    let mut f = Functions::new(world);
    f.data = Some(data);
    let step = death_step_of(&f, data, creature, current)?;
    if step.1 == DeathPlay::Held
        && let Some(e) = world
            .get_mut(creature)
            .and_then(|o| o.effects.list.iter_mut().find(|e| e.kind == TYPE_DEATH && !e.invalid))
    {
        put(&mut e.engine.flags, 0, 0, 0);
    }
    Some(step)
}

/// Each tick of a death (`CSSubActionHandler::ExecuteEffect` 0x007AAC10, its duration type 6 branch, 0x007AB33D..0x007AB3B8):
/// whether sub-action 51 plays Dead ([`DEAD`], `(3, 1.0, -2.0, loop)` through slot 0xB0) over the creature's playing
/// animation `playing` (its animation base's +0x13C, slot 0x60 at 0x007AB346). It does where `playing` loops
/// (`IsAnimationLooping` 0x00695390, at 0x007AB351) in a state other than the lying one (`GetAnimState` 0x005CA710 at
/// 0x007AB35B, `CMP EAX, 0x1` at 0x007AB363), and where `playing` is not Dead (0x007AB38A) while the creature is not shown
/// (its visible byte +0x1AC clear, 0x007AB38F). Both may fire in one tick: the second play of the same looping row changes
/// nothing, so the answer is one.
///
/// The branch is the sub-action's, so only of a creature whose ExecuteEffect (32) is under way, and of its top effect, of
/// duration type 6 (`CMP [EBP+0x28], 0x6` at 0x007AB313), whose validity the handler does not test. The exe makes the tests
/// in the first tick too, after the death's row is played; the host asks from the tick after.
///
/// Left: the handler's guards for no object, no sub-action and no data (0x007AAC63..0x007AAC76, answer -1), as the
/// command's start (0x00742B70) adds sub-action 51 with its data to a creature alone.
pub fn execute_effect_holds_dead(
    world: &mut World,
    data: &dyn crate::world::game::Data,
    creature: u32,
    playing: i32,
) -> bool {
    if !super::animation::executing_effect(world, creature) {
        return false;
    }
    let Some(o) = world.get(creature) else { return false };
    if super::animation::top_animation_effect(o).is_none_or(|top| top.duration_type != DURATION_DEATH) {
        return false;
    }
    let shown = o.scene.shown();
    let mut f = Functions::new(world);
    f.data = Some(data);
    let looping_out_of_lying = f.animation_loops(creature, playing) && !crate::animation::rows::is_lying(data, playing);
    looping_out_of_lying || (playing != DEAD && !shown)
}

fn death_step_of(
    f: &Functions<'_>,
    data: &dyn crate::world::game::Data,
    creature: u32,
    current: i32,
) -> Option<(i32, DeathPlay)> {
    let world = &*f.world;
    let o = world.get(creature)?;
    let e = o.effects.list.iter().find(|e| e.kind == TYPE_DEATH && !e.invalid)?;
    let (animation, sync) = death_shown(world, creature)?;
    let held = e.engine.flags.first().copied().unwrap_or(0) != 0;
    let loops = |r: i32| f.animation_loops(creature, r);
    let rows = crate::animation::StateRows {
        // -1 where the row has no State (`GetAnimState`), as `SkipToStateLoop` (0x00696080) compares it.
        state: &|r| crate::animation::rows::get_anim_state(data, r),
        loops: &loops,
        transition_to: &|r| crate::game::performing::row_transition(data, r),
    };
    let mut row = if held {
        animation
    } else {
        crate::animation::skip_to_state_loop(&rows, current, animation)
    };
    // An effect not sync (`CGameEffect::IsSync` 0x00A653D0, at 0x007AAF6E) on a creature whose effects disable its movement
    // or combat and whose next animation is of state 1 (0x005CA710) shows Dead (3) at once (0x007AB09F): `test al, 0x5` at
    // 0x007AB086 and `cmp eax, 0x1` at 0x007AB09A in `CSSubActionHandler::ExecuteEffect` (0x007AAC10).
    let disabled = crate::game::effects::queries::effects_flags(world, Some(data), creature) & 5 != 0;
    if !super::sync_pair::is_sync(data, e) && disabled && (rows.state)(current) == 1 {
        row = DEAD;
    }
    let play = if loops(row) {
        DeathPlay::Loop
    } else if held {
        DeathPlay::Held
    } else if sync {
        DeathPlay::Sync
    } else if o.appearance == SHORT_BLEND_APPEARANCE {
        DeathPlay::OnceShort
    } else {
        DeathPlay::Once
    };
    Some((row, play))
}

/// The creature local the engine reads for a creature placed dead (its well-known variable 4, key
/// {0,4}: lib-agent-2-spawndead.md).
pub const SPAWN_DEAD: &str = "CREATURE_SPAWN_DEAD";
/// script.ldf's `EFFECT_TYPE_SIMULATE_DEATH`.
pub const TYPE_SIMULATE_DEATH: i32 = 1045;
/// `HasSimulateDeath` (0x0079FD80) of an object: a held SimulateDeath effect (type 0x415) not removed. A creature playing dead
/// has its stamp lifted by `SEffectsHolder_OnDeath` (0x006B3620: `LiftObstacle`, `RefreshTriggerMembership`).
pub fn has_simulate_death(o: &crate::world::state::object::Object) -> bool {
    o.effects
        .list
        .iter()
        .any(|e| e.kind == TYPE_SIMULATE_DEATH && !e.invalid)
}

/// The mark the spawn's SimulateDeath carries: `CDataArrays::SetFlag(4, 1)` (0x00A5B890), the DWORD at
/// index 4 of the effect's flag list (`CDataArrays+0xC`), apart from the flags word `+0x3C` that
/// GetEffectFlags and GetEffectsFlags read; the test is `HasSimulateDeath(flagOnly)` (0x0079FD80),
/// matcher 0x0079F2E0 `EngineFlagIs(effect, 4)`: `CDataArrays::GetFlag(4) == 1`; DAOLib dev/script_commands/effect_access.md,
/// "Read for DAOParagonEngine #169".
pub(super) const SPAWNED_DEAD_MARK: usize = 4;

/// The death effect's apply removes the creature's innate visual effects, its crust (`EffectsManager::ApplyDeathEffectHandler`
/// 0x007A12E0): the effects that pass three ANDed matchers (0x007A137D-0x007A13D2, evaluator 0x00A64770), duration type 5, type 4
/// and not invalid (invalid word 0); an already invalid one stays. The matchers' callback 0x007A0C50 runs the type's remove handler
/// (type 4: 0x007A0150 kills the visual handle at +0x74) and returns 3, so the effect stays listed and valid (EFFECTS.md,
/// 06c6d5b): here its visual is stopped ([`super::visuals::stop`]), the host plays its cessation, and the death effect's
/// removal starts it again.
pub(super) fn stop_innate_visuals(world: &mut World, holder: u32) {
    let Some(o) = world.get(holder) else { return };
    let ids: Vec<i32> = o
        .effects
        .list
        .iter()
        .filter(|e| e.kind == TYPE_VISUAL_EFFECT && e.duration_type == DURATION_INNATE && !e.invalid)
        .map(|e| e.id)
        .collect();
    for id in ids {
        // The callback 0x007A0C50's type-4 handler, RemoveVisualEffect 0x007A0150 (CALL 0x007A0C5F).
        super::visuals::stop(world, holder, id);
        // Its answer 1 (0x007A018C) has the callback run the holder's slot 0x34 (CALL EDX at 0x007A0C70).
        crate::game::creature_update::mark_effects_dirty(world, holder);
    }
}

/// `SEffectsHolder::HasTopDeathEffect(requireFlag3)` (0x0079F4A0): the holder's top effect (its slot 17's list, +0x158),
/// chosen over every effect listed, invalid ones too, is there (0x0079F4B4), of the death duration (0x0079F4BA, +0x28 == 6)
/// and valid (0x0079F4C0, +0x48 == 0); with `require_flag3` (0x0079F4C9) its flag 3 must also be 1 (0x0079F4CB
/// `CDataArrays::GetFlag(+0x54, 3)`), which the death's end sets as DEATH is raised ([`DEATH_RAISED_MARK`]).
pub fn has_top_death_effect(o: &crate::world::state::object::Object, require_flag3: bool) -> bool {
    super::animation::top_animation_effect(o).is_some_and(|t| {
        t.duration_type == DURATION_DEATH
            && !t.invalid
            && (!require_flag3 || t.engine.flags.get(DEATH_RAISED_MARK) == Some(&1))
    })
}

impl Functions<'_> {
    /// The death effect's removal putting a creature's crust back (`EffectsManager::RemoveDeathEffectHandler` 0x007A1410, after
    /// its REMOVE_EFFECT, `Functions::raise_remove_effect`): each valid innate visual effect applied again, by its walk over the
    /// effects of duration type 5 and type 4 that are not invalid (the matchers pushed at 0x007A1460..0x007A14BC), with the
    /// apply 0x007A0E30 as the callback (PUSH at 0x007A14C1; [`apply_listed_effect`]: a visual stopped by the death's apply is
    /// made again, 0x007A00A0). The apply reads the holder's events byte (+4, [`Notify`]) as any apply does: a quiet removal's
    /// (0x007A16F0) leaves it off for the walk too.
    pub(super) fn restart_innate_visuals(&mut self, holder: u32, notify: Notify) {
        let filter = EffectFilter::default()
            .require(Test::DurationType(DURATION_INNATE))
            .require(Test::Type(TYPE_VISUAL_EFFECT))
            .require(Test::Invalid(false));
        self.for_each_matching_effect(holder, &filter, super::manager::Callback::Apply, notify);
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
    ///   every SimulateDeath (`TypeIs` 0x415 the one matcher, 0x006BF842) with the protection off (`PUSH 0x1` at 0x006BF850);
    /// - anything else: nothing.
    ///
    /// Throughout, the creature reads active (`CCCreature::ApplySpawnDead` 0x006BF710: +0x2C5 set to 1 and +0x421 to 0 at
    /// 0x006BF759, both put back as they were at 0x006BF877), so the trigger refresh of a death hook inside it finds the
    /// regions of an inactive creature's place. The holder's byte +5 (the creature's +0x75) set round the -1 removals has
    /// `EndEffect` (0x007A0A90) answer 1, so the walk takes each ended effect off the list at once: what an ended effect
    /// does here always (manager.rs), so there is no byte to hold. The obstacle and physics controller dropped are the host's. The
    /// corpse decay the variable refuses (0x006A3AD0) is decay.rs's, which reads it. A save's load does not run it (#20).
    ///
    /// Answers whether the variable was set (not 0): `ApplySpawnDead` returns it (0x006BF710's `iVar7 != 0`), and a release
    /// passes it to `ReplayEffectAnimation` as its playPause (0x007F2B17).
    pub fn spawn_dead(&mut self, o: u32) -> bool {
        let Some(c) = self.world.get_mut(o).filter(|c| c.kind == ObjectType::Creature) else {
            return false;
        };
        let value = c.locals.ints.get(SPAWN_DEAD).copied().unwrap_or(0);
        let saved = (c.active, c.deactivating);
        c.active = true; // 0x006BF759
        c.deactivating = false; // 0x006BF760
        match value {
            1 => {
                // Slot 0x124 (`SetCurrentHealth` 0x006A7DD0) with 0 and the flag 1: the health handler's death branch applies
                // the death effect unless the creature is immortal (combat.rs `health_changed`).
                self.set_property(o, crate::game::combat::HEALTH, crate::world::properties::CURRENT, 0.0);
            }
            2 => {
                // `HasSimulateDeath(1)` (CALL 0x0079FD80 at 0x006BF7A6): a SimulateDeath with the spawn's flag.
                let has = self.world.get(o).is_some_and(|c| {
                    c.effects.list.iter().any(|e| {
                        e.kind == TYPE_SIMULATE_DEATH && !e.invalid && e.engine.flags.get(SPAWNED_DEAD_MARK) == Some(&1)
                    })
                });
                if !has {
                    let mut e = self.new_effect(TYPE_SIMULATE_DEATH, o);
                    e.duration_type = DURATION_PERMANENT;
                    put(&mut e.engine.flags, SPAWNED_DEAD_MARK, 0, 1);
                    self.hold_effect(o, e); // CALL 0x007A1A20 at 0x006BF80A
                    on_death(self.world, o); // slot 0x78, CALL at 0x006BF816
                }
            }
            -1 => {
                self.remove_death_effects(o); // slot 0x54, CALL at 0x006BF83A
                let filter = EffectFilter::default().require(Test::Type(TYPE_SIMULATE_DEATH));
                self.remove_matching_effects(o, filter, true); // CALL 0x007A0C90 at 0x006BF85D
            }
            _ => {}
        }
        if let Some(c) = self.world.get_mut(o) {
            (c.active, c.deactivating) = saved; // 0x006BF877, 0x006BF881
        }
        value != 0
    }

    /// `SEffectsHolder::ApplyDeathEffect` (slot 0x50, 0x007A1A40): a death effect (type 7) of duration type 6, the holder its own
    /// creator, int 0 = 1 (table 103's plain death), added through 0x007A1A20.
    pub(crate) fn apply_death_effect(&mut self, o: u32) {
        let mut death = self.new_effect(TYPE_DEATH, o);
        death.duration_type = DURATION_DEATH;
        death.script.ints = vec![1];
        self.hold_effect(o, death);
    }

    /// A deathblow's kill, as CommandDeathBlow's start (0x00745E10) makes it when the attacker's command 38 begins
    /// (0x007461A6-0x00746234; DAOLib dev/ANIMATION.md, "The deathblow"): a death effect (type 7, `0xA652A0(7)` at
    /// 0x007461C3), duration type 6, the attacker its creator, its ints the table-102 row and 1 (a sync death), or 1 and 0
    /// where there is no row (a plain death, table 103's row 1), added to the target through 0x007A1A20 (at 0x00746234).
    /// That add goes to 0x007A1920, which refuses an effect of duration type 6 (marked invalid, listed, not applied) when the
    /// target holds one already (0x007A1983-0x007A19A3; `hold_effect` tests it), and else to the native handler 0x007A12E0: APPLY_EFFECT on the target's script, then
    /// ExecuteEffect (command 32), whose sub-action plays the death's animation (here the host's, from [`death_shown`]).
    /// Not ApplyEffectOnObject (0x0065CA20), so the immortal flag is neither read nor cleared. No scripted damage is dealt.
    /// A blow at a large creature's spot (`placement` not 0: 0x0074621D) also sets the effect's engine int 3 to 1
    /// ([`ENGINE_INT_UNSYNC`], `SetInteger(3, 1)` on +0x54 at 0x0074622B) before the add, so sub-action 51 plays its death unplaced.
    pub fn deathblow_death(&mut self, attacker: u32, target: u32, row: i32, placement: i32) {
        if self.world.get(target).is_none() {
            return;
        }
        let mut death = self.new_effect(TYPE_DEATH, attacker);
        death.duration_type = DURATION_DEATH;
        death.script.ints = if row != 0 { vec![row, 1] } else { vec![1, 0] };
        if placement != 0 {
            super::put(&mut death.engine.ints, ENGINE_INT_UNSYNC, 0, 1);
        }
        self.hold_effect(target, death);
    }

    /// The engine's own work for a death effect (EFFECT_TYPE_DEATH, 7) its script left valid
    /// (the exe's 0x007A12E0, read by lib-agent-2): for a creature, its death handed to the host, and its health 0 not
    /// yet: the apply handler writes none (0x007A12E0 has no health write, though its old citation said so), the
    /// death command's sub-action does ([`Functions::drop_dying_health`], each update of `expire_effects`). A placeable's
    /// health is its state's, written at the death command's tick as a creature's is (`ExecuteEffect` 0x007AB31D-0x007AB33B through the
    /// object's slots +0x120 and +0x124, [`Functions::drop_dying_health`]). What else the native side removes is not
    /// read: the scripts remove the effects they choose. A placeable's death the scripts send
    /// DEATH for themselves, so it is not handed on; a ghost's is, and its deactivation ends it.
    pub(super) fn apply_death_natively(&mut self, target: u32, killer: u32) {
        let now = self.world.now;
        let Some(_o) = self.world.get_mut(target) else { return };
        stop_innate_visuals(self.world, target);
        let Some(_o) = self.world.get_mut(target) else { return };
        // The handler's last step queues the death command (ExecuteEffect, static, at the front),
        // which clears the queue (commands.gda's override 2, lib-agent-2's reading): what was
        // queued is dropped with no COMMAND_COMPLETE, and the command under way ends as cleared,
        // its COMMAND_COMPLETE queued with COMMAND_FAILED_COMMAND_CLEARED (-2). The dead do
        // nothing more until the scripts resurrect them.
        // (The death command is ExecuteEffect, queued by the slot 0x1C `hold_effect` calls after this, as the handler's last
        // call at 0x007A13EC; its add behaviour's ClearAllCommands(1, 0) does the clearing, static commands kept. A creature
        // already in ExecuteEffect queues none and keeps its queue: its 32 shows the death, the top effect at 999.)
        // A ghost too: the type-7 apply (0x007A12E0) has no ghost test, so its death command is queued as anyone's;
        // sub-action 51 (0x007AAC10, read whole) makes no ability query and raises DEATH once its step's time is out.
        // Its scripts send DEATH themselves (effect_death_h, ABILITY_TRAIT_GHOST), and creature_core's DEATH for a
        // ghost deactivates it at once (SetObjectActive(self, 0, 0, 0): no animation, so slot +0x140(0) directly,
        // 0x006618B0), whose ClearAllCommands(1, 1) (0x00698CD0 -> 0x0073C930 -> ClearCurrentCommand 0x0073C730, a
        // static current command ended when its second flag is set) ends the death command before sub-action 51
        // (0x007AAC10) raises its own DEATH: one DEATH (with creature_core's vfx 93095 at its place), as `World::dying`
        // loses the entry on deactivation (objects.rs). A ghost in the active party is not deactivated (CCCreature
        // 0x006B5D90 only clears +0x421), so it gets both DEATHs, the script's and the engine's.
        // Any object: the sub-action 51 raises DEATH for a placeable as for a creature (0x007AB313 on, `RunEventScript`).
        if !self.world.dying.iter().any(|d| d.creature == target) {
            self.world.dying.push(crate::world::state::death_effect::Dying {
                creature: target,
                killer,
                due: Some(now + DEATH_DELAY),
            });
        }
        // The party's Deselect is not here: it runs at DEATH, after the event script (`finish_death`).
    }

    /// The death command's write of the health (ExecuteEffect, sub-action 51, 0x007AAC10: in its duration type 6 branch, each
    /// update, a creature whose health is above 0 gets slot 0x48 (0x007AB313-0x007AB33B; DAOLib dev/COMBAT.md) written 0, the
    /// flag 0), so a creature the death effect has been applied to reads dead from the command's first update on, not before,
    /// and one the scripts healed meanwhile is brought down again. The write runs the health handler
    /// ([`Functions::health_changed`]: the perception list cleared, the party's tracking again). Inferred: that the update (0x007AB313) is each `expire_effects`'s, as the command reaches its first tick in the frame it was queued or the next.
    pub(crate) fn drop_dying_health(&mut self, creature: u32) {
        if self
            .world
            .get(creature)
            .is_some_and(|o| o.kind == ObjectType::Placeable)
        {
            // A placeable's health is its state's (`properties::health_of`): slot 0x124 writes it (0x007AB33B).
            if self.world.health_of(creature) > 0
                && let Some(o) = self.world.get_mut(creature)
            {
                o.properties
                    .insert((crate::game::combat::HEALTH, crate::game::combat::CURRENT), 0.0);
                o.state.insert("health", 0);
            }
            return;
        }
        if self.world.creature_dead(creature) {
            return;
        }
        if let Some(o) = self.world.get_mut(creature) {
            o.properties
                .insert((crate::game::combat::HEALTH, crate::game::combat::CURRENT), 0.0);
        }
        self.health_changed(creature, false, false);
    }
}

#[cfg(test)]
mod tests {
    use super::{DIE_ANIMATION, get_death_animation};
    use crate::game::combat::attack::deathblow_start::TABLE_SYNC_DEATH;

    /// Int cells by (table, column, row); any other reads none.
    fn cells(rows: &[(i32, &str, i32, i32)]) -> crate::test_support::TableRows {
        rows.iter().fold(
            crate::test_support::TableRows::default(),
            |t, &(table, column, row, value)| t.int(table, column, row, value),
        )
    }

    const UNSYNC: i32 = 103;

    /// With no tables at all (`g_rules` null), 0x005CA740 returns 0 at once (0x005CA751), not Die.
    #[test]
    fn no_tables_answers_0() {
        for (unsync, cast) in [(false, false), (true, false), (false, true), (true, true)] {
            assert_eq!(get_death_animation(None, 3, unsync, cast), 0);
        }
    }

    /// The table is 0x66 + the unsync byte (0x005CA75C..0x005CA762): 102 sync, 103 unsync.
    #[test]
    fn unsync_reads_table_103_and_sync_table_102() {
        let cells = cells(&[(TABLE_SYNC_DEATH, "React", 3, 321), (UNSYNC, "React", 3, 260)]);
        assert_eq!(get_death_animation(Some(&cells), 3, false, false), 321);
        assert_eq!(get_death_animation(Some(&cells), 3, true, false), 260);
    }

    /// The cast byte picks the column (0x005CA775..0x005CA789): set, CastAnim (0xF95409F5); clear, React (0x2855ABEC). In
    /// either table.
    #[test]
    fn the_cast_byte_reads_cast_anim_else_react() {
        let cells = cells(&[
            (TABLE_SYNC_DEATH, "React", 3, 321),
            (TABLE_SYNC_DEATH, "CastAnim", 3, 107),
            (UNSYNC, "React", 3, 260),
            (UNSYNC, "CastAnim", 3, 108),
        ]);
        assert_eq!(get_death_animation(Some(&cells), 3, false, true), 107);
        assert_eq!(get_death_animation(Some(&cells), 3, false, false), 321);
        assert_eq!(get_death_animation(Some(&cells), 3, true, true), 108);
        assert_eq!(get_death_animation(Some(&cells), 3, true, false), 260);
    }

    /// Only a 0 is replaced (`TEST EAX, EAX` at 0x005CA796): any other cell, a negative one too, is the answer.
    #[test]
    fn a_non_zero_cell_is_the_answer_negative_too() {
        let cells = cells(&[(UNSYNC, "React", 1, 5), (UNSYNC, "React", 2, -4)]);
        assert_eq!(get_death_animation(Some(&cells), 1, true, false), 5);
        assert_eq!(get_death_animation(Some(&cells), 2, true, false), -4);
    }

    /// A 0 cell, a row or column with no cell, or no such table (FindTable null, the JZ at 0x005CA76A) is Die (0x005CA79A).
    #[test]
    fn a_zero_or_missing_cell_or_table_is_die() {
        let none = cells(&[]);
        let cells = cells(&[(UNSYNC, "React", 1, 0), (UNSYNC, "CastAnim", 2, 9)]);
        assert_eq!(get_death_animation(Some(&cells), 1, true, false), DIE_ANIMATION);
        assert_eq!(get_death_animation(Some(&cells), 2, true, false), DIE_ANIMATION);
        assert_eq!(get_death_animation(Some(&cells), 7, true, false), DIE_ANIMATION);
        assert_eq!(get_death_animation(Some(&cells), 1, false, false), DIE_ANIMATION);
        assert_eq!(get_death_animation(Some(&none), 1, false, true), DIE_ANIMATION);
    }

    /// The deathblow's cast (`Commands::DeathblowStart`, 0x0074630A..0x0074630F: row, 0, 1) is the sync table's CastAnim, and
    /// Die where the row has none, never its React.
    #[test]
    fn a_deathblows_cast_is_the_sync_cast_anim_else_die() {
        let cells = cells(&[
            (TABLE_SYNC_DEATH, "CastAnim", 3, 107),
            (TABLE_SYNC_DEATH, "React", 4, 321),
        ]);
        assert_eq!(get_death_animation(Some(&cells), 3, false, true), 107);
        assert_eq!(get_death_animation(Some(&cells), 4, false, true), DIE_ANIMATION);
    }

    use super::{
        DURATION_DEATH, DURATION_INNATE, DURATION_PERMANENT, SPAWN_DEAD, SPAWNED_DEAD_MARK, TYPE_SIMULATE_DEATH,
    };
    use crate::game::combat::aoe::{ENTER, EXIT, refresh_trigger_membership};
    use crate::game::effects::{DURATION_EQUIPPED, EffectData};
    use crate::math::{Vec2, Vec3};
    use crate::scripting::commands::Functions;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::test_support::{creature, events, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// A living creature in the world's area with CREATURE_SPAWN_DEAD set to `value`.
    fn spawned(value: i32) -> (World, u32) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.set_dead_for_test(c, false);
        w.get_mut(c).unwrap().locals.set_int(SPAWN_DEAD, value);
        (w, c)
    }

    fn spawn_dead(w: &mut World, c: u32) -> bool {
        Functions::new(w).spawn_dead(c)
    }

    /// The valid SimulateDeath effects held.
    fn simulated(w: &World, c: u32) -> Vec<EffectData> {
        w.get(c)
            .unwrap()
            .effects
            .iter()
            .filter(|e| e.kind == TYPE_SIMULATE_DEATH && !e.invalid)
            .cloned()
            .collect()
    }

    fn held(w: &mut World, c: u32, id: i32, kind: i32, duration_type: i32) {
        w.get_mut(c).unwrap().effects.push(EffectData {
            id,
            kind,
            duration_type,
            ..EffectData::default()
        });
    }

    fn holds(w: &World, c: u32, id: i32) -> bool {
        w.get(c).unwrap().effects.iter().any(|e| e.id == id && !e.invalid)
    }

    /// 1: slot 0x124, `SetCurrentHealth(0, 1)` (0x006BF822..0x006BF827): the health handler's death, its own death effect
    /// applied, so the creature is dead and dying.
    #[test]
    fn apply_spawn_dead_1_sets_the_health_to_0_and_the_creature_dies() {
        let (mut w, c) = spawned(1);
        assert!(spawn_dead(&mut w, c));
        assert!(w.creature_dead(c));
        assert!(w.dying.iter().any(|d| d.creature == c));
    }

    /// 2: a SimulateDeath (0x415) of duration type 3 (0x006BF7FB), the spawn's flag 4 set (0x006BF802), the creature its
    /// creator (0x006BF7EF); the health untouched.
    #[test]
    fn apply_spawn_dead_2_adds_a_permanent_flagged_simulate_death() {
        let (mut w, c) = spawned(2);
        assert!(spawn_dead(&mut w, c));
        let held = simulated(&w, c);
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].duration_type, DURATION_PERMANENT);
        assert_eq!(held[0].engine.flags.get(SPAWNED_DEAD_MARK), Some(&1));
        assert_eq!(held[0].creator, c);
        assert!(!w.creature_dead(c));
    }

    /// `HasSimulateDeath(1)` (0x006BF7A6, JNZ at 0x006BF7AD): a second read while the flagged one is held adds none.
    #[test]
    fn apply_spawn_dead_2_does_not_add_a_second_while_one_is_held() {
        let (mut w, c) = spawned(2);
        spawn_dead(&mut w, c);
        spawn_dead(&mut w, c);
        assert_eq!(simulated(&w, c).len(), 1);
    }

    /// A held SimulateDeath carrying `marks`, then CREATURE_SPAWN_DEAD 2 read: the SimulateDeaths held after.
    fn spawn_dead_2_over(marks: Vec<i32>) -> usize {
        let (mut w, c) = spawned(2);
        w.get_mut(c).unwrap().effects.push(EffectData {
            id: 700,
            kind: TYPE_SIMULATE_DEATH,
            duration_type: DURATION_PERMANENT,
            engine: crate::game::effects::Arguments {
                flags: marks,
                ..crate::game::effects::Arguments::default()
            },
            ..EffectData::default()
        });
        spawn_dead(&mut w, c);
        simulated(&w, c).len()
    }

    /// `EffectMatcher::EngineFlagIs(effect, 4)` (0x0079F2E0): `GetFlag(4) == 1` (SUB 1, NEG, SBB, ADD 1 at 0x0079F2F1):
    /// a SimulateDeath whose flag 4 is 1 is the spawn's, so none is added.
    #[test]
    fn engine_flag_is_matches_a_flag_of_1() {
        let mut marks = vec![0; SPAWNED_DEAD_MARK + 1];
        marks[SPAWNED_DEAD_MARK] = 1;
        assert_eq!(spawn_dead_2_over(marks), 1);
    }

    /// `EngineFlagIs` (0x0079F2E0): `GetFlag` returns the stored DWORD and only 1 passes; a flag 4 of 0 or 2 is not the
    /// spawn's, so one is added.
    #[test]
    fn engine_flag_is_rejects_a_stored_flag_other_than_1() {
        for value in [0, 2, -1] {
            let mut marks = vec![0; SPAWNED_DEAD_MARK + 1];
            marks[SPAWNED_DEAD_MARK] = value;
            assert_eq!(spawn_dead_2_over(marks), 2, "flag {value}");
        }
    }

    /// `EngineFlagIs` (0x0079F2E0): `GetFlag` reads 0 for a list that is missing or ends before the index (0x00A5A285,
    /// 0x00A5A28C, JNC 0x00A5A29C), and 0 is not 1; such a SimulateDeath is not the spawn's, so one is added.
    #[test]
    fn engine_flag_is_rejects_a_flag_list_missing_or_too_short() {
        assert_eq!(spawn_dead_2_over(Vec::new()), 2);
        assert_eq!(spawn_dead_2_over(vec![1; SPAWNED_DEAD_MARK]), 2);
    }

    /// `ApplyDeathEffect` (0x007A1A40) on `c`: the type-7 effects it then holds.
    fn applied_deaths(w: &mut World, c: u32) -> Vec<EffectData> {
        Functions::new(w).apply_death_effect(c);
        w.get(c)
            .unwrap()
            .effects
            .iter()
            .filter(|e| e.kind == crate::game::effects::TYPE_DEATH)
            .cloned()
            .collect()
    }

    /// `ApplyDeathEffect` (0x007A1A40): duration type 6 (+0x28 at 0x007A1AAD) and int 0 = 1 alone (`SetInteger(0, 1)` at
    /// 0x007A1AB4): its int 1 missing reads 0, an unsync death, so the handler marks its engine int 3 (0x007A135D).
    #[test]
    fn apply_death_effect_is_a_duration_6_unsync_death_of_row_1() {
        let (mut w, c) = spawned(0);
        let e = &applied_deaths(&mut w, c)[0];
        assert_eq!((e.duration_type, e.script.ints.clone()), (DURATION_DEATH, vec![1]));
        assert_eq!(e.engine.ints.get(3), Some(&1));
    }

    /// `ApplyDeathEffect` (0x007A1A40) adds through `SEffectsHolder::AddEffect` (0x007A1A20 to 0x007A1920): the death handler
    /// runs, the effect is listed valid, and the holder is dying with itself the killer (its creator).
    #[test]
    fn apply_death_effect_runs_the_death_handler_and_the_holder_dies() {
        let (mut w, c) = spawned(0);
        let e = &applied_deaths(&mut w, c)[0];
        assert!(!e.invalid);
        assert_eq!(e.priority, crate::game::effects::animation::DEATH_PRIORITY);
        let dying: Vec<_> = w.dying.iter().map(|d| (d.creature, d.killer)).collect();
        assert_eq!(dying, [(c, c)]);
    }

    /// Animation rows for the death's later ticks: Dead (3) looping in state 1; 20 looping in state 0; 21 looping in state 1;
    /// 30 played once in state 0.
    struct HoldRows;

    impl crate::world::game::Data for HoldRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (0, "Type", 3 | 20 | 21) => Some(1),
                (0, "Type", 30) => Some(0),
                (0, "State", 3 | 21) => Some(1),
                (0, "State", 20 | 30) => Some(0),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        /// Appearance 2 keeps its corpse's controller (DecayBehaviour 2); any other decays.
        fn decay_behaviour(&self, appearance: i32) -> Option<i32> {
            Some(if appearance == 2 { 2 } else { 0 })
        }
    }

    /// A living creature with its own death effect applied (duration type 6, on top) and its ExecuteEffect (32) under way,
    /// shown or not.
    fn dying(shown: bool) -> (World, u32) {
        let (mut w, c) = spawned(0);
        Functions::new(&mut w).apply_death_effect(c);
        w.start_next(c, None);
        assert!(crate::game::effects::animation::executing_effect(&w, c));
        if !shown {
            w.get_mut(c).unwrap().scene = crate::world::objects::scene::Scene::gone();
        }
        (w, c)
    }

    /// `ExecuteEffect` (0x007AAC10) each tick of a death: a playing animation that loops (0x007AB351) in a state other than
    /// 1 (0x007AB363) has Dead played over it (0x007AB388).
    #[test]
    fn execute_effect_holds_dead_over_a_loop_outside_the_lying_state() {
        let (mut w, c) = dying(true);
        assert!(super::execute_effect_holds_dead(&mut w, &HoldRows, c, 20));
    }

    /// `ExecuteEffect` (0x007AAC10): a looping animation of state 1 (JZ at 0x007AB366), a one-shot row (JZ at 0x007AB358)
    /// and Dead itself are left playing on a creature shown (JNZ at 0x007AB396).
    #[test]
    fn execute_effect_leaves_a_lying_loop_and_a_one_shot_on_a_shown_creature() {
        let (mut w, c) = dying(true);
        for playing in [21, 30, super::DEAD] {
            assert!(
                !super::execute_effect_holds_dead(&mut w, &HoldRows, c, playing),
                "row {playing}"
            );
        }
    }

    /// `ExecuteEffect` (0x007AAC10): a creature whose visible byte (+0x1AC) is clear has Dead played over any row but Dead
    /// (0x007AB38A-0x007AB3B8): a one-shot and a loop of state 1 too, Dead itself not (JZ at 0x007AB38D).
    #[test]
    fn execute_effect_holds_dead_over_anything_but_dead_on_a_creature_not_shown() {
        let (mut w, c) = dying(false);
        for playing in [21, 30] {
            assert!(
                super::execute_effect_holds_dead(&mut w, &HoldRows, c, playing),
                "row {playing}"
            );
        }
        assert!(!super::execute_effect_holds_dead(&mut w, &HoldRows, c, super::DEAD));
    }

    /// `ExecuteEffect` (0x007AAC10): the hold is the top effect's duration type 6 branch (`CMP [EBP+0x28], 0x6` at
    /// 0x007AB313), which tests no validity: a 32 showing an effect of another duration holds nothing, and a top death
    /// effect made invalid after it was listed still holds.
    #[test]
    fn execute_effect_holds_dead_only_under_a_top_effect_of_the_death_duration() {
        let (mut w, c) = spawned(0);
        w.get_mut(c).unwrap().effects.push(EffectData {
            kind: crate::game::effects::LAST_NATIVE + 1,
            duration_type: DURATION_PERMANENT,
            priority: 5,
            animation: 20,
            ..EffectData::default()
        });
        w.add_command(
            c,
            crate::game::commands::CommandData {
                kind: crate::game::commands::EXECUTE_EFFECT,
                is_static: true,
                ..Default::default()
            },
        );
        w.start_next(c, None);
        w.get_mut(c).unwrap().scene = crate::world::objects::scene::Scene::gone();
        assert!(crate::game::effects::animation::executing_effect(&w, c));
        assert!(!super::execute_effect_holds_dead(&mut w, &HoldRows, c, 20));

        let (mut w, c) = dying(true);
        let effects = &mut w.get_mut(c).unwrap().effects;
        let death = effects.iter_mut().find(|e| e.duration_type == DURATION_DEATH);
        death.unwrap().invalid = true;
        assert!(super::execute_effect_holds_dead(&mut w, &HoldRows, c, 20));
    }

    /// `ExecuteEffect` (0x007AAC10) is sub-action 51's handler, which the start of command 32 adds (0x00742B70): with the 32
    /// cleared from under the death effect nothing is played, shown or not.
    #[test]
    fn execute_effect_holds_dead_only_while_its_command_is_under_way() {
        let (mut w, c) = dying(false);
        assert!(super::execute_effect_holds_dead(&mut w, &HoldRows, c, 20));
        w.clear_all_commands(c);
        assert!(!crate::game::effects::animation::executing_effect(&w, c));
        assert!(!super::execute_effect_holds_dead(&mut w, &HoldRows, c, 20));
    }

    /// `ExecuteEffect` (0x007AAC10) each tick of a death: a health above 0 (slot 0x120, `JLE` at 0x007AB32B) is written 0
    /// (slot 0x124 at 0x007AB33B), so a creature healed under its death is brought down again at the next tick.
    #[test]
    fn execute_effect_writes_the_health_of_a_dying_creature_to_0_each_tick() {
        let (mut w, c) = dying(true);
        assert!(!w.creature_dead(c), "the apply writes no health");
        crate::game::effects::age::expire_effects(&mut Functions::new(&mut w));
        assert!(w.creature_dead(c));
        w.set_dead_for_test(c, false);
        crate::game::effects::age::expire_effects(&mut Functions::new(&mut w));
        assert!(w.creature_dead(c));
    }

    struct Table(std::collections::HashMap<String, std::sync::Arc<crate::scripting::machine::Script>>);

    impl crate::scripting::events::Scripts for Table {
        fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
            self.0.get(name).cloned()
        }
    }

    /// A script that keeps its event's type as the local int "kind" and its creator as the local object "creator" on
    /// OBJECT_SELF (GetCurrentEvent, GetEventType, GetEventCreator, SetLocalInt, SetLocalObject).
    fn recorder() -> Table {
        use crate::scripting::commands::names::{
            GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_TYPE, SET_LOCAL_INT, SET_LOCAL_OBJECT,
        };
        use crate::scripting::machine::{Op, Script};
        use crate::scripting::value::Value;
        let mut ops = Vec::new();
        for (get, name, set) in [
            (GET_EVENT_TYPE, "kind", SET_LOCAL_INT),
            (GET_EVENT_CREATOR, "creator", SET_LOCAL_OBJECT),
        ] {
            ops.push(Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            });
            ops.push(Op::Action { command: get, args: 1 });
            ops.push(Op::Const(Value::String(name.into())));
            ops.push(Op::SelfObject);
            ops.push(Op::Action { command: set, args: 3 });
        }
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("recorder", ops));
        Table(std::collections::HashMap::from([("recorder".to_owned(), script)]))
    }

    /// `ExecuteEffect` (0x007AAC10) with its step's time out (0x007AB417): DEATH (`MOV ESI, 0x4` at 0x007AB461) is run on
    /// the creature's own script (`RunEventScript` at 0x007AB485) with the death effect's creator (+0x40, 0x007AB469) as its
    /// creator, and the effect's flag 3 is set (0x007AB42A..0x007AB430).
    #[test]
    fn execute_effect_raises_death_with_the_effects_creator_and_marks_the_effect() {
        let (mut w, victim) = spawned(0);
        let area = w.get(victim).unwrap().area;
        let killer = creature(&mut w, area, 0, Vec3::ZERO);
        Functions::new(&mut w).deathblow_death(killer, victim, 0, 0);
        w.get_mut(victim).unwrap().script = "recorder".into();
        let mut scripts = recorder();
        let mut f = Functions::new(&mut w);
        f.scripts = Some(&mut scripts);
        super::finish_death(&mut f, victim);
        let o = w.get(victim).unwrap();
        assert_eq!(o.locals.ints.get("kind"), Some(&super::EVENT_DEATH));
        assert_eq!(o.locals.objects.get("creator"), Some(&killer));
        let death = o.effects.iter().find(|e| e.duration_type == DURATION_DEATH).unwrap();
        assert_eq!(death.engine.flags.get(super::DEATH_RAISED_MARK), Some(&1));
        assert!(w.dying.iter().all(|d| d.creature != victim));
    }

    /// `ExecuteEffect` (0x007AAC10) after DEATH: `GetDecayBehaviour` (0x006A3A80 at 0x007AB5BA) other than 2 destroys the
    /// creature's physics controller (0x007AB5CA); 2 keeps it (`JZ` at 0x007AB5C2).
    #[test]
    fn execute_effect_destroys_the_physics_controller_after_death_unless_decay_behaviour_is_2() {
        for (appearance, released) in [(1, true), (2, false)] {
            let (mut w, c) = dying(true);
            w.get_mut(c).unwrap().appearance = appearance;
            let mut f = Functions::new(&mut w);
            f.data = Some(&HoldRows);
            super::finish_death(&mut f, c);
            assert_eq!(w.physics_released.contains(&c), released, "appearance {appearance}");
        }
    }

    /// `ExecuteEffect` (0x007AAC10), how the first tick plays its row: a looping row at -2.0 (0x007AB2D9); else, the effect's
    /// flag 0 set, no row and the flag cleared (0x007AB24E); else, its engine int 3 zero (`GetInteger(3)` at 0x007AB1B7),
    /// through `PlayEffectOneShotPlaced` (0x007AB1C7); else once at 2.5, or -3.0 for the appearance 0x4E29 (0x007AB1FA).
    #[test]
    fn execute_effect_first_tick_plays_its_row_by_loop_flag_sync_and_appearance() {
        use super::DeathPlay;
        let (mut w, c) = spawned(0);
        let mut death = EffectData {
            kind: crate::game::effects::TYPE_DEATH,
            duration_type: DURATION_DEATH,
            animation: 30,
            ..EffectData::default()
        };
        death.engine.ints = vec![0, 0, 0, 1];
        w.get_mut(c).unwrap().effects.push(death);
        let step = |w: &mut World| super::death_step(w, &HoldRows, c, 1);
        assert_eq!(step(&mut w), Some((30, DeathPlay::Once)));
        w.get_mut(c).unwrap().appearance = 0x4E29;
        assert_eq!(step(&mut w), Some((30, DeathPlay::OnceShort)));
        w.get_mut(c).unwrap().effects[0].engine.flags = vec![1];
        assert_eq!(step(&mut w), Some((30, DeathPlay::Held)));
        assert_eq!(step(&mut w), Some((30, DeathPlay::OnceShort)), "the flag cleared");
        // Engine int 3 zero under a script int 1 of 1: a deathblow's sync death.
        let e = &mut w.get_mut(c).unwrap().effects[0];
        e.engine.ints = vec![0, 0, 0, 0];
        e.script.ints = vec![5, 1];
        assert_eq!(step(&mut w), Some((30, DeathPlay::Sync)));
        // A looping row comes before every other test (0x007AB193).
        let e = &mut w.get_mut(c).unwrap().effects[0];
        e.animation = 20;
        e.engine.flags = vec![1];
        assert_eq!(step(&mut w), Some((20, DeathPlay::Loop)));
    }

    /// After `AddEffect` the holder's slot 0x78 is called (0x006BF816): the death hook runs twice, the apply's
    /// (0x007A0E30, no death state held) and this one.
    #[test]
    fn apply_spawn_dead_2_runs_the_death_hook_again_after_the_apply() {
        let (mut w, c) = spawned(2);
        spawn_dead(&mut w, c);
        assert_eq!(w.death_notices, [c, c]);
    }

    /// -1: the holder's slot 0x54 first (`RemoveDeathEffects` 0x007A0D30, at 0x006BF83A): an effect of duration type 6 goes.
    #[test]
    fn apply_spawn_dead_minus_1_removes_the_death_effects() {
        let (mut w, c) = spawned(-1);
        held(&mut w, c, 900, 1, DURATION_DEATH);
        assert!(spawn_dead(&mut w, c));
        assert!(!holds(&w, c, 900));
    }

    /// -1: then `RemoveMatchingEffects(TypeIs 0x415, true)` (0x006BF83C..0x006BF85D): every SimulateDeath, an equipped or
    /// innate one too (the protection off) and one without the spawn's flag; another type of those durations stays.
    #[test]
    fn apply_spawn_dead_minus_1_removes_every_simulate_death_protected_too() {
        let (mut w, c) = spawned(-1);
        held(&mut w, c, 901, TYPE_SIMULATE_DEATH, DURATION_EQUIPPED);
        held(&mut w, c, 902, TYPE_SIMULATE_DEATH, DURATION_INNATE);
        held(&mut w, c, 903, TYPE_SIMULATE_DEATH, DURATION_PERMANENT);
        held(&mut w, c, 904, 1, DURATION_INNATE);
        spawn_dead(&mut w, c);
        assert!(simulated(&w, c).is_empty());
        assert!(holds(&w, c, 904));
    }

    /// A value not -1, 1 or 2 (0x006BF799 JNZ to the end) does nothing to health or effects.
    #[test]
    fn apply_spawn_dead_other_values_do_nothing() {
        for value in [0, 3] {
            let (mut w, c) = spawned(value);
            held(&mut w, c, 905, TYPE_SIMULATE_DEATH, DURATION_PERMANENT);
            spawn_dead(&mut w, c);
            assert!(!w.creature_dead(c));
            assert!(holds(&w, c, 905));
            assert!(w.death_notices.is_empty());
        }
    }

    /// The answer is whether the value is not 0 (SETNZ at 0x006BF887), a value acted on or not.
    #[test]
    fn apply_spawn_dead_answers_whether_the_variable_is_set() {
        for (value, answer) in [(0, false), (1, true), (2, true), (-1, true), (3, true)] {
            let (mut w, c) = spawned(value);
            assert_eq!(spawn_dead(&mut w, c), answer, "value {value}");
        }
    }

    /// +0x2C5 set and +0x421 cleared for the call (0x006BF759): an inactive creature made to play dead has its triggers
    /// refreshed by the death hook as an active one's, the ENTER queued.
    #[test]
    fn apply_spawn_dead_reads_active_while_it_runs() {
        let (mut w, area) = world();
        let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        w.get_mut(trigger).unwrap().script = "plate".into();
        w.triggers = vec![(
            trigger,
            vec![
                Vec2::new(-1.0, -1.0),
                Vec2::new(1.0, -1.0),
                Vec2::new(1.0, 1.0),
                Vec2::new(-1.0, 1.0),
            ],
        )];
        let c = creature(&mut w, area, 0, Vec3::new(0.5, 0.0, 0.0));
        w.set_dead_for_test(c, false);
        w.get_mut(c).unwrap().active = false;
        refresh_trigger_membership(&mut w, c);
        assert!(w.get(c).unwrap().creature.regions.is_empty());
        events(&mut w);
        w.get_mut(c).unwrap().locals.set_int(SPAWN_DEAD, 2);
        spawn_dead(&mut w, c);
        assert_eq!(w.get(c).unwrap().creature.regions, [trigger]);
        let kinds: Vec<i32> = events(&mut w)
            .into_iter()
            .filter(|e| e.0 == trigger)
            .map(|e| e.1)
            .collect();
        assert_eq!(kinds, [ENTER]);
        assert!(!w.get(c).unwrap().active);
    }

    /// Both bytes are put back as they were (0x006BF877, 0x006BF881), whatever the value.
    #[test]
    fn apply_spawn_dead_puts_the_active_bytes_back() {
        for value in [0, 1, 2, -1] {
            for (active, deactivating) in [(false, true), (true, true), (false, false)] {
                let (mut w, c) = spawned(value);
                let o = w.get_mut(c).unwrap();
                (o.active, o.deactivating) = (active, deactivating);
                spawn_dead(&mut w, c);
                let o = w.get(c).unwrap();
                assert_eq!((o.active, o.deactivating), (active, deactivating), "value {value}");
            }
        }
    }

    /// A CCCreature method: an object that is not a creature is left alone and answers false.
    #[test]
    fn apply_spawn_dead_leaves_an_object_not_a_creature() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(p).unwrap().locals.set_int(SPAWN_DEAD, 2);
        assert!(!spawn_dead(&mut w, p));
        assert!(w.get(p).unwrap().effects.is_empty());
        assert!(w.death_notices.is_empty());
    }

    /// A square trigger of side 2 about the origin in `area`, and a living creature standing in it, its region set
    /// refreshed and its AI level chosen, the events so far drained.
    fn standing_in_a_trigger() -> (World, u32, u32) {
        let (mut w, area) = world();
        let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        w.get_mut(trigger).unwrap().script = "plate".into();
        w.triggers = vec![(
            trigger,
            vec![
                Vec2::new(-1.0, -1.0),
                Vec2::new(1.0, -1.0),
                Vec2::new(1.0, 1.0),
                Vec2::new(-1.0, 1.0),
            ],
        )];
        let c = creature(&mut w, area, 0, Vec3::new(0.5, 0.0, 0.0));
        w.set_dead_for_test(c, false);
        refresh_trigger_membership(&mut w, c);
        crate::ai::ai_level::update_ai_level(&mut w, c);
        assert_eq!(w.get(c).unwrap().creature.regions, [trigger]);
        events(&mut w);
        (w, c, trigger)
    }

    /// The creature's health written to 0 by a notifying writer: the health handler's death, which runs slot 0x78.
    fn kill(w: &mut World, c: u32) {
        Functions::new(w).set_property(c, crate::game::combat::HEALTH, crate::game::combat::CURRENT, 0.0);
        assert!(w.creature_dead(c));
    }

    /// The kinds of the events queued for `to`, in order.
    fn kinds_for(w: &mut World, to: u32) -> Vec<i32> {
        events(w).into_iter().filter(|e| e.0 == to).map(|e| e.1).collect()
    }

    /// The hook's host part (0x006B3629..0x006B365E: the look-at neutral, `HardStop`, the obstacle lifted unless
    /// DecayBehaviour is 2) is asked for once a call, by the creature's notice.
    #[test]
    fn on_death_hands_the_host_one_notice() {
        let (mut w, c, _) = standing_in_a_trigger();
        kill(&mut w, c);
        assert_eq!(w.death_notices, [c]);
    }

    /// With an area (slot 0xA0, JZ at 0x006B3671 not taken) `RefreshTriggerMembership` runs in the call (0x006B367D): the
    /// dead creature stands in no region, its EXIT queued.
    #[test]
    fn on_death_takes_the_creature_out_of_its_trigger_regions() {
        let (mut w, c, trigger) = standing_in_a_trigger();
        kill(&mut w, c);
        assert!(w.get(c).unwrap().creature.regions.is_empty());
        assert_eq!(kinds_for(&mut w, trigger), [EXIT]);
    }

    /// With no area (JZ at 0x006B3671 taken) the refresh is skipped: the region set stands and no region event is queued.
    #[test]
    fn on_death_with_no_area_leaves_the_region_set() {
        let (mut w, c, trigger) = standing_in_a_trigger();
        w.put_in_area(c, OBJECT_INVALID);
        kill(&mut w, c);
        assert_eq!(w.get(c).unwrap().creature.regions, [trigger]);
        assert!(kinds_for(&mut w, trigger).is_empty());
    }

    /// The hook's last act is slot 0x154 (`UpdateAILevel`, JMP EDX at 0x006B368E): a creature of the controlled
    /// creature's area, at level 1 alive, is at 0 dead (0x007C49B0: the base less 1) when the death returns.
    #[test]
    fn on_death_chooses_the_ai_level_again() {
        let (mut w, c, _) = standing_in_a_trigger();
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), 1);
        kill(&mut w, c);
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), 0);
    }

    /// 0x006B3682 is reached from both sides of the area test: a creature with no area has its level chosen again too,
    /// here -1 (in no area, it is in no list) from the 1 it held.
    #[test]
    fn on_death_with_no_area_still_chooses_the_ai_level() {
        let (mut w, c, _) = standing_in_a_trigger();
        w.put_in_area(c, OBJECT_INVALID);
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), 1);
        kill(&mut w, c);
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), -1);
    }

    /// The creature's health written above 0 by a notifying writer: the health handler's revive (0x006BC586).
    fn revive(w: &mut World, c: u32) {
        Functions::new(w).set_property(c, crate::game::combat::HEALTH, crate::game::combat::CURRENT, 10.0);
        assert!(!w.creature_dead(c));
    }

    /// `SEffectsHolder_OnRevive` (0x006B3690) first enables the creature's look-at (`GetLookAt` 0x0069E9D0, `LookAt::Enable`
    /// 0x006CAB00 at 0x006B369D), which the death's reset left off: the host is handed the enable for the creature.
    #[test]
    fn on_revive_0x006b3690_enables_the_look_at() {
        let (mut w, c, _) = standing_in_a_trigger();
        kill(&mut w, c);
        w.look_at_switches.clear();
        revive(&mut w, c);
        assert_eq!(w.look_at_switches, [(c, true)]);
    }

    /// Its last act is slot 0x154 (the tail jump at 0x006B36CB, `UpdateAILevel` 0x006A53E0): the creature, at 0 while dead (the
    /// base less 1, 0x007C49B0), is back at its living level 1 when the revive returns.
    #[test]
    fn on_revive_0x006b3690_chooses_the_ai_level_again() {
        let (mut w, c, _) = standing_in_a_trigger();
        kill(&mut w, c);
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), 0);
        revive(&mut w, c);
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), 1);
    }

    /// The health handler's revive calls slot 0x7C only when no SimulateDeath is held (`HasSimulateDeath` 0x0079FD80 on
    /// 0x006BC586's tail): with one held, the look-at is not enabled and the AI level stays the dead one.
    #[test]
    fn on_revive_0x006b3690_is_not_run_by_a_health_revive_while_a_simulate_death_is_held() {
        let (mut w, c, _) = standing_in_a_trigger();
        kill(&mut w, c);
        held(&mut w, c, 950, TYPE_SIMULATE_DEATH, DURATION_PERMANENT);
        w.look_at_switches.clear();
        revive(&mut w, c);
        assert!(w.look_at_switches.is_empty(), "no look-at enable");
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), 0, "the AI level not chosen again");
    }

    /// `EffectsManager::RemoveEffect` (0x007A08E0) of a SimulateDeath, with no top death effect and no other SimulateDeath left,
    /// calls the holder's slot 0x7C (0x007A09B0): the look-at enabled and the AI level chosen again. With a second one still
    /// held, the hook is not run.
    #[test]
    fn on_revive_0x006b3690_is_run_by_the_removal_of_the_last_simulate_death() {
        let (mut w, c, _) = standing_in_a_trigger();
        held(&mut w, c, 951, TYPE_SIMULATE_DEATH, DURATION_PERMANENT);
        held(&mut w, c, 952, TYPE_SIMULATE_DEATH, DURATION_PERMANENT);
        w.look_at_switches.clear();
        w.get_mut(c).unwrap().state.insert("ai_level", 7);
        Functions::new(&mut w).remove_effect(c, 951);
        assert!(w.look_at_switches.is_empty(), "another SimulateDeath held: no revive");
        assert_eq!(w.get(c).unwrap().state["ai_level"], 7);
        Functions::new(&mut w).remove_effect(c, 952);
        assert_eq!(w.look_at_switches, [(c, true)]);
        assert_ne!(w.get(c).unwrap().state["ai_level"], 7, "the AI level chosen again");
    }

    /// One revive hands the host exactly one enable (0x006B369D is called once), and the death before it hands none: the
    /// death's own look-at reset goes by its notice (`World::death_notices`). An enable of a look-at already on changes nothing
    /// (`LookAt::Enable` 0x006CAB0E), as `look_at_enable_0x006cab00_turns_a_look_at_on_and_reset_to_neutral_ends_in_it` pins.
    #[test]
    fn on_revive_0x006b3690_hands_one_enable_per_revive_and_the_death_none() {
        let (mut w, c, _) = standing_in_a_trigger();
        w.look_at_switches.clear();
        kill(&mut w, c);
        assert!(w.look_at_switches.is_empty(), "the death enables nothing");
        revive(&mut w, c);
        kill(&mut w, c);
        revive(&mut w, c);
        assert_eq!(w.look_at_switches, [(c, true), (c, true)]);
    }

    /// The hook is a CCCreature's (slot 0x7C): a SimulateDeath removed from an object that is no creature enables no look-at.
    #[test]
    fn on_revive_0x006b3690_leaves_an_object_not_a_creature() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        held(&mut w, p, 953, TYPE_SIMULATE_DEATH, DURATION_PERMANENT);
        Functions::new(&mut w).remove_effect(p, 953);
        assert!(w.look_at_switches.is_empty());
    }
}
