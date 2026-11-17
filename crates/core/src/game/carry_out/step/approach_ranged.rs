//! `CSSubActionHandler::ApproachRanged`: the walk to a creature and the move to an object that is no placeable.

use crate::ai::in_way::Blocked;
use crate::ai::move_update::mover_of;
use crate::game::approach;
use crate::game::approach::Approach;
use crate::game::approach::Band;
use crate::game::approach::TIMEOUT;
use crate::game::carry_out::carrying::Follow;
use crate::game::carry_out::search::Searching;
use crate::game::carry_out::search::Then;
use crate::game::carry_out::search::step_search;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::Outcome;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::step::current_id;
use crate::game::carry_out::step::move_to_location::fail_walk;
use crate::game::commands::CommandData;
use crate::game::commands::SUCCESSFUL;
use crate::game::performing::run_flag;
use crate::game::performing::runs;

/// A move to an object's or a talk's flag 13: a dead target is valid (`ApproachTargetValid` 0x007A59C0).
pub(super) const FLAG_ALLOW_DEAD: usize = 13;

/// A walk to a creature (ApproachRanged 0x007AA200, every run after the first, a search under way or a path walked): the
/// target tested valid, else -7 (ApproachTargetValid 0x007A59C0); the goal chosen again where the target has moved from where
/// the walk was sent (ApproachGoalMoved 0x007A50F0: within 4 m any move, beyond a move past 1.55 m; SetApproachGoal
/// 0x007A6CA0, vectors 1 and 3 the target's place), its search the move update's flag 3, a new one from call 1 even while one
/// is under way (0x007A9240); then the timeout, -10 (ApproachTimedOut 0x007A2210). Before the move update's own tests, as
/// there. A follow is none for a move away (its flag 5 skips the re-goal, 0x007AA4D0). Some where the step ends here.
pub(super) fn follow<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> Option<Outcome> {
    let object = cx.object;
    let c = host.parts().0;
    let follow = c.follow?;
    if !(c.moving || c.searching.is_some()) || current_id(cx.f.world, object) != Some(follow.command) {
        return None;
    }
    let world = &*cx.f.world;
    let target = world.get(follow.target).map(|t| t.position);
    let gone = target.is_none()
        || approach::target_gone(
            world.is_dead(follow.target),
            follow.allow_dead,
            world.get(follow.target).map(|t| t.area) != world.get(object).map(|o| o.area),
            follow.target == object,
            0.0,
        );
    if gone {
        let c = host.parts().0;
        c.approach_timer = None;
        c.moving = false;
        c.goal = None;
        c.band = None;
        c.talking = None;
        c.follow = None;
        c.searching = None;
        fail_walk(
            cx,
            host,
            crate::game::combat::attack::TARGET_DESTROYED,
            "loses its target",
        );
        return Some(Outcome::Done);
    }
    // A walk waiting for a creature in its way searches nothing (the move update answers at its head in state 4,
    // 0x007A9190); its re-goal is taken when the wait is out.
    let stop_left = host.stop_left(cx.f.world, object);
    let here = host.here();
    let c = host.parts().0;
    let waiting = matches!(c.blocked, Blocked::Waiting(_));
    let there =
        target.filter(|there| !waiting && approach::goal_moved(Some(follow.seen), here.xy(), there.xy(), stop_left))?;
    // The timeout is tested on the re-goal's run too: a target that keeps moving re-goals every update (ApproachTimedOut
    // 0x007A2210).
    let searched = c.searching.as_mut().and_then(|s| s.then.timer_mut());
    if searched.or(c.approach_timer.as_mut()).is_some_and(|a| a.timed_out()) {
        c.approach_timer = None;
        c.moving = false;
        c.goal = None;
        c.searching = None;
        fail_walk(cx, host, TIMEOUT, "times out");
        return Some(Outcome::Done);
    }
    c.follow = Some(Follow {
        seen: there.xy(),
        ..follow
    });
    // A walk under way re-goals in place; a first search not yet answered starts again with what it was for (the first run's
    // own work, the auto modes and the goal chooser, run again on its call 1).
    let (range, then) = match c.searching.take() {
        Some(search) if !c.moving && search.command == follow.command => (search.range, search.then),
        _ => (follow.range, Then::Regoal),
    };
    c.searching = Some(Searching {
        command: follow.command,
        goal: there,
        range,
        calls: 0,
        then,
    });
    None
}

/// A move to an object that is no placeable (0x00746F00, commands.md; a placeable's is the use spot's walk): within float 0's
/// range of it (ApproachRanged, sub-action 15), or, where float 4 is set (MoveAwayFromObject), to the point
/// [`crate::game::approach::away_goal::flee_goal`] finds (0x007A5450, read: a straight walk to a point float 4 from the target, else no path).
pub(super) fn begin_move_to_object<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: &CommandData) {
    let (object, now) = (cx.object, cx.now);
    let Some(target) = command.objects.first().and_then(|o| cx.f.world.get(*o)) else {
        return;
    };
    let (target_id, there, target_area) = (target.id, target.position.xy(), target.area);
    let here = host.here();
    // ApproachRanged (0x007AA200) clamps floats 0 and 1 first (ClampRangeFloats 0x007A2270), tests the band (WithinBand
    // 0x007A3090) and walks to a goal float 1 from the target ([`crate::ai::move_update::plain_goal`]).
    let (range, least) = approach::clamp_range(
        command.floats.first().copied().unwrap_or(0.0),
        command.floats.get(1).copied().unwrap_or(0.0),
    );
    let away = command.floats.get(4).copied().unwrap_or(0.0);
    // ApproachTargetValid (0x007A59C0, the -7 exit of 0x007AA28B): a dead target, unless flag 13 allows it, or the creature
    // itself with no away distance, is a target gone. Tested here at the start, and on every later run of the approach by
    // [`follow`], as the engine does.
    let world = &*cx.f.world;
    if approach::target_gone(
        world.is_dead(target_id),
        command.flag(FLAG_ALLOW_DEAD),
        Some(target_area) != world.get(object).map(|o| o.area),
        command.objects[0] == object,
        away,
    ) {
        cx.f.world
            .complete(object, crate::game::combat::attack::TARGET_DESTROYED);
        return;
    }
    // Away from a creature (0x007A5450): a point `away` from the target, straight to walk, none else.
    let flee = approach::asks_away_goal(away).then(|| crate::game::combat::attack::reach::per_space(cx.f, object));
    // The approach (sub-action 15: 0x00746F00) runs the move update 0x007A9130 from its first run (0x007AA200): a search, as a
    // move's ([`step_search`]), unless the creature is in range already or flees (0x007A5450's straight walk: the goal's
    // RequestPath answers 1 at once). The countdown, armed at the approach's first run where float 5 is above 0 (0x007AA312).
    let timer = approach::approach_timeout(command).map(|t| Approach::new(now, Some(t)));
    if crate::game::carry_out::approach_searches(flee.is_some(), here.xy(), there, range, least) {
        let c = host.parts().0;
        c.follow = flee.is_none().then_some(Follow {
            command: command.id,
            target: command.objects[0],
            seen: there,
            range: (range, least),
            allow_dead: command.flag(FLAG_ALLOW_DEAD),
        });
        c.searching = Some(Searching {
            command: command.id,
            goal: there.extend(0.0),
            range: (range, least),
            calls: 0,
            then: Then::Object { timer },
        });
        step_search(cx, host);
        return;
    }
    let mover = mover_of(cx.ctx.data, cx.f.world, object);
    let world = &mut *cx.f.world;
    let path = cx.grid.as_deref_mut().and_then(|g| {
        let Some(space) = flee else {
            return Some(vec![here]);
        };
        // The mover as the pathfinder sees it, its class too: a ghost (the wisps) minds no creature's stamp (kind 6).
        // 0x007A5450 lifts the mover's own stamp (LiftObstacle 0x00A627D0 at 0x007A553C) before any candidate and puts it
        // back on both exits (PlaceObstacle 0x006A3BC0 at 0x007A596D, 0x007A59A3), in place; the target's is not lifted
        // (DAOLib dev/PATHFINDING.md "The away goal"). Without it a class 0 mover's start cell is kind 6 and the straight walk
        // (Direct 0x00A626F0) fails at its first sample.
        let goal = g.with_lifted(object, |grid| {
            crate::game::approach::away_goal::choose_away_goal(
                here.xy(),
                there,
                away,
                space,
                // The function's own seed (`ChooseAwayGoal::s_randomSeed` 0x00C389D8), not the scripts' `Random`.
                &mut |n| world.random.away_goal_below(n.max(0) as u32) as i32,
                // IsFree's radius, half the size (`MovementPath::IsFree` 0x00A62A90).
                &|p, strict| grid.is_free_with(p, space * 0.5, false, strict),
                // `MovementPath::Direct(0, 1)` (0x00A626F0; PUSH 1, PUSH 0 at 0x007A5788 and 0x007A58D4): the creature stamps
                // minded, the placeable counter not.
                &|p| grid.direct_flagged(here, p.extend(here.z), mover, false, true),
                // GroundHeight (0x00685430 at 0x007A595D), before the stamp is put back.
                &|p| grid.ground(p),
            )
        })?;
        Some(vec![here, goal])
    });
    match path {
        Some(path) if path.len() >= 2 => {
            // The path is the whole walk here, its start the creature's place and its goal the away goal (`SetStart`
            // 0x00A62990, `SetGoal` 0x00A629C0 in `RequestPath` 0x0073EA80).
            let (start, goal) = (path[0], path[path.len() - 1]);
            let fighting = approach::fighting(cx.f.world, object);
            let (c, w) = host.parts();
            w.running = runs(run_flag(command), fighting, start, goal, &path);
            // Away from the target: the away goal is vector 1, float 2 = float 0 - float 1 (0x007A99E5's twin, 0x007AA2B5).
            c.band = path.last().map(|g| Band::ranged(g.xy(), range, least));
            w.path = path;
            w.next = 1;
            c.moving = true;
            c.approach_timer = timer;
            host.begin_move();
        }
        Some(_) => cx.f.world.complete(object, SUCCESSFUL),
        None => cx.f.world.complete_no_path(object),
    }
}
