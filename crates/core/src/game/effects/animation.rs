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
//!    ability impacts ([`PoseClip`]), the row it ends with when the effect is gone ([`pose_end_row`]); it ends once no
//!    effect is left to show ([`shows_an_effect`], [`end_execute_effect`]). The pose is the host's to play.
//! 4. **An effect is dropped** from the list: if it was the top, the top is found again ([`remove_effect`]).
//!
//! In the exe: `EffectList::AddEffect` 0x00A64900, `RemoveEffect` 0x00A64840 and `FindTopAnimationEffect` 0x00A64640;
//! `CGameEffect::GetAnimationPriority` 0x00A65380; `CCObject::QueueEffectAnimation` 0x006977C0 and `QueueExecuteEffect`
//! 0x00695F20; the pending-effect block of `CCCreature::Update` 0x006BE4B0; `CSSubActionHandler::ExecuteEffect`
//! 0x007AAC10; `CCObject::ReplayEffectAnimation` 0x006964D0.

use super::{DURATION_DEATH, DURATION_INSTANT, DURATION_TEMPORARY, EffectData, EffectList, LAST_NATIVE};
use crate::game::Game;
use crate::game::commands::{EXECUTE_EFFECT, queue::Orders};
use crate::game::data_arrays::Lists;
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

fn top_animation_index(effects: &EffectList) -> Option<usize> {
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
    let was_top = top_animation_index(effects) == Some(index);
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
/// Its callers are slot 0x1C (`Functions::execute_effect`), `CCCreature::Update` ([`update_execute_effect`]) and
/// `CCObject::ResumeEffects` 0x006978F0 ([`queue_top_execute_effect`]).
fn queue_execute_effect(world: &mut World, target: u32, e: &EffectData) {
    let mut command = crate::game::commands::CommandData {
        kind: EXECUTE_EFFECT,
        is_static: true,
        ..crate::game::commands::CommandData::default()
    };
    if e.duration_type == DURATION_INSTANT {
        command.ints = vec![0, e.animation, animation_priority(e)];
        command.objects = vec![OBJECT_INVALID, e.creator];
    }
    crate::game::commands::queue::queue_command_front(world, target, command, ADD_BY_THE_TABLE);
}

/// The tail of `CCObject::ResumeEffects` (0x006978F0, 0x00697909 to 0x0069791F): the object's top effect (+0x158
/// through [`top_animation_effect`]), valid or not, queued as an ExecuteEffect (`QueueExecuteEffect` 0x00695F20); none,
/// nothing. Unlike the creature's update, it does not look for one queued already.
pub(super) fn queue_top_execute_effect(world: &mut World, object: u32) {
    let Some(top) = world.effects(object).and_then(top_animation_effect).cloned() else {
        return;
    };
    queue_execute_effect(world, object, &top);
}

/// Part of `CCCreature::Update` (0x006BE4B0), its own queuing (0x006BE6FF-0x006BE720; read by lib-agent-2, DAOLib
/// 3d0afd0): a creature whose top effect is valid (+0x48 == 0) and that has no ExecuteEffect current or queued gets one
/// for it (0x00695F20). So a 32 ended while its effect still stands (SetActive(FALSE)'s ClearAllCommands(1, 1)) comes
/// back on the next update. The host calls it each frame for each creature it updates. Whether queued.
pub(crate) fn update_execute_effect(world: &mut World, creature: u32) -> bool {
    let Some(o) = world
        .get(creature)
        .filter(|o| o.kind == ObjectType::Creature)
        .and(world.orders(creature))
    else {
        return false;
    };
    // 0x006BE706 the top there, 0x006BE70A `CMP [EBX+0x48], 0; JNZ` valid, then 0x006BE714 `0x0073C650(0x20)`.
    let Some(top) = world
        .effects(creature)
        .and_then(top_animation_effect)
        .filter(|t| !t.invalid)
        .cloned()
    else {
        return false;
    };
    if has_execute_effect(o) {
        return false;
    }
    queue_execute_effect(world, creature, &top);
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
pub fn animation_loops(world: &World, tables: Option<&dyn Data>, creature: u32, row: i32) -> bool {
    let Some(data) = tables else { return false };
    object_animation_loops(world, data, creature, row)
}

/// `CCObject::ReplayEffectAnimation(playPause)` (0x006964D0), as a conversation's or a cut's release runs it
/// (0x007F2B22): the row it plays on the creature at once (`vfunction45(row, 1.0, -1.0)` then `SetNextAnimation`; blend
/// -1.0 is the weight set at once, DAOLib dev/ANIMATION.md), if any. The top effect's animation
/// (`EffectsHolder::GetTopEffectAnimation` 0x0079F240, its +0x34) followed along TransitionTo
/// (`GdaTables::GetAnimTransitionTo`) until a looping row ([`animation_loops`], 0x00695390), at most five steps, and
/// played only if it ends on one; with no top effect animation, the pause (1) where `play_pause` is set, else nothing.
pub(crate) fn replay_effect_animation(
    world: &World,
    tables: Option<&dyn Data>,
    creature: u32,
    play_pause: bool,
) -> Option<i32> {
    let mut row = top_animation_effect(world.effects(creature)?).map_or(0, |e| e.animation);
    if row == 0 {
        return play_pause.then_some(crate::game::performing::PAUSE_ROW);
    }
    let transition = |r: i32| tables.map_or(0, |d| crate::game::performing::row_transition(d, r));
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
    let outranks = e.duration_type == DURATION_INSTANT
        && top_animation_effect(effects).is_some_and(|top| priority >= animation_priority(top));
    if has_execute_effect(o) && !outranks {
        return;
    }
    queue_execute_effect(game.world, target, e);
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
pub(super) fn animate_effect(world: &World, tables: Option<&dyn Data>, target: u32, e: &mut EffectData) -> bool {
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
    // The clip's length in whole milliseconds, as `CCObject::AnimationLength` (0x00694E50) answers it.
    let clip_ms = tables
        .zip(world.model_state(target))
        .and_then(|(d, m)| d.animation_length(m.appearance, gender, e.animation))
        .map_or(0, |seconds| crate::ai::ai_slice::ms_of(seconds) as i32);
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
/// The effect types that are deaths (EFFECT_TYPE_DEATH, FEIGN_DEATH, SIMULATE_DEATH): `die` shows those.
pub(crate) const DEATH_EFFECTS: [i32; 3] = [7, 1041, 1045];

/// What a creature's top-priority effect shows (`creature+0x158`, then `0x00A65380`'s priority): its type and animation
/// row, from the creature's effects with an animation (the effect's own, else effects.gda's) and a priority above 0;
/// the native paralysis shows no row. With them the effect's ability (+0x44) and its object 1 (the partner), which
/// `CCCreature::FillCastRecordFromEffect` 0x006A3B90 writes into the cast record. Its type, animation, ability, partner
/// and creator.
pub fn top_effect(world: &World, object: u32) -> Option<(i32, i32, i32, u32, u32)> {
    top_pose(world.effects(object)?)
}

/// Describe the pose shown by the holder's effect list.
pub fn top_pose(effects: &EffectList) -> Option<(i32, i32, i32, u32, u32)> {
    let e = top_shown(effects)?;
    let partner = e.script.objects().get(1).copied().unwrap_or(OBJECT_INVALID);
    Some((e.kind, pose_animation(e), e.ability, partner, e.creator))
}

/// The row an effect's pose shows: its animation, none for the native paralysis.
fn pose_animation(e: &EffectData) -> i32 {
    if e.kind == TYPE_PARALYZE { 0 } else { e.animation }
}

/// The effect [`top_effect`] describes.
fn top_shown(effects: &EffectList) -> Option<&EffectData> {
    effects
        .list
        .iter()
        .filter(|e| !e.invalid && !DEATH_EFFECTS.contains(&e.kind))
        .filter_map(|e| {
            // The same rank the queuing compares by (`CGameEffect::GetAnimationPriority` 0x00A65380).
            let priority = animation_priority(e); // 0x006977E9, as `QueueEffectAnimation` ranks them
            (priority > 0).then_some((priority, e))
        })
        .max_by_key(|(priority, _)| *priority)
        .map(|(_, e)| e)
}

/// The row sub-action 51 starts the top effect's pose with (`CSSubActionHandler::ExecuteEffect` 0x007AAC10, at
/// 0x007AACFD; DAOLib dev/ANIMATION.md, "The clip played"): the effect's animation, which, where the effect's flag 0 is
/// 0, goes through `SkipToStateLoop` (0x00696060, [`crate::animation::skip_to_state_loop`]) from the creature's current
/// row `current`, so a creature already in the row's state goes straight to its loop. None where no effect is shown.
pub fn effect_start_row(world: &World, object: u32, data: &dyn Data, current: i32) -> Option<i32> {
    pose_start_row(
        world.effects(object)?,
        data,
        current,
        |row| object_animation_loops(world, data, object, row),
        || super::queries::effects_flags(world, Some(data), object),
    )
}

/// Choose the initial pose from the holder's effect list, animation loops, and combined effect flags.
pub fn pose_start_row(
    effects: &EffectList,
    data: &dyn Data,
    current: i32,
    loops: impl Fn(i32) -> bool,
    flags: impl FnOnce() -> i32,
) -> Option<i32> {
    let e = top_shown(effects)?;
    let row = initial_pose_row(data, e, pose_animation(e), current, loops);
    // Paralysis has its own branch (0x007AB02E), and row 0 fails the step (0x007AB06C).
    if e.kind != TYPE_PARALYZE && row != 0 && pose_uses_dead(data, e, current, flags()) {
        return Some(super::death::DEAD);
    }
    Some(row)
}

/// The row sub-action 51's first tick starts the effect `e`'s `animation` with (`CSSubActionHandler::ExecuteEffect`
/// 0x007AAC10, at 0x007AACFD): the row itself where the effect's engine flag 0 is set
/// ([`super::death::DEATH_HELD_MARK`]), else through `SkipToStateLoop` (0x00696060,
/// [`crate::animation::skip_to_state_loop`]) from the object's next row `current`, so an object already in the row's
/// state goes straight to its loop. `GetAnimState` answers -1, not 0, for a row or a cell that is missing (0x0069607E,
/// the compare and the zero test at 0x00696080 and 0x00696084).
pub(super) fn first_tick_row(
    world: &World,
    data: &dyn Data,
    object: u32,
    e: &EffectData,
    animation: i32,
    current: i32,
) -> i32 {
    initial_pose_row(data, e, animation, current, |row| {
        object_animation_loops(world, data, object, row)
    })
}

fn initial_pose_row(data: &dyn Data, e: &EffectData, animation: i32, current: i32, loops: impl Fn(i32) -> bool) -> i32 {
    if e.engine.get(super::death::DEATH_HELD_MARK) != 0 {
        return animation;
    }
    let rows = crate::animation::StateRows {
        state: &|r| crate::animation::rows::get_anim_state(data, r),
        loops: &loops,
        transition_to: &|r| crate::game::performing::row_transition(data, r),
    };
    crate::animation::skip_to_state_loop(&rows, current, animation)
}

/// Whether sub-action 51's first tick shows Dead ([`super::death::DEAD`]) in place of the effect `e`'s row: an effect
/// not sync (`CGameEffect::IsSync` 0x00A653D0, at 0x007AAF6E) on an object whose effects disable its movement or combat
/// (`GetEffectsFlags` & 5, `test al, 0x5` at 0x007AB086) and whose next row `current` is of state 1 (0x005CA710, `cmp
/// eax, 0x1` at 0x007AB09A; Dead at 0x007AB09F), in `CSSubActionHandler::ExecuteEffect` (0x007AAC10).
pub(super) fn shows_dead(world: &World, data: &dyn Data, object: u32, e: &EffectData, current: i32) -> bool {
    pose_uses_dead(
        data,
        e,
        current,
        super::queries::effects_flags(world, Some(data), object),
    )
}

fn pose_uses_dead(data: &dyn Data, e: &EffectData, current: i32, flags: i32) -> bool {
    !super::sync_pair::is_sync(data, e) && flags & 5 != 0 && crate::animation::rows::get_anim_state(data, current) == 1
}

/// The row a pose goes on to when its effect is gone (the effect's animation `row` as shown): its TransitionTo, once
/// more past a loop, the pause where there is none. Whether it loops is asked of the object `object`
/// (`CCObject::IsAnimationLooping` 0x00695390, [`object_animation_loops`]: its model's tree before the table), as
/// `ExecuteEffect` (0x007AAC10) asks it of the holder.
pub fn pose_end_row(world: &World, data: &dyn Data, object: u32, row: i32) -> i32 {
    pose_exit_row(data, row, |end| object_animation_loops(world, data, object, end))
}

/// Choose the exit row using the holder's animation loop lookup.
pub fn pose_exit_row(data: &dyn Data, row: i32, loops: impl FnOnce(i32) -> bool) -> i32 {
    use crate::game::performing::{PAUSE_ROW, row_transition};
    let mut end = row_transition(data, row);
    if end != 0 && loops(end) {
        end = row_transition(data, end);
    }
    if end == 0 {
        end = PAUSE_ROW;
    }
    end
}

/// Whether sub-action 51 still has an effect to show (0x004621C0's top, compared at 0x007AACB7): any effect with an
/// animation priority above 0, an invalid one too (0x007AAC10 tests no validity), the deaths too, which `die` draws
/// rather than the pose (a feign death holds its 32).
pub fn shows_an_effect(world: &World, object: u32) -> bool {
    world.effects(object).is_some_and(has_pose_effect)
}

/// Whether the holder's effect list keeps sub-action 51 active.
pub fn has_pose_effect(effects: &EffectList) -> bool {
    top_animation_effect(effects).is_some()
}

/// The sub-action 51 of a creature's ExecuteEffect as a save keeps it (`SubAction::Write` 0x00743C70), made of the
/// effect it shows: the handler takes a new effect when its type differs from int 0 and then writes int 5 the effect's
/// ability and object 3 its creator (0x007AAC10; DAOLib dev/ANIMATION.md, "Each tick"). Read in a vanilla save of the
/// dead skeletons of the elven ruins (effect 1045, its creator the creature): ints [type, 0, 0, 0, 0, ability], objects
/// [none, none, partner, creator], four flags clear, core and interruptible bytes 0, no time. The handler writes the
/// flags 0 to 2 clear and flag 3 from the effect at its first tick (0x007AAF1E-0x007AAF7F), and in its death branch
/// sets flag 1 once the effect's flag 3 (DEATH raised) is set (0x007AB3C1-0x007AB3D4) and flag 3 of the effect after it
/// (0x007AB3F8): a raised death is saved as [0, 1, 0, 1], as a vanilla save has it. INFERRED: the partner (0x007AAF55,
/// the object at index 2: a sync effect's) always none. None for a creature with no effect to show.
pub(crate) fn execute_effect_subaction(world: &World, object: u32) -> Option<crate::game::commands::Subaction> {
    let shown = top_animation_effect(world.effects(object)?)?;
    // A save's none (the engine's invalid id), not the script world's.
    let none = u32::MAX;
    let raised = shown.duration_type == DURATION_DEATH && shown.engine.get(super::death::DEATH_RAISED_MARK) == 1;
    Some(crate::game::commands::Subaction {
        kind: crate::game::commands::SUBACTION_EXECUTE_EFFECT,
        data: Lists {
            ints: vec![shown.kind, 0, 0, 0, 0, shown.ability],
            flags: [false, raised, false, raised].map(i32::from).to_vec(),
            objects: vec![none, none, none, shown.creator],
            ..Lists::default()
        }
        .into(),
        ..crate::game::commands::Subaction::default()
    })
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
/// command, where `carry_out` has not (a creature it passed by in its step). Whether it began one.
pub fn begin_execute_effect(world: &mut World, object: u32) -> bool {
    let next = world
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
    let Some(effects) = world.effects(object) else {
        return false;
    };
    if !super::death::has_top_death_effect(effects, false) || world.health_of(object) <= 0 {
        return false;
    }
    let Some(row) = playing.filter(|&r| r != crate::game::performing::PAUSE_ROW) else {
        return false;
    };
    if !object_animation_loops(world, data, object, row) {
        return false;
    }
    let mut f = crate::scripting::delivery::functions(world);
    f.game.tables = Some(data);
    crate::world::creature::life::set_property(
        &mut f.game,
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

/// The clip a pose plays, for its ability impacts: its animation events 7 (`ANIMATION_EVENT_ABILITY_IMPACT`), each its
/// seconds into the clip and its string, in time order; its length and whether it loops; when it began, on the creature
/// clock; and how far into it the impacts have been raised (seconds since it began, below 0 before the first tick).
#[derive(Default)]
pub struct PoseClip {
    pub impacts: Vec<(f32, String)>,
    pub length: f32,
    pub repeat: bool,
    pub started: f32,
    pub raised: f32,
}

impl PoseClip {
    pub fn new(impacts: Vec<(f32, String)>, length: f32, repeat: bool, now: f32) -> Self {
        Self {
            impacts,
            length,
            repeat,
            started: now,
            raised: -1.0,
        }
    }

    /// The impacts the clip has passed since the last call, up to `now`: each event once, and once a cycle for a loop;
    /// a one-shot's past its end are not replayed.
    pub fn passed(&mut self, now: f32) -> Vec<String> {
        let to = now - self.started;
        let from = self.raised;
        if to <= from {
            return Vec::new();
        }
        self.raised = to;
        let mut out = Vec::new();
        if self.repeat && self.length > 0.05 {
            let first = (from.max(0.0) / self.length).floor() as i64;
            let last = (to / self.length).floor() as i64;
            for cycle in first..=last {
                let base = cycle as f32 * self.length;
                for (at, text) in &self.impacts {
                    let t = base + at;
                    if t > from && t <= to {
                        out.push(text.clone());
                    }
                }
            }
        } else {
            for (at, text) in &self.impacts {
                if *at > from && *at <= to {
                    out.push(text.clone());
                }
            }
        }
        out
    }
}

/// The sub-action 51 of a creature's ExecuteEffect under way. The handler keeps its record while the same effect shows
/// (it writes the record only for an effect of another type than int 0: 0x007AAC10), so a record a load put back and
/// the performer has not taken up stands; else it is made of the effect shown (`execute_effect_subaction`).
pub fn executing_effect_subactions(world: &World, object: u32) -> Option<Vec<crate::game::commands::Subaction>> {
    // An inactive creature's update and steps do not run (`CCCreature::Update` 0x006BE4B0 returns at once when +0x2C5
    // is 0, 0x006BE4D9, before the effects' update that queues ExecuteEffect, 0x006BE6FF to 0x006BE70A, and before
    // `StepCommands`): its 32 stands queued, as the game's file has it, and is not begun here.
    if !world.activity(object)?.active {
        return None;
    }
    let shown = execute_effect_subaction(world, object)?;
    let kept = world
        .orders(object)?
        .sub_actions
        .kept_effect()
        .filter(|s| s.kind == shown.kind && s.data.ints().first() == shown.data.ints().first());
    Some(vec![kept.cloned().unwrap_or(shown)])
}
