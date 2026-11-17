//! An effect's animation: its priority, the one a creature shows on top, and the execute-effect command that plays it.

use super::{DURATION_DEATH, DURATION_INSTANT, DURATION_TEMPORARY, EffectData, LAST_NATIVE};
use crate::game::commands::EXECUTE_EFFECT;
use crate::scripting::functions::Functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// EFFECT_TYPE_PARALYZE, a native type: its handler (0x007A05B0) sets the effect's priority (+0x38) to 998 and its flags
/// (+0x3C) to 0xFF (DAOLib dev/ANIMATION.md, "Paralysis plays no clip").
pub(crate) const TYPE_PARALYZE: i32 = 8;
/// The priority the paralysis handler sets (`MOV dword ptr [ESI + 0x38], 0x3e6`, 0x007A05D0).
pub(crate) const PARALYZE_PRIORITY: i32 = 998;
/// The flags the paralysis handler sets (`MOV dword ptr [ESI + 0x3c], 0xff`, 0x007A05C9).
pub(super) const PARALYZE_FLAGS: i32 = 0xFF;
/// `CGameEffect::GetAnimationPriority` (0x00A65380) for duration type 6, and the death handler's own (0x007A1326).
pub(super) const DEATH_PRIORITY: i32 = 999;
/// commands.gda's AddBehavior 2 (a hard clear), ExecuteEffect's row (AddBehavior and AddBehaviorSelf both 2).
const ADD_HARD_CLEAR: i32 = 2;

/// An effect's animation priority, `CGameEffect::GetAnimationPriority` (0x00A65380): 999 for duration type 6 (DEATH, 0x00A65380
/// `CMP`); 0 for a type of 12 and up with no animation (+0x34); else its +0x38 ([`EffectData::priority`]), which the constructor
/// reads from effects.gda's `Priority` for a type of 12 and up (0x00A650C0) and the native handlers set: paralysis 998
/// (0x007A05D0), the death 999 (0x007A1326). The other handlers (types 1, 2, 4, 5, 6, 9, 10, 11) write none (read: 0x007A1820's
/// table and each handler), so a native type has 0.
pub fn animation_priority(e: &EffectData) -> i32 {
    if e.duration_type == DURATION_DEATH {
        return DEATH_PRIORITY;
    }
    if e.kind > LAST_NATIVE && e.animation == 0 {
        return 0;
    }
    e.priority
}

/// `EffectsHolder::TryStartEffectAnimation` (0x0079F180), the gate of the sync animation the apply starts for an effect after the
/// holder's slot 0x1C (CALL at 0x007A129E, this at 0x007A12A2): false for a holder that is no object of the world (slot 0x4 answering
/// 0, 0x0079F193), for a holder whose top effect's animation priority is strictly above the new effect's (the signed compare at
/// 0x0079F1B6), and for an effect that is not sync (`CGameEffect::IsSync` 0x00A653D0, [`crate::game::sync::is_sync`]); else the holder's slot 0x68,
/// [`is_not_deathblowing`] (0x006953C0, tail jump at 0x0079F1D0). The caller then calls the holder's slot 0x70
/// ([`s_effects_holder_on_sync_effect_applied`]) when this is true.
pub fn try_start_effect_animation(
    world: &World,
    data: &dyn crate::world::game::Data,
    holder: u32,
    e: &EffectData,
) -> bool {
    let Some(o) = world.get(holder) else { return false };
    if top_animation_effect(o).is_some_and(|top| animation_priority(e) < animation_priority(top)) {
        return false;
    }
    if !crate::game::sync::is_sync(data, e) {
        return false;
    }
    is_not_deathblowing(world, holder)
}

/// `CCObject::IsNotDeathblowing` (0x006953C0): the type of the command the object is doing (`GetCurrentCommandType`
/// 0x0073C600, [`crate::game::commands::current_command_type`]: the one under way; 0 for none, a queued one not counted) is
/// not the deathblow's ([`crate::game::commands::DEATHBLOW`], `CMP EAX, 0x26` at 0x006953C8).
pub fn is_not_deathblowing(world: &World, o: u32) -> bool {
    crate::game::commands::current_command_type(world, o) != crate::game::commands::DEATHBLOW
}

/// The effect's flag (its engine array's, +0x54) `OnSyncEffectApplied` sets once it has started the clip (`SetFlag(0, 1)` at
/// 0x006B92C6): sub-action 51 then plays the effect's animation as it is, not through `SkipToStateLoop` ([`effect_start_row`]).
pub const SYNC_FLAG_STARTED: usize = 0;
/// The flag set where the creator's sync tree was added to the holder (`SetFlag(1, 1)` at 0x006B9217).
pub const SYNC_FLAG_TREE_ADDED: usize = 1;
/// The flag set with the holder taken out of the controllers' sweeps (`SetFlag(2, 1)` at 0x006B92DE).
pub const SYNC_FLAG_UNCOLLIDED: usize = 2;
/// The engine int whose 1 takes the holder out of the controllers' sweeps (`GetInteger(0)` at 0x006B92CF).
const SYNC_INT_UNCOLLIDE: usize = 0;
/// That int's value (`CMP EAX, 0x1` at 0x006B92D4).
const UNCOLLIDE: i32 = 1;

/// `CCCreature::GetSyncTreeName` (0x006A51C0) of a creature of apr_base row `appearance`: the row's `OverrideTree` (the cache entry's
/// +0x60), where it is not empty (`FUN_004c0e50` against the empty string). A creature with no appearance record answers false
/// (0x006A51C8): the caller passes none for it.
pub(crate) fn get_sync_tree_name(data: &dyn crate::world::game::Data, appearance: i32) -> Option<String> {
    data.m2da_string(crate::TABLE_APPEARANCE, "OverrideTree", appearance, "")
        .filter(|name| !name.is_empty())
}

/// `CCCreature::SEffectsHolder_OnSyncEffectApplied` (0x006B9170), the holder's slot 0x70, which `EffectsManager::ApplyEffect`
/// calls for an effect [`try_start_effect_animation`] passes while the holder's events byte (+4) is set (0x007A12AE), before
/// the effect is listed. On a creature it:
/// - marks the effect's flag 1 where its creator, a creature other than the holder, names a sync tree (`GetSyncTreeName`
///   0x006A51C0: apr_base's OverrideTree, not empty), which `ApplyAnimationTree` kind 1 adds to the holder (the host lends it as
///   the pose begins: performer/effects.rs);
/// - clears the root motion's ease and no-clip bytes (the animation base's +0xE8..+0xEA, slot 0x60 at 0x006B9223, stores at
///   0x006B9229..0x006B9237): the lunge's ([`crate::game::combat::CreatureData::lunging`]) here, the host's root motion through
///   [`crate::animation::sync_align::SyncRequest::ClearRootMotionFlags`]. The clear comes before the effect's own clip is
///   played (0x006B9251, 0x006B92BE), so a host that begins the clip before it has carried the request out drops it
///   ([`World::root_motion_replaced`]). The null test of slot 0x60's answer (0x006B9227) needs no code: the host ignores the
///   request for a creature with no root motion;
/// - with the effect's int 3 (`EFFECT_INTEGER_DONT_INTERPOLATE`) set and the holder its creator, the creator's dwarf offset
///   ([`crate::game::sync::creator_dwarf_offset`], 0x006B9267..0x006B9291); with int 3 clear the clip is played placed
///   (`PlayEffectOneShotPlaced` 0x007A7290), whose record does the same ([`crate::game::sync::sync_effect_record`]);
/// - marks flag 0, the clip started;
/// - with the effect's int 0 at 1 marks flag 2, sets the controller's interaction count to 0 (`SetControllerInteractionCount`
///   0x0069EBB0, at 0x006B92E7: no other creature's sweep meets it) and the manual placement byte (+0x420, 0x006B92EC), so its root
///   motion places it plainly until the 32's end clears it (`ExecuteEffectEnd` 0x00747250, [`World::end_manual_placement`]).
///
/// The clip itself (the placed one-shot or, with int 3 set, slot 0xB0's unplaced play) is the host's, as the pose begins.
pub(crate) fn s_effects_holder_on_sync_effect_applied(
    world: &mut World,
    data: &dyn crate::world::game::Data,
    holder: u32,
    e: &mut EffectData,
) {
    if !world.get(holder).is_some_and(|o| o.kind == ObjectType::Creature) {
        return;
    }
    // `GetCreatureById(effect +0x40)` at 0x006B91B5, the ids compared at 0x006B91EE, `GetSyncTreeName` at 0x006B91F7.
    let lends = e.creator != holder
        && world
            .get(e.creator)
            .filter(|c| c.kind == ObjectType::Creature)
            .and_then(|c| get_sync_tree_name(data, c.appearance))
            .is_some();
    if lends {
        super::put(&mut e.marks, SYNC_FLAG_TREE_ADDED, 0, 1);
    }
    // The holder's slot 0x60 (`CCObject::GetAnimation` 0x0069A000) at 0x006B9223, its +0xE8..+0xEA cleared
    // (0x006B9229..0x006B9237): the root motion's ease and no-clip bytes, a lunge's among them, off before the clip plays.
    if let Some(o) = world.get_mut(holder) {
        o.creature.lunging = false;
    }
    world
        .sync_requests
        .push(crate::animation::sync_align::SyncRequest::ClearRootMotionFlags(holder));
    // `GetInteger(3)` at 0x006B9242, `JNZ` at 0x006B924A; `IsHolderCreator` (0x0079F4F0) at 0x006B925D, `JZ` at 0x006B9267.
    if crate::game::sync::dont_interpolate(e) && e.creator == holder {
        crate::game::sync::creator_dwarf_offset(world, data, holder, e);
    }
    super::put(&mut e.marks, SYNC_FLAG_STARTED, 0, 1);
    // `GetInteger(0)` at 0x006B92CF, `JNZ` at 0x006B92D7.
    if e.engine.ints.get(SYNC_INT_UNCOLLIDE).copied() == Some(UNCOLLIDE) {
        super::put(&mut e.marks, SYNC_FLAG_UNCOLLIDED, 0, 1);
        crate::ai::movement::set_controller_interaction_count(world, holder, 0); // CALL 0x0069EBB0 at 0x006B92E7
        if let Some(o) = world.get_mut(holder) {
            o.state.insert(crate::ai::movement::MANUAL_PLACEMENT, 1); // 0x006B92EC
        }
    }
}

/// What `SEffectsHolder_OnSyncEffectRemoved` (0x006B9330) leaves the host's animation of a creature to do, the tree first,
/// as the function calls them ([`World::sync_effects_removed`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncEffectRemoved {
    pub holder: u32,
    /// The lent tree taken off: `ApplyAnimationTree(2, name, 0)` (CALL 0x006B5B30 at 0x006B93BF) with the creator's sync
    /// tree name. The host takes it off, plays again a clip playing from it ([`crate::game::performing::lent_tree_replay`], kind 2's
    /// tail 0x006B5C3F..0x006B5C77) and begins the look-at's part clips again (0x006B5CD8).
    pub tree: Option<String>,
    /// The pause played: the creature's slot 0xB0, `CCCreature::Play(1, 1.0, -2.0, 1)` (CALL at 0x006B944C), over a fifth of
    /// the clip's length.
    pub pause: bool,
}

/// `CCCreature::SEffectsHolder_OnSyncEffectRemoved` (0x006B9330), the holder's slot 0x74, which `EffectsManager::RemoveEffect`
/// (0x007A08E0) calls after `RaiseRemoveEffect` for an effect of a type with no handler of its own (CALL at 0x007A0983). It
/// gives back what [`s_effects_holder_on_sync_effect_applied`] took and no sub-action 51 took over
/// ([`execute_effect_takes_sync_flags`]), each flag cleared as it is read:
/// - flag 1 (`GetFlag(1) == 1`, 0x006B9373): the tree the creator lent is taken off, where the creator (`GetCreatureById`
///   of the effect's +0x40, 0x006B9382) is a creature still and names a sync tree (`GetSyncTreeName` 0x006A51C0 at 0x006B93AA:
///   apr_base's OverrideTree, not empty); the flag is cleared whether or not (`SetFlag(1, 0)` at 0x006B93CA);
/// - flag 2 (0x006B93E9): the controller counted in again (`SetControllerInteractionCount(1)`, CALL 0x0069EBB0 at 0x006B9400)
///   and the manual placement ended (slot 0x178, `EndManualPlacement` 0x006BA870, at 0x006B940F);
/// - flag 0 (0x006B941A): the pause played, slot 0xB0's `Play(1, 1.0, -2.0, 1)` (0x006B944C): its fourth argument lets go of
///   the pair ([`crate::animation::sync_align::after_play`]); the clip is the host's.
///
/// The host's part is pushed to [`World::sync_effects_removed`]. A holder that is no creature has another slot 0x74.
pub(crate) fn s_effects_holder_on_sync_effect_removed(
    world: &mut World,
    data: Option<&dyn crate::world::game::Data>,
    holder: u32,
    e: &mut EffectData,
) {
    if !world.get(holder).is_some_and(|o| o.kind == ObjectType::Creature) {
        return;
    }
    let set = |e: &EffectData, flag: usize| e.marks.get(flag) == Some(&1);
    let mut removed = SyncEffectRemoved {
        holder,
        tree: None,
        pause: false,
    };
    if set(e, SYNC_FLAG_TREE_ADDED) {
        removed.tree = world
            .get(e.creator)
            .filter(|c| c.kind == ObjectType::Creature)
            .and_then(|c| get_sync_tree_name(data?, c.appearance));
        super::put(&mut e.marks, SYNC_FLAG_TREE_ADDED, 0, 0); // 0x006B93CA
    }
    if set(e, SYNC_FLAG_UNCOLLIDED) {
        super::put(&mut e.marks, SYNC_FLAG_UNCOLLIDED, 0, 0); // 0x006B93F4
        crate::ai::movement::set_controller_interaction_count(world, holder, 1); // CALL 0x0069EBB0 at 0x006B9400
        world.end_manual_placement(holder); // slot 0x178 at 0x006B940F
    }
    if set(e, SYNC_FLAG_STARTED) {
        super::put(&mut e.marks, SYNC_FLAG_STARTED, 0, 0); // 0x006B9425
        removed.pause = true;
        crate::animation::sync_align::after_play(world, holder, crate::game::performing::PAUSE_ROW, true); // 0x006B944C
    }
    if removed.tree.is_some() || removed.pause {
        world.sync_effects_removed.push(removed);
    }
}

/// What sub-action 51 (`CSSubActionHandler::ExecuteEffect` 0x007AAC10) takes of the flags [`s_effects_holder_on_sync_effect_applied`]
/// left on the effect of `kind` it begins to show on a creature, so the effect's removal
/// ([`s_effects_holder_on_sync_effect_removed`]) finds only what it did not take:
/// - flag 1 set is cleared, the tree being lent already (`GetFlag(1) == 1` at 0x007AB0BF, `SetFlag(1, 0)` at 0x007AB169; with it
///   clear the sub-action lends the tree itself and sets no flag);
/// - for an animation that does not loop (`IsAnimationLooping` 0x00695390, `JNZ` at 0x007AB19A), flag 0 not 0 is cleared
///   (0x007AB1A5, `SetFlag(0, 0)` at 0x007AB252) and flag 2 at 1 (0x007AB276, `SetFlag(2, 0)` at 0x007AB2C7): the sub-action
///   takes the uncollided creature over (its own flag 5) until the 32's end gives it back (`ExecuteEffectEnd` 0x00747250).
///
/// A looping animation leaves flags 0 and 2 to the removal.
pub fn execute_effect_takes_sync_flags(world: &mut World, holder: u32, kind: i32, looping: bool) {
    let Some(o) = world.get_mut(holder).filter(|o| o.kind == ObjectType::Creature) else {
        return;
    };
    let Some(e) = o.effects.list.iter_mut().find(|e| e.kind == kind && !e.invalid) else {
        return;
    };
    if e.marks.get(SYNC_FLAG_TREE_ADDED) == Some(&1) {
        super::put(&mut e.marks, SYNC_FLAG_TREE_ADDED, 0, 0); // 0x007AB169
    }
    if looping {
        return;
    }
    if e.marks.get(SYNC_FLAG_STARTED).is_some_and(|&f| f != 0) {
        super::put(&mut e.marks, SYNC_FLAG_STARTED, 0, 0); // 0x007AB252
    }
    if e.marks.get(SYNC_FLAG_UNCOLLIDED) == Some(&1) {
        super::put(&mut e.marks, SYNC_FLAG_UNCOLLIDED, 0, 0); // 0x007AB2C7
    }
}

/// The creature's top effect as its `EffectList` keeps it (at creature +0x158, 0x004621C0): the effect of the highest
/// animation priority above 0, the latest of equals (`EffectList::FindTopAnimationEffect` 0x00A64640 scans from the back and
/// keeps the first it met; a new effect takes the top at a priority no lower). Every effect `EffectsManager::AddEffect` (0x007A1920) is given is on the list (`EffectList::AddEffect` 0x00A64900, called
/// unconditionally at 0x007A19FA for a non-null effect), an invalid one too, but one invalid as it is listed is not made the
/// top (`JNZ` at 0x00A6492B: [`EffectData::top_skipped`], set by the listing, which this passes over).
/// An effect made invalid later counts: it stays the top until the top is removed
/// (`EffectList::RemoveEffect` 0x00A64840 scans again only then, [`remove_effect`], and that scan tests no validity), so the callers that need a valid top test it
/// (`HasTopDeathEffect` 0x0079F4C0, `CCCreature::Update` 0x006BE70A).
/// (`EffectsHolder::GetTopEffectAnimation` 0x0079F240 and `GetTopEffectAnimationPriority` 0x0079F270 read its +0x34 and
/// `GetAnimationPriority`; the holder's slot 17 gives the list.)
pub fn top_animation_effect(o: &crate::world::state::object::Object) -> Option<&EffectData> {
    top_animation_index(o).map(|at| &o.effects.list[at])
}

fn top_animation_index(o: &crate::world::state::object::Object) -> Option<usize> {
    let mut top: Option<(usize, i32)> = None;
    for (at, e) in o.effects.list.iter().enumerate() {
        let p = animation_priority(e);
        if p > 0 && !e.top_skipped && top.is_none_or(|(_, q)| p >= q) {
            top = Some((at, p));
        }
    }
    top.map(|(at, _)| at)
}

/// `EffectList::RemoveEffect` (0x00A64840): the effect at `index` taken off the list; when it was the top, the top is found
/// again by `FindTopAnimationEffect` (0x00A64640), which passes over no invalid effect, so the ones the listing skipped count
/// again.
pub(crate) fn remove_effect(o: &mut crate::world::state::object::Object, index: usize) -> EffectData {
    let was_top = top_animation_index(o) == Some(index);
    let removed = o.effects.list.remove(index);
    if was_top {
        o.effects.list.iter_mut().for_each(|e| e.top_skipped = false);
    }
    removed
}

/// Whether the object has an ExecuteEffect current or queued (0x0073C650(0x20)).
fn has_execute_effect(o: &crate::world::state::object::Object) -> bool {
    o.current
        .iter()
        .chain(o.commands.iter())
        .any(|c| c.kind == EXECUTE_EFFECT)
}

/// `CCObject::QueueExecuteEffect` (0x00695F20), which tests nothing itself: the data filled only for an INSTANT effect
/// (0x00695F71: int 1 the animation, int 2 the priority, object 1 the creator), then `QueueNewCommand(0x20, data, 1, 1, 0, -1,
/// 1)` (0x0073D000): in front, static, by commands.gda's add behaviour 2 (`ClearAllCommands(1, 0)` first). Its callers are
/// slot 0x1C (`Functions::execute_effect`), `CCCreature::Update` ([`update_execute_effect`]) and `CCObject::ResumeEffects`
/// 0x006978F0 ([`queue_top_execute_effect`]).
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
    crate::game::commands::queue::queue_command_front(world, target, command, ADD_HARD_CLEAR);
}

/// The tail of `CCObject::ResumeEffects` (0x006978F0, 0x00697909 to 0x0069791F): the object's top effect (+0x158 through
/// [`top_animation_effect`]), valid or not, queued as an ExecuteEffect
/// (`QueueExecuteEffect` 0x00695F20); none, nothing. Unlike the creature's update, it does not look for one queued already.
pub(super) fn queue_top_execute_effect(world: &mut World, object: u32) {
    let Some(top) = world.get(object).and_then(top_animation_effect).cloned() else {
        return;
    };
    queue_execute_effect(world, object, &top);
}

/// Part of `CCCreature::Update` (0x006BE4B0), its own queuing (0x006BE6FF-0x006BE720; read by lib-agent-2, DAOLib 3d0afd0): a creature whose top
/// effect is valid (+0x48 == 0) and that has no ExecuteEffect current or queued gets one for it (0x00695F20). So a 32 ended
/// while its effect still stands (SetActive(FALSE)'s ClearAllCommands(1, 1)) comes back on the next update. The host calls
/// it each frame for each creature it updates. Whether queued.
pub fn update_execute_effect(world: &mut World, creature: u32) -> bool {
    let Some(o) = world.get(creature).filter(|o| o.kind == ObjectType::Creature) else {
        return false;
    };
    // 0x006BE706 the top there, 0x006BE70A `CMP [EBX+0x48], 0; JNZ` valid, then 0x006BE714 `0x0073C650(0x20)`.
    let Some(top) = top_animation_effect(o).filter(|t| !t.invalid).cloned() else {
        return false;
    };
    if has_execute_effect(o) {
        return false;
    }
    queue_execute_effect(world, creature, &top);
    true
}

/// `CCObject::IsAnimationLooping` (0x00695390) of an object in the world, with the tables `data`: [`Functions::animation_loops`]'s
/// rule, for a caller that holds the world only to read it.
pub fn object_animation_loops(
    world: &crate::world::World,
    data: &dyn crate::world::game::Data,
    object: u32,
    row: i32,
) -> bool {
    let model = world.get(object).and_then(|o| {
        let gender = o.state.get("gender").copied().unwrap_or(1);
        data.clip_loops(o.appearance, gender, row)
    });
    crate::animation::is_animation_looping(data, row, model)
}

impl Functions<'_> {
    /// Whether the clip an animation row plays on a creature loops (`CCObject::IsAnimationLooping` 0x00695390): the creature's
    /// `AnimBase::IsAnimationLooping` ([`crate::animation::is_animation_looping`]) over what its model says of the clip; an
    /// object with no animation base (0x006953A6) takes the table's `Type` bit alone, as that function does with no model.
    pub fn animation_loops(&self, creature: u32, row: i32) -> bool {
        let Some(data) = self.data else { return false };
        object_animation_loops(self.world, data, creature, row)
    }

    /// `CCObject::ReplayEffectAnimation(playPause)` (0x006964D0), as a conversation's or a cut's release runs it (0x007F2B22):
    /// the row it plays on the creature at once (`vfunction45(row, 1.0, -1.0)` then `SetNextAnimation`; blend -1.0 is the
    /// weight set at once, DAOLib dev/ANIMATION.md), if any. The top effect's animation (`EffectsHolder::GetTopEffectAnimation`
    /// 0x0079F240, its +0x34) followed along TransitionTo (`GdaTables::GetAnimTransitionTo`) until a looping row
    /// ([`Self::animation_loops`], 0x00695390), at most five steps, and played only if it ends on one; with no top effect
    /// animation, the pause (1) where `play_pause` is set, else nothing.
    pub(crate) fn replay_effect_animation(&self, creature: u32, play_pause: bool) -> Option<i32> {
        let o = self.world.get(creature)?;
        let mut row = top_animation_effect(o).map_or(0, |e| e.animation);
        if row == 0 {
            return play_pause.then_some(crate::game::performing::PAUSE_ROW);
        }
        let transition = |r: i32| self.data.map_or(0, |d| crate::game::performing::row_transition(d, r));
        let mut loops = self.animation_loops(creature, row);
        for _ in 0..5 {
            if loops {
                break;
            }
            row = transition(row);
            loops = self.animation_loops(creature, row);
        }
        (row != 0 && loops).then_some(row)
    }

    /// The holder's slot 0x1C, `CCObject::QueueEffectAnimation` (0x006977C0): an effect whose animation priority
    /// ([`animation_priority`]) is above 0 queues ExecuteEffect (`CCObject::QueueExecuteEffect` 0x00695F20) where the creature
    /// has none current or queued (0x0073C650(0x20)), or where the effect is INSTANT (+0x28 == 1) and ranks with or above the
    /// creature's top effect (creature +0x158 through 0x004621C0, compared at 0x006977E9-0x006977FA). An object with no
    /// effects list at +0xE8 of the holder (the object's +0x158, 0x006977C3) queues nothing, but every CCObject makes one
    /// (`CCObject::CCObject` 0x00699A13), so any object queues one, a placeable too. QueueExecuteEffect fills the
    /// command's data only for an INSTANT effect (0x00695F71): int 1 its animation (0x00A53690), int 2 its priority, object 1
    /// its creator (+0x40). It queues by `QueueNewCommand(0x20, data, 1, 1, 0, -1, 1)` (0x0073D000): at the front, static,
    /// not the player's, by commands.gda's add behaviour (2), so `ClearAllCommands(1, 0)` first: the queued commands not
    /// static dropped silently, the one under way ended CLEARED unless static (DAOLib dev/COMBAT.md, "Queuing it clears the
    /// queue"). So an Overwhelm's caster, whose impact applies EFFECT_TYPE_OVERWHELMING to itself, ends its UseAbility
    /// COMMAND_FAILED_COMMAND_CLEARED, as vanilla's does.
    pub(super) fn execute_effect(&mut self, target: u32, e: &EffectData) {
        let priority = animation_priority(e);
        if priority <= 0 {
            return;
        }
        // Every `CCObject` has the effects list (made in `CCObject::CCObject`, 0x00699A13), so a placeable queues the command too.
        let Some(o) = self.world.get(target) else { return };
        let outranks = e.duration_type == DURATION_INSTANT
            && top_animation_effect(o).is_some_and(|top| priority >= animation_priority(top));
        if has_execute_effect(o) && !outranks {
            return;
        }
        queue_execute_effect(self.world, target, e);
    }

    /// What the apply (0x007A0E30, at 0x007A11DC..0x007A1225, after the APPLY_EFFECT script has run; DAOLib dev/COMBAT.md, "An
    /// instant effect with an animation becomes temporary") does to an effect of a creature that shows an animation (its row's
    /// priority above 0): an INSTANT one becomes TEMPORARY, its duration the animation's clip in the target's own tree (the
    /// script's is ignored), and is dropped as invalid when the target already holds an effect of its type. Returns false for
    /// the dropped. A TEMPORARY effect is lengthened by its clip too, unless the clip loops (the script's 0.5 s knockdown played
    /// its get-up at 1.85 s in Eluvian: 0.5 + the human's 1.37; the test is [`Self::animation_loops`], 0x00695390; DAOLib
    /// ANIMATION.md, #132). Where the host gives no clip lengths the clip is 0. A `listed` effect (applied again, on the
    /// list already) is lengthened again on its time as it runs, not set to begin afresh: the manager adds the clip to the
    /// duration (+0x2C, 0x007A1203) and the age (the elapsed time) is the effect's own, so its end moves by the clip.
    pub(super) fn animate_effect(&mut self, target: u32, e: &mut EffectData, listed: bool) -> bool {
        let Some(o) = self.world.get(target) else { return true };
        if o.kind != ObjectType::Creature || e.animation <= 0 {
            return true;
        }
        let priority = animation_priority(e); // 0x007A11DE
        if priority <= 0 {
            return true;
        }
        let instant = e.duration_type == DURATION_INSTANT;
        let lengthened = e.duration_type == DURATION_TEMPORARY && !self.animation_loops(target, e.animation);
        if !instant && !lengthened {
            return true;
        }
        if instant && super::holder::has_effect_of_type(&o.effects.list, e.kind) {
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
        e.ends = Some(match e.ends.filter(|_| listed) {
            Some(ends) => ends + f64::from(clip),
            None => self.world.now + f64::from(e.duration),
        });
        true
    }
}

/// The native paralysis (EFFECT_TYPE_PARALYZE 8): priority 998 from its handler (`0x007A05B0`), no clip, the animation paused.
pub const EFFECT_PARALYZE: i32 = TYPE_PARALYZE;
/// EFFECT_TYPE_KNOCKDOWN (effects.gda 1014, Animation 148).
pub const EFFECT_KNOCKDOWN: i32 = 1014;
/// The effect types that are deaths (EFFECT_TYPE_DEATH, FEIGN_DEATH, SIMULATE_DEATH): `die` shows those.
pub const DEATH_EFFECTS: [i32; 3] = [7, 1041, 1045];

/// What a creature's top-priority effect shows (`creature+0x158`, then `0x00A65380`'s priority): its type and animation row, from the
/// creature's effects with an animation (the effect's own, else effects.gda's) and a priority above 0; the native paralysis shows no row.
/// With them the effect's ability (+0x44) and its object 1 (the partner), which `CCCreature::FillCastRecordFromEffect`
/// 0x006A3B90 writes into the cast record.
/// Its type, animation, ability, partner and creator.
pub fn top_effect(world: &World, object: u32) -> Option<(i32, i32, i32, u32, u32)> {
    let e = top_shown(world, object)?;
    let partner = e.objects.get(1).copied().unwrap_or(OBJECT_INVALID);
    let animation = if e.kind == EFFECT_PARALYZE { 0 } else { e.animation };
    Some((e.kind, animation, e.ability, partner, e.creator))
}

/// The effect [`top_effect`] describes.
fn top_shown(world: &World, object: u32) -> Option<&EffectData> {
    world
        .get(object)?
        .effects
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

/// The row sub-action 51 starts the top effect's pose with (`CSSubActionHandler::ExecuteEffect` 0x007AAC10, at 0x007AACFD;
/// DAOLib dev/ANIMATION.md, "The clip played"): the effect's animation, which, where the effect's flag 0 is 0, goes through
/// `SkipToStateLoop` (0x00696060, [`crate::animation::skip_to_state_loop`]) from the creature's current row `current`, so a
/// creature already in the row's state goes straight to its loop. None where no effect is shown.
pub fn effect_start_row(world: &World, object: u32, data: &dyn crate::world::game::Data, current: i32) -> Option<i32> {
    use crate::game::performing::{row_loops, row_transition};
    let e = top_shown(world, object)?;
    let animation = if e.kind == EFFECT_PARALYZE { 0 } else { e.animation };
    // `GetAnimState` answers -1 for a row or a cell that is missing, not 0 (`SkipToStateLoop` 0x00696060, 0x0069607E, the compare and the
    // zero test at 0x00696080 and 0x00696084).
    let state = |r| crate::animation::rows::get_anim_state(data, r);
    let row = if e.marks.first().copied().unwrap_or(0) != 0 {
        animation
    } else {
        let rows = crate::animation::StateRows {
            state: &state,
            loops: &|r| row_loops(data, r),
            transition_to: &|r| row_transition(data, r),
        };
        crate::animation::skip_to_state_loop(&rows, current, animation)
    };
    // An effect not sync (`CGameEffect::IsSync` 0x00A653D0, at 0x007AAF6E) on a creature whose effects disable its movement or
    // combat (`GetEffectsFlags` & 5, 0x007AB07A..0x007AB088) and whose next animation is of state 1 (0x005CA710) shows Dead (3)
    // in its place (0x007AB09F); not the paralysis, whose branch comes first (0x007AB02E), nor a row of 0, which fails the
    // step (0x007AB06C).
    // `test al, 0x5` and `cmp eax, 0x1` in `CSSubActionHandler::ExecuteEffect` (0x007AAC10).
    let disabled = super::effects_flags(world, Some(data), object) & 5 != 0;
    if e.kind != EFFECT_PARALYZE && row != 0 && !crate::game::sync::is_sync(data, e) && disabled && state(current) == 1
    {
        return Some(super::death::DEAD);
    }
    Some(row)
}

/// The row a pose goes on to when its effect is gone (the effect's animation `row` as shown): its TransitionTo, once more past a
/// loop, the pause where there is none.
pub fn pose_end_row(data: &dyn crate::world::game::Data, row: i32) -> i32 {
    use crate::game::performing::{PAUSE_ROW, row_transition, row_type_loops};
    let mut end = row_transition(data, row);
    if end != 0 && row_type_loops(data, end) {
        end = row_transition(data, end);
    }
    if end == 0 {
        end = PAUSE_ROW;
    }
    end
}

/// Whether sub-action 51 still has an effect to show (0x004621C0's top, compared at 0x007AACB7): any effect with an
/// animation priority above 0, an invalid one too (0x007AAC10 tests no validity), the deaths too, which `die` draws rather than the pose (a feign death holds its 32).
pub fn shows_an_effect(world: &World, object: u32) -> bool {
    world.get(object).is_some_and(|o| top_animation_effect(o).is_some())
}

/// The sub-action 51 of a creature's ExecuteEffect as a save keeps it (`SubAction::Write` 0x00743C70), made of the effect
/// it shows: the handler takes a new effect when its type differs from int 0 and then writes int 5 the effect's ability
/// and object 3 its creator (0x007AAC10; DAOLib dev/ANIMATION.md, "Each tick"). Read in a vanilla save of the dead
/// skeletons of the elven ruins (effect 1045, its creator the creature): ints [type, 0, 0, 0, 0, ability], objects [none,
/// none, partner, creator], four flags clear, core and interruptible bytes 0, no time. The handler writes the flags 0 to 2 clear and
/// flag 3 from the effect at its first tick (0x007AAF1E-0x007AAF7F), and in its death branch sets flag 1 once the effect's flag 3 (DEATH raised) is
/// set (0x007AB3C1-0x007AB3D4) and flag 3 of the effect after it (0x007AB3F8): a raised death is saved as [0, 1, 0, 1], as a vanilla save has it.
/// INFERRED: the partner (0x007AAF55, the object at index 2: a sync effect's) always none. None for a
/// creature with no effect to show.
pub fn execute_effect_subaction(world: &World, object: u32) -> Option<crate::game::commands::Subaction> {
    let shown = top_animation_effect(world.get(object)?)?;
    // A save's none (the engine's invalid id), not the script world's.
    let none = u32::MAX;
    let raised = shown.duration_type == DURATION_DEATH && shown.marks.get(super::death::DEATH_RAISED_MARK) == Some(&1);
    Some(crate::game::commands::Subaction {
        kind: crate::game::commands::SUBACTION_EXECUTE_EFFECT,
        ints: vec![shown.kind, 0, 0, 0, 0, shown.ability],
        flags: vec![false, raised, false, raised],
        objects: vec![none, none, none, shown.creator],
        ..crate::game::commands::Subaction::default()
    })
}

/// Whether the creature's command under way is ExecuteEffect (32), its sub-action 51 still on the list (a finished 32
/// waits for its next step's end: `World::under_way`).
pub fn executing_effect(world: &World, object: u32) -> bool {
    world.under_way(object).is_some_and(|c| c.kind == EXECUTE_EFFECT)
}

/// The pending-effect block of a creature's update (`CCCreature::Update` 0x006BE6FF-0x006BE76F), at its turn: a 32 queued
/// for a standing top effect where it has none ([`update_execute_effect`]), only at the creature's own update (its turn,
/// [`crate::world_update::turn_of`]); then [`death_hold`]. `playing` is the creature's playing animation row
/// (`CCObject::GetPlayingAnimation` 0x006956B0), the host's.
pub fn pending_effect(world: &mut World, object: u32, data: &dyn crate::world::game::Data, playing: Option<i32>) {
    update_execute_effect(world, object);
    death_hold(world, object, data, playing);
}

/// A 32 first in a queue with nothing under way begun, as `CCObject::StepCommands` (0x0073D320) begins the next command,
/// where `carry_out` has not (a creature it passed by in its step). Whether it began one.
pub fn begin_execute_effect(world: &mut World, object: u32) -> bool {
    let next = world
        .get(object)
        .filter(|o| o.current.is_none())
        .and_then(|o| o.commands.front())
        .is_some_and(|c| c.kind == EXECUTE_EFFECT);
    if next {
        world.start_next(object);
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
/// The rest of the update's pending-effect block (`CCCreature::Update` 0x006BE725-0x006BE76F), after the queueing: with a
/// valid top effect (+0x48 == 0) that is of the death duration (`SEffectsHolder::HasTopDeathEffect(0)` 0x0079F4A0), a
/// creature whose health (slot 0x120) is still above 0 while its playing animation (`GetPlayingAnimation` 0x006956B0) is not
/// the pause (row 1) and loops (`CCObject::IsAnimationLooping` 0x00695390) has its health set to 0 with the flag 1
/// (`SetCurrentHealth` 0x006A7DD0, slot 0x124: `CCCreatureStats::SetCurrent(7, 0, 1)`), so the health handler applies the
/// death as a fall to 0 does. A heal that landed after the death effect, or an effect order that left the health up, is
/// put right at the creature's next update. Whether it was.
pub fn death_hold(world: &mut World, object: u32, data: &dyn crate::world::game::Data, playing: Option<i32>) -> bool {
    // 0x006BE729 `CALL SEffectsHolder::HasTopDeathEffect(0)`, 0x006BE730 `JZ`; 0x006BE73C slot 0x120 (the health),
    // 0x006BE740 `JLE`; 0x006BE749 `CMP EAX, 0x1; JZ` (the playing animation the pause); 0x006BE758
    // `CALL CCObject::IsAnimationLooping`, 0x006BE75F `JZ`; 0x006BE769 `PUSH 0x1; PUSH 0x0; CALL [EAX+0x124]`.
    let Some(o) = world.get(object) else { return false };
    if !crate::game::effects::has_top_death_effect(o, false) || world.health_of(object) <= 0 {
        return false;
    }
    let Some(row) = playing.filter(|&r| r != crate::game::performing::PAUSE_ROW) else {
        return false;
    };
    let mut f = Functions::new(world);
    f.data = Some(data);
    if !f.animation_loops(object, row) {
        return false;
    }
    f.set_property(
        object,
        crate::game::combat::HEALTH,
        crate::world::properties::CURRENT,
        0.0,
    );
    true
}

/// The 32 under way has its sub-action 51 done (it answers 1): the command ends in success at the creature's next step
/// (`World::complete`; `Commands::ExecuteEffectEnd` 0x00747250, then `Commands::EndShared` 0x00746900: its COMMAND_COMPLETE
/// and the cast record's reset, 0x00695420, in the world's end).
/// Whether it was under way.
pub fn end_execute_effect(world: &mut World, object: u32) -> bool {
    if !executing_effect(world, object) {
        return false;
    }
    world.complete(object, crate::game::commands::SUCCESSFUL);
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

/// The sub-action 51 of a creature's ExecuteEffect under way. The handler keeps its record while the same effect shows (it
/// writes the record only for an effect of another type than int 0: 0x007AAC10), so a record a load put back and the
/// performer has not taken up stands; else it is made of the effect shown (`execute_effect_subaction`).
pub fn executing_effect_subactions(
    world: &crate::world::World,
    object: u32,
) -> Option<Vec<crate::game::commands::Subaction>> {
    // An inactive creature's update and steps do not run (`CCCreature::Update` 0x006BE4B0 returns at once when +0x2C5 is 0,
    // 0x006BE4D9, before the effects' update that queues ExecuteEffect, 0x006BE6FF to 0x006BE70A, and before `StepCommands`): its 32
    // stands queued, as the game's file has it, and is not begun here.
    if !world.get(object)?.active {
        return None;
    }
    let shown = execute_effect_subaction(world, object)?;
    let kept = world.get(object)?.resumed.as_ref().filter(|subs| {
        subs.iter()
            .any(|s| s.kind == shown.kind && s.ints.first() == shown.ints.first())
    });
    Some(kept.cloned().unwrap_or_else(|| vec![shown]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::commands::{CommandData, EXECUTE_EFFECT};
    use crate::game::effects::{DURATION_DEATH, DURATION_TEMPORARY, EffectData};
    use crate::math::Vec3;

    /// anim_base rows of the tests: a loop and a one-shot (`Type` bit 0).
    const LOOP_ROW: i32 = 600;
    const ONE_SHOT_ROW: i32 = 601;

    /// effects.gda's stun (1027: Priority 1, its loop 271) and feign death (1041: Priority 997).
    struct Rows;

    impl crate::world::game::Data for Rows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (136, "Priority", 1027) => Some(1),
                (136, "Priority", 1041) => Some(997),
                (0, "Type", LOOP_ROW) => Some(1),
                (0, "Type", ONE_SHOT_ROW) => Some(0),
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

    fn effect(id: i32, kind: i32, animation: i32) -> EffectData {
        EffectData {
            id,
            kind,
            animation,
            // The stored priority the constructor read from the row (`ReadEffectRow` 0x00A650C0).
            priority: crate::world::game::Data::m2da_int(&Rows, 136, "Priority", kind, "").unwrap_or(0),
            duration_type: DURATION_TEMPORARY,
            ..EffectData::default()
        }
    }

    /// Animation rows for `ReplayEffectAnimation` (0x006964D0): `Type` bit 0 marks a loop, `TransitionTo` links one row to the
    /// next. `tree` is what the creature's own tree says of every clip (`AnimBase::IsAnimationLooping`), none where it has none.
    struct ChainRows {
        tree: Option<bool>,
    }

    /// Fixture: a row that loops.
    const LOOPS: i32 = 700;
    /// Fixture: a one-shot two steps from its loop (710 → 711 → 712).
    const TWO_STEPS: i32 = 710;
    /// Fixture: a one-shot five steps from its loop (720 → … → 725).
    const FIVE_STEPS: i32 = 720;
    /// Fixture: a one-shot six steps from its loop (730 → … → 736).
    const SIX_STEPS: i32 = 730;
    /// Fixture: a one-shot whose TransitionTo leads to row 0, which the table marks looping.
    const TO_ZERO: i32 = 740;
    /// Fixture: a one-shot with no TransitionTo and no loop.
    const DEAD_END: i32 = 750;

    impl crate::world::game::Data for ChainRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            use crate::game::commands::animation::TABLE_ANIMATIONS;
            if table != TABLE_ANIMATIONS {
                return None;
            }
            match (column, row) {
                ("Type", LOOPS | 712 | 725 | 736 | 0) => Some(1),
                ("Type", _) => Some(0),
                ("TransitionTo", 710 | 711) => Some(row + 1),
                ("TransitionTo", 720..=724) => Some(row + 1),
                ("TransitionTo", 730..=735) => Some(row + 1),
                ("TransitionTo", TO_ZERO) => Some(0),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == crate::game::commands::animation::TABLE_ANIMATIONS && column == "AnimName")
                .then(|| format!("anim{row}"))
        }
        fn clip_loops(&self, _: i32, _: i32, _: i32) -> crate::animation::ClipNodeLoops {
            self.tree.map(Some)
        }
    }

    /// An effect at `priority` whose animation is `animation`.
    fn shown(id: i32, animation: i32, priority: i32) -> EffectData {
        EffectData {
            id,
            kind: 1041,
            animation,
            priority,
            duration_type: DURATION_TEMPORARY,
            ..EffectData::default()
        }
    }

    /// What `ReplayEffectAnimation` (0x006964D0) plays on a creature showing the effects given, over [`ChainRows`].
    fn replay(effects: Vec<EffectData>, tree: Option<bool>, play_pause: bool) -> Option<i32> {
        let mut world = World::default();
        let c = world.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "",
            0,
            Vec3::ZERO,
        );
        world.get_mut(c).unwrap().effects = effects.into();
        let rows = ChainRows { tree };
        let mut f = Functions::new(&mut world);
        f.data = Some(&rows);
        f.replay_effect_animation(c, play_pause)
    }

    /// 0x00696551 `JZ 0x00696583`: no top effect animation and playPause unset plays nothing.
    #[test]
    fn replay_effect_animation_0x006964d0_plays_nothing_without_an_animation_or_the_pause() {
        assert_eq!(replay(vec![], None, false), None);
    }

    /// 0x00696558..0x0069657E: no top effect animation and playPause set plays the pause row (1), `PUSH 0x1`.
    #[test]
    fn replay_effect_animation_0x006964d0_plays_the_pause_when_asked_without_an_animation() {
        assert_eq!(replay(vec![], None, true), Some(crate::game::performing::PAUSE_ROW));
    }

    /// 0x006964F2 `JNZ 0x00696512`: a top animation that loops is played as it is.
    #[test]
    fn replay_effect_animation_0x006964d0_plays_a_looping_top_animation_as_it_is() {
        assert_eq!(replay(vec![shown(1, LOOPS, 5)], None, false), Some(LOOPS));
    }

    /// 0x006964F4..0x00696510: a one-shot is followed along TransitionTo (0x005CA6B0) to the first row that loops.
    #[test]
    fn replay_effect_animation_0x006964d0_follows_transition_to_to_the_loop() {
        assert_eq!(replay(vec![shown(1, TWO_STEPS, 5)], None, false), Some(712));
    }

    /// `MOV EBX, 0x5` and `JLE` at 0x006964F6: five steps reach a loop, six do not and nothing is played.
    #[test]
    fn replay_effect_animation_0x006964d0_follows_at_most_five_steps() {
        assert_eq!(replay(vec![shown(1, FIVE_STEPS, 5)], None, false), Some(725));
        assert_eq!(replay(vec![shown(1, SIX_STEPS, 5)], None, false), None);
    }

    /// 0x00696512 `TEST ESI, ESI; JZ`: a chain that reaches row 0 plays nothing even where row 0 counts as looping, and
    /// playPause does not bring in the pause.
    #[test]
    fn replay_effect_animation_0x006964d0_plays_nothing_on_a_chain_to_row_zero() {
        assert_eq!(replay(vec![shown(1, TO_ZERO, 5)], None, false), None);
        assert_eq!(replay(vec![shown(1, TO_ZERO, 5)], None, true), None);
    }

    /// playPause is read only where there is no top animation (0x00696551): a chain that ends on no loop plays nothing.
    #[test]
    fn replay_effect_animation_0x006964d0_ignores_the_pause_with_a_top_animation() {
        assert_eq!(replay(vec![shown(1, DEAD_END, 5)], None, true), None);
    }

    /// `GetTopEffectAnimation` (0x0079F240): the row followed is the top effect's (highest priority), not the latest's.
    #[test]
    fn replay_effect_animation_0x006964d0_replays_the_top_effects_animation() {
        let effects = vec![shown(1, LOOPS, 9), shown(2, TWO_STEPS, 1)];
        assert_eq!(replay(effects, None, false), Some(LOOPS));
    }

    /// `IsAnimationLooping` (0x00695390): the creature's own tree decides over the table's Type bit, for the first row and
    /// each step.
    #[test]
    fn replay_effect_animation_0x006964d0_asks_the_creatures_tree_whether_a_row_loops() {
        assert_eq!(replay(vec![shown(1, TWO_STEPS, 5)], Some(true), false), Some(TWO_STEPS));
        assert_eq!(replay(vec![shown(1, LOOPS, 5)], Some(false), false), None);
    }

    /// `EffectList::AddEffect` (0x00A64900, `JNZ` at 0x00A6492B): an effect invalid as it is listed is not made the top, and the
    /// top removed (`RemoveEffect` 0x00A64840) is found again over every effect, the skipped one included.
    #[test]
    fn effect_list_add_effect_0x00a64900_does_not_make_an_invalid_effect_the_top() {
        /// Fixture: the id of the effect listed valid.
        const LISTED: i32 = 1;
        /// Fixture: the id of the effect listed invalid.
        const REFUSED: i32 = LISTED + 1;
        /// Fixture: the kind of both, a row whose priority is above 0.
        const KIND: i32 = 1041;
        /// Fixture: the animation of both.
        const ANIMATION: i32 = 250;
        let mut world = World::default();
        let holder = world.add(
            crate::world::state::object::ObjectType::Creature,
            "h",
            "",
            0,
            Vec3::ZERO,
        );
        let listed = effect(LISTED, KIND, ANIMATION);
        let refused = EffectData {
            invalid: true,
            top_skipped: true,
            ..effect(REFUSED, KIND, ANIMATION)
        };
        assert!(animation_priority(&listed) > 0);
        let o = world.get_mut(holder).unwrap();
        o.effects.push(listed);
        o.effects.push(refused);
        assert_eq!(top_animation_effect(o).map(|e| e.id), Some(LISTED));
        // An effect made invalid after it was listed stays the top.
        o.effects[0].invalid = true;
        assert_eq!(top_animation_effect(o).map(|e| e.id), Some(LISTED));
        // Taking the top off scans again, over the skipped one too.
        remove_effect(o, 0);
        assert_eq!(top_animation_effect(o).map(|e| e.id), Some(REFUSED));
    }

    /// `General::SafePointer::Get` (0x004621C0) read at creature +0x158 returns the effect the list keeps as its top: the
    /// highest animation priority above 0, the latest of equals.
    #[test]
    fn safe_pointer_get_0x004621c0_returns_the_lists_top_effect() {
        /// Fixture: the stun's kind (priority 1) and the feign death's (priority 997).
        const LOW: i32 = 1027;
        const HIGH: i32 = 1041;
        /// Fixture: the animation of every effect.
        const ANIMATION: i32 = 250;
        let mut world = World::default();
        let holder = world.add(
            crate::world::state::object::ObjectType::Creature,
            "h",
            "",
            0,
            Vec3::ZERO,
        );
        let o = world.get_mut(holder).unwrap();
        o.effects.push(effect(1, LOW, ANIMATION));
        o.effects.push(effect(2, HIGH, ANIMATION));
        o.effects.push(effect(3, HIGH, ANIMATION));
        o.effects.push(effect(4, LOW, ANIMATION));
        assert_eq!(top_animation_effect(o).map(|e| e.id), Some(3));
    }

    /// A creature listing `effects`, in order, for `FindTopAnimationEffect` (0x00A64640) to scan.
    fn listing(effects: Vec<EffectData>) -> (World, u32) {
        let mut world = World::default();
        let holder = world.add(
            crate::world::state::object::ObjectType::Creature,
            "h",
            "",
            0,
            Vec3::ZERO,
        );
        world.get_mut(holder).unwrap().effects = effects.into();
        (world, holder)
    }

    /// The id of the top `FindTopAnimationEffect` (0x00A64640) answers over `effects`.
    fn top_id(effects: Vec<EffectData>) -> Option<i32> {
        let (world, holder) = listing(effects);
        top_animation_effect(world.get(holder).unwrap()).map(|e| e.id)
    }

    /// `FindTopAnimationEffect` (0x00A64640, `CMP ECX, EAX; JLE` at 0x00A646BA): the highest priority is the top wherever it
    /// stands, an earlier effect taking it from a later one only at a strictly greater priority.
    #[test]
    fn find_top_animation_effect_0x00a64640_answers_the_highest_priority() {
        assert_eq!(top_id(vec![shown(1, LOOPS, 9), shown(2, LOOPS, 3)]), Some(1));
        assert_eq!(top_id(vec![shown(1, LOOPS, 3), shown(2, LOOPS, 9)]), Some(2));
        assert_eq!(
            top_id(vec![shown(1, LOOPS, 3), shown(2, LOOPS, 9), shown(3, LOOPS, 5)]),
            Some(2)
        );
    }

    /// 0x00A64661 to 0x00A646CD: the scan runs from the back and keeps the first of equals it meets, so the latest listed of
    /// equal priority is the top.
    #[test]
    fn find_top_animation_effect_0x00a64640_takes_the_latest_of_equals() {
        assert_eq!(
            top_id(vec![shown(1, LOOPS, 5), shown(2, LOOPS, 5), shown(3, LOOPS, 2)]),
            Some(2)
        );
        assert_eq!(
            top_id(vec![shown(1, LOOPS, 5), shown(2, LOOPS, 5), shown(3, LOOPS, 5)]),
            Some(3)
        );
    }

    /// `TEST EAX, EAX; JLE` at 0x00A6469E: a priority of 0 or below is never the top, so a list of only those has none
    /// (EBP 0 returned at 0x00A646D1); a type of 12 and up with no animation has priority 0 whatever it stores (0x00A65395).
    #[test]
    fn find_top_animation_effect_0x00a64640_passes_over_priorities_below_1() {
        assert_eq!(top_id(vec![shown(1, LOOPS, 0), shown(2, LOOPS, -4)]), None);
        assert_eq!(
            top_id(vec![shown(1, LOOPS, 1), shown(2, LOOPS, -4), shown(3, LOOPS, 0)]),
            Some(1)
        );
        assert_eq!(top_id(vec![shown(1, LOOPS, 2), shown(2, 0, 9)]), Some(1));
        assert_eq!(top_id(vec![]), None);
    }

    /// `GetAnimationPriority` (0x00A65380, `MOV EAX, 0x3e7` at 0x00A65386): a death-duration effect ranks at 999 whatever it
    /// stores, above a later paralysis' 998.
    #[test]
    fn find_top_animation_effect_0x00a64640_ranks_a_death_above_a_paralysis() {
        let death = EffectData {
            duration_type: DURATION_DEATH,
            ..shown(1, LOOPS, 0)
        };
        let paralysis = EffectData {
            id: 2,
            kind: TYPE_PARALYZE,
            priority: PARALYZE_PRIORITY,
            ..EffectData::default()
        };
        assert_eq!(DEATH_PRIORITY, PARALYZE_PRIORITY + 1);
        assert_eq!(top_id(vec![death, paralysis]), Some(1));
    }

    /// The scan (0x00A64670 to 0x00A646CD) tests no effect's validity: an invalid effect of the highest priority is the top.
    #[test]
    fn find_top_animation_effect_0x00a64640_counts_an_invalid_effect() {
        let invalid = EffectData {
            invalid: true,
            ..shown(2, LOOPS, 9)
        };
        assert_eq!(top_id(vec![shown(1, LOOPS, 5), invalid]), Some(2));
    }

    /// `General::SafePointer::Get` (0x004621C0) returns the null it holds untested: a list with no top gives none.
    #[test]
    fn safe_pointer_get_0x004621c0_gives_none_where_the_list_has_no_top() {
        /// Fixture: a kind with no row, so priority 0.
        const NO_ROW: i32 = 5000;
        /// Fixture: the animation.
        const ANIMATION: i32 = 250;
        let mut world = World::default();
        let holder = world.add(
            crate::world::state::object::ObjectType::Creature,
            "h",
            "",
            0,
            Vec3::ZERO,
        );
        let o = world.get_mut(holder).unwrap();
        assert!(top_animation_effect(o).is_none());
        o.effects.push(effect(1, NO_ROW, ANIMATION));
        assert_eq!(animation_priority(&o.effects[0]), 0);
        assert!(top_animation_effect(o).is_none());
        assert!(!shows_an_effect(&world, holder));
    }

    /// `Stub::GetDword_0x34` (0x00A53690) gives the effect's animation as it is: `QueueExecuteEffect` (0x00695F20) puts it at
    /// an INSTANT effect's ExecuteEffect int 1, beside its priority at int 2.
    #[test]
    fn get_dword_0x34_0x00a53690_puts_the_animation_at_the_commands_int_1() {
        /// Fixture: the feign death's kind (priority 997).
        const KIND: i32 = 1041;
        /// Fixture: the animation.
        const ANIMATION: i32 = 250;
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "", 0, Vec3::ZERO);
        let e = EffectData {
            duration_type: DURATION_INSTANT,
            ..effect(1, KIND, ANIMATION)
        };
        let priority = animation_priority(&e);
        world.get_mut(c).unwrap().effects.push(e);
        assert!(update_execute_effect(&mut world, c));
        let o = world.get(c).unwrap();
        let command = o.commands.iter().find(|q| q.kind == EXECUTE_EFFECT).unwrap();
        assert_eq!(command.ints[1], ANIMATION);
        assert_eq!(command.ints[2], priority);
    }

    /// `CGameEffect::GetAnimationPriority` (0x00A65380) reads the animation through 0x00A53690: an effect of a type above
    /// the native ones with animation 0 has priority 0 whatever it stores, so it is no top and queues no ExecuteEffect.
    #[test]
    fn get_dword_0x34_0x00a53690_no_animation_gives_priority_0() {
        /// Fixture: the feign death's kind (priority 997), a type above the native ones.
        const KIND: i32 = 1041;
        let e = effect(1, KIND, 0);
        assert!(e.priority > 0);
        assert_eq!(animation_priority(&e), 0);
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "", 0, Vec3::ZERO);
        world.get_mut(c).unwrap().effects.push(e);
        assert!(top_animation_effect(world.get(c).unwrap()).is_none());
        assert!(!update_execute_effect(&mut world, c));
        assert!(!world.get(c).unwrap().commands.iter().any(|q| q.kind == EXECUTE_EFFECT));
    }

    /// A creature showing a valid top effect, whose update asks `HasCommandOfType(0x20)` (0x006BE714) before it queues one,
    /// with `current` under way and `queued` waiting.
    fn has_command_world(current: Option<i32>, queued: &[i32]) -> (World, u32) {
        /// Fixture: the feign death's kind (priority 997).
        const KIND: i32 = 1041;
        /// Fixture: the animation.
        const ANIMATION: i32 = 250;
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "", 0, Vec3::ZERO);
        let o = world.get_mut(c).unwrap();
        o.effects.push(effect(1, KIND, ANIMATION));
        let command = |kind| CommandData {
            kind,
            ..Default::default()
        };
        o.current = current.map(command);
        o.commands = queued.iter().copied().map(command).collect();
        (world, c)
    }

    /// `CCObject::HasCommandOfType` (0x0073C650): the command under way of the type asked (`GetCurrentCommandType` 0x0073C600,
    /// `CMP EAX, EDI; JZ` at 0x0073C664) answers true, so the update queues no second ExecuteEffect.
    #[test]
    fn has_command_of_type_0x0073c650_finds_the_command_under_way() {
        let (mut world, c) = has_command_world(Some(EXECUTE_EFFECT), &[]);
        assert!(!update_execute_effect(&mut world, c));
        let o = world.get(c).unwrap();
        assert!(o.commands.is_empty(), "nothing queued");
    }

    /// `HasCommandOfType` (0x0073C650) searches the whole queue (+0x2CC, the byte +2 compared at 0x0073C694, `GetNext`
    /// 0x0071C190 to the end): an ExecuteEffect queued behind other commands, under a command of another type, answers true.
    #[test]
    fn has_command_of_type_0x0073c650_finds_a_queued_command_anywhere() {
        use crate::game::commands::WAIT;
        let (mut world, c) = has_command_world(Some(WAIT), &[WAIT, WAIT, EXECUTE_EFFECT]);
        assert!(!update_execute_effect(&mut world, c));
        let o = world.get(c).unwrap();
        assert_eq!(o.commands.len(), 3, "the queue as it was");
        assert_eq!(o.current.as_ref().map(|q| q.kind), Some(WAIT));
    }

    /// `HasCommandOfType` (0x0073C650) answers false (BL 0 at 0x0073C66B) where neither the command under way nor any queued
    /// one is of the type, and where the object has no commands at all: the update then queues the ExecuteEffect.
    #[test]
    fn has_command_of_type_0x0073c650_answers_false_without_one() {
        use crate::game::commands::WAIT;
        let (mut world, c) = has_command_world(None, &[]);
        assert!(update_execute_effect(&mut world, c));
        assert!(world.get(c).unwrap().commands.iter().any(|q| q.kind == EXECUTE_EFFECT));
        let (mut world, c) = has_command_world(Some(WAIT), &[WAIT]);
        assert!(update_execute_effect(&mut world, c));
        assert!(world.get(c).unwrap().commands.iter().any(|q| q.kind == EXECUTE_EFFECT));
    }

    /// `General::SafePointer::Get` (0x004621C0) only reads: the effects and their order are as they were after it.
    #[test]
    fn safe_pointer_get_0x004621c0_changes_nothing() {
        /// Fixture: the stun's kind and the feign death's.
        const LOW: i32 = 1027;
        const HIGH: i32 = 1041;
        /// Fixture: the animation.
        const ANIMATION: i32 = 250;
        let mut world = World::default();
        let holder = world.add(
            crate::world::state::object::ObjectType::Creature,
            "h",
            "",
            0,
            Vec3::ZERO,
        );
        let o = world.get_mut(holder).unwrap();
        o.effects.push(effect(1, HIGH, ANIMATION));
        o.effects.push(effect(2, LOW, ANIMATION));
        let before = o.effects.clone();
        assert_eq!(top_animation_effect(o).map(|e| e.id), Some(1));
        assert_eq!(top_animation_effect(o).map(|e| e.id), Some(1));
        assert!(shows_an_effect(&world, holder));
        assert_eq!(world.get(holder).unwrap().effects, before);
    }

    /// What `ReplayEffectAnimation` (0x006964D0) plays on `c` with [`Rows`], the caller of `GetTopEffectAnimation` (0x0079F240).
    fn replay_with_rows(world: &mut World, c: u32, play_pause: bool) -> Option<i32> {
        let mut f = Functions::new(world);
        f.data = Some(&Rows);
        f.replay_effect_animation(c, play_pause)
    }

    /// `EffectsHolder::GetTopEffectAnimation` (0x0079F240) answers the top effect's +0x34 as it is stored (`GetDword_0x34`
    /// 0x00A53690): a paralysis on top has its stored animation answered, not the 0 that sub-action 51 plays for one.
    #[test]
    fn get_top_effect_animation_0x0079f240_answers_the_stored_animation() {
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "", 0, Vec3::ZERO);
        world.get_mut(c).unwrap().effects.push(EffectData {
            priority: PARALYZE_PRIORITY,
            ..effect(1, TYPE_PARALYZE, LOOP_ROW)
        });
        assert_eq!(
            top_animation_effect(world.get(c).unwrap()).map(|e| e.animation),
            Some(LOOP_ROW)
        );
        assert_eq!(replay_with_rows(&mut world, c, false), Some(LOOP_ROW));
    }

    /// The animation `GetTopEffectAnimation` (0x0079F240) answers is the list top's (0x004621C0): the effect of the highest
    /// animation priority, whatever its place, and of equals the latest listed.
    #[test]
    fn get_top_effect_animation_0x0079f240_reads_the_lists_top() {
        /// Fixture: effects.gda's stun (Priority 1) and feign death (Priority 997) in [`Rows`].
        const LOW: i32 = 1027;
        const HIGH: i32 = 1041;
        /// Fixture: two animations.
        const FIRST: i32 = 250;
        const SECOND: i32 = 251;
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "", 0, Vec3::ZERO);
        let o = world.get_mut(c).unwrap();
        o.effects.push(effect(1, HIGH, FIRST));
        o.effects.push(effect(2, LOW, SECOND));
        assert_eq!(top_animation_effect(o).map(|e| e.animation), Some(FIRST));
        o.effects.clear();
        o.effects.push(effect(1, LOW, FIRST));
        o.effects.push(effect(2, LOW, SECOND));
        assert_eq!(top_animation_effect(o).map(|e| e.animation), Some(SECOND));
    }

    /// With no top effect (`SafePointer::Get` null, `JZ` at 0x0079F257) `GetTopEffectAnimation` (0x0079F240) answers 0: an effect
    /// of priority 0 is no top, so `ReplayEffectAnimation` (0x006964D0) plays the pause where asked and else nothing, not the
    /// effect's animation.
    #[test]
    fn get_top_effect_animation_0x0079f240_answers_0_without_a_top() {
        /// Fixture: a kind with no row, so priority 0.
        const NO_ROW: i32 = 5000;
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "", 0, Vec3::ZERO);
        world.get_mut(c).unwrap().effects.push(effect(1, NO_ROW, LOOP_ROW));
        assert!(top_animation_effect(world.get(c).unwrap()).is_none());
        assert_eq!(replay_with_rows(&mut world, c, false), None);
        assert_eq!(
            replay_with_rows(&mut world, c, true),
            Some(crate::game::performing::PAUSE_ROW)
        );
    }

    /// A holder with no effects at all (its list empty, the same 0 as slot +0x4 giving none, `JZ` at 0x0079F24C) answers 0:
    /// `ReplayEffectAnimation` (0x006964D0) plays the pause where asked, else nothing.
    #[test]
    fn get_top_effect_animation_0x0079f240_answers_0_with_no_effects() {
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "", 0, Vec3::ZERO);
        assert!(top_animation_effect(world.get(c).unwrap()).is_none());
        assert_eq!(replay_with_rows(&mut world, c, false), None);
        assert_eq!(
            replay_with_rows(&mut world, c, true),
            Some(crate::game::performing::PAUSE_ROW)
        );
    }

    /// Fixture: the ability that makes an effect sync in [`TryStartRows`].
    const TRY_START_ABILITY: i32 = 90036;
    /// Fixture: the new effect's animation priority.
    const SYNC_PRIORITY: i32 = 2;

    /// Rows where [`TRY_START_ABILITY`] is a sync ability (`CGameEffect::IsSync` 0x00A653D0, [`crate::game::sync::is_sync`]) and nothing else is.
    struct TryStartRows;
    impl crate::world::game::Data for TryStartRows {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, row: i32, _: &str) -> Option<f32> {
            (row == TRY_START_ABILITY).then_some(1.0)
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// A sync effect of the given id and priority, with an animation.
    fn try_start_sync_effect(id: i32, priority: i32) -> EffectData {
        EffectData {
            ability: TRY_START_ABILITY,
            priority,
            ..effect(id, EFFECT_KNOCKDOWN, LOOP_ROW)
        }
    }

    /// A creature holder in an area, no effects and no commands.
    fn try_start_world() -> (World, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let holder = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        (world, holder)
    }

    /// `EffectsHolder::TryStartEffectAnimation` (0x0079F180): a holder whose slot +4 gives no object answers false at once
    /// (`JZ` at 0x0079F193); one that is no object of the world has none.
    #[test]
    fn try_start_effect_animation_0x0079f180_refuses_a_holder_with_no_object() {
        let (world, holder) = try_start_world();
        let new = try_start_sync_effect(1, SYNC_PRIORITY);
        assert!(try_start_effect_animation(&world, &TryStartRows, holder, &new));
        assert!(!try_start_effect_animation(&world, &TryStartRows, u32::MAX - 1, &new));
        assert!(!try_start_effect_animation(&world, &TryStartRows, OBJECT_INVALID, &new));
    }

    /// `TryStartEffectAnimation` (0x0079F180) refuses where the holder's top effect has an animation priority strictly above the
    /// new effect's (signed `CMP EBP, EAX; JG` at 0x0079F1B6); a top of the same priority does not refuse. A death-duration top
    /// has priority 999 (`GetAnimationPriority` 0x00A65380, [`DEATH_PRIORITY`]) whatever it stores, and refuses.
    #[test]
    fn try_start_effect_animation_0x0079f180_refuses_under_a_top_strictly_above() {
        let new = try_start_sync_effect(1, SYNC_PRIORITY);
        let (mut world, holder) = try_start_world();
        world
            .get_mut(holder)
            .unwrap()
            .effects
            .push(try_start_sync_effect(2, SYNC_PRIORITY));
        assert!(
            try_start_effect_animation(&world, &TryStartRows, holder, &new),
            "equal: not above"
        );
        world
            .get_mut(holder)
            .unwrap()
            .effects
            .push(try_start_sync_effect(3, SYNC_PRIORITY + 1));
        assert!(!try_start_effect_animation(&world, &TryStartRows, holder, &new));
        let (mut world, holder) = try_start_world();
        world.get_mut(holder).unwrap().effects.push(EffectData {
            duration_type: DURATION_DEATH,
            ..try_start_sync_effect(2, 0)
        });
        assert!(!try_start_effect_animation(&world, &TryStartRows, holder, &new));
        // A new effect of the death top's own priority is not under one strictly above: it passes.
        let higher = try_start_sync_effect(4, DEATH_PRIORITY);
        assert!(try_start_effect_animation(&world, &TryStartRows, holder, &higher));
    }

    /// With no top effect (`SafePointer::Get` 0x004621C0 null, `JZ` at 0x0079F1A3) `TryStartEffectAnimation` (0x0079F180) skips
    /// the priority test: the sync effect starts on an empty list. An effect of a type above the native ones with no animation
    /// has priority 0 (0x00A65380) and is no top, so it refuses nothing whatever priority it stores.
    #[test]
    fn try_start_effect_animation_0x0079f180_skips_the_priority_test_without_a_top() {
        let (mut world, holder) = try_start_world();
        assert!(try_start_effect_animation(
            &world,
            &TryStartRows,
            holder,
            &try_start_sync_effect(1, SYNC_PRIORITY)
        ));
        world.get_mut(holder).unwrap().effects.push(EffectData {
            ability: TRY_START_ABILITY,
            priority: SYNC_PRIORITY + 1,
            ..effect(2, EFFECT_KNOCKDOWN, 0)
        });
        assert!(top_animation_effect(world.get(holder).unwrap()).is_none());
        assert!(try_start_effect_animation(
            &world,
            &TryStartRows,
            holder,
            &try_start_sync_effect(3, SYNC_PRIORITY)
        ));
    }

    /// An effect that is not sync (`CGameEffect::IsSync` 0x00A653D0 false, `JZ` at 0x0079F1C4) never starts from
    /// `TryStartEffectAnimation` (0x0079F180), even on a holder with no top and no commands.
    #[test]
    fn try_start_effect_animation_0x0079f180_refuses_an_effect_not_sync() {
        let (world, holder) = try_start_world();
        let plain = EffectData {
            ability: 0,
            ..try_start_sync_effect(1, SYNC_PRIORITY)
        };
        assert!(!try_start_effect_animation(&world, &TryStartRows, holder, &plain));
    }

    /// Past its tests `TryStartEffectAnimation` (0x0079F180) answers the holder's slot 0x68 (tail `JMP EDX` at 0x0079F1D0),
    /// `CCObject::IsNotDeathblowing` (0x006953C0): the deathblow under way refuses (`GetCurrentCommandType` 0x0073C600 reads
    /// the command under way alone); one queued, with none begun or behind another command, does not.
    #[test]
    fn try_start_effect_animation_0x0079f180_answers_is_not_deathblowing() {
        use crate::game::commands::{DEATHBLOW, WAIT};
        let new = try_start_sync_effect(1, SYNC_PRIORITY);
        let (mut world, holder) = try_start_world();
        world.get_mut(holder).unwrap().current = Some(command(DEATHBLOW));
        assert!(!try_start_effect_animation(&world, &TryStartRows, holder, &new));
        world.get_mut(holder).unwrap().current = None;
        world.get_mut(holder).unwrap().commands.push_back(command(DEATHBLOW));
        assert!(try_start_effect_animation(&world, &TryStartRows, holder, &new));
        world.get_mut(holder).unwrap().current = Some(command(WAIT));
        assert!(try_start_effect_animation(&world, &TryStartRows, holder, &new));
    }

    /// A command of a type, nothing else set.
    fn command(kind: i32) -> CommandData {
        CommandData {
            kind,
            ..CommandData::default()
        }
    }

    /// A creature in a world, with no command.
    fn idle(world: &mut World) -> u32 {
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO)
    }

    /// `IsNotDeathblowing` (0x006953C0): the deathblow under way is deathblowing (`CMP EAX, 0x26` at 0x006953C8).
    #[test]
    fn is_not_deathblowing_0x006953c0_is_false_with_the_deathblow_under_way() {
        let mut world = World::default();
        let c = idle(&mut world);
        world.get_mut(c).unwrap().current = Some(command(crate::game::commands::DEATHBLOW));
        assert!(!is_not_deathblowing(&world, c));
    }

    /// The type read is the command under way's (the `CurrentActionQueue`'s first word, +0x2DC, `GetCurrentCommandType`
    /// 0x0073C600): a deathblow queued next with none begun is not it.
    #[test]
    fn is_not_deathblowing_0x006953c0_is_true_with_the_deathblow_queued_next_and_none_begun() {
        let mut world = World::default();
        let c = idle(&mut world);
        world
            .get_mut(c)
            .unwrap()
            .commands
            .push_back(command(crate::game::commands::DEATHBLOW));
        assert!(is_not_deathblowing(&world, c));
    }

    /// Another type under way is not deathblowing, a deathblow queued behind it included.
    #[test]
    fn is_not_deathblowing_0x006953c0_is_true_with_another_command_at_the_head() {
        let mut world = World::default();
        let c = idle(&mut world);
        world.get_mut(c).unwrap().current = Some(command(crate::game::commands::ATTACK));
        world
            .get_mut(c)
            .unwrap()
            .commands
            .push_back(command(crate::game::commands::DEATHBLOW));
        assert!(is_not_deathblowing(&world, c));
        let queued = idle(&mut world);
        world
            .get_mut(queued)
            .unwrap()
            .commands
            .push_back(command(crate::game::commands::WAIT));
        world
            .get_mut(queued)
            .unwrap()
            .commands
            .push_back(command(crate::game::commands::DEATHBLOW));
        assert!(is_not_deathblowing(&world, queued));
    }

    /// A top effect of a scripted type with an animation, a priority, a duration type and a creator.
    fn shown_of_duration(duration_type: i32) -> EffectData {
        EffectData {
            id: 1,
            kind: 1027,
            animation: 7,
            priority: 5,
            duration_type,
            creator: 9,
            ..EffectData::default()
        }
    }

    /// A creature showing `e` as its top effect, queued an ExecuteEffect for it (`QueueExecuteEffect` 0x00695F20, through
    /// `CCCreature::Update`'s own queuing): the command it got.
    fn queued_for(world: &mut World, c: u32, e: EffectData) -> CommandData {
        world.get_mut(c).unwrap().effects.push(e);
        assert!(update_execute_effect(world, c));
        world.get(c).unwrap().commands[0].clone()
    }

    /// `QueueExecuteEffect` (0x00695F20): an ExecuteEffect (0x20) in front of the queue (front 1, 0x00695FB6), ahead of what
    /// was queued.
    #[test]
    fn queue_execute_effect_0x00695f20_puts_an_execute_effect_in_front() {
        let mut world = World::default();
        let c = idle(&mut world);
        let behind = CommandData {
            is_static: true,
            ..command(crate::game::commands::WAIT)
        };
        world.get_mut(c).unwrap().commands.push_back(behind);
        let queued = queued_for(&mut world, c, shown_of_duration(DURATION_TEMPORARY));
        assert_eq!(queued.kind, EXECUTE_EFFECT);
        let kinds: Vec<i32> = world.get(c).unwrap().commands.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, [EXECUTE_EFFECT, crate::game::commands::WAIT]);
    }

    /// The command is static (argument 4, 0x00695FB4) and not the player's (argument 5, 0x00695FB2).
    #[test]
    fn queue_execute_effect_0x00695f20_queues_it_static_and_not_the_players() {
        let mut world = World::default();
        let c = idle(&mut world);
        let queued = queued_for(&mut world, c, shown_of_duration(DURATION_TEMPORARY));
        assert!(queued.is_static);
        assert!(!queued.player_issued);
    }

    /// commands.gda's add behaviour for ExecuteEffect (override -1, 0x00695FB0; row 32 is 2): a hard clear first, the command
    /// under way and the queued ones that are not static dropped, the static ones kept.
    #[test]
    fn queue_execute_effect_0x00695f20_hard_clears_what_is_not_static() {
        let mut world = World::default();
        let c = idle(&mut world);
        let kept = CommandData {
            is_static: true,
            ..command(crate::game::commands::PLAY_ANIMATION)
        };
        let o = world.get_mut(c).unwrap();
        o.current = Some(command(crate::game::commands::WAIT));
        o.commands.push_back(command(crate::game::commands::ATTACK));
        o.commands.push_back(kept);
        queued_for(&mut world, c, shown_of_duration(DURATION_TEMPORARY));
        let o = world.get(c).unwrap();
        assert!(o.current.is_none());
        let kinds: Vec<i32> = o.commands.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, [EXECUTE_EFFECT, crate::game::commands::PLAY_ANIMATION]);
    }

    /// An INSTANT effect (0x00695F71): int 1 its animation (+0x34), int 2 its animation priority (`GetAnimationPriority`
    /// 0x00A65380).
    #[test]
    fn queue_execute_effect_0x00695f20_gives_an_instant_effects_animation_and_priority() {
        let mut world = World::default();
        let c = idle(&mut world);
        let e = shown_of_duration(DURATION_INSTANT);
        let queued = queued_for(&mut world, c, e.clone());
        assert_eq!(queued.ints.get(1), Some(&e.animation));
        assert_eq!(queued.ints.get(2), Some(&animation_priority(&e)));
    }

    /// An INSTANT effect's creator (+0x40) is object 1 (0x00695FA9).
    #[test]
    fn queue_execute_effect_0x00695f20_gives_an_instant_effects_creator_as_object_1() {
        let mut world = World::default();
        let c = idle(&mut world);
        let e = shown_of_duration(DURATION_INSTANT);
        let queued = queued_for(&mut world, c, e.clone());
        assert_eq!(queued.objects.get(1), Some(&e.creator));
    }

    /// Any other duration type fills nothing (`JNZ` at 0x00695F7D).
    #[test]
    fn queue_execute_effect_0x00695f20_gives_no_data_for_an_effect_that_is_not_instant() {
        let mut world = World::default();
        let c = idle(&mut world);
        let queued = queued_for(&mut world, c, shown_of_duration(DURATION_TEMPORARY));
        assert!(queued.ints.is_empty());
        assert!(queued.objects.is_empty());
    }

    /// An empty list gives type 0 (0x0073C60A), not the deathblow's: not deathblowing.
    #[test]
    fn is_not_deathblowing_0x006953c0_is_true_with_no_command() {
        let mut world = World::default();
        let c = idle(&mut world);
        assert!(is_not_deathblowing(&world, c));
    }

    /// The tables `OnSyncEffectApplied` (0x006B9170) reads: apr_base's OverrideTree, named for one appearance row and empty
    /// for another, and syncabilityanimations' DwarfOffset of one ability.
    struct SyncRows;

    /// Fixture: an appearance row whose OverrideTree names a sync tree.
    const TREE_ROW: i32 = 40;
    /// Fixture: an appearance row whose OverrideTree is empty.
    const EMPTY_TREE_ROW: i32 = 41;
    /// Fixture: the sync ability, its DwarfOffset.
    const SYNC_ABILITY: i32 = 90;
    const TABLE_OFFSET: f32 = 1.4;
    /// Fixture: a dwarf offset the holder's record holds before the start.
    const HELD_OFFSET: f32 = 2.0;

    impl crate::world::game::Data for SyncRows {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            (table == crate::game::sync::TABLE_SYNC_ABILITIES
                && column == crate::game::combat::deathblow::COLUMN_DWARF_OFFSET
                && row == SYNC_ABILITY)
                .then_some(TABLE_OFFSET)
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            match (table, column, row) {
                (crate::TABLE_APPEARANCE, "OverrideTree", TREE_ROW) => Some("sync_tree".to_owned()),
                (crate::TABLE_APPEARANCE, "OverrideTree", EMPTY_TREE_ROW) => Some(String::new()),
                _ => None,
            }
        }
    }

    /// A sync effect made by `creator` with `partner` its object 1, its engine ints 0 and 3.
    fn sync_effect(creator: u32, partner: u32, int0: i32, int3: i32) -> EffectData {
        EffectData {
            creator,
            ability: SYNC_ABILITY,
            objects: vec![OBJECT_INVALID, partner],
            engine: crate::game::effects::EngineArguments {
                ints: vec![int0, 0, 0, int3],
                ..Default::default()
            },
            ..EffectData::default()
        }
    }

    fn mark(e: &EffectData, flag: usize) -> bool {
        e.marks.get(flag) == Some(&1)
    }

    /// `OnSyncEffectApplied` 0x006B91B5..0x006B9217: a creator that is a creature other than the holder and names a sync tree
    /// lends it, flag 1 set.
    #[test]
    fn on_sync_effect_applied_0x006b9217_marks_the_creators_sync_tree_lent() {
        let mut w = World::default();
        let holder = w.add(ObjectType::Creature, "h", "", 0, Vec3::ZERO);
        let creator = w.add(ObjectType::Creature, "c", "", 0, Vec3::ZERO);
        w.get_mut(creator).unwrap().appearance = TREE_ROW;
        let mut e = sync_effect(creator, holder, 0, 0);
        s_effects_holder_on_sync_effect_applied(&mut w, &SyncRows, holder, &mut e);
        assert!(mark(&e, SYNC_FLAG_TREE_ADDED));
    }

    /// 0x006B91CC (no creature by the id), 0x006B91EE (the holder's own id) and 0x006B91FE (`GetSyncTreeName` false: an empty
    /// OverrideTree or none): no tree is lent and flag 1 stays clear.
    #[test]
    fn on_sync_effect_applied_0x006b91ee_lends_no_tree_of_the_holder_a_non_creature_or_an_empty_name() {
        let mut w = World::default();
        let holder = w.add(ObjectType::Creature, "h", "", 0, Vec3::ZERO);
        w.get_mut(holder).unwrap().appearance = TREE_ROW;
        let door = w.add(ObjectType::Placeable, "d", "", 0, Vec3::ZERO);
        w.get_mut(door).unwrap().appearance = TREE_ROW;
        let empty = w.add(ObjectType::Creature, "e", "", 0, Vec3::ZERO);
        w.get_mut(empty).unwrap().appearance = EMPTY_TREE_ROW;
        let unnamed = w.add(ObjectType::Creature, "u", "", 0, Vec3::ZERO);
        for creator in [holder, door, empty, unnamed] {
            let mut e = sync_effect(creator, holder, 0, 0);
            s_effects_holder_on_sync_effect_applied(&mut w, &SyncRows, holder, &mut e);
            assert!(!mark(&e, SYNC_FLAG_TREE_ADDED), "creator {creator}");
        }
    }

    /// 0x006B9269..0x006B928F: with int 3 set and the holder the creator, its record's dwarf offset goes back to 1.0, then the
    /// table's DwarfOffset is taken where the partner is a dwarf (`SetDwarfOffsetFromTable(0x65, ability, partner)`).
    #[test]
    fn on_sync_effect_applied_0x006b928f_sets_the_creators_dwarf_offset() {
        let mut w = World::default();
        let holder = w.add(ObjectType::Creature, "h", "", 0, Vec3::ZERO);
        let human = w.add(ObjectType::Creature, "p", "", 0, Vec3::ZERO);
        let dwarf = w.add(ObjectType::Creature, "d", "", 0, Vec3::ZERO);
        w.get_mut(dwarf).unwrap().appearance = crate::game::combat::deathblow::DWARF_APPEARANCE;
        let offset = |w: &World| w.sync_align(holder).and_then(|s| s.record()).map(|r| r.dwarf_offset);
        w.sync_align_mut(holder).set_dwarf_offset(HELD_OFFSET);
        let mut e = sync_effect(holder, human, 0, 1);
        s_effects_holder_on_sync_effect_applied(&mut w, &SyncRows, holder, &mut e);
        assert_eq!(
            offset(&w),
            Some(1.0),
            "back to 1.0 (0x006B9279); a partner no dwarf takes no table value"
        );
        w.sync_align_mut(holder).set_dwarf_offset(HELD_OFFSET);
        let mut e = sync_effect(holder, dwarf, 0, 1);
        s_effects_holder_on_sync_effect_applied(&mut w, &SyncRows, holder, &mut e);
        assert_eq!(offset(&w), Some(TABLE_OFFSET));
    }

    /// 0x006B9267 (another creature made it) and 0x006B924A (int 3 clear, the placed one-shot's branch): the dwarf offset is not
    /// touched here.
    #[test]
    fn on_sync_effect_applied_0x006b9267_leaves_the_dwarf_offset_of_another_creator_or_int_3_clear() {
        let mut w = World::default();
        let holder = w.add(ObjectType::Creature, "h", "", 0, Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "o", "", 0, Vec3::ZERO);
        w.get_mut(other).unwrap().appearance = crate::game::combat::deathblow::DWARF_APPEARANCE;
        w.sync_align_mut(holder).set_dwarf_offset(HELD_OFFSET);
        let offset = |w: &World| w.sync_align(holder).and_then(|s| s.record()).map(|r| r.dwarf_offset);
        let mut made_by_other = sync_effect(other, other, 0, 1);
        s_effects_holder_on_sync_effect_applied(&mut w, &SyncRows, holder, &mut made_by_other);
        assert_eq!(offset(&w), Some(HELD_OFFSET));
        let mut interpolated = sync_effect(holder, other, 0, 0);
        s_effects_holder_on_sync_effect_applied(&mut w, &SyncRows, holder, &mut interpolated);
        assert_eq!(offset(&w), Some(HELD_OFFSET));
    }

    /// `SetFlag(0, 1)` at 0x006B92C6: flag 0 (the clip started) is set on every branch, int 3 set or clear, the holder the
    /// creator or not; so sub-action 51 plays the effect's animation as it is ([`effect_start_row`]).
    #[test]
    fn on_sync_effect_applied_0x006b92c6_marks_the_clip_started_on_every_branch() {
        let mut w = World::default();
        let holder = w.add(ObjectType::Creature, "h", "", 0, Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "o", "", 0, Vec3::ZERO);
        for (creator, int3) in [(holder, 0), (holder, 1), (other, 0), (other, 1)] {
            let mut e = sync_effect(creator, other, 0, int3);
            s_effects_holder_on_sync_effect_applied(&mut w, &SyncRows, holder, &mut e);
            assert!(mark(&e, SYNC_FLAG_STARTED), "creator {creator}, int 3 {int3}");
        }
    }

    /// 0x006B92D4..0x006B92EC: int 0 at 1 sets flag 2, the controller's interaction count to 0 and the manual placement byte.
    #[test]
    fn on_sync_effect_applied_0x006b92ec_takes_the_holder_out_with_int_0_at_1() {
        let mut w = World::default();
        let holder = w.add(ObjectType::Creature, "h", "", 0, Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "o", "", 0, Vec3::ZERO);
        let mut e = sync_effect(other, other, UNCOLLIDE, 0);
        s_effects_holder_on_sync_effect_applied(&mut w, &SyncRows, holder, &mut e);
        assert!(mark(&e, SYNC_FLAG_UNCOLLIDED));
        let o = w.get(holder).unwrap();
        assert_eq!(o.state.get(crate::ai::movement::INTERACTION_COUNT), Some(&0));
        assert_eq!(o.state.get(crate::ai::movement::MANUAL_PLACEMENT), Some(&1));
    }

    /// `JNZ` at 0x006B92D7: int 0 at any value but 1 (0, 2) leaves flag 2 clear and the count and the placement as they were.
    #[test]
    fn on_sync_effect_applied_0x006b92d7_leaves_the_holder_with_int_0_not_1() {
        let mut w = World::default();
        let holder = w.add(ObjectType::Creature, "h", "", 0, Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "o", "", 0, Vec3::ZERO);
        let before = w.get(holder).unwrap().state.clone();
        for int0 in [0, 2] {
            let mut e = sync_effect(other, other, int0, 0);
            s_effects_holder_on_sync_effect_applied(&mut w, &SyncRows, holder, &mut e);
            assert!(!mark(&e, SYNC_FLAG_UNCOLLIDED), "int 0 {int0}");
            assert_eq!(w.get(holder).unwrap().state, before, "int 0 {int0}");
        }
    }

    /// 0x006B9223..0x006B9237: the animation base's +0xE8..+0xEA are cleared whatever the effect, before int 3 is read: the
    /// holder is no longer lunging and the host is asked to clear its root motion's flags.
    #[test]
    fn on_sync_effect_applied_0x006b9229_clears_the_root_motion_flags_on_every_branch() {
        use crate::animation::sync_align::SyncRequest;
        for (int0, int3) in [(0, 0), (UNCOLLIDE, 1)] {
            let mut w = World::default();
            let holder = w.add(ObjectType::Creature, "h", "", 0, Vec3::ZERO);
            let other = w.add(ObjectType::Creature, "o", "", 0, Vec3::ZERO);
            w.get_mut(holder).unwrap().creature.lunging = true;
            w.get_mut(other).unwrap().creature.lunging = true;
            let mut e = sync_effect(other, other, int0, int3);
            s_effects_holder_on_sync_effect_applied(&mut w, &SyncRows, holder, &mut e);
            assert!(!w.get(holder).unwrap().creature.lunging, "int 0 {int0}, int 3 {int3}");
            assert!(w.get(other).unwrap().creature.lunging, "only the holder's");
            assert_eq!(w.sync_requests, [SyncRequest::ClearRootMotionFlags(holder)]);
        }
    }

    /// The clear (0x006B9229) comes before the effect's own clip is played (0x006B9251): one still waiting when the host
    /// begins that clip is dropped, so it never reaches the clip's placement; another creature's clear and the holder's other
    /// requests stand.
    #[test]
    fn on_sync_effect_applied_0x006b9251_plays_the_clip_after_the_clear() {
        use crate::animation::sync_align::SyncRequest;
        let mut w = World::default();
        let holder = w.add(ObjectType::Creature, "h", "", 0, Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "o", "", 0, Vec3::ZERO);
        let mut e = sync_effect(other, other, 0, 0);
        s_effects_holder_on_sync_effect_applied(&mut w, &SyncRows, holder, &mut e);
        let mut e = sync_effect(holder, holder, 0, 0);
        s_effects_holder_on_sync_effect_applied(&mut w, &SyncRows, other, &mut e);
        w.sync_requests.push(SyncRequest::RebaseRootMotion(holder));
        w.root_motion_replaced(holder);
        assert_eq!(
            w.sync_requests,
            [
                SyncRequest::ClearRootMotionFlags(other),
                SyncRequest::RebaseRootMotion(holder)
            ]
        );
    }

    /// A save keeps a 32's sub-action 51 made of the effect it shows (type, ability, creator), and none for a creature with
    /// nothing to show.
    #[test]
    fn a_32_is_saved_with_its_sub_action_51() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        assert!(execute_effect_subaction(&world, c).is_none());
        let mut shown = effect(1, 1041, 250);
        shown.ability = 13002;
        shown.creator = c;
        world.get_mut(c).unwrap().effects.push(shown);
        let sub = execute_effect_subaction(&world, c).expect("a feign death shows");
        assert_eq!(sub.kind, 51);
        assert_eq!(sub.ints, [1041, 0, 0, 0, 0, 13002]);
        assert_eq!(sub.flags, [false; 4]);
        assert_eq!(sub.objects[3], c);
    }

    /// `Commands::ExecuteEffectStart` (0x00742B70): the sub-action 51 is a copy of the command's arrays with int 0 set to
    /// 0 (`SetInteger(0, 0)` at 0x00742BE4), so its first tick takes the top effect: the record holds the shown effect's
    /// type in int 0, whatever the command's own int 0 was.
    #[test]
    fn execute_effect_start_0x00742b70_the_record_takes_the_shown_effect() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        world.get_mut(c).unwrap().effects.push(effect(1, 1041, 250));
        world.add_command(
            c,
            CommandData {
                kind: EXECUTE_EFFECT,
                ints: vec![5],
                ..CommandData::default()
            },
        );
        world.start_next(c);
        let subs = executing_effect_subactions(&world, c).expect("a 32 under way");
        assert_eq!(subs.len(), 1);
        assert_eq!(subs[0].kind, crate::game::commands::SUBACTION_EXECUTE_EFFECT);
        assert_eq!(subs[0].ints.first(), Some(&1041));
    }

    /// A death whose DEATH was raised (the effect's flag 3, [`super::super::death::DEATH_RAISED_MARK`]) is saved with the sub-action's flags 1 and 3
    /// set (0x007AB3D4, 0x007AB3F8): [0, 1, 0, 1].
    #[test]
    fn a_raised_death_is_saved_with_flags_1_and_3() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        /// Fixture: the death effect's type (EFFECT_TYPE_DEATH).
        const DEATH_TYPE: i32 = 7;
        /// Fixture: the death effect's id.
        const DEATH_ID: i32 = 1041;
        /// Fixture: the death effect's animation priority.
        const DEATH_PRIORITY: i32 = 999;
        let mut death = effect(DEATH_ID, DEATH_TYPE, DEATH_PRIORITY);
        death.duration_type = DURATION_DEATH;
        world.get_mut(c).unwrap().effects.push(death);
        let sub = execute_effect_subaction(&world, c).unwrap();
        assert_eq!(sub.flags, [false; 4], "not raised yet");
        let e = &mut world.get_mut(c).unwrap().effects[0];
        crate::game::effects::put(&mut e.marks, super::super::death::DEATH_RAISED_MARK, 0, 1);
        let sub = execute_effect_subaction(&world, c).unwrap();
        assert_eq!(sub.flags, [false, true, false, true]);
    }

    /// #240: a 32 is begun once. The update queues it for a standing effect (0x006BE6FF) and it is begun; while it is under
    /// way (`executing_effect`, on which `carry_out` now passes the creature by) nothing begins it again, frame after
    /// frame, for a feign death (whose pose `die` draws) as for any effect. A dead creature keeps its death's 32 current
    /// too (DAOLib dev/COMBAT.md, "The death command": sub-action 51 never finishes for a death).
    #[test]
    fn a_32_under_way_is_begun_once() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        // The hero in the area: the creature is at an AI level, so its update runs.
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = area;
        let c = world.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        world.get_mut(c).unwrap().effects.push(effect(1, 1041, 250));
        assert!(start_execute_effect(&mut world, c, &Rows, None));
        for _ in 0..5 {
            assert!(executing_effect(&world, c));
            assert!(!start_execute_effect(&mut world, c, &Rows, None));
        }
        assert_eq!(world.get(c).unwrap().commands.len(), 0);
    }

    /// Sub-action 51 (0x007AAC10) holds its 32 while the creature has an effect to show, and answers 1 once none is left:
    /// the 32 then ends in success (StepCommands 0x0073D320), its COMMAND_COMPLETE (int 0 32, int 1 1) queued and the cast
    /// record reset (Commands::EndShared 0x00746900). A feign death holds it too, though `die` draws it.
    #[test]
    fn execute_effect_ends_when_no_effect_is_left_to_show() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        // The hero in the area: the creature is at an AI level, so its update runs.
        let hero = world.hero();
        world.get_mut(hero).unwrap().area = area;
        let c = world.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        world.add_command(
            c,
            CommandData {
                kind: EXECUTE_EFFECT,
                is_static: true,
                ..CommandData::default()
            },
        );
        world.get_mut(c).unwrap().effects.push(effect(1, 1027, 271));
        start_execute_effect(&mut world, c, &Rows, None);
        assert!(executing_effect(&world, c));
        assert!(shows_an_effect(&world, c));
        // Ended under its standing effect, the 32 comes back on the next update (CCCreature::Update 0x006BE6FF).
        world.complete(c, crate::game::commands::CLEARED);
        start_execute_effect(&mut world, c, &Rows, None);
        assert!(executing_effect(&world, c));
        while world.next_due_to().is_some() {}
        world.get_mut(c).unwrap().effects.clear();
        world.get_mut(c).unwrap().effects.push(effect(2, 1041, 250));
        assert!(shows_an_effect(&world, c), "a feign death holds the 32");
        world.get_mut(c).unwrap().effects.clear();
        assert!(!shows_an_effect(&world, c));
        end_execute_effect(&mut world, c);
        // Sub-action 51 done: the 32 is current, finished, until the next step's head ends it.
        assert!(world.finished(c) && !executing_effect(&world, c));
        assert!(world.next_due_to().is_none());
        world.advance_step();
        let o = world.get(c).unwrap();
        assert!(o.current.is_none());
        assert_eq!(o.previous.as_ref().map(|p| p.kind), Some(EXECUTE_EFFECT));
        let (_, q) = world.next_due_to().unwrap();
        assert_eq!(q.event.kind, crate::game::commands::COMMAND_COMPLETE);
        assert_eq!(q.event.ints[..2], [EXECUTE_EFFECT, crate::game::commands::SUCCESSFUL]);
        // Only a 32 under way is ended.
        world.add_command(
            c,
            CommandData {
                kind: crate::game::commands::WAIT,
                ..CommandData::default()
            },
        );
        start_execute_effect(&mut world, c, &Rows, None);
        assert!(
            world.get(c).unwrap().current.is_none(),
            "a Wait first is not the 32's to begin"
        );
        world.start_next(c);
        end_execute_effect(&mut world, c);
        assert_eq!(
            world.get(c).unwrap().current.as_ref().map(|p| p.kind),
            Some(crate::game::commands::WAIT)
        );
    }

    /// A pose's clip raises each of its impact events once as its time passes them, frame by frame, and a loop once a
    /// cycle: Werewolf A's Overwhelm enter (3.567 s, six events 7) and its loop (1.1 s, two), as the game's files have
    /// them (#262).
    fn clip(impacts: &[(f32, &str)], length: f32, repeat: bool) -> PoseClip {
        PoseClip {
            impacts: impacts.iter().map(|&(t, s)| (t, s.to_owned())).collect(),
            length,
            repeat,
            started: 10.0,
            raised: -1.0,
        }
    }

    #[test]
    fn a_pose_clip_raises_each_impact_as_it_passes() {
        let enter = [
            (0.0, ""),
            (0.6, ""),
            (1.43, "|PlayHit"),
            (1.9, "|PlayHit"),
            (2.53, ""),
            (3.13, ""),
        ];
        let mut c = clip(&enter, 3.567, false);
        // The first tick, at its start, gives the one at 0 s.
        assert_eq!(c.passed(10.0), [""]);
        let mut count = 1;
        let mut t = 10.0;
        while t < 15.0 {
            t += 1.0 / 60.0;
            count += c.passed(t).len();
        }
        assert_eq!(count, 6, "a one-shot's events once, none after its end");
        let mut l = clip(&[(0.27, "|PlayHit"), (0.77, "|PlayHit")], 1.1, true);
        let mut count = 0;
        let mut t = 10.0;
        while t < 10.0 + 3.3 - 1e-3 {
            count += l.passed(t).len();
            t += 1.0 / 30.0;
        }
        assert_eq!(count, 6, "three cycles of the loop, two each");
        // A long frame passes several at once.
        let mut l = clip(&[(0.27, ""), (0.77, "")], 1.1, true);
        assert_eq!(l.passed(10.0 + 2.2).len(), 4);
    }

    /// `CCCreature::Update` 0x006BE725-0x006BE76F: a creature under a death effect whose health is still above 0 (a heal that
    /// landed after it) is brought to 0 at its update while it plays a looping animation that is not the pause; not while it
    /// plays the pause or a one-shot. Branches: 0x006BE730 (the death effect on top), 0x006BE740 (the health), 0x006BE749
    /// (the pause), 0x006BE75F (looping).
    #[test]
    fn a_living_body_under_a_death_effect_is_put_to_death_at_its_update() {
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "", world.module(), Vec3::ZERO);
        world.set_dead_for_test(c, false);
        let mut death = effect(1, 1027, 271);
        death.duration_type = DURATION_DEATH;
        world.get_mut(c).unwrap().effects.push(death);
        assert!(!death_hold(
            &mut world,
            c,
            &Rows,
            Some(crate::game::performing::PAUSE_ROW)
        ));
        assert!(!death_hold(&mut world, c, &Rows, Some(ONE_SHOT_ROW)));
        assert!(!world.creature_dead(c));
        assert!(death_hold(&mut world, c, &Rows, Some(LOOP_ROW)));
        assert!(world.creature_dead(c));
        // Without the death effect on top, nothing.
        let other = world.add(ObjectType::Creature, "o", "", world.module(), Vec3::ZERO);
        world.set_dead_for_test(other, false);
        world.get_mut(other).unwrap().effects.push(effect(2, 1027, 271));
        assert!(!death_hold(&mut world, other, &Rows, Some(LOOP_ROW)));
    }

    /// Fixture: a scripted effect type, which has no handler in the manager's table (types 1, 2 and 4 to 11 do).
    const SCRIPTED_KIND: i32 = crate::game::effects::LAST_NATIVE + 1;

    /// An effect made by `creator` with its flags 0, 1 and 2 as given.
    fn flagged_sync(creator: u32, flags: [i32; 3]) -> EffectData {
        EffectData {
            id: 7,
            kind: SCRIPTED_KIND,
            creator,
            marks: flags.to_vec(),
            ..EffectData::default()
        }
    }

    /// A holder whose controller is out of the sweeps (count 0) and placed plainly (+0x420), as the apply leaves it.
    fn uncollided_holder(w: &mut World) -> u32 {
        let holder = w.add(ObjectType::Creature, "h", "", 0, Vec3::ZERO);
        crate::ai::movement::set_controller_interaction_count(w, holder, 0);
        w.get_mut(holder)
            .unwrap()
            .state
            .insert(crate::ai::movement::MANUAL_PLACEMENT, 1);
        holder
    }

    /// A holder with a running sync rate (its record bound to a partner).
    fn paired_holder(w: &mut World) -> u32 {
        let holder = w.add(ObjectType::Creature, "h", "", 0, Vec3::ZERO);
        let partner = w.add(ObjectType::Creature, "p", "", 0, Vec3::ZERO);
        let r = w.sync_align_mut(holder).record_mut();
        r.creature = Some(partner);
        r.a = Some(1);
        r.b = Some(2);
        crate::animation::sync_align::set_rate(w, holder, 0.5);
        assert!(w.sync_rate_runs(holder));
        holder
    }

    /// `OnSyncEffectRemoved` 0x006B9373..0x006B93CA: flag 1 at 1 and the creator a creature naming a sync tree: the tree is
    /// released (`ApplyAnimationTree(2, name, 0)` at 0x006B93BF) and flag 1 cleared.
    #[test]
    fn on_sync_effect_removed_0x006b93bf_releases_the_creators_sync_tree() {
        let mut w = World::default();
        let holder = w.add(ObjectType::Creature, "h", "", 0, Vec3::ZERO);
        let creator = w.add(ObjectType::Creature, "c", "", 0, Vec3::ZERO);
        w.get_mut(creator).unwrap().appearance = TREE_ROW;
        let mut e = flagged_sync(creator, [0, 1, 0]);
        s_effects_holder_on_sync_effect_removed(&mut w, Some(&SyncRows), holder, &mut e);
        assert_eq!(
            w.sync_effects_removed,
            [SyncEffectRemoved {
                holder,
                tree: Some("sync_tree".to_owned()),
                pause: false,
            }]
        );
        assert!(!mark(&e, SYNC_FLAG_TREE_ADDED));
    }

    /// 0x006B93A1 (no creature by the creator's id) and 0x006B93B1 (`GetSyncTreeName` false: an empty OverrideTree): no tree is
    /// released, and flag 1 is cleared all the same (0x006B93CA).
    #[test]
    fn on_sync_effect_removed_0x006b93ca_clears_flag_1_with_no_tree_to_release() {
        let mut w = World::default();
        let holder = w.add(ObjectType::Creature, "h", "", 0, Vec3::ZERO);
        let door = w.add(ObjectType::Placeable, "d", "", 0, Vec3::ZERO);
        w.get_mut(door).unwrap().appearance = TREE_ROW;
        let empty = w.add(ObjectType::Creature, "e", "", 0, Vec3::ZERO);
        w.get_mut(empty).unwrap().appearance = EMPTY_TREE_ROW;
        let gone = 999;
        for creator in [door, empty, gone] {
            let mut e = flagged_sync(creator, [0, 1, 0]);
            s_effects_holder_on_sync_effect_removed(&mut w, Some(&SyncRows), holder, &mut e);
            assert!(!mark(&e, SYNC_FLAG_TREE_ADDED), "creator {creator}");
        }
        assert!(w.sync_effects_removed.is_empty());
    }

    /// `JNZ` at 0x006B9376: flag 1 clear, nothing is released even where the creator names a sync tree.
    #[test]
    fn on_sync_effect_removed_0x006b9376_releases_nothing_with_flag_1_clear() {
        let mut w = World::default();
        let holder = w.add(ObjectType::Creature, "h", "", 0, Vec3::ZERO);
        let creator = w.add(ObjectType::Creature, "c", "", 0, Vec3::ZERO);
        w.get_mut(creator).unwrap().appearance = TREE_ROW;
        let mut e = flagged_sync(creator, [0, 0, 0]);
        s_effects_holder_on_sync_effect_removed(&mut w, Some(&SyncRows), holder, &mut e);
        assert!(w.sync_effects_removed.is_empty());
    }

    /// 0x006B93EC..0x006B940F: flag 2 at 1 is cleared, the controller counted in again (`SetControllerInteractionCount(1)` at
    /// 0x006B9400) and the manual placement ended (slot 0x178 at 0x006B940F); nothing is left for the host.
    #[test]
    fn on_sync_effect_removed_0x006b9400_gives_the_controller_back_with_flag_2() {
        let mut w = World::default();
        let holder = uncollided_holder(&mut w);
        let mut e = flagged_sync(holder, [0, 0, 1]);
        s_effects_holder_on_sync_effect_removed(&mut w, Some(&SyncRows), holder, &mut e);
        assert!(!mark(&e, SYNC_FLAG_UNCOLLIDED));
        let o = w.get(holder).unwrap();
        assert_eq!(o.state.get(crate::ai::movement::INTERACTION_COUNT), Some(&1));
        assert!(!o.state.contains_key(crate::ai::movement::MANUAL_PLACEMENT));
        assert!(w.sync_effects_removed.is_empty());
    }

    /// `JNZ` at 0x006B93EC: flag 2 clear leaves the count at 0 and the placement plain.
    #[test]
    fn on_sync_effect_removed_0x006b93ec_leaves_the_controller_with_flag_2_clear() {
        let mut w = World::default();
        let holder = uncollided_holder(&mut w);
        let mut e = flagged_sync(holder, [0, 0, 0]);
        s_effects_holder_on_sync_effect_removed(&mut w, Some(&SyncRows), holder, &mut e);
        let o = w.get(holder).unwrap();
        assert_eq!(o.state.get(crate::ai::movement::INTERACTION_COUNT), Some(&0));
        assert_eq!(o.state.get(crate::ai::movement::MANUAL_PLACEMENT), Some(&1));
    }

    /// 0x006B941D..0x006B944C: flag 0 at 1 is cleared and the pause played (`Play(1, 1.0, -2.0, 1)`), whose fourth argument lets
    /// go of the pair: the rate stops.
    #[test]
    fn on_sync_effect_removed_0x006b944c_plays_the_pause_and_lets_go_with_flag_0() {
        let mut w = World::default();
        let holder = paired_holder(&mut w);
        let mut e = flagged_sync(holder, [1, 0, 0]);
        s_effects_holder_on_sync_effect_removed(&mut w, Some(&SyncRows), holder, &mut e);
        assert!(!mark(&e, SYNC_FLAG_STARTED));
        assert_eq!(
            w.sync_effects_removed,
            [SyncEffectRemoved {
                holder,
                tree: None,
                pause: true,
            }]
        );
        assert!(!w.sync_rate_runs(holder));
    }

    /// `JNZ` at 0x006B941D: flag 0 clear plays nothing and the pair's rate runs on.
    #[test]
    fn on_sync_effect_removed_0x006b941d_plays_nothing_with_flag_0_clear() {
        let mut w = World::default();
        let holder = paired_holder(&mut w);
        let mut e = flagged_sync(holder, [0, 0, 0]);
        s_effects_holder_on_sync_effect_removed(&mut w, Some(&SyncRows), holder, &mut e);
        assert!(w.sync_effects_removed.is_empty());
        assert!(w.sync_rate_runs(holder));
    }

    /// The three in the function's order (0x006B93BF, 0x006B9400, 0x006B944C): all flags set, the controller is given back and
    /// one entry asks the tree's release and then the pause, every flag cleared.
    #[test]
    fn on_sync_effect_removed_0x006b9330_does_the_tree_then_the_controller_then_the_pause() {
        let mut w = World::default();
        let holder = uncollided_holder(&mut w);
        let creator = w.add(ObjectType::Creature, "c", "", 0, Vec3::ZERO);
        w.get_mut(creator).unwrap().appearance = TREE_ROW;
        let mut e = flagged_sync(creator, [1, 1, 1]);
        s_effects_holder_on_sync_effect_removed(&mut w, Some(&SyncRows), holder, &mut e);
        assert_eq!(
            w.sync_effects_removed,
            [SyncEffectRemoved {
                holder,
                tree: Some("sync_tree".to_owned()),
                pause: true,
            }]
        );
        assert_eq!(e.marks, [0, 0, 0]);
        assert_eq!(
            w.get(holder).unwrap().state.get(crate::ai::movement::INTERACTION_COUNT),
            Some(&1)
        );
    }

    /// `CMP EAX, 0x1` at 0x006B9376, 0x006B93EC and 0x006B941D: a flag at 2 is not 1, so nothing is done and it stays 2.
    #[test]
    fn on_sync_effect_removed_0x006b941d_does_nothing_for_a_flag_other_than_1() {
        let mut w = World::default();
        let holder = uncollided_holder(&mut w);
        let creator = w.add(ObjectType::Creature, "c", "", 0, Vec3::ZERO);
        w.get_mut(creator).unwrap().appearance = TREE_ROW;
        let mut e = flagged_sync(creator, [2, 2, 2]);
        s_effects_holder_on_sync_effect_removed(&mut w, Some(&SyncRows), holder, &mut e);
        assert_eq!(e.marks, [2, 2, 2]);
        assert!(w.sync_effects_removed.is_empty());
        assert_eq!(
            w.get(holder).unwrap().state.get(crate::ai::movement::INTERACTION_COUNT),
            Some(&0)
        );
    }

    /// The function is `CCCreature`'s slot 0x74 (`this - 0x70` the creature): a holder that is no creature does none of it.
    #[test]
    fn on_sync_effect_removed_0x006b9330_is_a_creatures_alone() {
        let mut w = World::default();
        let door = w.add(ObjectType::Placeable, "d", "", 0, Vec3::ZERO);
        let mut e = flagged_sync(door, [1, 0, 1]);
        s_effects_holder_on_sync_effect_removed(&mut w, Some(&SyncRows), door, &mut e);
        assert_eq!(e.marks, [1, 0, 1]);
        assert!(w.sync_effects_removed.is_empty());
    }

    /// `EffectsManager::RemoveEffect` (0x007A08E0) calls slot 0x74 after the event (0x007A0983) for a type with no handler,
    /// the events byte off too: the removal gives the controller back and plays the pause. A type with a handler (4, the visual
    /// effect's, 0x007A096A) returns before it.
    #[test]
    fn remove_effect_0x007a0983_calls_on_sync_effect_removed_for_a_type_with_no_handler() {
        let mut w = World::default();
        let holder = uncollided_holder(&mut w);
        w.get_mut(holder).unwrap().effects.push(flagged_sync(holder, [1, 0, 1]));
        Functions::new(&mut w).end_effect(holder, 7, false);
        assert_eq!(
            w.sync_effects_removed,
            [SyncEffectRemoved {
                holder,
                tree: None,
                pause: true,
            }]
        );
        assert_eq!(
            w.get(holder).unwrap().state.get(crate::ai::movement::INTERACTION_COUNT),
            Some(&1)
        );

        let mut w = World::default();
        let holder = uncollided_holder(&mut w);
        let mut visual = flagged_sync(holder, [1, 0, 1]);
        visual.kind = crate::game::effects::TYPE_VISUAL_EFFECT;
        w.get_mut(holder).unwrap().effects.push(visual);
        Functions::new(&mut w).end_effect(holder, 7, false);
        assert!(w.sync_effects_removed.is_empty());
        assert_eq!(
            w.get(holder).unwrap().state.get(crate::ai::movement::INTERACTION_COUNT),
            Some(&0)
        );
    }

    /// `RemoveAllEffectsKeep`'s walk (0x007A0C50) runs the same `RemoveEffect` on an effect that stays listed: the flags slot
    /// 0x74 cleared are the listed effect's, so a second walk does nothing more.
    #[test]
    fn remove_effect_keep_0x007a0c50_leaves_the_listed_effects_flags_cleared() {
        let mut w = World::default();
        let holder = uncollided_holder(&mut w);
        w.get_mut(holder).unwrap().effects.push(flagged_sync(holder, [1, 0, 1]));
        Functions::new(&mut w).remove_all_effects_keep(holder);
        assert_eq!(w.get(holder).unwrap().effects[0].marks, [0, 0, 0]);
        assert_eq!(w.sync_effects_removed.len(), 1);
        w.sync_effects_removed.clear();
        Functions::new(&mut w).remove_all_effects_keep(holder);
        assert!(w.sync_effects_removed.is_empty());
    }

    /// Sub-action 51 takes flag 1 (0x007AB169) and, for a one-shot, flags 0 and 2 (0x007AB252, 0x007AB2C7) as it shows the
    /// effect, so its removal then gives back nothing; a looping animation leaves flags 0 and 2, and the removal plays the pause
    /// and gives the controller back.
    #[test]
    fn on_sync_effect_removed_0x006b9330_finds_only_what_sub_action_51_left() {
        for (looping, left) in [(false, false), (true, true)] {
            let mut w = World::default();
            let holder = uncollided_holder(&mut w);
            let creator = w.add(ObjectType::Creature, "c", "", 0, Vec3::ZERO);
            w.get_mut(creator).unwrap().appearance = TREE_ROW;
            w.get_mut(holder)
                .unwrap()
                .effects
                .push(flagged_sync(creator, [1, 1, 1]));
            execute_effect_takes_sync_flags(&mut w, holder, SCRIPTED_KIND, looping);
            assert!(!mark(&w.get(holder).unwrap().effects[0], SYNC_FLAG_TREE_ADDED));
            let mut f = Functions::new(&mut w);
            f.data = Some(&SyncRows);
            f.end_effect(holder, 7, false);
            let expected: Vec<SyncEffectRemoved> = left
                .then_some(SyncEffectRemoved {
                    holder,
                    tree: None,
                    pause: true,
                })
                .into_iter()
                .collect();
            assert_eq!(w.sync_effects_removed, expected, "looping {looping}");
            let count = w
                .get(holder)
                .unwrap()
                .state
                .get(crate::ai::movement::INTERACTION_COUNT)
                .copied();
            assert_eq!(count, Some(if left { 1 } else { 0 }), "looping {looping}");
        }
    }
}
