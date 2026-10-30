//! Effects (dev/plan.md, workstream 8): engine structure 3 (script.ldf), an effect's type, its
//! creator, ability, duration, flags and animation, and its arguments by index, made by `Effect`
//! and its setters and kept on the object it is applied to.
//!
//! Applying and removing, as the exe does it (DAOLib's dev/COMBAT.md, "Effects"): an effect of the
//! engine's own types (1 to 11) is handled natively and raises no event; any other type raises
//! `EVENT_TYPE_APPLY_EFFECT` (33) at once on the target's own event script, the effect as the
//! event's effect 0 (`GetCurrentEffect`), and is kept on the target's list after it unless the
//! script said it does not hold (`SetIsCurrentEffectValid(FALSE)`): during the event the effect is
//! not yet in `GetEffects`. Removing one (`RemoveEffect` and kin, or its time running out) raises
//! `EVENT_TYPE_REMOVE_EFFECT` (34) at once the same way, then takes it out. An instant effect runs
//! its APPLY and is never kept; a temporary one ends at its duration, when the host calls
//! [`expire_effects`].

use crate::commands::EXECUTE_EFFECT;
use crate::events::EventData;
use crate::functions::Functions;
use crate::machine::Machine;
use crate::value::{Engine, OBJECT_INVALID, Value};
use crate::world::{EngineData, ObjectType, World};

/// The type byte of an effect's handle (ENGINE_STRUCTURE_3, 0x10 up).
pub const EFFECT: u8 = 0x13;

/// The null effect handle, as RSADD reserves it for an `effect` variable (effect_access.md "The factory returns null").
fn null_effect() -> Value {
    Value::Engine(Engine { kind: EFFECT, id: 0 })
}

/// script.ldf's `EFFECT_DURATION_TYPE_INSTANT`, `_TEMPORARY` and `_DEATH`.
const DURATION_INSTANT: i32 = 1;
pub const DURATION_TEMPORARY: i32 = 2;
pub const DURATION_DEATH: i32 = 6;

/// script.ldf's `EVENT_TYPE_APPLY_EFFECT` and `EVENT_TYPE_REMOVE_EFFECT`.
const EVENT_APPLY: i32 = 33;
const EVENT_REMOVE: i32 = 34;

/// The last of the engine's native effect types (1 to 11: VISUAL_EFFECT 4, AOE 5, CAMERA_SHAKE 6,
/// DEATH 7, PARALYZE 8, MOVEMENT_RATE 9, ALPHA 10, MOVEMENT_RATE_DEBUFF 11), which raise no
/// APPLY_EFFECT event.
const LAST_NATIVE: i32 = 11;

/// effects.gda's number among the m2da tables.
const TABLE_EFFECTS: i32 = 136;

/// EFFECT_TYPE_PARALYZE, a native type: its handler (0x007A05B0) sets the effect's priority (+0x38) to 998 and its flags
/// (+0x3C) to 0xFF (DAOLib dev/ANIMATION.md, "Paralysis plays no clip").
const TYPE_PARALYZE: i32 = 8;
const PARALYZE_PRIORITY: i32 = 998;
/// `CGameEffect::GetAnimationPriority` (0x00A65380) for duration type 6.
const DEATH_PRIORITY: i32 = 999;
/// commands.gda's AddBehavior 2 (a hard clear), ExecuteEffect's row (AddBehavior and AddBehaviorSelf both 2).
const ADD_HARD_CLEAR: i32 = 2;

/// An effect's animation priority, `CGameEffect::GetAnimationPriority` (0x00A65380): 999 for duration type 6 (DEATH); 0 for
/// a type of 12 and up with no animation (+0x34); else its +0x38, which the constructor (0x00A650C0) copies from
/// effects.gda's `Priority` for a type of 12 and up and the native types' handlers set themselves: paralysis 998
/// (0x007A05B0). The other native types are taken to have none, 0 [I: only the death's and the paralysis's handlers read].
pub fn animation_priority(data: Option<&dyn crate::game::Data>, e: &EffectData) -> i32 {
    if e.duration_type == DURATION_DEATH {
        return DEATH_PRIORITY;
    }
    if e.kind == TYPE_PARALYZE {
        return PARALYZE_PRIORITY;
    }
    if e.kind <= LAST_NATIVE || e.animation == 0 {
        return 0;
    }
    data.and_then(|d| d.m2da_int(TABLE_EFFECTS, "Priority", e.kind, ""))
        .unwrap_or(0)
}
/// apr_base, the appearances.
const TABLE_APPEARANCE: i32 = 2;

/// script.ldf's `EFFECT_FLAG_*`: what an effect disables in its holder (`GetEffectsFlags`; effects.gda's `Flags`).
pub const FLAG_DISABLE_TALENTS: i32 = 8;
pub const FLAG_DISABLE_SPELLS: i32 = 16;
pub const FLAG_DISABLE_SKILLS: i32 = 32;
pub const FLAG_DISABLE_ITEMS: i32 = 64;
pub const FLAG_DISABLE_INPUT: i32 = 128;

/// The flags of an object's valid effects together (the exe's 0x00A64740 over the effects holder, skipping the invalid
/// ones) with, for a creature, its base flags (0x006A9000: its appearance record's row +0xA0 of the table at
/// 0x00C0CB78, effect_access.md, "GetEffectsFlags"): 0 for an area, the module or an object not there. The word is
/// apr_base's `DefaultEffectFlags`: the appearance entry's loader (`AppearanceCache::AppearanceEntry` vfunction2) reads
/// the column hash 0x88D2A3E7 into +0xA0 at 0x0074842D-0x0074843C.
pub fn effects_flags(world: &World, data: Option<&dyn crate::game::Data>, object: u32) -> i32 {
    world
        .get(object)
        .filter(|o| !matches!(o.kind, ObjectType::Area | ObjectType::Module))
        .map_or(0, |o| {
            let base = if o.kind == ObjectType::Creature {
                data.and_then(|d| d.m2da_int(TABLE_APPEARANCE, "DefaultEffectFlags", o.appearance, ""))
                    .unwrap_or(0)
            } else {
                0
            };
            o.effects.iter().filter(|e| !e.invalid).fold(base, |f, e| f | e.flags)
        })
}

/// How deep effect events may raise one another before the next is dropped.
const DEPTH: u32 = 32;

/// events_h's `EVENT_TYPE_DEATH`.
const EVENT_DEATH: i32 = 4;

/// How long a death left to the default takes, in seconds: a host that plays no death animation
/// has its creatures' deaths finished this long after the death effect took them (a stand-in for
/// the animation's length, not the game's).
pub const DEATH_DELAY: f64 = 2.0;

/// The `EFFECT_TYPE_*` the engine's own constructors make (effect_constants_h.nss; the exe's
/// ScriptCommand::EFFECT* give the same numbers).
const TYPE_DEATH: i32 = 7;
pub(crate) const TYPE_AOE: i32 = 5;
const TYPE_MODIFY_PROPERTY: i32 = 1012;
const TYPE_DAMAGE: i32 = 1013;
const TYPE_IMPACT: i32 = 1024;
const TYPE_DECREASE_PROPERTY: i32 = 1058;

/// effect_modify_property_h's `EFFECT_MODIFY_PROPERTY_ATTRIBUTE_ALL`: the six attributes, 1 to 6.
const ALL_ATTRIBUTES: i32 = -1000;

/// script.ldf's `PROPERTY_VALUE_TOTAL` and `PROPERTY_VALUE_MODIFIER`.
#[cfg(test)]
const VALUE_TOTAL: i32 = 1;
#[cfg(test)]
const VALUE_BASE: i32 = 2;
const VALUE_MODIFIER: i32 = 4;

/// script.ldf's `EFFECT_DURATION_TYPE_PERMANENT`, `_EQUIPPED`, `_INNATE`: what the exe's Prepare
/// makes an unknown duration type, and the kinds (with DEATH) the removals leave be.
const DURATION_PERMANENT: i32 = 3;
pub(crate) const DURATION_EQUIPPED: i32 = 4;
/// An effect of what the object is: a creature's crust effect, creature_core's on spawn.
pub const DURATION_INNATE: i32 = 5;

/// script.ldf's `EFFECT_TYPE_VISUAL_EFFECT`: its row of the visual effects table in int 0.
pub const TYPE_VISUAL_EFFECT: i32 = 4;

/// The engine's own arguments of an effect (`SetEffectEngine*`), kept apart from the scripts'
/// (the exe's second `CDataArrays` at effect+0x54: DAOLib dev/script_commands/effect_access.md).
/// Nothing here reads them yet but the visual effect's row (int 2).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EngineArguments {
    pub ints: Vec<i32>,
    pub floats: Vec<f32>,
    pub objects: Vec<u32>,
    pub vectors: Vec<[f32; 3]>,
}

/// An effect's contents.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EffectData {
    /// Which effect this is (`GetEffectID`, `RemoveEffect`): given when it is made, from one
    /// counter for the game (the exe's 0x00C1CF10, from 1, never -1), 0 for a type-0 effect; a
    /// copy keeps it, so every copy of one effect, applied or not, has the same id
    /// (effect_access.md).
    pub id: i32,
    pub kind: i32,
    pub creator: u32,
    pub ability: i32,
    pub duration_type: i32,
    pub duration: f32,
    pub flags: i32,
    /// The effect's flag list (`CDataArrays::SetFlag`, 0x00A5B890; not the flags word): the spawned-dead mark is at
    /// index 4.
    pub marks: Vec<i32>,
    pub animation: i32,
    pub ints: Vec<i32>,
    pub floats: Vec<f32>,
    pub objects: Vec<u32>,
    pub strings: Vec<String>,
    /// Its script vectors: an effect applied at a location has the location's position in 0 and
    /// its orientation in 1 (here `[facing, 0, 0]`, a location keeping a facing).
    pub vectors: Vec<[f32; 3]>,
    /// The engine's arguments (`SetEffectEngine*`).
    pub engine: EngineArguments,
    /// Its invalid word (+0x48): set by `SetIsCurrentEffectValid(FALSE)` and by its removal, as
    /// its REMOVE_EFFECT begins; `IsEffectValid` and `GetHasEffects` pass over an invalid one.
    pub invalid: bool,
    /// When a temporary effect ends, on the world's clock (`World::now`, seconds): set when it is
    /// applied, its duration on.
    pub ends: Option<f64>,
}

impl EffectData {
    /// The visual effects table's row this effect shows while it is held, if any: its engine int 2
    /// (`EFFECT_INTEGER_VFX`), made a visual by 0x0079FC10 when above 0 on a valid effect (+0x48 clear): the row, scale
    /// and tint read by 0x0079F540, the visual made through the holder's slot 0x40, its handle kept at +0x74; otherwise
    /// engine int 2 is set to 0 (DAOLib dev/COMBAT.md, "Which effects reach it", 8cc56dc). It is reached by every type
    /// without an apply handler, the scripted types 1000 and up (0x007A0E30 → `EffectsHolder::RaiseApplyEffect`
    /// 0x0079FE90 → 0x0079FC10): a damage over time's crust (fire's 10, `_EffectDOT`), a cone's (`EffectConeCasting`,
    /// type 1030); and by the handlers of types 5 (0x007A0348) and 8, paralysis (0x007A05D7; spell_cone's
    /// CONE_OF_COLD_FROZEN_VFX); type 4's start writes its row there itself (0x007A00A0); and by type 7's, the death
    /// (0x007A12E0 calls RaiseApplyEffect 0x0079FE90 at 0x007A1371 for any non-null effect, and 0x0079FE90 always ends in
    /// 0x0079FC10 at 0x007A0078; its only callers are 0x007A110F, no handler, and 0x007A1371; lib-agent-2), though a death
    /// draws nothing unless a script set its engine int 2 [I], as EffectDeath() and a deathblow's death set only script
    /// ints. Types 2, 6, 9, 10 and 11 never reach it (so a movement rate's, type 9, spell_cone's SLOW_VFX, shows nothing); type 1's handler is not
    /// read and shows none here. 0x007C4A60's refusal (an INSTANT effect on a
    /// target whose slot 0x64 answers above 2) is not modelled, as for type 4.
    pub fn visual_row(&self) -> Option<i32> {
        let shows = matches!(self.kind, TYPE_VISUAL_EFFECT | 5 | 8 | TYPE_DEATH) || self.kind > LAST_NATIVE;
        self.engine
            .ints
            .get(2)
            .copied()
            .filter(|&row| shows && row > 0 && !self.invalid)
    }
}

/// The effect events being run at once, kept on the world because each runs in its own nested
/// `Functions` (and through `HandleEvent`, which hands a copy of the event on to rules_core), so
/// nothing on the script's own `Functions` or event reaches back to the code that raised it.
///
/// `valid` is the validity of the effect whose APPLY_EFFECT (or REMOVE_EFFECT) event is running:
/// set TRUE before the event, written by `SetIsCurrentEffectValid` (the exe writes the effect's
/// own invalid word), read after it. Each raise saves the one before and restores it, so an
/// effect applied from inside another's handler has its own. None while no effect event runs:
/// then `SetIsCurrentEffectValid` writes nothing.
#[derive(Debug, Default)]
pub(crate) struct Running {
    valid: Option<bool>,
    /// The effects whose REMOVE_EFFECT is running (holder, id): a handler removing its own effect
    /// again raises nothing more.
    removing: Vec<(u32, i32)>,
    depth: u32,
    /// The last effect id given (`EffectData::id`).
    last_id: i32,
}

/// Whether the removals by filter take an effect (the exe's 0x007A0C90 with its added test,
/// effect_access.md): not one already invalid (being removed), and never an equipped item's (4),
/// an innate (5) or a death (6) effect.
fn removable(e: &EffectData) -> bool {
    !e.invalid && !matches!(e.duration_type, DURATION_EQUIPPED | DURATION_INNATE | DURATION_DEATH)
}

/// `CGameEffect::Prepare` (0x0065C760, effect_access.md), as each `Engine_Apply*` runs it: a
/// duration type of 1 to 4 or 6 kept, any other made PERMANENT (3); the duration set for a
/// TEMPORARY one alone; the creator and the ability as given, the caller having put an area of effect's own creator in
/// place of the area ([`creator_of`]).
fn prepare(e: &mut EffectData, duration_type: i32, duration: f32, creator: u32, ability: i32) {
    e.duration_type = if matches!(duration_type, 1..=4 | 6) {
        duration_type
    } else {
        DURATION_PERMANENT
    };
    if e.duration_type == DURATION_TEMPORARY {
        e.duration = duration.max(0.0);
    }
    e.creator = creator;
    e.ability = ability;
}

/// An effect's creator as Prepare (0x0065C760) and ApplyEffectVisualEffect (0x0079F410) store it: an area of effect
/// stands for its own creator (+0x4AC; effect_access.md), anything else as given.
fn creator_of(world: &World, creator: u32) -> u32 {
    world
        .get(creator)
        .and_then(|o| o.aoe.as_ref())
        .map_or(creator, |a| a.creator)
}

/// An effect list's index as the exe's `CDataArrays::Set*` takes it (effect_access.md): -1 empties
/// the list and loses the write; any other negative index asks for a resize past memory (effect_access.md:92, 0x00C2A8D4
/// the static dummy [C]; that it is a crash is [I]), and here changes nothing.
/// The native visual effect's start (0x007A00A0, effect_access.md): its row (int 0) also in engine int 2, its holder (an
/// area for one at a location) in object 0.
fn start_visual(e: &mut EffectData, holder: u32) {
    let row = e.ints.first().copied().unwrap_or(0);
    put(&mut e.engine.ints, 2, 0, row);
    put(&mut e.objects, 0, OBJECT_INVALID, holder);
}

fn put_at<T: Clone>(list: &mut Vec<T>, index: i32, zero: T, value: T) {
    match usize::try_from(index) {
        Ok(i) => put(list, i, zero, value),
        Err(_) if index == -1 => list.clear(),
        Err(_) => {}
    }
}

/// A visual effect the engine applies itself, not a script: an ability's conjure effect
/// (abi_base's ConjureVFX), a temporary type-4 effect on the caster for the conjure's length,
/// made as the use begins and running with its conjure (0x007445A7 in 0x00743F50, 0x007A66A0;
/// lib-agent-2's reading, DAOLib's dev/EFFECTS.md). The host draws it while it is kept.
pub fn apply_visual_effect(
    functions: &mut Functions<'_>,
    target: u32,
    row: i32,
    duration_type: i32,
    duration: f32,
    ability: i32,
) {
    let e = EffectData {
        kind: TYPE_VISUAL_EFFECT,
        creator: target,
        ability,
        duration_type,
        duration,
        ints: vec![row],
        ..EffectData::default()
    };
    functions.apply_effect(target, e);
}

/// Takes off an object's visual effects of a row and ability: a use's end takes its conjure
/// effect with it, interrupted or not (0x00746BA0).
pub fn remove_visual_effects(functions: &mut Functions<'_>, target: u32, row: i32, ability: i32) {
    functions.remove_effects_where(target, |e| {
        e.kind == TYPE_VISUAL_EFFECT && e.ability == ability && e.ints.first() == Some(&row)
    });
}

/// Ends every temporary effect whose time is up by the world's clock (`World::now`), each with its
/// REMOVE_EFFECT event on its holder's script, and finishes each death left in `World::dying`
/// [`DEATH_DELAY`] or more ago ([`finish_death`]). The host calls this each frame, after moving
/// the clock on; nothing else expires effects.
pub fn expire_effects(functions: &mut Functions<'_>) {
    let now = functions.world.now;
    let mut due = Vec::new();
    for holder in functions.world.ids() {
        if functions.world.update_held(holder) {
            continue;
        }
        if let Some(o) = functions.world.get(holder) {
            due.extend(
                o.effects
                    .iter()
                    .filter(|e| e.ends.is_some_and(|t| t <= now))
                    .map(|e| (holder, e.id)),
            );
        }
    }
    for (holder, id) in due {
        functions.remove_effect(holder, id);
    }
    let finished: Vec<u32> = functions
        .world
        .dying
        .iter()
        .filter(|d| now - d.2 >= DEATH_DELAY)
        .map(|d| d.0)
        .collect();
    for creature in finished {
        finish_death(functions, creature);
    }
}

/// A death's animation begun by the host, `seconds` long: the death is finished
/// ([`finish_death`], by `expire_effects`) when it ends instead of [`DEATH_DELAY`] after it began.
/// A creature not dying is left alone.
pub fn play_death(world: &mut World, creature: u32, seconds: f32) {
    let now = world.now;
    if let Some(d) = world.dying.iter_mut().find(|d| d.0 == creature) {
        d.2 = now + f64::from(seconds) - DEATH_DELAY;
    }
}

/// A creature's death finished, as the exe's death sub-action does when its death animation ends:
/// EVENT_TYPE_DEATH (4) run at once on the creature's own script, its creator the killer (the
/// death effect's creator, as `World::dying` keeps it), and its entry taken out of
/// `World::dying`. `expire_effects` calls this when the death is due (after [`DEATH_DELAY`], or
/// when the animation the host gave [`play_death`] ends); a creature not there is finished with no
/// killer. What the engine does for a party member besides (the party's state) is not read.
pub fn finish_death(functions: &mut Functions<'_>, creature: u32) {
    let dying = &mut functions.world.dying;
    let killer = dying.iter().find(|d| d.0 == creature).map_or(OBJECT_INVALID, |d| d.1);
    dying.retain(|d| d.0 != creature);
    let mut event = EventData::new(EVENT_DEATH);
    event.creator = killer;
    event.target = creature;
    if let Err(error) = functions.run_on_object(creature, event) {
        functions.log.push(format!("death of {creature}: {error}"));
    }
}

/// The death animation tables: 103 `UnsyncDeathAnimations`, 102 `SyncDeathAnimations` (`React` the dying creature's row).
const TABLE_UNSYNC_DEATH: i32 = 103;
/// anim_base's Die, the death's animation where its table has no row (0x005CA740's fallback).
const DIE_ANIMATION: i32 = 250;

/// A death effect's animation (+0x34), as the type-7 apply handler (0x007A12E0) has it from 0x005CA740(row, unsync): the `React`
/// of table 103 (unsync) or 102 (sync, a deathblow's) at the row, 250 where there is none (DAOLib dev/COMBAT.md, "The
/// animation: Die, then Dead held").
fn death_animation(data: Option<&dyn crate::game::Data>, row: i32, unsync: bool) -> i32 {
    let table = if unsync {
        TABLE_UNSYNC_DEATH
    } else {
        crate::attack::TABLE_SYNC_DEATH
    };
    data.and_then(|d| d.m2da_int(table, "React", row, ""))
        .filter(|&a| a > 0)
        .unwrap_or(DIE_ANIMATION)
}

/// A creature's death effect as sub-action 51 (0x007AAC10) plays it: its animation (+0x34) and whether it is a sync death (a
/// deathblow's, played through 0x007A7290), from the first valid death effect it holds. The sub-action reads engine int 3, which
/// the type-7 handler sets to 1 exactly when script int 1 is 0; both are read, so a death effect kept from before the handler
/// set it (a save made by an older Paragon) is still told apart.
pub fn death_shown(world: &World, creature: u32) -> Option<(i32, bool)> {
    world
        .get(creature)?
        .effects
        .iter()
        .find(|e| e.kind == TYPE_DEATH && !e.invalid)
        .map(|e| {
            let unsync = e.engine.ints.get(3) == Some(&1) || e.ints.get(1).copied().unwrap_or(0) == 0;
            (e.animation, !unsync)
        })
}

/// The creature's top effect as the holder's list at creature +0x158 answers it (0x004621C0): the valid effect of the highest
/// animation priority above 0. Which effects that list holds, and its order among equal priorities, are not read [I]; the
/// first of the highest is taken.
pub fn top_animation_effect<'a>(
    data: Option<&dyn crate::game::Data>,
    o: &'a crate::world::Object,
) -> Option<&'a EffectData> {
    let mut top: Option<(&EffectData, i32)> = None;
    for e in o.effects.iter().filter(|e| !e.invalid) {
        let p = animation_priority(data, e);
        if p > 0 && top.is_none_or(|(_, q)| p > q) {
            top = Some((e, p));
        }
    }
    top.map(|(e, _)| e)
}

/// Whether the object has an ExecuteEffect current or queued (0x0073C650(0x20)).
fn has_execute_effect(o: &crate::world::Object) -> bool {
    o.current
        .iter()
        .chain(o.commands.iter())
        .any(|c| c.kind == EXECUTE_EFFECT)
}

/// `CCObject::QueueExecuteEffect` (0x00695F20), which tests nothing itself: the data filled only for an INSTANT effect
/// (0x00695F71: int 1 the animation, int 2 the priority, object 1 the creator), then `QueueNewCommand(0x20, data, 1, 1, 0, -1,
/// 1)` (0x0073D000): in front, static, by commands.gda's add behaviour 2 (`ClearAllCommands(1, 0)` first). Its callers are
/// slot 0x1C (`Functions::execute_effect`), `CCCreature::Update` ([`update_execute_effect`]) and 0x006978F0 (ID 14155),
/// whose own callers are not traced.
fn queue_execute_effect(world: &mut World, data: Option<&dyn crate::game::Data>, target: u32, e: &EffectData) {
    let mut command = crate::commands::CommandData {
        kind: EXECUTE_EFFECT,
        is_static: true,
        ..crate::commands::CommandData::default()
    };
    if e.duration_type == DURATION_INSTANT {
        command.ints = vec![0, e.animation, animation_priority(data, e)];
        command.objects = vec![OBJECT_INVALID, e.creator];
    }
    crate::commands::queue_command_front(world, target, command, ADD_HARD_CLEAR);
}

/// `CCCreature::Update`'s own queuing (0x006BE6FF-0x006BE720; read by lib-agent-2, DAOLib 3d0afd0): a creature whose top
/// effect is valid (+0x48 == 0) and that has no ExecuteEffect current or queued gets one for it (0x00695F20). So a 32 ended
/// while its effect still stands (SetActive(FALSE)'s ClearAllCommands(1, 1)) comes back on the next update. The host calls
/// it each frame for each creature it updates. Whether queued.
pub fn update_execute_effect(world: &mut World, data: Option<&dyn crate::game::Data>, creature: u32) -> bool {
    let Some(o) = world.get(creature).filter(|o| o.kind == ObjectType::Creature) else {
        return false;
    };
    if has_execute_effect(o) {
        return false;
    }
    let Some(top) = top_animation_effect(data, o).cloned() else {
        return false;
    };
    queue_execute_effect(world, data, creature, &top);
    true
}

fn put<T: Clone>(list: &mut Vec<T>, index: usize, zero: T, value: T) {
    if list.len() <= index {
        list.resize(index + 1, zero);
    }
    list[index] = value;
}

/// The creature local the engine reads for a creature placed dead (its well-known variable 4, key
/// {0,4}: lib-agent-2-spawndead.md).
pub const SPAWN_DEAD: &str = "CREATURE_SPAWN_DEAD";
/// script.ldf's `EFFECT_TYPE_SIMULATE_DEATH`.
pub const TYPE_SIMULATE_DEATH: i32 = 1045;
/// The mark the spawn's SimulateDeath carries: `CDataArrays::SetFlag(4, 1)` (0x00A5B890), the DWORD at
/// index 4 of the effect's flag list (`CDataArrays+0xC`), apart from the flags word `+0x3C` that
/// GetEffectFlags and GetEffectsFlags read; the test is `HasSimulateDeath(flagOnly)` (0x0079FD80),
/// matcher 0x0079F2E0 with value 4 (its body not read), DAOLib dev/script_commands/effect_access.md,
/// "Read for DAOParagonEngine #169".
const SPAWNED_DEAD_MARK: usize = 4;

impl Functions<'_> {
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
    ///   it, health untouched (a creature playing dead; utility_h's combat start removes it);
    /// - -1: every SimulateDeath taken off;
    /// - anything else: nothing.
    ///
    /// Not modelled: the reader's save and restore of the active bytes around it, and the obstacle
    /// and physics controller dropped (Paragon keeps neither); nor the corpse decay the variable
    /// refuses (0x006A3AD0), as Paragon decays no corpse yet. A save's load does not run it (#20).
    pub fn spawn_dead(&mut self, o: u32) {
        let Some(c) = self.world.get(o).filter(|c| c.kind == ObjectType::Creature) else {
            return;
        };
        match c.locals.ints.get(SPAWN_DEAD).copied().unwrap_or(0) {
            1 => {
                self.set_property(o, crate::combat::HEALTH, crate::properties::CURRENT, 0.0);
                if crate::creature::is_immortal(self.world, o) == 0 {
                    let mut death = self.new_effect(TYPE_DEATH, o);
                    death.duration_type = DURATION_DEATH;
                    self.hold_effect(o, death);
                }
            }
            2 => {
                let has = c
                    .effects
                    .iter()
                    .any(|e| e.kind == TYPE_SIMULATE_DEATH && !e.invalid && e.marks.get(SPAWNED_DEAD_MARK) == Some(&1));
                if !has {
                    let mut e = self.new_effect(TYPE_SIMULATE_DEATH, o);
                    e.duration_type = DURATION_PERMANENT;
                    put(&mut e.marks, SPAWNED_DEAD_MARK, 0, 1);
                    self.hold_effect(o, e);
                }
            }
            -1 => self.remove_effects_where(o, |e| e.kind == TYPE_SIMULATE_DEATH),
            _ => {}
        }
    }

    /// A deathblow's kill, as CommandDeathBlow's start (0x00745E10) makes it when the attacker's command 38 begins
    /// (0x007461A6-0x00746234; DAOLib dev/ANIMATION.md, "The deathblow"): a death effect (type 7, `0xA652A0(7)` at
    /// 0x007461C3), duration type 6, the attacker its creator, its ints the table-102 row and 1 (a sync death), or 1 and 0
    /// where there is no row (a plain death, table 103's row 1), added to the target through 0x007A1A20 (at 0x00746234).
    /// That add goes to 0x007A1920, which passes over a type-7 effect when the target holds a death effect already
    /// (0x007A1983-0x007A19A3), and else to the native handler 0x007A12E0: APPLY_EFFECT on the target's script, then
    /// ExecuteEffect (command 32), whose sub-action plays the death's animation (here the host's, from [`death_shown`]).
    /// Not ApplyEffectOnObject (0x0065CA20), so the immortal flag is neither read nor cleared. No scripted damage is dealt.
    pub fn deathblow_death(&mut self, attacker: u32, target: u32, row: i32) {
        let Some(o) = self.world.get(target) else { return };
        if o.effects.iter().any(|e| e.kind == TYPE_DEATH && !e.invalid) {
            return;
        }
        let mut death = self.new_effect(TYPE_DEATH, attacker);
        death.duration_type = DURATION_DEATH;
        death.ints = if row > 0 { vec![row, 1] } else { vec![1, 0] };
        self.hold_effect(target, death);
    }

    /// A new effect of a type, its id the next of the game's (0 for type 0).
    pub(crate) fn new_effect(&mut self, kind: i32, creator: u32) -> EffectData {
        let id = if kind == 0 {
            0
        } else {
            let running = &mut self.world.effect_events;
            running.last_id = match running.last_id.wrapping_add(1) {
                -1 | 0 => 1,
                n => n,
            };
            running.last_id
        };
        // The effect's constructor (0x00A650C0) copies its row's `Flags` and `Animation` from effects.gda (the native types'
        // handlers set theirs: the paralysis row's are its 1023 and 998, which the handler's own values equal), so
        // `GetEffectsFlags` and the engine's own refusals see what the row says of every effect, the scripts' EffectStun
        // as the native paralysis.
        let row = |column: &str| {
            self.data
                .and_then(|d| d.m2da_int(TABLE_EFFECTS, column, kind, ""))
                .unwrap_or(0)
        };
        let (flags, animation) = if kind == 0 {
            (0, 0)
        } else {
            (row("Flags"), row("Animation"))
        };
        EffectData {
            id,
            kind,
            creator,
            flags,
            animation,
            ..EffectData::default()
        }
    }

    /// OBJECT_SELF as an engine constructor's creator (EffectImpact, EffectModifyProperty): the
    /// caller where it is an object, else none (effect_access.md, 0x00662A00).
    fn self_creator(&self, m: &Machine) -> u32 {
        if self.world.get(m.caller).is_some() {
            m.caller
        } else {
            OBJECT_INVALID
        }
    }

    fn keep_effect(&mut self, e: EffectData) -> Value {
        let id = self.world.keep(EngineData::Effect(e));
        Value::Engine(Engine { kind: EFFECT, id })
    }

    /// An effect popped; the null handle as a default (type-0) effect, for the functions that have not been read for it.
    fn pop_effect(&mut self, m: &mut Machine) -> Result<EffectData, String> {
        Ok(self.pop_effect_or_null(m)?.unwrap_or_default())
    }

    /// An effect popped, or none for the null handle: what RSADD reserves for an `effect` variable (0x00A30700 →
    /// 0x00A2D920(type − 0x10, 0) → the structure factory's slot 8, 0x00674AF0, which returns 0 for an effect with
    /// argument 0, 0x00674C5B; DAOLib dev/script_commands/effect_access.md "The factory returns null"). Only `Effect()`
    /// makes a type-0 object.
    fn pop_effect_or_null(&mut self, m: &mut Machine) -> Result<Option<EffectData>, String> {
        match m.pop()? {
            Value::Engine(Engine { kind: EFFECT, id: 0 }) => Ok(None),
            Value::Engine(Engine { kind: EFFECT, id }) => Ok(Some(match self.world.engine(id) {
                Some(EngineData::Effect(e)) => e.clone(),
                _ => EffectData::default(),
            })),
            v => Err(format!("an effect wanted, {v:?} found")),
        }
    }

    /// Puts an effect on an object, as ApplyEffectOnObject does: on a creature, placeable, item or area of effect
    /// alone, the rest dropped. Given its id; a
    /// scripted type's APPLY_EFFECT run on the target's script, and dropped if that marked it
    /// invalid; a native type handled here. An instant effect is then gone, the rest kept.
    pub(crate) fn apply_effect(&mut self, target: u32, e: EffectData) {
        let Some(o) = self.world.get(target) else { return };
        if !matches!(
            o.kind,
            ObjectType::Creature | ObjectType::Placeable | ObjectType::Item | ObjectType::AreaOfEffect
        ) {
            return;
        }
        self.hold_effect(target, e);
    }

    /// Puts an effect on whatever holds it (an object, or an area for one applied at a location),
    /// as the effects manager does (0x007A1920): a scripted type's APPLY_EFFECT, a native type
    /// handled here, an instant one then gone.
    fn hold_effect(&mut self, target: u32, mut e: EffectData) {
        let now = self.world.now;
        if self.world.get(target).is_none() {
            return;
        }
        if e.kind == TYPE_DEATH {
            // The exe's native death handler (0x007A12E0) makes it a death effect first, then
            // raises its APPLY_EFFECT itself, so the scripts' Effects_HandleApplyEffectDeath runs.
            e.duration_type = DURATION_DEATH;
            // Its step 2 (DAOLib dev/COMBAT.md, "The type-7 apply handler"): the death's animation (+0x34) from
            // 0x005CA740(int 0, int 1 == 0); an unsync death (int 1 is 0) has its engine int 3 (the +0x54 array) set to
            // 1, which sub-action 51 (0x007AAC10) reads to tell it from a deathblow's sync death.
            let row = e.ints.first().copied().unwrap_or(0);
            let unsync = e.ints.get(1).copied().unwrap_or(0) == 0;
            e.animation = death_animation(self.data, row, unsync);
            if unsync {
                put(&mut e.engine.ints, 3, 0, 1);
            }
        }
        if e.kind == TYPE_VISUAL_EFFECT {
            start_visual(&mut e, target);
        }
        if e.duration_type == DURATION_TEMPORARY {
            e.ends = Some(now + f64::from(e.duration));
        }
        let scripted = !(1..=LAST_NATIVE).contains(&e.kind) || e.kind == TYPE_DEATH;
        if scripted && self.sync_refused(target, &e) {
            return;
        }
        if scripted && !self.raise_effect_event(EVENT_APPLY, target, &e) {
            return;
        }
        if e.kind == TYPE_DEATH {
            self.apply_death_natively(target, e.creator);
        }
        if !self.animate_effect(target, &mut e) {
            return;
        }
        // The apply's last step for an effect still valid (0x007A0E30: +0x48 tested at 0x007A1260, the call at 0x007A129E), and
        // the death handler's (0x007A12E0, at 0x007A13EC): the holder's slot 0x1C, which may queue ExecuteEffect. It comes
        // before the effect is listed (0x0079F180 at 0x007A12A2, taken to be the list's add [I]), so the top effect it compares
        // with is another.
        self.execute_effect(target, &e);
        // EFFECT_TYPE_AOE's native handler (0x007A0230): its area of effect made, its id in the effect's object 0 (aoe.rs).
        if e.kind == TYPE_AOE {
            self.apply_area_of_effect(target, &mut e);
        }
        // The other native types (visual effects, areas of effect, camera shakes, paralysis,
        // movement rates, alpha) are kept, so GetHasEffects sees them; a visual effect the host
        // draws from the list (paragon's vfx.rs), what the others show or do is not played yet.
        // An instant visual effect is never kept, so it goes to the host to play once.
        if e.duration_type == DURATION_INSTANT {
            if e.kind == TYPE_VISUAL_EFFECT {
                self.world.instant_visuals.push((target, e));
            }
            return;
        }
        // A visual effect's own row (its int 0), else the row any held effect carries in its engine int 2
        // (EffectsHolder::RaiseApplyEffect 0x0079FE90, `EffectData::visual_row`).
        let row = if e.kind == TYPE_VISUAL_EFFECT {
            e.ints.first().copied()
        } else {
            e.visual_row()
        };
        if let Some(row) = row {
            self.world.applied_visuals.push((target, e.id, row));
        }
        if let Some(o) = self.world.get_mut(target) {
            let id = e.id;
            o.effects.push(e);
            self.world.effect_poses.push((target, id, true));
        }
    }

    /// What the apply (0x007A0E30, at 0x007A11DC..0x007A1225, after the APPLY_EFFECT script has run; DAOLib dev/COMBAT.md, "An
    /// instant effect with an animation becomes temporary") does to an effect of a creature that shows an animation (its row's
    /// priority above 0): an INSTANT one becomes TEMPORARY, its duration the animation's clip in the target's own tree (the
    /// script's is ignored), and is dropped as invalid when the target already holds an effect of its type. Returns false for
    /// the dropped. A TEMPORARY effect is lengthened by its clip too, unless the clip loops (the script's 0.5 s knockdown played
    /// its get-up at 1.85 s in Eluvian: 0.5 + the human's 1.37; the engine's test is 0x00695390 (the creature's animation set, 0x00A5E940, or else table 0's Type & 1,
    /// ANIMATION.md:356 [C], its meaning a loop [I], :1449); the port reads only the Type bit 0:
    /// anim_base's Type bit 0, so a stun's 'dazed' or a root adds nothing; DAOLib ANIMATION.md, #132). Where the host gives no
    /// clip lengths the clip is 0.
    /// Whether an animation row loops (anim_base's or anim_combat's `Type`, bit 0), as ANIMATION.md has a loop.
    fn animation_loops(&self, row: i32) -> bool {
        const ANIM_BASE: i32 = 0;
        const ANIM_COMBAT: i32 = 104;
        self.data
            .and_then(|d| {
                d.m2da_int(ANIM_COMBAT, "Type", row, "")
                    .or_else(|| d.m2da_int(ANIM_BASE, "Type", row, ""))
            })
            .is_some_and(|t| t & 1 != 0)
    }

    /// The holder's slot 0x1C, `CCObject::QueueEffectAnimation` (0x006977C0): an effect whose animation priority
    /// ([`animation_priority`]) is above 0 queues ExecuteEffect (`CCObject::QueueExecuteEffect` 0x00695F20) where the creature
    /// has none current or queued (0x0073C650(0x20)), or where the effect is INSTANT (+0x28 == 1) and ranks with or above the
    /// creature's top effect (creature +0x158 through 0x004621C0, compared at 0x006977E9-0x006977FA). An object with no
    /// effects list at +0xE8 queues nothing; that only a creature has one is taken [I]. QueueExecuteEffect fills the
    /// command's data only for an INSTANT effect (0x00695F71): int 1 its animation (0x00A53690), int 2 its priority, object 1
    /// its creator (+0x40). It queues by `QueueNewCommand(0x20, data, 1, 1, 0, -1, 1)` (0x0073D000): at the front, static,
    /// not the player's, by commands.gda's add behaviour (2), so `ClearAllCommands(1, 0)` first: the queued commands not
    /// static dropped silently, the one under way ended CLEARED unless static (DAOLib dev/COMBAT.md, "Queuing it clears the
    /// queue"). So an Overwhelm's caster, whose impact applies EFFECT_TYPE_OVERWHELMING to itself, ends its UseAbility
    /// COMMAND_FAILED_COMMAND_CLEARED, as vanilla's does.
    fn execute_effect(&mut self, target: u32, e: &EffectData) {
        let priority = animation_priority(self.data, e);
        if priority <= 0 {
            return;
        }
        let Some(o) = self.world.get(target) else { return };
        if o.kind != ObjectType::Creature {
            return;
        }
        let outranks = e.duration_type == DURATION_INSTANT
            && top_animation_effect(self.data, o).is_some_and(|top| priority >= animation_priority(self.data, top));
        if has_execute_effect(o) && !outranks {
            return;
        }
        queue_execute_effect(self.world, self.data, target, e);
    }

    fn animate_effect(&mut self, target: u32, e: &mut EffectData) -> bool {
        let Some(o) = self.world.get(target) else { return true };
        if o.kind != ObjectType::Creature || e.animation <= 0 {
            return true;
        }
        let priority = self
            .data
            .and_then(|d| d.m2da_int(TABLE_EFFECTS, "Priority", e.kind, ""))
            .unwrap_or(0);
        if priority <= 0 {
            return true;
        }
        let instant = e.duration_type == DURATION_INSTANT;
        let lengthened = e.duration_type == DURATION_TEMPORARY && !self.animation_loops(e.animation);
        if !instant && !lengthened {
            return true;
        }
        if instant && o.effects.iter().any(|x| x.kind == e.kind && !x.invalid) {
            return false;
        }
        let gender = o.state.get("gender").copied().unwrap_or(1);
        let clip = self
            .data
            .and_then(|d| d.animation_length(o.appearance, gender, e.animation))
            .unwrap_or(0.0);
        if instant {
            e.duration_type = DURATION_TEMPORARY;
            e.duration = clip;
        } else {
            e.duration += clip;
        }
        e.ends = Some(self.world.now + f64::from(e.duration));
        true
    }

    /// The engine's own work for a death effect (EFFECT_TYPE_DEATH, 7) its script left valid
    /// (the exe's 0x007A12E0, read by lib-agent-2): the target's health 0 (the exe's IsDead is
    /// health at or below 0, which is all IsDead reads; there is no flag) and,
    /// for a creature, its death handed to the host. What else the native side removes is not
    /// read: the scripts remove the effects they choose. A placeable's death the scripts send
    /// DEATH for themselves, so it is not handed on; a ghost's is, and its deactivation ends it.
    fn apply_death_natively(&mut self, target: u32, killer: u32) {
        let now = self.world.now;
        let was_dead = self.world.creature_dead(target);
        let Some(o) = self.world.get_mut(target) else { return };
        o.properties
            .insert((crate::combat::HEALTH, crate::combat::CURRENT), 0.0);
        // A placeable's health is its state's (`properties::health_of`), so it reads dead too.
        if o.kind == ObjectType::Placeable {
            o.state.insert("health", 0);
        }
        // The death effect's apply removes the creature's innate visual effects, its crust: the
        // effects that pass three ANDed matchers (0x007A137D-0x007A13D2, evaluator 0x00A64770),
        // duration type 5, type 4 and not invalid (invalid word 0); an already invalid one stays.
        // The host plays their cessation as they go from the list.
        o.effects
            .retain(|e| !(e.kind == TYPE_VISUAL_EFFECT && e.duration_type == DURATION_INNATE && !e.invalid));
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
        let creature = o.kind == ObjectType::Creature;
        if creature && !self.world.dying.iter().any(|d| d.0 == target) {
            self.world.dying.push((target, killer, now));
        }
        // #34: a selected creature dying is deselected (0x00639DB0, DAOLib dev/PARTY.md), so
        // control passes on where it was the only one.
        if creature {
            crate::party::on_death(self.world, target);
            // The health handler's death branch (0x006BC51B-0x006BC533): the party's tracking again for a party member.
            self.party_health_edge(target, was_dead);
        }
    }

    /// Takes an effect off its holder by its id, its REMOVE_EFFECT run first on the holder's
    /// script; one not there, or whose REMOVE_EFFECT is already running, is left alone.
    pub(crate) fn remove_effect(&mut self, holder: u32, id: i32) {
        if self.world.effect_events.removing.contains(&(holder, id)) {
            return;
        }
        let Some(e) = self
            .world
            .get(holder)
            .and_then(|o| o.effects.iter().find(|e| e.id == id))
            .cloned()
        else {
            return;
        };
        // Its invalid word set as its removal begins (0x007A0A90, effect_access.md): in its
        // REMOVE_EFFECT it reads invalid, and GetHasEffects passes over it.
        let mut e = e;
        e.invalid = true;
        if let Some(o) = self.world.get_mut(holder) {
            for x in o.effects.iter_mut().filter(|x| x.id == id) {
                x.invalid = true;
            }
        }
        self.world.effect_events.removing.push((holder, id));
        self.raise_effect_event(EVENT_REMOVE, holder, &e);
        self.world.effect_events.removing.retain(|&r| r != (holder, id));
        if let Some(o) = self.world.get_mut(holder) {
            o.effects.retain(|x| x.id != id);
        }
        self.world.effect_poses.push((holder, id, false));
        // EFFECT_TYPE_AOE's remove handler (0x007A0520, from the manager's table at 0x007A1840; DAOLib
        // dev/script_commands/aoe.md) asks the area of effect its apply made, the effect's object 0, to be destroyed.
        if e.kind == TYPE_AOE
            && let Some(&aoe) = e.objects.first()
        {
            self.area_of_effect_effect_removed(aoe);
        }
    }

    /// The apply's sync rules (`crate::sync::refusal`, 0x007A0E30 at 0x007A0F21..0x007A10FA), before the APPLY_EFFECT:
    /// a refused sync effect is made invalid, not kept and raises nothing, and its creator's effects of its ability by it
    /// are removed (0x007A0C90; a victim's GRABBED refused ends the grabber's GRABBING, and with it the grab).
    fn sync_refused(&mut self, holder: u32, e: &EffectData) -> bool {
        let Some(data) = self.data else { return false };
        let Some(why) = crate::sync::refusal(self.world, data, holder, e) else {
            return false;
        };
        self.log.push(format!(
            "effect {} of ability {} on {holder} refused: {why}",
            e.kind, e.ability
        ));
        let (creator, ability) = (e.creator, e.ability);
        self.remove_effects_where(creator, |x| x.ability == ability && x.creator == creator);
        true
    }

    /// Takes off an object's effects a test picks, each with its REMOVE_EFFECT: never one the
    /// removals by filter leave be ([`removable`]).
    fn remove_effects_where(&mut self, holder: u32, pick: impl Fn(&EffectData) -> bool) {
        let ids: Vec<i32> = self.world.get(holder).map_or(Vec::new(), |o| {
            o.effects
                .iter()
                .filter(|e| removable(e) && pick(e))
                .map(|e| e.id)
                .collect()
        });
        for id in ids {
            self.remove_effect(holder, id);
        }
    }

    /// AddItemVisualEffect (0x0065D4A0, DAOLib dev/script_commands/effect_access.md, read 2026-10-29 by lib-agent-2): a
    /// permanent visual effect of the row, the item its own creator; on an equipped item applied at once through its
    /// holder (0x007A1A20; the exe's test is the item's owner +0x4A8, set when equipped), else only stored in the item's
    /// effect record (+0x158, 0x00A64900 at 0x0065D59B), not run: the record is the object's ordinary one (`effects`),
    /// which the on-equip replays ([`Self::replay_item_effects`]). Not an item: nothing. The row is not checked.
    pub(crate) fn add_item_visual_effect(&mut self, item: u32, vfx: i32) {
        let Some(owner) = self.world.get(item).and_then(|o| o.item.as_ref()).map(|i| i.owner) else {
            return;
        };
        let mut e = self.new_effect(TYPE_VISUAL_EFFECT, item);
        e.duration_type = DURATION_PERMANENT;
        e.ints = vec![vfx];
        // ADDITEMVFX (0x0065D4A0) makes a type-4 effect of duration type 3 and tests the item's +0x4A8, its owner
        // (the CCItem virtual 0x00753E70 answers it): its only stores are the on-equip's creature id (0x006C17B0) and -1
        // from the on-unequip (0x006C1A28) and the item's set-up (0x00752F5C, 0x00758B7F). The on-equip and on-unequip
        // run for the active set alone, so an item stored in another weapon set has -1 and its effect is pending.
        let equipped = self
            .world
            .get(owner)
            .is_some_and(|o| o.equipped.values().any(|&x| x == item));
        if equipped {
            self.hold_effect(item, e);
        } else if let Some(o) = self.world.get_mut(item) {
            o.effects.push(e);
        }
    }

    /// The item holder's slot 5 (0x007A17D0), which the on-equip (0x006C16E0, at 0x006C1859-0x006C1864) calls for a slot
    /// other than the weapons' 0, 1 and 2, after the owner, the appearance and the wield and before the stats' recompute
    /// and EQUIP (effect_access.md, AddItemVisualEffect's State): every effect of the item's record replayed through
    /// 0x007A1650 and the apply 0x007A0E30, so a visual effect's start (the type-4 handler 0x007A00A0) runs again, the item
    /// its holder. The record is not added to. The on-unequip's slot 6 (0x007A1710) stops the visual effects and keeps
    /// them, which here is the host's: it draws an item's effects only while it is drawn on its wearer.
    pub(crate) fn replay_item_effects(&mut self, item: u32) {
        let Some(o) = self.world.get_mut(item) else { return };
        let mut started = Vec::new();
        for e in o.effects.iter_mut().filter(|e| e.kind == TYPE_VISUAL_EFFECT) {
            start_visual(e, item);
            started.push((item, e.id, e.ints.first().copied().unwrap_or(0)));
        }
        self.world.applied_visuals.extend(started);
    }

    /// RemoveItemVisualEffect (0x006747F0) by an effect's id (not a row: the ids
    /// GetItemVisualEffectsIDs gives), or RemoveAllItemVisualEffects (0x006748E0) with none: the
    /// item's visual effects of duration 1 to 3, each with its REMOVE_EFFECT; the walk starts from the item's one record
    /// (+0x158), so an effect stored while unequipped goes too ([I]: effect_access.md, the filter walk not stepped
    /// through). Not an item: nothing.
    pub(crate) fn remove_item_visual_effects(&mut self, item: u32, id: Option<i32>) {
        if self.world.get(item).is_some_and(|o| o.item.is_some()) {
            self.remove_effects_where(item, |e| e.kind == TYPE_VISUAL_EFFECT && id.is_none_or(|id| e.id == id));
        }
    }

    /// Runs an APPLY_EFFECT or REMOVE_EFFECT event at once on an object's own script, the effect
    /// as its effect 0, and says whether the effect still holds after (TRUE unless the script
    /// called `SetIsCurrentEffectValid(FALSE)`). A failing script is logged, not passed on: the
    /// script that applied or removed the effect goes on. Too deep, the event is dropped and the
    /// effect does not hold.
    fn raise_effect_event(&mut self, kind: i32, object: u32, effect: &EffectData) -> bool {
        if self.world.effect_events.depth >= DEPTH {
            self.log.push(format!(
                "effect {} ({}) on {object}: event {kind} raised {DEPTH} deep, not run",
                effect.id, effect.kind
            ));
            return false;
        }
        let mut event = EventData::new(kind);
        // The exe's APPLY_EFFECT and REMOVE_EFFECT (0x0079FE90, 0x007A0840) are made by the CScriptEvent
        // constructor (0x0069BAC0), whose creator and target are OBJECT_INVALID: the effect's creator is
        // not copied (a script reads it with GetEffectCreator). The runner, slot 0x28 of the holder (the object's
        // +0x70: 0x0069A130, a thunk to CCObject::RunEventScript 0x00698960), ends in 0x006985F0, which sets an
        // OBJECT_INVALID target to the object before the script runs (events.md), as `deliver` does.
        event.creator = OBJECT_INVALID;
        event.target = OBJECT_INVALID;
        event.effects = vec![effect.clone()];
        let previous = self.world.effect_events.valid.replace(true);
        self.world.effect_events.depth += 1;
        let result = self.run_on_object(object, event);
        self.world.effect_events.depth -= 1;
        let valid = std::mem::replace(&mut self.world.effect_events.valid, previous).unwrap_or(true);
        if let Err(error) = result {
            self.log.push(format!(
                "effect {} ({}) on {object}: event {kind}: {error}",
                effect.id, effect.kind
            ));
        }
        valid
    }

    /// The effect of the event running, where it is an effect's (APPLY_EFFECT or REMOVE_EFFECT).
    fn current_effect(&self) -> Option<&EffectData> {
        self.event
            .as_ref()
            .filter(|e| e.kind == EVENT_APPLY || e.kind == EVENT_REMOVE)
            .and_then(|e| e.effects.first())
    }

    /// A modify property effect's changes made to (or, `sign` -1, taken from) a creature's
    /// property modifiers, as the exe's ApplyEffectModifyProperty does: the first pair always,
    /// the second and third while their property is not 0; -1000 for all six attributes. The
    /// totals follow, worked out on each read (properties.rs).
    fn modify_properties(&mut self, object: u32, e: &EffectData, sign: f32) {
        for slot in 0..3 {
            let property = e.ints.get(slot).copied().unwrap_or(0);
            if slot > 0 && property == 0 {
                break;
            }
            let change = sign * e.floats.get(slot).copied().unwrap_or(0.0);
            let properties: Vec<i32> = if property == ALL_ATTRIBUTES {
                (1..=6).collect()
            } else {
                vec![property]
            };
            for p in properties {
                self.update_property(object, p, VALUE_MODIFIER, change);
            }
        }
    }

    /// The effects on an object a filter takes (0 or invalid for any).
    fn effects_on(&self, object: u32, kind: i32, ability: i32, creator: u32) -> Vec<EffectData> {
        self.world.get(object).map_or(Vec::new(), |o| {
            o.effects
                .iter()
                .filter(|e| kind == 0 || e.kind == kind)
                .filter(|e| ability <= 0 || e.ability == ability)
                .filter(|e| creator == OBJECT_INVALID || e.creator == creator)
                .cloned()
                .collect()
        })
    }

    pub(crate) fn effect_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        match command {
            19 => {
                let kind = m.pop_int()?;
                let e = self.new_effect(kind, m.caller);
                let v = self.keep_effect(e);
                m.push(v);
            }
            595 | 604 | 612 | 608 | 620 | 605 | 607 | 614 => {
                // IsEffectValid (0x0065D290): a type and not marked invalid. The getters read the
                // copy's fields (effect_access.md). An empty effect variable is the null handle (RSADD
                // pushes null, effect_access.md "The factory returns null"): IsEffectValid answers 0 and the
                // getters (0x0065C270's `or eax,-1` default) -1, OBJECT_INVALID for the creator; a type-0
                // effect from Effect() answers 0.
                let Some(e) = self.pop_effect_or_null(m)? else {
                    m.push(match command {
                        595 => Value::Int(0),
                        612 => Value::Object(OBJECT_INVALID),
                        _ => Value::Int(-1),
                    });
                    return Ok(());
                };
                m.push(match command {
                    595 => Value::Int((e.kind != 0 && !e.invalid).into()),
                    604 => Value::Int(e.kind),
                    612 => Value::Object(e.creator),
                    608 => Value::Int(e.duration_type),
                    620 => Value::Int(e.ability),
                    605 => Value::Int(e.flags),
                    607 => Value::Int(e.animation),
                    _ => Value::Int(e.id),
                });
            }
            613 | 621 | 609 | 611 => {
                // The setters (0x0065C360): on a null effect the value is popped, nothing written and the null pushed
                // back (effect_access.md, SetEffectCreator).
                let e = self.pop_effect_or_null(m)?;
                let value = if command == 613 {
                    Value::Object(m.pop_object()?)
                } else {
                    Value::Int(m.pop_int()?)
                };
                let Some(mut e) = e else {
                    m.push(null_effect());
                    return Ok(());
                };
                match (command, value) {
                    (613, Value::Object(o)) => e.creator = o,
                    (621, Value::Int(v)) => e.ability = v,
                    (609, Value::Int(v)) => e.flags = v,
                    (_, Value::Int(v)) => e.animation = v,
                    _ => unreachable!("popped as the command wants"),
                }
                let v = self.keep_effect(e);
                m.push(v);
            }
            683 | 685 | 687 | 689 => {
                // GetEffectInteger, Float, Object, String: a null effect gives -1, -1.0, OBJECT_INVALID and the empty
                // string (effect_access.md).
                let e = self.pop_effect_or_null(m)?;
                let i = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
                let Some(e) = e else {
                    m.push(match command {
                        683 => Value::Int(-1),
                        685 => Value::Float(-1.0),
                        687 => Value::Object(OBJECT_INVALID),
                        _ => Value::String("".into()),
                    });
                    return Ok(());
                };
                m.push(match command {
                    683 => Value::Int(e.ints.get(i).copied().unwrap_or(0)),
                    685 => Value::Float(e.floats.get(i).copied().unwrap_or(0.0)),
                    687 => Value::Object(e.objects.get(i).copied().unwrap_or(OBJECT_INVALID)),
                    _ => Value::String(e.strings.get(i).cloned().unwrap_or_default().into()),
                });
            }
            684 | 686 | 688 | 690 | 655 | 761 | 762 => {
                // SetEffectInteger, Float, Object, String on the script's arguments;
                // SetEffectEngineInteger, Float, Object on the engine's, apart (effect+0x54,
                // effect_access.md). The list grows to the index; -1 empties it ([`put_at`]).
                // A null effect: the index and value popped, nothing written, the null pushed back.
                let e = self.pop_effect_or_null(m)?;
                let i = m.pop_int()?;
                let value = m.pop()?;
                let Some(mut e) = e else {
                    m.push(null_effect());
                    return Ok(());
                };
                let g = &mut e.engine;
                match (command, value) {
                    (684, Value::Int(v)) => put_at(&mut e.ints, i, 0, v),
                    (686, Value::Float(v)) => put_at(&mut e.floats, i, 0.0, v),
                    (688, Value::Object(v)) => put_at(&mut e.objects, i, OBJECT_INVALID, v),
                    (690, Value::String(v)) => put_at(&mut e.strings, i, String::new(), v.to_string()),
                    (655, Value::Int(v)) => put_at(&mut g.ints, i, 0, v),
                    (761, Value::Float(v)) => put_at(&mut g.floats, i, 0.0, v),
                    (762, Value::Object(v)) => put_at(&mut g.objects, i, OBJECT_INVALID, v),
                    (_, v) => return Err(format!("SetEffect ({command}) given {v:?}")),
                }
                let v = self.keep_effect(e);
                m.push(v);
            }
            727 => {
                // SetEffectEngineVector: the engine's vector list (effect_access.md).
                let e = self.pop_effect_or_null(m)?;
                let i = m.pop_int()?;
                let v = m.pop_vector()?;
                let Some(mut e) = e else {
                    m.push(null_effect());
                    return Ok(());
                };
                put_at(&mut e.engine.vectors, i, [0.0; 3], v);
                let v = self.keep_effect(e);
                m.push(v);
            }
            597 => {
                let duration_type = m.pop_int()?;
                let e = self.pop_effect_or_null(m)?;
                let target = m.pop_object()?;
                let duration = m.pop_float()?;
                let creator = m.pop_object()?;
                let ability = m.pop_int()?;
                // A null effect: nothing applied (effect_access.md).
                let Some(mut e) = e else { return Ok(()) };
                // A death effect on a creature immortal or in a deathblow (IsImmortal's answer)
                // makes it mortal before Prepare (0x0065CA20: slot +0x168, then +0x16C(0); DAOLib
                // dev/COMBAT.md and script_commands/objects.md), so it dies. That slot's write to
                // the stats' property table (index 7 of +0x7C4's, 0.0) is not understood and not
                // made.
                if e.kind == TYPE_DEATH
                    && self.world.get(target).is_some_and(|o| o.kind == ObjectType::Creature)
                    && crate::creature::is_immortal(self.world, target) != 0
                {
                    crate::creature::set_immortal(self.world, target, 0);
                }
                let creator = creator_of(self.world, creator);
                prepare(&mut e, duration_type, duration, creator, ability);
                self.apply_effect(target, e);
            }
            596 => {
                // Engine_ApplyEffectAtLocation (0x0065C830, effect_access.md): on the location's
                // area, the effect prepared, its vector 0 the position and 1 the orientation. The
                // creator none makes the area the creator; any other must be the area or an object
                // in it, else the effect is dropped. What a native type does there (an area of
                // effect, a visual effect) is not played yet: it is kept on the area.
                let duration_type = m.pop_int()?;
                let e = self.pop_effect_or_null(m)?;
                let l = self.pop_location(m)?;
                let duration = m.pop_float()?;
                let creator = m.pop_object()?;
                let ability = m.pop_int()?;
                // A null effect copy: nothing (effect_access.md).
                let Some(mut e) = e else { return Ok(()) };
                if self.world.get(l.area).is_none_or(|a| a.kind != ObjectType::Area) {
                    return Ok(());
                }
                let creator = if creator == OBJECT_INVALID { l.area } else { creator };
                let in_area = creator == l.area
                    || self
                        .world
                        .get(creator)
                        .is_some_and(|o| o.kind != ObjectType::Module && o.area == l.area);
                if !in_area {
                    return Ok(());
                }
                let creator = creator_of(self.world, creator);
                prepare(&mut e, duration_type, duration, creator, ability);
                e.vectors = vec![l.position, [l.facing, 0.0, 0.0]];
                self.hold_effect(l.area, e);
            }
            598 => {
                // RemoveEffect (ScriptCommand::REMOVEEFFECT 0x00674590): a null effect does nothing, and one whose own
                // duration type (+0x28) is 5 or 6, innate or death, is never removed (both skip to the free); else
                // what matches its id (+0x20) goes, through the holder's 0x007A0C90 with its flag 0 (pushed at
                // 0x00674635), which adds the matchers "duration type != 6, 5, 4" (0x00695400 negated,
                // 0x007A0CA2-0x007A0D0C) on the holder's own effects, and skips an already invalid one (0x007A0A90):
                // `removable`. So an equipped item's effect (4) stays, as when effect_death_h's
                // Effects_RemoveAllEffects (core_h) walks GetEffects and removes each at death (#305).
                let target = m.pop_object()?;
                if let Some(e) = self.pop_effect_or_null(m)?
                    && e.duration_type != DURATION_INNATE
                    && e.duration_type != DURATION_DEATH
                {
                    let id = e.id;
                    self.remove_effects_where(target, |held| held.id == id);
                }
            }
            593 => {
                // RemoveEffectsByParameters (0x00673940, effect_access.md): by type unless 0, by
                // ability where above 0, by creator unless none; on any holder, an area too.
                let target = m.pop_object()?;
                let kind = m.pop_int()?;
                let ability = m.pop_int()?;
                let creator = m.pop_object()?;
                self.remove_effects_where(target, |e| {
                    (kind == 0 || e.kind == kind)
                        && (ability <= 0 || e.ability == ability)
                        && (creator == OBJECT_INVALID || e.creator == creator)
                });
            }
            594 => {
                // RemoveAllEffects (0x00673AB0, effect_access.md): bIgnoreInjuries leaves the
                // injuries (abilities 500001 to 500099); bDeath takes only the types whose
                // effects.gda (136) IgnoreDeath is 0 (all, with no tables at hand).
                let target = m.pop_object()?;
                let ignore_injuries = m.pop_int()? != 0;
                let death = m.pop_int()? != 0;
                let data = self.data;
                let ignores_death =
                    |kind: i32| data.and_then(|d| d.m2da_int(136, "IgnoreDeath", kind, "")).unwrap_or(0) != 0;
                self.remove_effects_where(target, |e| {
                    !(ignore_injuries && (500_001..=500_099).contains(&e.ability)) && !(death && ignores_death(e.kind))
                });
            }
            139 => {
                // RemoveEffectsByCreator (0x00674690, effect_access.md): the creator's effects, of
                // the ability unless 0 (a negative one is a filter too), on the objects of the
                // creator's area alone: not the area's own, nor any elsewhere. A creator in no area
                // makes the exe read through a null list (a crash); here nothing is done.
                let creator = m.pop_object()?;
                let ability = m.pop_int()?;
                let Some(area) = self
                    .world
                    .get(creator)
                    .filter(|o| !matches!(o.kind, ObjectType::Area | ObjectType::Module))
                    .map(|o| o.area)
                    .filter(|&a| self.world.get(a).is_some_and(|a| a.kind == ObjectType::Area))
                else {
                    return Ok(());
                };
                let here: Vec<u32> = self
                    .world
                    .ids()
                    .into_iter()
                    .filter(|&id| {
                        self.world
                            .get(id)
                            .is_some_and(|o| o.area == area && o.kind != ObjectType::Area)
                    })
                    .collect();
                for id in here {
                    self.remove_effects_where(id, |e| e.creator == creator && (ability == 0 || e.ability == ability));
                }
            }
            712 => {
                let object = m.pop_object()?;
                let kind = m.pop_int()?;
                let ability = m.pop_int()?;
                let creator = m.pop_object()?;
                let duration_type = m.pop_int()?;
                let id = m.pop_int()?;
                let found: Vec<EffectData> = self
                    .effects_on(object, kind, ability, creator)
                    .into_iter()
                    .filter(|e| duration_type == 0 || e.duration_type == duration_type)
                    .filter(|e| id < 0 || e.id == id)
                    .collect();
                let handles = found.into_iter().map(|e| self.keep_effect(e)).collect();
                m.push(Value::Array(0x53, handles));
            }
            177 => {
                // GetHasEffects (0x00673D70, effect_access.md): valid effects alone; type 0 any;
                // ability -1 or 0 any (so an effect of ability 0 cannot be asked for alone).
                let object = m.pop_object()?;
                let kind = m.pop_int()?;
                let ability = m.pop_int()?;
                let any = self.world.get(object).is_some_and(|o| {
                    o.effects.iter().any(|e| {
                        !e.invalid
                            && (kind == 0 || e.kind == kind)
                            && (matches!(ability, -1 | 0) || e.ability == ability)
                    })
                });
                m.push(Value::Int(any.into()));
            }
            713 => {
                let creator = m.pop_object()?;
                let ability = m.pop_int()?;
                let kind = m.pop_int()?;
                let mut found = Vec::new();
                for id in self.world.ids() {
                    found.extend(self.effects_on(id, kind, ability, creator));
                }
                let handles = found.into_iter().map(|e| self.keep_effect(e)).collect();
                m.push(Value::Array(0x53, handles));
            }
            326 => {
                // HasDeathEffect (0x00668A20, case 0x00668B85; DAOLib
                // dev/script_commands/stats.md): a creature holding a death effect (duration type
                // 6) still valid; dead by health alone, or anything not a creature, FALSE.
                // bCheckForDeathEvent's further test (an entry of the effect's second data array,
                // which nothing read sets) is not made.
                let object = m.pop_object()?;
                m.pop_int()?;
                let dying = self.world.get(object).is_some_and(|o| {
                    o.kind == ObjectType::Creature
                        && o.effects
                            .iter()
                            .any(|e| e.duration_type == DURATION_DEATH && !e.invalid)
                });
                m.push(Value::Int(dying.into()));
            }
            192 => {
                // GetEffectsFlags (0x00668A20, effect_access.md): the flags of its valid effects
                // together with a creature's base flags (0x006A9000, apr_base's DefaultEffectFlags, 0x00748434); 0 for an
                // area or the module.
                let object = m.pop_object()?;
                m.push(Value::Int(effects_flags(self.world, self.data, object)));
            }
            635 => {
                // ApplyEffectVisualEffect (0x0065D300, effect_access.md): a visual effect (type
                // 4) made and put on any object (not an area or the module): the row in int 0,
                // the duration type as its low byte, no Prepare. Its native start: the row also in
                // engine int 2, the holder in object 0 (GetVisualEffectLocation reads it); an
                // innate one (5) on a creature with its death effect is refused. Not drawn yet.
                let creator = m.pop_object()?;
                let target = m.pop_object()?;
                let vfx = m.pop_int()?;
                let duration_type = i32::from(m.pop_int()? as u8);
                let duration = m.pop_float()?;
                let ability = m.pop_int()?;
                let Some(o) = self
                    .world
                    .get(target)
                    .filter(|o| !matches!(o.kind, ObjectType::Area | ObjectType::Module))
                else {
                    return Ok(());
                };
                let dying = self.world.is_dead(target) || o.effects.iter().any(|e| e.duration_type == DURATION_DEATH);
                if duration_type == DURATION_INNATE && o.kind == ObjectType::Creature && dying {
                    return Ok(());
                }
                let mut e = self.new_effect(TYPE_VISUAL_EFFECT, creator_of(self.world, creator));
                e.duration_type = duration_type;
                e.duration = duration;
                e.ability = ability;
                e.ints = vec![vfx];
                self.hold_effect(target, e);
            }
            90 => {
                let object = m.pop_object()?;
                let name = m.pop_string()?;
                let e = self
                    .world
                    .get(object)
                    .and_then(|o| o.locals.effects.get(&*name))
                    .cloned()
                    .unwrap_or_default();
                let v = self.keep_effect(e);
                m.push(v);
            }
            91 => {
                let object = m.pop_object()?;
                let name = m.pop_string()?.to_string();
                let e = self.pop_effect(m)?;
                if let Some(o) = self.world.get_mut(object) {
                    o.locals.effects.insert(name, e);
                }
            }
            681 => {
                // GetCurrentEffect: the running APPLY_EFFECT or REMOVE_EFFECT event's effect 0;
                // with no event, or in any other, the null effect (the `edi = 0` default pushed through structure 3;
                // effect_access.md), which GetEffectType reads as -1 and IsEffectValid as 0.
                let v = match self.current_effect().cloned() {
                    Some(e) => self.keep_effect(e),
                    None => null_effect(),
                };
                m.push(v);
            }
            682 => {
                // SetIsCurrentEffectValid: in an APPLY_EFFECT or REMOVE_EFFECT event alone, read
                // by the code that raised it once the event is done (`Running`). The exe writes
                // the effect's own invalid word, so GetCurrentEffect's copy reads it after.
                let valid = m.pop_int()? != 0;
                let running = self.current_effect().is_some();
                if let (true, Some(v)) = (running, self.world.effect_events.valid.as_mut()) {
                    *v = valid;
                    if let Some(e) = self.event.as_mut().and_then(|e| e.effects.first_mut()) {
                        e.invalid = !valid;
                    }
                }
            }
            833 => {
                // EffectDamage: the amount in float 0, the damage type, flags and impact effect in
                // ints 0 to 2 (effect_damage_h reads them so; the exe sets them so).
                let amount = m.pop_float()?;
                let ints = vec![m.pop_int()?, m.pop_int()?, m.pop_int()?];
                let e = EffectData {
                    ints,
                    floats: vec![amount],
                    ..self.new_effect(TYPE_DAMAGE, m.caller)
                };
                let v = self.keep_effect(e);
                m.push(v);
            }
            834 => {
                // EffectImpact (0x00662A00, effect_access.md): the damage in float 0, the weapon
                // (unchecked) in object 0, the impact effect, ability and damage type in ints 0 to
                // 2 (combat_h reads them so); its creator OBJECT_SELF where that is an object.
                let damage = m.pop_float()?;
                let weapon = m.pop_object()?;
                let ints = vec![m.pop_int()?, m.pop_int()?, m.pop_int()?];
                let creator = self.self_creator(m);
                let e = EffectData {
                    ints,
                    floats: vec![damage],
                    objects: vec![weapon],
                    ..self.new_effect(TYPE_IMPACT, creator)
                };
                let v = self.keep_effect(e);
                m.push(v);
            }
            835 | 847 => {
                // EffectModifyProperty, and its hostile twin (EFFECT_TYPE_DECREASE_PROPERTY):
                // property i in int i, its change in float i; the second and third pairs only
                // while their property is above 0 (0x00662BB0, effect_access.md); its creator
                // OBJECT_SELF where that is an object.
                let kind = if command == 847 {
                    TYPE_DECREASE_PROPERTY
                } else {
                    TYPE_MODIFY_PROPERTY
                };
                let creator = self.self_creator(m);
                let mut e = self.new_effect(kind, creator);
                let mut taking = true;
                for slot in 0..3 {
                    let property = m.pop_int()?;
                    let change = m.pop_float()?;
                    taking &= slot == 0 || property > 0;
                    if taking {
                        e.ints.push(property);
                        e.floats.push(change);
                    }
                }
                let v = self.keep_effect(e);
                m.push(v);
            }
            634 => {
                // EffectAreaOfEffect (effect_access.md): its id in int 0, its script in string 0 with the
                // first ".ncs" REMOVED (0x00662765 calls the replace 0x004C2FC0 on the script with the pattern
                // 0x00B00A38 ".ncs" first, its length taken for the cut, and 0x00ADEF14, "", second), its visual
                // effect in engine int 2 (EFFECT_INTEGER_VFX, the +0x54 arrays) where one is given. Its apply makes the
                // area (aoe.rs).
                let id = m.pop_int()?;
                let script = m.pop_string()?;
                let vfx = m.pop_int()?;
                let mut e = EffectData {
                    ints: vec![id],
                    strings: vec![script.replacen(".ncs", "", 1)],
                    ..self.new_effect(TYPE_AOE, m.caller)
                };
                if vfx > 0 {
                    put(&mut e.engine.ints, 2, 0, vfx);
                }
                let v = self.keep_effect(e);
                m.push(v);
            }
            854 | 855 => {
                // On OBJECT_SELF, the creature whose effect script runs, not the effect's target;
                // any other effect, or an OBJECT_SELF not a creature, is ignored (0x0066B3C0,
                // effect_access.md). Validity is not checked; twice applied is twice added.
                let e = self.pop_effect(m)?;
                let creature = self.world.get(m.caller).is_some_and(|o| o.kind == ObjectType::Creature);
                if creature && (e.kind == TYPE_MODIFY_PROPERTY || e.kind == TYPE_DECREASE_PROPERTY) {
                    let sign = if command == 855 { -1.0 } else { 1.0 };
                    self.modify_properties(m.caller, &e, sign);
                }
            }
            148 => {
                // Engine_ApplyEffectOnParty (0x00672200, effect_access.md): prepared once, then a
                // copy (one id for all) to each member of the active party, the creator left out
                // if asked; the pool outside the party gets none. No dead or area test.
                let duration_type = m.pop_int()?;
                let mut e = self.pop_effect(m)?;
                let duration = m.pop_float()?;
                let creator = m.pop_object()?;
                let ability = m.pop_int()?;
                let exclude_creator = m.pop_int()? != 0;
                prepare(&mut e, duration_type, duration, creator, ability);
                for member in crate::party::members(self.world) {
                    if self.world.get(member).is_some() && !(exclude_creator && member == creator) {
                        self.apply_effect(member, e.clone());
                    }
                }
            }
            359 => {
                // SignalDamage: combat is not played yet.
                m.pop()?;
                m.pop()?;
            }
            371 => {
                // SetProjectileImpactEvent (0x00661E50, DAOLib dev/script_commands/objects.md): a
                // copy of the event kept on the projectile for its impact (land_projectiles), a
                // second call's in the first's place; nothing for anything not a projectile.
                let o = m.pop_object()?;
                let e = self.pop_event(m)?;
                if let Some(p) = self.world.get_mut(o).and_then(|o| o.projectile.as_mut()) {
                    p.impact = Some(e);
                }
            }
            370 => {
                // FireHomingProjectile (0x00661C70's case 0x172): no wide angle, the target point
                // (0, 0, 0) and the target object as given, not checked.
                let kind = m.pop_int()?;
                let source = m.pop_vector()?;
                let target = m.pop_object()?;
                let crust = m.pop_int()?;
                let event_target = m.pop_object()?;
                let id = self.fire_projectile(kind, source, [0.0; 3], target, crust, false, event_target);
                m.push(Value::Object(id));
            }
            193 => {
                // FireProjectile (0x00661C70's case 0xC1): the target object none.
                let kind = m.pop_int()?;
                let source = m.pop_vector()?;
                let point = m.pop_vector()?;
                let crust = m.pop_int()?;
                let wide_angle = m.pop_int()? != 0;
                let event_target = m.pop_object()?;
                let id = self.fire_projectile(kind, source, point, OBJECT_INVALID, crust, wide_angle, event_target);
                m.push(Value::Object(id));
            }
            845 => {
                // SetIndividualImpactAOEEvent (0x0065C580, DAOLib dev/script_commands/aoe.md):
                // EVENT_TYPE_SPELLSCRIPT_INDIVIDUAL_IMPACT (1066), creator OBJECT_SELF, int 0 the
                // ability, objects 0 and 1 the caster and target and 2 the location's area,
                // floats 0 to 2 its position, string 0 the running script's name; queued to
                // OBJECT_SELF nBaseDelay + Random(150) milliseconds on, to run that script (the
                // calling spell script, which reads the event back), not the object's own. Nothing
                // is checked. An OBJECT_SELF not there: the exe's event goes nowhere; none queued.
                // The due time is the world timer plus the delay (AddEventDeltaTime 0x0064ACE0 -> EC::WorldTimer::AddTime
                // 0x00A35B90): the delay compared SIGNED with a day's milliseconds (none queued at a day or more), added to
                // the time of day, a day carried when the sum is not below a day UNSIGNED, its milliseconds then the sum less
                // a day. So a negative delay whose sum stays at or above 0 is due already and goes on the next pass
                // (AddEventLater, the delay being non-zero). One that takes the time of day below 0 takes the carry and keeps
                // negative milliseconds: the compare 0x00A35BE0 answers -2 for it, so AddEventLater, which walks the queue
                // from its end for an entry it answers -1 to, puts it last, and every event queued after goes before it;
                // EventPending (0x0064A850) delivers it only once it is first, every other event delivered. With events
                // always waiting in play that is never [I]: none queued here.
                // Here the delivery is a DelayEvent's with a script, so the object's switched-off types and its listeners
                // count, which the exe's AI event 0x1D does not consult [I: not modelled, see #169]: neither the queue
                // (0x0064ACE0, 0x00A35B90) nor ProcessEvent (0x0064A8C0: the object by id, then its handler, slot 0xC8)
                // tests the type, and the handler (0x00698A50 case 0x1D) stores the event and runs the script.
                let caster = m.pop_object()?;
                let target = m.pop_object()?;
                let ability = m.pop_int()?;
                let l = self.pop_location(m)?;
                let delay = m.pop_int()?;
                let me = m.caller;
                let delay = delay.wrapping_add(self.random(150));
                let (_, time_of_day) = self.world.world_timer();
                let due = i64::from(delay) < crate::world::DAY_MS && i64::from(time_of_day) + i64::from(delay) >= 0;
                if self.world.get(me).is_some() && due {
                    let mut e = EventData::new(1066);
                    (e.creator, e.target) = (me, me);
                    e.ints = vec![ability];
                    e.objects = vec![caster, target, l.area];
                    e.floats = l.position.to_vec();
                    e.strings = vec![m.script.clone()];
                    let at = self.world.now + f64::from(delay.max(0)) / 1000.0;
                    self.world.queue_delayed(crate::events::Queued {
                        at,
                        event: e,
                        script: Some(m.script.clone()),
                    });
                }
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }

    /// A projectile a script fires (FireProjectile, FireHomingProjectile: the shared handler
    /// 0x00661C70, DAOLib dev/script_commands/objects.md): none for nType 0 (OBJECT_INVALID);
    /// else a `CProjectile` with the fields the handler writes, its owner none (-1, never set),
    /// pushed by its id. Its flight is prj_base's row nType (ability.rs's `Flight`): it lands
    /// when it has flown from its source to the target point, or to the homing target where it
    /// stands now (the exe homes: the destination is re-read each update, COMBAT.md:149-158, 0x007E7120;
    /// the port flies straight, the target's later moves not followed: the arrow sweep's and the visuals' to
    /// bring in, not this port step's; the wide angle's arc is [I], objects.md:163). With no tables at hand it lands
    /// at once. It is put in no area (objects.md, "A projectile is put in no area", read 2026-10-29 by lib-agent-2): the
    /// handler discards the area it looks up and the projectile manager's add (0x00679EA0) takes none; its flight's wall
    /// sweep (0x007E8C10) meets the current area's scene, the host's to draw and sweep.
    #[allow(clippy::too_many_arguments)]
    fn fire_projectile(
        &mut self,
        kind: i32,
        source: [f32; 3],
        point: [f32; 3],
        target: u32,
        crust: i32,
        wide_angle: bool,
        event_target: u32,
    ) -> u32 {
        if kind == 0 {
            return OBJECT_INVALID;
        }
        let aim = self.world.get(target).map_or(point, |o| o.position);
        let distance = (0..3).map(|i| (aim[i] - source[i]).powi(2)).sum::<f32>().sqrt();
        let seconds = self
            .data
            .and_then(|d| crate::ability::Flight::read(d, kind))
            .map_or(0.0, |f| f.seconds_to(distance));
        let lands_at = self.world.now + f64::from(seconds);
        let id = self.world.add(ObjectType::Projectile, "", "", OBJECT_INVALID, source);
        if let Some(o) = self.world.get_mut(id) {
            o.projectile = Some(Projectile {
                kind,
                point,
                target,
                crust,
                wide_angle,
                event_target,
                impact: None,
                lands_at,
            });
        }
        id
    }
}

/// A projectile a script fired, as the `CProjectile` (0x007E8410) keeps what the script handler
/// writes (DAOLib dev/script_commands/objects.md): its prj_base row (+0x4A4), the target point
/// (+0x4E0) and object (+0x4C0, none for FireProjectile), the crust effect (+0x4AC, the effect the start 0x007E7062
/// makes and keeps at +0x480), the wide angle (+0x4B9), the event target (+0x4C4), the custom impact event (+0x4F4,
/// SetProjectileImpactEvent's), and when its flight ends. Its source position (+0x4D0) is the object's position. The
/// caster's crust hook (+0x4B4, read only by the hold-node function 0x007E6DA0) keeps the constructor's 2 and is not
/// kept here: a script projectile has no caster (owner +0x4BC -1), so no hold node, and its model sits at its source
/// (objects.md, "The crust is two fields", read 2026-10-29 by lib-agent-2).
#[derive(Clone, Debug, PartialEq)]
pub struct Projectile {
    pub kind: i32,
    pub point: [f32; 3],
    pub target: u32,
    pub crust: i32,
    pub wide_angle: bool,
    pub event_target: u32,
    pub impact: Option<EventData>,
    pub lands_at: f64,
}

/// The projectiles whose flight has ended land (the impact, 0x007E89F0, objects.md): each at
/// the homing target where that is still there, else at its target point, then is destroyed
/// at once; the exe keeps it `ImpactTimeout` seconds (0 on every spell row read) and plays its cessation
/// (EFFECTS.md:482-528): left for the visuals, not this port step. The event goes to the event
/// target, looked up with `GetObjectById`; with none (OBJECT_INVALID, the default, or an area,
/// the module or the party) nothing is sent, since a script projectile has no owner to fall back
/// on. A custom event of a type not 0 is sent in place of the default, its creator the
/// projectile, nothing added to it. The default is EVENT_TYPE_ATTACK_IMPACT (29, 0x007E87C0):
/// creator the projectile, object 0 the event target, ints 0 to 2 the attack record's result and
/// damage effect and the projectile's +0x4B0, location 0 where it is and location 1 an
/// orientation. A script projectile hits nothing and has no attack record, so object 0 stands
/// alone and the ints are [0, -1, 0] (the record's born values, 0x00697254; [I] that FireProjectile's handler
/// leaves the record alone), int 2 being 0 for it, not nType; location 1's orientation
/// (0x007E6D80) is not read: none. A result of 0 (COMBAT_RESULT_INVALID) sends it to no one else.
/// Both are queued due now, as `AIMaster::AddEventDeltaTime(0, 0, ...)` queues them.
pub(crate) fn land_projectiles(world: &mut World) {
    let now = world.now;
    let mut due: Vec<u32> = world
        .ids()
        .into_iter()
        .filter(|&id| {
            world
                .get(id)
                .and_then(|o| o.projectile.as_ref())
                .is_some_and(|p| p.lands_at <= now)
        })
        .collect();
    due.sort_unstable();
    for id in due {
        let Some(o) = world.get(id) else { continue };
        let (area, Some(p)) = (o.area, o.projectile.clone()) else {
            continue;
        };
        let at = world.get(p.target).map_or(p.point, |t| t.position);
        if world.object(p.event_target).is_some() {
            let event = match p.impact.filter(|e| e.kind != 0) {
                Some(mut e) => {
                    e.creator = id;
                    e
                }
                None => {
                    let mut e = EventData::new(ATTACK_IMPACT);
                    e.creator = id;
                    e.target = p.event_target;
                    e.objects = vec![p.event_target];
                    // A script projectile writes none of the attack record, which is born {0, -1, -1}
                    // (0x00697254-0x00697264): int 0 its [0], int 1 its [8] (-1), int 2 the
                    // projectile's +0x4B0, 0 (0x007E8838-0x007E886C). [I] that 0x00661C70 touches none.
                    e.ints = vec![0, -1, 0];
                    e.locations = vec![
                        crate::commands::Location {
                            area,
                            position: at,
                            facing: 0.0,
                            orientation: None,
                        },
                        crate::commands::Location {
                            area,
                            ..Default::default()
                        },
                    ];
                    e
                }
            };
            world.queue_to(
                p.event_target,
                crate::events::Queued {
                    at: now,
                    event,
                    script: None,
                },
            );
        }
        world.destroy(id);
    }
}

/// script.ldf's `EVENT_TYPE_ATTACK_IMPACT`.
const ATTACK_IMPACT: i32 = 29;

pub(crate) fn arity(command: u16) -> Option<u8> {
    Some(match command {
        19 | 595 | 604 | 612 | 608 | 620 | 605 | 607 | 614 | 682 => 1,
        613 | 621 | 609 | 611 | 683 | 685 | 687 | 689 | 598 | 139 | 90 => 2,
        192 => 1, // GetEffectsFlags
        684 | 686 | 688 | 690 | 655 | 761 | 762 | 727 | 177 | 713 | 91 | 594 => 3,
        593 => 4,
        597 | 596 | 635 | 712 => 6,
        326 => 2,
        681 => 0,
        833 => 4,       // EffectDamage
        634 => 3,       // EffectAreaOfEffect
        835 | 847 => 6, // EffectModifyProperty, EffectModifyPropertyHostile
        834 => 5,       // EffectImpact
        854 | 855 => 1, // ApplyEffectModifyProperty, RemoveEffectModifyProperty
        148 => 6,       // Engine_ApplyEffectOnParty
        359 | 371 => 2, // SignalDamage, SetProjectileImpactEvent
        370 => 5,       // FireHomingProjectile
        193 => 6,       // FireProjectile
        845 => 5,       // SetIndividualImpactAOEEvent
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::machine::{Op, Script};
    use crate::world::{ObjectType, World};

    /// Runs a script for a caller and returns what it left on the stack.
    fn run(world: &mut World, caller: u32, ops: Vec<Op>) -> Vec<Value> {
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        machine.run(&script, &mut Functions::new(world)).unwrap();
        machine.stack().to_vec()
    }

    fn effect(world: &World, v: &Value) -> EffectData {
        match v {
            Value::Engine(Engine { kind: EFFECT, id }) => match world.engine(*id) {
                Some(EngineData::Effect(e)) => e.clone(),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    /// The row an effect shows (0x0079FC10): engine int 2, valid and above 0, of a visual effect, a scripted type, or
    /// type 5 or 8; none of another native type's.
    #[test]
    fn an_effects_visual_is_its_engine_int_2() {
        const TYPE_DOT: i32 = 1017;
        const TYPE_CONECASTING: i32 = 1030;
        let with = |kind: i32, row: i32| EffectData {
            kind,
            engine: EngineArguments {
                ints: vec![0, 0, row],
                ..Default::default()
            },
            ..Default::default()
        };
        // _EffectDOT's fire crust, EffectConeCasting's cone, a visual effect's row.
        assert_eq!(with(TYPE_DOT, 10).visual_row(), Some(10));
        assert_eq!(with(TYPE_CONECASTING, 90139).visual_row(), Some(90139));
        assert_eq!(with(TYPE_VISUAL_EFFECT, 3006).visual_row(), Some(3006));
        // Below the detail level's cut (no SetEffectEngineInteger), invalid, or a native type's: none.
        assert_eq!(with(TYPE_DOT, 0).visual_row(), None);
        assert_eq!(
            EffectData {
                kind: TYPE_DOT,
                ..Default::default()
            }
            .visual_row(),
            None
        );
        assert_eq!(
            EffectData {
                invalid: true,
                ..with(TYPE_DOT, 10)
            }
            .visual_row(),
            None
        );
        assert_eq!(with(2, 10).visual_row(), None);
        // A death's (type 7: its handler raises APPLY_EFFECT, 0x007A1371) with an engine int 2 shows it.
        assert_eq!(with(TYPE_DEATH, 10).visual_row(), Some(10));
        // A movement rate's (type 9: spell_cone's SLOW_VFX) never reaches 0x0079FC10.
        assert_eq!(with(9, 90163).visual_row(), None);
        // Paralysis' handler (type 8) and type 5's draw theirs too.
        assert_eq!(with(8, 90162).visual_row(), Some(90162));
        assert_eq!(with(5, 10).visual_row(), Some(10));
    }

    /// GetGraphicsDetailLevel (851) answers the host's option, 3 until it sets one; _EffectDOT gives its crust above 0.
    #[test]
    fn the_graphics_detail_level_is_the_options() {
        let mut world = World::default();
        let me = world.module();
        assert_eq!(
            run(&mut world, me, vec![Op::Action { command: 851, args: 0 }, Op::Retn]),
            [Value::Int(3)]
        );
        world.interface.graphics_detail_level = 0;
        assert_eq!(
            run(&mut world, me, vec![Op::Action { command: 851, args: 0 }, Op::Retn]),
            [Value::Int(0)]
        );
    }

    #[test]
    fn visual_effects_kept_handed_over_and_taken_at_death() {
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", world.module(), [0.0; 3]);
        // creature_core's ApplyEffectVisualEffect(self, self, 3006, EFFECT_DURATION_TYPE_INNATE,
        // 0.0), then an impact's ApplyEffectVisualEffect(self, self, 1514, INSTANT, 0.0, 200254).
        let call = |vfx: i32, duration_type: i32, ability: i32| {
            vec![
                Op::Const(Value::Int(ability)),
                Op::Const(Value::Float(0.0)),
                Op::Const(Value::Int(duration_type)),
                Op::Const(Value::Int(vfx)),
                Op::Const(Value::Object(c)),
                Op::Const(Value::Object(c)),
                Op::Action { command: 635, args: 6 },
            ]
        };
        let mut ops = call(3006, DURATION_INNATE, 0);
        ops.extend(call(1514, DURATION_INSTANT, 200_254));
        ops.push(Op::Retn);
        run(&mut world, c, ops);
        let kept: Vec<_> = world
            .get(c)
            .unwrap()
            .effects
            .iter()
            .map(|e| (e.kind, e.ints.clone()))
            .collect();
        assert_eq!(kept, [(TYPE_VISUAL_EFFECT, vec![3006])]);
        assert_eq!(world.instant_visuals.len(), 1);
        assert_eq!(world.instant_visuals[0].1.ints, [1514]);
        assert_eq!(world.instant_visuals[0].1.ability, 200_254);

        // Death takes the crust, and it is not put back on the corpse.
        Functions::new(&mut world).apply_death_natively(c, c);
        assert!(world.get(c).unwrap().effects.is_empty());
        let mut again = call(3006, DURATION_INNATE, 0);
        again.push(Op::Retn);
        run(&mut world, c, again);
        assert!(world.get(c).unwrap().effects.is_empty());
    }

    #[test]
    fn engine_constructors_fill_the_scripts_fields() {
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", world.module(), [0.0; 3]);
        let weapon = world.add(ObjectType::Item, "w", "w", world.module(), [0.0; 3]);
        // EffectDamage(12.5, 3, 4, 5); EffectImpact(7.0, weapon, 8, 9, 2);
        // EffectAreaOfEffect(11, R"aoe_test", 0); EffectModifyPropertyHostile(5, 1.0, 0, 2.0, 6, 3.0).
        let stack = run(
            &mut world,
            c,
            vec![
                Op::Const(Value::Int(5)),
                Op::Const(Value::Int(4)),
                Op::Const(Value::Int(3)),
                Op::Const(Value::Float(12.5)),
                Op::Action { command: 833, args: 4 },
                Op::Const(Value::Int(2)),
                Op::Const(Value::Int(9)),
                Op::Const(Value::Int(8)),
                Op::Const(Value::Object(weapon)),
                Op::Const(Value::Float(7.0)),
                Op::Action { command: 834, args: 5 },
                Op::Const(Value::Int(0)),
                Op::Const(Value::Resource(Arc::from("aoe_test"))),
                Op::Const(Value::Int(11)),
                Op::Action { command: 634, args: 3 },
                Op::Const(Value::Float(3.0)),
                Op::Const(Value::Int(6)),
                Op::Const(Value::Float(2.0)),
                Op::Const(Value::Int(0)),
                Op::Const(Value::Float(1.0)),
                Op::Const(Value::Int(5)),
                Op::Action { command: 847, args: 6 },
                Op::Retn,
            ],
        );
        let damage = effect(&world, &stack[0]);
        assert_eq!((damage.kind, damage.creator), (TYPE_DAMAGE, c));
        assert_eq!(
            (damage.floats.as_slice(), damage.ints.as_slice()),
            (&[12.5][..], &[3, 4, 5][..])
        );
        let impact = effect(&world, &stack[1]);
        assert_eq!(impact.kind, TYPE_IMPACT);
        assert_eq!(
            (
                impact.floats.as_slice(),
                impact.objects.as_slice(),
                impact.ints.as_slice()
            ),
            (&[7.0][..], &[weapon][..], &[8, 9, 2][..])
        );
        let aoe = effect(&world, &stack[2]);
        assert_eq!((aoe.kind, aoe.ints.as_slice()), (TYPE_AOE, &[11][..]));
        assert_eq!(aoe.strings, ["aoe_test"]);
        // The second pair's property is 0: it and the third are not taken.
        let hostile = effect(&world, &stack[3]);
        assert_eq!(hostile.kind, TYPE_DECREASE_PROPERTY);
        assert_eq!(
            (hostile.ints.as_slice(), hostile.floats.as_slice()),
            (&[5][..], &[1.0][..])
        );
    }

    #[test]
    fn modify_property_applied_and_removed() {
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", world.module(), [0.0; 3]);
        world.get_mut(c).unwrap().properties.insert((5, VALUE_BASE), 10.0);
        // e = EffectModifyProperty(5, 2.0, -1000, 1.5, 0, 0.0); ApplyEffectModifyProperty(e).
        let stack = run(
            &mut world,
            c,
            vec![
                Op::Const(Value::Float(0.0)),
                Op::Const(Value::Int(0)),
                Op::Const(Value::Float(1.5)),
                Op::Const(Value::Int(-1000)),
                Op::Const(Value::Float(2.0)),
                Op::Const(Value::Int(5)),
                Op::Action { command: 835, args: 6 },
                Op::CpTopSp { offset: -4, size: 4 },
                Op::Action { command: 854, args: 1 },
                Op::Retn,
            ],
        );
        // -1000 is above 0 for none: the constructor keeps the first pair alone, as the exe does.
        assert_eq!(effect(&world, &stack[0]).ints, [5]);
        let o = world.get(c).unwrap();
        let total = crate::combat::property(o, 5, VALUE_TOTAL);
        assert_eq!((o.properties[&(5, VALUE_MODIFIER)], total), (2.0, 12.0));
        // Applying the attributes' change by hand: every attribute's modifier moves.
        let mut all = effect(&world, &stack[0]);
        all.ints.push(ALL_ATTRIBUTES);
        all.floats.push(1.5);
        let all = Value::Engine(Engine {
            kind: EFFECT,
            id: world.keep(EngineData::Effect(all)),
        });
        run(
            &mut world,
            c,
            vec![Op::Const(all.clone()), Op::Action { command: 854, args: 1 }, Op::Retn],
        );
        let p = &world.get(c).unwrap().properties;
        assert_eq!(
            (
                p[&(5, VALUE_MODIFIER)],
                p[&(1, VALUE_MODIFIER)],
                p[&(6, VALUE_MODIFIER)]
            ),
            (5.5, 1.5, 1.5)
        );
        // And removed, both: back where they were.
        run(
            &mut world,
            c,
            vec![
                Op::Const(all),
                Op::Action { command: 855, args: 1 },
                Op::Const(stack[0].clone()),
                Op::Action { command: 855, args: 1 },
                Op::Retn,
            ],
        );
        let o = world.get(c).unwrap();
        let p = &o.properties;
        assert_eq!(
            (
                p[&(5, VALUE_MODIFIER)],
                crate::combat::property(o, 5, VALUE_TOTAL),
                p[&(1, VALUE_MODIFIER)]
            ),
            (0.0, 10.0, 0.0)
        );
    }

    #[test]
    fn applied_on_the_party() {
        let mut world = World::default();
        let hero = world.hero();
        // Engine_ApplyEffectOnParty(EFFECT_DURATION_TYPE_PERMANENT, Effect(1013), 0.0, OBJECT_SELF,
        // 0, FALSE), by a creature not in the party.
        let c = world.add(ObjectType::Creature, "c", "c", world.module(), [0.0; 3]);
        run(
            &mut world,
            c,
            vec![
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(0)),
                Op::Const(Value::Object(0)),
                Op::Const(Value::Float(0.0)),
                Op::Const(Value::Int(1013)),
                Op::Action { command: 19, args: 1 },
                Op::Const(Value::Int(3)),
                Op::Action { command: 148, args: 6 },
                Op::Retn,
            ],
        );
        let on = &world.get(hero).unwrap().effects;
        assert_eq!((on.len(), on[0].kind, on[0].creator, on[0].id), (1, 1013, c, 1));
        assert!(world.get(c).unwrap().effects.is_empty());
    }

    use crate::combat::tests::call;
    use Value::{Float as F, Int as I, Object as O};

    fn effect_on(world: &World, o: u32) -> Vec<EffectData> {
        world.get(o).unwrap().effects.clone()
    }

    #[test]
    fn every_active_member_one_id_the_creator_left_out() {
        let mut w = World::default();
        let hero = w.hero();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), [0.0; 3]);
        let pooled = w.add(ObjectType::Creature, "p", "", w.module(), [0.0; 3]);
        call(&mut w, hero, 706, &[O(a), I(1)]);
        call(&mut w, hero, 706, &[O(pooled), I(2)]);
        let e = call(&mut w, hero, 19, &[I(1013)]).remove(0);
        // Duration type 0 is made PERMANENT (Prepare); the hero, the creator, left out.
        call(&mut w, hero, 148, &[I(0), e.clone(), F(9.0), O(hero), I(7), I(1)]);
        assert!(effect_on(&w, hero).is_empty() && effect_on(&w, pooled).is_empty());
        let on = effect_on(&w, a);
        assert_eq!((on[0].duration_type, on[0].duration, on[0].ability), (3, 0.0, 7));
        // Not left out: the hero too, the same id.
        call(&mut w, hero, 148, &[I(2), e, F(9.0), O(hero), I(7), I(0)]);
        let (h, a2) = (effect_on(&w, hero), effect_on(&w, a));
        assert_eq!((h[0].id, a2[1].id, h[0].duration), (a2[0].id, h[0].id, 9.0));
    }

    #[test]
    fn ids_validity_and_the_engines_arguments() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), [0.0; 3]);
        let e = call(&mut w, c, 19, &[I(1013)]).remove(0);
        let e2 = call(&mut w, c, 19, &[I(1013)]).remove(0);
        let none = call(&mut w, c, 19, &[I(0)]).remove(0);
        assert_eq!(call(&mut w, c, 614, std::slice::from_ref(&e)), [I(1)]);
        assert_eq!(call(&mut w, c, 614, &[e2]), [I(2)]);
        assert_eq!(call(&mut w, c, 614, std::slice::from_ref(&none)), [I(0)]);
        assert_eq!(call(&mut w, c, 595, &[none]), [I(0)]);
        assert_eq!(call(&mut w, c, 595, std::slice::from_ref(&e)), [I(1)]);
        // The engine's int 2 apart from the script's; a copy keeps the id.
        let e = call(&mut w, c, 684, &[e, I(2), I(5)]).remove(0);
        let e = call(&mut w, c, 655, &[e, I(2), I(9)]).remove(0);
        let d = effect(&w, &e);
        assert_eq!(
            (d.id, d.ints.as_slice(), d.engine.ints.as_slice()),
            (1, &[0, 0, 5][..], &[0, 0, 9][..])
        );
        assert_eq!(call(&mut w, c, 683, &[e.clone(), I(2)]), [I(5)]);
        // Index -1 empties the list, the write lost; -2 changes nothing.
        let e = call(&mut w, c, 684, &[e, I(-2), I(1)]).remove(0);
        assert_eq!(effect(&w, &e).ints, [0, 0, 5]);
        let e = call(&mut w, c, 684, &[e, I(-1), I(1)]).remove(0);
        assert!(effect(&w, &e).ints.is_empty());
        // A vector is three floats on the stack, one argument.
        let mut ops = [F(1.0), F(2.0), F(3.0), I(1), e].map(Op::Const).to_vec();
        ops.extend([Op::Action { command: 727, args: 3 }, Op::Retn]);
        let e = run(&mut w, c, ops).remove(0);
        assert_eq!(effect(&w, &e).engine.vectors, [[0.0; 3], [1.0, 2.0, 3.0]]);
        // Marked invalid (as a removal marks it): not valid, not seen by GetHasEffects nor
        // GetEffectsFlags.
        let mut d = effect(&w, &e);
        d.invalid = true;
        d.flags = 4;
        d.ability = 3;
        let id = w.keep(EngineData::Effect(d.clone()));
        let invalid = Value::Engine(Engine { kind: EFFECT, id });
        assert_eq!(call(&mut w, c, 595, &[invalid]), [I(0)]);
        w.get_mut(c).unwrap().effects.push(d.clone());
        assert_eq!(call(&mut w, c, 177, &[O(c), I(0), I(-1)]), [I(0)]);
        assert_eq!(call(&mut w, c, 192, &[O(c)]), [I(0)]);
        d.invalid = false;
        w.get_mut(c).unwrap().effects = vec![d];
        assert_eq!(call(&mut w, c, 177, &[O(c), I(0), I(-1)]), [I(1)]);
        assert_eq!(call(&mut w, c, 177, &[O(c), I(0), I(4)]), [I(0)]);
        assert_eq!(call(&mut w, c, 192, &[O(c)]), [I(4)]);
        // EffectImpact's creator: OBJECT_SELF where it is an object.
        let args = [F(1.0), O(OBJECT_INVALID), I(0), I(0), I(0)];
        let e = call(&mut w, 0x7777, 834, &args).remove(0);
        assert_eq!(effect(&w, &e).creator, OBJECT_INVALID);
        let e = call(&mut w, c, 834, &args).remove(0);
        assert_eq!(effect(&w, &e).creator, c);
    }

    fn held(kind: i32, duration_type: i32, ability: i32, creator: u32, id: i32) -> EffectData {
        EffectData {
            id,
            kind,
            duration_type,
            ability,
            creator,
            ..EffectData::default()
        }
    }

    #[test]
    fn removals_leave_equipped_innate_death_and_as_asked() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), [0.0; 3]);
        let c = w.add(ObjectType::Creature, "c", "", area, [0.0; 3]);
        let far = w.add(ObjectType::Creature, "f", "", elsewhere, [0.0; 3]);
        let kinds = |w: &World, o: u32| effect_on(w, o).iter().map(|e| e.id).collect::<Vec<_>>();
        let all = |c: u32| {
            vec![
                held(1013, 3, 0, c, 1),
                held(1013, 4, 0, c, 2),
                held(1013, 5, 0, c, 3),
                held(1013, 6, 0, c, 4),
                held(1013, 2, 500_050, c, 5),
                held(1013, 3, -5, c, 6),
            ]
        };
        w.get_mut(c).unwrap().effects = all(c);
        // RemoveAllEffects, injuries kept.
        call(&mut w, c, 594, &[O(c), I(1), I(0)]);
        assert_eq!(kinds(&w, c), [2, 3, 4, 5]);
        call(&mut w, c, 594, &[O(c), I(0), I(0)]);
        assert_eq!(kinds(&w, c), [2, 3, 4]);
        // RemoveEffectsByParameters: a negative ability is any.
        w.get_mut(c).unwrap().effects = all(c);
        call(&mut w, c, 593, &[O(c), I(0), I(-5), O(OBJECT_INVALID)]);
        assert_eq!(kinds(&w, c), [2, 3, 4]);
        // RemoveEffectsByCreator: a negative ability is a filter; only in the creator's area.
        w.get_mut(c).unwrap().effects = all(c);
        w.get_mut(far).unwrap().effects = all(c);
        call(&mut w, c, 139, &[O(c), I(-5)]);
        assert_eq!(kinds(&w, c), [1, 2, 3, 4, 5]);
        call(&mut w, c, 139, &[O(c), I(0)]);
        assert_eq!(kinds(&w, c), [2, 3, 4]);
        assert_eq!(kinds(&w, far).len(), 6);
    }

    #[test]
    fn at_a_location_on_its_area() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), [0.0; 3]);
        let c = w.add(ObjectType::Creature, "c", "", area, [0.0; 3]);
        let far = w.add(ObjectType::Creature, "f", "", elsewhere, [0.0; 3]);
        let e = call(&mut w, c, 19, &[I(1013)]).remove(0);
        let at = |w: &mut World| {
            let l = crate::commands::Location {
                area,
                position: [1.0, 2.0, 3.0],
                facing: 90.0,
                orientation: None,
            };
            Functions::new(w).keep_location(l)
        };
        // A creator in another area: dropped.
        let l = at(&mut w);
        call(&mut w, c, 596, &[I(3), e.clone(), l, F(0.0), O(far), I(0)]);
        assert!(effect_on(&w, area).is_empty());
        // None: the area is the creator.
        let l = at(&mut w);
        call(&mut w, c, 596, &[I(3), e.clone(), l, F(0.0), O(OBJECT_INVALID), I(4)]);
        let on = effect_on(&w, area);
        assert_eq!((on[0].creator, on[0].ability), (area, 4));
        assert_eq!(on[0].vectors, [[1.0, 2.0, 3.0], [90.0, 0.0, 0.0]]);
    }

    #[test]
    fn a_visual_effect_on_any_object() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
        let c = w.add(ObjectType::Creature, "c", "", area, [0.0; 3]);
        let wp = w.add(ObjectType::Waypoint, "wp", "", area, [4.0, 5.0, 0.0]);
        // On a waypoint (no Prepare: duration type 258's low byte, 2).
        call(&mut w, c, 635, &[O(c), O(wp), I(77), I(258), F(3.0), I(9)]);
        let on = effect_on(&w, wp);
        assert_eq!(
            (on[0].kind, on[0].duration_type, on[0].ints.as_slice()),
            (4, 2, &[77][..])
        );
        assert_eq!(
            (on[0].objects.as_slice(), on[0].engine.ints.get(2)),
            (&[wp][..], Some(&77))
        );
        // Not on an area.
        call(&mut w, c, 635, &[O(c), O(area), I(77), I(3), F(0.0), I(0)]);
        assert!(effect_on(&w, area).is_empty());
        // An innate one refused on a creature whose death effect is in place.
        w.get_mut(c).unwrap().effects.push(held(7, 6, 0, c, 99));
        call(&mut w, c, 635, &[O(c), O(c), I(77), I(5), F(0.0), I(0)]);
        assert_eq!(effect_on(&w, c).len(), 1);
    }

    struct Table(std::collections::HashMap<String, Arc<Script>>);

    impl crate::events::Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(name).cloned()
        }
    }

    /// An object's event script: prints its event's type, the current effect's type, integer 0
    /// and id, and whether OBJECT_SELF has any effect (`GetHasEffects`); with `reject`, it then
    /// marks the effect invalid (`SetIsCurrentEffectValid(FALSE)`).
    fn handler(reject: bool) -> Arc<Script> {
        let int = |i| Op::Const(Value::Int(i));
        let print = |mut get: Vec<Op>| {
            let mut ops = vec![int(0)];
            ops.append(&mut get);
            ops.push(Op::Action { command: 0, args: 2 });
            ops
        };
        let current = Op::Action { command: 681, args: 0 };
        let mut ops = Vec::new();
        ops.extend(print(vec![
            Op::Action { command: 108, args: 0 },
            Op::Action { command: 111, args: 1 },
        ]));
        ops.extend(print(vec![current.clone(), Op::Action { command: 604, args: 1 }]));
        ops.extend(print(vec![
            int(0),
            current.clone(),
            Op::Action { command: 683, args: 2 },
        ]));
        ops.extend(print(vec![current, Op::Action { command: 614, args: 1 }]));
        ops.extend(print(vec![
            int(0),
            int(0),
            Op::Const(Value::Object(0)),
            Op::Action { command: 177, args: 3 },
        ]));
        if reject {
            ops.extend([int(0), Op::Action { command: 682, args: 1 }]);
        }
        ops.push(Op::Retn);
        Arc::new(Script::assemble("handler", ops))
    }

    fn table() -> Table {
        Table(
            [("keeper", handler(false)), ("rejecter", handler(true))]
                .into_iter()
                .map(|(n, s)| (n.to_string(), s))
                .collect(),
        )
    }

    /// `ApplyEffectOnObject(duration_type, e, target, duration)` by `caller`, `e` an `Effect(kind)`
    /// with integer 0 42; what the scripts printed.
    fn apply(world: &mut World, caller: u32, target: u32, kind: i32, duration_type: i32, duration: f32) -> Vec<String> {
        apply_with_data(world, caller, target, kind, duration_type, duration, None)
    }

    fn apply_with_data(
        world: &mut World,
        caller: u32,
        target: u32,
        kind: i32,
        duration_type: i32,
        duration: f32,
        data: Option<&dyn crate::game::Data>,
    ) -> Vec<String> {
        let ops = vec![
            Op::Const(Value::Int(0)),
            Op::Const(Value::Object(0)),
            Op::Const(Value::Float(duration)),
            Op::Const(Value::Object(target)),
            Op::Const(Value::Int(42)),
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(kind)),
            Op::Action { command: 19, args: 1 },
            Op::Action { command: 684, args: 3 },
            Op::Const(Value::Int(duration_type)),
            Op::Action { command: 597, args: 6 },
            Op::Retn,
        ];
        run_with_data(world, caller, ops, data)
    }

    fn run_with(world: &mut World, caller: u32, ops: Vec<Op>) -> Vec<String> {
        run_with_data(world, caller, ops, None)
    }

    fn run_with_data(
        world: &mut World,
        caller: u32,
        ops: Vec<Op>,
        data: Option<&dyn crate::game::Data>,
    ) -> Vec<String> {
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        let mut scripts = table();
        let mut functions = Functions::new(world);
        functions.scripts = Some(&mut scripts);
        functions.data = data;
        machine.run(&script, &mut functions).unwrap();
        functions.log
    }

    fn expire(world: &mut World) -> Vec<String> {
        let mut scripts = table();
        let mut functions = Functions::new(world);
        functions.scripts = Some(&mut scripts);
        expire_effects(&mut functions);
        functions.log
    }

    fn creature(world: &mut World, script: &str) -> u32 {
        let c = world.add(ObjectType::Creature, "c", "c", world.module(), [0.0; 3]);
        world.get_mut(c).unwrap().script = script.into();
        c
    }

    /// effects.gda's knockdown, overwhelm rows and the giant spider's syncabilityanimations row (Distance 2.1).
    struct SyncRows;

    impl crate::game::Data for SyncRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (136, "Priority", 1014) => Some(981),
                (136, "Animation", 1014) => Some(148),
                (136, "Priority", 1042 | 1043) => Some(10),
                (136, "Animation", 1042) => Some(2055),
                (136, "Animation", 1043) => Some(2019),
                _ => None,
            }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table, row, column) {
                (101, 90133, "Percentage") => Some(0.1),
                (101, 90133, "Distance") => Some(2.1),
                _ => None,
            }
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// ApplyEffectOnObject(duration type, SetEffectObject(Effect(kind), 1, victim), target, duration, OBJECT_SELF, ability).
    fn apply_sync(
        world: &mut World,
        caller: u32,
        target: u32,
        kind: i32,
        victim: u32,
        duration_type: i32,
    ) -> Vec<String> {
        let ops = vec![
            Op::Const(Value::Int(90133)),
            Op::Const(Value::Object(caller)),
            Op::Const(Value::Float(10.0)),
            Op::Const(Value::Object(target)),
            Op::Const(Value::Object(victim)),
            Op::Const(Value::Int(1)),
            Op::Const(Value::Int(kind)),
            Op::Action { command: 19, args: 1 },
            Op::Action { command: 688, args: 3 },
            Op::Const(Value::Int(duration_type)),
            Op::Action { command: 597, args: 6 },
            Op::Retn,
        ];
        run_with_data(world, caller, ops, Some(&SyncRows))
    }

    #[test]
    fn a_sync_effect_shown_over_is_refused_and_ends_its_makers() {
        // A giant spider's Overwhelm (monster_talent_overwhelm.nss): OVERWHELMING on itself at the first impact, then
        // OVERWHELMED on its prey; the prey knocked down (981) shows more than the overwhelm (10), so the apply refuses
        // it (0x007A0E30 at 0x007A0F65) and removes the spider's own effect of the ability.
        let mut world = World::default();
        let spider = creature(&mut world, "keeper");
        let hero = creature(&mut world, "keeper");
        world.get_mut(hero).unwrap().position = [0.0, 2.0, 0.0];
        apply_sync(&mut world, spider, spider, 1043, hero, DURATION_TEMPORARY);
        assert_eq!(world.get(spider).unwrap().effects.len(), 1);
        apply_with_data(&mut world, spider, hero, 1014, DURATION_TEMPORARY, 5.0, Some(&SyncRows));
        let log = apply_sync(&mut world, spider, hero, 1042, hero, DURATION_PERMANENT);
        assert!(log.iter().any(|l| l.contains("refused")), "{log:?}");
        assert!(world.get(hero).unwrap().effects.iter().all(|e| e.kind != 1042));
        assert!(world.get(spider).unwrap().effects.is_empty());
        // Standing, within Distance and a metre, the prey is overwhelmed.
        world.get_mut(hero).unwrap().effects.clear();
        apply_sync(&mut world, spider, spider, 1043, hero, DURATION_TEMPORARY);
        apply_sync(&mut world, spider, hero, 1042, hero, DURATION_PERMANENT);
        assert!(world.get(hero).unwrap().effects.iter().any(|e| e.kind == 1042));
        // Too far (3.2 m against 2.1 + 1): refused.
        world.get_mut(hero).unwrap().effects.clear();
        world.get_mut(hero).unwrap().position = [0.0, 3.2, 0.0];
        apply_sync(&mut world, spider, hero, 1042, hero, DURATION_PERMANENT);
        assert!(world.get(hero).unwrap().effects.is_empty());
    }

    /// effects.gda's knockdown (priority 981, animation 148) and damage rows; the clip of row 148 is 7/6 s in appearance 27's tree
    /// (Eluvian read it on the Harrowing's demon) and 1.367 s in the others'.
    struct KnockdownRows;

    impl crate::game::Data for KnockdownRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (136, "Priority", 1014) => Some(981),
                (136, "Animation", 1014) => Some(148),
                // The stun: priority 1, the looping 'dazed' (anim_base 271, Type 1).
                (136, "Priority", 1027) => Some(1),
                (136, "Animation", 1027) => Some(271),
                (0, "Type", 271) => Some(1),
                (104, "Type", 148) => Some(4096),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn animation_length(&self, appearance: i32, _gender: i32, row: i32) -> Option<f32> {
            (row == 148).then(|| if appearance == 27 { 7.0 / 6.0 } else { 1.367 })
        }
    }

    /// effects.gda's EFFECT_TYPE_OVERWHELMING (1043: Priority 10, Animation 2019 `talent_overwhelm`, a one-shot of 3.567 s in
    /// the shadow werewolf's tree, `c_shka.tal_ovlm_en_w`) beside the knockdown's and the stun's rows.
    struct OverwhelmRows;

    const OVERWHELMING: i32 = 1043;

    impl crate::game::Data for OverwhelmRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (136, "Priority", OVERWHELMING) => Some(10),
                (136, "Animation", OVERWHELMING) => Some(2019),
                (104, "Type", 2019) => Some(4096),
                _ => KnockdownRows.m2da_int(table, column, row, ""),
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn animation_length(&self, appearance: i32, gender: i32, row: i32) -> Option<f32> {
            if row == 2019 {
                return Some(3.567);
            }
            KnockdownRows.animation_length(appearance, gender, row)
        }
    }

    #[test]
    fn an_effect_with_an_animation_priority_queues_execute_effect_and_clears_the_use() {
        // monster_talent_overwhelm's first impact applies EFFECT_TYPE_OVERWHELMING to the caster, TEMPORARY for 2.0 s: the
        // apply lengthens it by its clip (AnimationLength 0x00A5F7A0, one clip, at 0x007A1244-0x007A1255, skipped when
        // 0x00A5E940 holds: 2.0 + 3.567 s), then its slot 0x1C (0x006977C0) queues ExecuteEffect
        // (0x00695F20) at the front, static, by commands.gda's add behaviour 2, so the use under way ends
        // COMMAND_FAILED_COMMAND_CLEARED and what was queued is dropped, as vanilla's casters' do (the werewolf lair, #213).
        let mut world = World::default();
        let caster = creature(&mut world, "keeper");
        let rows = OverwhelmRows;
        let o = world.get_mut(caster).unwrap();
        o.current = Some(crate::commands::CommandData {
            kind: crate::commands::USE_ABILITY,
            ints: vec![90129],
            ..Default::default()
        });
        o.commands.push_back(crate::commands::CommandData {
            kind: crate::commands::WAIT,
            ..Default::default()
        });
        apply_with_data(
            &mut world,
            caster,
            caster,
            OVERWHELMING,
            DURATION_TEMPORARY,
            2.0,
            Some(&rows),
        );
        let o = world.get(caster).unwrap();
        assert!(o.current.is_none());
        assert_eq!(o.commands.len(), 1);
        let execute = &o.commands[0];
        assert_eq!(execute.kind, EXECUTE_EFFECT);
        assert!(execute.is_static);
        // Not an INSTANT effect: the command carries nothing (0x00695F71).
        assert!(execute.ints.is_empty() && execute.objects.is_empty());
        assert_eq!(o.previous.as_ref().map(|c| c.kind), Some(crate::commands::USE_ABILITY));
        assert!(o.effects[0].ends.is_some_and(|t| (t - world.now - 5.567).abs() < 1e-5));
        let (_, q) = world.next_due_to().unwrap();
        assert_eq!(q.event.kind, crate::commands::COMMAND_COMPLETE);
        assert_eq!(
            q.event.ints,
            [crate::commands::USE_ABILITY, crate::commands::CLEARED, 90129]
        );
        // A second effect with a priority, not INSTANT, while ExecuteEffect waits queues no other (0x0073C650(0x20)).
        apply_with_data(&mut world, caster, caster, 1027, DURATION_TEMPORARY, 2.0, Some(&rows));
        let o = world.get(caster).unwrap();
        assert_eq!(o.commands.iter().filter(|c| c.kind == EXECUTE_EFFECT).count(), 1);
        // Taken as current, the 32 is static: a hard clear (a command queued in front with add behaviour 2) leaves it (ClearCurrentCommand 0x0073C730).
        world.start_next(caster);
        let wait = crate::commands::CommandData {
            kind: crate::commands::WAIT,
            ..Default::default()
        };
        crate::commands::queue_command_front(&mut world, caster, wait, 2);
        assert_eq!(
            world.get(caster).unwrap().current.as_ref().map(|c| c.kind),
            Some(EXECUTE_EFFECT)
        );
    }

    /// effects.gda's EFFECT_TYPE_CONECASTING (1030: Priority 2, Animation 258 `ua_dcast_loop`, anim_base Type 4097: a loop;
    /// read in the GOG install through Eluvian's GetM2DAInt, 2026-10-30).
    struct ConeRows;

    impl crate::game::Data for ConeRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (136, "Priority", 1030) => Some(2),
                (136, "Animation", 1030) => Some(258),
                (0, "Type", 258) => Some(4097),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn animation_length(&self, _: i32, _: i32, _: i32) -> Option<f32> {
            Some(0.8)
        }
    }

    #[test]
    fn a_cones_casting_effect_queues_execute_effect_and_clears_the_use() {
        // spell_cone.nss applies EffectConeCasting (1030) on the caster, TEMPORARY for 1.5 s, at the impact. Its row has a
        // priority (2) and a looping animation, so slot 0x1C (0x006977C0) queues ExecuteEffect (0x00695F20) and the use under
        // way ends COMMAND_FAILED_COMMAND_CLEARED; the loop is not added to the duration (0x00695390). Eluvian, 2026-10-30
        // (Cone of Cold at a ground point): impact, the effect applied, the UseAbility cleared 44 ms later, the 32 started in
        // the same frame, the effect removed 1.49 s after its apply and the 32 ended at 2.31 s.
        let mut world = World::default();
        let caster = creature(&mut world, "keeper");
        let o = world.get_mut(caster).unwrap();
        o.current = Some(crate::commands::CommandData {
            kind: crate::commands::USE_ABILITY,
            ints: vec![13002],
            ..Default::default()
        });
        apply_with_data(
            &mut world,
            caster,
            caster,
            1030,
            DURATION_TEMPORARY,
            1.5,
            Some(&ConeRows),
        );
        let o = world.get(caster).unwrap();
        assert!(o.current.is_none());
        assert_eq!(o.commands.len(), 1);
        assert_eq!(o.commands[0].kind, EXECUTE_EFFECT);
        assert!(o.commands[0].is_static);
        assert!(o.effects[0].ends.is_some_and(|t| (t - world.now - 1.5).abs() < 1e-5));
        let (_, q) = world.next_due_to().unwrap();
        assert_eq!(
            q.event.ints,
            [crate::commands::USE_ABILITY, crate::commands::CLEARED, 13002]
        );
    }

    #[test]
    fn an_instant_effect_that_ranks_with_the_top_queues_another_with_its_data() {
        // 0x006977E1-0x006977FA: a creature already in ExecuteEffect gets another for an INSTANT effect whose priority is not
        // below its top effect's, with the effect's animation, priority and creator (0x00695F7F-0x00695FA9). The apply makes
        // an INSTANT effect with a clip TEMPORARY first (0x007A1202), so the INSTANT branch is tested on the queuer itself.
        let mut world = World::default();
        let target = creature(&mut world, "keeper");
        let rows = OverwhelmRows;
        apply_with_data(&mut world, target, target, 1027, DURATION_TEMPORARY, 4.0, Some(&rows));
        world.start_next(target);
        let mut f = Functions::new(&mut world);
        f.data = Some(&rows);
        let mut knock = f.new_effect(1014, 77);
        knock.duration_type = DURATION_INSTANT;
        f.execute_effect(target, &knock);
        let o = world.get(target).unwrap();
        assert_eq!(o.current.as_ref().map(|c| c.kind), Some(EXECUTE_EFFECT));
        assert_eq!(o.commands.len(), 1);
        assert_eq!(o.commands[0].ints, [0, 148, 981]);
        assert_eq!(o.commands[0].objects, [OBJECT_INVALID, 77]);
    }

    #[test]
    fn a_creature_in_execute_effect_keeps_its_queue_as_it_dies() {
        // The death handler's slot 0x1C (0x007A13EC) finds a 32 already and the death not INSTANT: nothing is queued and so
        // nothing cleared; the 32 under way shows the death (999 tops).
        let mut world = World::default();
        let killer = creature(&mut world, "");
        let victim = creature(&mut world, "keeper");
        let rows = OverwhelmRows;
        apply_with_data(&mut world, victim, victim, 1027, DURATION_TEMPORARY, 4.0, Some(&rows));
        world.start_next(victim);
        world.add_command(
            victim,
            crate::commands::CommandData {
                kind: crate::commands::WAIT,
                ..Default::default()
            },
        );
        apply_with_data(&mut world, killer, victim, TYPE_DEATH, 3, 0.0, Some(&rows));
        let o = world.get(victim).unwrap();
        assert!(world.is_dead(victim));
        assert_eq!(o.current.as_ref().map(|c| c.kind), Some(EXECUTE_EFFECT));
        assert_eq!(o.commands.len(), 1);
        assert_eq!(o.commands[0].kind, crate::commands::WAIT);
    }

    #[test]
    fn effects_without_an_animation_priority_queue_nothing() {
        let mut world = World::default();
        let target = creature(&mut world, "keeper");
        let rows = OverwhelmRows;
        world.get_mut(target).unwrap().current = Some(crate::commands::CommandData {
            kind: crate::commands::WAIT,
            ..Default::default()
        });
        // A damage effect: no row, no priority.
        apply_with_data(
            &mut world,
            target,
            target,
            TYPE_DAMAGE,
            DURATION_TEMPORARY,
            3.0,
            Some(&rows),
        );
        let o = world.get(target).unwrap();
        assert_eq!(o.current.as_ref().map(|c| c.kind), Some(crate::commands::WAIT));
        assert!(o.commands.is_empty());
        // A placeable queues none (only a creature is taken to have the list at +0xE8) [I].
        let p = world.add(ObjectType::Placeable, "p", "p", world.module(), [0.0; 3]);
        world.get_mut(p).unwrap().script = "keeper".into();
        apply_with_data(&mut world, p, p, OVERWHELMING, DURATION_TEMPORARY, 2.0, Some(&rows));
        assert!(world.get(p).unwrap().commands.is_empty());
    }

    #[test]
    fn an_update_queues_execute_effect_again_while_the_effect_stands() {
        // CCCreature::Update (0x006BE6FF-0x006BE720): a 32 ended under a standing effect comes back; none while one is current
        // or queued, nor with no effect to show.
        let mut world = World::default();
        let c = creature(&mut world, "keeper");
        let rows = OverwhelmRows;
        assert!(!update_execute_effect(&mut world, Some(&rows), c));
        apply_with_data(&mut world, c, c, 1027, DURATION_TEMPORARY, 4.0, Some(&rows));
        assert!(!update_execute_effect(&mut world, Some(&rows), c));
        world.start_next(c);
        world.get_mut(c).unwrap().current = None;
        world.add_command(
            c,
            crate::commands::CommandData {
                kind: crate::commands::WAIT,
                ..Default::default()
            },
        );
        assert!(update_execute_effect(&mut world, Some(&rows), c));
        let o = world.get(c).unwrap();
        assert_eq!(o.commands.len(), 1, "the Wait dropped by the add behaviour's clear");
        assert!(o.commands[0].kind == EXECUTE_EFFECT && o.commands[0].is_static);
        assert!(!update_execute_effect(&mut world, Some(&rows), c));
    }

    #[test]
    fn animation_priority_as_0x00a65380_answers() {
        let rows = OverwhelmRows;
        let of = |kind: i32, duration_type: i32, animation: i32| EffectData {
            kind,
            duration_type,
            animation,
            ..EffectData::default()
        };
        assert_eq!(
            animation_priority(Some(&rows), &of(OVERWHELMING, DURATION_TEMPORARY, 2019)),
            10
        );
        assert_eq!(animation_priority(Some(&rows), &of(1014, DURATION_TEMPORARY, 148)), 981);
        // Type 12 and up with no animation: 0, whatever the row's priority.
        assert_eq!(animation_priority(Some(&rows), &of(1014, DURATION_TEMPORARY, 0)), 0);
        // The death's duration type: 999; the paralysis's handler: 998; another native type: 0.
        assert_eq!(
            animation_priority(Some(&rows), &of(TYPE_DEATH, DURATION_DEATH, 250)),
            999
        );
        assert_eq!(
            animation_priority(Some(&rows), &of(TYPE_PARALYZE, DURATION_TEMPORARY, 0)),
            998
        );
        assert_eq!(
            animation_priority(Some(&rows), &of(TYPE_VISUAL_EFFECT, DURATION_TEMPORARY, 0)),
            0
        );
    }

    #[test]
    fn an_instant_effect_with_an_animation_becomes_temporary_for_the_clip() {
        // The bear's slam applies EffectKnockdown INSTANT (0x007A0E30, DAOLib COMBAT.md "An instant effect with an animation
        // becomes temporary"): TEMPORARY for the animation's length in the target's tree, the script's duration ignored.
        let mut world = World::default();
        let keeper = creature(&mut world, "keeper");
        world.get_mut(keeper).unwrap().appearance = 27;
        let rows = KnockdownRows;
        apply_with_data(&mut world, keeper, keeper, 1014, DURATION_INSTANT, 5.0, Some(&rows));
        let held = &world.get(keeper).unwrap().effects;
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].duration_type, DURATION_TEMPORARY);
        assert!(held[0].ends.is_some_and(|t| (t - world.now - 7.0 / 6.0).abs() < 1e-6));
        // One already held: the new instant one is invalid, not added.
        apply_with_data(&mut world, keeper, keeper, 1014, DURATION_INSTANT, 0.0, Some(&rows));
        assert_eq!(world.get(keeper).unwrap().effects.len(), 1);
        // A human's tree is longer; a knockdown given a TEMPORARY duration is lengthened by the clip (the 0.5 s knockdown's
        // get-up came at 1.85 s in Eluvian).
        let human = creature(&mut world, "keeper");
        apply_with_data(&mut world, keeper, human, 1014, DURATION_TEMPORARY, 0.5, Some(&rows));
        let held = &world.get(human).unwrap().effects;
        assert!(held[0].ends.is_some_and(|t| (t - world.now - 1.867).abs() < 1e-4));
        // A looping clip adds nothing: a 2 s stun stays 2 s.
        apply_with_data(&mut world, keeper, human, 1027, DURATION_TEMPORARY, 2.0, Some(&rows));
        let stun = world
            .get(human)
            .unwrap()
            .effects
            .iter()
            .find(|x| x.kind == 1027)
            .unwrap()
            .ends;
        assert!(stun.is_some_and(|t| (t - world.now - 2.0).abs() < 1e-4));
        // An effect with no animation or priority stays instant, never kept.
        apply_with_data(
            &mut world,
            keeper,
            keeper,
            TYPE_DAMAGE,
            DURATION_INSTANT,
            0.0,
            Some(&rows),
        );
        assert_eq!(world.get(keeper).unwrap().effects.len(), 1);
    }

    #[test]
    fn applied_through_the_targets_script() {
        let mut world = World::default();
        let keeper = creature(&mut world, "keeper");
        let rejecter = creature(&mut world, "rejecter");
        // Valid: the APPLY_EFFECT handler sees the effect, not yet on the list, and it is kept.
        let log = apply(&mut world, keeper, keeper, TYPE_DAMAGE, 3, 0.0);
        assert_eq!(log, ["33", "1013", "42", "1", "0"]);
        assert_eq!(world.get(keeper).unwrap().effects.len(), 1);
        // Marked invalid: dropped. Ids are the game's, one counter (effect_access.md).
        let log = apply(&mut world, keeper, rejecter, TYPE_DAMAGE, 3, 0.0);
        assert_eq!(log, ["33", "1013", "42", "2", "0"]);
        assert!(world.get(rejecter).unwrap().effects.is_empty());
        // Instant: its APPLY_EFFECT runs, it is never kept.
        let log = apply(&mut world, keeper, keeper, TYPE_DAMAGE, DURATION_INSTANT, 0.0);
        assert_eq!(log, ["33", "1013", "42", "3", "1"]);
        assert_eq!(world.get(keeper).unwrap().effects.len(), 1);
        // A native type (a visual effect, 4): no event, kept.
        assert!(apply(&mut world, keeper, keeper, 4, 3, 0.0).is_empty());
        assert_eq!(world.get(keeper).unwrap().effects.len(), 2);
        // Not a creature, placeable or item: dropped.
        let module = world.module();
        assert!(apply(&mut world, keeper, module, TYPE_DAMAGE, 3, 0.0).is_empty());
        assert!(world.get(module).unwrap().effects.is_empty());
        // A target with no script: kept, nothing run.
        let bare = creature(&mut world, "");
        assert!(apply(&mut world, keeper, bare, TYPE_DAMAGE, 3, 0.0).is_empty());
        assert_eq!(world.get(bare).unwrap().effects.len(), 1);
        // GetCurrentEffect outside an effect's event: the null effect, whose type reads -1.
        let log = run_with(
            &mut world,
            keeper,
            vec![
                Op::Const(Value::Int(0)),
                Op::Action { command: 681, args: 0 },
                Op::Action { command: 604, args: 1 },
                Op::Action { command: 0, args: 2 },
                Op::Retn,
            ],
        );
        assert_eq!(log, ["-1"]);
    }

    /// An empty effect variable is the null handle (RSADD of an effect pushes null, effect_access.md "The factory returns
    /// null"): IsEffectValid 0, GetEffectType, GetEffectID and GetEffectInteger -1, GetEffectCreator OBJECT_INVALID, a
    /// setter gives the null back; Effect() makes a type-0 object, whose type reads 0.
    #[test]
    fn an_empty_effect_variable_is_null() {
        let mut world = World::default();
        let c = creature(&mut world, "");
        let null = Op::RsAdd(crate::value::Kind::Engine(EFFECT));
        let stack = run(
            &mut world,
            c,
            vec![
                null.clone(),
                Op::Action { command: 595, args: 1 },
                null.clone(),
                Op::Action { command: 604, args: 1 },
                null.clone(),
                Op::Action { command: 614, args: 1 },
                null.clone(),
                Op::Action { command: 612, args: 1 },
                Op::Const(Value::Int(0)),
                null.clone(),
                Op::Action { command: 683, args: 2 },
                Op::Const(Value::Int(5)),
                null,
                Op::Action { command: 609, args: 2 },
                Op::Const(Value::Int(0)),
                Op::Action { command: 19, args: 1 },
                Op::Action { command: 604, args: 1 },
                Op::Retn,
            ],
        );
        assert_eq!(
            stack,
            [
                Value::Int(0),
                Value::Int(-1),
                Value::Int(-1),
                Value::Object(OBJECT_INVALID),
                Value::Int(-1),
                null_effect(),
                Value::Int(0),
            ]
        );
    }

    #[test]
    fn removed_and_expired_through_the_holders_script() {
        let mut world = World::default();
        let keeper = creature(&mut world, "keeper");
        apply(&mut world, keeper, keeper, TYPE_DAMAGE, 3, 0.0);
        // RemoveEffect(keeper, the effect): REMOVE_EFFECT runs while it is still on, then it goes;
        // marked invalid as its removal begins, GetHasEffects passes over it (effect_access.md).
        let handle = Value::Engine(Engine {
            kind: EFFECT,
            id: world.keep(EngineData::Effect(EffectData {
                id: 1,
                ..EffectData::default()
            })),
        });
        let log = run_with(
            &mut world,
            keeper,
            vec![
                Op::Const(handle),
                Op::Const(Value::Object(keeper)),
                Op::Action { command: 598, args: 2 },
                Op::Retn,
            ],
        );
        assert_eq!(log, ["34", "1013", "42", "1", "0"]);
        assert!(world.get(keeper).unwrap().effects.is_empty());
        // Temporary, 5 s: kept until its time is up, then REMOVE_EFFECT and gone.
        world.now = 10.0;
        apply(&mut world, keeper, keeper, TYPE_DAMAGE, DURATION_TEMPORARY, 5.0);
        assert_eq!(world.get(keeper).unwrap().effects[0].ends, Some(15.0));
        world.now = 14.9;
        assert!(expire(&mut world).is_empty());
        world.now = 15.0;
        assert_eq!(expire(&mut world), ["34", "1013", "42", "2", "0"]);
        assert!(world.get(keeper).unwrap().effects.is_empty());
    }

    /// RemoveEffect (0x00674590) leaves an effect whose handle's duration type is innate (5) or death (6).
    #[test]
    fn remove_effect_skips_innate_and_death_handles() {
        let mut world = World::default();
        let keeper = creature(&mut world, "keeper");
        apply(&mut world, keeper, keeper, TYPE_DAMAGE, 3, 0.0);
        for duration_type in [DURATION_INNATE, DURATION_DEATH] {
            let handle = Value::Engine(Engine {
                kind: EFFECT,
                id: world.keep(EngineData::Effect(EffectData {
                    id: 1,
                    duration_type,
                    ..EffectData::default()
                })),
            });
            let log = run_with(
                &mut world,
                keeper,
                vec![
                    Op::Const(handle),
                    Op::Const(Value::Object(keeper)),
                    Op::Action { command: 598, args: 2 },
                    Op::Retn,
                ],
            );
            assert!(log.is_empty());
            assert_eq!(world.get(keeper).unwrap().effects.len(), 1);
        }
    }

    /// RemoveEffect's holder walk (0x007A0C90 with flag 0) never takes an equipped item's effect (duration type 4),
    /// whatever the handle says: the death's Effects_RemoveAllEffects, which removes each of GetEffects' copies, leaves
    /// a dead hero its items' properties (#305); the permanent effect beside it goes.
    #[test]
    fn remove_effect_leaves_an_equipped_items_effect() {
        let mut world = World::default();
        let keeper = creature(&mut world, "keeper");
        apply(&mut world, keeper, keeper, TYPE_DAMAGE, 3, 0.0);
        let permanent = world.get(keeper).unwrap().effects[0].id;
        let equipped = permanent + 100;
        world.get_mut(keeper).unwrap().effects.push(EffectData {
            id: equipped,
            kind: TYPE_DAMAGE,
            duration_type: DURATION_EQUIPPED,
            ..EffectData::default()
        });
        for (id, duration_type) in [(equipped, DURATION_EQUIPPED), (permanent, 3)] {
            let handle = Value::Engine(Engine {
                kind: EFFECT,
                id: world.keep(EngineData::Effect(EffectData {
                    id,
                    duration_type,
                    ..EffectData::default()
                })),
            });
            run_with(
                &mut world,
                keeper,
                vec![
                    Op::Const(handle),
                    Op::Const(Value::Object(keeper)),
                    Op::Action { command: 598, args: 2 },
                    Op::Retn,
                ],
            );
        }
        let left: Vec<i32> = world.get(keeper).unwrap().effects.iter().map(|e| e.id).collect();
        assert_eq!(left, [equipped]);
    }

    #[test]
    fn death_kills_and_hands_the_death_on() {
        let mut world = World::default();
        let killer = creature(&mut world, "");
        let victim = creature(&mut world, "keeper");
        world.now = 1.0;
        // What it was doing and had queued (a wait under way, another queued) is dropped.
        for _ in 0..2 {
            let wait = crate::commands::CommandData {
                kind: crate::commands::WAIT,
                floats: vec![1.0],
                ..Default::default()
            };
            world.add_command(victim, wait);
        }
        world.start_next(victim);
        // Immortal: the death effect makes it mortal first (dev/COMBAT.md, corrected).
        world.get_mut(victim).unwrap().state.insert("immortal", 1);
        let log = apply(&mut world, killer, victim, TYPE_DEATH, 3, 0.0);
        assert_eq!(log, ["33", "7", "42", "1", "0"]);
        let o = world.get(victim).unwrap();
        // The death command is ExecuteEffect, queued in front, static (0x007A13EC -> 0x006977C0 -> 0x00695F20), its add
        // behaviour clearing the rest; a death (duration type 6) carries no data (0x00695F71 fills it for INSTANT only).
        assert!(world.is_dead(victim) && o.current.is_none());
        assert_eq!(o.commands.len(), 1);
        let death = &o.commands[0];
        assert!(death.kind == EXECUTE_EFFECT && death.is_static && death.ints.is_empty() && death.objects.is_empty());
        assert_eq!(o.state.get("immortal"), Some(&0));
        assert_eq!(
            crate::combat::property(o, crate::combat::HEALTH, crate::combat::CURRENT),
            0.0
        );
        // Made a death effect, and kept.
        assert_eq!((o.effects.len(), o.effects[0].duration_type), (1, DURATION_DEATH));
        assert_eq!(world.dying, [(victim, killer, 1.0)]);
        // An unsync death (int 1 is 0): Die, 0x005CA740's fallback with no table.
        assert_eq!(death_shown(&world, victim), Some((250, false)));
        // Left to the default: DEATH runs on the creature's script after DEATH_DELAY, the killer
        // its creator; no effect is current in it.
        world.now = 2.9;
        assert!(expire(&mut world).is_empty());
        world.now = 3.0;
        assert_eq!(expire(&mut world), ["4", "-1", "-1", "-1", "1"]);
        assert!(world.dying.is_empty());
        // A death whose animation the host plays (3.5 s from 4.0) is finished when it ends.
        let other = creature(&mut world, "keeper");
        world.now = 4.0;
        apply(&mut world, killer, other, TYPE_DEATH, 3, 0.0);
        play_death(&mut world, other, 3.5);
        world.now = 7.4;
        assert!(expire(&mut world).is_empty());
        world.now = 7.5;
        assert_eq!(expire(&mut world), ["4", "-1", "-1", "-1", "1"]);
        // A death its script marks invalid kills no one.
        let spared = creature(&mut world, "rejecter");
        apply(&mut world, killer, spared, TYPE_DEATH, 3, 0.0);
        let o = world.get(spared).unwrap();
        assert!(!world.is_dead(spared) && o.effects.is_empty() && world.dying.is_empty());
    }

    /// Table 102's row 3 (React 321) and table 103's row 1 (React 250): the death animations 0x005CA740 reads.
    struct DeathRows;

    impl crate::game::Data for DeathRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (102, "React", 3) => Some(321),
                (103, "React", 1) => Some(250),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// A deathblow's kill (0x00745E10 at 0x007461C3-0x00746234): a death effect on the target at the blow's start, its
    /// creator the attacker, its ints the row and 1, its animation the row's React and a sync death; the APPLY_EFFECT run
    /// and the target dead, its death handed on with the attacker its killer. A second is passed over (0x007A1920); with
    /// no row, ints 1 and 0, Die and an unsync death (engine int 3 set).
    #[test]
    fn a_deathblow_kills_at_its_start_with_a_sync_death_effect() {
        let mut world = World::default();
        let attacker = creature(&mut world, "");
        let target = creature(&mut world, "keeper");
        let plain = creature(&mut world, "keeper");
        world.now = 5.0;
        let mut scripts = table();
        let mut f = Functions::new(&mut world);
        f.scripts = Some(&mut scripts);
        f.data = Some(&DeathRows);
        f.deathblow_death(attacker, target, 3);
        assert_eq!(f.log.first().map(String::as_str), Some("33"));
        f.deathblow_death(attacker, target, 3);
        f.deathblow_death(attacker, plain, 0);
        let o = world.get(target).unwrap();
        assert!(world.is_dead(target));
        assert_eq!(o.effects.len(), 1);
        let e = &o.effects[0];
        assert_eq!(
            (e.kind, e.duration_type, e.creator, e.ints.clone(), e.animation),
            (TYPE_DEATH, DURATION_DEATH, attacker, vec![3, 1], 321)
        );
        assert_eq!(death_shown(&world, target), Some((321, true)));
        assert_eq!(world.dying[0], (target, attacker, 5.0));
        let e = &world.get(plain).unwrap().effects[0];
        assert_eq!(
            (e.ints.clone(), e.animation, e.engine.ints.get(3)),
            (vec![1, 0], 250, Some(&1))
        );
        assert_eq!(death_shown(&world, plain), Some((250, false)));
        assert!(world.is_dead(plain));
        // A death effect kept from before the handler set engine int 3 (an older save): unsync by its int 1.
        let kept = creature(&mut world, "keeper");
        world.get_mut(kept).unwrap().effects.push(EffectData {
            kind: TYPE_DEATH,
            ints: vec![1],
            animation: 250,
            ..EffectData::default()
        });
        assert_eq!(death_shown(&world, kept), Some((250, false)));
    }

    /// SetIndividualImpactAOEEvent queues 1066 to OBJECT_SELF, to run the calling script within
    /// 150 ms (DAOLib dev/script_commands/aoe.md).
    /// A death effect on an immortal creature makes it mortal before it is prepared (0x0065CA20).
    #[test]
    fn a_death_effect_makes_an_immortal_creature_mortal() {
        let mut world = World::default();
        let killer = creature(&mut world, "");
        let victim = creature(&mut world, "keeper");
        crate::creature::set_immortal(&mut world, victim, 1);
        apply(&mut world, killer, victim, TYPE_DEATH, 3, 0.0);
        assert_eq!(crate::creature::is_immortal(&world, victim), 0);
        assert_eq!(world.get(victim).unwrap().state[crate::creature::HEALTH_MINIMUM], 0);
    }

    /// CREATURE_SPAWN_DEAD as 0x006BF710 reads it (lib-agent-2-spawndead.md, -deadpose.md): 1 dead
    /// by health and its own death effect, and a revive clears it; 2 one permanent SimulateDeath, not doubled on a
    /// second read; -1 every SimulateDeath off.
    #[test]
    fn creatures_placed_dead_or_playing_dead() {
        let mut world = World::default();
        let corpse = creature(&mut world, "pre200cr_dead_1");
        let faker = creature(&mut world, "faker");
        let set = |w: &mut World, o: u32, v: i32| _ = w.get_mut(o).unwrap().locals.ints.insert(SPAWN_DEAD.into(), v);
        set(&mut world, corpse, 1);
        set(&mut world, faker, 2);
        for o in [corpse, faker, faker] {
            Functions::new(&mut world).spawn_dead(o);
        }
        // Dead the ordinary way: its own death effect, so it dies as a death in play does.
        assert!(world.creature_dead(corpse) && !world.creature_dead(faker));
        assert!(world.dying.iter().any(|d| d.0 == corpse));
        let simulated = |w: &World| {
            w.get(faker)
                .unwrap()
                .effects
                .iter()
                .filter(|e| e.kind == TYPE_SIMULATE_DEATH && e.marks.get(SPAWNED_DEAD_MARK) == Some(&1))
                .count()
        };
        assert_eq!(simulated(&world), 1);
        set(&mut world, faker, -1);
        Functions::new(&mut world).spawn_dead(faker);
        assert_eq!(simulated(&world), 0);
        // Brought back: no longer placed dead.
        Functions::new(&mut world).set_property(corpse, crate::combat::HEALTH, crate::properties::CURRENT, 20.0);
        assert!(!world.creature_dead(corpse));
        assert_eq!(world.get(corpse).unwrap().locals.ints[SPAWN_DEAD], 0);
    }

    /// prj_base's row 3: 10 m/s, no acceleration.
    struct Projectiles;

    impl crate::game::Data for Projectiles {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table, column, row) {
                (1006, "InitialSpeed" | "TopSpeed", 3) => Some(10.0),
                (1006, "Acceleration", 3) => Some(0.0),
                _ => None,
            }
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// FireProjectile and FireHomingProjectile (objects.md): none for nType 0; a projectile that
    /// lands when its flight ends and sends ATTACK_IMPACT, or the custom event, to its event target
    /// alone; nothing without one.
    #[test]
    fn projectiles_fired_land_on_their_event_target() {
        use crate::combat::tests::call;
        use Value::{Int as I, Object as O};
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        let me = world.add(ObjectType::Placeable, "catapult", "c", area, [0.0; 3]);
        let v = |x: f32| Value::Float(x);
        let fire = |w: &mut World, kind: i32, target: u32| {
            let ops = vec![
                Op::Const(Value::Object(target)),
                Op::Const(Value::Int(0)),
                Op::Const(Value::Int(0)),
                Op::Const(v(0.0)),
                Op::Const(v(20.0)),
                Op::Const(v(0.0)),
                Op::Const(v(0.0)),
                Op::Const(v(0.0)),
                Op::Const(v(0.0)),
                Op::Const(Value::Int(kind)),
                Op::Action { command: 193, args: 6 },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = me;
            let mut f = Functions::new(w);
            f.data = Some(&Projectiles);
            machine.run(&script, &mut f).unwrap();
            match machine.stack() {
                [Value::Object(id)] => *id,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(fire(&mut world, 0, me), OBJECT_INVALID);
        // 20 m at 10 m/s: two seconds.
        let p = fire(&mut world, 3, me);
        assert_eq!(call(&mut world, me, 207, &[O(p)]), [I(256)]);
        // In no area (0x00679EA0 takes none).
        assert_eq!(world.get(p).unwrap().area, OBJECT_INVALID);
        assert_eq!(world.get(p).unwrap().position, [0.0; 3]);
        world.now = 1.0;
        assert!(world.next_due().is_none());
        // Frame by frame it arrives within a frame of the two seconds (ability.rs's `Flight`).
        world.now = 1.9;
        assert!(world.next_due().is_none());
        world.now = 2.05;
        let impact = world.next_due().unwrap().event;
        assert_eq!((impact.kind, impact.creator, impact.target), (29, p, me));
        assert_eq!(
            (impact.objects.as_slice(), impact.ints.as_slice()),
            (&[me][..], &[0, -1, 0][..])
        );
        assert_eq!(impact.locations[0].position, [0.0, 20.0, 0.0]);
        assert!(world.get(p).is_none());
        // No event target: nothing sent.
        fire(&mut world, 3, OBJECT_INVALID);
        world.now = 10.0;
        assert!(world.next_due().is_none());
        // A custom event in the default's place.
        let p = fire(&mut world, 3, me);
        let custom = call(&mut world, me, 106, &[I(1234)]);
        call(&mut world, me, 371, &[O(p), custom[0].clone()]);
        world.now = 20.0;
        let impact = world.next_due().unwrap().event;
        assert_eq!((impact.kind, impact.creator), (1234, p));
        // Homing: at the target where it stands, (0, 0, 0) its point.
        let target = world.add(ObjectType::Creature, "t", "t", area, [3.0, 4.0, 0.0]);
        let ops = vec![
            Op::Const(O(me)),
            Op::Const(I(0)),
            Op::Const(O(target)),
            Op::Const(v(0.0)),
            Op::Const(v(0.0)),
            Op::Const(v(0.0)),
            Op::Const(I(3)),
            Op::Action { command: 370, args: 5 },
            Op::Retn,
        ];
        let got = run(&mut world, me, ops);
        let [O(h)] = got[..] else { panic!("{got:?}") };
        assert_eq!(world.get(h).unwrap().projectile.as_ref().unwrap().target, target);
        world.now = 30.0;
        let impact = world.next_due().unwrap().event;
        assert_eq!(impact.locations[0].position, [3.0, 4.0, 0.0]);
    }

    #[test]
    fn an_individual_impact_runs_the_calling_script() {
        use crate::combat::tests::call;
        use Value::{Int as I, Object as O};
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        let me = world.add(ObjectType::Creature, "me", "me", area, [0.0; 3]);
        let them = world.add(ObjectType::Creature, "them", "them", area, [0.0; 3]);
        let l = Functions::new(&mut world).keep_location(crate::commands::Location {
            area,
            position: [1.0, 2.0, 3.0],
            facing: 0.0,
            orientation: None,
        });
        call(&mut world, me, 845, &[O(me), O(them), I(12), l, I(0)]);
        world.now = 0.15;
        let q = world.next_due().unwrap();
        assert_eq!((q.event.kind, q.event.creator, q.event.target), (1066, me, me));
        assert_eq!(q.event.ints, [12]);
        assert_eq!(q.event.objects, [me, them, area]);
        assert_eq!(q.event.floats, [1.0, 2.0, 3.0]);
        assert_eq!(
            (q.event.strings.as_slice(), q.script.as_deref()),
            (&["test".to_owned()][..], Some("test"))
        );
    }

    /// 845's due time is the world timer plus the delay (0x00A35B90): a negative delay is due at once while the time of
    /// day stays at or above 0, and carried into the next day (none here) when it does not.
    #[test]
    fn a_negative_individual_impact_delay_is_due_at_once_within_the_day() {
        use crate::combat::tests::call;
        use Value::{Int as I, Object as O};
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        let me = world.add(ObjectType::Creature, "me", "me", area, [0.0; 3]);
        let l = Functions::new(&mut world).keep_location(crate::commands::Location {
            area,
            position: [1.0, 2.0, 3.0],
            facing: 0.0,
            orientation: None,
        });
        let early = -2 * 150;
        call(&mut world, me, 845, &[O(me), O(me), I(12), l.clone(), I(early)]);
        assert_eq!(world.next_due().map(|q| q.event.kind), Some(1066));
        let (day, _) = world.world_timer();
        world.set_clocks(day, 0, 0.0);
        call(&mut world, me, 845, &[O(me), O(me), I(12), l, I(early)]);
        world.now += 1000.0;
        assert!(world.next_due().is_none());
    }

    /// Scripts by name, from a table.
    struct ScriptTable(std::collections::HashMap<String, Arc<Script>>);

    impl crate::events::Scripts for ScriptTable {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(name).cloned()
        }
    }

    /// APPLY_EFFECT and REMOVE_EFFECT are made by the CScriptEvent constructor (0x0069BAC0): creator OBJECT_INVALID,
    /// whoever the effect's creator is (0x0079FE90, 0x007A0840).
    #[test]
    fn the_apply_and_remove_events_carry_no_creator() {
        let mut world = World::default();
        let killer = creature(&mut world, "");
        let c = creature(&mut world, "ev");
        // PrintObject(GetEventCreator(GetCurrentEvent()), 0)
        let ev = Script::assemble(
            "ev",
            vec![
                Op::Const(Value::Int(0)),
                Op::Action { command: 108, args: 0 },
                Op::Action { command: 109, args: 1 },
                Op::Action { command: 3, args: 2 },
                Op::Retn,
            ],
        );
        let mut scripts = ScriptTable([("ev".to_owned(), Arc::new(ev))].into_iter().collect());
        let mut f = Functions::new(&mut world);
        f.scripts = Some(&mut scripts);
        let mut e = f.new_effect(TYPE_VISUAL_EFFECT, killer);
        e.id = 9;
        for kind in [EVENT_APPLY, EVENT_REMOVE] {
            f.log.clear();
            f.raise_effect_event(kind, c, &e);
            assert_eq!(f.log, [format!("{OBJECT_INVALID:x}")], "event {kind}");
        }
    }

    /// The death effect's apply removes the effects that are innate AND visual AND valid (0x00A64770 over the
    /// matchers of 0x007A137D-0x007A13D2): an invalid one stays.
    #[test]
    fn the_deaths_removal_leaves_an_invalid_innate_visual_effect() {
        let mut world = World::default();
        let killer = creature(&mut world, "");
        let c = creature(&mut world, "");
        let mut stale = held(TYPE_VISUAL_EFFECT, DURATION_INNATE, 0, c, 2);
        stale.invalid = true;
        world.get_mut(c).unwrap().effects = vec![held(TYPE_VISUAL_EFFECT, DURATION_INNATE, 0, c, 1), stale];
        Functions::new(&mut world).apply_death_natively(c, killer);
        assert_eq!(
            world.get(c).unwrap().effects.iter().map(|e| e.id).collect::<Vec<_>>(),
            [2]
        );
    }

    /// GetEffectsFlags adds the appearance's base flags (0x006A9000; the column DefaultEffectFlags, 0x00748434), for a
    /// creature only; the spawned-dead mark is not in the flags word.
    #[test]
    fn effects_flags_take_the_appearances_base_and_not_the_spawned_dead_mark() {
        struct Base;
        impl crate::game::Data for Base {
            fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
                (table == 2 && column == "DefaultEffectFlags" && row == 10).then_some(3)
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        let mut world = World::default();
        let c = creature(&mut world, "");
        world.get_mut(c).unwrap().appearance = 10;
        let mut stun = held(1014, 3, 0, c, 1);
        stun.flags = FLAG_DISABLE_SPELLS;
        world.get_mut(c).unwrap().effects = vec![stun];
        assert_eq!(effects_flags(&world, None, c), FLAG_DISABLE_SPELLS);
        assert_eq!(effects_flags(&world, Some(&Base), c), FLAG_DISABLE_SPELLS | 3);
        // Placed dead (CREATURE_SPAWN_DEAD 2): its SimulateDeath has the mark at index 4 and flags 0.
        let faker = creature(&mut world, "");
        world.get_mut(faker).unwrap().locals.ints.insert(SPAWN_DEAD.into(), 2);
        Functions::new(&mut world).spawn_dead(faker);
        let e = &world.get(faker).unwrap().effects[0];
        assert_eq!((e.kind, e.marks.get(4).copied()), (TYPE_SIMULATE_DEATH, Some(1)));
        assert_eq!(effects_flags(&world, None, faker), 0);
    }
}
