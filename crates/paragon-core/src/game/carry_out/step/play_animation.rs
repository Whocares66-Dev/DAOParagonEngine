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
//! 1. while its time is not out, it goes on and nothing else is done;
//! 2. the rule is asked what comes now, with the creature's clip lengths as its body gives them;
//! 3. start the first clip and apply its placement, then count the controller out where requested and drop the walk;
//! 4. the controller is counted in again once the play's time has run out;
//! 5. the rule's answer is carried out: the next clip played where requested and the
//!    step's length set, or the step answers how it ended, its clip left as the exe leaves it.
//!
//! Beside it, the tree change a PlayAnimation carries is a step of its own (sub-action 5, [`apply_tree`]): before the
//! play for the kinds that put a tree on, after it for the kind that takes one off, so a play that fails or loops on
//! never takes it off.
//!
//! Stands for `CSSubActionHandler::PlayAnimation` (0x007A4390) and `CSSubActionHandler::ApplyOrRemoveAnimationTree`
//! (0x007A2110), added by `Commands::PlayAnimationStart` (0x00744870), `CCObject::AddPlayAnimationSubAction`
//! (0x007A5FC0, a deathblow's cast from 0x00745E10) and `CSSubActionHandler::Fly` (0x007A2B60 at 0x007A3053).
//! [`CommandHost`] supplies clip lengths and the movement controller. The play records its successor
//! for `CCObject::OnAnimEventAnimationDone` (0x00696C50).

use crate::animation::trees::model_animation_tree_get_clip_length;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::step::announce;
use crate::game::carry_out::sub_actions::Answer;
use crate::game::combat::deathblow::adjust_controller_interaction_count;
use crate::game::commands::SUCCESSFUL;
use crate::game::commands::animation::AnimationStep;
use crate::game::commands::animation::PlayRows;
use crate::game::commands::animation::PlayingAnimation;
use crate::game::effects::animation::object_animation_loops;
use crate::world::properties::TreeOrder;

/// The whole milliseconds a step's answer runs for ([`AnimationStep::Run`]'s seconds), which the sub-action's length
/// (+0x14) is counted in. [`PlayingAnimation::step`] answers whole milliseconds over 1000, the exe's integer lengths
/// already cut and multiplied, so the nearest integer is those milliseconds again and nothing the exe truncates is
/// rounded up. A truncation here would lose a millisecond: 251 ms as seconds lies just under 0.251, and its product
/// with 1000 is 250.99998.
fn run_ms(seconds: f32) -> i32 {
    (seconds * crate::ai::ai_slice::MS_PER_SECOND).round() as i32
}

/// Non-creatures have no Walker or creature performer. Advance their command on the same
/// timer, including the untimed case for a missing clip. An animated SetObjectActive(false)
/// relies on PlayAnimationEnd to actually release the object and its collision.
pub(super) fn run_object(
    game: &crate::game::Game<'_>,
    object: u32,
    playing: &mut PlayingAnimation,
    spent_ms: i32,
    length_ms: &mut i32,
) -> Answer {
    if playing.phase().is_some() && spent_ms < *length_ms {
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
    match playing.step(game.tables, &rows) {
        AnimationStep::Run { seconds, .. } => {
            *length_ms = spent_ms + run_ms(seconds);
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
    playing: &mut PlayingAnimation,
    spent_ms: i32,
    length_ms: &mut i32,
) -> Answer {
    // `SubAction::RemainingMs` (0x007A1AE0) against the lead the rule has already taken off the length.
    let left = if *length_ms > 0 { *length_ms - spent_ms } else { 0 };
    let started = playing.phase().is_some();
    if started && left > 0 {
        return Answer::GoingOn;
    }
    let object = cx.object;
    let next = what_comes_now(cx, &*host, playing);
    let (AnimationStep::Run { first, .. } | AnimationStep::End { first, .. }) = next;
    if let Some(clip) = first {
        // Play once, even on a zero-length step (0x007A45B3). ApplyAnimationPlacement
        // takes the same scaled clip length that the command measured (0x007A460D).
        crate::animation::play::played(
            cx.game.world,
            cx.game.tables,
            object,
            clip.row,
            playing.speed(),
            clip.blend.code(),
            true,
        );
        if let Some(placement) = playing.placement() {
            crate::game::sync::apply_animation_placement(cx.game.world, object, clip.length_ms, &placement);
        }
        set_up(cx, host, playing);
    }
    // The controller is counted in again once the time left is not above the play's int 6, which no maker sets above 0
    // (0x007A467E): on a run after the set-up, or on the set-up's own where the play is untimed.
    let time_is_out = started || matches!(next, AnimationStep::End { .. });
    if playing.counted_out() && time_is_out {
        adjust_controller_interaction_count(cx.game.world, object, true);
        playing.count_in();
    }
    match next {
        AnimationStep::Run {
            play, seconds, blend, ..
        } => {
            if let Some(row) = play {
                crate::animation::play::played(cx.game.world, cx.game.tables, object, row, 1.0, blend.code(), true);
            }
            // +0x14 = +0xC + the next clip's time (0x007A44E0, 0x007A4732, 0x007A47FA).
            *length_ms = spent_ms + run_ms(seconds);
            Answer::GoingOn
        }
        AnimationStep::End { status, .. } => {
            let now = cx.now;
            announce(
                host,
                format!("{now:.2} s: object {object} completes its animation, {status}"),
            );
            if status == SUCCESSFUL {
                Answer::Done
            } else {
                Answer::Failed(status)
            }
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

/// One run of a tree change (sub-action 5, `CSSubActionHandler::ApplyOrRemoveAnimationTree` 0x007A2110): the order
/// handed to the creature's trees (`ApplyAnimationTree(kind, name)`), done at once; for an owner that is no creature
/// (its slot 0x10 answering null) the command fails with -1 (0x007A2110).
pub(super) fn apply_tree<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, order: &TreeOrder) -> Answer {
    let Some(o) = cx.game.world.creature_mut(cx.object) else {
        return Answer::Failed(crate::game::combat::attack::FAILED);
    };
    o.tree_orders.push(order.clone());
    host.apply_cast_trees(cx.game.world);
    Answer::Done
}

/// One run of the other branch of the tree change (sub-action 5 with its flag 0 set, 0x007A2110): the creature's
/// temporary trees taken off in their order and the list of them emptied (`CCCreature::RemoveTemporaryAnimationTrees`
/// 0x006B5D00, [`crate::world::World::remove_temporary_animation_trees`]), done at once; for an owner that is no
/// creature the command fails with -1, as the apply's branch does.
pub(super) fn remove_temporary_trees<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> Answer {
    if cx.game.world.creature(cx.object).is_none() {
        return Answer::Failed(crate::game::combat::attack::FAILED);
    }
    cx.game.world.remove_temporary_animation_trees(cx.object);
    host.apply_cast_trees(cx.game.world);
    Answer::Done
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::movement::movement_controller::MovementController;
    use crate::ai::pathfinding::grid::WalkGrid;
    use crate::game::carry_out::Carrying;
    use crate::game::carry_out::step::FlyClip;
    use crate::game::carry_out::tests::Bare;
    use crate::game::combat::deathblow::DeathblowFigures;
    use crate::game::data_arrays::DataArrays;
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// A minimal host wrapper that records how many times `apply_cast_trees` ran synchronously.
    #[derive(Default)]
    struct CountingHost {
        bare: Bare,
        trees_applied: usize,
    }

    impl CommandHost<()> for CountingHost {
        fn parts(&self) -> (&Carrying, &MovementController<()>) {
            self.bare.parts()
        }
        fn carrying_mut(&mut self) -> &mut Carrying {
            self.bare.carrying_mut()
        }
        fn controller_mut(&mut self) -> &mut MovementController<()> {
            self.bare.controller_mut()
        }
        fn here(&self) -> Vec3 {
            self.bare.here()
        }
        fn forward(&self) -> Vec3 {
            self.bare.forward()
        }
        fn posed(&self, world: &World) -> bool {
            self.bare.posed(world)
        }
        fn strafes(&self) -> bool {
            self.bare.strafes()
        }
        fn combat_speed(&self, world: &World) -> bool {
            self.bare.combat_speed(world)
        }
        fn has_clip(&self, world: &World, row: i32) -> bool {
            self.bare.has_clip(world, row)
        }
        fn fly_clip(&self, world: &World, row: i32) -> Option<FlyClip> {
            self.bare.fly_clip(world, row)
        }
        fn step_seconds(&self, world: &World, object: u32, row: i32) -> f32 {
            self.bare.step_seconds(world, object, row)
        }
        fn clip_seconds(&self, world: &World, row: i32) -> Option<f32> {
            self.bare.clip_seconds(world, row)
        }
        fn playing_row(&self, world: &World) -> i32 {
            self.bare.playing_row(world)
        }
        fn stop_left(&self, world: &World, object: u32) -> f32 {
            self.bare.stop_left(world, object)
        }
        fn use_spot(
            &self,
            grid: &WalkGrid,
            world: &World,
            target: u32,
            user: Vec3,
            personal_space: f32,
            eye: f32,
            retry: bool,
            probe: &crate::world::placement::SafeProbe,
        ) -> Option<Vec3> {
            self.bare
                .use_spot(grid, world, target, user, personal_space, eye, retry, probe)
        }
        fn sees(&self, ray: Option<crate::game::combat::attack::line_of_sight::SightRay>, target: u32) -> bool {
            self.bare.sees(ray, target)
        }
        fn views(&self, world: &World, a: u32, b: u32) -> bool {
            self.bare.views(world, a, b)
        }
        fn begin_move(&mut self, world: &mut World) {
            self.bare.begin_move(world);
        }
        fn set_weapon_state(&mut self, world: &mut World, object: u32, mode: i32) {
            self.bare.set_weapon_state(world, object, mode);
        }
        fn apply_cast_trees(&mut self, world: &mut World) {
            self.trees_applied += 1;
            self.bare.apply_cast_trees(world);
        }
        fn deathblow_figures(&self, target: u32) -> DeathblowFigures {
            self.bare.deathblow_figures(target)
        }
        fn sheathing(&mut self, world: &mut World, object: u32, request: &DataArrays) -> Option<f32> {
            self.bare.sheathing(world, object, request)
        }
        fn end_commands(&mut self, world: &mut World, object: u32) {
            self.bare.end_commands(world, object);
        }
        fn attacking(
            &mut self,
            game: &mut crate::game::Game<'_>,
            now: f32,
            ms: f32,
            run: &mut dyn FnMut(&mut crate::game::Game<'_>, &mut dyn crate::game::swing::carry_out::AttackHost),
        ) {
            self.bare.attacking(game, now, ms, run);
        }
        fn using(
            &mut self,
            game: &mut crate::game::Game<'_>,
            now: f32,
            ms: f32,
            run: &mut dyn FnMut(&mut crate::game::Game<'_>, &mut dyn crate::game::cast::use_ability::UseHost),
        ) {
            self.bare.using(game, now, ms, run);
        }
        fn say(&mut self, line: String) {
            self.bare.say(line);
        }
        fn log(&mut self, line: &str) {
            self.bare.log(line);
        }
        fn info(&mut self, line: &str) {
            self.bare.info(line);
        }
        fn debug(&mut self, line: &str) {
            self.bare.debug(line);
        }
    }

    /// One run of the trees' step for `object`, as the runner gives it: its answer and tree-apply count.
    fn run_apply_tree(w: &mut World, object: u32, order: &TreeOrder) -> (Answer, usize) {
        let mut f = crate::scripting::delivery::functions(w);
        let mut cx = StepCx {
            game: &mut f.game,
            ctx: crate::ai::move_update::PathContext {
                scene: None,
                focus: None,
            },
            object,
            now: 0.0,
            frame_ms: 0.0,
            update_ms: 0.0,
        };
        let mut host = CountingHost::default();
        let answer = apply_tree(&mut cx, &mut host, order);
        (answer, host.trees_applied)
    }

    /// When the trees' sub-action runs, it shall apply the tree named with the data's kind for a creature, synchronize
    /// trees immediately on the host, and fail with -1 for an owner that is no creature.
    /// [CSSubActionHandler::ApplyOrRemoveAnimationTree 0x007A2110 (`OR EAX,-1` 0x007A2157)]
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
        assert_eq!(run_apply_tree(&mut w, c, &order), (Answer::Done, 1));
        assert_eq!(
            w.creature(c).unwrap().tree_orders.as_slice(),
            std::slice::from_ref(&order)
        );
        assert_eq!(run_apply_tree(&mut w, p, &order), (Answer::Failed(-1), 0));
        assert_eq!(
            w.creature(c).unwrap().tree_orders,
            [order],
            "a failed step leaves the creature alone"
        );
        assert!(w.creature(p).is_none(), "the placeable has no trees to change");
    }

    /// Removing temporary trees (sub-action 5 with flag 0) synchronizes host trees before returning Done.
    #[test]
    fn remove_temporary_trees_applies_trees_synchronously() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.creature_data_mut(c).temporary_trees = vec!["temp_tree".into()];
        let mut f = crate::scripting::delivery::functions(&mut w);
        let mut cx = StepCx {
            game: &mut f.game,
            ctx: crate::ai::move_update::PathContext {
                scene: None,
                focus: None,
            },
            object: c,
            now: 0.0,
            frame_ms: 0.0,
            update_ms: 0.0,
        };
        let mut host = CountingHost::default();
        assert_eq!(remove_temporary_trees(&mut cx, &mut host), Answer::Done);
        assert_eq!(host.trees_applied, 1);
    }

    /// The step's seconds are whole milliseconds over 1000 (`PlayingAnimation::step`), and the sub-action's length is
    /// those milliseconds again, every one of them: 251 and 253 ms, whose seconds times 1000 fall just under the
    /// integer, are not cut to 250 and 252.
    #[test]
    fn run_ms_gives_back_the_whole_ms_a_step_answered() {
        for ms in (0..20_000).chain([59_999, 250_001, 3_600_000]) {
            assert_eq!(run_ms(ms as f32 / crate::ai::ai_slice::MS_PER_SECOND), ms);
        }
    }

    /// Switching weapon sets (sub-action 22) synchronizes host trees before returning Done.
    #[test]
    fn switch_weapon_set_applies_trees_synchronously() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let mut f = crate::scripting::delivery::functions(&mut w);
        let mut cx = StepCx {
            game: &mut f.game,
            ctx: crate::ai::move_update::PathContext {
                scene: None,
                focus: None,
            },
            object: c,
            now: 0.0,
            frame_ms: 0.0,
            update_ms: 0.0,
        };
        let mut host = CountingHost::default();
        assert_eq!(
            crate::game::carry_out::step::switch_weapon_sets::switch_weapon_set(&mut cx, &mut host, 1),
            Answer::Done
        );
        assert_eq!(host.trees_applied, 1);
    }
}
