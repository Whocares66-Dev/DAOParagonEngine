//! A walker's path, as the engine's RequestPath finds it on the walk grid: the search spread over frames, and what a
//! sub-action makes of its answer. The mover, the call and the goal's choice are paragon-core's (`paragon_core::move_update`);
//! this is the area they ask ([`Area`]) and the sub-actions' own state over the performer.

use super::attack::Body;
use super::commands::{begin_talk, use_placeable};
use super::install_data::InstallData;
use super::move_update::Band;
use super::{ScriptCache, ScriptWorld, with_functions};
use crate::vector::{ToCore, ToGlam};
use bevy::prelude::*;
use paragon_core::SUCCESSFUL;
use paragon_core::approach::{TIMEOUT, fighting};
use paragon_core::performing::{run_flag, runs};

/// The pathfinder's mover for a creature (core's `move_update::mover_of`), its personal space read from the install's tables.
pub(crate) fn mover_of(
    install: &daolib_sys::Index,
    world: &paragon_core::World,
    object: u32,
) -> paragon_core::movement::walkgrid::Mover {
    let data = InstallData::new(install, None);
    paragon_core::move_update::mover_of(Some(&data), world, object)
}

/// The area a move update searches in, as core's `PathContext` asks it: the install's tables, the physics scene of the area
/// shown ([`crate::movement::ground::current`]), the camera rig's focus ([`crate::camera::focus`]) and the safe-spot search
/// ([`safe_spot`]).
pub(crate) struct Area<'a> {
    data: InstallData<'a>,
    ground: Option<crate::movement::ground::Ground>,
}

impl<'a> Area<'a> {
    pub(crate) fn new(install: &'a daolib_sys::Index) -> Self {
        Self {
            data: InstallData::new(install, None),
            ground: crate::movement::ground::current(),
        }
    }

    /// The physics scene's answers the grid's searches ask (`crate::movement::walkgrid::SceneOf`).
    pub(crate) fn scene(&self) -> crate::movement::walkgrid::SceneOf<'_> {
        crate::movement::walkgrid::SceneOf(self.ground.as_ref())
    }

    /// Core's context over this area and `scene` (made by [`Self::scene`]).
    pub(crate) fn context<'s>(
        &'s self,
        scene: &'s crate::movement::walkgrid::SceneOf<'s>,
    ) -> paragon_core::move_update::PathContext<'s> {
        paragon_core::move_update::PathContext {
            data: Some(&self.data),
            scene: Some(scene),
            focus: crate::camera::focus(),
            safe_spot: &safe_spot,
        }
    }
}

/// The safe-spot search a plain approach's goal asks (GetSafeLocation 0x0073E370 with reachable 0, or NearestFree 0x0073E7F0
/// toward a direction): the level's ([`crate::movement::walk::safe_spot_of`]).
fn safe_spot(
    grid: &paragon_core::movement::walkgrid::WalkGrid,
    at: paragon_core::math::Vec3,
    radius: f32,
    toward: Option<paragon_core::math::Vec2>,
    probe: &paragon_core::SafeProbe,
    mover: paragon_core::movement::walkgrid::Mover,
) -> Option<paragon_core::math::Vec3> {
    crate::movement::walk::safe_spot_of(grid, at.to_array(), radius, false, toward.glam(), probe, mover)
        .map(paragon_core::math::Vec3::from_array)
}

/// What a walker's path search answers on a call ([`request_path`]): 4 still searching, a path as the call leaves it
/// (done, the 1; or growing, the 2, 3 and 7), the 1 of a search found before, no path (5, 8) or a shut door (6, the
/// creature's PathBlocker noted).
use paragon_core::movement::walkgrid::Answer as PathAnswer;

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
    /// A walk to a placeable's use spot (ApproachMelee 0x007AA560, sub-action 4): a use's, then sub-action 21's use (`uses`,
    /// CommandUseObject), or a move to the placeable's, which ends with the walk (`MoveToObjectStart` 0x00746F00 adds sub-action 4
    /// alone). `retried` once the spot was asked again for a barred path whose blocker is the target; `timer` the approach's
    /// countdown while the search runs, armed where the command's float 5 is above 0 (0x007AA6A8).
    Use {
        target: u32,
        personal_space: f32,
        retried: bool,
        uses: bool,
        timer: Option<paragon_core::approach::Approach>,
    },
    /// A conversation's walk (sub-action 15, or 14 to a placeable), then sub-action 12's EVENT_TYPE_DIALOGUE; the band
    /// ([`Searching::range`]) ends a walk to a creature within its reach.
    Talk { target: u32, file: String },
    /// A move to an object that is no placeable (sub-action 15; a placeable's is [`Then::Use`]), with its approach's countdown
    /// while the search runs (the performer's once the walk begins, `Performer::approach_timer`).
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

impl Then {
    /// The approach's countdown its search carries (ApproachMelee's or ApproachRanged's, +0xCEC), where it has one.
    pub(super) fn timer_mut(&mut self) -> Option<&mut paragon_core::approach::Approach> {
        match self {
            Then::Object { timer } | Then::Use { timer, .. } => timer.as_mut(),
            _ => None,
        }
    }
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
    if search.calls > 0 && search.then.timer_mut().is_some_and(|timer| timer.timed_out()) {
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
        let area = Area::new(install);
        let scene = area.scene();
        let ctx = area.context(&scene);
        let mover = paragon_core::move_update::mover_of(ctx.data, &world.0, object);
        search.goal = paragon_core::move_update::plain_goal(
            &ctx,
            &g.0,
            &probe,
            mover,
            search.goal.core(),
            body.at.translation.truncate().core(),
            search.range,
        )
        .glam();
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
        Some(g) => request_path(install, world, g, body, object, search.goal),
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
                    walker.running = runs(flag, fighting, points[0], search.goal.core(), &points);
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
            walker.running = runs(flag, fighting, points[0], search.goal.core(), &points);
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
        Then::Use {
            target, uses, timer, ..
        } => {
            let spot = search.goal.truncate();
            if points.len() < 2 {
                // Already on the spot: sub-action 4 is done, and a use's sub-action 21 follows.
                if uses {
                    use_placeable(world, install, cache, talks, target, object);
                }
                world.0.complete(object, SUCCESSFUL);
                return;
            }
            walker.running = runs(flag, fighting, points[0], search.goal.core(), &points);
            walker.path = points;
            walker.next = 1;
            performer.moving = true;
            // ApproachMelee sets float 2 to 0 (0x007AA7B0): the band is the spot's alone.
            performer.band = Some(Band::ranged(spot, 0.0, 0.0));
            // The spot is a 3D point for slot 33 (0x0074D0A0): its floor the grid cell's height, as `MeleeRingSpot` gives a free spot
            // (`CCArea::GetGridHeightAt` 0x0073DE20, 0x0074F240).
            performer.using = Some(super::performer::Using {
                target,
                spot: spot.extend(grid.as_deref().map_or(0.0, |g| g.0.grid_height_at(spot.core()))),
                uses,
            });
            performer.approach_timer = timer;
            performer.begin_move(walker, body.player, body.transitions);
        }
        Then::Talk { target, file } => {
            // #277: decided on the path to the goal; the band, not a cut path, stops the walk (the engine's goal,
            // MovementPath +0x30, is the chooser's).
            walker.running = runs(flag, fighting, points[0], search.goal.core(), &points);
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
            walker.running = runs(flag, fighting, points[0], search.goal.core(), &points);
            if points.len() < 2 {
                world.0.complete(object, SUCCESSFUL);
                return;
            }
            walker.path = points;
            walker.next = 1;
            performer.moving = true;
            // Sub-action 15 sets float 2 to float 0 - float 1 (0x007AA2B5).
            performer.band = Some(Band::ranged(search.goal.truncate(), search.range.0, search.range.1));
            performer.approach_timer = timer;
            performer.begin_move(walker, body.player, body.transitions);
        }
        Then::Interact => {
            walker.running = runs(flag, fighting, points[0], search.goal.core(), &points);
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
                walker.running = runs(flag, fighting, points[0], search.goal.core(), &points);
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
            walker.running = runs(flag, fighting, points[0], search.goal.core(), &points);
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
        uses,
        timer,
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
                uses,
                timer,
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
    let answer = request_path(install, world, grid, body, object, growing.goal);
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

/// One RequestPath call (core's `move_update::request_path`, `CCObject::RequestPath` 0x0073EA80) for the creature whose body
/// this is, from where it stands to `goal`, its search the walker's.
fn request_path(
    install: &daolib_sys::Index,
    world: &mut ScriptWorld,
    grid: &mut crate::movement::walk::Grid,
    body: &mut Body<'_>,
    object: u32,
    goal: Vec3,
) -> PathAnswer {
    let area = Area::new(install);
    let scene = area.scene();
    let call = paragon_core::move_update::PathCall {
        object,
        follower: body.walker.next,
        level: body.walker.model_lod,
        from: body.at.translation.truncate().core(),
        to: goal.truncate().core(),
    };
    let answer = paragon_core::move_update::request_path(
        &mut world.0,
        &area.context(&scene),
        &mut grid.0,
        &mut body.walker.search,
        call,
    );
    if let PathAnswer::Barred(barred) = &answer {
        let blocker = world.0.path_blockers.get(&object).copied();
        debug!("object {object}: path to {goal:?} barred at {barred:?}, blocker {blocker:?}");
    }
    answer
}

#[cfg(test)]
mod search_tests {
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
            uses: true,
            timer: None,
        };
        assert!(fresh_stop(&moving(false)));
        assert!(fresh_stop(&use_(false)));
        assert!(!fresh_stop(&Then::Repath));
        assert!(!fresh_stop(&use_(true)));
        assert!(!fresh_stop(&moving(true)));
        assert!(!fresh_stop(&Then::Regoal));
    }

    /// ApproachMelee (0x007AA560) arms the countdown from float 5 (0x007AA6A8) for a placeable's walk as ApproachRanged does
    /// for a creature's: a move to a placeable (`MoveToObjectStart` 0x00746F00's sub-action 4) times out by it (-10,
    /// `ApproachTimedOut` 0x007A2210), so the use spot's walk carries it.
    #[test]
    fn a_walk_to_a_use_spot_carries_its_approach_countdown() {
        use super::Then;
        use paragon_core::approach::Approach;
        let timer = Some(Approach::new(0.0, Some(1.0)));
        let mut walk = Then::Use {
            target: 1,
            personal_space: 0.5,
            retried: false,
            uses: false,
            timer,
        };
        assert!(walk.timer_mut().is_some());
        let mut object = Then::Object { timer };
        assert!(object.timer_mut().is_some());
        assert!(Then::Interact.timer_mut().is_none());
    }
}
