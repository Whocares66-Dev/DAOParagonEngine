//! The move update's path search (`CSSubActionHandler::MoveUpdate` 0x007A9130 and its callees): the mover a creature
//! is, one RequestPath call over the walk grid with the mover's stamp lifted about it, a plain approach's goal, and the
//! step of a creature not drawn. The move update itself is the walks' (`crate::game::carry_out::step::move_to_location`).
//! What it asks of the area beyond the grid (the physics scene's rays and heights, the safe-spot search's sphere, the
//! camera's focus) is the host's, given as a [`PathContext`].

mod approach_walk;
mod request;

pub use request::{path_blocker, request_path};

use crate::ai::movement::creature_stamps::is_ghost;
use crate::ai::movement::movement_controller::MovementController;
use crate::ai::pathfinding::Mover;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::ai::pathfinding::placement::Scene;
use crate::game::approach::{decides_run_or_walk, fighting};
use crate::game::combat::attack::reach;
use crate::game::performing::runs;
use crate::math::{Vec2, Vec3};
use crate::world::game::Data;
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
    /// The walk's ends as the creature's place and its command give them, each with its height (`RequestPath`
    /// 0x0073EA80 keeps them whole).
    pub from: Vec3,
    pub to: Vec3,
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
        let length = away.length();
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
