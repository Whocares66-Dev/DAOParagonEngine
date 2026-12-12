//! Selecting the effect pose and tracking the impacts of its animation clip.

use super::super::{EffectData, EffectList, TYPE_DEATH, death, queries, sync_pair};
use super::{TYPE_PARALYZE, animation_priority, object_animation_loops};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;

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

/// The effect [`top_effect`] describes: true death (`EFFECT_TYPE_DEATH`, 7) is shown by `die`, while
/// `EFFECT_TYPE_FEIGN_DEATH` (1041) and `EFFECT_TYPE_SIMULATE_DEATH` (1045) apply to living creatures and are
/// shown here as effect poses (`250` Die -> `3` Dead -> `263` GetUp on removal).
fn top_shown(effects: &EffectList) -> Option<&EffectData> {
    effects
        .list
        .iter()
        .filter(|e| !e.invalid && e.kind != TYPE_DEATH)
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
        || queries::effects_flags(world, data, object),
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
    if e.kind == death::TYPE_SIMULATE_DEATH && e.engine.get(death::SPAWNED_DEAD_MARK) == 1 {
        return Some(death::DEAD);
    }
    let row = initial_pose_row(data, e, pose_animation(e), current, loops);
    // Paralysis has its own branch (0x007AB02E), and row 0 fails the step (0x007AB06C).
    if e.kind != TYPE_PARALYZE && row != 0 && pose_uses_dead(data, e, current, flags()) {
        return Some(death::DEAD);
    }
    Some(row)
}

/// The row sub-action 51's first tick starts the effect `e`'s `animation` with (`CSSubActionHandler::ExecuteEffect`
/// 0x007AAC10, at 0x007AACFD): the row itself where the effect's engine flag 0 is set
/// ([`death::DEATH_HELD_MARK`]), else through `SkipToStateLoop` (0x00696060,
/// [`crate::animation::skip_to_state_loop`]) from the object's next row `current`, so an object already in the row's
/// state goes straight to its loop. `GetAnimState` answers -1, not 0, for a row or a cell that is missing (0x0069607E,
/// the compare and the zero test at 0x00696080 and 0x00696084).
pub(in crate::game::effects) fn first_tick_row(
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
    if e.engine.get(death::DEATH_HELD_MARK) != 0 {
        return animation;
    }
    let rows = crate::animation::StateRows {
        state: &|r| crate::animation::rows::get_anim_state(data, r),
        loops: &loops,
        transition_to: &|r| crate::game::performing::row_transition(data, r),
    };
    crate::animation::skip_to_state_loop(&rows, current, animation)
}

/// Whether sub-action 51's first tick shows Dead ([`death::DEAD`]) in place of the effect `e`'s row: an effect
/// not sync (`CGameEffect::IsSync` 0x00A653D0, at 0x007AAF6E) on an object whose effects disable its movement or combat
/// (`GetEffectsFlags` & 5, `test al, 0x5` at 0x007AB086) and whose next row `current` is of state 1 (0x005CA710, `cmp
/// eax, 0x1` at 0x007AB09A; Dead at 0x007AB09F), in `CSSubActionHandler::ExecuteEffect` (0x007AAC10).
pub(in crate::game::effects) fn shows_dead(
    world: &World,
    data: &dyn Data,
    object: u32,
    e: &EffectData,
    current: i32,
) -> bool {
    pose_uses_dead(data, e, current, queries::effects_flags(world, data, object))
}

fn pose_uses_dead(data: &dyn Data, e: &EffectData, current: i32, flags: i32) -> bool {
    !sync_pair::is_sync(data, e) && flags & 5 != 0 && crate::animation::rows::get_anim_state(data, current) == 1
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
    effects.list.iter().any(|e| !e.top_skipped && animation_priority(e) > 0)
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
        if self.impacts.is_empty() {
            return Vec::new();
        }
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
