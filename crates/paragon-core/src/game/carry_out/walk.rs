//! A walking step of a command: what the sub-actions that walk keep between their runs, and their path search spread
//! over the owner's updates.
//!
//! For the game: a creature told to go somewhere (a place, up to someone, to a door's use spot) does not find its whole
//! way at once. The step that walks (sub-action 14 to a place, 15 to an object, 4 to a use spot) asks the area's path
//! search once in each of the owner's updates until it answers, then walks the path, which later calls may make longer.
//! A walk under way searches afresh when its goal moves in place (a follow's or a click's new goal, a followed target
//! that moved, a use spot asked again) or when a creature in its way made it wait.
//!
//! What this holds: [`Walk`], the move update's state of one walking step (its first run made, its path walked, its
//! band, its goal, its standing count), [`Searching`], a search under way and what kind of search it is ([`Search`]),
//! and [`Growing`], a path still being made longer.
//!
//! What happens, in order, in one update of a walk's search ([`step_search`]): a goal that moved under the search
//! starts it again; the first call of a
//! fresh search switches off the auto-cancel modes, chooses the goal (made safe), stops the walker and settles its
//! blocked state; then RequestPath runs once. A 4 leaves the walker standing on what it had, to ask again next update;
//! a path is set walking (a partial one made longer by [`grow_path`]); a 6 or a 5 is the walk's to answer
//! ([`Walked::NoPath`]).
//!
//! In the exe: `CSSubActionHandler::MoveUpdate` 0x007A9130's search block (0x007A9240-0x007A93D5) with the first runs
//! of MoveToLocation 0x007A99B0, ApproachRanged 0x007AA200 and ApproachMelee 0x007AA560, and the searches of
//! MoveToMultiLocations 0x007A9BD0 (its places' and its look-ahead's, on the path slot it makes current); the mover,
//! the call and the goal's choice are [`crate::ai::move_update`]'s.

use super::step::CommandHost;
use super::step::StepCx;
use crate::ai::in_way::Blocked;
use crate::ai::move_update;
use crate::ai::move_update::{PathCall, plain_goal};
use crate::ai::movement;
use crate::ai::pathfinding::request_path::Answer;
use crate::ai::pathfinding::request_path::PathSearch;
use crate::game::approach::{Band, fighting};
use crate::game::combat::melee_ring::Stall;
use crate::game::combat::modal;
use crate::game::commands::{CommandData, FLAG_REGOAL, MOVE_TO_LOCATION};
use crate::game::performing::{run_flag, runs};
use crate::math::Vec3;
use crate::world::{objects::scene, placement};

/// The move update's state of one walking step (the walking sub-actions' data: flag 0, vector 1 and float 2, int 1 and
/// vector 2, flags 3 and 4).
#[derive(Clone, Debug, Default)]
pub struct Walk {
    /// Flag 0: its first run made.
    pub begun: bool,
    /// A path of this walk is being walked (the move update set the controller moving on it).
    pub moving: bool,
    /// Vector 1, the goal its path was searched to: a re-search for a creature in its way goes there.
    pub goal: Option<Vec3>,
    /// The band that ends it (vector 1 and float 2, `WithinBand` 0x007A3090 at 0x007A964C).
    pub band: Option<Band>,
    /// How long it has stood (int 1 and vector 2, [`Stall`]): a walker held against a wall or a creature fails (#72).
    pub stall: Stall,
    /// A search still answering 4 (flag 3 asked, RequestPath 0x0073EA80 once an update).
    pub searching: Option<Searching>,
    /// A path still being made longer by the search's later calls (flag 4, [`grow_path`]).
    pub growing: Option<Growing>,
    /// Flag 7: what the walk must see to end in its band ([`Walk::ends_in_band`]); none for a walk without it.
    pub sight: Option<Sight>,
    /// A gait specific to this step. A ranged attack walks and a restored party walk
    /// may have been redirected independently of its original order.
    pub run: Option<bool>,
}

/// What flag 7 of a walk's data has the move update look at once the walker is in its band (0x007A9130, the flag read
/// after `WithinBand`): its object 0 (`Combat::LineOfSight` 0x0067C750, the target ignored), or, with none, its vector 0
/// (`Combat::LineOfSightToPoint` 0x0067C700, nothing ignored). `UseAbilityStart` (0x00743F50) sets it from the
/// ability's Projectile column, `AttackStart` (0x00742FD0) on a ranged weapon's approach.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sight {
    Object(u32),
    Point(Vec3),
}

impl Sight {
    /// Whether `object` sees it from where it stands, and the object whose personal space the band's cut keeps (none
    /// for a point: `CCObject::PersonalSpaces` of the walker alone).
    pub(super) fn seen<N>(
        self,
        game: &mut crate::game::Game<'_>,
        object: u32,
        host: &dyn CommandHost<N>,
    ) -> (bool, u32) {
        use crate::game::combat::attack::line_of_sight;
        match self {
            Self::Object(target) => (
                host.sees(line_of_sight::attack_sight_ray(game, object, target), target),
                target,
            ),
            Self::Point(point) => (
                line_of_sight::point_sight_ray(game.world, object, point)
                    .is_some_and(|ray| host.sees(Some(ray), line_of_sight::NO_IGNORE)),
                crate::scripting::value::OBJECT_INVALID,
            ),
        }
    }
}

/// What kind of search a walk asks, which decides what its first call does before RequestPath (the move update's flag-3
/// block, 0x007A9240, and the sub-actions' first runs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Search {
    /// The walk's first run (flag 0 clear): the auto-cancel modes switched off, the goal chosen, the controller's stop asked.
    First,
    /// A new goal given in place, the move update's own fresh search (flag 3) with nothing of a first run's: a move to
    /// a location's (the follow's write of its vectors and flag 3, a click's), and each goal of a walk through places
    /// (`MoveToMultiLocations` 0x007A9BD0 sets flag 3 for its first place, a next place not searched ahead, and a
    /// look-ahead's next place). A begun walker goes on to the waypoint it was walking to while the new search answers
    /// 4.
    Retarget,
    /// A walk to an object whose target moved (ApproachRanged's re-goal, 0x007AA2F0: `SetApproachGoal`, flag 3): the
    /// goal chosen again, the band's goal moved, its float 2 kept.
    Regoal,
    /// A blocker requested another search to the same goal (state 2, 0x007A9190). Keep the standing count.
    Repath,
    /// A use spot asked again (ApproachMelee's later run, 0x007AA9BD; or after a -9 whose blocker is the target).
    Respot,
}

impl Search {
    /// The stop a search's first call makes before RequestPath, as the move update's flag-3 block does (0x007A9130 at
    /// 0x007A9240: `HoldAtWaypoint` when flag 0 is set, `MovementPath::Free` and `Reset`, then
    /// `CCCreature::StopMovement(!flag 0)` 0x006A9430, which clears the path and asks `MovementController::RequestStop`
    /// 0x00A63AC0 only when its argument is set): whether the controller's stop is asked. Only for a walk not yet
    /// begun (a first run's, whose flag 0 its run has already set, or one whose [`Walk::begun`] is clear); one under
    /// way keeps its movement state and its held waypoint.
    pub(crate) fn asks_stop(self) -> bool {
        self == Self::First
    }
}

/// A walk's path search under way ([`Walk::searching`]).
#[derive(Clone, Debug)]
pub struct Searching {
    /// The search's goal (its ends are kept while it answers 4: RequestPath 0x0073EA80 takes the controller's own
    /// start and goal while 0x0073D6E0 says a search is under way).
    pub goal: Vec3,
    /// Floats 0 and 1 of the walk (the most and the least): the walk's goal and band come of them
    /// ([`crate::ai::move_update::plain_goal`], [`Band::ranged`]); a move to a place's own, clamped by its first run
    /// (`ClampRangeFloats` 0x007A2270), and (0, 0) for its retarget.
    pub range: (f32, f32),
    /// The walk's runs that have asked (the first is the fresh search's); the search's own state is the movement
    /// controller's (its `search`).
    pub calls: usize,
    pub kind: Search,
    /// Where the search starts: vector 4 where the move update's parameter has bit 8 (0x007A91EF: a walk through
    /// places' look-ahead, from the place it walks to), else the creature's place (none).
    pub from: Option<Vec3>,
}

impl Searching {
    /// A search of `kind` to `goal` within `range`, not yet called.
    pub fn new(kind: Search, goal: Vec3, range: (f32, f32)) -> Self {
        Self {
            goal,
            range,
            calls: 0,
            kind,
            from: None,
        }
    }
}

/// A walk's search still making its path: the move update calls RequestPath on each update while its answer is not the
/// 1 (flag 4, 0x007A9130), the driver running a leg or a smoothing pass each call (0x00A4E1B0), the search the
/// controller's ([`grow_path`]).
#[derive(Clone, Debug)]
pub struct Growing {
    /// The search's goal, for a call that finds no search under way (not met while one grows: its ends are kept).
    pub goal: Vec3,
}

/// How SetApproachGoal chooses the goal of a new approach.
#[derive(Clone, Copy, Debug)]
pub enum Walking {
    /// A move to a location, an object or a melee spot.
    ToGoal,
    /// Sub-action 15 with a nonzero distance away from the target (float 4).
    Away(f32),
}

/// What a walk's run came to, for its step to answer: going on, at its goal (the step done), failed with a status, or
/// with no path (a 6 or a 5 the step answers itself: a use's spot asked again, any other a failure).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Walked {
    GoingOn,
    Arrived,
    Failed(i32),
    /// `MoveUpdate` (0x007A9130, `result == 6`): barred by a placeable; `HoldAtWaypoint` and `StopMovement(false)`
    /// have already run, carrying the held waypoint for `ApproachMelee`'s `FinishDirectPath` (0x00A62C30).
    Barred(Option<Vec3>),
    NoPath,
}

/// Part of `MoveUpdate` (0x007A9130): its `result == 6`, which holds the current waypoint (`HoldAtWaypoint` 0x00A62BC0) and clears the
/// path without stopping movement (`StopMovement(false)`).
fn barred_path<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> Walked {
    let w = host.controller_mut();
    let held = w.hold_at_waypoint();
    cx.stop_movement(w, false);
    Walked::Barred(held)
}

impl Walk {
    /// Flag 1 of the walk (0x007A9379), shared by the path controller and save writer.
    pub(crate) fn run_requested(&self, command: &CommandData) -> bool {
        self.run.unwrap_or_else(|| run_flag(command))
    }

    /// MoveUpdate (0x007A935F) decides the gait on a fresh path, at waypoint zero, or when the controller
    /// is no longer moving. Growing a path keeps the follower's waypoint even when the gait changes.
    fn set_walking<N>(&self, cx: &StepCx<'_, '_>, host: &mut dyn CommandHost<N>, points: Vec<Vec3>, growing: bool) {
        let object = cx.object;
        let w = host.controller_mut();
        let first = PathSearch::first_waypoint(w.search.as_ref());
        let decide = !growing
            || w.next == 0
            || !w.is_moving(
                cx.game.world.movement_enabled(object),
                scene::controller_drawn(cx.game.world, object),
            );
        if decide {
            let (flag, fighting) = cx.current().map_or((false, false), |c| {
                (self.run_requested(c), fighting(cx.game.world, object))
            });
            // IsLongPath reads the endpoints settled by RequestPath (0x00A62E50). The arrival
            // band still refers to the requested target, even when it lay inside a wall.
            let search = w.search.as_ref().expect("RequestPath returned waypoints");
            w.driven = false;
            w.set_moving(runs(flag, fighting, search.start(), search.goal(), &points));
        }
        w.next = if growing {
            movement::grown_path_next(w.next, points.len(), first)
        } else {
            first
        };
        w.path = points;
    }

    /// The move update's end of a walk at `here` (0x007A964C to 0x007A9770): within its band (`WithinBand` of vector 1
    /// and float 2), and with flag 7 ([`Walk::sight`]) seeing what it asks; not seen, float 2 is cut by a metre and the
    /// walk goes on, until a cut would leave it at both personal spaces or less, whose -6 the parameter's bit 4 (the
    /// approaches' and the move's 7) answers 1 ([`crate::game::combat::attack::reach::ranged_run`]). No band, no end.
    pub(super) fn ends_in_band<N>(&mut self, cx: &mut StepCx<'_, '_>, host: &dyn CommandHost<N>, here: Vec3) -> bool {
        let Some(band) = self.band.as_mut() else {
            return false;
        };
        let within = band.holds(here.xy());
        let Some(sight) = self.sight.filter(|_| within) else {
            return within;
        };
        let (seen, other) = sight.seen(cx.game, cx.object, host);
        let spaces = crate::game::combat::attack::reach::ranged_spaces(cx.game.world, cx.game.tables, cx.object, other);
        let (arrived, float2, gave_up) =
            crate::game::combat::attack::reach::ranged_run(within, seen, band.float2, spaces);
        band.float2 = float2;
        arrived || gave_up
    }

    /// No path left to walk, the walker where it stands: the walk's band or its standing count ends it (a path of the
    /// walker's place alone, walked).
    fn nothing_to_walk<N>(host: &mut dyn CommandHost<N>) {
        let here = host.here();
        let w = host.controller_mut();
        w.path.clear();
        w.path.push(here);
        w.next = 1;
    }
}

/// The plain branch of SetApproachGoal (0x007A6CA0). A refreshed melee spot needs this same adjustment
/// before the caller can decide whether to shorten the current path or request a new one.
pub(super) fn approach_goal(cx: &StepCx<'_, '_>, here: Vec3, goal: Vec3, range: (f32, f32)) -> Vec3 {
    let game = &cx.game;
    let Some(grid) = game.world.walk_grid_of(cx.object) else {
        return goal;
    };
    let probe = placement::safe_probe(game.world, game.tables, cx.object, false);
    plain_goal(game.tables, grid, &probe, goal, here.xy(), range)
}

/// One update of a walk's search: the move update 0x007A9130 calls RequestPath 0x0073EA80 once (DAOLib
/// dev/PATHFINDING.md, "The move update's calls of RequestPath"), which runs one slice of the search kept on the
/// controller. While it answers 4 the walker stands, its standing not counted, and asks again on the next update with
/// the search's ends. Then: a path is walked as the call leaves it (the answers 1, 2, 3 and 7 walk, 0x007A935F), and
/// while it is not done the later updates' calls make it longer ([`grow_path`]); a 6 or a 5 is the walk's to answer
/// ([`Walked::NoPath`]): a 6 fails the command with -9 and the creature's PathBlocker (0x007A92F8), the scripts' to
/// answer (AI_DeterminePathBlockedAction's use of the door and the command put back, DAOLib dev/PLACEABLES.md (b)), a 5
/// or 8 with -4. The search reads the live grid at each call, so a door opened by its USE before the call that would
/// have barred it is open (#259, #263).
pub(super) fn step_search<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    walk: &mut Walk,
    walking: Walking,
) -> Walked {
    let object = cx.object;
    let Some(mut search) = walk.searching.take() else {
        return Walked::GoingOn;
    };
    search.calls += 1;
    // A new search replaces the walk's path, and the growth of the last.
    walk.growing = None;
    let first = search.calls == 1;
    // The first run of MoveToLocation (0x007A99B0 at 0x007A9B96), ApproachRanged (0x007AA200 at 0x007AA4AB) and
    // ApproachMelee (0x007AA560 at 0x007AA786) switches off the modes whose AutoCancel has bit 0, after their
    // `SetWeaponState`; a later run's search (a retarget, a re-goal, a re-path, a use spot asked again) switches off
    // none.
    if first && search.kind == Search::First {
        modal::cancel_auto_modals(cx.game, object);
        // First runs enter the search directly. MoveUpdate checks state 4 before
        // even the first request (0x007A9190), leaving setup pending.
        if matches!(host.parts().0.blocked, Blocked::Waiting(_)) {
            walk.begun = false;
            return super::step::move_to_location::hold_fails(cx, host);
        }
    }
    let here = host.here();
    // SetApproachGoal (0x007A6CA0) selects vector 1 before the same path request for either kind of goal.
    // A retarget or a re-path already has its goal, and an in-progress search keeps the point it chose.
    if first && matches!(search.kind, Search::First | Search::Regoal) {
        match walking {
            Walking::Away(distance) => {
                let Some(goal) = crate::game::approach::away_goal::for_creature(
                    cx.game,
                    object,
                    host.parts().1.stamps_soft(),
                    here,
                    search.goal,
                    distance,
                ) else {
                    return Walked::Failed(super::step::move_to_location::INVALID_PATH);
                };
                search.goal = goal;
            }
            Walking::ToGoal => search.goal = approach_goal(cx, here, search.goal, search.range),
        }
    }
    // Both ways of changing vector 1 move the arrival band and the recovery goal together.
    if first {
        walk.goal = Some(search.goal);
        if matches!(search.kind, Search::Regoal | Search::Retarget)
            && let Some(band) = walk.band.as_mut()
        {
            band.goal = search.goal.xy();
        }
    }
    // A fresh search (flag 3, or state 2) is the move update's search block (0x007A9240): every walk's first run sets
    // flag 3 (SetApproachGoal 0x007A6CA0 at 0x007A6D82, called by the first runs of sub-actions 4, 14 and 15; a follow
    // writes it itself), and so does every re-goal. The block keeps a begun walk's waypoint (`HoldAtWaypoint`
    // 0x00A62BC0), stops the walker ([`Search::asks_stop`]), settles the blocked state for 200 ms
    // (0x007A92A1-0x007A92A7) and, unless the state is 2, restarts the standing count (`int 1 = 0`, 0x007A924C).
    let mut held = None;
    if first {
        // The first request also consumes a redirect made during the start delay.
        if matches!(search.kind, Search::First | Search::Retarget)
            && cx
                .current()
                .is_some_and(|c| c.kind == MOVE_TO_LOCATION && c.flag(FLAG_REGOAL))
            && let Some(c) = cx.game.world.orders_mut(object).and_then(|o| o.current.as_mut())
        {
            c.set_flag(FLAG_REGOAL, false);
        }
        let repath = host.parts().0.blocked == Blocked::Repath;
        let request_stop = search.kind.asks_stop() || !walk.begun;
        let w = host.controller_mut();
        if !request_stop {
            held = w.hold_at_waypoint();
        }
        cx.stop_movement(w, request_stop);
        host.carrying_mut().blocked.searched();
        if !repath && search.kind != Search::Repath {
            walk.stall.restart();
        }
    }
    let answer = walk.search_leg(cx, host, search.from.unwrap_or(here), search.goal);
    if answer == Answer::Searching {
        // The answer 4 returns 0 with the movement state as it was (0x007A9130 at the answer's branch; DAOLib
        // dev/PATHFINDING.md): nothing stops the walker. A new walk's creature stands because its walk was dropped when
        // the command began (DropWalk) and the fresh search's first call stopped it ([`Search::asks_stop`]), not
        // because each call stops it. A begun walk's fresh call makes the waypoint it held its whole path
        // (`FinishDirectPath` 0x00A62C30, 0x007A9450: the point twice, the next 1): it goes on to that waypoint and no
        // farther, running as it ran, until the new path is walked (`MovementPath::Cancel` 0x00A62960 drops the two
        // only once the search's legs are under way, which is the call its path comes on). A walked path holds its last
        // waypoint; a walker with no path holds nothing and stands.
        if let Some(held) = held {
            host.controller_mut().finish_direct_path(held);
        }
        // Flag 0 set and vector 2, the standing count's last place, the creature's place (0x007A9460).
        walk.begun = true;
        walk.stall.placed(here.xy());
        walk.searching = Some(search);
        return Walked::GoingOn;
    }
    // The path the walker has on the answer is the one the search's calls made so far, a partial one while legs remain
    // (RequestPath 0x0073EA80 answers 3 with the path object as the call left it, which the move update walks,
    // 0x007A935F); the later calls make it longer, one a update ([`grow_path`]).
    let points = match answer {
        Answer::Path { points, .. } => points,
        // The 4 is above. A 1 at the head is not met here: a fresh search's first call cleared the walker's search (its
        // stop, `MovementPath::Clear`).
        Answer::Searching | Answer::Found => return Walked::GoingOn,
        Answer::Barred(_) => return barred_path(cx, host),
        Answer::NoPath => return Walked::NoPath,
    };
    let (goal, (most, least)) = (search.goal, search.range);
    // A redirect can replace the initial search before it returns any path.
    let starts = matches!(search.kind, Search::First | Search::Respot)
        || (search.kind == Search::Retarget && walk.band.is_none());
    if starts {
        walk.band = Some(Band::ranged(goal.xy(), most, least));
        if points.len() < 2 && walk.growing.is_none() && walk.ends_in_band(cx, host, here) {
            return Walked::Arrived;
        }
    }
    walk.moving = true;
    // A search can stop short or still be growing with only the start point. Keep it active
    // for the next RequestPath call, the band check and normal standing accounting.
    if points.len() < 2 {
        Walk::nothing_to_walk(host);
    } else {
        walk.set_walking(cx, host, points, false);
        if starts || search.kind == Search::Repath {
            host.begin_move(cx.game.world);
        }
    }
    Walked::GoingOn
}

/// One more call of a walk's search once it has answered with a path not yet done: the move update calls RequestPath
/// each update (0x007A9130), before its walk part, and the path the walker has is the one that call left. The walker
/// keeps going along it from where it is: its next point is the end of the segment nearest it. Ends with the 1, or the
/// walk's own end; a later leg's 6 or 5 is the walk's to answer as the first call's is. None where the move update goes
/// on to its walk part; some where the call answered 4 (a long route's rest planned, `ReplanLongRoute` 0x00A4DDA0) or
/// failed: the move update returns before its walk part (0x007A947B, 0x007A988F).
pub(super) fn grow_path<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, walk: &mut Walk) -> Option<Walked> {
    let growing = walk.growing.take()?;
    // A stop since cleared the search with the path (`MovementPath::Clear`).
    if !walk.moving || host.parts().1.search.is_none() || cx.game.world.walk_grid_of(cx.object).is_none() {
        return None;
    }
    let here = host.here();
    match walk.search_leg(cx, host, here, growing.goal) {
        Answer::Path { points, .. } => {
            if points.len() > 1 {
                let starting = host.parts().1.path.len() < 2;
                walk.set_walking(cx, host, points, !starting);
                if starting {
                    host.begin_move(cx.game.world);
                }
            }
            None
        }
        // The 4 sets flags 0 and 4 and returns 0 (0x007A9437-0x007A947D): the search goes on, the walker on what it
        // has.
        Answer::Searching => {
            // Vector 2, the standing count's last place, is the creature's place (0x007A9460).
            walk.stall.placed(host.here().xy());
            walk.growing = Some(growing);
            Some(Walked::GoingOn)
        }
        Answer::Found => None,
        Answer::Barred(_) => Some(barred_path(cx, host)),
        Answer::NoPath => Some(Walked::NoPath),
    }
}

impl Walk {
    /// Both a new search and a growing path keep the goal for the next leg of a partial result.
    /// The controller owns the search across calls to [`move_update::request_path`].
    fn search_leg<N>(
        &mut self,
        cx: &mut StepCx<'_, '_>,
        host: &mut dyn CommandHost<N>,
        from: Vec3,
        goal: Vec3,
    ) -> Answer {
        let object = cx.object;
        let w = host.controller_mut();
        // MovementPath::Cancel (0x00A62960): discard the temporary pair before the driver samples
        // the follower index. A barred first leg must leave nothing for HoldAtWaypoint to reuse.
        if w.search.as_ref().is_some_and(PathSearch::awaiting_first_leg) {
            w.path.clear();
            w.next = 0;
        }
        let call = PathCall {
            object,
            soft: w.stamps_soft(),
            follower: w.next,
            level: w.model_lod,
            from,
            to: goal,
        };
        let tables = cx.game.tables;
        let answer = move_update::request_path(cx.game.world, tables, &cx.ctx, &mut w.search, call);
        if let Answer::Path { done: false, .. } = &answer {
            self.growing = Some(Growing { goal });
        } else if answer == Answer::NoPath {
            // Both a fresh search and a growing path stop on failure, including a look-ahead leg.
            cx.stop_movement(w, true);
            self.moving = false;
        } else if let Answer::Barred(barred) = &answer {
            let blocker = cx.game.world.path_blocker(object);
            host.debug(&format!(
                "object {object}: path to {goal:?} barred at {barred:?}, blocker {blocker:?}"
            ));
        }
        answer
    }
}
