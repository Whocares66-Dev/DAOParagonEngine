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
use crate::game::commands::INVALID_DATA;
use crate::game::commands::LOOPING;
use crate::game::commands::SUCCESSFUL;
use crate::game::commands::animation::AnimationStep;
use crate::game::commands::animation::Blend;
use crate::game::commands::animation::PlayRows;
use crate::game::commands::animation::PlayingAnimation;
use crate::game::effects::animation::object_animation_loops;
use crate::game::performing::PAUSE_ROW;
use crate::game::performing::row_loops;
use crate::math::Vec3;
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
        host.play_looping(step.playing.animation);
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
        adjust_controller_interaction_count(cx.f.world, object, true);
        step.playing.count_in();
    }
    match next {
        AnimationStep::Run { play, seconds, blend } => {
            if let (Some(row), Some(data)) = (play, cx.f.data) {
                host.play_row(row, blend, row_loops(data, row));
            }
            if setting_up {
                place(cx, host, &step.playing);
                if step.added_by == PlayAddedBy::Deathblow {
                    // The cast's clip hands on by itself when it is done, along its row's TransitionTo (the animation
                    // player's Done handler, `CCObject::OnAnimEventAnimationDone` 0x00696C50).
                    host.let_clip_run_out(Some(step.playing.animation));
                }
            }
            // +0x14 = +0xC + the next clip's time (0x007A44E0, 0x007A4732, 0x007A47FA).
            *length_ms = spent_ms + (seconds * crate::ai::ai_slice::MS_PER_SECOND).round() as i32;
            Answer::GoingOn
        }
        AnimationStep::End { status, play, blend } => end(cx, host, step.added_by, status, play, blend),
    }
}

/// What the play shows next and for how long ([`PlayingAnimation::step`]), timed by the creature's own clips. With no
/// tables at hand no row has a name, and the play fails as the exe's does for a row without one (`GdaTables::HasAnimName`
/// 0x005CAAF0, the test at the handler's head).
fn what_comes_now<N>(cx: &StepCx<'_, '_>, host: &dyn CommandHost<N>, playing: &mut PlayingAnimation) -> AnimationStep {
    let object = cx.object;
    let world = &*cx.f.world;
    let Some(data) = cx.f.data else {
        return AnimationStep::End {
            status: INVALID_DATA,
            play: None,
            blend: Blend::DEFAULT,
        };
    };
    playing.step(
        data,
        &PlayRows {
            // A row the creature's own trees lack has the length -1 s (`ModelAnimationTree::GetClipLength` 0x00813E60), so
            // its step is untimed and the command ends at its next step.
            length: &|row| model_animation_tree_get_clip_length(host.clip_seconds(row)),
            step_length: &|row| host.step_seconds(world, object, row),
            loops: &|row| object_animation_loops(world, data, object, row),
            deactivating: world.get(object).is_some_and(|o| o.deactivating),
        },
    )
}

/// The first run's set-up beside the play itself (0x007A462F to 0x007A4636): a play made to take its creature out of
/// the others' way (flag 5) counts its movement controller out (`AdjustControllerInteractionCount(0)` 0x006A0E30), and
/// the creature's walk is dropped (`CCCreature::DropWalk` 0x006A2A20), so a stop its command's start asked for plays no
/// clip.
fn set_up<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, playing: &PlayingAnimation) {
    if playing.counted_out() {
        adjust_controller_interaction_count(cx.f.world, cx.object, false);
    }
    host.parts().1.drop_walk();
}

/// The first clip's placement (`ApplyAnimationPlacement` 0x007A3370, called at 0x007A460D after the play): the clip's
/// root motion eased to the placement's target over the step's length; a placement that turns the creature clears the
/// movement controller's desired facing (`SetDesiredFacing` of the zero vector at 0x007A33CB), so the controller does not
/// turn it back.
fn place<N>(cx: &StepCx<'_, '_>, host: &mut dyn CommandHost<N>, playing: &PlayingAnimation) {
    let Some(placement) = playing.placement() else {
        return;
    };
    if placement.facing.is_some() {
        host.parts().1.desired_facing = Vec3::ZERO;
    }
    let seconds = host.step_seconds(cx.f.world, cx.object, playing.animation);
    host.clip_placed(playing.animation, seconds, placement);
}

/// The play's end: the step's answer for its status (1 done, any other the command's result), and its clip left as the
/// exe leaves it: a loop that ends as "looping" goes on, a one-shot of a command or a cast is let run out, a flight's is
/// left to its clip set.
fn end<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    added_by: PlayAddedBy,
    status: i32,
    play: Option<i32>,
    blend: Blend,
) -> Answer {
    let (object, now) = (cx.object, cx.now);
    announce(
        host,
        format!("{now:.2} s: object {object} completes its animation, {status}"),
    );
    match play {
        // A loop reached with nLoops below 0 ends the command at once and goes on looping on the creature.
        Some(row) if status == LOOPING => host.play_row(row, blend, true),
        _ if status == LOOPING || added_by == PlayAddedBy::Flight => {}
        _ => host.let_clip_run_out(Some(play.unwrap_or(PAUSE_ROW))),
    }
    if status == SUCCESSFUL {
        Answer::Done
    } else {
        Answer::Failed(status)
    }
}

/// One run of a tree change (sub-action 5, `CSSubActionHandler::ApplyOrRemoveAnimationTree` 0x007A2110): the order handed to
/// the creature's trees (`ApplyAnimationTree(kind, name)`), done at once.
pub(super) fn apply_tree(cx: &mut StepCx<'_, '_>, order: &TreeOrder) -> Answer {
    if let Some(o) = cx.f.world.get_mut(cx.object) {
        o.creature.tree_orders.push(order.clone());
    }
    Answer::Done
}

#[cfg(test)]
mod tests {
    use crate::game::carry_out::tests::Bare;
    use crate::game::commands::animation::Blend;
    use crate::game::commands::contract_tests::{FRAME_MS, Stage};
    use crate::game::commands::{INVALID_DATA, LOOPING, PLAY_ANIMATION, SUCCESSFUL};
    use crate::math::Vec3;
    use crate::scripting::commands::names::COMMAND_PLAY_ANIMATION;
    use crate::scripting::value::Value::Int as I;
    use crate::test_support::TableRows;

    /// The animation table's number among the m2da tables.
    const ANIMATIONS: i32 = crate::game::commands::animation::TABLE_ANIMATIONS;
    /// A one-shot row, a looping row and the looping row's exit, with their clips' seconds.
    const WAVE: i32 = 640;
    const DANCE: i32 = 641;
    const DANCE_EXIT: i32 = 642;
    const WAVE_SECONDS: f32 = 1.0;
    const DANCE_SECONDS: f32 = 0.5;
    const EXIT_SECONDS: f32 = 0.25;
    /// A row the animation table does not name.
    const UNNAMED: i32 = 999;
    /// The animation table's Type bit of a looping row.
    const TYPE_LOOPS: i32 = 1;
    /// The most frames a test waits for a command's end.
    const MOST_FRAMES: usize = 200;

    /// A stage with one creature that has the three clips, and the animation table naming their rows.
    fn stage() -> (Stage, u32) {
        let table = TableRows::default()
            .text(ANIMATIONS, "AnimName", WAVE, "wave")
            .text(ANIMATIONS, "AnimName", DANCE, "dance")
            .text(ANIMATIONS, "AnimName", DANCE_EXIT, "dance_exit")
            .int(ANIMATIONS, "Type", DANCE, TYPE_LOOPS)
            .int(ANIMATIONS, "TransitionTo", DANCE, DANCE_EXIT);
        let table: &'static TableRows = Box::leak(Box::new(table));
        let mut s = Stage::new();
        s.data = Some(table);
        let c = s.creature(Vec3::ZERO);
        let body = s.bodies.get_mut(&c).unwrap();
        body.clips.insert(WAVE, WAVE_SECONDS);
        body.clips.insert(DANCE, DANCE_SECONDS);
        body.clips.insert(DANCE_EXIT, EXIT_SECONDS);
        (s, c)
    }

    /// `AddCommand(c, CommandPlayAnimation(row, loops, play next, blend in))`.
    fn play(s: &mut Stage, c: u32, row: i32, loops: i32, next: bool) {
        let command = s
            .cmd(c, COMMAND_PLAY_ANIMATION, &[I(row), I(loops), I(i32::from(next)), I(1)])
            .remove(0);
        s.give(c, &command);
    }

    /// Frames until the creature's command has ended: the seconds it was under way, from the step that started it.
    fn lasted(s: &mut Stage, c: u32) -> f32 {
        s.frame(FRAME_MS);
        let began = s.now;
        for _ in 0..MOST_FRAMES {
            if s.current(c) == 0 {
                return s.now - began;
            }
            s.frame(FRAME_MS);
        }
        panic!("the animation never ended");
    }

    fn body(s: &Stage, c: u32) -> &Bare {
        &s.bodies[&c]
    }

    /// The seconds two steps take: a command that finishes in one step ends at the head of the next.
    fn two_steps() -> f32 {
        2.0 * FRAME_MS / 1000.0
    }

    /// The handler's set-up for a row that does not loop (0x007A4390: the sub-action's length is the row's
    /// `AnimationStepLength`, and at its end with no next clip the answer is 1): the clip is played once at the blend
    /// 2.5, the command lasts the clip's step length, to two steps, and ends with success, its clip let run out.
    #[test]
    fn a_one_shot_plays_once_for_its_step_length_and_ends_with_success() {
        let (mut s, c) = stage();
        play(&mut s, c, WAVE, 0, false);
        let time = lasted(&mut s, c);
        assert!((WAVE_SECONDS..=WAVE_SECONDS + two_steps()).contains(&time), "{time}");
        assert_eq!(body(&s, c).played, [(WAVE, Blend::DEFAULT, false)]);
        assert_eq!(body(&s, c).ran_out.len(), 1, "the clip is let run out, not stopped");
        assert_eq!(s.completes(c), [(PLAY_ANIMATION, SUCCESSFUL)]);
    }

    /// A looping row is timed by its clip's length times the loops asked (`IsAnimationLooping` 0x00695390, the length
    /// times int 2 at 0x007A44D0), and with "play next" its TransitionTo, the loop's exit, is then played at the blend
    /// code of a fifth of its length and timed by its own step length (0x007A4723, 0x007A4748).
    #[test]
    fn a_loop_lasts_its_length_times_its_loops_and_then_plays_its_exit() {
        const LOOPS: i32 = 3;
        let (mut s, c) = stage();
        play(&mut s, c, DANCE, LOOPS, true);
        let time = lasted(&mut s, c);
        let whole = DANCE_SECONDS * LOOPS as f32 + EXIT_SECONDS;
        assert!((whole..=whole + 2.0 * two_steps()).contains(&time), "{time}");
        assert_eq!(
            body(&s, c).played,
            [(DANCE, Blend::DEFAULT, true), (DANCE_EXIT, Blend::ExitClip, false)]
        );
        assert_eq!(s.completes(c), [(PLAY_ANIMATION, SUCCESSFUL)]);
    }

    /// A loop asked for with a count below 0 answers 2 as soon as its time, which is not above 0, is out (0x007A46B0:
    /// `return 2` for int 2 below 0): the command ends with COMMAND_LOOPING without waiting, and the clip goes on
    /// looping on the creature.
    #[test]
    fn a_loop_of_minus_one_ends_at_once_as_looping_and_goes_on_playing() {
        let (mut s, c) = stage();
        play(&mut s, c, DANCE, -1, false);
        s.frames(2);
        assert_eq!(s.current(c), 0);
        assert_eq!(s.completes(c), [(PLAY_ANIMATION, LOOPING)]);
        assert_eq!(body(&s, c).played.last(), Some(&(DANCE, Blend::DEFAULT, true)));
        assert!(body(&s, c).ran_out.is_empty(), "a loop is not let run out");
    }

    /// The handler's head (0x007A4390: an animation of 0, or one `GdaTables::HasAnimName` 0x005CAAF0 does not know,
    /// answers -3): a row the table does not name fails the command with COMMAND_FAILED_INVALID_DATA and plays nothing.
    #[test]
    fn a_row_the_table_does_not_name_fails_with_invalid_data_and_plays_nothing() {
        let (mut s, c) = stage();
        play(&mut s, c, UNNAMED, 0, false);
        s.frames(2);
        assert_eq!(s.completes(c), [(PLAY_ANIMATION, INVALID_DATA)]);
        assert!(body(&s, c).played.is_empty());
    }
}
