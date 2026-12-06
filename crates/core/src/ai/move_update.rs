//! The move update's path search (`CSSubActionHandler::MoveUpdate` 0x007A9130 and its callees): the mover a creature
//! is, one RequestPath call over the walk grid with the mover's stamp lifted about it, a plain approach's goal, and an
//! approach's walk (the move update as `ApproachMelee` 0x007AA560, `ApproachRanged` 0x007AA200 and `MoveToLocation`
//! 0x007A99B0 run it for an attack's or an ability's approach, [`walk`]). What it asks of the area beyond the grid (the
//! physics scene's rays and heights, the safe-spot search's sphere, the camera's focus) is the host's, given as a
//! [`PathContext`].

use crate::ai::in_way;
use crate::ai::in_way::Blocked;
use crate::ai::movement;
use crate::ai::movement::creature_stamps::is_ghost;
use crate::ai::movement::movement_controller::MovementController;
use crate::ai::movement::search_block;
use crate::ai::pathfinding::CreatureStamp;
use crate::ai::pathfinding::Mover;
use crate::ai::pathfinding::area_grids::PathfinderMover;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::ai::pathfinding::placement::Scene;
use crate::ai::pathfinding::request_path::Answer;
use crate::ai::pathfinding::request_path::PathSearch;
use crate::ai::strafe;
use crate::game::Game;
use crate::game::approach::{Approach, TIMEOUT, decides_run_or_walk, fighting, is_in_combat, quick_stall};
use crate::game::combat::attack::reach;
use crate::game::performing::runs;
use crate::math::{Vec2, Vec3};
use crate::world::game::Data;
use crate::world::objects::placeables;
use crate::world::placement;
use crate::world::{World, placement::SafeProbe};

/// The area's safe-spot search the goal's choice asks (`CCArea::GetSafeLocation` 0x0073E370 with reachable 0, or, with
/// a direction, `CCArea::NearestFree` 0x0073E7F0 toward it): over the grid, about a point within a radius, for a probe
/// (the mover's radius its [`SafeProbe::half`]); none where nothing is safe.
pub type SafeSpot<'a> = &'a dyn Fn(&WalkGrid, Vec3, f32, Option<Vec2>, &SafeProbe) -> Option<Vec3>;

/// What a move update asks of the area beyond the walk grid, the world and the tables: the physics scene, the camera
/// rig's focus and the safe-spot search.
#[derive(Clone, Copy)]
pub struct PathContext<'a> {
    /// The physics scene's answers (`GroundHeight`, the rays), none where the level has no collision.
    pub scene: Option<&'a dyn Scene>,
    /// The camera rig's focus, which with a creature's model level gives a call's far-goal byte.
    pub focus: Option<Vec3>,
    pub safe_spot: SafeSpot<'a>,
}

/// The pathfinder's mover for a creature: its size is the creature's personal space (apr_base's PerSpace by its
/// appearance, [`crate::game::combat::attack::reach::per_space_of`]: the exe's vslot 0x9C, DAOLib's dev/PATHFINDING.md
/// section 2), whether it is wide follows from it (`Mover::is_wide`, section 12), its class is the ghost flag
/// (`creature+0xC90`: which of the creature stamps it minds), and its budget the search limit of its AI level
/// ([`crate::game::approach::search_limit`]).
pub fn mover_of(world: &World, tables: &dyn Data, object: u32) -> Mover {
    Mover {
        size: reach::per_space_of(tables, world.model_state(object).map_or(0, |m| m.appearance)),
        class: u8::from(is_ghost(world, object)),
        budget: Some(crate::game::approach::search_limit(crate::ai::ai_level::ai_level(
            world, object,
        ))),
    }
}

/// One RequestPath call's creature and ends.
#[derive(Clone, Copy, Debug)]
pub struct PathCall {
    pub object: u32,
    /// The walker's next waypoint along the path the last call gave it (the path's +0x88), which the search's smoothing
    /// works just ahead of.
    pub follower: usize,
    /// The creature's model level of detail as its controller keeps it (`MovementController::model_lod`), which with
    /// the camera's focus gives the far-goal byte of each call ([`crate::game::approach::goal_far_from_camera_focus`],
    /// `MovementPath::Step` 0x00A62640).
    pub level: Option<i32>,
    pub from: Vec2,
    pub to: Vec2,
}

/// One RequestPath call (`CCObject::RequestPath` 0x0073EA80, [`WalkGrid::request`]) for a creature, its search kept in
/// `search` (the controller's, or a path slot's) between calls: the mover's own stamp lifted in place before the call
/// and put back after, whatever the answer (`LiftObstacle` 0x00A627D0 at 0x0073ED63, `PlaceObstacle` 0x006A3BC0 at
/// 0x0073EF7B), so the search reads the live grid without it. A start that was not free and was moved by NearestFree
/// puts the creature there, as SetPosition does (told as a teleport, [`World::mark_placed`]; its drawing follows its
/// place); a 6 notes the creature's PathBlocker.
///
/// The walk-to target's stamp is lifted and put back with the mover's (0x0073ED68-0x0073ED87, 0x0073EF80-0x0073EF98):
/// the creature whose id the path object holds at +0x94, which the move update writes from its data's object 0 before
/// the call when that is not -1 (0x007A92BB-0x007A92DA) and `MovementPath::Reset` (0x00A628CB) zeroes on a fresh
/// search. That object 0 is the command's first object wherever a walk has one, and none otherwise, as the commands
/// build their sub-actions: sub-action 4 and 15 of an attack (`Commands::AttackStart` 0x00742FD0, the command's object
/// 0), of a use (`Commands::UseObjectStart` 0x00745920) and of an ability on an object (`Commands::UseAbilityStart`
/// 0x00743F50); 15 of a move to an object, a conversation or an interaction (`CCObject::AddApproachRangedSubAction`
/// 0x007A1BD0, its target); none for sub-action 14 (`CCObject::AddMoveToLocationSubAction` 0x007A1B00 sets a vector
/// alone: a move to a place, an ability on the ground, a talk to or an interaction with a placeable, whose target is no
/// creature anyway) or 52. Only a creature's stamp is lifted (`GetCreatureById` at 0x0073ED75), so the command's first
/// object, where it is a creature, is the target lifted.
///
/// The grid is the one of the creature's area (`AreaGridMap::Find` 0x00A486A0 with its +0x254); a creature in an area
/// with no grid has no path.
pub fn request_path(
    world: &mut World,
    tables: &dyn Data,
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
    let mover = mover_of(world, tables, object);
    // RequestPath leaves the creature's class and personal space in the pathfinder (daodecomp `CCObjectPath.cpp:63-64`)
    // unless its path has answered 1 (the return before them).
    if !search.as_ref().is_some_and(PathSearch::found) {
        world.set_pathfinder_mover(PathfinderMover {
            size: mover.size,
            class: mover.class,
        });
    }
    if world.walk_grid_of(object).is_none() {
        return Answer::NoPath;
    }
    // The time slice's profile names this call's part of the creature's update, and the stamp's lift and its putting
    // back apart.
    let _search = world.slice().time_part(object, "search");
    // The creature's note of a barred path is made afresh by each search (0x00A476B0).
    world.remove_path_blocker(object);
    // The path's walk target (+0x94) as the move update leaves it before the call: zeroed with the path's `Reset` where
    // the walk settles a new search (0x00A628CB), then written from the sub-action's object 0 where that is not invalid
    // (0x007A92BB-0x007A92DA), a creature or not. It stays through the walk's stop.
    let walked_to = world
        .orders(object)
        .and_then(|o| o.current.as_ref())
        .and_then(|c| c.objects.first().copied())
        .filter(|&t| t != crate::scripting::value::OBJECT_INVALID);
    match walked_to {
        Some(to) => {
            world.insert_path_target(object, to);
        }
        None if !search.as_ref().is_some_and(PathSearch::under_way) => {
            world.remove_path_target(object);
        }
        None => {}
    }
    // RequestPath lifts the stamp of `GetCreatureById(path->targetId)` beside the mover's (daodecomp
    // `CCObjectPath.cpp:106-108`): the walk target just written, which a search under way keeps whatever the order now
    // holds.
    let target = world.path_target(object).filter(|&t| {
        t != object
            && world
                .get(t)
                .is_some_and(|t| t.kind == crate::world::state::object::ObjectType::Creature)
    });
    let lift = world.slice().time_part(object, "lift");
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
    // The rays of RequestPath's end repairs (NearestFree, FanSearch: IsLocationSafe 0x0073DE70) count the other
    // creatures' controllers: the probe is made only for a call that repairs an end.
    let repairs = world
        .walk_grid_of(object)
        .is_some_and(|grid| grid.ends_need_rays(search, from, to, mover));
    let probe = repairs.then(|| placement::safe_probe(world, tables, object, false));
    let request = world.with_walk_grid_and_random(object, |grid, random| {
        Some(grid?.request(
            search,
            from,
            to,
            mover,
            Some(follower),
            &|goal| crate::game::approach::goal_far_from_camera_focus(level.unwrap_or(-1), goal.extend(0.0), ctx.focus),
            ctx.scene,
            probe.as_ref(),
            random,
        ))
    });
    let Some(request) = request else {
        return Answer::NoPath;
    };
    // A stepped search leaves the path's radius as the pathfinder's size (`Pathfinding::World::StepPath` 0x00A467A0).
    if request.stepped {
        world.set_pathfinder_mover(PathfinderMover {
            size: mover.stamp_radius(),
            class: mover.class,
        });
    }
    let lift = world.slice().time_part(object, "lift");
    if let Some(grid) = world.walk_grid_of_mut(object) {
        for (id, stamp) in lifted {
            // `creature->PlaceObstacle()` (0x006A3BC0, daodecomp `CCObjectPath.cpp:149`) stamps the mover where it
            // stands then: at the start NearestFree moved it to (`SetPosition`, `CCObjectPath.cpp:101`), not where it
            // was lifted.
            let stamp = match request.moved_start {
                Some(start) if id == object => CreatureStamp {
                    position: start,
                    ..stamp
                },
                _ => stamp,
            };
            grid.place_creature(id, stamp);
        }
    }
    drop(lift);
    let ground = |world: &World, at: Vec2| world.walk_grid_of(object).map_or(0.0, |grid| grid.cell_height(at));
    if let Some(start) = request.moved_start {
        let z = ground(world, start);
        if let Some(o) = world.place_mut(object) {
            o.position = start.extend(z);
        }
        world.mark_placed(object);
    }
    if let Answer::Barred(barred) = request.answer {
        // Answer 6: no path; the creature's PathBlocker names the placeable over the barred cell, the object
        // COMMAND_COMPLETE (-9) then carries. The barred position is the cell's `CellPosition` (0x00A4D708, no trace),
        // its z the cell's height (0x00A49BC9).
        let z = ground(world, barred);
        let blocker = path_blocker(world, tables, object, barred.extend(z));
        world.insert_path_blocker(object, blocker);
    }
    request.answer
}

/// How near a placeable must be to a barred position for `CCCreature::PathBlocker` to test it, squared: the double at
/// 0x00B0F858 (25, 5 m), compared at 0x006A7EDA.
const PATH_BLOCKER_REACH_SQUARED: f64 = 25.0;

/// `CCCreature::PathBlocker` (0x006A7E10): the placeable barring a creature's path at `barred` (the path's barred
/// position, `Pathfinding::Path::GetBarredPosition` 0x00A476B0). The creature's area's objects are walked in its list's
/// order (+0x690, [`crate::world::World::objects_by_x`]); the first placeable (`GetPlaceableById` 0x005D5B40) within 5
/// m of the position (in x, y and z: the squares summed on the x87 stack and stored as a float, 0x006A7ED2, then at
/// most 25, 0x006A7EE5) whose patch covers it (`CCPlaceable::Covers` 0x0074DC40,
/// [`crate::world::objects::placeables::covers`]) is the answer, its id (+0x4). `OBJECT_INVALID` where the creature has
/// no area (0x006A7E2F) or no placeable is found.
pub fn path_blocker(world: &World, tables: &dyn Data, object: u32, barred: Vec3) -> u32 {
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
                .zip(world.place(id))
                .zip(world.model_state(id))
                .map(|((p, at), model)| (p, at, model))
        })
        .find(|(p, at, model)| {
            // SUBPS of the placeable's place from the position (0x006A7EAE), the products and sums on the x87 stack.
            let (dx, dy, dz) = (
                f64::from(barred.x - at.position.x),
                f64::from(barred.y - at.position.y),
                f64::from(barred.z - at.position.z),
            );
            let squared = ((dx * dx + dy * dy) + dz * dz) as f32;
            // A NaN is unordered and fails (the JP at 0x006A7EE5).
            f64::from(squared) <= PATH_BLOCKER_REACH_SQUARED
                && placeables::covers(Some(tables), world.placeable(p.id), at, model, barred.xy())
        })
        .map_or(crate::scripting::value::OBJECT_INVALID, |(p, ..)| p.id)
}

/// The radius `PlainApproachGoal` searches about its point at least: the double 0.5 at 0x00AE70F8 (loaded at
/// 0x007A3285).
pub const PLAIN_GOAL_RADIUS: f32 = 0.5;

/// The goal of a plain approach (`PlainApproachGoal` 0x007A31C0, from `SetApproachGoal` 0x007A6CA0 with float 1 as the
/// distance and float 0 as the minimum): the place plus the unit vector from it to the creature, in the plane, times
/// `least`; made safe by GetSafeLocation about it within max(most - least, 0.5) (reachable 0, creature check 0);
/// failing, NearestFree toward the creature where it is nearer the place than `least`, away from it where it is farther
/// than `most`, else the point as it is. `range` is (most, least).
pub fn plain_goal(
    ctx: &PathContext<'_>,
    grid: &WalkGrid,
    probe: &SafeProbe,
    place: Vec3,
    creature: Vec2,
    (most, least): (f32, f32),
) -> Vec3 {
    let away = creature - place.xy();
    let length = away.length();
    // `Vector3::Normalized` (0x00451A30, from 0x007A31FE) answers (1, 0, 0) for a vector under 1e-6 squared: a creature
    // on the place is put off along +x.
    let direction = if away.length_squared() < crate::math::NO_DIRECTION_SQUARED {
        Vec2::X
    } else {
        away.normalized()
    };
    let raw = place.xy() + direction * least;
    let radius = (most - least).max(PLAIN_GOAL_RADIUS);
    let ask = |toward: Option<Vec2>| (ctx.safe_spot)(grid, raw.extend(place.z), radius, toward, probe);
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
pub struct MoveCx<'a, 'g, N> {
    pub object: u32,
    /// The frame's milliseconds, the creature's own.
    pub ms: f32,
    pub here: Vec2,
    /// The creature's height (the in-the-way probe is 3-D).
    pub z: f32,
    /// The game the walk runs in: a creature pushed aside from the walker's way is given a command whose event its
    /// script receives at once (`QueueCommand` 0x0073CD10).
    pub game: &'a mut Game<'g>,
    pub ctx: PathContext<'a>,
    pub walker: &'a mut MovementController<N>,
    /// Whether the creature has the combat movement tree's strafe leaves: only such a one takes a move target.
    pub strafes: bool,
    /// The creature's blocked state (`[creature+0xA40]`'s +0), the move update's creature-in-the-way reaction's.
    pub blocked: &'a mut Blocked,
    /// Whether a creature's room is seen from another's (the in-the-way candidates' room mask).
    pub view: &'a dyn Fn(&World, u32, u32) -> bool,
    /// An `ApproachMelee` (sub-action 4) to a creature: a moved goal first cuts the path (`LookAheadApproach`, in
    /// [`walk`]).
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
/// the goal has moved ([`crate::game::approach::Approach::goal_chosen`]), the walk is over or a search is under way,
/// and the standing counter (-4). `flag` is the sub-action's flag 1 ([`crate::game::performing::run_flag`]'s account),
/// deciding run or walk where the walk starts (#277; the update decides again where the path's next waypoint index is 0
/// or the controller is not moving, 0x007A935F: `MovementPath::NextWaypoint` 0x00A625E0 answers the follower's index
/// +0x88, and `MovementController::IsMoving` 0x00A630E0 is, for a controller that is on, the state not idle or, drawn,
/// the anim controller not yet faded: [`crate::ai::movement::movement_controller::MovementController::is_moving`]).
pub fn walk<N>(approach: &mut Approach, cx: MoveCx<'_, '_, N>, goal: Vec2, flag: bool) -> Walk {
    if approach.timed_out() {
        return Walk::Ended(TIMEOUT);
    }
    // The approach's walk is the move update `CSSubActionHandler::MoveUpdate` 0x007A9130, which `ApproachMelee`
    // 0x007AA560 calls each run as `MoveUpdate(creature, data, 0.05, 7)` (0x007AA7BA; the other approaches'
    // sub-actions, 15 and 4, the same), so the creature-in-the-way reaction below is the update's own part, not an
    // addition of the approach's. Waiting for a creature in its way (state 4, `*this == 4`): the update answers 0 at
    // its head (0x007A9190), no search, no walk, no standing count; the creature's tick dropped its path (0x006A2A20).
    if matches!(*cx.blocked, Blocked::Waiting(_)) {
        return Walk::Going(None);
    }
    // A goal chosen again this update (a ranged approach's) is searched whatever it moved by; so is one whose wait for
    // a creature in its way has run out (state 2: the move update's search block is forced like flag 3's, 0x007A9190).
    let repath = *cx.blocked == Blocked::Repath;
    // Flag 3: the goal was chosen this update (SetApproachGoal 0x007A6CA0: the first run's, a ranged approach's and a
    // moved target's, ApproachGoalMoved 0x007A50F0); the update's search block runs with it or with state 2
    // (0x007A9190, 0x007A9240).
    let mut chosen = approach.goal_chosen(cx.here, goal, cx.stop_left);
    // `ApproachMelee` (0x007AA560) to a creature, on a later run whose ring place has moved (0x007AA9A4): after
    // SetApproachGoal the walker's path is first cut to join the new place (`MovementPath::LookAheadApproach`
    // 0x00A62C90, at 0x007AA9FB); a cut clears flag 3, so the update searches nothing and the walker walks the cut path
    // on.
    if chosen
        && cx.look_ahead
        && approach.goal.is_some()
        && let Some(grid) = cx.game.world.walk_grid_of(cx.object)
    {
        // The area id the grid was found by (+0x254), as `CanWalkStraightInArea` is given it.
        let area = cx.game.world.place(cx.object).map(|p| p.area);
        let mut path: Vec<Vec3> = cx.walker.path.clone();
        let z = path.last().map_or(cx.z, |p| p.z);
        // `Pathfinding::World::CanWalkStraightInArea` 0x00A46760 with flags 1, 1 (`Pathfinder::CanWalkStraight`
        // 0x00A4BB80: the creature stamps, kinds 5 and 6, and the placeable counter not minded), for the pathfinder's
        // mover as the last search left it. The budget (0.003 s) is read against the pathfinding world's timer,
        // restarted at the call ([`WalkGrid::restarted_timer`]).
        let cut = crate::game::approach::look_ahead_approach(
            &mut path,
            cx.walker.next,
            cx.here.extend(cx.z),
            goal.extend(z),
            crate::game::approach::LOOK_AHEAD_BUDGET,
            |a, b| area.is_some_and(|area| cx.game.world.can_walk_straight(area, a, b, true, true)),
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
        // straight walk's on the first); until then it answers 4, and the move update neither walks nor counts the
        // standing (it returns before 0x007A93D5) and asks again on the next update. So a door opened meanwhile is not
        // in the way (the use before the command, AI_DeterminePathBlockedAction, ends as EVENT_TYPE_USE is queued, and
        // the door's script opens it at the next update's event pass, before the search's next call; #263). The
        // update's search block runs with flag 3 (a goal chosen: `SetApproachGoal` 0x007A6CA0, the first run's and a
        // moved target's) or state 2, a search under way or not: a new search from call 1, the walker stopped
        // (`StopMovement(!flag 0)` 0x006A9430) and, with `s_reactToBlockersInCombat` (1), state 3 filed for 200 ms
        // (0x007A92A1-0x007A92A7); a re-path (state 2) leaves the standing count (0x007A924C). A search asked again
        // without either (flag 4), or one by `walked` alone, goes to the same label with the block's condition false
        // (0x007A9240, `if (bVar9)`): it only cancels the old path (`MovementPath::Cancel`), so it files no settling
        // and leaves the standing count and the walker as they are, read in 0x007A9130.
        let block = search_block(chosen, repath);
        let mut held = None;
        if block.settles {
            // A begun walk keeps the waypoint it was walking to (`HoldAtWaypoint` 0x00A62BC0) and is stopped without
            // its stop (`StopMovement(false)`: the path cleared, the movement state as it was); a first run's stop is
            // asked.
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
        let tables = cx.game.tables();
        let answer = request_path(cx.game.world, tables, &cx.ctx, &mut cx.walker.search, call);
        approach.search = None;
        approach.growing = false;
        match answer {
            Answer::Searching => {
                approach.search = Some((goal, calls));
                // Vector 2, the standing count's last place, is the creature's place (0x007A9460).
                approach.stall.placed(cx.here);
                // A 4 after a path was given (a long route's rest planned, `ReplanLongRoute` 0x00A4DDA0) leaves it
                // growing.
                approach.growing = growing;
                // The answer 4 on the fresh call makes the held waypoint the path (`FinishDirectPath` 0x00A62C30,
                // 0x007A9450): the walker goes on to it, and no farther, until the new path comes; a later call leaves
                // the walker alone.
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
                    // A path that grows keeps the follower's index; the run or walk is decided again only when the
                    // controller is not moving (0x007A935F).
                    decide_running(
                        cx.walker,
                        cx.game.world,
                        cx.object,
                        (false, flag),
                        &path,
                        goal.extend(0.0),
                    );
                    let first = PathSearch::first_waypoint(cx.walker.search.as_ref());
                    cx.walker.next = movement::grown_path_next(cx.walker.next, path.len(), first);
                    cx.walker.path = path;
                }
            }
            Answer::Path { points: path, done } if path.len() > 1 => {
                if !done {
                    approach.search = Some((goal, calls));
                    approach.growing = true;
                }
                // A path a search gives for the first time is decided on whatever the walker was doing: the settling
                // search block freed and reset the path (`MovementPath::Reset` 0x00A62890, the follower's index 0), and
                // a begun walk's held waypoints are cancelled as the path comes (`MovementPath::Cancel` 0x00A62960 sets
                // the index 0), so `NextWaypoint()` is 0 at 0x007A935F, a retarget's among them. A path still growing
                // ends short of its goal.
                decide_running(
                    cx.walker,
                    cx.game.world,
                    cx.object,
                    (true, flag),
                    &path,
                    goal.extend(0.0),
                );
                started = Some(Started {
                    first: approach.goal.is_none(),
                    fresh: walked,
                    running: cx.walker.running,
                    points: path.len(),
                });
                approach.goal = Some(goal);
                cx.walker.path = path;
                cx.walker.next = PathSearch::first_waypoint(cx.walker.search.as_ref());
            }
            // A search found before (a walk walked out, asked again with no new goal): the 1 at RequestPath's head, the
            // path it gave standing (0x0073EAFD).
            Answer::Found => {}
            _ => return Walk::Ended(cx.game.world.no_path_status(cx.object)),
        }
    }
    // The move update's walk part (CSSubActionHandler::MoveUpdate 0x007A9430, at 0x007A93D5, each update): the attack
    // target is the move target where it is within the approach range of the move's goal (IsWithinCombatApproachRange
    // 0x006A8380, the facing not checked), else it is cleared. With one the controller's speed is Game_CbtStrFSpeed and
    // not Game_CbtSpeed (GetSpeed 0x00A63120), and it faces its target and strafes. The attack's own approach is such a
    // move.
    if cx.strafes {
        let end = cx.walker.path.last().copied().unwrap_or_else(|| goal.extend(0.0));
        let target = strafe::within_approach_range(
            cx.game.world,
            cx.game.tables(),
            cx.object,
            end,
            false,
            cx.walker.move_target.is_some(),
        );
        cx.walker.take_move_target(target);
    }
    // The creature in the walker's way, after the step along the path (the move update's walk part, parameter bit 2,
    // 0x007A93D5: `IsInCombat` then `CreaturesInTheWayInCombat` 0x007A8FF0 (while `s_reactToBlockersInCombat`), else
    // `HandleCreaturesInTheWay` 0x007A3810 and on 1 `ReactToCreatureInTheWay` 0x007A3A20): it waits 200 to 399 ms or
    // searches its way again (`in_way::step`, DAOLib dev/PATHFINDING.md "A creature in the walker's way").
    if let Some(next) = cx.walker.path.get(cx.walker.next).copied() {
        let at = cx.here.extend(cx.z);
        let fight = is_in_combat(cx.game.world, cx.object);
        let verdict = in_way::step(
            &mut *cx.game,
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
        quick_stall(cx.game.world, cx.object),
        crate::ai::ai_level::ai_level(cx.game.world, cx.object),
    ) {
        return Walk::Ended(-4);
    }
    Walk::Going(started)
}

/// The run or walk decided where the walk starts or the controller is not moving (0x007A935F, [`decides_run_or_walk`]):
/// `fresh` a path a search gives for the first time, `flag` the command's flag 1
/// ([`crate::game::performing::run_flag`], #277). `IsLongPath`'s first test is of the walk's own start and requested
/// goal (`SetStart` 0x00A62990 and `SetGoal` 0x00A629C0 in `RequestPath` 0x0073EA80), not the path's ends.
pub(crate) fn decide_running<N>(
    walker: &mut MovementController<N>,
    world: &World,
    object: u32,
    (fresh, flag): (bool, bool),
    path: &[Vec3],
    goal: Vec3,
) {
    let moving = walker.is_moving(
        world.movement_enabled(object),
        crate::world::objects::scene::controller_drawn(world, object),
    );
    if decides_run_or_walk(fresh, moving) {
        walker.running = runs(flag, fighting(world, object), path[0], goal, path);
    }
}
