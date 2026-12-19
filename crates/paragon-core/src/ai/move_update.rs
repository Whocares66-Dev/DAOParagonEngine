//! The move update's path search (`CSSubActionHandler::MoveUpdate` 0x007A9130 and its callees): the mover a creature
//! is, one RequestPath call over the walk grid with the mover's stamp lifted about it, a plain approach's goal, and the
//! step of a creature not drawn. The move update itself is the walks' (`crate::game::carry_out::step::move_to_location`).
//! What it asks of the area beyond the grid (the physics scene's rays and heights, the camera's focus) is the host's,
//! given as a [`PathContext`]; the goal's safe-spot search is the tables' ([`Data::get_safe_location`]).

mod approach_walk;
mod request;

pub use request::{path_blocker, request_path};

use crate::ai::movement::creature_stamps::is_ghost;
use crate::ai::pathfinding::Mover;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::ai::pathfinding::placement::{SafeLocationAsk, Scene};
use crate::game::combat::attack::reach;
use crate::math::{Vec2, Vec3};
use crate::world::game::Data;
use crate::world::{World, placement::SafeProbe, placement::SafeSearch};

/// What a move update asks of the area beyond the walk grid, the world and the tables: the physics scene and the camera
/// rig's focus.
#[derive(Clone, Copy)]
pub struct PathContext<'a> {
    /// The physics scene's answers (`GroundHeight`, the rays), none where the level has no collision.
    pub scene: Option<&'a dyn Scene<SafeProbe>>,
    /// The camera rig's focus, which with a creature's model level gives a call's far-goal byte.
    pub focus: Option<Vec3>,
}

/// The pathfinder's mover for a creature: its size is the creature's personal space (apr_base's PerSpace by its
/// appearance, [`crate::game::combat::attack::reach::per_space_of`]: the exe's vslot 0x9C, DAOLib's dev/PATHFINDING.md
/// section 2), whether it is wide follows from it (`Mover::is_wide`, section 12), its class is the ghost flag
/// (`creature+0xC90`: which of the creature stamps it minds), and its budget the search limit of its AI level
/// ([`crate::game::approach::search_limit`]).
pub fn mover_of(world: &World, tables: &dyn Data, object: u32) -> Mover {
    Mover {
        size: reach::per_space(world, tables, object),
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
    /// The caller holds the mover's controller while the search runs.
    pub soft: bool,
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
/// `least`, written to `out` first; then GetSafeLocation about it within max(most - least, 0.5) (reachable 0, snap 1,
/// creature check 0, a least radius of 0), and where that answers 0, NearestFree toward the creature where it is nearer
/// the place than `least`, away from it where it is farther than `most` (0x007A32E2, 0x007A3323). The goal is what the
/// searches leave in `out`: a point written where a search stopped as well as one found ([`SafeSearch`]), the point as
/// first written where none wrote. `range` is (most, least).
pub fn plain_goal(
    world: &World,
    tables: &dyn Data,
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
    let raw = (place.xy() + direction * least).extend(place.z);
    let radius = (most - least).max(PLAIN_GOAL_RADIUS);
    let ask = SafeLocationAsk {
        min_radius: 0.0,
        max_radius: radius,
        reachable: false,
        snap: true,
    };
    let written = |search: Option<SafeSearch>| match search {
        Some(SafeSearch::Found(out) | SafeSearch::Stopped(out)) => Some(out),
        Some(SafeSearch::Nothing) | None => None,
    };
    let grid = Some(grid);
    let out = match tables.get_safe_location(world, grid, raw, ask, probe) {
        Some(SafeSearch::Found(found)) => return found,
        search => written(search).unwrap_or(raw),
    };
    let length = away.length();
    let toward = if length < least {
        direction
    } else if most < length {
        -direction
    } else {
        return out;
    };
    written(tables.nearest_free(world, grid, raw, toward, radius, probe)).unwrap_or(out)
}
