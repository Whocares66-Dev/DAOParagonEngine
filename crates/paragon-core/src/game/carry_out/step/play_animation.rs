//! A creature plays a clip as a step of its command: the PlayAnimation command's play, a deathblow's cast and a
//! flight's clip, each the sub-action 37 its command's start (or the flight's own step) puts on the list.
//!
//! The step shows an animation row for a time and then says how its command goes on. What it shows next, and for how
//! long, is the rule of [`PlayingAnimation::step`]: a one-shot for its length, a loop for its length times the loops
//! asked, then with "play next" the row's exit, each timed by the creature's own clips. The time is the step's own on
//! the list: each answer that goes on gives the step its length (the exe's +0x14 set to the time spent plus the next
//! clip's), the runner counts the owner's steps against it, and the rule is asked again once nothing is left.
//!
//! In order, each time the step runs ([`run`]):
//! 1. a step a load put back on a loop has the loop played, as the loader plays it;
//! 2. while its time is not out, it goes on and nothing else is done;
//! 3. the rule is asked what comes now, with the creature's clip lengths as its body gives them;
//! 4. on the first run only: a play made to take its creature out of the others' way counts its movement controller
//!    out, and the creature's walk is dropped;
//! 5. the controller is counted in again once the play's time has run out;
//! 6. the rule's answer is carried out: the next clip played (the first with its placement, where it has one) and the
//!    step's length set, or the step answers how it ended, its clip left as the exe leaves it.
//!
//! Beside it, the tree change a PlayAnimation carries is a step of its own (sub-action 5, [`apply_tree`]): before the
//! play for the kinds that put a tree on, after it for the kind that takes one off, so a play that fails or loops on
//! never takes it off.
//!
//! Stands for `CSSubActionHandler::PlayAnimation` (0x007A4390) and `CSSubActionHandler::ApplyOrRemoveAnimationTree`
//! (0x007A2110), added by `Commands::PlayAnimationStart` (0x00744870), `CCObject::AddPlayAnimationSubAction`
//! (0x007A5FC0, a deathblow's cast) and `CSSubActionHandler::Fly` (0x007A2B60 at 0x007A3053). The body
//! ([`CommandHost`]) is asked only for its clips' lengths, and to play a row, place a clip's root motion or let a clip
//! run out.

use crate::animation::trees::model_animation_tree_get_clip_length;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::step::announce;
use crate::game::carry_out::sub_actions::Answer;
use crate::game::combat::deathblow::adjust_controller_interaction_count;
use crate::game::commands::LOOPING;
use crate::game::commands::SUCCESSFUL;
use crate::game::commands::animation::AnimationStep;
use crate::game::commands::animation::Blend;
use crate::game::commands::animation::PlayRows;
use crate::game::commands::animation::PlayingAnimation;
use crate::game::effects::animation::object_animation_loops;
use crate::game::performing::PAUSE_ROW;
use crate::world::properties::TreeOrder;

/// What added a play to its command's list, which says how its clip is left when the play is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayAddedBy {
    /// A PlayAnimation command's start (`Commands::PlayAnimationStart` 0x00744870): its clip is let run out on its own
    /// way at the end.
    Command,
    /// A deathblow's start, for its cast (`CCObject::AddPlayAnimationSubAction` 0x007A5FC0 from 0x00745E10): the cast
    /// hands on along its row's TransitionTo when its clip is done, asked as it begins.
    Deathblow,
    /// A flight's step, for its clip (`CSSubActionHandler::Fly` 0x007A2B60, `AddSubAction(0x25, .., 0, 1, 0)` at
    /// 0x007A3053): its end asks the body for nothing, the clip going on to what its clip set hands it to.
    Flight,
}

/// Sub-action 37 on the list: the play under way, what added it, and whether a load put it back on a loop the loader
/// plays (`CCObject::LoadFromStruct` 0x00698ED0 plays the object's looping animation from its start, at 0x00698F9D to
/// 0x00699045; the handler makes no play call for a step set up, 0x007A4390).
#[derive(Clone, Debug)]
pub struct PlayAnimationStep {
    pub playing: PlayingAnimation,
    pub added_by: PlayAddedBy,
    replay_loop: bool,
}

/// The loop phase of a play (its int 3 of 1), the one a load's loader shows again.
const LOOP_PHASE: u8 = 1;

impl PlayAnimationStep {
    /// A play as a start adds it.
    pub fn new(playing: PlayingAnimation, added_by: PlayAddedBy) -> Self {
        Self {
            playing,
            added_by,
            replay_loop: false,
        }
    }

    /// The play a save's record holds (`CurrentActionQueue::Read` 0x00747100), for a command of `added_by`'s kind: set
    /// up on a loop, the loop is played at its first run.
    pub fn read(record: &crate::game::commands::Subaction, added_by: PlayAddedBy) -> Self {
        let playing = PlayingAnimation::read(record);
        let replay_loop = playing.phase() == Some(LOOP_PHASE);
        Self {
            playing,
            added_by,
            replay_loop,
        }
    }
}

/// Non-creatures have no Walker or creature performer. Advance their command on the same
/// timer, including the untimed case for a missing clip. An animated SetObjectActive(false)
/// relies on PlayAnimationEnd to actually release the object and its collision.
pub(super) fn run_object(
    game: &crate::game::Game<'_>,
    object: u32,
    step: &mut PlayAnimationStep,
    spent_ms: i32,
    length_ms: &mut i32,
) -> Answer {
    if step.playing.phase().is_some() && spent_ms < *length_ms {
        return Answer::GoingOn;
    }
    let length = |row| {
        let seconds = game
            .world
            .placeable(object)
            .and_then(|_| game.world.model_state(object))
            .and_then(|model| game.tables.placeable_animation_length(model.appearance, row));
        model_animation_tree_get_clip_length(seconds)
    };
    let rows = PlayRows {
        length: &length,
        step_length: &length,
        loops: &|row| object_animation_loops(game.world, game.tables, object, row),
        deactivating: game.world.activity(object).is_some_and(|a| a.deactivating),
    };
    match step.playing.step(game.tables, &rows) {
        AnimationStep::Run { seconds, .. } => {
            *length_ms = spent_ms + (seconds * crate::ai::ai_slice::MS_PER_SECOND).round() as i32;
            Answer::GoingOn
        }
        AnimationStep::End { status: SUCCESSFUL, .. } => Answer::Done,
        AnimationStep::End { status, .. } => Answer::Failed(status),
    }
}

/// One run of the play (`CSSubActionHandler::PlayAnimation` 0x007A4390), with the step's time spent and its length,
/// which an answer that goes on sets.
///
/// No end stops a clip: `Commands::PlayAnimationEnd` (0x00746E80, with `EndShared` 0x00746900) plays nothing whatever
/// the result, and the step answers 1 with nothing played where a looping clip's time is out with no next clip asked
/// for. A looping clip goes on until the next play; a one-shot is let run out.
pub(super) fn run<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    step: &mut PlayAnimationStep,
    spent_ms: i32,
    length_ms: &mut i32,
) -> Answer {
    if std::mem::take(&mut step.replay_loop) {
        host.play_looping(cx.game.world, step.playing.animation);
    }
    // `SubAction::RemainingMs` (0x007A1AE0) against the lead the rule has already taken off the length.
    let left = if *length_ms > 0 { *length_ms - spent_ms } else { 0 };
    if step.playing.phase().is_some() && left > 0 {
        return Answer::GoingOn;
    }
    let object = cx.object;
    let before = step.playing.clone();
    let next = what_comes_now(cx, &*host, &mut step.playing);
    let setting_up = before.drops_walk(&next);
    if setting_up {
        set_up(cx, host, &step.playing);
    }
    // The controller is counted in again once the time left is not above the play's int 6, which no maker sets above 0
    // (0x007A467E): on a run after the set-up, or on the set-up's own where the play is untimed.
    let time_is_out = before.phase().is_some() || matches!(next, AnimationStep::End { .. });
    if step.playing.counted_out() && time_is_out {
        adjust_controller_interaction_count(cx.game.world, object, true);
        step.playing.count_in();
    }
    // The set-up's clip is played at the play's speed (float 3, 0x007A4390), any clip after it at 1.0.
    let speed = step.playing.speed();
    match next {
        AnimationStep::Run {
            first,
            play,
            seconds,
            blend,
        } => {
            // The set-up's play and its placement come first (0x007A45B3, 0x007A460D), and the next clip after it where
            // this same run takes it up: each `CCCreature::Play(anim, speed, rate, 1)`.
            if let Some((row, first_blend)) = first {
                crate::animation::play::played(
                    cx.game.world,
                    cx.game.tables,
                    object,
                    row,
                    speed,
                    first_blend.code(),
                    true,
                );
                place(cx, host, &step.playing, row);
            }
            if let Some(row) = play {
                let speed = if setting_up && first.is_none() { speed } else { 1.0 };
                crate::animation::play::played(cx.game.world, cx.game.tables, object, row, speed, blend.code(), true);
            }
            if setting_up && first.is_none() {
                place(cx, host, &step.playing, step.playing.animation);
                if step.added_by == PlayAddedBy::Deathblow {
                    // The cast's clip hands on by itself when it is done, along its row's TransitionTo (the animation
                    // player's Done handler, `CCObject::OnAnimEventAnimationDone` 0x00696C50).
                    host.let_clip_run_out(cx.game.world, Some(step.playing.animation));
                }
            }
            // +0x14 = +0xC + the next clip's time (0x007A44E0, 0x007A4732, 0x007A47FA).
            *length_ms = spent_ms + (seconds * crate::ai::ai_slice::MS_PER_SECOND).round() as i32;
            Answer::GoingOn
        }
        AnimationStep::End { status, play, blend } => {
            let speed = if setting_up { speed } else { 1.0 };
            end(cx, host, step.added_by, status, play, (speed, blend))
        }
    }
}

/// What the play shows next and for how long ([`PlayingAnimation::step`]), timed by the creature's own clips. With no
/// tables at hand no row has a name, and the play fails as the exe's does for a row without one
/// (`GdaTables::HasAnimName` 0x005CAAF0, the test at the handler's head).
fn what_comes_now<N>(cx: &StepCx<'_, '_>, host: &dyn CommandHost<N>, playing: &mut PlayingAnimation) -> AnimationStep {
    let object = cx.object;
    let world = &*cx.game.world;
    let data = cx.game.tables;
    playing.step(
        data,
        &PlayRows {
            // A row the creature's own trees lack has the length -1 s (`ModelAnimationTree::GetClipLength` 0x00813E60),
            // so its step is untimed and the command ends at its next step.
            length: &|row| model_animation_tree_get_clip_length(host.clip_seconds(cx.game.world, row)),
            step_length: &|row| host.step_seconds(world, object, row),
            loops: &|row| object_animation_loops(world, data, object, row),
            deactivating: world.activity(object).is_some_and(|o| o.deactivating),
        },
    )
}

/// The first run's set-up beside the play itself (0x007A462F to 0x007A4636): a play made to take its creature out of
/// the others' way (flag 5) counts its movement controller out (`AdjustControllerInteractionCount(0)` 0x006A0E30), and
/// the creature's walk is dropped (`CCCreature::DropWalk` 0x006A2A20), so a stop its command's start asked for plays no
/// clip.
fn set_up<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, playing: &PlayingAnimation) {
    if playing.counted_out() {
        adjust_controller_interaction_count(cx.game.world, cx.object, false);
    }
    host.controller_mut().drop_walk();
}

/// The first clip's placement (`ApplyAnimationPlacement` 0x007A3370, called at 0x007A460D after the play of `row`, the
/// set-up's): the clip's root motion eased to the placement's target over the step's length, the host's
/// (`CommandHost::clip_placed`).
fn place<N>(cx: &StepCx<'_, '_>, host: &mut dyn CommandHost<N>, playing: &PlayingAnimation, row: i32) {
    let Some(placement) = playing.placement() else {
        return;
    };
    let seconds = host.step_seconds(cx.game.world, cx.object, row);
    host.clip_placed(cx.game.world, row, seconds, placement);
}

/// The play's end: the step's answer for its status (1 done, any other the command's result), and its clip left as the
/// exe leaves it: a loop that ends as "looping" goes on, a one-shot of a command or a cast is let run out, a flight's
/// is left to its clip set.
fn end<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    added_by: PlayAddedBy,
    status: i32,
    play: Option<i32>,
    (speed, blend): (f32, Blend),
) -> Answer {
    let (object, now) = (cx.object, cx.now);
    announce(
        host,
        format!("{now:.2} s: object {object} completes its animation, {status}"),
    );
    match play {
        // A loop reached with nLoops below 0 ends the command at once and goes on looping on the creature.
        Some(row) if status == LOOPING => {
            crate::animation::play::played(cx.game.world, cx.game.tables, object, row, speed, blend.code(), true);
        }
        _ if status == LOOPING || added_by == PlayAddedBy::Flight => {}
        _ => host.let_clip_run_out(cx.game.world, Some(play.unwrap_or(PAUSE_ROW))),
    }
    if status == SUCCESSFUL {
        Answer::Done
    } else {
        Answer::Failed(status)
    }
}

/// One run of a tree change (sub-action 5, `CSSubActionHandler::ApplyOrRemoveAnimationTree` 0x007A2110): the order
/// handed to the creature's trees (`ApplyAnimationTree(kind, name)`), done at once; for an owner that is no creature
/// (its slot 0x10 answering null) the command fails with -1 (0x007A2110).
pub(super) fn apply_tree(cx: &mut StepCx<'_, '_>, order: &TreeOrder) -> Answer {
    let Some(o) = cx.game.world.creature_mut(cx.object) else {
        return Answer::Failed(crate::game::combat::attack::FAILED);
    };
    o.tree_orders.push(order.clone());
    Answer::Done
}

/// One run of the other branch of the tree change (sub-action 5 with its flag 0 set, 0x007A2110): the creature's
/// temporary trees taken off in their order and the list of them emptied (`CCCreature::RemoveTemporaryAnimationTrees`
/// 0x006B5D00, [`crate::world::World::remove_temporary_animation_trees`]), done at once; for an owner that is no
/// creature the command fails with -1, as the apply's branch does.
pub(super) fn remove_temporary_trees(cx: &mut StepCx<'_, '_>) -> Answer {
    if cx.game.world.creature(cx.object).is_none() {
        return Answer::Failed(crate::game::combat::attack::FAILED);
    }
    cx.game.world.remove_temporary_animation_trees(cx.object);
    Answer::Done
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// One run of the trees' step for `object`, as the runner gives it: its answer.
    fn run_apply_tree(w: &mut World, object: u32, order: &TreeOrder) -> Answer {
        let mut f = crate::scripting::delivery::functions(w);
        let mut cx = StepCx {
            game: &mut f.game,
            ctx: crate::ai::move_update::PathContext {
                scene: None,
                focus: None,
                safe_spot: &crate::game::carry_out::tests::nowhere,
            },
            object,
            now: 0.0,
            frame_ms: 0.0,
            update_ms: 0.0,
        };
        apply_tree(&mut cx, order)
    }

    /// When the trees' sub-action runs, it shall apply the tree named with the data's kind for a creature, and fail
    /// with -1 for an owner that is no creature. [CSSubActionHandler::ApplyOrRemoveAnimationTree 0x007A2110
    /// (`OR EAX,-1` 0x007A2157)]
    #[test]
    fn the_trees_sub_action_changes_only_a_creatures_trees() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::X);
        let order = TreeOrder::Apply {
            kind: 1,
            name: "t".into(),
        };
        // (case, the owner, the answer, the creature's tree orders after)
        let cases = [
            ("a creature applies", c, Answer::Done, vec![order.clone()]),
            ("no creature fails", p, Answer::Failed(-1), vec![order.clone()]),
        ];
        for (case, owner, answer, orders) in cases {
            assert_eq!(run_apply_tree(&mut w, owner, &order), answer, "{case}");
            assert_eq!(
                w.creature(c).map(|d| d.tree_orders.clone()),
                Some(orders),
                "{case}: the creature's trees"
            );
        }
        assert!(w.creature(p).is_none(), "the placeable has no trees to change");
    }
}
