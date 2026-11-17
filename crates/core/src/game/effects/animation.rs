//! The effect that owns its holder's animation, and the execute-effect command that plays it.
//!
//! Among a holder's effects one at a time owns its animation: the one of highest animation priority above 0, the later
//! of equals, a death ranking 999 over every other and a paralysis 998. What it owns is played by the holder's
//! execute-effect command (32), whose sub-action 51 shows the effect's pose for as long as the effect stands and plays
//! its way out when it goes; the creature's commands wait meanwhile.
//!
//! What this holds: nothing of its own. The top is found from the holder's list ([`top_animation_effect`]), with the one
//! mark the list keeps on an effect, [`EffectData::top_skipped`]: an effect listed invalid does not become the top until
//! the top is found again, when the list drops the top.
//!
//! What happens, in order:
//! 1. **An effect is applied** with an animation: an instant one becomes temporary for its clip, a temporary one is
//!    lengthened by it unless it loops, and an instant one of a type the holder lists already is refused
//!    ([`Functions::animate_effect`]); then it is queued as the execute-effect command where the holder has none, or
//!    where it is instant and outranks the top ([`Functions::execute_effect`]).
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

use super::{DURATION_DEATH, DURATION_INSTANT, DURATION_TEMPORARY, EffectData, LAST_NATIVE};
use crate::game::commands::EXECUTE_EFFECT;
use crate::scripting::commands::Functions;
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
    /// ANIMATION.md, #132). Where the host gives no clip lengths the clip is 0. An effect applied again, on the list
    /// already, is lengthened again: the manager adds the clip to the duration (+0x2C, 0x007A1203) and leaves the elapsed
    /// time, so its end moves by the clip.
    pub(super) fn animate_effect(&mut self, target: u32, e: &mut EffectData) -> bool {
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
        if instant && super::queries::has_effect_of_type(&o.effects, e.kind) {
            return false;
        }
        let gender = o.state.get("gender").copied().unwrap_or(1);
        // The clip's length in whole milliseconds, as `CCObject::AnimationLength` (0x00694E50) answers it.
        let clip_ms = self
            .data
            .and_then(|d| d.animation_length(o.appearance, gender, e.animation))
            .map_or(0, |seconds| crate::ai::ai_slice::ms_of(seconds) as i32);
        if instant {
            e.duration_type = DURATION_TEMPORARY;
            e.duration_ms = clip_ms;
        } else {
            e.duration_ms += clip_ms;
        }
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
    let partner = e.script.objects.get(1).copied().unwrap_or(OBJECT_INVALID);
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
    let row = if e.engine.flags.first().copied().unwrap_or(0) != 0 {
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
    let disabled = crate::game::effects::queries::effects_flags(world, Some(data), object) & 5 != 0;
    if e.kind != EFFECT_PARALYZE && row != 0 && !super::sync_pair::is_sync(data, e) && disabled && state(current) == 1 {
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
    let raised =
        shown.duration_type == DURATION_DEATH && shown.engine.flags.get(super::death::DEATH_RAISED_MARK) == Some(&1);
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
        world.start_next(object, None);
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
    if !crate::game::effects::death::has_top_death_effect(o, false) || world.health_of(object) <= 0 {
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
    let kept = world
        .get(object)?
        .sub_actions
        .kept_effect()
        .filter(|s| s.kind == shown.kind && s.ints.first() == shown.ints.first());
    Some(vec![kept.cloned().unwrap_or(shown)])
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
    const ROWS: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[
            (136, "Priority", 1027, 1),
            (136, "Priority", 1041, 997),
            (0, "Type", LOOP_ROW, 1),
            (0, "Type", ONE_SHOT_ROW, 0),
        ],
        ..crate::test_support::Tables::NONE
    };

    fn effect(id: i32, kind: i32, animation: i32) -> EffectData {
        EffectData {
            id,
            kind,
            animation,
            // The stored priority the constructor read from the row (`ReadEffectRow` 0x00A650C0).
            priority: crate::world::game::Data::m2da_int(&ROWS, 136, "Priority", kind, "").unwrap_or(0),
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

    /// What `ReplayEffectAnimation` (0x006964D0) plays on `c` with [`ROWS`], the caller of `GetTopEffectAnimation` (0x0079F240).
    fn replay_with_rows(world: &mut World, c: u32, play_pause: bool) -> Option<i32> {
        let mut f = Functions::new(world);
        f.data = Some(&ROWS);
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
        world.start_next(c, None);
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
        crate::game::effects::put(&mut e.engine.flags, super::super::death::DEATH_RAISED_MARK, 0, 1);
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
        world.put_in_area(hero, area);
        let c = world.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        world.get_mut(c).unwrap().effects.push(effect(1, 1041, 250));
        assert!(start_execute_effect(&mut world, c, &ROWS, None));
        for _ in 0..5 {
            assert!(executing_effect(&world, c));
            assert!(!start_execute_effect(&mut world, c, &ROWS, None));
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
        world.put_in_area(hero, area);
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
        start_execute_effect(&mut world, c, &ROWS, None);
        assert!(executing_effect(&world, c));
        assert!(shows_an_effect(&world, c));
        // Ended under its standing effect, the 32 comes back on the next update (CCCreature::Update 0x006BE6FF).
        world.complete(c, crate::game::commands::CLEARED);
        start_execute_effect(&mut world, c, &ROWS, None);
        assert!(executing_effect(&world, c));
        while world.next_given_to().is_some() {}
        world.get_mut(c).unwrap().effects.clear();
        world.get_mut(c).unwrap().effects.push(effect(2, 1041, 250));
        assert!(shows_an_effect(&world, c), "a feign death holds the 32");
        world.get_mut(c).unwrap().effects.clear();
        assert!(!shows_an_effect(&world, c));
        end_execute_effect(&mut world, c);
        // Sub-action 51 done: the 32 is current, finished, until the next step's head ends it.
        assert!(world.finished(c) && !executing_effect(&world, c));
        assert!(world.next_given_to().is_none());
        world.advance_step();
        let o = world.get(c).unwrap();
        assert!(o.current.is_none());
        assert_eq!(o.previous.as_ref().map(|p| p.kind), Some(EXECUTE_EFFECT));
        let (_, q) = world.next_given_to().unwrap();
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
        start_execute_effect(&mut world, c, &ROWS, None);
        assert!(
            world.get(c).unwrap().current.is_none(),
            "a Wait first is not the 32's to begin"
        );
        world.start_next(c, None);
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
            &ROWS,
            Some(crate::game::performing::PAUSE_ROW)
        ));
        assert!(!death_hold(&mut world, c, &ROWS, Some(ONE_SHOT_ROW)));
        assert!(!world.creature_dead(c));
        assert!(death_hold(&mut world, c, &ROWS, Some(LOOP_ROW)));
        assert!(world.creature_dead(c));
        // Without the death effect on top, nothing.
        let other = world.add(ObjectType::Creature, "o", "", world.module(), Vec3::ZERO);
        world.set_dead_for_test(other, false);
        world.get_mut(other).unwrap().effects.push(effect(2, 1027, 271));
        assert!(!death_hold(&mut world, other, &ROWS, Some(LOOP_ROW)));
    }

    /// [`pose_end_row`]: the row's TransitionTo; where that row loops (the table's Type bit 0), its TransitionTo in turn; the
    /// pause where the chain gives none.
    #[test]
    fn pose_end_row_follows_the_transition_once_more_past_a_loop_and_ends_at_the_pause() {
        use crate::game::commands::animation::TABLE_ANIMATIONS;
        use crate::game::performing::PAUSE_ROW;
        const ROWS: crate::test_support::Tables = crate::test_support::Tables {
            ints: &[
                (TABLE_ANIMATIONS, "TransitionTo", 10, 11),
                (TABLE_ANIMATIONS, "TransitionTo", 20, 21),
                (TABLE_ANIMATIONS, "Type", 21, 1),
                (TABLE_ANIMATIONS, "TransitionTo", 21, 22),
                (TABLE_ANIMATIONS, "TransitionTo", 40, 41),
                (TABLE_ANIMATIONS, "Type", 41, 1),
            ],
            ..crate::test_support::Tables::NONE
        };
        assert_eq!(pose_end_row(&ROWS, 10), 11, "its TransitionTo");
        assert_eq!(pose_end_row(&ROWS, 20), 22, "past a loop");
        assert_eq!(pose_end_row(&ROWS, 30), PAUSE_ROW, "no TransitionTo");
        assert_eq!(pose_end_row(&ROWS, 40), PAUSE_ROW, "a loop with none");
    }
}
