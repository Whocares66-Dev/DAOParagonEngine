//! The move update's path search (`CSSubActionHandler::MoveUpdate` 0x007A9130 and its callees): the mover a creature is, one
//! RequestPath call over the walk grid with the mover's stamp lifted about it, a plain approach's goal, and an approach's walk
//! (the move update as `ApproachMelee` 0x007AA560, `ApproachRanged` 0x007AA200 and `MoveToLocation` 0x007A99B0 run it for an
//! attack's or an ability's approach, [`walk`]). What it asks of the area beyond the grid (the physics scene's rays and
//! heights, the safe-spot search's sphere, the camera's focus) is the host's, given as a [`PathContext`].

use crate::ai::in_way::Blocked;
use crate::ai::movement::movement_controller::MovementController;
use crate::ai::movement::search_block;
use crate::ai::pathfinding::CreatureStamp;
use crate::ai::pathfinding::Mover;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::ai::pathfinding::placement::Scene;
use crate::ai::pathfinding::request_path::Answer;
use crate::ai::pathfinding::request_path::PathSearch;
use crate::game::approach::{Approach, TIMEOUT, decides_run_or_walk, fighting, is_in_combat, quick_stall};
use crate::game::performing::runs;
use crate::math::{Vec2, Vec3};
use crate::world::game::Data;
use crate::world::{World, placement::SafeProbe};

/// The area's safe-spot search the goal's choice asks (`CCArea::GetSafeLocation` 0x0073E370 with reachable 0, or, with a
/// direction, `CCArea::NearestFree` 0x0073E7F0 toward it): over the grid, about a point within a radius, for a probe and a
/// mover; none where nothing is safe.
pub type SafeSpot<'a> = &'a dyn Fn(&WalkGrid, Vec3, f32, Option<Vec2>, &SafeProbe, Mover) -> Option<Vec3>;

/// What a move update asks of the area beyond the walk grid and the world: the data tables, the physics scene, the camera rig's
/// focus and the safe-spot search.
#[derive(Clone, Copy)]
pub struct PathContext<'a> {
    pub data: Option<&'a dyn Data>,
    /// The physics scene's answers (`GroundHeight`, the rays), none where the level has no collision.
    pub scene: Option<&'a dyn Scene>,
    /// The camera rig's focus, which with a creature's model level gives a call's far-goal byte.
    pub focus: Option<Vec3>,
    pub safe_spot: SafeSpot<'a>,
}

/// The ghost flag a creature's `SetCreatureIsGhost` (property 643) leaves: `creature+0xC90`.
fn is_ghost(o: &crate::world::state::object::Object) -> bool {
    o.state.get("ghost").is_some_and(|&g| g != 0)
}

/// The pathfinder's mover for a creature: its size is the creature's personal space (apr_base's PerSpace by its
/// appearance, [`crate::game::combat::attack::reach::per_space_of`]: the exe's vslot 0x9C, DAOLib's dev/PATHFINDING.md section 2), whether it is wide
/// follows from it (`Mover::is_wide`, section 12), its class is the ghost flag (`creature+0xC90`: which of the creature
/// stamps it minds), and its budget the search limit of its AI level ([`crate::game::approach::search_limit`]).
pub fn mover_of(data: Option<&dyn Data>, world: &World, object: u32) -> Mover {
    let o = world.get(object);
    Mover {
        size: crate::game::combat::attack::reach::per_space_of(
            data.unwrap_or(&crate::game::NoTables),
            o.map_or(0, |o| o.appearance),
        ),
        class: u8::from(o.is_some_and(is_ghost)),
        budget: Some(crate::game::approach::search_limit(crate::ai::ai_level::ai_level(
            world, object,
        ))),
    }
}

/// One RequestPath call's creature and ends.
#[derive(Clone, Copy, Debug)]
pub struct PathCall {
    pub object: u32,
    /// The walker's next waypoint along the path the last call gave it (the path's +0x88), which the search's smoothing works
    /// just ahead of.
    pub follower: usize,
    /// The creature's model level of detail as its controller keeps it (`MovementController::model_lod`), which with the
    /// camera's focus gives the far-goal byte of each call ([`crate::game::approach::goal_far_from_camera_focus`],
    /// `MovementPath::Step` 0x00A62640).
    pub level: Option<i32>,
    pub from: Vec2,
    pub to: Vec2,
}

/// One RequestPath call (`CCObject::RequestPath` 0x0073EA80, [`WalkGrid::request`]) for a creature, its search kept in
/// `search` (the controller's, or a path slot's) between calls: the mover's own stamp lifted in place before the call and put
/// back after, whatever the answer (`LiftObstacle` 0x00A627D0 at 0x0073ED63, `PlaceObstacle` 0x006A3BC0 at 0x0073EF7B), so the
/// search reads the live grid without it. A start that was not free and was moved by NearestFree puts the creature there,
/// as SetPosition does (the world's `placed`, applied to its drawn place in the next frame); a 6 notes the creature's
/// PathBlocker.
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
///
/// The grid is the one of the creature's area (`AreaGridMap::Find` 0x00A486A0 with its +0x254); a creature in an area with no
/// grid has no path.
pub fn request_path(
    world: &mut World,
    ctx: &PathContext<'_>,
    search: &mut Option<PathSearch>,
    call: PathCall,
) -> Answer {
    let PathCall {
        object,
        follower,
        level,
        from,
        to,
    } = call;
    if world.walk_grid_of(object).is_none() {
        return Answer::NoPath;
    }
    // The time slice's profile names this call's part of the creature's update, and the stamp's lift and its putting back
    // apart.
    let _search = world.slice.time_part(object, "search");
    // The creature's note of a barred path is made afresh by each search (0x00A476B0).
    world.path_blockers.remove(&object);
    let mover = mover_of(ctx.data, world, object);
    let target = world
        .get(object)
        .and_then(|o| o.current.as_ref())
        .and_then(|c| c.objects.first().copied())
        .filter(|&t| {
            t != object
                && world
                    .get(t)
                    .is_some_and(|t| t.kind == crate::world::state::object::ObjectType::Creature)
        });
    let lift = world.slice.time_part(object, "lift");
    let lifted: Vec<(u32, CreatureStamp)> = {
        let Some(grid) = world.walk_grid_of_mut(object) else {
            return Answer::NoPath;
        };
        let lifted: Vec<(u32, CreatureStamp)> = std::iter::once(object)
            .chain(target)
            .filter_map(|id| grid.creature_stamp(id).copied().map(|stamp| (id, stamp)))
            .collect();
        for (id, _) in &lifted {
            grid.lift_creature(*id);
        }
        lifted
    };
    drop(lift);
    // The rays of RequestPath's end repairs (NearestFree, FanSearch: IsLocationSafe 0x0073DE70) count the other creatures'
    // controllers: the probe is made only for a call that repairs an end.
    let repairs = world
        .walk_grid_of(object)
        .is_some_and(|grid| grid.ends_need_rays(search, from, to, mover));
    let probe = repairs.then(|| {
        let mut functions = crate::scripting::delivery::functions(world);
        functions.game.tables = ctx.data;
        functions.safe_probe(object, false)
    });
    let (Some(grid), random) = world.walk_grid_and_random(object) else {
        return Answer::NoPath;
    };
    let request = grid.request(
        search,
        from,
        to,
        mover,
        Some(follower),
        &|goal| crate::game::approach::goal_far_from_camera_focus(level.unwrap_or(-1), goal.extend(0.0), ctx.focus),
        ctx.scene,
        probe.as_ref(),
        random,
    );
    let lift = world.slice.time_part(object, "lift");
    if let Some(grid) = world.walk_grid_of_mut(object) {
        for (id, stamp) in lifted {
            grid.place_creature(id, stamp);
        }
    }
    drop(lift);
    let ground = |world: &World, at: Vec2| world.walk_grid_of(object).map_or(0.0, |grid| grid.ground(at));
    if let Some(start) = request.moved_start {
        let z = ground(world, start);
        if let Some(o) = world.get_mut(object) {
            o.position = start.extend(z);
        }
        if !world.placed.contains(&object) {
            world.placed.push(object);
        }
    }
    if let Answer::Barred(barred) = request.answer {
        // Answer 6: no path; the creature's PathBlocker names the placeable over the barred cell, the object
        // COMMAND_COMPLETE (-9) then carries. The barred position is the cell's `CellPosition` (0x00A4D708, no trace), its
        // z the cell's height (0x00A49BC9).
        let z = ground(world, barred);
        let blocker = path_blocker(world, ctx.data, object, barred.extend(z));
        world.path_blockers.insert(object, blocker);
    }
    request.answer
}

/// How near a placeable must be to a barred position for `CCCreature::PathBlocker` to test it, squared: the double at
/// 0x00B0F858 (25, 5 m), compared at 0x006A7EDA.
const PATH_BLOCKER_REACH_SQUARED: f64 = 25.0;

/// `CCCreature::PathBlocker` (0x006A7E10): the placeable barring a creature's path at `barred` (the path's barred position,
/// `Pathfinding::Path::GetBarredPosition` 0x00A476B0). The creature's area's objects are walked in its list's order (+0x690,
/// [`crate::world::World::objects_by_x`]); the first placeable (`GetPlaceableById` 0x005D5B40) within 5 m of the position
/// (in x, y and z: the squares summed on the x87 stack and stored as a float, 0x006A7ED2, then at most 25, 0x006A7EE5) whose
/// patch covers it (`CCPlaceable::Covers` 0x0074DC40, [`crate::world::objects::placeables::covers`]) is the answer, its id
/// (+0x4). `OBJECT_INVALID` where the creature has no area (0x006A7E2F) or no placeable is found.
pub fn path_blocker(world: &World, data: Option<&dyn Data>, object: u32, barred: Vec3) -> u32 {
    let Some(area) = world.area(object) else {
        return crate::scripting::value::OBJECT_INVALID;
    };
    world
        .objects_by_x(area)
        .into_iter()
        .filter_map(|id| {
            world
                .get(id)
                .filter(|o| o.kind == crate::world::state::object::ObjectType::Placeable)
        })
        .find(|p| {
            // SUBPS of the placeable's place from the position (0x006A7EAE), the products and sums on the x87 stack.
            let (dx, dy, dz) = (
                f64::from(barred.x - p.position.x),
                f64::from(barred.y - p.position.y),
                f64::from(barred.z - p.position.z),
            );
            let squared = ((dx * dx + dy * dy) + dz * dz) as f32;
            // A NaN is unordered and fails (the JP at 0x006A7EE5).
            f64::from(squared) <= PATH_BLOCKER_REACH_SQUARED
                && crate::world::objects::placeables::covers(data, p, barred.xy())
        })
        .map_or(crate::scripting::value::OBJECT_INVALID, |p| p.id)
}

/// The radius `PlainApproachGoal` searches about its point at least: the double 0.5 at 0x00AE70F8 (loaded at 0x007A3285).
pub const PLAIN_GOAL_RADIUS: f32 = 0.5;

/// The goal of a plain approach (`PlainApproachGoal` 0x007A31C0, from `SetApproachGoal` 0x007A6CA0 with float 1 as the
/// distance and float 0 as the minimum): the place plus the unit vector from it to the creature, in the plane, times
/// `least`; made safe by GetSafeLocation about it within max(most - least, 0.5) (reachable 0, creature check 0); failing,
/// NearestFree toward the creature where it is nearer the place than `least`, away from it where it is farther than
/// `most`, else the point as it is. `range` is (most, least).
pub fn plain_goal(
    ctx: &PathContext<'_>,
    grid: &WalkGrid,
    probe: &SafeProbe,
    mover: Mover,
    place: Vec3,
    creature: Vec2,
    (most, least): (f32, f32),
) -> Vec3 {
    let away = creature - place.xy();
    let length = away.length();
    // `Vector3::Normalized` (0x00451A30, from 0x007A31FE) answers (1, 0, 0) for a vector under 1e-6 squared: a creature on the
    // place is put off along +x.
    let direction = if away.length_squared() < crate::math::NO_DIRECTION_SQUARED {
        Vec2::X
    } else {
        away.normalized()
    };
    let raw = place.xy() + direction * least;
    let radius = (most - least).max(PLAIN_GOAL_RADIUS);
    let ask = |toward: Option<Vec2>| (ctx.safe_spot)(grid, raw.extend(place.z), radius, toward, probe, mover);
    let found = ask(None).or_else(|| {
        if length < least {
            ask(Some(direction))
        } else if most < length {
            ask(Some(-direction))
        } else {
            None
        }
    });
    found.unwrap_or(raw.extend(place.z))
}

/// What the creature offers a step of an approach's walk ([`walk`]).
pub struct MoveCx<'a, N> {
    pub object: u32,
    /// The frame's milliseconds, the creature's own.
    pub ms: f32,
    pub here: Vec2,
    /// The creature's height (the in-the-way probe is 3-D).
    pub z: f32,
    pub world: &'a mut World,
    pub ctx: PathContext<'a>,
    pub walker: &'a mut MovementController<N>,
    /// Whether the creature has the combat movement tree's strafe leaves: only such a one takes a move target.
    pub strafes: bool,
    /// The creature's blocked state (`[creature+0xA40]`'s +0), the move update's creature-in-the-way reaction's.
    pub blocked: &'a mut Blocked,
    /// Whether a creature's room is seen from another's (the in-the-way candidates' room mask).
    pub view: &'a dyn Fn(&World, u32, u32) -> bool,
    /// An `ApproachMelee` (sub-action 4) to a creature: a moved goal first cuts the path (`LookAheadApproach`, in [`walk`]).
    pub look_ahead: bool,
    /// The stop clip's travel still to come (`MovementController::StopClipTravelLeft` 0x00A636B0).
    pub stop_left: f32,
}

/// A path taken in a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Started {
    /// The approach's first goal: the move cycle is to be played (the walk begins).
    pub first: bool,
    /// A new walk (the walker had none left), whose run or walk was decided now.
    pub fresh: bool,
    pub running: bool,
    pub points: usize,
}

/// How a step of the walk went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Walk {
    /// The walk goes on, or waits on a search; a path taken this step is told.
    Going(Option<Started>),
    /// The approach ends with this status.
    Ended(i32),
}

/// One update of an approach not yet arrived (the move update 0x007A9130): the timeout (-10), the path found again when
/// the goal has moved ([`crate::game::approach::Approach::goal_chosen`]), the walk is over or a search is under way, and the
/// standing counter (-4). `flag` is the sub-action's flag 1 ([`crate::game::performing::run_flag`]'s account), deciding run or walk
/// where the walk starts (#277; the update decides again where the path's next waypoint index is 0 or the controller is not
/// moving, 0x007A935F: `MovementPath::NextWaypoint` 0x00A625E0 answers the follower's index +0x88, and
/// `MovementController::IsMoving` 0x00A630E0 is, for a controller that is on, the state not idle or, drawn, the anim
/// controller not yet faded: [`crate::ai::movement::movement_controller::MovementController::is_moving`]).
pub fn walk<N>(approach: &mut Approach, cx: MoveCx<'_, N>, goal: Vec2, flag: bool) -> Walk {
    if approach.timed_out() {
        return Walk::Ended(TIMEOUT);
    }
    // The approach's walk is the move update `CSSubActionHandler::MoveUpdate` 0x007A9130, which `ApproachMelee` 0x007AA560
    // calls each run as `MoveUpdate(creature, data, 0.05, 7)` (0x007AA7BA; the other approaches' sub-actions, 15 and 4,
    // the same), so the creature-in-the-way reaction below is the update's own part, not an addition of the approach's.
    // Waiting for a creature in its way (state 4, `*this == 4`): the update answers 0 at its head (0x007A9190), no
    // search, no walk, no standing count; the creature's tick dropped its path (0x006A2A20).
    if matches!(*cx.blocked, Blocked::Waiting(_)) {
        return Walk::Going(None);
    }
    // A goal chosen again this update (a ranged approach's) is searched whatever it moved by; so is one whose wait for a
    // creature in its way has run out (state 2: the move update's search block is forced like flag 3's, 0x007A9190).
    let repath = *cx.blocked == Blocked::Repath;
    // Flag 3: the goal was chosen this update (SetApproachGoal 0x007A6CA0: the first run's, a ranged approach's and a moved
    // target's, ApproachGoalMoved 0x007A50F0); the update's search block runs with it or with state 2 (0x007A9190, 0x007A9240).
    let mut chosen = approach.goal_chosen(cx.here, goal, cx.stop_left);
    // `ApproachMelee` (0x007AA560) to a creature, on a later run whose ring place has moved (0x007AA9A4): after SetApproachGoal
    // the walker's path is first cut to join the new place (`MovementPath::LookAheadApproach` 0x00A62C90, at 0x007AA9FB); a cut
    // clears flag 3, so the update searches nothing and the walker walks the cut path on.
    if chosen
        && cx.look_ahead
        && approach.goal.is_some()
        && let Some(grid) = cx.world.walk_grid_of(cx.object)
    {
        let mover = mover_of(cx.ctx.data, cx.world, cx.object);
        let mut path: Vec<Vec3> = cx.walker.path.clone();
        let z = path.last().map_or(cx.z, |p| p.z);
        // `Pathfinding::World::CanWalkStraightInArea` 0x00A46760 with flags 1, 1 (`Pathfinder::CanWalkStraight` 0x00A4BB80:
        // the creature stamps, kinds 5 and 6, and the placeable counter not minded). The budget (0.003 s) is read against the
        // pathfinding world's timer, restarted at the call ([`WalkGrid::restarted_timer`]).
        let cut = crate::game::approach::look_ahead_approach(
            &mut path,
            cx.walker.next,
            cx.here.extend(cx.z),
            goal.extend(z),
            crate::game::approach::LOOK_AHEAD_BUDGET,
            |a, b| grid.direct_flagged(a, b, mover, true, true),
            grid.restarted_timer(),
        );
        if cut {
            cx.walker.path = path;
            approach.goal = Some(goal);
            chosen = false;
        }
    }
    let walked = cx.walker.next >= cx.walker.path.len();
    let moved = chosen || repath;
    // Flag 0: the sub-action's first run is over (the move update sets it on its first answer).
    let begun = std::mem::replace(&mut approach.begun, true);
    let mut started = None;
    if approach.search.is_some() || walked || moved {
        // A search under way keeps its goal (RequestPath 0x0073EA80: new ends only when the walker is idle) and has one
        // call more each update. Its answer 6 comes from the leg that ends on the door (0x00A4D1F0), on the call
        // `Route::call` says, and a path's first walk on its first leg's call (after the setup's calls, 0x00A4D8E0; a
        // straight walk's on the first); until then it answers 4, and the move update neither walks nor counts the standing
        // (it returns before 0x007A93D5) and asks again on the next update. So a door opened meanwhile is not in the way (the
        // use before the command, AI_DeterminePathBlockedAction, ends as EVENT_TYPE_USE is queued, and the door's script
        // opens it at the next update's event pass, before the search's next call; #263).
        // The update's search block runs with flag 3 (a goal chosen: `SetApproachGoal` 0x007A6CA0, the first run's and a moved
        // target's) or state 2, a search under way or not: a new search from call 1, the walker stopped
        // (`StopMovement(!flag 0)` 0x006A9430) and, with `s_reactToBlockersInCombat` (1), state 3 filed for 200 ms
        // (0x007A92A1-0x007A92A7); a re-path (state 2) leaves the standing count (0x007A924C). A search asked again without
        // either (flag 4), or one by `walked` alone, goes to the same label with the block's condition false (0x007A9240,
        // `if (bVar9)`): it only cancels the old path (`MovementPath::Cancel`), so it files no settling and leaves the
        // standing count and the walker as they are, read in 0x007A9130.
        let block = search_block(chosen, repath);
        let mut held = None;
        if block.settles {
            // A begun walk keeps the waypoint it was walking to (`HoldAtWaypoint` 0x00A62BC0) and is stopped without its
            // stop (`StopMovement(false)`: the path cleared, the movement state as it was); a first run's stop is asked.
            if begun {
                held = cx.walker.hold_at_waypoint();
            }
            cx.walker.stop_movement(!begun);
            cx.blocked.searched();
        }
        if block.restarts {
            approach.stall.restart();
        }
        let (goal, calls) = match approach.search {
            Some((g, c)) if !block.settles => (g, c + 1),
            _ => (goal, 1),
        };
        // A path this search has already given grows by this call (the answers 2 and 3 keep flag 4 set, 0x007A9130);
        // a fresh search's first path is a walk begun.
        let growing = approach.growing && !block.settles;
        let call = PathCall {
            object: cx.object,
            follower: cx.walker.next,
            level: cx.walker.model_lod,
            from: cx.here,
            to: goal,
        };
        let answer = request_path(cx.world, &cx.ctx, &mut cx.walker.search, call);
        approach.search = None;
        approach.growing = false;
        match answer {
            Answer::Searching => {
                approach.search = Some((goal, calls));
                // Vector 2, the standing count's last place, is the creature's place (0x007A9460).
                approach.stall.placed(cx.here);
                // A 4 after a path was given (a long route's rest planned, `ReplanLongRoute` 0x00A4DDA0) leaves it growing.
                approach.growing = growing;
                // The answer 4 on the fresh call makes the held waypoint the path (`FinishDirectPath` 0x00A62C30, 0x007A9450):
                // the walker goes on to it, and no farther, until the new path comes; a later call leaves the walker alone.
                if let Some(held) = held {
                    cx.walker.path = vec![held, held];
                    cx.walker.next = 1;
                }
                return Walk::Going(None);
            }
            Answer::Path { points: path, done } if growing => {
                // The path as this call leaves it, the walker heading for the waypoint index it had
                // (`crate::ai::movement::grown_path_next`).
                if !done {
                    approach.search = Some((goal, calls));
                    approach.growing = true;
                }
                if path.len() > 1 {
                    // A path that grows keeps the follower's index; the run or walk is decided again only when the controller
                    // is not moving (0x007A935F).
                    let moving = cx.walker.is_moving(
                        cx.world.movement_enabled(cx.object),
                        crate::world::objects::scene::controller_drawn(cx.world, cx.object),
                    );
                    if decides_run_or_walk(false, moving) {
                        let (start, goal) = (path[0], goal.extend(0.0));
                        cx.walker.running = runs(flag, fighting(cx.world, cx.object), start, goal, &path);
                    }
                    cx.walker.next = crate::ai::movement::grown_path_next(cx.walker.next, path.len());
                    cx.walker.path = path;
                }
            }
            Answer::Path { points: path, done } if path.len() > 1 => {
                if !done {
                    approach.search = Some((goal, calls));
                    approach.growing = true;
                }
                // A path a search gives for the first time is decided on whatever the walker was doing: the settling search block
                // freed and reset the path (`MovementPath::Reset` 0x00A62890, the follower's index 0), and a begun walk's held
                // waypoints are cancelled as the path comes (`MovementPath::Cancel` 0x00A62960 sets the index 0), so
                // `NextWaypoint()` is 0 at 0x007A935F, a retarget's among them.
                // The walk's own start and requested goal, `IsLongPath`'s first test (`SetStart` 0x00A62990 and `SetGoal` 0x00A629C0 in
                // `RequestPath` 0x0073EA80), not the path's ends: a path still growing ends short of its goal.
                let moving = cx.walker.is_moving(
                    cx.world.movement_enabled(cx.object),
                    crate::world::objects::scene::controller_drawn(cx.world, cx.object),
                );
                if decides_run_or_walk(true, moving) {
                    let (start, requested) = (path[0], goal.extend(0.0));
                    cx.walker.running = runs(flag, fighting(cx.world, cx.object), start, requested, &path);
                }
                started = Some(Started {
                    first: approach.goal.is_none(),
                    fresh: walked,
                    running: cx.walker.running,
                    points: path.len(),
                });
                approach.goal = Some(goal);
                cx.walker.path = path;
                cx.walker.next = 1;
            }
            // A search found before (a walk walked out, asked again with no new goal): the 1 at RequestPath's head, the
            // path it gave standing (0x0073EAFD).
            Answer::Found => {}
            _ => return Walk::Ended(cx.world.no_path_status(cx.object)),
        }
    }
    // The move update's walk part (CSSubActionHandler::MoveUpdate 0x007A9430, at 0x007A93D5, each update): the attack target
    // is the move target where it is within the approach range of the move's goal (IsWithinCombatApproachRange 0x006A8380,
    // the facing not checked), else it is cleared. With one the controller's speed is Game_CbtStrFSpeed and not
    // Game_CbtSpeed (GetSpeed 0x00A63120), and it faces its target and strafes. The attack's own approach is such a move.
    if cx.strafes {
        let end = cx.walker.path.last().copied().unwrap_or_else(|| goal.extend(0.0));
        let mut f = crate::scripting::delivery::functions(cx.world);
        f.game.tables = cx.ctx.data;
        let target =
            crate::ai::strafe::within_approach_range(&mut f, cx.object, end, false, cx.walker.move_target.is_some());
        cx.walker.take_move_target(target);
    }
    // The creature in the walker's way, after the step along the path (the move update's walk part, parameter bit 2,
    // 0x007A93D5: `IsInCombat` then `CreaturesInTheWayInCombat` 0x007A8FF0 (while `s_reactToBlockersInCombat`), else
    // `HandleCreaturesInTheWay` 0x007A3810 and on 1 `ReactToCreatureInTheWay` 0x007A3A20): it waits 200 to 399 ms or
    // searches its way again (`in_way::step`, DAOLib dev/PATHFINDING.md "A creature in the walker's way").
    if let Some(next) = cx.walker.path.get(cx.walker.next).copied() {
        let at = cx.here.extend(cx.z);
        let fight = is_in_combat(cx.world, cx.object);
        let mut f = crate::scripting::delivery::functions(cx.world);
        f.game.tables = cx.ctx.data;
        let verdict = crate::ai::in_way::step(
            &mut f,
            cx.object,
            at,
            next - at,
            false,
            fight,
            cx.blocked,
            &|w, o| is_in_combat(w, o),
            cx.view,
        );
        if verdict == crate::ai::in_way::Verdict::Blocked {
            approach.blocked_seen = Some(*cx.blocked);
        }
    }
    // Standing too long fails the approach (0x007A9130): -4 as no path does.
    if approach.stall.stood(
        cx.here,
        cx.ms,
        quick_stall(cx.world, cx.object),
        crate::ai::ai_level::ai_level(cx.world, cx.object),
    ) {
        return Walk::Ended(-4);
    }
    Walk::Going(started)
}

#[cfg(test)]
mod search_tests {
    use super::*;
    use crate::ai::pathfinding::tests_support::row_of_blocks;

    /// [`request_path`] with `grid` as the walk grid of the mover's area.
    fn request_on(
        world: &mut World,
        ctx: &PathContext<'_>,
        grid: &mut WalkGrid,
        search: &mut Option<PathSearch>,
        call: PathCall,
    ) -> Answer {
        crate::test_support::on_walk_grid(world, call.object, grid, |world| request_path(world, ctx, search, call))
    }

    /// One RequestPath call over `grid` as the host makes it ([`request_path`]): the mover's stamp lifted in place about the
    /// search and put back, a walker that has not moved along its path.
    fn call(grid: &mut WalkGrid, search: &mut Option<PathSearch>, object: u32, from: Vec2, to: Vec2) -> Answer {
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
    ) -> Answer {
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
    fn calls(grid: impl Fn(usize) -> WalkGrid, from: (i32, i32), to: (i32, i32)) -> (usize, Answer) {
        let mut search = None;
        for n in 1..20 {
            let mut g = grid(n);
            let (a, b) = (g.centre(from.0, from.1).xy(), g.centre(to.0, to.1).xy());
            let answer = call(&mut g, &mut search, 0, a, b);
            if answer != Answer::Searching {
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

    /// A shut door on the way: the search answers 4 and walks the legs before it, and the leg that ends on it answers 6
    /// (0x00A4D1F0), no path (#263): never a path through the door.
    #[test]
    fn a_shut_door_bars_the_walk_on_its_legs_call() {
        let g = walled(Some((7, 0)));
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
        let (mut g, mut search) = (g, None);
        let mut answers = Vec::new();
        for _ in 0..20 {
            let answer = call(&mut g, &mut search, 0, a, b);
            let end = !matches!(answer, Answer::Searching | Answer::Path { done: false, .. });
            answers.push(answer);
            if end {
                break;
            }
        }
        assert!(matches!(answers.last(), Some(Answer::Barred(_))), "{answers:?}");
        assert_eq!(answers.first(), Some(&Answer::Searching), "the setup's call first");
    }

    /// The door opened by its USE in the event pass of the update after the search's first call (DAOLib
    /// dev/PLACEABLES.md (b), frame N+1's drain before the objects' updates): the search's second call reads the open
    /// grid and walks, no 6 and no second order.
    #[test]
    fn a_door_opened_after_the_first_call_is_walked_through() {
        let (call, answer) = calls(|c| walled(Some((if c >= 2 { 1 } else { 7 }, 0))), (2, 1), (2, 23));
        assert!(matches!(&answer, Answer::Path { points, .. } if points.len() >= 2));
        assert_eq!(call, 2);
    }

    /// No door: a detour's path is walked on its first leg's call, the setup's call before it answering 4 (0x00A4D8E0,
    /// then the leg's 3, 0x007A935F walks it); a straight walk on the first call, done (0x00A4BB80's 1).
    #[test]
    fn a_detour_waits_out_the_setup_and_a_straight_walk_does_not() {
        let (call, answer) = calls(|_| walled(Some((8, 20))), (2, 1), (2, 23));
        assert!(matches!(&answer, Answer::Path { points, done: false } if points.len() >= 2));
        assert_eq!(call, 2);
        let (call, answer) = calls(|_| row_of_blocks(), (2, 1), (2, 23));
        assert!(matches!(&answer, Answer::Path { points, done: true } if points.len() == 2));
        assert_eq!(call, 1);
    }

    /// RequestPath runs one slice of the search a call and keeps the rest for the next (the driver 0x00A4E1B0 once a call):
    /// spread over the move update's calls the search makes, call for call, the path the search run whole makes; its
    /// answers are the setup's 4, then paths that grow. Its smoothing works ahead of the walker (the path's +0x88), so the 1
    /// comes once the walker is at the path's end, the goal last; after the 1 every call answers 1 at once (0x0073EAFD).
    #[test]
    fn a_search_spread_over_calls_makes_the_whole_searchs_path_and_ends_with_its_walker() {
        let mut g = walled(Some((8, 20)));
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
        let whole = g.find_route(a, b, Mover::default()).expect("a route");
        let last = whole.trace.last().expect("a path").0;
        let mut search = None;
        let answers: Vec<Answer> = (0..last).map(|_| call(&mut g, &mut search, 0, a, b)).collect();
        for (n, points) in &whole.trace {
            assert_eq!(
                answers[n - 1],
                Answer::Path {
                    points: points.clone(),
                    done: false
                },
                "call {n}"
            );
        }
        assert_eq!(answers.first(), Some(&Answer::Searching), "the setup's call first");
        let first_path = answers.iter().position(|x| x != &Answer::Searching).expect("a path");
        assert!(
            answers[first_path..]
                .iter()
                .all(|x| matches!(x, Answer::Path { done: false, .. }))
        );
        // The walker at the path's end: the passes settle and the search answers 1.
        let mut end = whole.points.len() - 1;
        let done = (0..200).find_map(|_| match followed(&mut g, &mut search, 0, end, a, b) {
            Answer::Path { points, done } => {
                end = points.len() - 1;
                done.then_some(points)
            }
            other => panic!("{other:?}"),
        });
        let done = done.expect("done once walked");
        assert_eq!(done.last().map(|p| p.xy()), Some(b), "the goal last");
        assert_eq!(call(&mut g, &mut search, 0, a, b), Answer::Found);
    }

    /// The far-goal byte (P+0x8C, 0x007C4B80) skips the passes that wait for the walker: with it set the search ends with
    /// its legs while the walker still stands at the start, where without it the passes hold the 1 back.
    #[test]
    fn a_far_goal_ends_the_search_with_its_legs() {
        let g = walled(Some((8, 20)));
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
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
        let done = |x: &Answer| matches!(x, Answer::Path { done: true, .. });
        assert!(answers(true).iter().any(done), "far: done with the legs");
        assert!(!answers(false).iter().any(done), "near: held for the walker");
    }

    /// The mover's own stamp is lifted in place for its search and put back after each call (0x0073ED63, 0x0073EF7B): the
    /// search walks out of the cell it stands on, and the grid is the same after the call as before.
    #[test]
    fn the_movers_stamp_is_lifted_for_its_search_and_put_back() {
        let mut g = walled(Some((8, 20)));
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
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
                Answer::Path { done: true, points } => {
                    assert!(points.len() > 2);
                    break;
                }
                Answer::Path { points, .. } => next = points.len() - 1,
                Answer::Searching => {}
                other => panic!("{other:?}"),
            }
        }
    }

    /// No safe spot anywhere: the goal is the raw point.
    fn nowhere(_: &WalkGrid, _: Vec3, _: f32, _: Option<Vec2>, _: &SafeProbe, _: Mover) -> Option<Vec3> {
        None
    }

    fn context(safe_spot: SafeSpot<'_>) -> PathContext<'_> {
        PathContext {
            data: None,
            scene: None,
            focus: None,
            safe_spot,
        }
    }

    /// `CCObject::RequestPath` (0x0073EA80) as the move update calls it, over a world: the mover's stamp is put back whatever
    /// the answer, and a 6 notes the creature's PathBlocker (0x006A7E10) as the placeable over the barred cell, none found
    /// being `OBJECT_INVALID`.
    #[test]
    fn request_path_0x0073ea80_puts_the_stamp_back_and_notes_the_blocker() {
        // A shut door four cells wide, room for the personal space a creature with no table row has (0.6 m).
        let mut g = walled(None);
        for row in 1..=4 {
            g.set_kind(row, 8, 7);
        }
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
        let (mut world, _, object) = area_with_creature();
        let stamp = CreatureStamp {
            position: a,
            personal_space: 0.5,
            ghost: false,
            soft: false,
        };
        g.place_creature(object, stamp);
        let ctx = context(&nowhere);
        let mut search = None;
        let mut last = Answer::Searching;
        for _ in 0..20 {
            last = request_on(
                &mut world,
                &ctx,
                &mut g,
                &mut search,
                PathCall {
                    object,
                    follower: 0,
                    level: None,
                    from: a,
                    to: b,
                },
            );
            assert_eq!(g.creature_stamp(object), Some(&stamp), "the stamp is back");
            if !matches!(last, Answer::Searching | Answer::Path { done: false, .. }) {
                break;
            }
        }
        assert!(matches!(last, Answer::Barred(_)), "{last:?}");
        assert_eq!(
            world.path_blockers.get(&object),
            Some(&crate::scripting::value::OBJECT_INVALID)
        );
    }

    /// Placeable patches for [`path_blocker`]'s tests: appearance [`SMALL`] a 2 by 2 patch of 1 m cells about the placeable
    /// (its rectangle, grown by half a cell, 1 m each way), [`BIG`] a 20 by 20 patch (10.5 m each way); only state 0 has
    /// one, and appearance [`EMPTY`] has a patch of no rows.
    struct Patches;
    const SMALL: i32 = 1;
    const BIG: i32 = 2;
    const EMPTY: i32 = 3;

    impl Data for Patches {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn walk_patch(
            &self,
            appearance: i32,
            state: i32,
        ) -> Option<crate::ai::pathfinding::placeable_patch::WalkPatch> {
            if state != 0 {
                return None;
            }
            let side = match appearance {
                SMALL => 2,
                BIG => 20,
                EMPTY => 0,
                _ => return None,
            };
            let half = (side - 1) as f32 * 0.5;
            Some(crate::ai::pathfinding::placeable_patch::WalkPatch {
                columns: side,
                rows: side,
                cell: 1.0,
                base: Vec2::new(-half, -half),
                padding: 0.0,
                cells: vec![0; (side * side) as usize],
            })
        }
    }

    /// A world with an area and a creature in it: (world, area, creature).
    fn area_with_creature() -> (World, u32, u32) {
        let mut world = World::default();
        let module = world.module();
        let area = world.add(
            crate::world::state::object::ObjectType::Area,
            "area",
            "area",
            module,
            Vec3::ZERO,
        );
        let creature = world.add(
            crate::world::state::object::ObjectType::Creature,
            "walker",
            "walker",
            area,
            Vec3::new(-3.0, 0.0, 0.0),
        );
        (world, area, creature)
    }

    /// A placeable of an appearance put in an area.
    fn placeable(world: &mut World, area: u32, appearance: i32, at: Vec3) -> u32 {
        let id = world.add(crate::world::state::object::ObjectType::Placeable, "p", "p", area, at);
        world.get_mut(id).unwrap().appearance = appearance;
        id
    }

    /// 0x006A7E2F: a creature with no area (GetArea answers 0) has no blocker, whatever covers the position.
    #[test]
    fn path_blocker_0x006a7e10_answers_none_for_a_creature_with_no_area() {
        let mut world = World::default();
        let creature = world.add(
            crate::world::state::object::ObjectType::Creature,
            "walker",
            "walker",
            999,
            Vec3::ZERO,
        );
        placeable(&mut world, 999, BIG, Vec3::ZERO);
        assert_eq!(
            path_blocker(&world, Some(&Patches), creature, Vec3::ZERO),
            crate::scripting::value::OBJECT_INVALID
        );
        assert_eq!(
            path_blocker(&world, Some(&Patches), 12345, Vec3::ZERO),
            crate::scripting::value::OBJECT_INVALID,
            "no creature"
        );
    }

    /// 0x006A7F13: the placeable of the creature's area within 5 m whose patch covers the position is answered, its id.
    #[test]
    fn path_blocker_0x006a7e10_answers_the_covering_placeable_near_the_position() {
        let (mut world, area, creature) = area_with_creature();
        let door = placeable(&mut world, area, SMALL, Vec3::new(1.0, 1.0, 0.0));
        assert_eq!(
            path_blocker(&world, Some(&Patches), creature, Vec3::new(1.5, 0.5, 0.0)),
            door
        );
        // Its patch turned with the placeable: a 2 by 2 square is the same square whichever way it faces.
        world.get_mut(door).unwrap().set_facing(90.0);
        assert_eq!(
            path_blocker(&world, Some(&Patches), creature, Vec3::new(1.5, 0.5, 0.0)),
            door
        );
    }

    /// 0x006A7EDA-0x006A7EE5: the squared distance at most 25 (`PATH_BLOCKER_REACH_SQUARED`): one at 5 m counts, one past
    /// it is not tested even though its patch covers the position.
    #[test]
    fn path_blocker_0x006a7e10_reaches_5_m_and_no_further() {
        assert_eq!(PATH_BLOCKER_REACH_SQUARED, 25.0);
        let (mut world, area, creature) = area_with_creature();
        let far = placeable(&mut world, area, BIG, Vec3::new(5.01, 0.0, 0.0));
        assert_eq!(
            path_blocker(&world, Some(&Patches), creature, Vec3::ZERO),
            crate::scripting::value::OBJECT_INVALID
        );
        world.get_mut(far).unwrap().position = Vec3::new(3.0, 4.0, 0.0);
        assert_eq!(
            path_blocker(&world, Some(&Patches), creature, Vec3::ZERO),
            far,
            "exactly 5 m"
        );
    }

    /// 0x006A7EB6-0x006A7ED0: the reach counts z too, though the cover test is in x and y alone.
    #[test]
    fn path_blocker_0x006a7e10_measures_its_reach_in_three_dimensions() {
        let (mut world, area, creature) = area_with_creature();
        let above = placeable(&mut world, area, BIG, Vec3::new(0.0, 0.0, 6.0));
        assert_eq!(
            path_blocker(&world, Some(&Patches), creature, Vec3::ZERO),
            crate::scripting::value::OBJECT_INVALID
        );
        world.get_mut(above).unwrap().position = Vec3::new(0.0, 0.0, 4.0);
        assert_eq!(
            path_blocker(&world, Some(&Patches), creature, Vec3::ZERO),
            above,
            "4 m above, its patch over x and y"
        );
        world.get_mut(above).unwrap().position = Vec3::new(0.0, 3.0, -4.0);
        assert_eq!(
            path_blocker(&world, Some(&Patches), creature, Vec3::ZERO),
            above,
            "5 m off, below and aside"
        );
    }

    /// 0x006A7EF5 and `CCPlaceable::Covers` 0x0074DC40: a placeable within reach whose patch does not cover the position, or
    /// that has no patch for its state (0x0074DC84-0x0074DCA1) or a patch of no rows (0x0074DCAB), is passed over; no
    /// other found, none is answered (0x006A7F09).
    #[test]
    fn path_blocker_0x006a7e10_passes_over_a_placeable_that_does_not_cover_the_position() {
        let (mut world, area, creature) = area_with_creature();
        // A 2 m square 4 m off: the angles it subtends sum well under a half turn.
        placeable(&mut world, area, SMALL, Vec3::new(4.0, 0.0, 0.0));
        // Its state has no patch.
        let shut = placeable(&mut world, area, BIG, Vec3::new(1.0, 0.0, 0.0));
        world.get_mut(shut).unwrap().placeable.as_mut().unwrap().load(1);
        placeable(&mut world, area, EMPTY, Vec3::new(0.5, 0.0, 0.0));
        // An appearance the host has no patches for.
        placeable(&mut world, area, 77, Vec3::ZERO);
        assert_eq!(
            path_blocker(&world, Some(&Patches), creature, Vec3::ZERO),
            crate::scripting::value::OBJECT_INVALID
        );
        assert_eq!(
            path_blocker(&world, None, creature, Vec3::ZERO),
            crate::scripting::value::OBJECT_INVALID,
            "no host data"
        );
        // A patch for the state, and it covers.
        world.get_mut(shut).unwrap().placeable.as_mut().unwrap().load(0);
        assert_eq!(path_blocker(&world, Some(&Patches), creature, Vec3::ZERO), shut);
    }

    /// The area's list (+0x690) is walked in x order: of two covering placeables within reach, the one of lower x is
    /// answered, whichever was made first.
    #[test]
    fn path_blocker_0x006a7e10_answers_the_first_in_the_areas_list() {
        let (mut world, area, creature) = area_with_creature();
        let right = placeable(&mut world, area, BIG, Vec3::new(3.0, 0.0, 0.0));
        let left = placeable(&mut world, area, BIG, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(path_blocker(&world, Some(&Patches), creature, Vec3::ZERO), left);
        world.get_mut(left).unwrap().position = Vec3::new(4.0, 0.0, 0.0);
        assert_eq!(path_blocker(&world, Some(&Patches), creature, Vec3::ZERO), right);
    }

    /// 0x006A7E9E: only placeables (`GetPlaceableById` 0x005D5B40) of the creature's own area are tested: a creature over
    /// the position is skipped, and so is a placeable of another area.
    #[test]
    fn path_blocker_0x006a7e10_tests_only_the_placeables_of_the_creatures_area() {
        let (mut world, area, creature) = area_with_creature();
        let module = world.module();
        let other = world.add(
            crate::world::state::object::ObjectType::Area,
            "other",
            "other",
            module,
            Vec3::ZERO,
        );
        placeable(&mut world, other, BIG, Vec3::ZERO);
        let bystander = world.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            area,
            Vec3::ZERO,
        );
        world.get_mut(bystander).unwrap().appearance = BIG;
        assert_eq!(
            path_blocker(&world, Some(&Patches), creature, Vec3::ZERO),
            crate::scripting::value::OBJECT_INVALID
        );
        let here = placeable(&mut world, area, BIG, Vec3::new(0.5, 0.0, 0.0));
        assert_eq!(path_blocker(&world, Some(&Patches), creature, Vec3::ZERO), here);
    }

    /// RequestPath's 6 (0x00A4D708: the barred cell's `CellPosition`, its z the cell's height) notes the creature's
    /// PathBlocker: the door placed over the shut cells, found by its patch.
    #[test]
    fn request_path_0x0073ea80_notes_the_placeable_covering_the_barred_cell() {
        let mut g = walled(None);
        for row in 1..=4 {
            g.set_kind(row, 8, 7);
        }
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
        let (mut world, area, object) = area_with_creature();
        let door = placeable(&mut world, area, BIG, g.centre(2, 8));
        // Out of reach of any barred cell.
        placeable(&mut world, area, BIG, g.centre(2, 8) + Vec3::new(0.0, 0.0, 9.0));
        world.get_mut(object).unwrap().position = a.extend(0.0);
        let stamp = CreatureStamp {
            position: a,
            personal_space: 0.5,
            ghost: false,
            soft: false,
        };
        g.place_creature(object, stamp);
        let ctx = PathContext {
            data: Some(&Patches),
            ..context(&nowhere)
        };
        let mut search = None;
        let mut last = Answer::Searching;
        for _ in 0..20 {
            last = request_on(
                &mut world,
                &ctx,
                &mut g,
                &mut search,
                PathCall {
                    object,
                    follower: 0,
                    level: None,
                    from: a,
                    to: b,
                },
            );
            if !matches!(last, Answer::Searching | Answer::Path { done: false, .. }) {
                break;
            }
        }
        assert!(matches!(last, Answer::Barred(_)), "{last:?}");
        assert_eq!(world.path_blockers.get(&object), Some(&door));
    }

    /// RequestPath's calls run from a fresh search to its first answer other than a search still going.
    fn search_to_answer(
        world: &mut World,
        ctx: &PathContext<'_>,
        g: &mut WalkGrid,
        object: u32,
        from: Vec2,
        to: Vec2,
    ) -> Answer {
        let mut search = None;
        let mut last = Answer::Searching;
        for _ in 0..20 {
            last = request_on(
                world,
                ctx,
                g,
                &mut search,
                PathCall {
                    object,
                    follower: 0,
                    level: None,
                    from,
                    to,
                },
            );
            if !matches!(last, Answer::Searching | Answer::Path { done: false, .. }) {
                break;
            }
        }
        last
    }

    /// `Pathfinding::Path::GetBarredPosition` (0x00A476B0): the position RunLeg writes through it on answering 6 (0x00A4D712,
    /// the barred cell's) is the one PathBlocker reads back (0x006A7E3F): a 2 m patch over that position is the blocker, one
    /// 2.5 m off it (within reach, and first in the area's list) is not.
    #[test]
    fn get_barred_position_0x00a476b0_gives_path_blocker_the_cell_the_search_barred() {
        let mut g = walled(None);
        for row in 1..=4 {
            g.set_kind(row, 8, 7);
        }
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
        let (mut world, area, object) = area_with_creature();
        world.get_mut(object).unwrap().position = a.extend(0.0);
        g.place_creature(
            object,
            CreatureStamp {
                position: a,
                personal_space: 0.5,
                ghost: false,
                soft: false,
            },
        );
        let ctx = PathContext {
            data: Some(&Patches),
            ..context(&nowhere)
        };
        let Answer::Barred(at) = search_to_answer(&mut world, &ctx, &mut g, object, a, b) else {
            panic!("the shut cells bar the way");
        };
        assert_eq!(
            world.path_blockers.get(&object),
            Some(&crate::scripting::value::OBJECT_INVALID),
            "no placeable yet"
        );
        let barred = at.extend(g.ground(at));
        let aside = placeable(&mut world, area, SMALL, barred - Vec3::new(2.5, 0.0, 0.0));
        let over = placeable(&mut world, area, SMALL, barred);
        assert_eq!(
            search_to_answer(&mut world, &ctx, &mut g, object, a, b),
            Answer::Barred(at),
            "the same cell"
        );
        assert_eq!(world.path_blockers.get(&object), Some(&over));
        assert_ne!(over, aside);
        assert_eq!(path_blocker(&world, Some(&Patches), object, barred), over);
    }

    /// `CCObject::RequestPath` (0x0073EA80) lifts the stamp of the creature the path holds at +0x94, the walk's target, with
    /// the mover's about the straight walk and the search (0x0073ED68-0x0073ED87) and puts it back after (0x0073EF80-
    /// 0x0073EF98): a target standing on the line does not refuse the straight walk to it, where the same creature that is
    /// not the walk's target does, and its stamp is in place after the call.
    #[test]
    fn request_path_0x0073ea80_lifts_the_walk_targets_stamp_about_the_call() {
        let mut g = WalkGrid::test_grid(vec![0u8; 400], 20);
        let (a, b) = (g.centre(10, 2).xy(), g.centre(10, 17).xy());
        let (mut world, area) = crate::test_support::world();
        let mover = crate::test_support::creature(&mut world, area, 0, a.extend(0.0));
        let target = crate::test_support::creature(&mut world, area, 0, g.centre(10, 9));
        let stamp = CreatureStamp {
            position: g.centre(10, 9).xy(),
            personal_space: 0.5,
            ghost: false,
            soft: false,
        };
        g.place_creature(target, stamp);
        let ctx = context(&nowhere);
        let ask = |world: &mut World, g: &mut WalkGrid| {
            request_on(
                world,
                &ctx,
                g,
                &mut None,
                PathCall {
                    object: mover,
                    follower: 0,
                    level: None,
                    from: a,
                    to: b,
                },
            )
        };
        let straight = |answer: &Answer| matches!(answer, Answer::Path { points, done: true } if points.len() == 2);
        // A command with no object: the creature on the line is no target, and its stamp refuses the straight walk.
        world.get_mut(mover).unwrap().current = Some(crate::game::commands::CommandData::default());
        let not_lifted = ask(&mut world, &mut g);
        assert!(!straight(&not_lifted), "{not_lifted:?}");
        assert_eq!(g.creature_stamp(target), Some(&stamp));
        // The walk's target: lifted, the straight walk passes; back in place after.
        world.get_mut(mover).unwrap().current = Some(crate::game::commands::CommandData {
            objects: vec![target],
            ..Default::default()
        });
        let lifted = ask(&mut world, &mut g);
        assert!(straight(&lifted), "{lifted:?}");
        assert_eq!(g.creature_stamp(target), Some(&stamp));
    }

    /// One ask of the safe-spot search: the point, the radius and the direction.
    type Ask = (Vec3, f32, Option<Vec2>);

    /// `plain_goal` over `row_of_blocks` with a search that records each ask and answers it by `answer`.
    fn plain_goal_asking(
        answer: &dyn Fn(Vec3, Option<Vec2>) -> Option<Vec3>,
        place: Vec3,
        creature: Vec2,
        band: (f32, f32),
    ) -> (Vec3, Vec<Ask>) {
        let asks = std::cell::RefCell::new(Vec::new());
        let search = |_: &WalkGrid, at: Vec3, radius: f32, toward: Option<Vec2>, _: &SafeProbe, _: Mover| {
            asks.borrow_mut().push((at, radius, toward));
            answer(at, toward)
        };
        let goal = plain_goal(
            &context(&search),
            &row_of_blocks(),
            &SafeProbe::default(),
            Mover::default(),
            place,
            creature,
            band,
        );
        (goal, asks.into_inner())
    }

    /// The test's area: a search with a direction (NearestFree 0x0073E7F0) finds the point one metre along it, one with none
    /// (GetSafeLocation 0x0073E370) finds nothing.
    fn only_toward(at: Vec3, toward: Option<Vec2>) -> Option<Vec3> {
        toward.map(|t| at + t.extend(0.0))
    }

    /// No spot anywhere.
    fn none_found(_: Vec3, _: Option<Vec2>) -> Option<Vec3> {
        None
    }

    /// `PlainApproachGoal` (0x007A31C0): the raw goal is the place plus the flat unit way to the creature times the distance
    /// (the least), at the place's own z (the difference's z zeroed, 0x007A31F9).
    #[test]
    fn plain_approach_goal_stands_off_toward_the_creature_at_the_places_height() {
        let place = Vec3::new(5.0, 5.0, 2.0);
        let (south, _) = plain_goal_asking(&none_found, place, Vec2::new(5.0, 1.0), (3.0, 2.0));
        assert_eq!(south, Vec3::new(5.0, 3.0, 2.0));
        let (east, _) = plain_goal_asking(&none_found, place, Vec2::new(9.0, 5.0), (4.0, 1.5));
        assert_eq!(east, Vec3::new(6.5, 5.0, 2.0));
        let (diagonal, _) = plain_goal_asking(&none_found, place, Vec2::new(8.0, 9.0), (6.0, 5.0));
        assert!(diagonal.xy().distance(Vec2::new(8.0, 9.0)) < 1e-5, "{diagonal:?}");
        assert_eq!(diagonal.z, 2.0);
    }

    /// A creature on the place (flat squared distance at most 1e-6, `Vector3::Normalized` 0x00451A30) is put off along +x.
    #[test]
    fn plain_approach_goal_puts_a_creature_on_the_place_off_along_x() {
        let place = Vec3::new(5.0, 5.0, 2.0);
        let (on, _) = plain_goal_asking(&none_found, place, place.xy(), (3.0, 2.0));
        assert_eq!(on, Vec3::new(7.0, 5.0, 2.0));
        let hair = (crate::math::NO_DIRECTION_SQUARED / 4.0).sqrt();
        let (near, _) = plain_goal_asking(&none_found, place, place.xy() + Vec2::new(0.0, hair), (3.0, 2.0));
        assert_eq!(near, Vec3::new(7.0, 5.0, 2.0));
    }

    /// The search radius is minimum - distance (most - least), at least 0.5 (`PLAIN_GOAL_RADIUS`, 0x00AE70F8), every ask.
    #[test]
    fn plain_approach_goal_searches_within_the_band_at_least_half_a_metre() {
        let place = Vec3::ZERO;
        let (_, wide) = plain_goal_asking(&none_found, place, Vec2::new(0.0, 10.0), (3.0, 1.0));
        assert!(!wide.is_empty() && wide.iter().all(|a| a.1 == 2.0), "{wide:?}");
        let (_, narrow) = plain_goal_asking(&none_found, place, Vec2::new(0.0, 10.0), (2.25, 2.0));
        assert!(
            !narrow.is_empty() && narrow.iter().all(|a| a.1 == PLAIN_GOAL_RADIUS),
            "{narrow:?}"
        );
        let (_, inverted) = plain_goal_asking(&none_found, place, Vec2::new(0.0, 10.0), (1.0, 3.0));
        assert!(
            !inverted.is_empty() && inverted.iter().all(|a| a.1 == PLAIN_GOAL_RADIUS),
            "{inverted:?}"
        );
    }

    /// First GetSafeLocation (0x0073E370) about the raw goal, no direction; a spot found is the goal and nothing more is asked.
    #[test]
    fn plain_approach_goal_takes_the_safe_spot_about_the_raw_goal() {
        let spot = Vec3::new(1.0, 2.5, 0.25);
        let found = move |_: Vec3, toward: Option<Vec2>| toward.is_none().then_some(spot);
        let (goal, asks) = plain_goal_asking(&found, Vec3::ZERO, Vec2::new(0.0, 1.0), (3.0, 2.0));
        assert_eq!(goal, spot);
        assert_eq!(asks, [(Vec3::new(0.0, 2.0, 0.0), 1.0, None)]);
    }

    /// No safe spot and the creature strictly nearer than the distance: NearestFree (0x0073E7F0) from the raw goal toward the
    /// creature, its spot the goal.
    #[test]
    fn plain_approach_goal_asks_toward_a_creature_nearer_than_the_least() {
        let place = Vec3::new(0.0, 0.0, 1.0);
        let (goal, asks) = plain_goal_asking(&only_toward, place, Vec2::new(0.0, 1.0), (3.0, 2.0));
        assert_eq!(goal, Vec3::new(0.0, 3.0, 1.0));
        let raw = Vec3::new(0.0, 2.0, 1.0);
        assert_eq!(asks, [(raw, 1.0, None), (raw, 1.0, Some(Vec2::new(0.0, 1.0)))]);
    }

    /// No safe spot and the creature strictly farther than the minimum: NearestFree from the raw goal away from the creature.
    #[test]
    fn plain_approach_goal_asks_away_from_a_creature_farther_than_the_most() {
        let place = Vec3::new(0.0, 0.0, 1.0);
        let (goal, asks) = plain_goal_asking(&only_toward, place, Vec2::new(0.0, 5.0), (3.0, 2.0));
        assert_eq!(goal, Vec3::new(0.0, 1.0, 1.0));
        let raw = Vec3::new(0.0, 2.0, 1.0);
        assert_eq!(asks, [(raw, 1.0, None), (raw, 1.0, Some(Vec2::new(0.0, -1.0)))]);
    }

    /// Within the band, its ends too (distance <= length <= minimum): no second search, the raw goal at the place's z; and a
    /// second search that finds nothing leaves the raw goal as well.
    #[test]
    fn plain_approach_goal_keeps_the_raw_goal_within_the_band_or_when_nothing_is_found() {
        let place = Vec3::new(0.0, 0.0, 1.0);
        let raw = Vec3::new(0.0, 2.0, 1.0);
        for length in [2.0, 2.5, 3.0] {
            let (goal, asks) = plain_goal_asking(&only_toward, place, Vec2::new(0.0, length), (3.0, 2.0));
            assert_eq!(goal, raw, "{length}");
            assert_eq!(asks, [(raw, 1.0, None)], "{length}");
        }
        for length in [1.0, 5.0] {
            let (goal, asks) = plain_goal_asking(&none_found, place, Vec2::new(0.0, length), (3.0, 2.0));
            assert_eq!(goal, raw, "{length}");
            assert_eq!(asks.len(), 2, "{length}");
        }
    }

    /// `MoveUpdate` 0x007A9130 answers 0 at its head in state 4 (0x007A9190): the walker that waits for a creature in its way
    /// neither searches nor walks nor counts its standing, as an approach's run (0x007AA7BA) or a move's.
    #[test]
    fn an_approach_waiting_for_a_creature_in_its_way_does_nothing() {
        let mut world = World::default();
        let mut walker = MovementController::<()>::default();
        let mut blocked = Blocked::Waiting(300);
        let mut approach = Approach::new(0.0, None);
        let here = Vec2::new(1.0, 1.0);
        for _ in 0..200 {
            let cx = MoveCx {
                object: 1,
                ms: 33.0,
                here,
                z: 0.0,
                world: &mut world,
                ctx: context(&nowhere),
                walker: &mut walker,
                strafes: false,
                blocked: &mut blocked,
                view: &|_, _, _| true,
                look_ahead: true,
                stop_left: 0.0,
            };
            // Standing for 6.6 s in combat with the counter running would have ended it with -4; waiting, it goes on.
            assert_eq!(walk(&mut approach, cx, Vec2::new(5.0, 5.0), true), Walk::Going(None));
        }
        assert!(
            !approach.stall.stood(here, 0.0, true, 4),
            "the standing count did not run"
        );
        assert!(approach.search.is_none() && approach.goal.is_none());
    }

    /// One move update of an approach's walk ([`walk`]) over `grid`, the creature standing at `here`.
    fn held_step(
        approach: &mut Approach,
        walker: &mut MovementController<()>,
        grid: &mut WalkGrid,
        world: &mut World,
        here: Vec2,
        goal: Vec2,
    ) -> Walk {
        let mut blocked = Blocked::default();
        crate::test_support::on_walk_grid(world, 1, grid, |world| {
            let cx = MoveCx {
                object: 1,
                ms: 33.0,
                here,
                z: 0.0,
                world,
                ctx: context(&nowhere),
                walker,
                strafes: false,
                blocked: &mut blocked,
                view: &|_, _, _| true,
                look_ahead: false,
                stop_left: 0.0,
            };
            walk(approach, cx, goal, false)
        })
    }

    /// A begun walk given a new goal over a detour (`walled`): the fresh call's 4 makes the waypoint it was walking to its
    /// whole path, twice (`HoldAtWaypoint` 0x00A62BC0, `FinishDirectPath` 0x00A62C30), with `held` the waypoint.
    fn held_walk() -> (Approach, MovementController<()>, WalkGrid, World, Vec2, Vec2, Vec3) {
        let mut g = walled(Some((8, 20)));
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
        let held = g.centre(5, 2);
        let mut world = World::default();
        let mut walker = MovementController::<()> {
            path: vec![a.extend(0.0), held, g.centre(5, 5)],
            next: 1,
            ..Default::default()
        };
        let mut approach = Approach::new(0.0, None);
        approach.begun = true;
        approach.goal = Some(b);
        approach.regoaled = true;
        let step = held_step(&mut approach, &mut walker, &mut g, &mut world, a, b);
        assert_eq!(step, Walk::Going(None), "the fresh call answers 4");
        (approach, walker, g, world, a, b, held)
    }

    /// `MovementPath::SetStart` (0x00A62990, from RequestPath 0x0073EDB1): a straight walk's path starts at the from point the
    /// call stored as the walk's start (+0x60), the goal last.
    #[test]
    fn set_start_0x00a62990_a_straight_paths_first_point_is_the_start() {
        let mut g = row_of_blocks();
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
        let mut search = None;
        match call(&mut g, &mut search, 0, a, b) {
            Answer::Path { points, done: true } => {
                assert_eq!(points.first().map(|p| p.xy()), Some(a));
                assert_eq!(points.last().map(|p| p.xy()), Some(b));
            }
            other => panic!("{other:?}"),
        }
    }

    /// `SetStart` (0x00A62990) is called only by the call that finds no search under way (0x0073ED4A); the later calls read
    /// the stored start back (+0x60, 0x0073EA80's `HasPathSearch` branch): a walker that has moved meanwhile still gets the
    /// path from the start the search was set with.
    #[test]
    fn set_start_0x00a62990_a_search_under_way_keeps_the_start_it_stored() {
        let mut g = walled(Some((8, 20)));
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
        let moved = g.centre(3, 2).xy();
        let mut search = None;
        assert_eq!(
            call(&mut g, &mut search, 0, a, b),
            Answer::Searching,
            "the setup's call"
        );
        match call(&mut g, &mut search, 0, moved, b) {
            Answer::Path { points, .. } => assert_eq!(points.first().map(|p| p.xy()), Some(a)),
            other => panic!("{other:?}"),
        }
    }

    /// `IsLongPath` (0x00A62E00) measures the stored start (+0x60, `SetStart` 0x00A62990) against the stored goal (+0x30) first:
    /// a path of two points a metre long that is still growing toward a goal ten metres off is long, so the walk runs; the same
    /// path ending on its goal is short.
    #[test]
    fn set_start_0x00a62990_the_stored_ends_make_a_growing_path_long() {
        let start = Vec3::ZERO;
        let path = [start, Vec3::new(1.0, 0.0, 0.0)];
        assert!(crate::game::performing::runs(
            true,
            false,
            start,
            Vec3::new(10.0, 0.0, 0.0),
            &path
        ));
        assert!(!crate::game::performing::runs(true, false, start, path[1], &path));
    }

    /// `MovementPath::SetGoal` (0x00A629C0, from RequestPath 0x0073EDC3): a straight walk's path ends on the to point the call
    /// stored as the walk's goal (+0x30, `MOVAPS` at 0x00A629D2).
    #[test]
    fn set_goal_0x00a629c0_a_straight_paths_last_point_is_the_goal() {
        let mut g = row_of_blocks();
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
        let mut search = None;
        match call(&mut g, &mut search, 0, a, b) {
            Answer::Path { points, done: true } => {
                assert_eq!(points.len(), 2, "the straight walk's two ends");
                assert_eq!(points.last().map(|p| p.xy()), Some(b));
            }
            other => panic!("{other:?}"),
        }
    }

    /// `SetGoal` (0x00A629C0) is called only by the call that finds no search under way (0x0073ED5C); the later calls read
    /// the stored goal back (+0x30): a to point that has moved meanwhile is not taken. Moved to a point the start walks to
    /// straight, the later call would answer the straight pair at once (`Direct` 0x00A626F0 of +0x60 and +0x30); it goes on
    /// with the detour to the stored goal instead, never a path ending on the moved point.
    #[test]
    fn set_goal_0x00a629c0_a_search_under_way_keeps_the_goal_it_stored() {
        let mut g = walled(Some((8, 20)));
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
        // On the start's side of the wall, in a straight line from it.
        let moved = g.centre(2, 5).xy();
        let mut search = None;
        assert_eq!(
            call(&mut g, &mut search, 0, a, b),
            Answer::Searching,
            "the setup's call"
        );
        for _ in 0..30 {
            match call(&mut g, &mut search, 0, a, moved) {
                Answer::Searching => {}
                Answer::Path { points, done } => {
                    assert_ne!(points.last().map(|p| p.xy()), Some(moved), "{points:?}");
                    if done {
                        assert_eq!(points.last().map(|p| p.xy()), Some(b));
                    }
                    return;
                }
                other => panic!("{other:?}"),
            }
        }
        panic!("no path in 30 calls");
    }

    /// `IsLongPath` (0x00A62E00) measures the stored start against the stored goal (+0x30, `SetGoal` 0x00A629C0; `MOVAPS` at
    /// 0x00A62E54), strictly over the limit (2 m): a two-point path of 1 m is short with its goal 2 m from its start and long
    /// with its goal 2.5 m off, whatever its last waypoint.
    #[test]
    fn set_goal_0x00a629c0_the_stored_goal_decides_a_short_paths_run() {
        let start = Vec3::ZERO;
        let path = [start, Vec3::new(1.0, 0.0, 0.0)];
        assert!(!crate::game::performing::runs(
            true,
            false,
            start,
            Vec3::new(2.0, 0.0, 0.0),
            &path
        ));
        assert!(crate::game::performing::runs(
            true,
            false,
            start,
            Vec3::new(2.5, 0.0, 0.0),
            &path
        ));
    }

    /// ChooseAwayGoal (0x007A5450) sets each free candidate as the goal (`SetGoal` at 0x007A5783) and `Direct` (0x00A626F0)
    /// tests the straight walk from the start (+0x60) to it (+0x30): a free candidate whose straight walk fails is not the
    /// away goal, and the one taken is one whose straight walk passed.
    #[test]
    fn set_goal_0x00a629c0_the_away_goal_is_a_candidate_direct_passes() {
        let (mover, target) = (Vec2::new(5.0, 0.0), Vec2::ZERO);
        let ahead = Vec2::new(4.0, 0.0);
        let direct = |p: Vec2| p.distance(ahead) > 0.01;
        let goal =
            crate::game::approach::away_goal::flee_goal(mover, target, 4.0, 0.5, &mut |n| n / 2, &|_, _| true, &direct)
                .expect("a candidate the straight walk reaches");
        assert!(direct(goal));
        assert!(
            goal.distance(ahead) > 0.01,
            "the first candidate, free, is barred: {goal:?}"
        );
        assert!((goal.distance(target) - 4.0).abs() < 1e-4);
        // The same fan with every straight walk passing takes the first candidate, straight away from the target.
        let first =
            crate::game::approach::away_goal::flee_goal(mover, target, 4.0, 0.5, &mut |n| n / 2, &|_, _| true, &|_| {
                true
            });
        assert!(first.is_some_and(|p| p.distance(ahead) < 1e-4), "{first:?}");
    }

    /// `MovementPath::Cancel` (0x00A62960): the held pair (+0x18 = 2) is walked while the search answers 4, and the first
    /// later call whose search is set up (the path object's byte 0, set by the setup at 0x00A4DD2F) drops the two
    /// (`RemoveWaypoints(0, 2)` at 0x00A62975) before its leg runs: the walker's path is the search's alone, from its start,
    /// never the held point twice in front of it.
    #[test]
    fn cancel_0x00a62960_drops_the_held_pair_on_the_call_the_path_comes() {
        let (mut approach, mut walker, mut g, mut world, a, b, held) = held_walk();
        let step = held_step(&mut approach, &mut walker, &mut g, &mut world, a, b);
        assert!(
            matches!(step, Walk::Going(Some(_))),
            "the path comes on the second call: {step:?}"
        );
        // A first leg's path may be its two ends alone: the search's start and the leg's end.
        assert!(walker.path.len() >= 2, "{:?}", walker.path);
        assert_eq!(walker.path[0].xy(), a, "the search's start first");
        assert!(
            !walker.path[..2].contains(&held),
            "the held pair is gone: {:?}",
            walker.path
        );
        assert_eq!(walker.next, 1);
    }

    /// Until the path comes the held pair stands: the fresh call's 4 leaves the walker going on to the waypoint it was
    /// walking to and no farther (`FinishDirectPath` 0x00A62C30 sets +0x18 to 2; Cancel, run on the later calls only,
    /// 0x007A92B2, has not acted).
    #[test]
    fn cancel_0x00a62960_leaves_the_held_pair_before_a_later_call() {
        let (_, walker, _, _, _, _, held) = held_walk();
        assert_eq!(walker.path, vec![held, held]);
        assert_eq!(walker.next, 1);
    }

    /// Cancel acts once (+0x18 back to 0 at 0x00A62983): the calls after the path came, the search growing it, cut nothing
    /// from its front (0x00A62967's test of the state 2 fails), the walker's start still first.
    #[test]
    fn cancel_0x00a62960_cuts_nothing_from_a_path_already_given() {
        let (mut approach, mut walker, mut g, mut world, a, b, _) = held_walk();
        held_step(&mut approach, &mut walker, &mut g, &mut world, a, b);
        assert!(approach.growing, "the search grows the path it gave");
        for _ in 0..3 {
            held_step(&mut approach, &mut walker, &mut g, &mut world, a, b);
            assert_eq!(
                walker.path.first().map(|p| p.xy()),
                Some(a),
                "the start first: {:?}",
                walker.path
            );
            assert!(walker.next >= 1, "the index not set back to 0");
        }
    }

    /// One move update of a begun walk with `path` and index `next`, given a new goal over the detour: the fresh call's 4.
    fn fresh_four(path: Vec<Vec3>, next: usize, begun: bool) -> MovementController<()> {
        let mut g = walled(Some((8, 20)));
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
        let mut world = World::default();
        let mut walker = MovementController::<()> {
            path,
            next,
            ..Default::default()
        };
        let mut approach = Approach::new(0.0, None);
        approach.begun = begun;
        approach.goal = Some(b);
        approach.regoaled = true;
        let step = held_step(&mut approach, &mut walker, &mut g, &mut world, a, b);
        assert_eq!(step, Walk::Going(None), "the fresh call answers 4");
        walker
    }

    /// `FinishDirectPath` (0x00A62C30), a waypoint held (+0x18 = 1): every waypoint of the old path is removed
    /// (`RemoveWaypoints(0, count)` at 0x00A62C5C) and the held point (+0x20) is added twice (0x00A62C67, 0x00A62C6F): the
    /// path is exactly the pair, the old path's other waypoints gone.
    #[test]
    fn finish_direct_path_0x00a62c30_makes_the_held_point_the_whole_path_twice() {
        let (_, walker, g, _, a, _, held) = held_walk();
        assert_eq!(walker.path, vec![held, held]);
        assert!(!walker.path.contains(&a.extend(0.0)));
        assert!(!walker.path.contains(&g.centre(5, 5)));
    }

    /// `FinishDirectPath` sets the follower's next waypoint to 1 (`SetNextWaypoint(1)` 0x00A625F0, at 0x00A62C78): the walker
    /// heads for the held point, the pair's second, whatever index it had (here 2 on a path of three).
    #[test]
    fn finish_direct_path_0x00a62c30_sets_the_next_waypoint_to_1() {
        let g = walled(Some((8, 20)));
        let held = g.centre(5, 5);
        let walker = fresh_four(vec![g.centre(2, 1), g.centre(5, 2), held], 2, true);
        assert_eq!(walker.path, vec![held, held]);
        assert_eq!(walker.next, 1);
    }

    /// The hold is used once (+0x18 = 2 at 0x00A62C7D): a later call that answers 4 again leaves the walker's path and
    /// index as they are, the held pair not made again.
    #[test]
    fn finish_direct_path_0x00a62c30_acts_once_per_hold() {
        let (mut approach, mut walker, mut g, mut world, a, b, _) = held_walk();
        let other = vec![g.centre(6, 6), g.centre(7, 7), g.centre(8, 6)];
        walker.path = other.clone();
        walker.next = 2;
        // A search set up afresh, so this later call answers 4 too.
        walker.search = None;
        let step = held_step(&mut approach, &mut walker, &mut g, &mut world, a, b);
        assert_eq!(step, Walk::Going(None), "the later call answers 4");
        assert_eq!(walker.path, other);
        assert_eq!(walker.next, 2);
    }

    /// Nothing held (+0x18 != 1, the JNZ at 0x00A62C37): a walk not yet begun holds no waypoint (`HoldAtWaypoint` is not
    /// called), so its 4 makes no pair: the walker keeps the empty path the search block's stop left it.
    #[test]
    fn finish_direct_path_0x00a62c30_holds_nothing_for_a_walk_not_begun() {
        let g = walled(Some((8, 20)));
        let walker = fresh_four(vec![g.centre(2, 1), g.centre(5, 2), g.centre(5, 5)], 1, false);
        assert!(walker.path.is_empty(), "{:?}", walker.path);
        assert_eq!(walker.next, 0);
    }

    /// A begun walker with no path holds nothing (`HoldAtWaypoint` 0x00A62BC0 sets +0x18 to 0 on an empty path), so
    /// `FinishDirectPath` leaves it with no path: it stands.
    #[test]
    fn finish_direct_path_0x00a62c30_leaves_an_empty_path_with_nothing_held() {
        let walker = fresh_four(Vec::new(), 0, true);
        assert!(walker.path.is_empty(), "{:?}", walker.path);
        assert_eq!(walker.next, 0);
    }

    /// The pair is made whatever is left of the old path: the search block's stop cleared it (0x006A9430) before the call,
    /// and the count is 0 on an empty waypoint array (0x00A62C41), the two still added. A walked path (its index past the
    /// end) holds its last waypoint (`HoldAtWaypoint` 0x00A62BC0), which becomes the pair.
    #[test]
    fn finish_direct_path_0x00a62c30_makes_the_pair_from_a_walked_path() {
        let g = walled(Some((8, 20)));
        let last = g.centre(5, 5);
        let walker = fresh_four(vec![g.centre(2, 1), g.centre(5, 2), last], 3, true);
        assert_eq!(walker.path, vec![last, last]);
        assert_eq!(walker.next, 1);
    }

    /// One `walk` update of a walker standing at `here` over `grid`, out of the way of every creature.
    fn walk_once(
        approach: &mut Approach,
        world: &mut World,
        grid: Option<&mut WalkGrid>,
        walker: &mut MovementController<()>,
        blocked: &mut Blocked,
        here: Vec2,
        goal: Vec2,
    ) -> Walk {
        let mut step = |world: &mut World| {
            let cx = MoveCx {
                object: 1,
                ms: 33.0,
                here,
                z: 0.0,
                world,
                ctx: context(&nowhere),
                walker,
                strafes: false,
                blocked,
                view: &|_, _, _| true,
                look_ahead: false,
                stop_left: 0.0,
            };
            walk(approach, cx, goal, false)
        };
        match grid {
            Some(grid) => crate::test_support::on_walk_grid(world, 1, grid, step),
            None => step(world),
        }
    }

    /// `MoveUpdate` 0x007A9130: RequestPath's 4 (the search under way, 0x007A9437-0x007A947D) answers 0 and walks nothing;
    /// the search is kept for the next update's call.
    #[test]
    fn move_update_a_search_under_way_walks_nothing_and_asks_again() {
        let mut g = walled(Some((8, 20)));
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
        let (mut world, mut walker, mut blocked) = (
            World::default(),
            MovementController::<()>::default(),
            Blocked::default(),
        );
        let mut approach = Approach::new(0.0, None);
        let first = walk_once(&mut approach, &mut world, Some(&mut g), &mut walker, &mut blocked, a, b);
        assert_eq!(first, Walk::Going(None));
        assert!(walker.path.is_empty(), "no path walked on a 4");
        assert_eq!(approach.search, Some((b, 1)), "the search is kept");
        let second = walk_once(&mut approach, &mut world, Some(&mut g), &mut walker, &mut blocked, a, b);
        assert!(
            matches!(second, Walk::Going(Some(_))),
            "the next call gives the path: {second:?}"
        );
        assert!(walker.path.len() >= 2);
    }

    /// `MoveUpdate` 0x007A9130: no path (RequestPath's 5 or 8, 0x007A9310-0x007A931C) stops the walker and fails the walk
    /// with -4 (0x007A9880).
    #[test]
    fn move_update_no_path_fails_the_walk_with_minus_four() {
        let (mut world, mut walker, mut blocked) = (
            World::default(),
            MovementController::<()>::default(),
            Blocked::default(),
        );
        let mut approach = Approach::new(0.0, None);
        let ended = walk_once(
            &mut approach,
            &mut world,
            None,
            &mut walker,
            &mut blocked,
            Vec2::ZERO,
            Vec2::new(5.0, 0.0),
        );
        assert_eq!(ended, Walk::Ended(-4));
    }

    /// `MoveUpdate` 0x007A9130: a barred path (RequestPath's 6, 0x007A9336-0x007A934F) completes the walk with -9
    /// (`PATH_ACTION_REQUIRED`), not -4, the blocker noted.
    #[test]
    fn move_update_a_barred_path_ends_with_path_action_required() {
        let mut g = walled(Some((7, 0)));
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
        let (mut world, mut walker, mut blocked) = (
            World::default(),
            MovementController::<()>::default(),
            Blocked::default(),
        );
        let mut approach = Approach::new(0.0, None);
        let ended = (0..20).find_map(|_| {
            match walk_once(&mut approach, &mut world, Some(&mut g), &mut walker, &mut blocked, a, b) {
                Walk::Ended(status) => Some(status),
                Walk::Going(_) => None,
            }
        });
        assert_eq!(ended, Some(crate::game::commands::PATH_ACTION_REQUIRED));
        assert!(world.path_blockers.contains_key(&1));
    }

    /// `MoveUpdate`'s search block (0x007A9240-0x007A9262): flag 3 (a goal chosen) runs it and restarts the standing count
    /// (integer 1 = 0, flag 8 = 1); state 2 runs it without the restart (`*this != 2`, 0x007A924C); neither only cancels.
    #[test]
    fn move_update_a_chosen_goal_restarts_the_standing_count_unless_a_repath() {
        let chosen = search_block(true, false);
        assert!(chosen.settles && chosen.restarts);
        let both = search_block(true, true);
        assert!(both.settles && !both.restarts, "state 2 skips the restart");
        let repath = search_block(false, true);
        assert!(repath.settles && !repath.restarts);
        let neither = search_block(false, false);
        assert!(!neither.settles && !neither.restarts);
    }

    /// `MoveUpdate` 0x007A9763-0x007A9780: within the band (`WithinBand` 0x007A3090, float 2 + 0.05 about vector 1) the
    /// walk stops and answers 1, whatever the path; outside it goes on.
    #[test]
    fn move_update_within_the_band_arrives() {
        let band = crate::game::approach::Band::ranged(Vec2::new(10.0, 0.0), 3.0, 1.0);
        assert!(band.holds(Vec2::new(12.0, 0.0)), "2 m off a float 2 of 2");
        assert!(band.holds(Vec2::new(12.04, 0.0)), "within the 0.05");
        assert!(!band.holds(Vec2::new(12.1, 0.0)));
        let (arrived, float2, gave_up) =
            crate::game::combat::attack::reach::ranged_run(band.holds(Vec2::new(12.0, 0.0)), true, band.float2, 1.0);
        assert!(arrived && !gave_up);
        assert_eq!(float2, band.float2);
    }

    /// `MoveUpdate` 0x007A96FB-0x007A9737: within the band, a sight needed (flag 7) and none, float 2 is cut by 1 and the walk
    /// goes on while float 2 - 1 is above both personal spaces.
    #[test]
    fn move_update_no_sight_cuts_float_two_by_one() {
        assert_eq!(
            crate::game::combat::attack::reach::ranged_run(true, false, 5.0, 1.0),
            (false, 4.0, false)
        );
        assert_eq!(
            crate::game::combat::attack::reach::ranged_run(true, false, 2.5, 1.0),
            (false, 1.5, false)
        );
        // Outside the band the sight is not asked and float 2 stays.
        assert_eq!(
            crate::game::combat::attack::reach::ranged_run(false, false, 5.0, 1.0),
            (false, 5.0, false)
        );
    }

    /// `MoveUpdate` 0x007A971C-0x007A973E: float 2 - 1 at most both personal spaces (`PersonalSpaces` 0x00695320), or not
    /// ordered with them, gives the walk up (-6, made 1 by bit 4 at 0x007A9763), float 2 uncut.
    #[test]
    fn move_update_no_sight_at_the_personal_spaces_gives_up() {
        assert_eq!(
            crate::game::combat::attack::reach::ranged_run(true, false, 2.0, 1.0),
            (false, 2.0, true),
            "the cut equal to the spaces"
        );
        assert_eq!(
            crate::game::combat::attack::reach::ranged_run(true, false, 1.5, 1.0),
            (false, 1.5, true)
        );
        let (arrived, _, gave_up) = crate::game::combat::attack::reach::ranged_run(true, false, f32::NAN, 1.0);
        assert!(!arrived && gave_up, "a NaN compare jumps to -6");
    }

    /// `MoveUpdate`: within the band with the sight seen, the walk arrives (1).
    #[test]
    fn move_update_within_the_band_with_a_sight_arrives() {
        assert_eq!(
            crate::game::combat::attack::reach::ranged_run(true, true, 5.0, 1.0),
            (true, 5.0, false)
        );
        assert_eq!(
            crate::game::combat::attack::reach::ranged_run(true, true, 1.0, 1.0),
            (true, 1.0, false),
            "no cut where seen"
        );
    }

    /// A stall armed by its first update, then `n` standing updates of `ms` each: the update it fails on, if any.
    fn stands_until(ms: f32, quick: bool, ai_level: i32, n: usize) -> Option<usize> {
        let mut stall = crate::game::combat::melee_ring::Stall::default();
        let here = Vec2::new(3.0, 3.0);
        assert!(!stall.stood(here, ms, quick, ai_level), "the first update is a step");
        (1..=n).find(|_| stall.stood(here, ms, quick, ai_level))
    }

    /// `MoveUpdate` 0x007A97BD, 0x007A9853-0x007A9864: a step of 2 cm or more (0.0004 squared) from the last update's place
    /// arms the count and zeroes it.
    #[test]
    fn move_update_a_step_zeroes_the_standing_count() {
        let mut stall = crate::game::combat::melee_ring::Stall::default();
        let mut here = Vec2::ZERO;
        assert!(!stall.stood(here, 100.0, true, 4));
        for _ in 0..9 {
            assert!(!stall.stood(here, 100.0, true, 4));
        }
        // 900 ms stood; a 3 cm step starts the count again.
        here.x += 0.03;
        assert!(!stall.stood(here, 100.0, true, 4));
        for _ in 0..10 {
            assert!(!stall.stood(here, 100.0, true, 4), "1000 ms is not past the limit");
        }
        assert!(stall.stood(here, 100.0, true, 4), "1100 ms is");
        // A 1 cm step (0.0001 squared) is standing.
        let mut short = crate::game::combat::melee_ring::Stall::default();
        let mut at = Vec2::ZERO;
        assert!(!short.stood(at, 100.0, true, 4));
        let failed = (0..20).find(|_| {
            at.x += 0.01;
            short.stood(at, 100.0, true, 4)
        });
        assert_eq!(failed, Some(10), "the 11th short step passes 1000 ms");
    }

    /// `MoveUpdate` 0x007A97D1-0x007A984C: standing, armed, AI level above 1 and the update under 300 ms, the update's ms add
    /// up; past 1000 ms (`s_standingLimitMs` 0x00C0F6C8, combat state and byte +0xCFC both set) the walk fails with -4.
    #[test]
    fn move_update_standing_past_the_limit_fails() {
        assert_eq!(stands_until(100.0, true, 4, 30), Some(11), "1100 ms > 1000");
        assert_eq!(stands_until(250.0, true, 2, 30), Some(5), "1250 ms > 1000");
    }

    /// `MoveUpdate` 0x007A981B-0x007A9830: out of combat or without byte +0xCFC, the limit is doubled (2000 ms).
    #[test]
    fn move_update_the_standing_limit_is_doubled_unless_quick() {
        assert_eq!(stands_until(100.0, false, 4, 30), Some(21), "2100 ms > 2000");
    }

    /// `MoveUpdate` 0x007A97DA: at AI level 0 or 1 the count never runs.
    #[test]
    fn move_update_low_ai_levels_never_stand_too_long() {
        assert_eq!(stands_until(100.0, true, 1, 200), None);
        assert_eq!(stands_until(100.0, true, 0, 200), None);
    }

    /// `MoveUpdate` 0x007A97EF: an update of 300 ms or more adds nothing; one of 299 does.
    #[test]
    fn move_update_long_updates_add_nothing_to_the_standing_count() {
        assert_eq!(stands_until(300.0, true, 4, 200), None);
        assert_eq!(stands_until(299.0, true, 4, 200), Some(4), "1196 ms > 1000");
    }

    /// A walker on the second waypoint of a path from `from` to `to`.
    fn walking(from: Vec2, to: Vec2) -> MovementController<()> {
        MovementController::<()> {
            path: vec![from.extend(0.0), to.extend(0.0)],
            next: 1,
            ..Default::default()
        }
    }

    /// An approach whose first run is over, walking to `goal`.
    fn begun(goal: Vec2) -> Approach {
        Approach {
            begun: true,
            goal: Some(goal),
            ..Approach::new(0.0, None)
        }
    }

    /// `MoveUpdate` 0x007A9130 (0x007A9219-0x007A923A): the search block runs on the first run (flag 0 clear), with a search
    /// under way (flag 4), with a goal chosen this update (flag 3) or in state 2. A begun walk on its path with none of these
    /// goes straight to the walk part and searches nothing. With no grid every search answers no path, -4.
    #[test]
    fn move_update_searches_only_on_the_first_run_a_search_a_new_goal_or_a_repath() {
        let (here, goal) = (Vec2::new(1.0, 1.0), Vec2::new(5.0, 5.0));
        let run = |approach: &mut Approach, mut blocked: Blocked| {
            let mut world = World::default();
            let mut walker = walking(here, goal);
            walk_once(approach, &mut world, None, &mut walker, &mut blocked, here, goal)
        };
        assert_eq!(run(&mut Approach::new(0.0, None), Blocked::Clear), Walk::Ended(-4));
        assert_eq!(run(&mut begun(goal), Blocked::Clear), Walk::Going(None));
        let mut searching = begun(goal);
        searching.search = Some((goal, 1));
        assert_eq!(run(&mut searching, Blocked::Clear), Walk::Ended(-4));
        let mut chosen = begun(goal);
        chosen.regoaled = true;
        assert_eq!(run(&mut chosen, Blocked::Clear), Walk::Ended(-4));
        assert_eq!(run(&mut begun(goal), Blocked::Repath), Walk::Ended(-4));
    }

    /// 0x007A9240-0x007A92A7, the search then answering 4: a fresh search (flag 3) asks the controller's stop only of a walk
    /// not yet begun (`StopMovement(!flag 0)`, 0x007A9288), its path dropped; a begun walk keeps moving, to the waypoint it
    /// held and no farther (`HoldAtWaypoint` 0x007A926E, `FinishDirectPath` 0x007A944E). The blocked state settles as state 3
    /// for [`crate::ai::in_way::SETTLE_MS`] (0x007A92A1).
    #[test]
    fn move_update_a_fresh_search_stops_only_a_walk_not_begun_and_settles() {
        for first_run_over in [false, true] {
            let mut g = walled(Some((8, 20)));
            let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
            let held = Vec2::new(a.x, a.y + 0.5);
            let mut world = World::default();
            let mut walker = walking(a, held);
            walker.motion = crate::ai::movement::Motion::Moving;
            let mut blocked = Blocked::Clear;
            let mut approach = Approach {
                begun: first_run_over,
                regoaled: true,
                ..Approach::new(0.0, None)
            };
            let answer = walk_once(&mut approach, &mut world, Some(&mut g), &mut walker, &mut blocked, a, b);
            assert_eq!(answer, Walk::Going(None), "the search answers 4");
            if first_run_over {
                assert_eq!(walker.path, vec![held.extend(0.0), held.extend(0.0)]);
                assert_eq!(walker.next, 1);
                assert_eq!(walker.motion, crate::ai::movement::Motion::Moving);
            } else {
                assert!(walker.path.is_empty(), "the path dropped");
                assert_eq!(walker.motion, crate::ai::movement::Motion::Stopping);
            }
            assert_eq!(blocked, Blocked::Settling(crate::ai::in_way::SETTLE_MS));
        }
    }

    /// 0x007A9460-0x007A946B: a search answering 4 makes the creature's place vector 2, so the next walk part counts a walker
    /// that has not moved at once: with the count armed by the chosen goal (0x007A925E), four updates of 299 ms pass the
    /// 1,000 ms limit, where a vector 2 left as it was would spend the first of them as a step.
    #[test]
    fn move_update_an_answer_4_keeps_the_place_as_vector_2() {
        let mut g = walled(Some((8, 20)));
        let (a, b) = (g.centre(2, 1).xy(), g.centre(2, 23).xy());
        let (mut world, mut walker, mut blocked) = (
            World::default(),
            MovementController::<()>::default(),
            Blocked::default(),
        );
        let mut approach = Approach::new(0.0, None);
        let answer = walk_once(&mut approach, &mut world, Some(&mut g), &mut walker, &mut blocked, a, b);
        assert_eq!(answer, Walk::Going(None));
        assert!(approach.search.is_some(), "the search goes on");
        let stood: Vec<bool> = (0..4).map(|_| approach.stall.stood(a, 299.0, true, 4)).collect();
        assert_eq!(stood, [false, false, false, true]);
    }
}
