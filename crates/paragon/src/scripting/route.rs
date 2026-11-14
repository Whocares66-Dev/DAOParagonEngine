//! A walker's path, as the engine's RequestPath finds it on the walk grid: the mover a creature is, the search spread over
//! frames, and its answer.

use super::attack::{Body, TIMEOUT, fighting};
use super::commands::{begin_talk, use_placeable};
use super::install_data::InstallData;
use super::move_update::Band;
use super::performer::{run_flag, runs};
use super::{ScriptCache, ScriptWorld, with_functions};
use crate::vector::{ToCore, ToGlam};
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
        budget: Some(search_limit(paragon_core::ai_level(world, object))),
    }
}

/// What a walker's path search answers on a call ([`request_path`]): 4 still searching, a path as the call leaves it
/// (done, the 1; or growing, the 2, 3 and 7), the 1 of a search found before, no path (5, 8) or a shut door (6, the
/// creature's PathBlocker noted).
pub(super) use crate::movement::walkgrid::Answer as PathAnswer;
use paragon_core::approach::search_limit;

/// What a walk is for, done once its search answers ([`step_search`]): the sub-action's own end of the move update's
/// answer.
#[derive(Clone)]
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
    /// A move to an object (sub-action 4 to a placeable, 15 to anything else), with its approach's countdown while the
    /// search runs (the performer's once the walk begins, `Performer::approach_timer`).
    Object {
        timer: Option<paragon_core::approach::Approach>,
    },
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
    /// The sub-action's runs that have asked (the first is the fresh search's); the search's own state is the walker's
    /// ([`crate::world::level::Walker::search`]).
    pub(super) calls: usize,
    pub(super) then: Then,
}

/// One update of a walk's search: the move update 0x007A9130 calls RequestPath 0x0073EA80 once (DAOLib
/// dev/PATHFINDING.md, "The move update's calls of RequestPath"), which runs one slice of the search kept on the walker. While
/// it answers 4 the walker stands, its standing not counted, and asks again on the next update with the search's ends.
/// Then: a path is walked as the call leaves it (the answers 1, 2, 3 and 7 walk, 0x007A935F), and while it is not done
/// the later updates' calls make it longer ([`grow_path`]); a 6 stops the walker and fails the command with -9 and
/// the creature's PathBlocker (0x007A92F8), the scripts' to answer (AI_DeterminePathBlockedAction's use of the door
/// and the command put back, DAOLib dev/PLACEABLES.md (b)); a 5 or 8 fails it with -4. The search reads the live grid at
/// each call, so a door opened by its USE before the call that would have barred it is open (#259, #263).
#[allow(clippy::too_many_arguments)]
pub(super) fn step_search(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    mut grid: Option<&mut crate::movement::walk::Grid>,
    object: u32,
    body: &mut Body<'_>,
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
        && let Some(to) = command.location.map(|l| l.position.glam())
        && to.truncate().distance(asked.truncate()) > 0.01
    {
        *asked = to;
        search.goal = to;
        search.calls = 0;
    }
    // ApproachMelee's and ApproachRanged's later runs give -10 for a countdown run out before the move update
    // (ApproachTimedOut 0x007A2210, its float 5 test at 0x007A2226); the first run does not test it.
    if let Then::Object { timer: Some(timer) } = &mut search.then
        && search.calls > 0
        && timer.timed_out()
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
        && let Some(g) = grid.as_deref()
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
        body.walker.stop_movement(request_stop);
        body.performer.blocked.searched();
        if !matches!(search.then, Then::Repath) {
            body.performer.stall.restart();
        }
    }
    let here = body.at.translation;
    let answer = match grid.as_deref_mut() {
        Some(g) => request_path(
            &mut world.0,
            install,
            g,
            &mut body.walker.search,
            object,
            body.walker.next,
            body.walker.model_lod,
            here.truncate(),
            search.goal.truncate(),
        ),
        None => PathAnswer::NoPath,
    };
    if answer == PathAnswer::Searching {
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
    // The path the walker has on the answer is the one the search's calls made so far, a partial one while legs remain
    // (RequestPath 0x0073EA80 answers 3 with the path object as the call left it, which the move update walks,
    // 0x007A935F); the later calls make it longer, one a update ([`grow_path`]).
    let points = match answer {
        PathAnswer::Path { points, done } => {
            if !done {
                body.performer.growing = Some(Growing {
                    command: search.command,
                    goal: search.goal,
                    then: search.then.clone(),
                });
            }
            points
        }
        // The 4 is above. A 1 at the head is not met here: a fresh search's first call cleared the walker's search (its
        // stop, `MovementPath::Clear`).
        PathAnswer::Searching | PathAnswer::Found => return,
        PathAnswer::Barred(_) | PathAnswer::NoPath => {
            failed(
                world,
                install,
                grid.as_deref(),
                object,
                body,
                search.command,
                &search.then,
            );
            return;
        }
    };
    let performer = &mut *body.performer;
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
                    // #277: run or walk decided again on the new path: the settling search block cleared the path
                    // (`StopMovement` 0x006A9430, `MovementPath::Reset` 0x00A62890: the follower's index 0) and a held waypoint is
                    // cancelled as the path comes (`MovementPath::Cancel` 0x00A62960 sets the index 0), so `NextWaypoint()`
                    // (0x00A625E0) is 0 and the move update's SetMoving runs (0x007A9370, 0x007A935F).
                    // `IsLongPath`'s start and goal are the walk's own (`SetStart` 0x00A62990, `SetGoal` 0x00A629C0 in `RequestPath`
                    // 0x0073EA80): the search's goal, not the path's last waypoint.
                    walker.running = runs(
                        flag,
                        fighting,
                        points[0].core(),
                        search.goal.core(),
                        &points.iter().map(|p| p.core()).collect::<Vec<_>>(),
                    );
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
            walker.running = runs(
                flag,
                fighting,
                points[0].core(),
                search.goal.core(),
                &points.iter().map(|p| p.core()).collect::<Vec<_>>(),
            );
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
            walker.running = runs(
                flag,
                fighting,
                points[0].core(),
                search.goal.core(),
                &points.iter().map(|p| p.core()).collect::<Vec<_>>(),
            );
            walker.path = points;
            walker.next = 1;
            performer.moving = true;
            // ApproachMelee sets float 2 to 0 (0x007AA7B0): the band is the spot's alone.
            performer.band = Some(Band::ranged(spot, 0.0, 0.0));
            // The spot is a 3D point for slot 33 (0x0074D0A0): its floor the grid cell's height, as `MeleeRingSpot` gives a free spot
            // (`CCArea::GetGridHeightAt` 0x0073DE20, 0x0074F240).
            performer.using = Some((
                target,
                spot.extend(grid.as_deref().map_or(0.0, |g| g.0.grid_height_at(spot))),
            ));
            performer.begin_move(walker, body.player, body.transitions);
        }
        Then::Talk { target, file } => {
            // #277: decided on the path to the goal; the band, not a cut path, stops the walk (the engine's goal,
            // MovementPath +0x30, is the chooser's).
            walker.running = runs(
                flag,
                fighting,
                points[0].core(),
                search.goal.core(),
                &points.iter().map(|p| p.core()).collect::<Vec<_>>(),
            );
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
        Then::Object { timer } => {
            // #277: decided on the path to the goal; the band stops the walk.
            walker.running = runs(
                flag,
                fighting,
                points[0].core(),
                search.goal.core(),
                &points.iter().map(|p| p.core()).collect::<Vec<_>>(),
            );
            if points.len() < 2 {
                world.0.complete(object, SUCCESSFUL);
                return;
            }
            walker.path = points;
            walker.next = 1;
            performer.moving = true;
            // Sub-action 4 (a placeable) sets float 2 to 0, 15 to float 0 - float 1.
            performer.band = Some(Band::ranged(search.goal.truncate(), search.range.0, search.range.1));
            performer.approach_timer = timer;
            performer.begin_move(walker, body.player, body.transitions);
        }
        Then::Interact => {
            walker.running = runs(
                flag,
                fighting,
                points[0].core(),
                search.goal.core(),
                &points.iter().map(|p| p.core()).collect::<Vec<_>>(),
            );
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
                walker.running = runs(
                    flag,
                    fighting,
                    points[0].core(),
                    search.goal.core(),
                    &points.iter().map(|p| p.core()).collect::<Vec<_>>(),
                );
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
            // #277: a search afresh (state 2's forced flag 3, whose block resets the path as a retarget's does) decides again,
            // as a retarget does (0x007A935F).
            walker.running = runs(
                flag,
                fighting,
                points[0].core(),
                search.goal.core(),
                &points.iter().map(|p| p.core()).collect::<Vec<_>>(),
            );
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

/// A walk's search still making its path: the move update calls RequestPath on each update while its answer is not the 1
/// (flag 4, 0x007A9130), the driver running a leg or a smoothing pass each call (0x00A4E1B0), the search the walker's
/// ([`grow_path`]).
pub(super) struct Growing {
    command: u64,
    /// The search's goal, for a call that finds no search under way (not met while one grows: its ends are kept).
    goal: Vec3,
    /// What the walk is for: a 6 or a 5 on a later call ends it as on the first ([`failed`]).
    then: Then,
}

/// A walk's search that answered 6 or 5 ([`step_search`], [`grow_path`]): a 6 whose blocker is a use's own target asks the
/// spot again (below); else the command fails, with -9 and the creature's PathBlocker or -4 (`complete_no_path`), a move
/// under way stopping where it is, its pause playing (the retarget's: 0x00A62BC0, 0x006A9430).
fn failed(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    grid: Option<&crate::movement::walk::Grid>,
    object: u32,
    body: &mut Body<'_>,
    command: u64,
    then: &Then,
) {
    // ApproachMelee (0x007AA560, 0x007AA7D1): a -9 whose blocker (CCCreature::PathBlocker 0x006A7E10) is the
    // target itself, not a creature, asks the spot again with the 5th argument set (`CCPlaceable::GetUseSpot` 0x0074F240
    // then jumps past the line spot's and the near side's tests to the spot behind, 0x0074F4D3: UseRing::retry) and answers
    // 0; the new
    // goal's search (flag 3, set by 0x007A6CA0 when its chooser succeeds, 0x007A6D82) starts on the next update.
    // A known difference: asked once here; the engine asks again on every such -9, and its int 3 = 1500 is a
    // countdown in ms between re-asks of the spot (5th argument 0) on the later runs, not ported.
    let here = body.at.translation;
    if let Then::Use {
        target,
        personal_space,
        retried: false,
    } = *then
        && world.0.path_blockers.get(&object) == Some(&target)
        && let Some(g) = grid
        && let Some(spot) = world.0.get(target).and_then(|t| {
            let ground = crate::movement::ground::current();
            // The user's `GetHeight(1)` (0x006A1A30), its eye for the spot's sight test.
            let eye = world
                .0
                .get(object)
                .map_or(paragon_core::DEFAULT_HEAD, paragon_core::head_height);
            crate::world::doors::use_spot(install, &g.0, t, ground.as_ref(), here, personal_space, eye, true)
        })
    {
        body.performer.searching = Some(Searching {
            command,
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
    body.performer.using = None;
    body.performer.talking = None;
    body.performer.follow = None;
    if body.performer.moving {
        body.performer.moving = false;
        body.performer.goal = None;
        body.stand();
    }
    world.0.complete_no_path(object);
}

/// One more call of a walk's search once it has answered with a path not yet done: the move update calls RequestPath each
/// update (0x007A9130), before its walk part, and the path the walker has is the one that call left. The walker keeps going
/// along it from where it is: its next point is the end of the segment nearest it. Ends with the 1, or the walk's own end;
/// a later leg's 6 or 5 fails the walk as the first call's would ([`failed`]). True where the call answered 4 (a long
/// route's rest planned, `ReplanLongRoute` 0x00A4DDA0) or failed: the move update returns before its walk part
/// (0x007A947B, 0x007A988F).
pub(super) fn grow_path(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    grid: Option<&mut crate::movement::walk::Grid>,
    object: u32,
    body: &mut Body<'_>,
) -> bool {
    let Some(growing) = body.performer.growing.take() else {
        return false;
    };
    let live = world
        .0
        .get(object)
        .and_then(|o| o.current.as_ref())
        .is_some_and(|c| c.id == growing.command);
    // A stop since cleared the search with the path (`MovementPath::Clear`).
    if !live || !body.performer.moving || body.walker.search.is_none() {
        return false;
    }
    let Some(grid) = grid else { return false };
    let here = body.at.translation;
    let answer = request_path(
        &mut world.0,
        install,
        grid,
        &mut body.walker.search,
        object,
        body.walker.next,
        body.walker.model_lod,
        here.truncate(),
        growing.goal.truncate(),
    );
    match answer {
        PathAnswer::Path { points, done } => {
            if points.len() > 1 {
                body.walker.next = paragon_core::movement::grown_path_next(body.walker.next, points.len());
                body.walker.path = points;
            }
            if !done {
                body.performer.growing = Some(growing);
            }
            false
        }
        // The 4 sets flags 0 and 4 and returns 0 (0x007A9437-0x007A947D): the search goes on, the walker on what it has.
        PathAnswer::Searching => {
            body.performer.growing = Some(growing);
            true
        }
        PathAnswer::Found => false,
        PathAnswer::Barred(_) | PathAnswer::NoPath => {
            failed(world, install, Some(grid), object, body, growing.command, &growing.then);
            true
        }
    }
}

/// One RequestPath call (`CCObject::RequestPath` 0x0073EA80, [`crate::movement::walkgrid::WalkGrid::request`]) for a
/// creature, its search kept in `search` (the walker's, or a path slot's) between calls: the mover's own stamp lifted in
/// place before the call and put back after, whatever the answer (`LiftObstacle` 0x00A627D0 at 0x0073ED63, `PlaceObstacle`
/// 0x006A3BC0 at 0x0073EF7B), so the search reads the live grid without it. A start that was not free and was moved by
/// NearestFree puts the creature there, as SetPosition does (the script world's `placed`, applied to its drawn place in
/// the next frame by `places_to_world`); a 6 notes the creature's PathBlocker. `follower` is the walker's next waypoint
/// along the path the last call gave it (the path's +0x88), which the search's smoothing works just ahead of. `level` is
/// the creature's model level of detail as its controller keeps it ([`crate::world::level::Walker::model_lod`]), which with
/// the camera's focus ([`crate::camera::focus`]) gives the far-goal byte of each call
/// ([`paragon_core::approach::goal_far_from_camera_focus`], `MovementPath::Step` 0x00A62640).
///
/// The walk-to target's stamp is lifted and put back with the mover's (0x0073ED68-0x0073ED87, 0x0073EF80-0x0073EF98): the
/// creature whose id the path object holds at +0x94, which the move update writes from its data's object 0 before the call
/// when that is not -1 (0x007A92BB-0x007A92DA) and `MovementPath::Reset` (0x00A628CB) zeroes on a fresh search. That object 0
/// is the command's first object wherever a walk has one, and none otherwise, as the commands build their sub-actions:
/// sub-action 4 and 15 of an attack (`Commands::AttackStart` 0x00742FD0, the command's object 0), of a use
/// (`Commands::UseObjectStart` 0x00745920) and of an ability on an object (`Commands::UseAbilityStart` 0x00743F50); 15 of a
/// move to an object, a conversation or an interaction (`CCObject::AddApproachRangedSubAction` 0x007A1BD0, its target);
/// none for sub-action 14 (`CCObject::AddMoveToLocationSubAction` 0x007A1B00 sets a vector alone: a move to a place, an
/// ability on the ground, a talk to or an interaction with a placeable, whose target is no creature anyway) or 52. Only a
/// creature's stamp is lifted (`GetCreatureById` at 0x0073ED75), so the command's first object, where it is a creature, is the
/// target lifted.
#[allow(clippy::too_many_arguments)]
pub(super) fn request_path(
    world: &mut paragon_core::World,
    install: &daolib_sys::Index,
    grid: &mut crate::movement::walk::Grid,
    search: &mut Option<crate::movement::walkgrid::PathSearch>,
    object: u32,
    follower: usize,
    level: Option<i32>,
    from: Vec2,
    to: Vec2,
) -> PathAnswer {
    // The time slice's profile (PARAGON_SLICE_PROFILE) names this call's part of the creature's update, and the stamp's
    // lift and its putting back apart.
    let _search = world.slice.time_part(object, "search");
    // The creature's note of a barred path is made afresh by each search (0x00A476B0).
    world.path_blockers.remove(&object);
    let mover = mover_of(install, world, object);
    let target = world
        .get(object)
        .and_then(|o| o.current.as_ref())
        .and_then(|c| c.objects.first().copied())
        .filter(|&t| {
            t != object
                && world
                    .get(t)
                    .is_some_and(|t| t.kind == paragon_core::ObjectType::Creature)
        });
    let lift = world.slice.time_part(object, "lift");
    let lifted: Vec<(u32, crate::movement::walkgrid::CreatureStamp)> = std::iter::once(object)
        .chain(target)
        .filter_map(|id| grid.0.creature_stamp(id).copied().map(|stamp| (id, stamp)))
        .collect();
    for (id, _) in &lifted {
        grid.0.lift_creature(*id);
    }
    drop(lift);
    // The rays of RequestPath's end repairs (NearestFree, FanSearch: IsLocationSafe 0x0073DE70) count the other creatures'
    // controllers: the probe is made only for a call that repairs an end.
    let probe = grid.0.ends_need_rays(search, from, to, mover).then(|| {
        let data = InstallData::new(install, None);
        let mut functions = paragon_core::Functions::new(world);
        functions.data = Some(&data);
        functions.safe_probe(object, false)
    });
    let request = grid.0.request(
        search,
        from,
        to,
        mover,
        Some(follower),
        &|goal| {
            paragon_core::approach::goal_far_from_camera_focus(
                level.unwrap_or(-1),
                Vec3::new(goal.x, goal.y, 0.0).core(),
                crate::camera::focus(),
            )
        },
        crate::movement::ground::current().as_ref(),
        probe.as_ref(),
        &mut world.random,
    );
    let lift = world.slice.time_part(object, "lift");
    for (id, stamp) in lifted {
        grid.0.place_creature(id, stamp);
    }
    drop(lift);
    if let Some(start) = request.moved_start {
        if let Some(o) = world.get_mut(object) {
            o.position = Vec3::new(start.x, start.y, grid.0.ground(start)).core();
        }
        if !world.placed.contains(&object) {
            world.placed.push(object);
        }
    }
    if let PathAnswer::Barred(barred) = request.answer {
        // Answer 6: no path; the creature's PathBlocker names the placeable over the barred cell, the object
        // COMMAND_COMPLETE (-9) then carries: here the placeable whose patch wrote the cell (WalkGrid::stamper), where the
        // engine's `CCCreature::PathBlocker` 0x006A7E10 takes the first object of the creature's list within 5 m of the
        // cell whose footprint holds it.
        let (row, column) = grid.0.cell_of(barred);
        let blocker = grid.0.stamper(row, column).unwrap_or(paragon_core::OBJECT_INVALID);
        world.path_blockers.insert(object, blocker);
        debug!("object {object}: path from {from:?} to {to:?} barred at {barred:?}, blocker {blocker}");
    }
    request.answer
}

#[cfg(test)]
mod search_tests {
    use super::PathAnswer;
    use crate::movement::walkgrid::tests::row_of_blocks;
    use crate::movement::walkgrid::{CreatureStamp, Mover, PathSearch, WalkGrid};
    use bevy::prelude::{Vec2, Vec3};

    /// One RequestPath call over `grid` as the host makes it ([`super::request_path`]): the mover's stamp lifted in place
    /// about the search and put back, a walker that has not moved along its path.
    fn call(grid: &mut WalkGrid, search: &mut Option<PathSearch>, object: u32, from: Vec2, to: Vec2) -> PathAnswer {
        followed(grid, search, object, 0, from, to)
    }

    /// [`call`] with the walker's next waypoint `next` along the path the last call gave it.
    fn followed(
        grid: &mut WalkGrid,
        search: &mut Option<PathSearch>,
        object: u32,
        next: usize,
        from: Vec2,
        to: Vec2,
    ) -> PathAnswer {
        let own = grid.creature_stamp(object).copied();
        grid.lift_creature(object);
        let answer = grid
            .request(
                search,
                from,
                to,
                Mover::default(),
                Some(next),
                &|_| false,
                None,
                None,
                &mut Default::default(),
            )
            .answer;
        if let Some(stamp) = own {
            grid.place_creature(object, stamp);
        }
        answer
    }

    /// The answers a walk's search gives update by update (one RequestPath call each, the move update 0x007A9130), over
    /// the grid as it is at each call: the call its first answer other than 4 comes on, and that answer.
    fn calls(grid: impl Fn(usize) -> WalkGrid, from: (i32, i32), to: (i32, i32)) -> (usize, PathAnswer) {
        let mut search = None;
        for n in 1..20 {
            let mut g = grid(n);
            let (a, b) = (g.centre(from.0, from.1).truncate(), g.centre(to.0, to.1).truncate());
            let answer = call(&mut g, &mut search, 0, a, b);
            if answer != PathAnswer::Searching {
                return (n, answer);
            }
        }
        panic!("no answer in 20 calls");
    }

    fn walled(door: Option<(i32, i32)>) -> WalkGrid {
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
            asked: Vec3::ZERO,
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

    /// A shut door on the way: the search answers 4 and walks the legs before it, and the leg that ends on it answers 6
    /// (0x00A4D1F0), no path (#263): never a path through the door.
    #[test]
    fn a_shut_door_bars_the_walk_on_its_legs_call() {
        let g = walled(Some((7, 0)));
        let (a, b) = (g.centre(2, 1).truncate(), g.centre(2, 23).truncate());
        let (mut g, mut search) = (g, None);
        let mut answers = Vec::new();
        for _ in 0..20 {
            let answer = call(&mut g, &mut search, 0, a, b);
            let end = !matches!(answer, PathAnswer::Searching | PathAnswer::Path { done: false, .. });
            answers.push(answer);
            if end {
                break;
            }
        }
        assert!(matches!(answers.last(), Some(PathAnswer::Barred(_))), "{answers:?}");
        assert_eq!(answers.first(), Some(&PathAnswer::Searching), "the setup's call first");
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
    /// then the leg's 3, 0x007A935F walks it); a straight walk on the first call, done (0x00A4BB80's 1).
    #[test]
    fn a_detour_waits_out_the_setup_and_a_straight_walk_does_not() {
        let (call, answer) = calls(|_| walled(Some((8, 20))), (2, 1), (2, 23));
        assert!(matches!(&answer, PathAnswer::Path { points, done: false } if points.len() >= 2));
        assert_eq!(call, 2);
        let (call, answer) = calls(|_| row_of_blocks(), (2, 1), (2, 23));
        assert!(matches!(&answer, PathAnswer::Path { points, done: true } if points.len() == 2));
        assert_eq!(call, 1);
    }

    /// RequestPath runs one slice of the search a call and keeps the rest for the next (the driver 0x00A4E1B0 once a call):
    /// spread over the move update's calls the search makes, call for call, the path the search run whole makes; its
    /// answers are the setup's 4, then paths that grow. Its smoothing works ahead of the walker (the path's +0x88), so the 1
    /// comes once the walker is at the path's end, the goal last; after the 1 every call answers 1 at once (0x0073EAFD).
    #[test]
    fn a_search_spread_over_calls_makes_the_whole_searchs_path_and_ends_with_its_walker() {
        let mut g = walled(Some((8, 20)));
        let (a, b) = (g.centre(2, 1).truncate(), g.centre(2, 23).truncate());
        let whole = g.find_route(a, b, Mover::default()).expect("a route");
        let last = whole.trace.last().expect("a path").0;
        let mut search = None;
        let answers: Vec<PathAnswer> = (0..last).map(|_| call(&mut g, &mut search, 0, a, b)).collect();
        for (n, points) in &whole.trace {
            assert_eq!(
                answers[n - 1],
                PathAnswer::Path {
                    points: points.clone(),
                    done: false
                },
                "call {n}"
            );
        }
        assert_eq!(answers.first(), Some(&PathAnswer::Searching), "the setup's call first");
        let first_path = answers
            .iter()
            .position(|x| x != &PathAnswer::Searching)
            .expect("a path");
        assert!(
            answers[first_path..]
                .iter()
                .all(|x| matches!(x, PathAnswer::Path { done: false, .. }))
        );
        // The walker at the path's end: the passes settle and the search answers 1.
        let mut end = whole.points.len() - 1;
        let done = (0..200).find_map(|_| match followed(&mut g, &mut search, 0, end, a, b) {
            PathAnswer::Path { points, done } => {
                end = points.len() - 1;
                done.then_some(points)
            }
            other => panic!("{other:?}"),
        });
        let done = done.expect("done once walked");
        assert_eq!(done.last().map(|p| p.truncate()), Some(b), "the goal last");
        assert_eq!(call(&mut g, &mut search, 0, a, b), PathAnswer::Found);
    }

    /// The mover's own stamp is lifted in place for its search and put back after each call (0x0073ED63, 0x0073EF7B): the
    /// search walks out of the cell it stands on, and the grid is the same after the call as before.
    /// The far-goal byte (P+0x8C, 0x007C4B80) skips the passes that wait for the walker: with it set the search ends with
    /// its legs while the walker still stands at the start, where without it the passes hold the 1 back.
    #[test]
    fn a_far_goal_ends_the_search_with_its_legs() {
        let g = walled(Some((8, 20)));
        let (a, b) = (g.centre(2, 1).truncate(), g.centre(2, 23).truncate());
        let answers = |far: bool| {
            let mut search = None;
            (0..60)
                .map(|_| {
                    g.request(
                        &mut search,
                        a,
                        b,
                        Mover::default(),
                        Some(0),
                        &|_| far,
                        None,
                        None,
                        &mut Default::default(),
                    )
                    .answer
                })
                .collect::<Vec<_>>()
        };
        let done = |x: &PathAnswer| matches!(x, PathAnswer::Path { done: true, .. });
        assert!(answers(true).iter().any(done), "far: done with the legs");
        assert!(!answers(false).iter().any(done), "near: held for the walker");
    }

    #[test]
    fn the_movers_stamp_is_lifted_for_its_search_and_put_back() {
        let mut g = walled(Some((8, 20)));
        let (a, b) = (g.centre(2, 1).truncate(), g.centre(2, 23).truncate());
        g.place_creature(
            7,
            CreatureStamp {
                position: a,
                personal_space: 0.5,
                ghost: false,
                soft: false,
            },
        );
        let before = g.clone();
        let (mut search, mut next) = (None, 0);
        loop {
            let answer = followed(&mut g, &mut search, 7, next, a, b);
            assert!(g.same_bytes(&before), "the stamp is back after the call");
            assert_eq!(g.creature_stamp(7), before.creature_stamp(7));
            match answer {
                PathAnswer::Path { done: true, points } => {
                    assert!(points.len() > 2);
                    break;
                }
                PathAnswer::Path { points, .. } => next = points.len() - 1,
                PathAnswer::Searching => {}
                other => panic!("{other:?}"),
            }
        }
    }
}
