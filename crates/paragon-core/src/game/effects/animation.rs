//! The effect that owns its holder's animation, and the execute-effect command that plays it.
//!
//! Among a holder's effects one at a time owns its animation: the one of highest animation priority above 0, the later
//! of equals, a death ranking 999 over every other and a paralysis 998. What it owns is played by the holder's
//! execute-effect command (32), whose sub-action 51 shows the effect's pose for as long as the effect stands and plays
//! its way out when it goes; the creature's commands wait meanwhile.
//!
//! What this holds: nothing of its own. The top is found from the holder's list ([`top_animation_effect`]), with the
//! one mark the list keeps on an effect, [`EffectData::top_skipped`]: an effect listed invalid does not become the top
//! until the top is found again, when the list drops the top.
//!
//! What happens, in order:
//! 1. **An effect is applied** with an animation: an instant one becomes temporary for its clip, a temporary one is
//!    lengthened by it unless it loops, and an instant one of a type the holder lists already is refused
//!    ([`animate_effect`]); then it is queued as the execute-effect command where the holder has none, or
//!    where it is instant and outranks the top ([`execute_effect`]).
//! 2. **Each update** of a creature queues the command again for a valid top that has none ([`update_execute_effect`]),
//!    and a resume queues it for the top whatever it is ([`queue_top_execute_effect`]).
//! 3. **The command's sub-action** shows the top's pose: the row it starts with ([`effect_start_row`]), the clip's
//!    ability impacts ([`crate::animation::clip_events`]), the row it ends with when the effect is gone ([`pose_end_row`]); it ends once no
//!    effect is left to show ([`shows_an_effect`], [`end_execute_effect`]). The pose is the host's to play.
//! 4. **An effect is dropped** from the list: if it was the top, the top is found again ([`remove_effect`]).
//!
//! In the exe: `EffectList::AddEffect` 0x00A64900, `RemoveEffect` 0x00A64840 and `FindTopAnimationEffect` 0x00A64640;
//! `CGameEffect::GetAnimationPriority` 0x00A65380; `CCObject::QueueEffectAnimation` 0x006977C0 and `QueueExecuteEffect`
//! 0x00695F20; the pending-effect block of `CCCreature::Update` 0x006BE4B0; `CSSubActionHandler::ExecuteEffect`
//! 0x007AAC10; `CCObject::ReplayEffectAnimation` 0x006964D0.

mod pose;

pub use pose::{
    effect_start_row, has_pose_effect, pose_end_row, pose_exit_row, pose_start_row, shows_an_effect, top_effect,
    top_pose,
};
pub(in crate::game::effects) use pose::{first_tick_row, shows_dead};

use super::death::{DEATH_RAISED_MARK, STEP_DEATH_RAISED};
use super::{DURATION_DEATH, DURATION_INSTANT, DURATION_TEMPORARY, EffectData, EffectList, LAST_NATIVE};
use crate::game::Game;
use crate::game::commands::{CommandData, EXECUTE_EFFECT, SUBACTION_EXECUTE_EFFECT, Subaction, queue::Orders};
use crate::game::data_arrays::{Flag, Int, Lists, Object};
use crate::game::performing::PAUSE_ROW;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// EFFECT_TYPE_PARALYZE, a native type: its handler (0x007A05B0) sets the effect's priority (+0x38) to 998 and its
/// flags (+0x3C) to 0xFF; it plays no clip, the animation paused (DAOLib dev/ANIMATION.md, "Paralysis plays no clip").
pub const TYPE_PARALYZE: i32 = 8;
/// The priority the paralysis handler sets (`MOV dword ptr [ESI + 0x38], 0x3e6`, 0x007A05D0).
pub(crate) const PARALYZE_PRIORITY: i32 = 998;
/// The flags the paralysis handler sets (`MOV dword ptr [ESI + 0x3c], 0xff`, 0x007A05C9).
pub(super) const PARALYZE_FLAGS: i32 = 0xFF;
/// `CGameEffect::GetAnimationPriority` (0x00A65380) for duration type 6, and the death handler's own (0x007A1326).
pub(super) const DEATH_PRIORITY: i32 = 999;
/// `QueueNewCommand`'s override that asks commands.gda for the type's add behaviour (-1, `QueueCommand` 0x0073CD10 at
/// 0x0073CDF4).
const ADD_BY_THE_TABLE: i32 = -1;

/// An effect's animation priority, `CGameEffect::GetAnimationPriority` (0x00A65380): 999 for duration type 6 (DEATH,
/// 0x00A65380 `CMP`); 0 for a type of 12 and up with no animation (+0x34); else its +0x38 ([`EffectData::priority`]),
/// which the constructor reads from effects.gda's `Priority` for a type of 12 and up (0x00A650C0) and the native
/// handlers set: paralysis 998 (0x007A05D0), the death 999 (0x007A1326). The other handlers (types 1, 2, 4, 5, 6, 9,
/// 10, 11) write none (read: 0x007A1820's table and each handler), so a native type has 0.
pub fn animation_priority(e: &EffectData) -> i32 {
    if e.duration_type == DURATION_DEATH {
        return DEATH_PRIORITY;
    }
    if e.kind > LAST_NATIVE && e.animation == 0 {
        return 0;
    }
    e.priority
}

/// The creature's top effect as its `EffectList` keeps it (at creature +0x158, 0x004621C0): the effect of the highest
/// animation priority above 0, the latest of equals (`EffectList::FindTopAnimationEffect` 0x00A64640 scans from the
/// back and keeps the first it met; a new effect takes the top at a priority no lower). Every effect
/// `EffectsManager::AddEffect` (0x007A1920) is given is on the list (`EffectList::AddEffect` 0x00A64900, called
/// unconditionally at 0x007A19FA for a non-null effect), an invalid one too, but one invalid as it is listed is not
/// made the top (`JNZ` at 0x00A6492B: [`EffectData::top_skipped`], set by the listing, which this passes over). An
/// effect made invalid later counts: it stays the top until the top is removed (`EffectList::RemoveEffect` 0x00A64840
/// scans again only then, [`remove_effect`], and that scan tests no validity), so the callers that need a valid top
/// test it (`HasTopDeathEffect` 0x0079F4C0, `CCCreature::Update` 0x006BE70A). (`EffectsHolder::GetTopEffectAnimation`
/// 0x0079F240 and `GetTopEffectAnimationPriority` 0x0079F270 read its +0x34 and `GetAnimationPriority`; the holder's
/// slot 17 gives the list.)
pub fn top_animation_effect(effects: &EffectList) -> Option<&EffectData> {
    top_animation_index(effects).map(|at| &effects.list[at])
}

pub(super) fn top_animation_index(effects: &EffectList) -> Option<usize> {
    let mut top: Option<(usize, i32)> = None;
    for (at, e) in effects.list.iter().enumerate() {
        let p = animation_priority(e);
        if p > 0 && !e.top_skipped && top.is_none_or(|(_, q)| p >= q) {
            top = Some((at, p));
        }
    }
    top.map(|(at, _)| at)
}

/// `EffectList::RemoveEffect` (0x00A64840): the effect at `index` taken off the list; when it was the top, the top is
/// found again by `FindTopAnimationEffect` (0x00A64640), which passes over no invalid effect, so the ones the listing
/// skipped count again.
pub(crate) fn remove_effect(effects: &mut EffectList, index: usize) -> EffectData {
    let effect = &effects.list[index];
    let priority = animation_priority(effect);
    let was_top = !effect.top_skipped
        && priority > 0
        && !effects.list.iter().enumerate().rev().any(|(at, other)| {
            if at == index || other.top_skipped {
                return false;
            }
            let other_priority = animation_priority(other);
            other_priority > priority || (other_priority == priority && at > index)
        });
    let removed = effects.list.remove(index);
    if was_top {
        effects.list.iter_mut().for_each(|e| e.top_skipped = false);
    }
    removed
}

/// Whether the object has an ExecuteEffect current or queued (0x0073C650(0x20)).
fn has_execute_effect(o: &crate::game::commands::queue::Orders) -> bool {
    o.current
        .iter()
        .chain(o.commands.iter())
        .any(|c| c.kind == EXECUTE_EFFECT)
}

/// `CCObject::QueueExecuteEffect` (0x00695F20), which tests nothing itself: the data filled only for an INSTANT effect
/// (0x00695F71: int 1 the animation, int 2 the priority, object 1 the creator), then `QueueNewCommand(0x20, data, 1, 1,
/// 0, -1, 1)` (0x0073D000; `PUSH -1` at 0x00695FB0): in front, static, by the add behaviour commands.gda gives the type
/// (row 32: 2 in the install, `ClearAllCommands(1, 0)` first; its AddBehaviorSelf where an ExecuteEffect is under way).
fn effect_command(e: &EffectData) -> CommandData {
    let mut command = CommandData {
        kind: EXECUTE_EFFECT,
        is_static: true,
        ..CommandData::default()
    };
    if e.duration_type == DURATION_INSTANT {
        command.ints = vec![0, e.animation, animation_priority(e)];
        command.objects = vec![OBJECT_INVALID, e.creator];
    }
    command
}

/// The tail of `CCObject::ResumeEffects` (0x006978F0, 0x00697909 to 0x0069791F): the object's top effect (+0x158
/// through [`top_animation_effect`]), valid or not, queued as an ExecuteEffect (`QueueExecuteEffect` 0x00695F20); none,
/// nothing. Unlike the creature's update, it does not look for one queued already.
pub(super) fn queue_top_execute_effect(world: &mut World, object: u32) {
    let Some(top) = world.effects(object).and_then(top_animation_effect) else {
        return;
    };
    let command = effect_command(top);
    crate::game::commands::queue::queue_command_front(world, object, command, ADD_BY_THE_TABLE);
}

/// Part of `CCCreature::Update` (0x006BE4B0), its own queuing (0x006BE6FF-0x006BE720; read by lib-agent-2, DAOLib
/// 3d0afd0): a creature whose top effect is valid (+0x48 == 0) and that has no ExecuteEffect current or queued gets one
/// for it (0x00695F20). So a 32 ended while its effect still stands (SetActive(FALSE)'s ClearAllCommands(1, 1)) comes
/// back on the next update. The host calls it each frame for each creature it updates. Whether queued.
pub(crate) fn update_execute_effect(world: &mut World, creature: u32) -> bool {
    if world.get(creature).is_none_or(|o| o.kind != ObjectType::Creature) {
        return false;
    }
    let Some(o) = world.orders(creature) else {
        return false;
    };
    if o.current.as_ref().is_some_and(|c| c.kind == EXECUTE_EFFECT) {
        return false;
    }
    // 0x006BE706 the top there, 0x006BE70A `CMP [EBX+0x48], 0; JNZ` valid, then 0x006BE714 `0x0073C650(0x20)`.
    let Some(top) = world
        .effects(creature)
        .and_then(top_animation_effect)
        .filter(|t| !t.invalid)
    else {
        return false;
    };
    if o.commands.iter().any(|c| c.kind == EXECUTE_EFFECT) {
        return false;
    }
    let command = effect_command(top);
    crate::game::commands::queue::queue_command_front(world, creature, command, ADD_BY_THE_TABLE);
    true
}

/// `CCObject::IsAnimationLooping` (0x00695390) of an object in the world, with the tables `data`: [`animation_loops`]'s
/// rule, for a caller that holds the world only to read it. An object with a model asks its body's trees
/// ([`crate::animation::playing::PlayingRows::trees`], none while it has no body: the host's to answer, an empty set
/// with the install's files); one with none the table's `Type` bit (0x006953A6).
pub fn object_animation_loops(world: &World, data: &dyn Data, object: u32, row: i32) -> bool {
    let trees = world.get(object).zip(world.model_state(object)).map(|_| {
        world.playing_rows(object).map_or(
            &*crate::animation::trees::NO_TREES,
            crate::animation::playing::PlayingRows::trees,
        )
    });
    crate::animation::body_animation_loops(data, trees, row)
}

/// Whether the clip an animation row plays on a creature loops (`CCObject::IsAnimationLooping` 0x00695390): the
/// creature's `AnimBase::IsAnimationLooping` ([`crate::animation::is_animation_looping`]) over what its model says of
/// the clip; an object with no animation base (0x006953A6) takes the table's `Type` bit alone, as that function does
/// with no model.
pub fn animation_loops(world: &World, tables: &dyn Data, creature: u32, row: i32) -> bool {
    object_animation_loops(world, tables, creature, row)
}

/// `CCObject::ReplayEffectAnimation(playPause)` (0x006964D0), as a conversation's or a cut's release runs it
/// (0x007F2B22): the row it plays on the creature at once (`vfunction45(row, 1.0, -1.0)` then `SetNextAnimation`; blend
/// -1.0 is the weight set at once, DAOLib dev/ANIMATION.md), if any. The top effect's animation
/// (`EffectsHolder::GetTopEffectAnimation` 0x0079F240, its +0x34) followed along TransitionTo
/// (`GdaTables::GetAnimTransitionTo`) until a looping row ([`animation_loops`], 0x00695390), at most five steps, and
/// played only if it ends on one; with no top effect animation, the pause (1) where `play_pause` is set, else nothing.
pub(crate) fn replay_effect_animation(
    world: &World,
    tables: &dyn Data,
    creature: u32,
    play_pause: bool,
) -> Option<i32> {
    let mut row = top_animation_effect(world.effects(creature)?).map_or(0, |e| e.animation);
    if row == 0 {
        return play_pause.then_some(crate::game::performing::PAUSE_ROW);
    }
    let transition = |r: i32| crate::game::performing::row_transition(tables, r);
    let mut loops = animation_loops(world, tables, creature, row);
    for _ in 0..5 {
        if loops {
            break;
        }
        row = transition(row);
        loops = animation_loops(world, tables, creature, row);
    }
    (row != 0 && loops).then_some(row)
}

/// The holder's slot 0x1C, `CCObject::QueueEffectAnimation` (0x006977C0): an effect whose animation priority
/// ([`animation_priority`]) is above 0 queues ExecuteEffect (`CCObject::QueueExecuteEffect` 0x00695F20) where the
/// creature has none current or queued (0x0073C650(0x20)), or where the effect is INSTANT (+0x28 == 1) and ranks with
/// or above the creature's top effect (creature +0x158 through 0x004621C0, compared at 0x006977E9-0x006977FA). An
/// object with no effects list at +0xE8 of the holder (the object's +0x158, 0x006977C3) queues nothing, but every
/// CCObject makes one (`CCObject::CCObject` 0x00699A13), so any object queues one, a placeable too. QueueExecuteEffect
/// fills the command's data only for an INSTANT effect (0x00695F71): int 1 its animation (0x00A53690), int 2 its
/// priority, object 1 its creator (+0x40). It queues by `QueueNewCommand(0x20, data, 1, 1, 0, -1, 1)` (0x0073D000): at
/// the front, static, not the player's, by commands.gda's add behaviour (2), so `ClearAllCommands(1, 0)` first: the
/// queued commands not static dropped silently, the one under way ended CLEARED unless static (DAOLib dev/COMBAT.md,
/// "Queuing it clears the queue"). So an Overwhelm's caster, whose impact applies EFFECT_TYPE_OVERWHELMING to itself,
/// ends its UseAbility COMMAND_FAILED_COMMAND_CLEARED, as vanilla's does.
pub(super) fn execute_effect(game: &mut Game<'_>, target: u32, e: &EffectData) {
    let priority = animation_priority(e);
    if priority <= 0 {
        return;
    }
    // Every `CCObject` has the effects list (made in `CCObject::CCObject`, 0x00699A13), so a placeable queues the
    // command too.
    let (Some(o), Some(effects)) = (game.world.orders(target), game.world.effects(target)) else {
        return;
    };
    if has_execute_effect(o)
        && !(e.duration_type == DURATION_INSTANT
            && top_animation_effect(effects).is_some_and(|top| priority >= animation_priority(top)))
    {
        return;
    }
    crate::game::commands::queue::queue_command_front(game.world, target, effect_command(e), ADD_BY_THE_TABLE);
}

/// What the apply (0x007A0E30, at 0x007A11DC..0x007A1225, after the APPLY_EFFECT script has run; DAOLib dev/COMBAT.md,
/// "An instant effect with an animation becomes temporary") does to an effect of a creature that shows an animation
/// (its row's priority above 0): an INSTANT one becomes TEMPORARY, its duration the animation's clip in the target's
/// own tree (the script's is ignored), and is dropped as invalid when the target already holds an effect of its type.
/// Returns false for the dropped. A TEMPORARY effect is lengthened by its clip too, unless the clip loops (the script's
/// 0.5 s knockdown played its get-up at 1.85 s in Eluvian: 0.5 + the human's 1.37; the test is [`animation_loops`],
/// 0x00695390; DAOLib ANIMATION.md, #132). Where the host gives no clip lengths the clip is 0. An effect applied again,
/// on the list already, is lengthened again: the manager adds the clip to the duration (+0x2C, 0x007A1203) and leaves
/// the elapsed time, so its end moves by the clip.
///
/// The exe's branch asks any holder that has an animation base (`holder->GetAnimation()`), a placeable too; a creature
/// alone is taken here because no effect that reaches the branch is given to another kind. The engine's own types
/// (1 to 11 with a handler: the death effect, whose row has a clip and priority 999, among them) return through their
/// handlers before it (`if (type - 1 <= 10 && applyHandlers[type])`, the dispatch ahead of the sync test), so a
/// placeable's death effect never comes here, and the table's other rows with a clip and a priority above 0 are
/// creatures' effects (the 2026-12-04 census of effects.gda).
pub(super) fn animate_effect(world: &World, tables: &dyn Data, target: u32, e: &mut EffectData) -> bool {
    let Some(o) = world.get(target) else {
        return true;
    };
    if o.kind != ObjectType::Creature || e.animation <= 0 {
        return true;
    }
    let priority = animation_priority(e); // 0x007A11DE
    if priority <= 0 {
        return true;
    }
    let instant = e.duration_type == DURATION_INSTANT;
    let lengthened = e.duration_type == DURATION_TEMPORARY && !animation_loops(world, tables, target, e.animation);
    if !instant && !lengthened {
        return true;
    }
    if instant
        && world
            .effects(target)
            .is_some_and(|effects| super::queries::has_effect_of_type(effects, e.kind))
    {
        return false;
    }
    let gender = crate::world::creature::appearance::gender(world.creature(target));
    // The clip's length in whole milliseconds, as `CCObject::AnimationLength` (0x00694E50) -> `GetNodeLengthById`
    // (0x00A5F7A0) answers it: -1000 ms for a named row absent from the creature's tree.
    let clip_ms = world.model_state(target).map_or(0, |m| {
        let own_seconds = tables.animation_length(m.appearance, gender, e.animation);
        let has_anim_name = !crate::animation::rows::name_or_empty(tables, e.animation).is_empty();
        crate::animation::get_node_length_by_id(e.animation, own_seconds, has_anim_name)
    });
    if instant {
        e.duration_type = DURATION_TEMPORARY;
        e.duration_ms = clip_ms;
    } else {
        e.duration_ms += clip_ms;
    }
    true
}

/// EFFECT_TYPE_KNOCKDOWN (effects.gda 1014, Animation 148).
pub const EFFECT_KNOCKDOWN: i32 = 1014;

/// The sub-action 51 of a creature's ExecuteEffect as a save keeps it (`SubAction::Write` 0x00743C70), made of the
/// effect it shows: `CSSubActionHandler::ExecuteEffect` (0x007AAC10, `CSSubActionHandler.cpp:3952-3958`) writes int 0
/// the type, int 5 the ability, object 2 `SyncPartner` (0x0079F510), object 3 the creator, flag 1 set in the death
/// branch once `DEATH_RAISED_MARK` (effect flag 3) is set, and flag 3 `CGameEffect::IsSync` (0x00A653D0).
fn effect_subaction(holder: u32, shown: &EffectData, is_sync: bool) -> Subaction {
    // A save's none (the engine's invalid id), not the script world's.
    let none = u32::MAX;
    let raised = shown.duration_type == DURATION_DEATH && shown.engine.get(DEATH_RAISED_MARK) == 1;
    Subaction {
        kind: SUBACTION_EXECUTE_EFFECT,
        data: Lists {
            ints: vec![shown.kind, 0, 0, 0, 0, shown.ability],
            flags: vec![0, i32::from(raised), 0, i32::from(is_sync)],
            objects: vec![none, none, super::sync_pair::partner(holder, shown), shown.creator],
            ..Lists::default()
        }
        .into(),
        ..Subaction::default()
    }
}

/// A fresh sub-action for the creature's top effect, or none if there is no effect to show.
#[cfg(test)]
pub(crate) fn execute_effect_subaction(world: &World, object: u32) -> Option<crate::game::commands::Subaction> {
    top_animation_effect(world.effects(object)?)
        .map(|shown| effect_subaction(object, shown, super::sync_pair::is_sync(&crate::game::NoTables, shown)))
}

/// Whether the creature's command under way is ExecuteEffect (32), its sub-action 51 still on the list (a finished 32
/// waits for its next step's end: `World::under_way`).
pub fn executing_effect(world: &World, object: u32) -> bool {
    world.orders(object).is_some_and(effect_command_running)
}

/// Whether the current command is an ExecuteEffect with sub-actions still to run.
pub fn effect_command_running(orders: &Orders) -> bool {
    !orders.sub_actions.is_empty() && orders.current.as_ref().is_some_and(|c| c.kind == EXECUTE_EFFECT)
}

/// The pending-effect block of a creature's update (`CCCreature::Update` 0x006BE6FF-0x006BE76F), at its turn: a 32
/// queued for a standing top effect where it has none ([`update_execute_effect`]), only at the creature's own update
/// (its turn, `crate::world_update::turn_of`); then [`death_hold`]. `playing` is the creature's playing animation row
/// (`CCObject::GetPlayingAnimation` 0x006956B0), the host's.
pub(crate) fn pending_effect(world: &mut World, object: u32, data: &dyn Data, playing: Option<i32>) {
    update_execute_effect(world, object);
    death_hold(world, object, data, playing);
}

/// A 32 first in a queue with nothing under way begun, as `CCObject::StepCommands` (0x0073D320) begins the next
/// command, where `carry_out` has not (a creature it passed by in its step), for an active object only (the step's
/// head, `JZ 0x0073d44f` on the byte +0x2C5). Whether it began one.
pub fn begin_execute_effect(world: &mut World, object: u32) -> bool {
    let next = world.activity(object).is_some_and(|a| a.active)
        && world
            .orders(object)
            .filter(|o| o.current.is_none())
            .and_then(|o| o.commands.front())
            .is_some_and(|c| c.kind == EXECUTE_EFFECT);
    if next {
        // An ExecuteEffect's start (`Commands::ExecuteEffectStart` 0x00742B70) reads no table.
        world.start_next(object, &crate::game::NoTables);
    }
    next
}

/// [`pending_effect`] then [`begin_execute_effect`]: a creature's update and its step for its 32, as a test runs them.
#[cfg(test)]
pub(crate) fn start_execute_effect(
    world: &mut World,
    object: u32,
    data: &dyn crate::world::game::Data,
    playing: Option<i32>,
) -> bool {
    if crate::frame::turn_of(world, object).is_some() {
        pending_effect(world, object, data, playing);
    }
    begin_execute_effect(world, object)
}
/// The rest of the update's pending-effect block (`CCCreature::Update` 0x006BE725-0x006BE76F), after the queueing: with
/// a valid top effect (+0x48 == 0) that is of the death duration (`SEffectsHolder::HasTopDeathEffect(0)` 0x0079F4A0), a
/// creature whose health (slot 0x120) is still above 0 while its playing animation (`GetPlayingAnimation` 0x006956B0)
/// is not the pause (row 1) and loops (`CCObject::IsAnimationLooping` 0x00695390) has its health set to 0 with the flag
/// 1 (`SetCurrentHealth` 0x006A7DD0, slot 0x124: `CCCreatureStats::SetCurrent(7, 0, 1)`), so the health handler applies
/// the death as a fall to 0 does. A heal that landed after the death effect, or an effect order that left the health
/// up, is put right at the creature's next update. Whether it was.
pub(crate) fn death_hold(world: &mut World, object: u32, data: &dyn Data, playing: Option<i32>) -> bool {
    // 0x006BE729 `CALL SEffectsHolder::HasTopDeathEffect(0)`, 0x006BE730 `JZ`; 0x006BE73C slot 0x120 (the health),
    // 0x006BE740 `JLE`; 0x006BE749 `CMP EAX, 0x1; JZ` (the playing animation the pause); 0x006BE758
    // `CALL CCObject::IsAnimationLooping`, 0x006BE75F `JZ`; 0x006BE769 `PUSH 0x1; PUSH 0x0; CALL [EAX+0x124]`.
    let Some(row) = playing.filter(|&r| r != crate::game::performing::PAUSE_ROW) else {
        return false;
    };
    if world.health_of(object) <= 0 {
        return false;
    }
    if !world
        .effects(object)
        .is_some_and(|e| super::death::has_top_death_effect(e, false))
    {
        return false;
    }
    if !object_animation_loops(world, data, object, row) {
        return false;
    }
    let mut game = crate::game::Game::new(world, data, None);
    crate::world::creature::life::set_property(
        &mut game,
        object,
        crate::game::combat::HEALTH,
        crate::world::properties::CURRENT,
        0.0,
    );
    true
}

/// The 32 under way has its sub-action 51 done (it answers 1): the command ends in success at the creature's next step
/// (`World::complete`; `Commands::ExecuteEffectEnd` 0x00747250, then `Commands::EndShared` 0x00746900: its
/// COMMAND_COMPLETE and the cast record's reset, 0x00695420, in the world's end, over `tables`). Whether it was under
/// way.
pub fn end_execute_effect(world: &mut World, tables: &dyn Data, object: u32) -> bool {
    if !executing_effect(world, object) {
        return false;
    }
    world.complete(tables, object, crate::game::commands::SUCCESSFUL);
    true
}

/// The running or restored sub-action 51 for the current effect. Flag 0 restarts a death
/// on its next tick (0x007AAC10), so the old step cannot supply its timing or DEATH mark.
pub(super) fn kept_effect_step<'a>(orders: &'a Orders, effect: &EffectData) -> Option<&'a Subaction> {
    if !effect_command_running(orders) {
        return None;
    }
    orders.sub_actions.kept_effect().filter(|s| {
        s.data.ints().first() == Some(&effect.kind)
            && (effect.duration_type != DURATION_DEATH || s.data.get(Flag::at(0)) != 1)
    })
}

/// The sub-action 51 of a creature's ExecuteEffect under way. The handler keeps its record while the same effect shows
/// (it writes the record only for an effect of another type than int 0: 0x007AAC10), so a record a load put back and
/// the performer has not taken up stands; else it is made of the effect shown ([`effect_subaction`]). A running
/// death saves the command's duration and elapsed grants without consulting the world clock.
pub fn executing_effect_subactions(world: &World, object: u32) -> Option<Vec<crate::game::commands::Subaction>> {
    // An inactive creature's update and steps do not run (`CCCreature::Update` 0x006BE4B0 returns at once when +0x2C5
    // is 0, 0x006BE4D9, before the effects' update that queues ExecuteEffect, 0x006BE6FF to 0x006BE70A, and before
    // `StepCommands`): its 32 stands queued, as the game's file has it, and is not begun here.
    if !world.activity(object)?.active {
        return None;
    }
    let shown = top_animation_effect(world.effects(object)?)?;
    let orders = world.orders(object)?;
    if let Some(step) = orders.sub_actions.kept_effect()
        && step.data.ints().get(2).copied().unwrap_or_default() > animation_priority(shown)
    {
        // An instant clip outranks the listed effect. Save the actual running step and its deadline.
        return None;
    }
    if shown.duration_type == DURATION_DEATH {
        // Preserve every field, including delay and the actor's running time. An unstarted
        // step must also remain unstarted when loaded.
        return None;
    }
    // No tables are handed here: with none, only a death's own sync mark answers (`CGameEffect::IsSync` 0x00A653D0).
    let step = kept_effect_step(orders, shown)
        .cloned()
        .unwrap_or_else(|| effect_subaction(object, shown, super::sync_pair::is_sync(&crate::game::NoTables, shown)));
    Some(vec![step])
}

/// The row `CSSubActionHandler::ExecuteEffect` (0x007AAC10) plays on the half of a broken sync pair that did not make
/// it (`partner == creator ? 1 : 0x107`, `Game/CSSubActionHandler.cpp:3930` and `:3941`); its name in the Animations
/// table is not read here.
const SYNC_RESTORE_ROW: i32 = 0x107;
/// The blend rate of ExecuteEffect's restore plays (`Play(row, 1.0, 2.5, false)`, `Game/CSSubActionHandler.cpp:3931`).
const RESTORE_BLEND: f32 = 2.5;

/// Part of `CSSubActionHandler::ExecuteEffect` (0x007AAC10): the change of the effect it shows
/// (`Game/CSSubActionHandler.cpp:3919-3995`), at the tick that finds a top animation effect of another type than its
/// record's int 0, or its record's flag 0 set. Where the record shows a sync pair (flag 3), the pair is broken up by
/// the record, as the effects that made it may already be gone: each half's effects of the pair's ability and creator
/// removed, the partner played its restore row and the holder's next row made it, each unbound (`partnerId = -1`) and
/// eased back (`ReverseIfPositive`). The record is then made of the new effect (its partner, creator, ability and sync
/// flag); a new effect that is not sync lets the holder's pair go (`ReverseIfPositive`, `StopPartnerRate`); a
/// paralysis plays the next row, any other animation binds a sync holder to its partner and writes the maker's record
/// side. The host plays the new pose. Deaths instead start and count time in [`run_death`].
/// A tick with no top effect, or one of lower priority, leaves the record alone.
pub(crate) fn show_top_effect(game: &mut Game<'_>, holder: u32) {
    let Some(orders) = game.world.orders(holder).filter(|o| effect_command_running(o)) else {
        return;
    };
    let Some(effect) = game.world.effects(holder).and_then(top_animation_effect) else {
        return;
    };
    // A death starts only on a grant to sub-action 51.
    let prior = orders.sub_actions.kept_effect();
    if effect.duration_type == DURATION_DEATH || !changes_effect(prior, effect) {
        return;
    }
    let previous = previous_effect(prior);
    let step = change_effect(game, holder, previous);
    if let Some(orders) = game.world.orders_mut(holder) {
        orders.sub_actions.remember_effect(step);
    }
}

fn changes_effect(prior: Option<&Subaction>, effect: &EffectData) -> bool {
    prior.is_none_or(|s| {
        animation_priority(effect) >= s.data.ints().get(2).copied().unwrap_or(0)
            && (s.data.ints().first() != Some(&effect.kind) || s.data.is_flag_set(0))
    })
}

/// The previous pose may own the controller or pause state even after its effect has been removed.
struct PreviousEffect {
    kind: i32,
    pair: Option<(u32, u32, i32)>,
    manual: bool,
}

fn previous_effect(prior: Option<&Subaction>) -> PreviousEffect {
    let kind = prior.map_or(0, |s| s.data.ints().first().copied().unwrap_or(0));
    let pair = prior.filter(|s| s.data.is_flag_set(3)).map(|s| {
        (
            s.data.get(Object::at(2)),
            s.data.get(Object::at(3)),
            s.data.get(Int::at(5)),
        )
    });
    PreviousEffect {
        kind,
        pair,
        manual: prior.is_some_and(|s| s.data.get(Flag::at(5)) == 1),
    }
}

fn change_effect(game: &mut Game<'_>, holder: u32, previous: PreviousEffect) -> Subaction {
    use crate::animation::sync_align;
    use crate::game::{effects::sync_pair, sync};
    let effect = game.world.effects(holder).and_then(top_animation_effect).unwrap();
    let kind = effect.kind;
    let row = effect.animation;
    let pair = sync_pair::is_sync(game.tables, effect);
    let disables_physics = effect.disables_physics();
    let took_controller = effect.took(sync_pair::Taken::Controller);
    let mut step = effect_subaction(holder, effect, pair);
    let keep_manual = previous.manual && disables_physics;
    if keep_manual {
        step.data.set_flag(5, 1);
    }
    let mut next = game
        .world
        .playing_rows(holder)
        .map_or(PAUSE_ROW, crate::animation::playing::PlayingRows::next);
    if let Some((other, creator, ability)) = previous.pair {
        for id in [other, holder] {
            if game.world.creature(id).is_none() {
                continue;
            }
            super::remove_effects_where(game, id, |e| e.ability == ability && e.creator == creator);
            if id == other {
                restore_pose(game, id, if other == creator { PAUSE_ROW } else { SYNC_RESTORE_ROW });
            } else {
                next = if other == creator { SYNC_RESTORE_ROW } else { PAUSE_ROW };
            }
            if let Some(align) = game.world.sync_align_mut(id) {
                align.bound = None;
            }
            sync_align::reverse_if_positive(game.world, id);
        }
    }
    if !pair {
        sync_align::reverse_if_positive(game.world, holder);
        sync_align::stop_partner_rate(game.world, holder);
    }
    // ExecuteEffect (0x007AAFB0): release the old pose's controller before the new pose starts.
    if previous.manual && !keep_manual {
        release_manual_placement(game.world, game.tables, holder);
    }
    if previous.kind == TYPE_PARALYZE {
        crate::world::creature::setters::set_animation_paused(game.world, holder, false);
    }
    if kind == TYPE_PARALYZE {
        crate::world::creature::setters::set_animation_paused(game.world, holder, true);
        restore_pose(game, holder, next);
    } else if row != 0 {
        sync::sync_effect_shown(game.world, game.tables, holder, kind);
        if !object_animation_loops(game.world, game.tables, holder, row) {
            sync::sync_effect_record(game.world, game.tables, holder, kind);
            if took_controller {
                step.data.set_flag(5, 1);
            } else if disables_physics && !previous.manual && game.world.creature(holder).is_some() {
                step.data.set_flag(5, 1);
                crate::game::combat::deathblow::adjust_controller_interaction_count(game.world, holder, false);
                if let Some(place) = game.world.place_mut(holder) {
                    place.placement.manual = true;
                }
            }
        }
    }
    step
}

/// ExecuteEffect (0x007AB30B, 0x007AB40A) starts a death on the actor's turn and keeps enforcing 0 health and the Dead
/// (row 3) clip guards on every subsequent tick while a valid `DURATION_DEATH` effect remains on top.
/// RunCurrentCommand has counted this grant already. A new clip gets its full
/// duration, and a loaded one keeps the time counted before the save.
pub(crate) fn run_death(game: &mut Game<'_>, holder: u32, entry: &mut crate::game::carry_out::Entry) -> bool {
    use crate::game::carry_out::SubAction;
    let Some(effect_changes) = game.world.effects(holder).and_then(|listed| {
        let e = top_animation_effect(listed)?;
        if e.duration_type != DURATION_DEATH || e.invalid {
            return None;
        }
        let SubAction::ExecuteEffect { kept } = &entry.action else {
            return None;
        };
        let p = animation_priority(e);
        if kept
            .as_deref()
            .is_some_and(|s| p < s.data.ints().get(2).copied().unwrap_or(0))
        {
            return None;
        }
        Some(changes_effect(kept.as_deref(), e))
    }) else {
        return false;
    };
    let SubAction::ExecuteEffect { kept } = &mut entry.action else {
        return false;
    };
    if effect_changes {
        let step = change_effect(game, holder, previous_effect(kept.as_deref()));
        let current = game
            .world
            .playing_rows(holder)
            .map_or(PAUSE_ROW, crate::animation::playing::PlayingRows::next);
        let ms = super::death::death_step(game.world, game.tables, holder, current).map_or(0, |(_, _, length)| length);
        entry.length_ms = entry.spent_ms.saturating_add(ms);
        *kept = Some(Box::new(step));
    }
    let Some(step) = kept.as_mut() else {
        return false;
    };
    step.elapsed_ms = entry.spent_ms;
    step.length_ms = entry.length_ms;
    // ExecuteEffect writes health and enforces the Dead (3) guards before checking RemainingMs, on every tick.
    super::death::drop_dying_health(game, holder);
    if let Some(playing) = game
        .world
        .playing_rows(holder)
        .map(crate::animation::playing::PlayingRows::current)
        && super::death::execute_effect_holds_dead(game.world, game.tables, holder, playing)
    {
        crate::animation::play::played(
            game.world,
            game.tables,
            holder,
            super::death::DEAD,
            1.0,
            crate::game::performing::BLEND_CODE_FIFTH,
            true,
        );
    }
    // Synchronize DEATH_RAISED_MARK (effect flag 3) and STEP_DEATH_RAISED (sub-action flag 1) per 0x007AAC10:4081-4092.
    let marked = game
        .world
        .effects(holder)
        .and_then(top_animation_effect)
        .is_some_and(|e| e.engine.get(DEATH_RAISED_MARK) == 1);
    if marked {
        step.data.set(STEP_DEATH_RAISED, 1);
    }
    let dead = step.data.get(STEP_DEATH_RAISED) == 1;
    let mark_top = |world: &mut World| {
        if let Some(listed) = world.effects_mut(holder)
            && let Some(at) = top_animation_index(listed)
        {
            listed.list[at].engine.set(DEATH_RAISED_MARK, 1);
        }
    };
    if dead {
        mark_top(game.world);
    }
    if !dead && entry.spent_ms >= entry.length_ms {
        step.data.set(STEP_DEATH_RAISED, 1);
        mark_top(game.world);
        super::death::finish_death(game, holder);
    }
    true
}

/// The restore `Play(row, 1.0, 2.5, false)` of `CSSubActionHandler::ExecuteEffect` (0x007AAC10: on a broken pair's
/// partner, and on the holder of a paralysis; `Game/CSSubActionHandler.cpp:3931`, `:3982`):
/// [`crate::animation::play::played`], its fourth argument 0 (the pair is let go by the caller).
fn restore_pose(game: &mut Game<'_>, object: u32, row: i32) {
    crate::animation::play::played(game.world, game.tables, object, row, 1.0, RESTORE_BLEND, false);
}

/// How sub-action 51's first tick plays the row of the effect `e` it takes up (`CSSubActionHandler::ExecuteEffect`
/// 0x007AAC10, `Game/CSSubActionHandler.cpp:4012-4048`): a looping row first (`IsAnimationLooping` 0x00695390), then the
/// effect's flag 0 ([`super::death::DEATH_HELD_MARK`]), then a `sync` one (its int 3 clear) placed, then the appearance
/// 0x4E29's short blend (the appearance record's word +0x58, as the paperdoll reads it), else the plain play.
pub(in crate::game::effects) fn first_tick_play(
    world: &World,
    data: &dyn Data,
    holder: u32,
    e: &EffectData,
    row: i32,
    sync: bool,
) -> super::death::DeathPlay {
    use super::death::DeathPlay;
    /// `cmp ax, 0x4E29` at 0x007AB1FA.
    const SHORT_BLEND_APPEARANCE: i32 = 0x4E29;
    if object_animation_loops(world, data, holder, row) {
        DeathPlay::Loop
    } else if e.engine.get(super::death::DEATH_HELD_MARK) != 0 {
        DeathPlay::Held
    } else if sync {
        DeathPlay::Sync
    } else if world
        .model_state(holder)
        .is_some_and(|m| m.appearance == SHORT_BLEND_APPEARANCE)
    {
        DeathPlay::OnceShort
    } else {
        DeathPlay::Once
    }
}

/// Sub-action 51's first tick's play of `row` for the holder's shown effect of `kind`
/// (`CSSubActionHandler::ExecuteEffect` 0x007AAC10, `Game/CSSubActionHandler.cpp:4012-4048`), each through the
/// creature's one play ([`crate::animation::play::played`]): a loop at the code -2.0 with its fourth argument, the step
/// 0 (`durationMs = 0`); with the effect's flag 0 set nothing, the flag cleared, the step the row's
/// (`AnimationStepLength` 0x006957A0); a sync one placed (`PlayEffectOneShotPlaced` 0x007A7290:
/// [`crate::game::sync::play_clip_timed`] with [`crate::game::sync::play_effect_one_shot_placed`]'s record); any other
/// timed by its step and played at 2.5, or at the code -3.0 for the appearance 0x4E29, its fourth argument 0. Answers
/// the step's milliseconds (`durationMs - elapsedMs`).
pub fn play_first_tick(
    world: &mut World,
    data: &dyn Data,
    holder: u32,
    kind: i32,
    row: i32,
    play: super::death::DeathPlay,
) -> i32 {
    use super::death::DeathPlay;
    use crate::animation::play::played;
    use crate::game::performing::{BLEND_CODE_FIFTH, BLEND_CODE_TWENTIETH};
    let shown = |world: &World| world.effects(holder)?.valid().find(|e| e.kind == kind).cloned();
    match play {
        DeathPlay::Loop => {
            played(world, data, holder, row, 1.0, BLEND_CODE_FIFTH, true);
            0
        }
        DeathPlay::Held => {
            if let Some(e) = world
                .effects_mut(holder)
                .and_then(|o| o.valid_mut().find(|e| e.kind == kind))
            {
                e.engine.set(super::death::DEATH_HELD_MARK, 0);
            }
            data.animation_step_length(world, holder, row)
        }
        DeathPlay::Sync => {
            let placed = shown(world)
                .and_then(|e| crate::game::sync::play_effect_one_shot_placed(world, data, holder, &e))
                .unwrap_or_else(|| None.into());
            crate::game::sync::play_clip_timed(world, data, holder, row, placed)
        }
        DeathPlay::Once | DeathPlay::OnceShort => {
            let ms = data.animation_step_length(world, holder, row);
            // The floats 0x00B03B08 (2.5) and 0x00AF553C (-3.0).
            let blend = if play == DeathPlay::Once {
                2.5
            } else {
                BLEND_CODE_TWENTIETH
            };
            played(world, data, holder, row, 1.0, blend, false);
            ms
        }
    }
}

/// Sub-action 51's first tick of the holder's top effect `kind` showing `row` ([`play_first_tick`], how by
/// [`first_tick_play`], its sync test the effect's int 3, `GetInteger(3)` at 0x007AB1A5); none where the holder shows no
/// valid effect of the kind. Answers the step's milliseconds.
pub fn effect_first_tick(world: &mut World, data: &dyn Data, holder: u32, kind: i32, row: i32) -> Option<i32> {
    let e = world.effects(holder)?.valid().find(|e| e.kind == kind)?;
    let play = first_tick_play(world, data, holder, e, row, !crate::game::sync::dont_interpolate(e));
    Some(play_first_tick(world, data, holder, kind, row, play))
}

/// Part of `CSSubActionHandler::ExecuteEffect` (0x007AAC10, 0x007AB5D8..0x007AB7F0): a command with no
/// matching effect left plays its instant clip or the way out of the pose it showed. The runner counts the
/// creature's own milliseconds before this call. A loop or a spent step finishes the sub-action immediately.
pub(crate) fn effect_exit_step(world: &mut World, data: &dyn Data, holder: u32, step: &mut Subaction) -> bool {
    let priority = step.data.ints().get(2).copied().unwrap_or_default();
    if world
        .effects(holder)
        .and_then(top_animation_effect)
        .is_some_and(|e| animation_priority(e) >= priority)
    {
        return false;
    }
    let started = step.data.is_flag_set(0);
    if priority > 0 {
        if !started {
            let row = step.data.ints().get(1).copied().unwrap_or_default();
            let creator = step.data.objects().get(1).copied().unwrap_or(OBJECT_INVALID);
            play_once(world, data, holder, step, row, creator, false);
        }
        return step.elapsed_ms >= step.length_ms;
    }
    let kind = step.data.ints().first().copied().unwrap_or_default();
    if kind == 0 {
        return true;
    }
    let paralysis = kind == TYPE_PARALYZE;
    if paralysis {
        crate::world::creature::setters::set_animation_paused(world, holder, false);
    }
    let mut checks = step.data.ints().get(4).copied().unwrap_or_default();
    // Integer 4 starts at three and is decremented on the first tick too. A pair still separating gets
    // two more chances to switch to 0x107. That switch restarts PlayClipOnce, with a fresh duration.
    let row = if !paralysis
        && (!started || checks > 0)
        && step.data.flags().get(3) == Some(&1)
        && crate::animation::sync_align::are_both_rates_stopped(world, holder)
    {
        step.data.set_flag(3, 0);
        Some(SYNC_RESTORE_ROW)
    } else if started {
        None
    } else {
        let playing = world
            .playing_rows(holder)
            .map(crate::animation::playing::PlayingRows::current);
        if paralysis {
            Some(playing.unwrap_or(PAUSE_ROW))
        } else {
            checks = 3;
            let row = pose_end_row(
                world,
                data,
                holder,
                crate::animation::play::get_playing_animation(playing),
            );
            Some(if data.has_animation(world, holder, row).unwrap_or(true) {
                row
            } else {
                PAUSE_ROW
            })
        }
    };
    step.data.set_int(4, checks.saturating_sub(1).max(0));
    let done = if let Some(row) = row
        && object_animation_loops(world, data, holder, row)
    {
        crate::animation::play::played(
            world,
            data,
            holder,
            row,
            1.0,
            crate::game::performing::BLEND_CODE_FIFTH,
            true,
        );
        true
    } else {
        if let Some(row) = row {
            play_once(world, data, holder, step, row, OBJECT_INVALID, true);
        }
        step.elapsed_ms >= step.length_ms
    };
    if done && step.data.is_flag_set(5) {
        step.data.set_flag(5, 0);
        release_manual_placement(world, data, holder);
    }
    done
}

fn release_manual_placement(world: &mut World, data: &dyn Data, holder: u32) {
    crate::game::combat::deathblow::adjust_controller_interaction_count(world, holder, true);
    world.end_manual_placement(data, holder);
}

/// Part of `CSSubActionHandler::PlayClipOnce` (0x007A5E80). The flag and deadline live on the sub-action across saves.
fn play_once(
    world: &mut World,
    data: &dyn Data,
    holder: u32,
    step: &mut Subaction,
    row: i32,
    partner: u32,
    ground: bool,
) {
    step.data.set_flag(0, 1);
    let placed = crate::game::sync::play_clip_once(world, data, holder, partner, false, ground);
    let ms = crate::game::sync::play_clip_timed(world, data, holder, row, placed);
    step.length_ms = step.elapsed_ms.saturating_add(ms);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::play::Played;
    use crate::animation::playing::PlayingRows;
    use crate::game::carry_out::{Entry, SubAction};
    use crate::math::Vec3;

    #[test]
    fn effect_subaction_writes_sync_partner_and_is_sync_flag() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let attacker = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
        let victim = w.add(ObjectType::Creature, "v", "v", area, Vec3::X);

        let mut e = EffectData {
            id: 1,
            kind: EFFECT_KNOCKDOWN,
            animation: 148,
            priority: 981,
            creator: attacker,
            duration_type: DURATION_TEMPORARY,
            ..EffectData::default()
        };
        e.script.set_object(1, victim);

        let attacker_sub = effect_subaction(attacker, &e, true);
        assert_eq!(attacker_sub.data.objects()[2], victim);
        assert_eq!(attacker_sub.data.objects()[3], attacker);
        assert_eq!(attacker_sub.data.flags()[1], 0);
        assert_eq!(attacker_sub.data.flags()[3], 1);

        let victim_sub = effect_subaction(victim, &e, false);
        assert_eq!(victim_sub.data.objects()[2], attacker);
        assert_eq!(victim_sub.data.flags()[3], 0);

        let mut raised_unsync_death = EffectData {
            id: 2,
            kind: super::super::TYPE_DEATH,
            duration_type: DURATION_DEATH,
            creator: attacker,
            ..EffectData::default()
        };
        raised_unsync_death.engine.set(DEATH_RAISED_MARK, 1);
        let is_sync = |e: &EffectData| super::super::sync_pair::is_sync(&crate::game::NoTables, e);
        let unsync = effect_subaction(victim, &raised_unsync_death, is_sync(&raised_unsync_death));
        assert_eq!(unsync.data.flags()[1], 1);
        assert_eq!(unsync.data.flags()[3], 0);

        raised_unsync_death.script.set(super::super::death::DEATH_ROW, 1);
        let sync = effect_subaction(victim, &raised_unsync_death, is_sync(&raised_unsync_death));
        assert_eq!(sync.data.flags()[1], 1);
        assert_eq!(sync.data.flags()[3], 1);
    }

    #[test]
    fn change_effect_disables_controller_for_manual_non_looping_effect_and_toggles_paralysis_pause() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_dead_for_test(c, false);

        // Non-sync non-looping effect with engine int 0 == 1 (disables_physics) and Taken::Controller unset.
        let mut manual_effect = EffectData {
            id: 1,
            kind: EFFECT_KNOCKDOWN,
            animation: 148,
            priority: 981,
            duration_type: DURATION_TEMPORARY,
            ..EffectData::default()
        };
        manual_effect.engine.set_int(0, 1);
        w.effects_mut(c).unwrap().push(manual_effect);
        w.add_command(
            c,
            CommandData {
                kind: EXECUTE_EFFECT,
                ..CommandData::default()
            },
        );
        w.start_next(c, &crate::game::NoTables);

        let initial_count = w.creature(c).unwrap().controller.interaction_count;
        show_top_effect(&mut Game::new(&mut w, &crate::game::NoTables, None), c);
        assert_eq!(w.creature(c).unwrap().controller.interaction_count, initial_count - 1);
        assert!(w.place(c).unwrap().placement.manual);
        assert!(
            w.orders(c)
                .unwrap()
                .sub_actions
                .kept_effect()
                .unwrap()
                .data
                .is_flag_set(5)
        );

        // Paralysis (998) supersedes knockdown (981): releases manual placement and pauses animation.
        let para = EffectData {
            id: 2,
            kind: TYPE_PARALYZE,
            priority: PARALYZE_PRIORITY,
            duration_type: DURATION_TEMPORARY,
            ..EffectData::default()
        };
        w.effects_mut(c).unwrap().push(para);
        show_top_effect(&mut Game::new(&mut w, &crate::game::NoTables, None), c);
        assert_eq!(w.creature(c).unwrap().controller.interaction_count, initial_count);
        assert!(!w.place(c).unwrap().placement.manual);
        assert!(w.creature(c).unwrap().animation_paused);

        // A higher-priority effect (999) replaces paralysis: unpauses animation.
        let top = EffectData {
            id: 3,
            kind: 1041,
            animation: 250,
            priority: DEATH_PRIORITY,
            duration_type: DURATION_TEMPORARY,
            ..EffectData::default()
        };
        w.effects_mut(c).unwrap().push(top);
        show_top_effect(&mut Game::new(&mut w, &crate::game::NoTables, None), c);
        assert!(!w.creature(c).unwrap().animation_paused);
    }

    #[test]
    fn death_outranks_paralysis_in_top_effect() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.effects_mut(c).unwrap().push(EffectData {
            id: 1,
            kind: TYPE_PARALYZE,
            priority: PARALYZE_PRIORITY,
            duration_type: DURATION_TEMPORARY,
            ..EffectData::default()
        });
        assert_eq!(top_effect(&w, c).map(|(k, ..)| k), Some(TYPE_PARALYZE));
        w.effects_mut(c).unwrap().push(EffectData {
            id: 2,
            kind: super::super::TYPE_DEATH,
            animation: 250,
            priority: DEATH_PRIORITY,
            duration_type: DURATION_DEATH,
            ..EffectData::default()
        });
        assert!(top_effect(&w, c).is_none());
    }

    #[test]
    fn run_death_enforces_zero_health_and_dead_clip_after_pending_death_clears() {
        struct LoopPause;
        impl Data for LoopPause {
            fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
                if table != crate::tables::anim_base::ID {
                    return None;
                }
                match (column, row) {
                    ("Type", PAUSE_ROW) => Some(1),
                    ("State", PAUSE_ROW) => Some(0),
                    _ => None,
                }
            }
        }

        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let entity = w.entity_of(c).unwrap();
        let mut rows = PlayingRows::default();
        rows.play(PAUSE_ROW, None);
        w.ecs_mut().entity_mut(entity).insert(rows);

        // A valid DURATION_DEATH effect whose DEATH event was already raised (PendingDeath is None).
        let mut death = EffectData {
            id: 1,
            kind: 1099,
            animation: 250,
            priority: DEATH_PRIORITY,
            duration_type: DURATION_DEATH,
            ..EffectData::default()
        };
        death.engine.set(DEATH_RAISED_MARK, 1);
        w.effects_mut(c).unwrap().push(death);
        w.add_command(
            c,
            CommandData {
                kind: EXECUTE_EFFECT,
                ..CommandData::default()
            },
        );
        w.start_next(c, &LoopPause);
        assert!(w.pending_death(c).is_none());

        // Heal above 0 while stuck playing looping Pause (row 1): run_death must drop health and play DEAD (3).
        w.set_dead_for_test(c, false);
        let mut entry = Entry::new(SubAction::ExecuteEffect { kept: None }, false);
        assert!(run_death(&mut Game::new(&mut w, &LoopPause, None), c, &mut entry));
        assert!(w.is_dead(c));
        assert!(
            w.told_iter::<Played>()
                .any(|p| p.object == c && p.row == super::super::death::DEAD)
        );
    }

    #[test]
    fn animate_effect_returns_missing_node_ms_for_named_missing_clip() {
        struct NamedNoClip;
        impl Data for NamedNoClip {
            fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
                (table == crate::tables::anim_base::ID && column == "AnimName" && row == 148).then(|| "kd".into())
            }
        }

        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let mut e = EffectData {
            id: 1,
            kind: EFFECT_KNOCKDOWN,
            animation: 148,
            priority: 981,
            duration_type: DURATION_TEMPORARY,
            duration_ms: 2500,
            ..EffectData::default()
        };
        assert!(animate_effect(&w, &NamedNoClip, c, &mut e));
        assert_eq!(e.duration_ms, 1500);
    }
}
