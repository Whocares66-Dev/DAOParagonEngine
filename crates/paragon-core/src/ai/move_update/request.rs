//! One `RequestPath` call over a creature's walk grid (`CCObject::RequestPath` 0x0073EA80) and its barred-cell
//! placeable lookup (`CCCreature::PathBlocker` 0x006A7E10).

use super::{PathCall, PathContext, mover_of};
use crate::ai::pathfinding::CreatureStamp;
use crate::ai::pathfinding::area_grids::PathfinderMover;
use crate::ai::pathfinding::request_path::{Answer, PathSearch};
use crate::math::{Vec2, Vec3};
use crate::world::World;
use crate::world::game::Data;
use crate::world::objects::placeables;
use crate::world::placement;

/// How near a placeable must be to a barred position for `CCCreature::PathBlocker` to test it, squared: the double at
/// 0x00B0F858 (25, 5 m), compared at 0x006A7EDA.
const PATH_BLOCKER_REACH_SQUARED: f64 = 25.0;

/// One RequestPath call (`CCObject::RequestPath` 0x0073EA80, [`crate::ai::pathfinding::grid::WalkGrid::request`]) for a
/// creature, its search kept in `search` (the controller's, or a path slot's) between calls: the mover's own stamp
/// lifted in place before the call and put back after, whatever the answer (`LiftObstacle` 0x00A627D0 at 0x0073ED63,
/// `PlaceObstacle` 0x006A3BC0 at 0x0073EF7B), so the search reads the live grid without it. A start that was not free
/// and was moved by NearestFree puts the creature there, as SetPosition does (told as a teleport,
/// [`World::mark_placed`]; its drawing follows its place); a 6 notes the creature's PathBlocker.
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
    // The path's walk target (+0x94) as the move update leaves it before the call: written from the sub-action's
    // object 0 where that is not invalid (0x007A92BB-0x007A92DA), a creature or not, and zeroed with the path's `Reset`
    // where the walk settles a new search (0x00A628CB). It stays through the walk's stop.
    let walked_to = world
        .orders(object)
        .and_then(|o| o.current.as_ref())
        .and_then(|c| c.objects.first().copied())
        .filter(|&t| t != crate::scripting::value::OBJECT_INVALID);
    if let Some(to) = walked_to {
        world.insert_path_target(object, to);
    }
    // RequestPath (0x0073EA80) answers a found path (`path->found == 1`) before anything else: no grid looked up, no
    // mover set, no stamp lifted (daodecomp `CCAreaPathing.cpp:584-586`).
    if search.as_ref().is_some_and(PathSearch::found) {
        return Answer::Found;
    }
    let mover = mover_of(world, tables, object);
    // RequestPath leaves the creature's class and personal space in the pathfinder (daodecomp `CCObjectPath.cpp:63-64`).
    world.set_pathfinder_mover(PathfinderMover {
        size: mover.size,
        class: mover.class,
    });
    if world.walk_grid_of(object).is_none() {
        return Answer::NoPath;
    }
    // The time slice's profile names this call's part of the creature's update, and the stamp's lift and its putting
    // back apart.
    let _search = world.slice().time_part(object, "search");
    // The creature's note of a barred path is made afresh by each search (0x00A476B0).
    world.remove_path_blocker(object);
    if walked_to.is_none() && !search.as_ref().is_some_and(PathSearch::under_way) {
        world.remove_path_target(object);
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
    // At most two stamps (mover and walk target) are lifted; keep them on the stack to avoid per-search heap traffic.
    let lifted: [Option<(u32, CreatureStamp)>; 2] = {
        let Some(grid) = world.walk_grid_of_mut(object) else {
            return Answer::NoPath;
        };
        let lifted = [
            grid.creature_stamp(object).copied().map(|stamp| (object, stamp)),
            target.and_then(|id| grid.creature_stamp(id).copied().map(|stamp| (id, stamp))),
        ];
        for (id, _) in lifted.into_iter().flatten() {
            grid.lift_creature(id);
        }
        lifted
    };
    drop(lift);
    // The rays of RequestPath's end repairs (NearestFree, FanSearch: IsLocationSafe 0x0073DE70) count the other
    // creatures' controllers: the probe is made only for a call that repairs an end.
    let repairs = world
        .walk_grid_of(object)
        .is_some_and(|grid| grid.ends_need_rays(search, from.xy(), to.xy(), mover));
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
        for (id, stamp) in lifted.into_iter().flatten() {
            // `creature->PlaceObstacle()` (0x006A3BC0, daodecomp `CCObjectPath.cpp:149`) stamps the mover where it
            // stands then: at the start NearestFree moved it to (`SetPosition`, `CCObjectPath.cpp:101`), not where it
            // was lifted.
            let stamp = match request.moved_start {
                Some(start) if id == object => CreatureStamp {
                    position: start.xy(),
                    ..stamp
                },
                _ => stamp,
            };
            grid.place_creature(id, stamp);
        }
    }
    drop(lift);
    let ground = |world: &World, at: Vec2| world.walk_grid_of(object).map_or(0.0, |grid| grid.cell_height(at));
    // NearestFree's start with its height (0x0073ED20), where SetPosition puts the creature (0x0073ED32).
    if let Some(start) = request.moved_start {
        crate::world::placement::set_position(world, tables, object, start, false);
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

/// Whether `id` is a placeable within 5 m of `barred` whose patch covers it.
fn placeable_blocks(world: &World, tables: &dyn Data, id: u32, barred: Vec3) -> bool {
    let Some(p) = world.get(id) else {
        return false;
    };
    if p.kind != crate::world::state::object::ObjectType::Placeable {
        return false;
    }
    let Some(at) = world.place(id) else {
        return false;
    };
    // SUBPS of the placeable's place from the position (0x006A7EAE), the products and sums on the x87 stack.
    let (dx, dy, dz) = (
        f64::from(barred.x - at.position.x),
        f64::from(barred.y - at.position.y),
        f64::from(barred.z - at.position.z),
    );
    let squared = ((dx * dx + dy * dy) + dz * dz) as f32;
    // A NaN is unordered and fails (the JP at 0x006A7EE5).
    f64::from(squared) <= PATH_BLOCKER_REACH_SQUARED
        && world
            .model_state(id)
            .is_some_and(|model| placeables::covers(tables, world.placeable(p.id), at, model, barred.xy()))
}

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
    let Some(lists) = world.area_lists(area) else {
        return crate::scripting::value::OBJECT_INVALID;
    };
    // Every placeable in `objects_by_x` belongs to `statics`; scan `statics` without allocating first and only fall
    // back to `objects_by_x` when two or more placeables cover `barred` and need exact x-order tie-breaking.
    let mut first = None;
    let mut multiple = false;
    for &id in lists.statics() {
        if placeable_blocks(world, tables, id, barred) {
            if first.is_some() {
                multiple = true;
                break;
            }
            first = Some(id);
        }
    }
    if !multiple {
        return first.unwrap_or(crate::scripting::value::OBJECT_INVALID);
    }
    world
        .objects_by_x(area)
        .into_iter()
        .find(|&id| placeable_blocks(world, tables, id, barred))
        .unwrap_or(crate::scripting::value::OBJECT_INVALID)
}
