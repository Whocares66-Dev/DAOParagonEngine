//! A creature plays a clip as its command: the PlayAnimation command, and the play a deathblow's start adds for its cast.
//!
//! The command's one sub-action (37) shows an animation row for a time and then says how the command ended. What it
//! shows next, and for how long, is the rule of [`PlayingAnimation::step`]: a one-shot for its length, a loop for its
//! length times the loops asked, then with "play next" the row's exit, each timed by the creature's own clips.
//!
//! In order, each time the sub-action is run ([`step_animation`]; first by the command's start, then whenever the time
//! of its last answer is up):
//! 1. the rule is asked what comes now, with the creature's clip lengths as its body gives them;
//! 2. on the first run only: a play made to take its creature out of the others' way counts its movement controller
//!    out, and the creature's walk is dropped;
//! 3. the controller is counted in again once the play's time has run out;
//! 4. the rule's answer is carried out: the next clip played (the first with its placement, where it has one) and the
//!    step timed, or the command ended with its result and its clip left to run out (a loop that ends as "looping"
//!    goes on).
//!
//! Stands for `CSSubActionHandler::PlayAnimation` (0x007A4390), added by `Commands::PlayAnimationStart` (0x00744870)
//! and, for a deathblow's cast, by `CCObject::AddPlayAnimationSubAction` (0x007A5FC0). The body ([`CommandHost`]) is
//! asked only for its clips' lengths, and to play a row, place a clip's root motion or let a clip run out.

use crate::animation::trees::model_animation_tree_get_clip_length;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::step::announce;
use crate::game::combat::deathblow::adjust_controller_interaction_count;
use crate::game::commands::CommandData;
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

/// A PlayAnimation command's start: its sub-action made and run once; it may end on that run. Resumed (flag 0 set): at
/// the animation and the phase the record names, for what is left of its step. The exe's handler makes no play call
/// then (0x007A4390); the clip the creature shows is the loop the loader plays from its start (`CCObject::LoadFromStruct`
/// 0x00698ED0, ObjectLoopingAnimation), the step's phase 1 ([`crate::game::carry_out::resumed_clip_plays`]); a one-shot's step runs out with the
/// creature standing. The loader records it as the current animation (`SetCurrentAnimation` at 0x00699045).
pub(super) fn begin_animation<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    command: &CommandData,
    resumed: Option<(i32, u8, crate::game::commands::Subaction)>,
) {
    let (object, now) = (cx.object, cx.now);
    if let Some((animation, phase, saved)) = resumed {
        // The step is where the record puts it: TimeIndex gone of Length, and the record's other fields as read (a save taken
        // now keeps them).
        let length = saved.length_ms.max(0) as f32 / crate::ai::ai_slice::MS_PER_SECOND;
        let elapsed = (saved.elapsed_ms.max(0) as f32 / crate::ai::ai_slice::MS_PER_SECOND).min(length);
        // The lead the record holds (its int 5), which the steps before the save may have raised or cleared.
        let lead = saved.ints.get(5).copied().unwrap_or(0);
        host.parts().0.animation = Some(PlayingAnimation::resumed(command, animation, phase).with_lead(lead));
        if crate::game::carry_out::resumed_clip_plays(phase) {
            host.play_looping(animation);
        }
        let c = host.parts().0;
        c.until = Some(now + length - elapsed);
        c.step = Some((now - elapsed, length));
        c.kept = Some(saved);
        return;
    }
    host.parts().0.kept = None;
    // The tree change a kind 0 or 1 carries is sub-action 5 at the front: carried out before the clip plays.
    if let Some((order, true)) = crate::game::performing::animation_tree_order(command)
        && let Some(o) = cx.f.world.get_mut(object)
    {
        o.creature.tree_orders.push(order);
    }
    host.parts().0.animation = Some(PlayingAnimation::new(command));
    step_animation(cx, host);
}

/// One run of the creature's play under way (`CSSubActionHandler::PlayAnimation` 0x007A4390). Whether the command ended.
///
/// No end stops a clip: `Commands::PlayAnimationEnd` (0x00746E80, with `EndShared` 0x00746900) plays nothing whatever
/// the result, and the sub-action answers 1 with nothing played where a looping clip's time is out with no next clip
/// asked for. A looping clip goes on until the next play; a one-shot is let run out.
pub(super) fn step_animation<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> bool {
    let (object, now) = (cx.object, cx.now);
    let Some(mut playing) = host.parts().0.animation.take() else {
        return true;
    };
    let before = playing.clone();
    let step = what_comes_now(cx, &*host, &mut playing);
    let setting_up = before.drops_walk(&step);
    if setting_up {
        set_up(cx, host, &playing);
    }
    // The controller is counted in again once the time left is not above the play's int 6, which no maker sets above 0
    // (0x007A467E): on a run after the set-up, or on the set-up's own where the play is untimed.
    let time_is_out = before.phase().is_some() || matches!(step, AnimationStep::End { .. });
    if playing.counted_out() && time_is_out {
        adjust_controller_interaction_count(cx.f.world, object, true);
        playing.count_in();
    }
    match step {
        AnimationStep::Run { play, seconds, blend } => {
            if let (Some(row), Some(data)) = (play, cx.f.data) {
                host.play_row(row, blend, row_loops(data, row));
            }
            if setting_up {
                place(cx, host, &playing);
            }
            let c = host.parts().0;
            c.until = Some(now + seconds);
            c.step = Some((now, seconds));
            c.animation = Some(playing);
            false
        }
        AnimationStep::End { status, play, blend } => {
            end(cx, host, status, play, blend);
            true
        }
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
/// root motion eased to the placement's target over the step's length.
fn place<N>(cx: &StepCx<'_, '_>, host: &mut dyn CommandHost<N>, playing: &PlayingAnimation) {
    let Some(placement) = playing.placement() else {
        return;
    };
    let seconds = host.step_seconds(cx.f.world, cx.object, playing.animation);
    host.clip_placed(playing.animation, seconds, placement);
}

/// The play's end: the command finished with `status`, and its clip left as the exe leaves it. A tree change of kind 2
/// is sub-action 5 at the back: carried out once the clip is done, not for a command that failed.
fn end<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, status: i32, play: Option<i32>, blend: Blend) {
    let (object, now) = (cx.object, cx.now);
    if status == SUCCESSFUL
        && let Some(o) = cx.f.world.get_mut(object)
        && let Some((order, false)) = o
            .current
            .as_ref()
            .and_then(crate::game::performing::animation_tree_order)
    {
        o.creature.tree_orders.push(order);
    }
    cx.f.world.complete(object, status);
    announce(
        host,
        format!("{now:.2} s: object {object} completes its animation, {status}"),
    );
    match play {
        // A loop reached with nLoops below 0 ends the command at once and goes on looping on the creature.
        Some(row) if status == LOOPING => host.play_row(row, blend, true),
        _ if status == LOOPING => {}
        _ => host.let_clip_run_out(Some(play.unwrap_or(PAUSE_ROW))),
    }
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
