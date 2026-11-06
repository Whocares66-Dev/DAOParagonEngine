//! A walker's path, as the engine's RequestPath finds it on the walk grid: the mover a creature is, the search spread over
//! frames, and its answer.

use super::attack::{Body, TIMEOUT, fighting};
use super::commands::{begin_talk, use_placeable};
use super::install_data::InstallData;
use super::move_update::Band;
use super::performer::{run_flag, runs};
use super::{ScriptCache, ScriptWorld, with_functions};
use bevy::prelude::*;
use paragon_core::SUCCESSFUL;

/// The pathfinder's mover for a creature: its size is the creature's personal space (apr_base's PerSpace by its
/// appearance, `paragon_core::per_space`: the exe's vslot 0x9C, DAOLib's dev/PATHFINDING.md section 2), whether it is
/// wide follows from it (`Mover::is_wide`, section 12), and its class is the ghost flag (`creature+0xC90`: which of the
/// creature stamps it minds, `crate::movement::creature_stamps`).
pub(crate) fn mover_of(
    install: &daolib_sys::Index,
    world: &paragon_core::World,
    object: u32,
) -> crate::movement::walkgrid::Mover {
    let data = InstallData::new(install, None);
    let o = world.get(object);
    crate::movement::walkgrid::Mover {
        size: paragon_core::per_space_of(Some(&data), o.map_or(0, |o| o.appearance)),
        class: u8::from(o.is_some_and(crate::movement::creature_stamps::is_ghost)),
        // RequestPath's limit (0x0073EDEA): 0.003 s, twice that over AI level 3, counted in expansions.
        budget: Some(
            crate::movement::walkgrid::EXPANSIONS_IN_3_MS
                * if paragon_core::ai_level(world, object) <= 3 {
                    1
                } else {
                    2
                },
        ),
    }
}

/// What a walker's path search answers ([`request_path`]).
pub(super) enum PathAnswer {
    /// A path, the start first (one point: already there), first walked on the search's `call`th call (the first
    /// leg's 3, or the straight walk's 1 on the first: [`crate::movement::walkgrid::Route::call`]).
    /// `trace` is the path as each later call grows it ([`crate::movement::walkgrid::Route::trace`]): `points` is the whole.
    Path {
        points: Vec<Vec3>,
        call: usize,
        trace: Vec<(usize, Vec<Vec3>)>,
    },
    /// No path (the answers 5 and 8, as `complete_no_path` ends a command with -4).
    NoPath,
    /// The answer 6, a shut door on the way (the creature's PathBlocker noted), on the search's `call`th call
    /// ([`crate::movement::walkgrid::Route::call`]).
    Barred { call: usize },
}

impl PathAnswer {
    /// The call of the search on which this answer comes: before it the walker's search answers 4, still searching
    /// (the setup's calls, 0x00A4D8E0, and the legs before a door's), and the move update neither walks nor counts the
    /// standing (0x007A9240 returns 0).
    fn call(&self) -> usize {
        match self {
            PathAnswer::Path { call, .. } | PathAnswer::Barred { call } => *call,
            PathAnswer::NoPath => 1,
        }
    }

    /// Whether a search that has had `calls` calls gives this answer now; else it answers 4.
    pub(super) fn due(&self, calls: usize) -> bool {
        calls >= self.call()
    }

    /// The answer of a route ([`crate::movement::walkgrid::WalkGrid::find_route_on`]): none is no path, a barred one the 6.
    #[cfg(test)]
    fn of(route: Option<crate::movement::walkgrid::Route>) -> PathAnswer {
        match route {
            None => PathAnswer::NoPath,
            Some(r) if r.barred.is_some() => PathAnswer::Barred { call: r.call },
            Some(r) => PathAnswer::Path {
                points: r.points,
                call: r.call,
                trace: r.trace,
            },
        }
    }
}

/// What a walk is for, done once its search answers ([`step_search`]): the sub-action's own end of the move update's
/// answer.
pub(super) enum Then {
    /// A move to a location (`location`, its goal kept for a retarget in place) or to a creature: sub-action 14 or 15.
    /// `retarget`: a move under way given a new goal in place, its walker going on to the waypoint it was walking to while
    /// the new search answers 4 ([`fresh_stop`]), the new path swapped in when due.
    Move {
        location: bool,
        retarget: bool,
        asked: Vec3,
    },
    /// A use's walk to its spot (ApproachMelee 0x007AA560), then sub-action 21's use; `retried` once the spot was asked
    /// again for a barred path whose blocker is the target.
    Use {
        target: u32,
        personal_space: f32,
        retried: bool,
    },
    /// A conversation's walk (sub-action 15, or 14 to a placeable), then sub-action 12's EVENT_TYPE_DIALOGUE; the band
    /// ([`Searching::range`]) ends a walk to a creature within its reach.
    Talk { target: u32, file: String },
    /// A move to an object (sub-action 4 to a placeable, 15 to anything else), with its approach's `deadline`.
    Object { deadline: Option<f32> },
    /// An interaction's reposition (sub-action 14 to the spot, 15 to the partner, each with range 0.1): the command goes on
    /// to the turn and the animation once the walk is done (`super::interact`), not ending with it.
    Interact,
    /// A walk under way searched afresh to its goal for a creature in its way (state 2, the move update 0x007A9190): the
    /// same sub-action walks on along the new path, its standing count kept.
    Repath,
    /// A walk to a creature given a new goal in place (ApproachRanged's re-goal, 0x007AA2F0: SetApproachGoal, flag 3): as a
    /// retargeted move, its band's goal the new one, its float 2 kept.
    Regoal,
}

/// A walk's path search under way ([`super::performer::Performer::searching`]).
pub(super) struct Searching {
    /// The command whose sub-action asked: a search outlives no command.
    pub(super) command: u64,
    /// The search's goal (its ends are kept while it answers 4: RequestPath 0x0073EA80 takes the controller's own
    /// start and goal while 0x0073D6E0 says a search is under way).
    pub(super) goal: Vec3,
    /// Floats 0 and 1 of the move (the most and the least), as given: the walk's goal and band come of them
    /// ([`super::move_update`]); (0, 0) for a move to a place.
    pub(super) range: (f32, f32),
    /// The calls it has had.
    pub(super) calls: usize,
    pub(super) then: Then,
}

/// One update of a walk's search: the move update 0x007A9130 calls RequestPath 0x0073EA80 once (DAOLib
/// dev/PATHFINDING.md, "The move update's calls of RequestPath"). While the answer is not due ([`PathAnswer::call`]) it
/// answers 4: the walker stands, its standing not counted, and asks again on the next update from the same start. Once
/// due: a path is walked (the answers 1 and 3 walk, 0x007A935F); a 6 stops the walker and fails the command with -9 and
/// the creature's PathBlocker (0x007A92F8), the scripts' to answer (AI_DeterminePathBlockedAction's use of the door
/// and the command put back, DAOLib dev/PLACEABLES.md (b)); a 5 or 8 fails it with -4. The search reads the live grid at
/// each call, so a door opened by its USE before the call that would have barred it is open (#259, #263).
#[allow(clippy::too_many_arguments)]
pub(super) fn step_search(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    grid: Option<&crate::movement::walk::Grid>,
    object: u32,
    body: &mut Body<'_>,
    now: f32,
) {
    let Some(mut search) = body.performer.searching.take() else {
        return;
    };
    let Some(command) = world.0.get(object).and_then(|o| o.current.as_ref()) else {
        return;
    };
    if command.id != search.command {
        return;
    }
    // #277: the sub-action's flag 1 and the combat state, for the run decided on the path found (`runs`).
    let (flag, fighting) = (run_flag(command), fighting(&world.0, object));
    // A move to a location retargeted while its search runs (the follow's, flag 3) starts a new search (0x007A9240:
    // MovementController::Free 0x00A625B0, then RequestPath afresh).
    // The place is compared with the one the search was asked for, not its goal: the first run makes that goal safe, and
    // a goal that differs from the command's place by the safe point is no retarget.
    if let Then::Move {
        location: true, asked, ..
    } = &mut search.then
        && let Some(to) = command.location.map(|l| Vec3::from_array(l.position))
        && to.truncate().distance(asked.truncate()) > 0.01
    {
        *asked = to;
        search.goal = to;
        search.calls = 0;
    }
    // ApproachMelee's and ApproachRanged's later runs give -10 for a timeout run out before the move update
    // (0x007A2210); the first run does not test it.
    if let Then::Object {
        deadline: Some(deadline),
        ..
    } = search.then
        && search.calls > 0
        && now >= deadline
    {
        world.0.complete(object, TIMEOUT);
        return;
    }
    search.calls += 1;
    // A new search replaces the walk's path, and the growth of the last.
    body.performer.growing = None;
    // The first run of MoveToLocation (0x007A99B0 at 0x007A9B96), ApproachRanged (0x007AA200 at 0x007AA4AB) and ApproachMelee
    // (0x007AA560 at 0x007AA786) switches off the modes whose AutoCancel has bit 0, after their `SetWeaponState`; a retarget's
    // search is the same run going on.
    if search.calls == 1
        && matches!(
            search.then,
            Then::Move { retarget: false, .. }
                | Then::Object { .. }
                | Then::Use { .. }
                | Then::Talk { .. }
                | Then::Interact
        )
    {
        with_functions(world, install, cache, talks, |f| f.cancel_auto_modals(object));
    }
    // The first run of sub-action 14 or 15 chooses the walk's goal, vector 1 (SetApproachGoal 0x007A6CA0, PlainApproachGoal
    // 0x007A31C0): the place made safe. A use's spot (4) is the place itself; a follow's retarget writes vectors 0 and 1
    // itself and skips it (DAOLib dev/PARTY.md).
    if search.calls == 1
        && matches!(
            search.then,
            Then::Move { retarget: false, .. }
                | Then::Object { .. }
                | Then::Talk { .. }
                | Then::Interact
                | Then::Regoal
        )
        && let Some(g) = grid
    {
        let probe = with_functions(world, install, cache, talks, |f| f.safe_probe(object, false));
        search.goal = super::move_update::plain_goal(
            &g.0,
            &probe,
            mover_of(install, &world.0, object),
            search.goal,
            body.at.translation.truncate(),
            search.range.0,
            search.range.1,
        );
        // A re-goal moves vector 1 at once and keeps float 2 (0x007AA2F0).
        if let Then::Regoal = search.then
            && let Some(band) = body.performer.band.as_mut()
        {
            band.goal = search.goal.truncate();
        }
    }
    // A fresh search (flag 3, or state 2) is the move update's search block (0x007A9240): every walk's first run sets flag 3
    // (SetApproachGoal 0x007A6CA0 at 0x007A6D82, called by the first runs of sub-actions 4, 14 and 15; a follow writes it
    // itself), and so does every re-goal. The block keeps a begun walk's waypoint (`HoldAtWaypoint` 0x00A62BC0), stops the
    // walker ([`fresh_stop`]), settles the blocked state for 200 ms (0x007A92A1-0x007A92A7) and, unless the state is 2,
    // restarts the standing count (`int 1 = 0`, 0x007A924C).
    let mut held = None;
    if search.calls == 1 {
        let request_stop = fresh_stop(&search.then);
        if !request_stop {
            held = body.walker.path.get(body.walker.next).copied();
        }
        body.walker.stop(request_stop);
        body.performer.blocked.searched();
        if !matches!(search.then, Then::Repath) {
            body.performer.stall.restart();
        }
    }
    let here = body.at.translation;
    let answer = grid.map_or(PathAnswer::NoPath, |g| {
        request_path(
            &mut world.0,
            install,
            g,
            object,
            here.truncate(),
            search.goal.truncate(),
        )
    });
    if !answer.due(search.calls) {
        // The answer 4 returns 0 with the movement state as it was (0x007A9130 at the answer's branch; DAOLib
        // dev/PATHFINDING.md): nothing stops the walker. A new walk's creature stands because its walk was dropped when the
        // command began (DropWalk) and the fresh search's first call stopped it ([`fresh_stop`]), not because each call
        // stops it. A begun walk's fresh call makes the waypoint it held its whole path (`FinishDirectPath` 0x00A62C30,
        // 0x007A9450: the point twice, the next 1): it goes on to that waypoint and no farther, running as it ran, until
        // the new path is walked (`MovementPath::Cancel` 0x00A62960 drops the two only once the search's legs are under
        // way, which is the call its path comes on). A walker with no waypoint left holds nothing and stands.
        if let Some(held) = held {
            body.walker.path = vec![held, held];
            body.walker.next = 1;
        }
        body.performer.searching = Some(search);
        return;
    }
    // A move under way that fails stops where it is, its pause playing (the retarget's: 0x00A62BC0, 0x006A9430).
    let fail = |world: &mut ScriptWorld, body: &mut Body<'_>| {
        body.performer.using = None;
        body.performer.talking = None;
        body.performer.follow = None;
        if body.performer.moving {
            body.performer.moving = false;
            body.performer.goal = None;
            body.stand();
        }
        world.0.complete_no_path(object);
    };
    // The path the walker has on the answer is the one the search's calls made so far, a partial one while legs remain
    // (RequestPath 0x0073EA80 answers 3 with the path object as the call left it, which the move update walks,
    // 0x007A935F); the later calls' growth is taken each update ([`grow_path`]).
    let mut growth = None;
    let points = match answer {
        PathAnswer::Path { points, trace, .. } => {
            let at = trace.iter().rposition(|(call, _)| *call <= search.calls);
            match at {
                Some(i) if i + 1 < trace.len() => {
                    let shown = trace[i].1.clone();
                    growth = Some(Growing {
                        command: search.command,
                        calls: search.calls,
                        shown: i,
                        trace,
                    });
                    shown
                }
                _ => points,
            }
        }
        PathAnswer::Barred { .. } => {
            // ApproachMelee (0x007AA560, 0x007AA7D1): a -9 whose blocker (CCCreature::PathBlocker 0x006A7E10) is the
            // target itself, not a creature, asks the spot again with the 5th argument set (it skips the first
            // candidate's test; the far side's spot taken here, UseRing::retry, is inferred) and answers 0; the new
            // goal's search (flag 3, set by 0x007A6CA0 when its chooser succeeds, 0x007A6D82) starts on the next update.
            // A known difference: asked once here; the engine asks again on every such -9, and its int 3 = 1500 is a
            // countdown in ms between re-asks of the spot (5th argument 0) on the later runs, not ported.
            if let Then::Use {
                target,
                personal_space,
                retried: false,
            } = search.then
                && world.0.path_blockers.get(&object) == Some(&target)
                && let Some(g) = grid
                && let Some(spot) = world.0.get(target).and_then(|t| {
                    let ground = crate::movement::ground::current();
                    crate::world::doors::use_spot(install, &g.0, t, ground.as_ref(), here, personal_space, true)
                })
            {
                body.performer.searching = Some(Searching {
                    command: search.command,
                    goal: spot.extend(0.0),
                    range: (0.0, 0.0),
                    calls: 0,
                    then: Then::Use {
                        target,
                        personal_space,
                        retried: true,
                    },
                });
                return;
            }
            fail(world, body);
            return;
        }
        PathAnswer::NoPath => {
            fail(world, body);
            return;
        }
    };
    let performer = &mut *body.performer;
    performer.growing = growth;
    let walker = &mut *body.walker;
    match search.then {
        Then::Move {
            location,
            retarget,
            asked,
        } => {
            if retarget {
                // The new path in place of the old, the walk going on (the clip as it plays); none to walk, the move
                // ends as it arrives (its stop as a move's arrival plays it).
                performer.moving = true;
                performer.goal = location.then_some(search.goal);
                if points.len() < 2 {
                    walker.path.clear();
                    walker.next = 0;
                } else {
                    // #277: run or walk decided again on the new path (INFERRED: the flag-3 stop 0x006A9430 leaves the
                    // controller not moving, so the move update's SetMoving runs again, 0x007A9370).
                    walker.running = runs(flag, fighting, &points);
                    walker.path = points;
                    walker.next = 1;
                    // A new path starts the standing count again (0x007A9130).
                    performer.stall.restart();
                }
                return;
            }
            if points.len() < 2 {
                // Already there.
                world.0.complete(object, SUCCESSFUL);
                return;
            }
            walker.running = runs(flag, fighting, &points);
            walker.path = points;
            walker.next = 1;
            performer.moving = true;
            performer.band = Some(Band::ranged(search.goal.truncate(), search.range.0, search.range.1));
            // #34: kept for a retarget in place, as asked: the command's place is what a retarget is compared with.
            performer.goal = location.then_some(asked);
            // A new path starts the standing count again (0x007A9130).
            performer.stall.restart();
            performer.begin_move(walker, body.player, body.transitions);
        }
        Then::Use { target, .. } => {
            let spot = search.goal.truncate();
            if points.len() < 2 {
                // Already on the spot.
                use_placeable(world, install, cache, talks, target, object);
                world.0.complete(object, SUCCESSFUL);
                return;
            }
            walker.running = runs(flag, fighting, &points);
            walker.path = points;
            walker.next = 1;
            performer.moving = true;
            // ApproachMelee sets float 2 to 0 (0x007AA7B0): the band is the spot's alone.
            performer.band = Some(Band::ranged(spot, 0.0, 0.0));
            performer.using = Some((target, spot));
            performer.begin_move(walker, body.player, body.transitions);
        }
        Then::Talk { target, file } => {
            // #277: decided on the path to the goal; the band, not a cut path, stops the walk (the engine's goal,
            // MovementPath +0x30, is the chooser's).
            walker.running = runs(flag, fighting, &points);
            if points.len() < 2 {
                begin_talk(&mut world.0, performer, target, object, file);
                return;
            }
            walker.path = points;
            walker.next = 1;
            performer.moving = true;
            performer.band = Some(Band::ranged(search.goal.truncate(), search.range.0, search.range.1));
            performer.talking = Some((target, file));
            performer.begin_move(walker, body.player, body.transitions);
        }
        Then::Object { deadline } => {
            // #277: decided on the path to the goal; the band stops the walk.
            walker.running = runs(flag, fighting, &points);
            if points.len() < 2 {
                world.0.complete(object, SUCCESSFUL);
                return;
            }
            walker.path = points;
            walker.next = 1;
            performer.moving = true;
            // Sub-action 4 (a placeable) sets float 2 to 0, 15 to float 0 - float 1.
            performer.band = Some(Band::ranged(search.goal.truncate(), search.range.0, search.range.1));
            performer.deadline = deadline;
            performer.begin_move(walker, body.player, body.transitions);
        }
        Then::Interact => {
            walker.running = runs(flag, fighting, &points);
            // Debug: the path's end against the spot (#376, the 0.25 m question).
            debug!(
                "interaction path: object {object} from {:?}, goal {:?}, path end {:?}, {} points",
                here,
                search.goal,
                points.last(),
                points.len()
            );
            // Already there: no walk, and `interact` goes on to the turn.
            if points.len() >= 2 {
                walker.path = points;
                walker.next = 1;
                performer.moving = true;
                performer.band = Some(Band::ranged(search.goal.truncate(), search.range.0, search.range.1));
                performer.begin_move(walker, body.player, body.transitions);
            }
        }
        Then::Regoal => {
            // The new path in place of the old, the walk going on, as a retarget's (above); none to walk, the band or the
            // standing count ends it.
            performer.moving = true;
            if points.len() < 2 {
                walker.path.clear();
                walker.next = 0;
            } else {
                walker.running = runs(flag, fighting, &points);
                walker.path = points;
                walker.next = 1;
                performer.stall.restart();
            }
        }
        Then::Repath => {
            if points.len() < 2 {
                // Already there: the walk ends as it arrives.
                walker.path.clear();
                walker.next = 0;
                return;
            }
            // #277: a search afresh (state 2's forced flag 3) decides again, as a retarget does (INFERRED, as there).
            walker.running = runs(flag, fighting, &points);
            walker.path = points;
            walker.next = 1;
            performer.begin_move(walker, body.player, body.transitions);
        }
    }
}

/// The stop a fresh search's first call makes before RequestPath, as the move update's flag-3 block does (0x007A9130 at
/// 0x007A9240: `HoldAtWaypoint` when flag 0 is set, `MovementPath::Free` and `Reset`, then `CCCreature::StopMovement(!flag 0)`
/// 0x006A9430, which clears the path and asks `MovementController::RequestStop` 0x00A63AC0 only when its argument is set):
/// whether the controller's stop is asked. Only for a sub-action not yet begun (flag 0 clear: a new move, use, talk or
/// interaction). One under way (a retarget in place, a follow's or a click's; a re-goal of a moved target; a re-path for a
/// creature in the way, state 2; a use's spot asked again after its -9) keeps its movement state and its held waypoint.
fn fresh_stop(then: &Then) -> bool {
    !matches!(
        then,
        Then::Move { retarget: true, .. } | Then::Regoal | Then::Repath | Then::Use { retried: true, .. }
    )
}

/// A walk's path still growing: the driver's later calls (one leg or pass each, 0x00A4E1B0) make the path the walker
/// follows longer ([`grow_path`]).
pub(super) struct Growing {
    command: u64,
    /// The search's calls so far.
    calls: usize,
    /// The index of the trace entry the walker has.
    shown: usize,
    trace: Vec<(usize, Vec<Vec3>)>,
}

/// One more call of a walk's search once it has answered with a partial path: the move update calls RequestPath each update
/// (0x007A9130), the driver runs a leg or a smoothing pass, and the path the walker has is the one that call left. The
/// walker keeps going along it from where it is: its next point is the end of the segment nearest it. Ends with the
/// last call that changed the path, or the walk's own end.
pub(super) fn grow_path(world: &ScriptWorld, object: u32, body: &mut Body<'_>) {
    let Some(mut growing) = body.performer.growing.take() else {
        return;
    };
    let live = world
        .0
        .get(object)
        .and_then(|o| o.current.as_ref())
        .is_some_and(|c| c.id == growing.command);
    if !live || !body.performer.moving || body.walker.path.len() < 2 {
        return;
    }
    growing.calls += 1;
    let Some(i) = growing.trace.iter().rposition(|(call, _)| *call <= growing.calls) else {
        return;
    };
    if i != growing.shown {
        growing.shown = i;
        let path = growing.trace[i].1.clone();
        body.walker.next = next_along(&path, body.at.translation);
        body.walker.path = path;
    }
    if growing.shown + 1 < growing.trace.len() {
        body.performer.growing = Some(growing);
    }
}

/// The index of the point a walker at `at` heads for along `path`: the end of the segment nearest it (at least 1).
fn next_along(path: &[Vec3], at: Vec3) -> usize {
    let distance = |a: Vec3, b: Vec3| {
        let ab = (b - a).truncate();
        let t = if ab.length_squared() > 0.0 {
            ((at - a).truncate().dot(ab) / ab.length_squared()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (a.truncate() + ab * t).distance_squared(at.truncate())
    };
    path.windows(2)
        .enumerate()
        .min_by(|(_, x), (_, y)| distance(x[0], x[1]).total_cmp(&distance(y[0], y[1])))
        .map_or(1, |(i, _)| i + 1)
}

/// A path for a creature, RequestPath's ends included (`WalkGrid::find_route_on`, 0x0073EA80): a start that was not
/// free and was moved by NearestFree puts the creature there, as SetPosition does (the script world's `placed`,
/// applied to its drawn place in the next frame by `places_to_world`); with the call its answer comes on, for a caller
/// that asks again each update while the search answers 4.
pub(super) fn request_path(
    world: &mut paragon_core::World,
    install: &daolib_sys::Index,
    grid: &crate::movement::walk::Grid,
    object: u32,
    from: Vec2,
    to: Vec2,
) -> PathAnswer {
    // The time slice's profile (PARAGON_SLICE_PROFILE) names this call's part of the creature's update; the copy of the grid
    // made to lift the stamp is named apart, the engine lifting it in place.
    let _search = world.slice.time_part(object, "search");
    // The creature's note of a barred path is made afresh by each search (0x00A476B0).
    world.path_blockers.remove(&object);
    // RequestPath lifts the mover's own stamp before it searches and puts it back after, whatever the answer (0x0073ED63,
    // 0x0073EF7B): its search reads the grid without it, and the stamp stays as the creature's life leaves it.
    let lift = world.slice.time_part(object, "lift");
    let lifted = grid.0.lifted(object);
    drop(lift);
    let mover = mover_of(install, world, object);
    let Some(route) = lifted.as_ref().unwrap_or(&grid.0).find_route_on(
        from,
        to,
        mover,
        crate::movement::ground::current().as_ref(),
        &mut world.random,
    ) else {
        return PathAnswer::NoPath;
    };
    if let Some(barred) = route.barred {
        // Answer 6: no path; the creature's PathBlocker names the placeable over the barred cell, the object
        // COMMAND_COMPLETE (-9) then carries (a stand-in cell of the stamps, see WalkGrid::stamper).
        let (row, column) = grid.0.cell_of(barred);
        let blocker = grid.0.stamper(row, column).unwrap_or(paragon_core::OBJECT_INVALID);
        world.path_blockers.insert(object, blocker);
        debug!("object {object}: path from {from:?} to {to:?} barred at {barred:?}, blocker {blocker}");
        return PathAnswer::Barred { call: route.call };
    }
    if let Some(start) = route.moved_start {
        if let Some(o) = world.get_mut(object) {
            o.position = [start.x, start.y, route.points[0].z];
        }
        if !world.placed.contains(&object) {
            world.placed.push(object);
        }
    }
    PathAnswer::Path {
        points: route.points,
        call: route.call,
        trace: route.trace,
    }
}

#[cfg(test)]
mod search_tests {
    use super::PathAnswer;
    use crate::movement::walkgrid::Mover;
    use crate::movement::walkgrid::tests::row_of_blocks;

    /// The answers a walk's search gives update by update (one RequestPath call each, the move update 0x007A9130), over
    /// the grid as it is at each call; the call they come on and what they are.
    fn calls(
        grid: impl Fn(usize) -> crate::movement::walkgrid::WalkGrid,
        from: (i32, i32),
        to: (i32, i32),
    ) -> (usize, PathAnswer) {
        for call in 1..20 {
            let g = grid(call);
            let (a, b) = (g.centre(from.0, from.1).truncate(), g.centre(to.0, to.1).truncate());
            let answer = PathAnswer::of(g.find_route(a, b, Mover::default()));
            if answer.due(call) {
                return (call, answer);
            }
        }
        panic!("no answer in 20 calls");
    }

    fn walled(door: Option<(i32, i32)>) -> crate::movement::walkgrid::WalkGrid {
        let mut g = row_of_blocks();
        for r in 0..25 {
            g.set_kind(r, 8, 8);
        }
        if let Some((open, gap)) = door {
            g.set_kind(2, 8, open as u8);
            g.set_kind(3, 8, open as u8);
            if gap > 0 {
                g.set_kind(gap, 8, 1);
            }
        }
        g
    }

    /// The move update's fresh search (0x007A9130's flag-3 block, `StopMovement(!flag 0)` 0x006A9430) asks the controller's
    /// stop only of a walk not yet begun: a walk under way (a retarget, a re-goal, a re-path, a use's retry) keeps its movement
    /// state and goes on to its held waypoint.
    #[test]
    fn only_a_new_walks_search_asks_the_controllers_stop() {
        use super::{Then, fresh_stop};
        let moving = |retarget| Then::Move {
            location: true,
            retarget,
            asked: bevy::prelude::Vec3::ZERO,
        };
        let use_ = |retried| Then::Use {
            target: 1,
            personal_space: 0.5,
            retried,
        };
        assert!(fresh_stop(&moving(false)));
        assert!(fresh_stop(&use_(false)));
        assert!(!fresh_stop(&Then::Repath));
        assert!(!fresh_stop(&use_(true)));
        assert!(!fresh_stop(&moving(true)));
        assert!(!fresh_stop(&Then::Regoal));
    }

    /// A shut door on the way: the search answers 4 until the leg that ends on it (0x00A4D1F0, call 3 or later on a
    /// one-level grid), then 6, no path (#263).
    #[test]
    fn a_shut_door_bars_the_walk_only_on_its_legs_call() {
        let (call, answer) = calls(|_| walled(Some((7, 0))), (2, 1), (2, 23));
        assert!(matches!(answer, PathAnswer::Barred { .. }));
        assert!(call >= 3, "{call}");
    }

    /// The door opened by its USE in the event pass of the update after the search's first call (DAOLib
    /// dev/PLACEABLES.md (b), frame N+1's drain before the objects' updates): the search's second call reads the open
    /// grid and walks, no 6 and no second order.
    #[test]
    fn a_door_opened_after_the_first_call_is_walked_through() {
        let (call, answer) = calls(|c| walled(Some((if c >= 2 { 1 } else { 7 }, 0))), (2, 1), (2, 23));
        assert!(matches!(&answer, PathAnswer::Path { points, .. } if points.len() >= 2));
        assert_eq!(call, 2);
    }

    /// No door: a detour's path is walked on its first leg's call, the setup's call before it answering 4 (0x00A4D8E0,
    /// then the leg's 3, 0x007A935F walks it); a straight walk on the first call (0x00A4BB80's 1).
    #[test]
    fn a_detour_waits_out_the_setup_and_a_straight_walk_does_not() {
        let (call, answer) = calls(|_| walled(Some((8, 20))), (2, 1), (2, 23));
        assert!(matches!(&answer, PathAnswer::Path { points, .. } if points.len() > 2));
        assert_eq!(call, 2);
        let (call, answer) = calls(|_| row_of_blocks(), (2, 1), (2, 23));
        assert!(matches!(&answer, PathAnswer::Path { points, .. } if points.len() == 2));
        assert_eq!(call, 1);
    }
}
